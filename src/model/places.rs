//! Where each notebook lies: under its own name, in a folder with the name it has in the library.
//!
//! The folder is the truth. A `.notesysnote` file carries the id of its notebook, so it may be
//! renamed, moved or copied in the Explorer: [`look`] finds it again and [`follow`] tells the
//! library. The other way round, [`settle`] gives the files the names that the library has.
//!
//! `NotebookMeta::file` remembers the place, with `/` between folders, below `notebooks`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::archive::{NATIVE_EXT, app_data_dir, is_nsn_path};
use super::library::{Folder, LibraryIndex, NotebookMeta};

pub const BIN: &str = ".trash";
const FIRST_WORKSPACE: &str = "Personal";
const LONGEST: usize = 80;

#[derive(Default)]
struct Known {
    at: HashMap<Uuid, String>,
}

/// By folder: there is one, but every test has its own.
static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Known>>> = LazyLock::new(Mutex::default);
/// Work in the background that has the path of a file in its hands.
static HELD: AtomicUsize = AtomicUsize::new(0);
/// How often files were renamed, so that an older look at the folder is not believed.
static TURN: AtomicU64 = AtomicU64::new(0);

/// As long as this lives, no file gets another name.
pub struct Hold(());

pub fn hold() -> Hold {
    HELD.fetch_add(1, SeqCst);
    Hold(())
}

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.fetch_sub(1, SeqCst);
    }
}

pub fn root() -> PathBuf {
    app_data_dir().join("notebooks")
}

fn known<T>(root: &Path, with: impl FnOnce(&mut Known) -> T) -> T {
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if !k.contains_key(root) {
        k.insert(root.to_path_buf(), Known::default());
    }
    with(k.get_mut(root).expect("was just made"))
}

/// The place of a notebook below `root`, if it has been given one.
pub fn of(root: &Path, id: Uuid) -> Option<PathBuf> {
    known(root, |k| k.at.get(&id).map(|rel| root.join(rel)))
}

/// Whose file this is.
pub fn id_at(file: &Path) -> Option<Uuid> {
    let stem = file.file_stem()?.to_str()?;
    if let Ok(id) = Uuid::parse_str(stem) {
        return Some(id);
    }
    let k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    k.iter().find_map(|(root, k)| {
        let rel = slashed(file.strip_prefix(root).ok()?)?;
        k.at.iter().find(|(_, at)| **at == rel).map(|(id, _)| *id)
    })
}

pub fn forget(root: &Path, id: Uuid) {
    known(root, |k| k.at.remove(&id));
}

/// Takes over what the library remembers.
pub fn learn(root: &Path, lib: &LibraryIndex) {
    let at = lib.notebooks.iter();
    let at = at.filter_map(|n| Some((n.id, n.file.clone()?)));
    // The list may come from another computer: it must not lead out of the folder.
    let at: Vec<_> = at.filter(|(_, rel)| inside(rel)).collect();
    known(root, |k| k.at.extend(at));
}

fn inside(rel: &str) -> bool {
    let plain = |p: &str| !p.is_empty() && p != "." && p != ".." && !p.contains(['\\', ':']);
    rel.split('/').all(plain)
}

fn slashed(rel: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = rel.iter().map(|p| p.to_str()).collect();
    Some(parts?.join("/"))
}

/// `name` as Windows, Android and every sync program accept it.
pub fn plain_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        match c {
            '/' | '\\' | '|' | ':' => out.push('-'),
            '<' | '>' | '"' | '?' | '*' => {}
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
        if out.chars().count() == LONGEST {
            break;
        }
    }
    // Names that start with a dot are hidden, and Windows drops dots and spaces at the end.
    let name = out
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    let first = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = |s: &str| {
        let n = first.strip_prefix(s);
        n.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    let taken = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL");
    match name {
        "" => "Untitled".into(),
        n if taken || numbered("COM") || numbered("LPT") => format!("{n}_"),
        n => n.to_owned(),
    }
}

/// `Name (2)` is `Name` too, if there was already another one.
fn is_named(stem: &str, name: &str) -> bool {
    let Some(rest) = stem.strip_prefix(name) else {
        return false;
    };
    let number = rest.strip_prefix(" (").and_then(|r| r.strip_suffix(')'));
    rest.is_empty()
        || number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn split(rel: &str) -> (&str, &str) {
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    (dir, file.rsplit_once('.').map_or(file, |f| f.0))
}

pub fn folder_path_names(lib: &LibraryIndex, id: Option<Uuid>) -> Vec<String> {
    let above = std::iter::successors(id.and_then(|i| folder(lib, i)), |f| {
        f.parent_id.and_then(|i| folder(lib, i))
    });
    let mut out: Vec<String> = above.take(64).map(|f| f.name.clone()).collect();
    out.reverse();
    out
}

fn folder(lib: &LibraryIndex, id: Uuid) -> Option<&Folder> {
    lib.folders.iter().find(|f| f.id == id)
}

/// Find or create the folder at `names` (from the root) and return its id.
pub fn ensure_folder_path(
    lib: &mut LibraryIndex,
    names: &[String],
    workspace: &str,
) -> Option<Uuid> {
    folders_by(lib, names, workspace, |own, name| own == name)
}

fn folders_by(
    lib: &mut LibraryIndex,
    names: &[String],
    workspace: &str,
    same: impl Fn(&str, &str) -> bool,
) -> Option<Uuid> {
    let mut parent: Option<Uuid> = None;
    for n in names {
        let found = lib.folders.iter().find(|f| {
            f.workspace == workspace && f.parent_id == parent && same(&f.name, n) && !f.trashed
        });
        parent = Some(match found.map(|f| f.id) {
            Some(id) => id,
            None => {
                let mut f = Folder::new(n.clone(), parent);
                f.workspace = workspace.to_string();
                let id = f.id;
                lib.folders.push(f);
                id
            }
        });
    }
    parent
}

/// The folder in which a notebook belongs.
fn dir_for(lib: &LibraryIndex, n: &NotebookMeta) -> String {
    if n.trashed {
        return BIN.into();
    }
    let mut parts = folder_path_names(lib, n.folder_id);
    if n.workspace != FIRST_WORKSPACE {
        parts.insert(0, n.workspace.clone());
    }
    let parts: Vec<_> = parts.iter().map(|p| plain_name(p)).collect();
    parts.join("/")
}

fn fits(lib: &LibraryIndex, n: &NotebookMeta, rel: &str) -> bool {
    let (dir, stem) = split(rel);
    is_named(stem, &plain_name(&n.title)) && dir == dir_for(lib, n)
}

/// A free name for the notebook. `own` is the file it has now, which is no obstacle.
fn free_place(
    lib: &LibraryIndex,
    n: &NotebookMeta,
    root: &Path,
    own: Option<&str>,
    taken: &HashSet<String>,
) -> String {
    let (dir, name) = (dir_for(lib, n), plain_name(&n.title));
    let dir = if dir.is_empty() { dir } else { dir + "/" };
    let own = own.map(str::to_lowercase);
    (1..)
        .map(|i| match i {
            1 => format!("{dir}{name}.{NATIVE_EXT}"),
            i => format!("{dir}{name} ({i}).{NATIVE_EXT}"),
        })
        .find(|rel| {
            let low = rel.to_lowercase();
            own.as_ref() == Some(&low) || (!taken.contains(&low) && !root.join(rel).exists())
        })
        .unwrap_or_default()
}

fn all_taken(lib: &LibraryIndex) -> HashSet<String> {
    let files = lib.notebooks.iter().filter_map(|n| n.file.as_ref());
    files.map(|f| f.to_lowercase()).collect()
}

/// With the names that were given to files which are still being written.
fn all_promised(root: &Path, lib: &LibraryIndex) -> HashSet<String> {
    let mut all = all_taken(lib);
    known(root, |k| {
        all.extend(k.at.values().map(|f| f.to_lowercase()))
    });
    all
}

/// A notebook that is saved for the first time gets its name before there is a file.
pub fn name_new(root: &Path, lib: &mut LibraryIndex, id: Uuid) {
    let Some(at) = lib.notebooks.iter().position(|n| n.id == id) else {
        return;
    };
    let n = &lib.notebooks[at];
    let old = [NATIVE_EXT, "notes"].map(|e| root.join(format!("{id}.{e}")));
    if n.file.is_some() || old.iter().any(|f| f.exists()) {
        return;
    }
    let rel = free_place(lib, n, root, None, &all_promised(root, lib));
    known(root, |k| k.at.insert(id, rel.clone()));
    lib.notebooks[at].file = Some(rel);
}

/// Gives the files the names and folders that their notebooks have in the library. What `busy`
/// says is in use keeps its name for now, and so does everything while a [`Hold`] lives. Returns
/// how many files have moved.
pub fn settle(root: &Path, lib: &mut LibraryIndex, busy: impl Fn(Uuid) -> bool) -> usize {
    let mut moved = 0;
    let mut taken = None;
    for i in 0..lib.notebooks.len() {
        let n = &lib.notebooks[i];
        let id = n.id;
        if n.file.as_ref().is_some_and(|f| fits(lib, n, f)) || busy(id) {
            continue;
        }
        let native = format!("{id}.{NATIVE_EXT}");
        let now = n
            .file
            .clone()
            .filter(|f| inside(f) && root.join(f).is_file());
        // Never leave the place where a file is expected without finding it somewhere else.
        let Some(now) = now.or_else(|| root.join(&native).is_file().then_some(native)) else {
            continue;
        };
        if fits(lib, n, &now) {
            known(root, |k| k.at.insert(id, now.clone()));
            lib.notebooks[i].file = Some(now);
            continue;
        }
        let taken = taken.get_or_insert_with(|| all_promised(root, lib));
        let rel = free_place(lib, n, root, Some(&now), taken);
        let (from, to) = (root.join(&now), root.join(&rel));
        if to
            .parent()
            .is_none_or(|d| std::fs::create_dir_all(d).is_err())
        {
            continue;
        }
        // Held means that somebody took a path a moment ago.
        let done = known(root, |k| {
            let done = HELD.load(SeqCst) == 0 && std::fs::rename(&from, &to).is_ok();
            if done {
                k.at.insert(id, rel.clone());
                TURN.fetch_add(1, SeqCst);
            }
            done
        });
        if done {
            taken.remove(&now.to_lowercase());
            taken.insert(rel.to_lowercase());
            lib.notebooks[i].file = Some(rel);
            moved += 1;
        }
        clear_empty(root, if done { &from } else { &to });
    }
    moved
}

/// Removes the folders above `file` that are empty now.
pub fn clear_empty(root: &Path, file: &Path) {
    let mut dir = file.parent();
    while let Some(d) = dir.filter(|d| *d != root && d.starts_with(root)) {
        // Only works on an empty folder.
        if std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

/// One file of the folder. Without an id, it is locked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub len: u64,
    pub time: u64,
    pub id: Option<Uuid>,
}

/// What is in the folder.
pub struct Look {
    turn: u64,
    files: BTreeMap<String, Seen>,
    /// Files of notebooks that the library does not know yet.
    new: Vec<NotebookMeta>,
}

/// What the library knows, for the thread that looks.
pub type Expected = HashMap<Uuid, Option<String>>;

pub fn expected(lib: &LibraryIndex) -> Expected {
    let all = lib.notebooks.iter();
    all.map(|n| (n.id, n.file.clone())).collect()
}

/// An unfinished file that `tempfile` made, from an app that was stopped while it saved.
fn is_left_over(name: &str, age: Option<std::time::Duration>) -> bool {
    let random = name.strip_prefix(".tmp");
    random.is_some_and(|r| r.len() == 6 && r.bytes().all(|b| b.is_ascii_alphanumeric()))
        && age.is_some_and(|a| a.as_secs() > 24 * 3600)
}

fn walk(root: &Path) -> Vec<(String, PathBuf, u64, u64)> {
    let mut out = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, at)) = dirs.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name());
            let (Some(name), Ok(kind), Ok(m)) = (name.to_str(), e.file_type(), e.metadata()) else {
                continue;
            };
            let hidden = name.starts_with(['.', '~']);
            if kind.is_dir() && at.matches('/').count() < 64 {
                if !hidden || (at.is_empty() && name == BIN) {
                    dirs.push((path, format!("{at}{name}/")));
                }
            } else if kind.is_file()
                && is_left_over(name, m.modified().ok().and_then(|t| t.elapsed().ok()))
            {
                let _ = std::fs::remove_file(&path);
            } else if kind.is_file() && !hidden && is_nsn_path(&path) {
                let time = m.modified().ok();
                let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                let time = time.map_or(0, |t| t.as_nanos() as u64);
                out.push((format!("{at}{name}"), path, m.len(), time));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Reads the folder. Only files that are new or changed since `cache` are opened. Takes a moment,
/// so call it in the background.
pub fn look(root: &Path, cache: &Path, expected: &Expected) -> Look {
    let turn = TURN.load(SeqCst);
    let before: BTreeMap<String, Seen> = std::fs::read(cache)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut files = BTreeMap::new();
    for (rel, path, len, time) in walk(root) {
        if let Some(s) = before.get(&rel).filter(|s| (s.len, s.time) == (len, time)) {
            files.insert(rel, s.clone());
            continue;
        }
        let id = if super::lock::is_locked_file(&path) {
            None
        } else {
            // Half a file, or one that is still in the cloud: next time.
            match read_id(&path) {
                Some(id) => Some(id),
                None => continue,
            }
        };
        files.insert(rel, Seen { len, time, id });
    }
    let mut new = Vec::new();
    let mut had: HashMap<Uuid, String> = HashMap::new();
    // The file in the expected place is the notebook, any other one with its id is a copy.
    for (rel, s) in &files {
        if let Some(id) = s.id
            && expected.get(&id).is_some_and(|f| f.as_ref() == Some(rel))
        {
            had.insert(id, rel.clone());
        }
    }
    for (rel, s) in &mut files {
        let Some(id) = s.id else { continue };
        let first = had.entry(id).or_insert_with(|| rel.clone()) == rel;
        if first && expected.contains_key(&id) {
            continue;
        }
        let path = root.join(rel);
        if TURN.load(SeqCst) != turn {
            break;
        }
        if !first {
            let (own, name) = (Uuid::new_v4(), split(rel).1.to_owned());
            let named = super::archive::patch_notes_archive_manifest(&path, |m| {
                m.id = own;
                m.title = name;
            });
            if named.is_err() {
                continue;
            }
            s.id = Some(own);
            if let Ok(m) = path.metadata() {
                s.len = m.len();
                s.time = 0;
            }
        }
        if let Ok((nb, _)) = super::archive::load_notes_archive(&path) {
            let mut meta = super::archive::build_notebook_meta(&nb, s.len);
            meta.file = Some(rel.clone());
            new.push(meta);
        }
    }
    if before != files
        && let Ok(b) = serde_json::to_vec(&files)
    {
        let _ = super::archive::write_file_atomically(cache, &b);
    }
    Look { turn, files, new }
}

fn read_id(path: &Path) -> Option<Uuid> {
    #[derive(Deserialize)]
    struct Head {
        id: Uuid,
    }
    let manifest = super::nsn::NsnPrev::open(path)?.read("manifest.json")?;
    serde_json::from_slice::<Head>(&manifest).ok().map(|h| h.id)
}

/// What was done to the files outside, and is done to the library now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    pub added: Vec<Uuid>,
    /// Notebooks with a new title.
    pub renamed: Vec<(Uuid, String)>,
    pub moved: usize,
}

impl News {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Brings the library in step with what was found in the folder.
pub fn follow(root: &Path, lib: &mut LibraryIndex, look: Look) -> News {
    let mut news = News::default();
    if look.turn != TURN.load(SeqCst) {
        return news;
    }
    let mut by_id: HashMap<Uuid, &String> = HashMap::new();
    for (rel, s) in &look.files {
        if let Some(id) = s.id {
            by_id.entry(id).or_insert(rel);
        }
    }
    let mut gone = Vec::new();
    for i in 0..lib.notebooks.len() {
        let (id, file) = (lib.notebooks[i].id, lib.notebooks[i].file.clone());
        let there = file.as_ref().and_then(|f| look.files.get(f));
        if there.is_some_and(|s| s.id.is_none_or(|s| s == id)) {
            continue;
        }
        match (by_id.get(&id), file) {
            (Some(rel), Some(_)) => adopt(root, lib, i, rel, &mut news),
            // It is there and only has no name yet: `settle` sees to that.
            (Some(rel), None) => lib.notebooks[i].file = Some((*rel).clone()),
            (None, Some(f)) if lib.notebooks[i].locked && !root.join(&f).exists() => gone.push(i),
            _ => {}
        }
    }
    // A locked file does not say whose it is. One gone and one new are the same.
    let owned = all_taken(lib);
    let strange =
        |(rel, s): &(&String, &Seen)| s.id.is_none() && !owned.contains(&rel.to_lowercase());
    let strange: Vec<&String> = look.files.iter().filter(strange).map(|f| f.0).collect();
    if let ([i], [rel]) = (&gone[..], &strange[..]) {
        adopt(root, lib, *i, rel, &mut news);
    }
    for mut meta in look.new {
        if lib.notebooks.iter().any(|n| n.id == meta.id) {
            continue;
        }
        let Some(rel) = meta.file.take() else {
            continue;
        };
        news.added.push(meta.id);
        meta.folder_id = None;
        meta.workspace = FIRST_WORKSPACE.into();
        lib.notebooks.push(meta);
        adopt(
            root,
            lib,
            lib.notebooks.len() - 1,
            &rel,
            &mut News::default(),
        );
    }
    learn(root, lib);
    news
}

/// The notebook takes the name and the folder of its file.
fn adopt(root: &Path, lib: &mut LibraryIndex, i: usize, rel: &str, news: &mut News) {
    let (dir, stem) = split(rel);
    let n = &lib.notebooks[i];
    let id = n.id;
    if dir_for(lib, n) != dir {
        let mut names: Vec<String> = dir.split('/').map(str::to_owned).collect();
        names.retain(|p| !p.is_empty());
        let binned = names.first().is_some_and(|p| p == BIN);
        let space = names.first().and_then(|first| {
            let mut all = lib.workspaces.iter();
            all.find(|w| *w != FIRST_WORKSPACE && plain_name(w) == *first)
        });
        let (space, names) = match space.cloned() {
            Some(w) => (w, names[1..].to_vec()),
            None => (FIRST_WORKSPACE.to_owned(), names),
        };
        if !binned {
            let folder = folders_by(lib, &names, &space, |own, name| plain_name(own) == name);
            lib.notebooks[i].folder_id = folder;
            lib.notebooks[i].workspace = space;
        }
        lib.notebooks[i].trashed = binned;
        news.moved += 1;
    }
    let n = &mut lib.notebooks[i];
    // Earlier versions named files after the id. That is not a name anyone gave.
    let by_id = Uuid::parse_str(stem).is_ok_and(|s| s == id);
    if !by_id && !is_named(stem, &plain_name(&n.title)) {
        n.title = stem.to_owned();
        news.renamed.push((id, stem.to_owned()));
    }
    n.file = Some(rel.to_owned());
    known(root, |k| k.at.insert(id, rel.to_owned()));
}

#[cfg(test)]
mod tests {
    use super::super::archive::{NotebookAssets, build_notebook_meta, save_notes_archive};
    use super::super::document::Notebook;
    use super::*;

    /// The tests share the counters above.
    static ONE: Mutex<()> = Mutex::new(());

    struct Desk {
        dir: tempfile::TempDir,
        root: PathBuf,
        lib: LibraryIndex,
    }

    impl Desk {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("notebooks");
            std::fs::create_dir_all(&root).unwrap();
            Self {
                dir,
                root,
                lib: LibraryIndex::default(),
            }
        }

        /// A notebook as older versions have saved it.
        fn old(&mut self, title: &str, folder: Option<Uuid>) -> Uuid {
            let nb = Notebook::new_text_document(title, folder);
            let file = self.root.join(format!("{}.{NATIVE_EXT}", nb.id));
            save_notes_archive(&file, &nb, &NotebookAssets::default()).unwrap();
            self.lib.notebooks.push(build_notebook_meta(&nb, 1));
            nb.id
        }

        fn settle(&mut self) -> usize {
            settle(&self.root, &mut self.lib, |_| false)
        }

        fn follow(&mut self) -> News {
            let cache = self.dir.path().join("places.json");
            let seen = look(&self.root, &cache, &expected(&self.lib));
            follow(&self.root, &mut self.lib, seen)
        }

        fn files(&self) -> Vec<String> {
            walk(&self.root).into_iter().map(|f| f.0).collect()
        }

        fn rename(&self, from: &str, to: &str) {
            let to = self.root.join(to);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::rename(self.root.join(from), to).unwrap();
        }

        fn get(&self, id: Uuid) -> &NotebookMeta {
            self.lib.notebooks.iter().find(|n| n.id == id).unwrap()
        }
    }

    #[test]
    fn only_old_unfinished_files_are_cleared_away() {
        let day = |d: u64| Some(std::time::Duration::from_secs(d * 24 * 3600));
        assert!(is_left_over(".tmp7V7WWR", day(2)));
        assert!(!is_left_over(".tmp7V7WWR", day(0)));
        assert!(!is_left_over(".tmp7V7WWR", None));
        for own in [".tmp", ".tmpnotes", ".tmp-draft", "tmp7V7WWR", ".tmp7V.WWR"] {
            assert!(!is_left_over(own, day(9)), "{own}");
        }
    }

    #[test]
    fn names_work_on_every_system() {
        for (name, plain) in [
            ("Lecture 4", "Lecture 4"),
            ("Physics: waves / light?", "Physics- waves - light"),
            ("  .hidden. ", "hidden"),
            ("con", "con_"),
            ("COM1.txt", "COM1.txt_"),
            ("Console", "Console"),
            ("???", "Untitled"),
            ("Übung 数学", "Übung 数学"),
        ] {
            assert_eq!(plain_name(name), plain);
        }
        assert_eq!(plain_name(&"ä".repeat(300)).chars().count(), LONGEST);
        assert!(is_named("A (2)", "A") && !is_named("A (b)", "A") && !is_named("AB", "A"));
    }

    #[test]
    fn old_files_get_names_and_keep_up_with_the_library() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        let bio = Folder::new("Biology", None);
        let cells = Folder::new("Cells", Some(bio.id));
        let (bio_id, cells_id) = (bio.id, cells.id);
        d.lib.folders = vec![bio, cells];
        let a = d.old("Lecture 4", Some(cells_id));
        let b = d.old("lecture 4", Some(cells_id));
        let c = d.old("Loose", None);
        assert_eq!(d.settle(), 3);
        assert_eq!(
            d.files(),
            [
                "Biology/Cells/Lecture 4.notesysnote",
                "Biology/Cells/lecture 4 (2).notesysnote",
                "Loose.notesysnote",
            ]
        );
        assert_eq!(d.settle(), 0);
        assert_eq!(id_at(&of(&d.root, a).unwrap()), Some(a));

        d.lib.folders[1].name = "Cells & more".into();
        d.lib.notebooks[1].title = "Lecture 5".into();
        d.lib.notebooks[2].trashed = true;
        assert_eq!(d.settle(), 3);
        assert_eq!(
            d.files(),
            [
                ".trash/Loose.notesysnote",
                "Biology/Cells & more/Lecture 4.notesysnote",
                "Biology/Cells & more/Lecture 5.notesysnote",
            ]
        );
        assert!(!d.root.join("Biology/Cells").exists());
        assert!(d.follow().is_empty());
        let _ = (b, c, bio_id);
    }

    #[test]
    fn what_happens_in_the_explorer_happens_in_the_library() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        let (a, b) = (d.old("One", None), d.old("Two", None));
        d.settle();
        assert!(d.follow().is_empty());
        d.rename("One.notesysnote", "School/Maths/One.notesysnote");
        d.rename("Two.notesysnote", "Second.notesysnote");
        let news = d.follow();
        assert_eq!((news.moved, news.added.len()), (1, 0));
        assert_eq!(news.renamed, [(b, "Second".to_owned())]);
        let folder = d.get(a).folder_id;
        assert_eq!(folder_path_names(&d.lib, folder), ["School", "Maths"]);
        assert_eq!(d.settle(), 0);

        // A copy is a notebook of its own, and so is a file from somewhere else.
        std::fs::copy(
            d.root.join("Second.notesysnote"),
            d.root.join("Second - Copy.notesysnote"),
        )
        .unwrap();
        let nb = Notebook::new_text_document("Inside", None);
        let file = d.root.join("School/From a friend.notesysnote");
        save_notes_archive(&file, &nb, &NotebookAssets::default()).unwrap();
        let news = d.follow();
        assert_eq!(news.added.len(), 2);
        assert_eq!(d.lib.notebooks.len(), 4);
        assert_eq!(d.get(nb.id).title, "From a friend");
        assert_eq!(
            folder_path_names(&d.lib, d.get(nb.id).folder_id),
            ["School"]
        );
        assert_eq!(d.get(b).title, "Second");
        assert!(d.lib.notebooks.iter().any(|n| n.title == "Second - Copy"));
        assert_eq!(d.settle(), 0);
        assert!(d.follow().is_empty());

        // Gone for a moment, as when a cloud drive is not there yet: nothing is forgotten.
        let away = d.dir.path().join("away");
        std::fs::rename(&d.root, &away).unwrap();
        assert!(d.follow().is_empty());
        d.settle();
        assert_eq!(d.lib.notebooks.len(), 4);
        let _ = std::fs::remove_dir_all(&d.root);
        std::fs::rename(&away, &d.root).unwrap();
        assert!(d.follow().is_empty());
    }

    #[test]
    fn a_file_in_use_and_an_old_look_change_nothing() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        let a = d.old("One", None);
        assert_eq!(settle(&d.root, &mut d.lib, |id| id == a), 0);
        let held = hold();
        assert_eq!(d.settle(), 0);
        assert_eq!(d.files(), [format!("{a}.{NATIVE_EXT}")]);
        drop(held);
        let cache = d.dir.path().join("places.json");
        let old = look(&d.root, &cache, &expected(&d.lib));
        assert_eq!(d.settle(), 1);
        assert!(follow(&d.root, &mut d.lib, old).is_empty());
        assert_eq!(d.get(a).file.as_deref(), Some("One.notesysnote"));
    }

    #[test]
    fn a_locked_file_is_found_again_and_a_list_cannot_lead_outside() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        let a = d.old("Diary", None);
        d.settle();
        let file = d.root.join("Diary.notesysnote");
        let params = super::super::lock::KdfParams::TEST;
        super::super::archive::lock_notes_archive_with(&file, "example", params).unwrap();
        d.lib.notebooks[0].locked = true;
        assert!(d.follow().is_empty());
        d.rename("Diary.notesysnote", "Private/Mine.notesysnote");
        assert_eq!(d.follow().renamed, [(a, "Mine".to_owned())]);
        assert_eq!(
            of(&d.root, a).unwrap(),
            d.root.join("Private/Mine.notesysnote")
        );

        d.lib.notebooks[0].file = Some("../../x.notesysnote".into());
        forget(&d.root, a);
        learn(&d.root, &d.lib);
        assert_eq!(of(&d.root, a), None);
    }

    #[test]
    fn a_file_named_after_its_id_keeps_the_title_inside() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        let id = d.old("Plan", None);
        d.lib.notebooks.clear();
        assert_eq!(d.follow().added, [id]);
        assert_eq!(d.get(id).title, "Plan");
        d.settle();
        assert_eq!(d.files(), ["Plan.notesysnote"]);
    }

    #[test]
    fn a_new_notebook_has_its_name_from_the_start() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Desk::new();
        d.old("Plan", None);
        d.settle();
        let nb = Notebook::new_text_document("Plan", None);
        d.lib.notebooks.push(build_notebook_meta(&nb, 0));
        name_new(&d.root, &mut d.lib, nb.id);
        let file = of(&d.root, nb.id).unwrap();
        assert_eq!(file, d.root.join("Plan (2).notesysnote"));
        save_notes_archive(&file, &nb, &NotebookAssets::default()).unwrap();
        assert_eq!(d.settle(), 0);
        assert!(d.follow().is_empty());
    }
}
