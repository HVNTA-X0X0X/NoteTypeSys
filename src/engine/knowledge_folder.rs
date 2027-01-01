//! Knowledge as a folder of Markdown files that stays in step both ways.
//!
//! A thread owns the folder: it looks for changes every two seconds, reads them and writes what it
//! is told to. The pages themselves are only touched on the thread of the app, in [`Folder::poll`].
//! For every page the last common version is remembered as a hash, so it is known on which side
//! something has changed. When both sides have, both versions are kept. No file is ever deleted: it
//! moves to `.trash` in the folder.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, UNIX_EPOCH};

use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use super::knowledge_blocks as blocks;
use super::knowledge_inline::{extra_files, page_paths};
use super::knowledge_journal as journal;
use super::knowledge_standalone::{
    KnowledgeNote, KnowledgeSpace, NotionBlock, NotionBlockKind, Page,
};
use super::knowledge_text::{common, merged};
use super::knowledge_vault as vault;

const LOOK: Duration = Duration::from_secs(2);
/// A folder that takes long to look at is looked at less often, but an edit made in another program
/// never waits longer than this.
const LOOK_LATEST: Duration = Duration::from_secs(16);
/// A file that was written to this recently may not be finished.
const FRESH_MS: u64 = 400;
const MAX_FILES: usize = 200_000;
const MAX_PAGE: u64 = 32 * 1024 * 1024;
const BIN: &str = ".trash";

/// Adaptive pause between scans so large trees stay gentle while small folders remain responsive.
fn scan_pause(elapsed: Duration) -> Duration {
    (elapsed * 10).clamp(LOOK, LOOK_LATEST)
}

fn page_within_limit(size: u64) -> bool {
    size <= MAX_PAGE
}

/// Size and time of a file, which tell cheaply that it is the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Sig {
    ms: u64,
    size: u64,
}

fn sig(path: &Path) -> Option<Sig> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Sig {
        ms: t.as_millis() as u64,
        size: m.len(),
    })
}

fn hash(text: &[u8]) -> String {
    format!("{:x}", Sha256::digest(text))
}

/// The last version that a page and its file had in common.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Pair {
    /// Path in the folder, with `/`.
    file: String,
    sig: Sig,
    file_hash: String,
    page_hash: String,
    /// Where the page wanted its file to be. When this changes, the file moves.
    place: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    path: PathBuf,
    pages: BTreeMap<Uuid, Pair>,
    /// Databases and canvases, which are only written.
    extras: BTreeMap<String, String>,
    /// Those that had to make way for a file of another app, and where they are.
    moved: BTreeMap<String, String>,
}

/// A file with something new in it.
#[derive(Clone, Debug)]
struct Seen {
    file: String,
    sig: Sig,
    hash: String,
    /// The text, with links and pictures in the form this app uses.
    text: String,
}

#[derive(Debug, Default)]
struct Look {
    changed: Vec<Seen>,
    gone: Vec<String>,
}

#[derive(Clone, Debug)]
enum Job {
    Page {
        page: Uuid,
        file: String,
        text: String,
        /// What the file held when it was last read; none if there was no file.
        was: Option<String>,
        /// How the page writes itself, now and when it was last the same as its file.
        page_hash: String,
        page_was: Option<String>,
        place: String,
    },
    Move {
        page: Uuid,
        from: String,
        to: String,
    },
    Bin {
        file: String,
        was: String,
    },
    Extra {
        /// Where it wants to be, which is also its name in the state.
        place: String,
        file: String,
        text: String,
        was: Option<String>,
    },
}

#[derive(Debug)]
enum Done {
    Page {
        page: Uuid,
        pair: Pair,
    },
    Moved {
        page: Uuid,
        file: String,
        place: String,
        sig: Sig,
    },
    Extra {
        place: String,
        file: String,
        hash: String,
    },
}

enum Told {
    Look(Look),
    Done(Vec<Done>),
    Trouble(String),
}

// ------------------------------------------------------------------------------------------------
// The folder's side
// ------------------------------------------------------------------------------------------------

struct Disk {
    root: PathBuf,
    known: HashMap<String, Sig>,
    /// Files that were not there at the last look. A program that syncs may take a file away and
    /// put its new version there a moment later.
    missing: HashSet<String>,
}

/// All files, as paths with `/`. Hidden folders, such as those of other apps, are left alone.
fn walk(root: &Path) -> std::io::Result<Vec<(String, Sig)>> {
    walk_all(root).map(|w| w.0)
}

/// The files, and the folders that could not be read just now.
fn walk_all(root: &Path) -> std::io::Result<(Vec<(String, Sig)>, Vec<String>)> {
    let mut shut = Vec::new();
    let mut out = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, at)) = dirs.pop() {
        let list = match std::fs::read_dir(&dir) {
            Ok(l) => l,
            Err(e) if at.is_empty() => return Err(e),
            Err(_) => {
                shut.push(at);
                continue;
            }
        };
        for entry in list.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let rel = format!("{at}{name}");
            if kind.is_dir() {
                // The library itself may be kept in the vault. It is not part of Knowledge.
                if name == crate::model::storage::FOLDER
                    && entry.path().join("library_index.json").is_file()
                {
                    continue;
                }
                dirs.push((entry.path(), format!("{rel}/")));
            } else if kind.is_file()
                && let Some(s) = sig(&entry.path())
            {
                out.push((rel, s));
                if out.len() > MAX_FILES {
                    return Err(std::io::Error::other("there are too many files in it"));
                }
            }
        }
    }
    Ok((out, shut))
}

fn is_page(file: &str) -> bool {
    file.to_lowercase().ends_with(".md")
}

impl Disk {
    fn look(&mut self) -> std::io::Result<Look> {
        let (files, shut) = walk_all(&self.root)?;
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let mut look = Look::default();
        let there: HashSet<&str> = files.iter().map(|f| f.0.as_str()).collect();
        // What lies in a folder that cannot be read is not gone.
        let missing: HashSet<String> = self
            .known
            .keys()
            .filter(|k| !there.contains(k.as_str()) && !shut.iter().any(|d| k.starts_with(d)))
            .cloned()
            .collect();
        // Until it is sure what is gone, new files wait: one of them may be a page that moved.
        let unsure = missing.iter().any(|m| !self.missing.contains(m));
        let mut index = None;
        for (file, sig) in files.iter().filter(|f| is_page(&f.0)) {
            let old = self.known.get(file);
            if old == Some(sig)
                || (old.is_none() && unsure)
                || !page_within_limit(sig.size)
                || now.saturating_sub(sig.ms) < FRESH_MS
            {
                continue;
            }
            // A file another app holds open is read the next time.
            let Ok(bytes) = std::fs::read(self.root.join(file)) else {
                continue;
            };
            let index = index
                .get_or_insert_with(|| vault::Index::of_folder(files.iter().map(|f| f.0.as_str())));
            let text = String::from_utf8_lossy(&bytes);
            let dir = file.rsplit_once('/').map_or("", |d| d.0);
            let mut store = |name: &str| self.keep(name);
            look.changed.push(Seen {
                file: file.clone(),
                sig: *sig,
                hash: hash(&bytes),
                text: vault::localized(&text, dir, index, &mut store),
            });
        }
        look.gone = missing.intersection(&self.missing).cloned().collect();
        look.gone.sort();
        self.missing = missing;
        for s in &look.changed {
            self.known.insert(s.file.clone(), s.sig);
        }
        for g in &look.gone {
            self.known.remove(g);
        }
        Ok(look)
    }

    /// Copy a picture or another file of the folder into the app, if it is not there already.
    fn keep(&self, name: &str) -> Option<String> {
        if let Some(own) = name.strip_prefix(blocks::LINK_DIR)
            && blocks::stored_file(own).is_some_and(|f| f.exists())
        {
            return Some(own.to_owned());
        }
        blocks::store_once(&self.root.join(name)).ok()
    }

    fn free(&self, file: &str) -> String {
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, "md"));
        std::iter::once(file.to_owned())
            .chain((2..).map(|i| format!("{stem} {i}.{ext}")))
            .find(|f| !self.root.join(f).exists())
            .unwrap_or_default()
    }

    fn write(&self, file: &str, text: &str) -> Result<Sig, String> {
        let path = self.root.join(file);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        super::atomic_save::write_atomic_checked(&path, text.as_bytes(), None)?;
        sig(&path).ok_or_else(|| "the file cannot be read back".to_owned())
    }

    fn bin(&self, file: &str) -> std::io::Result<()> {
        let name = file.rsplit('/').next().unwrap_or(file);
        let dir = self.root.join(BIN);
        std::fs::create_dir_all(&dir)?;
        let to = self.free(&format!("{BIN}/{name}"));
        std::fs::rename(self.root.join(file), self.root.join(to))?;
        self.tidy(file);
        Ok(())
    }

    /// Remove the folders that a moved file has left empty.
    fn tidy(&self, file: &str) {
        let mut at = file;
        while let Some((dir, _)) = at.rsplit_once('/') {
            // This only works on an empty folder.
            if std::fs::remove_dir(self.root.join(dir)).is_err() {
                break;
            }
            at = dir;
        }
    }

    fn holds(&self, file: &str) -> Option<String> {
        std::fs::read(self.root.join(file)).ok().map(|b| hash(&b))
    }

    /// `text` written into the file as its author left it, so that only what has changed on the
    /// page changes there. All of `text` if the result would not read as the same page.
    fn in_place(&self, file: &str, page_was: Option<&str>, text: String) -> String {
        let (Ok(bytes), Ok(files)) = (std::fs::read(self.root.join(file)), walk(&self.root)) else {
            return text;
        };
        let Ok(own) = String::from_utf8(bytes) else {
            return text;
        };
        let index = vault::Index::of_folder(files.iter().map(|f| f.0.as_str()));
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let stem = name.rsplit_once('.').map_or(name, |n| n.0);
        // A page is read in one way when it is new and in another when its file has changed.
        // The hash says which; if neither fits, such as after an update of the app, both are tried.
        for (fresh, sure) in [(true, true), (false, true), (true, false), (false, false)] {
            let read = |text: &str| {
                let text = vault::localized(text, dir, &index, &mut |n| self.keep(n));
                as_page(stem, &text, fresh)
            };
            let base = read(&own);
            if sure && page_was.is_some_and(|h| h != hash(base.to_plain_markdown().as_bytes())) {
                continue;
            }
            let new = merged(&own, &base.to_folder_markdown(), &text);
            if read(&new).to_plain_markdown() == read(&text).to_plain_markdown() {
                return new;
            }
        }
        text
    }

    fn run(&mut self, job: Job) -> Result<Option<Done>, String> {
        match job {
            Job::Page {
                page,
                file,
                mut text,
                was,
                page_hash,
                page_was,
                place,
            } => {
                let have = self.holds(&file);
                if have.is_some() && have == was {
                    text = self.in_place(&file, page_was.as_deref(), text);
                }
                let new = hash(text.as_bytes());
                if have.is_some() && have != was && have.as_ref() != Some(&new) {
                    // It has changed in the meantime; the next look finds it.
                    self.known.remove(&file);
                    return Ok(None);
                }
                let sig = match have {
                    Some(h) if h == new => sig(&self.root.join(&file)).unwrap_or_default(),
                    _ => self.write(&file, &text)?,
                };
                for name in blocks::linked_files(&text) {
                    let to = self.root.join(blocks::LINK_DIR).join(name);
                    if let Some(from) = blocks::stored_file(name).filter(|f| f.exists())
                        && !to.exists()
                    {
                        let _ = std::fs::create_dir_all(self.root.join(blocks::LINK_DIR));
                        std::fs::copy(from, to).map_err(|e| e.to_string())?;
                    }
                }
                self.known.insert(file.clone(), sig);
                Ok(Some(Done::Page {
                    page,
                    pair: Pair {
                        file,
                        sig,
                        file_hash: new,
                        page_hash,
                        place,
                    },
                }))
            }
            Job::Move { page, from, to } => {
                // On Windows a name that only changes its case is still the same file.
                let file = if from.to_lowercase() == to.to_lowercase() {
                    to.clone()
                } else {
                    self.free(&to)
                };
                let path = self.root.join(&file);
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                std::fs::rename(self.root.join(&from), &path).map_err(|e| e.to_string())?;
                self.tidy(&from);
                self.known.remove(&from);
                let sig = sig(&path).unwrap_or_default();
                self.known.insert(file.clone(), sig);
                Ok(Some(Done::Moved {
                    page,
                    file,
                    place: to,
                    sig,
                }))
            }
            Job::Bin { file, was } => {
                if self.holds(&file) == Some(was) {
                    self.bin(&file).map_err(|e| e.to_string())?;
                }
                self.known.remove(&file);
                Ok(None)
            }
            Job::Extra {
                place,
                file,
                text,
                was,
            } => {
                let new = hash(text.as_bytes());
                let have = self.holds(&file);
                // What another app has written there stays; ours goes beside it.
                let path = if have.is_some() && have != was && have.as_ref() != Some(&new) {
                    self.free(&file)
                } else {
                    file.clone()
                };
                if path != file || have.as_ref() != Some(&new) {
                    self.write(&path, &text)?;
                }
                Ok(Some(Done::Extra {
                    place,
                    file: path,
                    hash: new,
                }))
            }
        }
    }
}

fn watch(mut disk: Disk, asks: &Receiver<Vec<Job>>, told: &Sender<Told>, wake: &dyn Fn()) {
    let mut first = true;
    let mut trouble = false;
    loop {
        let begun = std::time::Instant::now();
        let looked = disk.look();
        let pause = scan_pause(begun.elapsed());
        let news = match looked {
            Ok(l) if first || !l.changed.is_empty() || !l.gone.is_empty() => {
                first = false;
                trouble = false;
                Some(Told::Look(l))
            }
            Ok(_) if trouble => {
                trouble = false;
                Some(Told::Look(Look::default()))
            }
            Ok(_) => None,
            Err(_) if trouble => None,
            Err(e) => {
                trouble = true;
                Some(Told::Trouble(format!("The folder cannot be read: {e}")))
            }
        };
        if let Some(n) = news {
            if told.send(n).is_err() {
                return;
            }
            wake();
        }
        match asks.recv_timeout(pause) {
            Ok(jobs) => {
                let mut done = Vec::new();
                let mut failed = None;
                for job in jobs {
                    match disk.run(job) {
                        Ok(d) => done.extend(d),
                        Err(e) => failed = Some(e),
                    }
                }
                let all = [
                    Some(Told::Done(done)),
                    failed.map(|e| Told::Trouble(format!("A file could not be written: {e}"))),
                ];
                for t in all.into_iter().flatten() {
                    if told.send(t).is_err() {
                        return;
                    }
                }
                wake();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

// ------------------------------------------------------------------------------------------------
// The pages' side
// ------------------------------------------------------------------------------------------------

/// Something of a block that its Markdown shows, to find it again in an edited file.
fn shown(b: &NotionBlock) -> Vec<NotionBlock> {
    let mut n = KnowledgeNote {
        blocks: vec![NotionBlock {
            indent: 0,
            ..b.clone()
        }],
        ..KnowledgeNote::default()
    };
    n.sync_body_from_blocks();
    vault::blocks_from_markdown(&n.body)
}

fn alike(a: &NotionBlock, b: &NotionBlock) -> bool {
    a.kind == b.kind && a.text == b.text && a.details == b.details && a.table_rows == b.table_rows
}

/// The lines of an edited file as blocks. A line that is still there keeps its block with all that
/// Markdown cannot say, and one that was changed keeps its identity, for cards and links to it.
fn edited(old: &[NotionBlock], new: Vec<NotionBlock>) -> Vec<NotionBlock> {
    let parts: Vec<Vec<NotionBlock>> = old.iter().map(shown).collect();
    let flat: Vec<(usize, NotionBlock)> = parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.iter().cloned().map(move |b| (i, b)))
        .collect();
    let pairs = common(flat.len(), new.len(), |a, b| alike(&flat[a].1, &new[b]));
    let mut hits = vec![0; old.len()];
    let mut from: Vec<Option<usize>> = vec![None; new.len()];
    for (a, b) in &pairs {
        hits[flat[*a].0] += 1;
        from[*b] = Some(flat[*a].0);
    }
    let whole = |i: usize| hits[i] == parts[i].len();
    let mut used = vec![false; old.len()];
    for f in from.iter().flatten() {
        used[*f] = true;
    }
    // Changed lines take the identity of the line that stood in their place.
    let mut next = 0;
    let mut id = vec![None; new.len()];
    for (j, f) in from.iter().enumerate() {
        match f {
            Some(i) => next = i + 1,
            None if next < old.len() && !used[next] && !parts[next].is_empty() => {
                used[next] = true;
                id[j] = Some(old[next].id);
                next += 1;
            }
            None => {}
        }
    }
    let mut out = Vec::with_capacity(new.len());
    let silent = |out: &mut Vec<NotionBlock>, mut i: usize| {
        while i < old.len() && parts[i].is_empty() {
            out.push(old[i].clone());
            i += 1;
        }
    };
    silent(&mut out, 0);
    let mut last = None;
    for (j, b) in new.into_iter().enumerate() {
        match from[j] {
            Some(i) if whole(i) => {
                if last != Some(i) {
                    out.push(NotionBlock {
                        indent: b.indent,
                        checked: if parts[i].len() == 1 && b.checked != parts[i][0].checked {
                            b.checked
                        } else {
                            old[i].checked
                        },
                        ..old[i].clone()
                    });
                }
                last = Some(i);
                if from.get(j + 1).copied().flatten() != Some(i) {
                    silent(&mut out, i + 1);
                }
            }
            _ => out.push(NotionBlock {
                id: id[j].unwrap_or(b.id),
                ..b
            }),
        }
    }
    blocks::settle(&mut out);
    out
}

/// A file as the page that it becomes, without a place among the others.
fn as_page(stem: &str, text: &str, fresh: bool) -> KnowledgeNote {
    let mut ks = KnowledgeSpace::empty();
    let id = vault::add_markdown_page(&mut ks, stem, if fresh { text } else { "" }, None);
    let at = ks.notes.iter().position(|n| n.id == id).unwrap_or_default();
    let mut note = ks.notes.swap_remove(at).take();
    if !fresh {
        update(&mut note, text);
    }
    note
}

fn update(note: &mut KnowledgeNote, text: &str) {
    note.push_snapshot();
    let (front, body) = vault::front_matter(text);
    // Tables of calculating sheets are written below the page and are not part of its text.
    let tail = note.sheets_markdown();
    let body = if tail.is_empty() {
        body
    } else {
        body.strip_suffix(tail.as_str()).unwrap_or(body)
    };
    if let Some(t) = front.title {
        note.title = t;
    }
    note.tags = front.tags;
    let empty = note.properties.iter().filter(|p| p.1.trim().is_empty());
    let mut properties: BTreeMap<String, String> =
        empty.map(|(k, v)| (k.clone(), v.clone())).collect();
    properties.extend(front.properties);
    note.properties = properties;
    let mut new = vault::blocks_from_markdown(body);
    if new.is_empty() {
        new.push(NotionBlock::default());
    }
    note.blocks = edited(&note.blocks, new);
    note.sync_body_from_blocks();
    note.updated_at = Utc::now();
}

/// What the last round has changed among the pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub added: usize,
    pub changed: usize,
    pub binned: usize,
    pub conflicts: usize,
}

struct Watch {
    asks: Sender<Vec<Job>>,
    told: Receiver<Told>,
}

#[derive(Default)]
pub struct Folder {
    state: State,
    watch: Option<Watch>,
    /// The folder has been read once, so what is missing there can be written.
    ready: bool,
    waiting: bool,
    pages_changed: bool,
    trouble: Option<String>,
    texts: Texts,
}

fn state_path() -> PathBuf {
    crate::model::archive::app_data_dir().join("knowledge_folder.json")
}

impl Folder {
    /// The folder that was chosen earlier, if there is one.
    pub fn load(wake: impl Fn() + Send + 'static) -> Self {
        let state: State = std::fs::read(state_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut me = Self {
            state,
            ..Self::default()
        };
        if me.is_on() {
            me.open(wake);
        }
        me
    }

    pub fn is_on(&self) -> bool {
        !self.state.path.as_os_str().is_empty()
    }

    pub fn path(&self) -> &Path {
        &self.state.path
    }

    /// One line about how things stand.
    pub fn status(&self) -> String {
        match &self.trouble {
            Some(t) => t.clone(),
            None if !self.ready => "Reading the folder\u{2026}".into(),
            None if self.waiting => "Writing\u{2026}".into(),
            None => match self.state.pages.len() {
                1 => "1 page is in step".into(),
                n => format!("{n} pages are in step"),
            },
        }
    }

    /// Start with a folder. What is in it already becomes pages, too.
    pub fn choose(&mut self, path: PathBuf, wake: impl Fn() + Send + 'static) {
        *self = Self {
            state: State {
                path,
                ..State::default()
            },
            ..Self::default()
        };
        self.open(wake);
        self.save();
    }

    /// Stop. The files stay where they are.
    pub fn stop(&mut self) {
        *self = Self::default();
        let _ = std::fs::remove_file(state_path());
    }

    fn open(&mut self, wake: impl Fn() + Send + 'static) {
        let disk = Disk {
            missing: HashSet::new(),
            root: self.state.path.clone(),
            known: self
                .state
                .pages
                .values()
                .map(|p| (p.file.clone(), p.sig))
                .collect(),
        };
        let (asks, jobs) = channel();
        let (tell, told) = channel();
        let run = move || watch(disk, &jobs, &tell, &wake);
        let thread = std::thread::Builder::new().name("knowledge-folder".into());
        if let Err(e) = thread.spawn(run) {
            self.trouble = Some(e.to_string());
        }
        self.watch = Some(Watch { asks, told });
        self.pages_changed = true;
    }

    fn save(&self) {
        if let Ok(b) = serde_json::to_vec(&self.state)
            && let Err(e) = super::atomic_save::write_atomic_checked(&state_path(), &b, None)
        {
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("could not save the state of the folder: {e}"),
            );
        }
    }

    /// Pages have been written to since the last call of `poll`.
    pub fn pages_changed(&mut self) {
        self.pages_changed = true;
    }

    /// Bring in what the folder has reported and send off what the pages have. `quiet` is whether
    /// nobody is typing.
    pub fn poll(&mut self, ks: &mut KnowledgeSpace, quiet: bool) -> Option<News> {
        self.watch.as_ref()?;
        let mut news = None;
        while quiet || !self.ready {
            let Some(told) = self.watch.as_ref().and_then(|w| w.told.try_recv().ok()) else {
                break;
            };
            match told {
                Told::Look(look) => {
                    self.trouble = None;
                    if !look.changed.is_empty() || !look.gone.is_empty() {
                        match take(ks, &mut self.state, &mut self.texts, look) {
                            Ok(n) => news = Some(n),
                            Err(e) => {
                                // Wait for the user; what is left of the folder is not touched.
                                self.trouble = Some(e);
                                self.watch = None;
                                return news;
                            }
                        }
                    }
                    self.ready = true;
                    self.pages_changed = true;
                    self.save();
                }
                Told::Done(done) => {
                    self.waiting = false;
                    for d in done {
                        self.note_done(d);
                    }
                    self.save();
                }
                Told::Trouble(t) => {
                    self.trouble = Some(t);
                    self.waiting = false;
                }
            }
        }
        if quiet && self.ready && !self.waiting && std::mem::take(&mut self.pages_changed) {
            let jobs = give(ks, &mut self.state, &mut self.texts);
            if !jobs.is_empty()
                && let Some(w) = &self.watch
            {
                self.waiting = w.asks.send(jobs).is_ok();
            }
        }
        news
    }

    fn note_done(&mut self, d: Done) {
        match d {
            Done::Page { page, pair } => {
                self.state.pages.insert(page, pair);
            }
            Done::Moved {
                page,
                file,
                place,
                sig,
            } => {
                if let Some(p) = self.state.pages.get_mut(&page) {
                    p.file = file;
                    p.place = place;
                    p.sig = sig;
                }
            }
            Done::Extra { place, file, hash } => {
                if place == file {
                    self.state.moved.remove(&place);
                } else {
                    self.state.moved.insert(place.clone(), file);
                }
                self.state.extras.insert(place, hash);
            }
        }
    }
}

/// Hashes of the pages' files, with a quick mark of the page to spare writing it out again.
type Texts = HashMap<Uuid, (u64, String)>;

fn mark(n: &KnowledgeNote) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = rustc_hash::FxHasher::default();
    (&n.title, &n.tags, &n.properties, &n.body).hash(&mut h);
    for s in &n.sheets {
        (&s.title, &s.headers, &s.rows).hash(&mut h);
    }
    h.finish()
}

fn page_hash(texts: &mut Texts, n: &KnowledgeNote) -> String {
    let at = mark(n);
    if let Some((t, h)) = texts.get(&n.id)
        && *t == at
    {
        return h.clone();
    }
    let h = hash(n.to_plain_markdown().as_bytes());
    texts.insert(n.id, (at, h.clone()));
    h
}

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// The page that a folder stands for, which is made when there is none.
fn parent_of(ks: &mut KnowledgeSpace, state: &State, dir: &str) -> Option<Uuid> {
    let mut parent = None;
    let mut at = String::new();
    for part in dir.split('/').filter(|p| !p.is_empty()) {
        if !at.is_empty() {
            at.push('/');
        }
        at.push_str(part);
        let own = format!("{at}.md").to_lowercase();
        let paired = state
            .pages
            .iter()
            .find(|(_, p)| p.file.to_lowercase() == own)
            .map(|(id, _)| *id);
        let by_name = || {
            let live = ks.notes.iter().filter(|n| !n.trashed);
            let mut same = live.filter(|n| n.parent_id == parent);
            same.find(|n| n.title.eq_ignore_ascii_case(part))
                .map(|n| n.id)
        };
        parent = Some(match paired.or_else(by_name) {
            Some(id) => id,
            None => vault::add_markdown_page(ks, part, "", parent),
        });
    }
    parent
}

fn add(ks: &mut KnowledgeSpace, state: &mut State, texts: &mut Texts, s: &Seen, extra: &str) {
    let (dir, name) = s.file.rsplit_once('/').unwrap_or(("", &s.file));
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    let id = if journal::is_folder(dir) && journal::parse_title(stem).is_some() {
        let id = vault::add_markdown_page(ks, stem, &s.text, None);
        journal::adopt_page(ks, id);
        id
    } else {
        let parent = parent_of(ks, state, dir);
        vault::add_markdown_page(ks, stem, &s.text, parent)
    };
    if let Some(n) = ks.notes.iter_mut().find(|n| n.id == id) {
        if !extra.is_empty() {
            // Both versions are kept. This one gets a file of its own.
            n.title.push_str(extra);
            return;
        }
        let page_hash = page_hash(texts, n);
        let pair = Pair {
            file: s.file.clone(),
            sig: s.sig,
            file_hash: s.hash.clone(),
            page_hash,
            place: String::new(),
        };
        state.pages.insert(id, pair);
    }
}

/// Bring what has happened in the folder to the pages.
fn take(
    ks: &mut KnowledgeSpace,
    state: &mut State,
    texts: &mut Texts,
    mut look: Look,
) -> Result<News, String> {
    let mut news = News::default();
    let owner = |state: &State, file: &str| {
        let file = file.to_lowercase();
        let mut all = state.pages.iter();
        all.find(|(_, p)| p.file.to_lowercase() == file)
            .map(|(id, _)| *id)
    };
    // A file that is gone here and there again under another name was moved.
    look.gone.retain(|gone| {
        let Some(id) = owner(state, gone) else {
            return false;
        };
        let was = state.pages[&id].file_hash.clone();
        let Some(i) = look
            .changed
            .iter()
            .position(|c| c.hash == was && owner(state, &c.file).is_none())
        else {
            return true;
        };
        let to = look.changed.remove(i);
        let (dir, name) = to.file.rsplit_once('/').unwrap_or(("", &to.file));
        let stem = name.rsplit_once('.').map_or(name, |n| n.0).to_owned();
        let parent = parent_of(ks, state, dir);
        let old = state.pages[&id].file.clone();
        let renamed = old.rsplit('/').next() != Some(name);
        let before = page_hash_of(ks, texts, id);
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == id) {
            if n.journal_day().is_none() {
                n.parent_id = parent.filter(|p| *p != id);
            }
            if renamed {
                let title = std::mem::replace(&mut n.title, stem.clone());
                n.updated_at = Utc::now();
                vault::rename_links(ks, id, &title, &stem);
            }
        }
        ks.dirty = true;
        news.changed += 1;
        let after = page_hash_of(ks, texts, id);
        if let Some(p) = state.pages.get_mut(&id) {
            p.file = to.file;
            p.sig = to.sig;
            p.place = String::new();
            // The new title in the page is no reason to write the file again.
            if before.as_ref() == Some(&p.page_hash) {
                p.page_hash = after.unwrap_or_default();
            }
        }
        false
    });
    let total = state.pages.len();
    if look.gone.len() > 5 && look.gone.len() * 2 > total {
        return Err(format!(
            "{} of {total} files are missing. Nothing was changed in the app. Choose the folder \
             again to go on.",
            look.gone.len()
        ));
    }
    // Outer folders first, so that a page is there before those inside it.
    look.changed
        .sort_by_key(|c| (c.file.matches('/').count(), c.file.clone()));
    let paths: HashMap<String, Uuid> = page_paths(ks)
        .into_iter()
        .map(|(id, p)| (slashes(&p).to_lowercase(), id))
        .collect();
    let stamp = Local::now().format(" (from the folder, %-d %b %H.%M)");
    for s in &look.changed {
        let known = owner(state, &s.file);
        let page = known.or_else(|| {
            let id = *paths.get(&s.file.to_lowercase())?;
            (!state.pages.contains_key(&id)).then_some(id)
        });
        let live = |n: &&Page| Some(n.id) == page && !n.trashed;
        let Some(n) = ks.notes.iter().find(live) else {
            // New, or its page was thrown away but the file was written to since.
            if let Some(id) = known {
                if state.pages[&id].file_hash == s.hash {
                    continue;
                }
                state.pages.remove(&id);
            }
            add(ks, state, texts, s, "");
            news.added += 1;
            continue;
        };
        let id = n.id;
        let now = page_hash(texts, n);
        let pair = state.pages.get(&id);
        let page_same = pair.is_some_and(|p| p.page_hash == now);
        let file_same = pair.is_some_and(|p| p.file_hash == s.hash);
        // The same words in another hand are no conflict.
        let agree = !file_same
            && !page_same
            && [true, false].into_iter().any(|fresh| {
                as_page(&n.title, &s.text, fresh).to_plain_markdown() == n.to_plain_markdown()
            });
        let mut next = pair.cloned().unwrap_or_default();
        next.file.clone_from(&s.file);
        next.sig = s.sig;
        next.file_hash.clone_from(&s.hash);
        if file_same || agree || now == s.hash {
            if agree || now == s.hash {
                next.page_hash = now;
            }
        } else if page_same {
            if let Some(n) = ks.notes.iter_mut().find(|n| n.id == id) {
                let title = n.title.clone();
                update(n, &s.text);
                next.page_hash = page_hash(texts, n);
                let new = n.title.clone();
                if new != title {
                    vault::rename_links(ks, id, &title, &new);
                }
            }
            ks.dirty = true;
            news.changed += 1;
        } else {
            add(ks, state, texts, s, &stamp.to_string());
            // The page is written over the file, whose version now has a page of its own.
            next.page_hash.clear();
            news.conflicts += 1;
        }
        state.pages.insert(id, next);
    }
    for gone in &look.gone {
        let Some(id) = owner(state, gone) else {
            continue;
        };
        let same = page_hash_of(ks, texts, id).as_ref() == Some(&state.pages[&id].page_hash);
        state.pages.remove(&id);
        // A page that was written to since comes back as a file.
        if same && let Some(n) = ks.notes.iter_mut().find(|n| n.id == id && !n.trashed) {
            n.trashed = true;
            let mut parent = n.parent_id;
            // A page that only stood for the folder goes with the last file in it.
            while let Some(p) = parent
                && !state.pages.contains_key(&p)
                && let Some(at) = ks.notes.iter().position(|n| n.id == p && !n.trashed)
                && ks.notes[at].body.trim().is_empty()
                && !ks
                    .notes
                    .iter()
                    .any(|c| c.parent_id == Some(p) && !c.trashed)
            {
                ks.notes[at].trashed = true;
                parent = ks.notes[at].parent_id;
            }
            if ks.active_note_id == Some(id) {
                ks.active_note_id = ks.notes.iter().find(|n| !n.trashed).map(|n| n.id);
            }
            ks.dirty = true;
            news.binned += 1;
        }
    }
    Ok(news)
}

fn page_hash_of(ks: &KnowledgeSpace, texts: &mut Texts, id: Uuid) -> Option<String> {
    let n = ks.notes.iter().find(|n| n.id == id && !n.trashed)?;
    Some(page_hash(texts, n))
}

/// A page that only stands for a folder of others. The folder says that already, so other apps are
/// spared an empty file beside it.
fn only_a_folder(ks: &KnowledgeSpace, n: &KnowledgeNote) -> bool {
    let empty = |b: &NotionBlock| b.kind == NotionBlockKind::Paragraph && b.text.trim().is_empty();
    n.blocks.iter().all(empty)
        && n.body.trim().is_empty()
        && n.tags.is_empty()
        && n.properties.is_empty()
        && n.sheets.is_empty()
        && ks
            .notes
            .iter()
            .any(|c| c.parent_id == Some(n.id) && !c.trashed)
}

/// What has to be written so that the folder shows the pages as they are.
fn give(ks: &KnowledgeSpace, state: &mut State, texts: &mut Texts) -> Vec<Job> {
    let mut jobs = Vec::new();
    let paths = page_paths(ks);
    let live: HashSet<Uuid> = paths.iter().map(|p| p.0).collect();
    let gone: Vec<Uuid> = state
        .pages
        .keys()
        .filter(|id| !live.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(p) = state.pages.remove(&id) {
            jobs.push(Job::Bin {
                file: p.file,
                was: p.file_hash,
            });
        }
    }
    let notes: HashMap<Uuid, &KnowledgeNote> = ks.notes.iter().map(|n| (n.id, &**n)).collect();
    // Moves come first and from the outside in, so that folders exist when they are needed.
    let mut order: Vec<(Uuid, String)> =
        paths.into_iter().map(|(id, p)| (id, slashes(&p))).collect();
    order.sort_by_key(|(_, p)| p.matches('/').count());
    let mut writes = Vec::new();
    for (id, place) in order {
        let n = notes[&id];
        let now = page_hash(texts, n);
        let Some(p) = state.pages.get_mut(&id) else {
            if only_a_folder(ks, n) {
                continue;
            }
            writes.push(Job::Page {
                page: id,
                file: place.clone(),
                text: n.to_folder_markdown(),
                was: None,
                page_hash: now,
                page_was: None,
                place,
            });
            continue;
        };
        if p.place.is_empty() {
            // Files that were there first keep the place they were put in.
            p.place.clone_from(&place);
        }
        let moves = p.place != place && p.file != place;
        if moves {
            jobs.push(Job::Move {
                page: id,
                from: p.file.clone(),
                to: place.clone(),
            });
        }
        if p.page_hash != now {
            writes.push(Job::Page {
                page: id,
                file: if moves { place.clone() } else { p.file.clone() },
                text: n.to_folder_markdown(),
                was: Some(p.file_hash.clone()),
                page_hash: now,
                page_was: Some(p.page_hash.clone()).filter(|h| !h.is_empty()),
                place,
            });
        }
    }
    jobs.append(&mut writes);
    let extras = extra_files(ks);
    let names: HashSet<String> = extras.iter().map(|(p, _)| slashes(p)).collect();
    let old: Vec<String> = state
        .extras
        .keys()
        .filter(|k| !names.contains(*k))
        .cloned()
        .collect();
    for file in old {
        if let Some(was) = state.extras.remove(&file) {
            let file = state.moved.remove(&file).unwrap_or(file);
            jobs.push(Job::Bin { file, was });
        }
    }
    for (path, text) in extras {
        let place = slashes(&path);
        let was = state.extras.get(&place).cloned();
        let file = state.moved.get(&place).unwrap_or(&place).clone();
        if was.as_ref() != Some(&hash(text.as_bytes())) {
            jobs.push(Job::Extra {
                place,
                file,
                text,
                was,
            });
        }
    }
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_standalone::CategoryTint;

    /// The app and the folder without the thread in between.
    struct Both {
        ks: KnowledgeSpace,
        state: State,
        texts: Texts,
        disk: Disk,
        _dir: tempfile::TempDir,
    }

    impl Both {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            Self {
                ks: KnowledgeSpace::empty(),
                state: State::default(),
                texts: Texts::new(),
                disk: Disk {
                    root: dir.path().to_path_buf(),
                    known: HashMap::new(),
                    missing: HashSet::new(),
                },
                _dir: dir,
            }
        }

        /// What is gone is only sure at the second look.
        fn look(&mut self) -> Look {
            let mut look = self.disk.look().unwrap();
            if !self.disk.missing.is_empty() && look.gone.is_empty() {
                let next = self.disk.look().unwrap();
                look.changed.extend(next.changed);
                look.gone = next.gone;
            }
            look
        }

        fn round(&mut self) -> News {
            let look = self.look();
            let news = take(&mut self.ks, &mut self.state, &mut self.texts, look).unwrap();
            let jobs = give(&self.ks, &mut self.state, &mut self.texts);
            let mut f = Folder {
                state: std::mem::take(&mut self.state),
                ..Folder::default()
            };
            for j in jobs {
                if let Some(d) = self.disk.run(j).unwrap() {
                    f.note_done(d);
                }
            }
            self.state = std::mem::take(&mut f.state);
            news
        }

        /// Write a file as another app would, long enough ago to be read.
        fn put(&self, file: &str, text: &str) {
            let path = self.disk.root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            self.age(file, text.len() as u64);
        }

        fn age(&self, file: &str, by: u64) {
            let f = std::fs::File::options()
                .write(true)
                .open(self.disk.root.join(file))
                .unwrap();
            let t = std::time::SystemTime::now() - Duration::from_secs(60 + by);
            f.set_modified(t).unwrap();
        }

        fn read(&self, file: &str) -> String {
            std::fs::read_to_string(self.disk.root.join(file)).unwrap_or_default()
        }

        fn page(&mut self, title: &str) -> &mut KnowledgeNote {
            let live = |n: &&mut Page| n.title == title && !n.trashed;
            self.ks.notes.iter_mut().find(live).unwrap()
        }

        fn files(&self) -> Vec<String> {
            let mut f: Vec<String> = walk(&self.disk.root)
                .unwrap()
                .into_iter()
                .map(|f| f.0)
                .collect();
            f.sort();
            f
        }

        fn edit(&mut self, title: &str, line: usize, text: &str) {
            let n = self.page(title);
            n.blocks[line].text = text.into();
            n.sync_body_from_blocks();
        }
    }

    #[test]
    fn both_sides_stay_in_step() {
        let mut b = Both::new();
        let a = vault::add_markdown_page(&mut b.ks, "Biology", "one\ntwo", None);
        vault::add_markdown_page(&mut b.ks, "Cells", "- [ ] read", Some(a));
        b.round();
        assert_eq!(b.files(), ["Biology.md", "Biology/Cells.md"]);
        assert!(b.read("Biology.md").contains("one\ntwo"));
        assert_eq!(b.round(), News::default(), "nothing is left to do");

        // The app changes a page.
        b.edit("Biology", 0, "ONE");
        b.round();
        assert!(b.read("Biology.md").contains("ONE\ntwo"));

        // Another app changes a file. Lines that stay keep their block.
        b.page("Biology").blocks[1].tint = Some(CategoryTint::Rose);
        let ids: Vec<Uuid> = b.page("Biology").blocks.iter().map(|b| b.id).collect();
        let text = b.read("Biology.md").replace("ONE", "One\nnew");
        b.put("Biology.md", &text);
        assert_eq!(b.round().changed, 1);
        let page = b.page("Biology");
        let lines: Vec<&str> = page.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(lines, ["One", "new", "two"]);
        assert_eq!((page.blocks[0].id, page.blocks[2].id), (ids[0], ids[1]));
        assert_eq!(page.blocks[2].tint, Some(CategoryTint::Rose));
        assert_eq!(
            b.read("Biology.md"),
            text,
            "the file is left as it was written"
        );
        assert_eq!(b.round(), News::default());

        // A file and a folder appear.
        b.put("Trips/Lisbon.md", "* sea\n* sun\n");
        assert_eq!(b.round().added, 1);
        let trips = b.page("Trips").id;
        let page = b.page("Lisbon");
        assert_eq!(page.parent_id, Some(trips));
        assert_eq!(page.blocks[0].kind, NotionBlockKind::BulletList);
        assert_eq!(b.read("Trips/Lisbon.md"), "* sea\n* sun\n");
        assert_eq!(b.round(), News::default());
    }

    #[test]
    fn a_change_on_both_sides_keeps_both() {
        let mut b = Both::new();
        vault::add_markdown_page(&mut b.ks, "Plan", "start", None);
        b.round();
        b.edit("Plan", 0, "from the app");
        b.put("Plan.md", "from outside");
        assert_eq!(b.round().conflicts, 1);
        assert_eq!(b.page("Plan").blocks[0].text, "from the app");
        assert!(b.read("Plan.md").contains("from the app"));
        assert_eq!(b.files().len(), 2, "{:?}", b.files());
        let other = b.files().into_iter().find(|f| f != "Plan.md").unwrap();
        assert!(b.read(&other).contains("from outside"));
        b.age(&other, 1);
        assert_eq!(b.round(), News::default());

        // A file that is there before the folder is chosen is not written over either.
        let mut b = Both::new();
        vault::add_markdown_page(&mut b.ks, "Plan", "mine", None);
        b.put("Plan.md", "theirs");
        b.round();
        let all: String = b.files().iter().map(|f| b.read(f)).collect();
        assert!(all.contains("mine") && all.contains("theirs"), "{all}");
    }

    #[test]
    fn names_places_and_the_trash_follow() {
        let mut b = Both::new();
        let a = vault::add_markdown_page(&mut b.ks, "Old", "x [[Sub]]", None);
        vault::add_markdown_page(&mut b.ks, "Sub", "y", Some(a));
        b.round();
        b.page("Old").title = "New".into();
        b.round();
        assert_eq!(b.files(), ["New.md", "New/Sub.md"]);
        assert!(b.read("New.md").contains("title: New"));
        // Moved and renamed outside.
        let from = b.disk.root.join("New/Sub.md");
        std::fs::rename(from, b.disk.root.join("Part.md")).unwrap();
        b.age("Part.md", 0);
        assert_eq!(b.round().changed, 1);
        assert_eq!(b.page("Part").parent_id, None);
        assert_eq!(b.page("New").blocks[0].text, "x [[Part]]");
        // Thrown away here, then there.
        b.page("Part").trashed = true;
        b.round();
        assert_eq!(b.files(), ["New.md"]);
        assert!(b.disk.root.join(".trash/Part.md").exists());
        std::fs::remove_file(b.disk.root.join("New.md")).unwrap();
        assert_eq!(b.round().binned, 1);
        assert!(b.ks.notes.iter().all(|n| n.trashed));
    }

    #[test]
    fn an_empty_folder_does_not_empty_the_app() {
        let mut b = Both::new();
        for i in 0..8 {
            vault::add_markdown_page(&mut b.ks, &format!("P{i}"), "x", None);
        }
        b.round();
        for f in b.files() {
            std::fs::remove_file(b.disk.root.join(f)).unwrap();
        }
        let look = b.look();
        assert!(take(&mut b.ks, &mut b.state, &mut b.texts, look).is_err());
        assert!(b.ks.notes.iter().all(|n| !n.trashed));
    }

    #[test]
    fn what_belongs_to_other_apps_is_left_alone() {
        let mut b = Both::new();
        let others = [
            (".obsidian/app.json", "{\"a\":1}"),
            (".obsidian/plugins/x/README.md", "a page, but not ours"),
            (".stfolder/marker", ""),
            ("Notes/.hidden.md", "hidden"),
            ("Board.canvas", "{\"nodes\":[]}"),
            ("Notes/sheet.xyz", "unknown"),
        ];
        for (file, text) in others {
            b.put(file, text);
        }
        b.put("Notes/Page.md", "text");
        assert_eq!(b.round().added, 1);
        assert_eq!(b.round(), News::default());

        // Another app writes, makes and removes files there while this one is running.
        b.put(".obsidian/app.json", "{\"a\":2}");
        b.put(".obsidian/workspace.json", "{}");
        std::fs::remove_dir_all(b.disk.root.join(".obsidian/plugins")).unwrap();
        assert_eq!(b.round(), News::default());
        b.edit("Page", 0, "changed here");
        b.round();
        b.page("Page").trashed = true;
        b.round();
        assert_eq!(b.read(".obsidian/app.json"), "{\"a\":2}");
        assert_eq!(b.read(".obsidian/workspace.json"), "{}");
        assert!(!b.disk.root.join(".obsidian/plugins").exists());
        for (file, text) in &others[2..] {
            assert!(b.disk.root.join(file).exists(), "{file}");
            assert_eq!(&b.read(file), text, "{file}");
        }
    }

    #[test]
    fn a_file_that_is_replaced_while_it_syncs_keeps_its_page() {
        let mut b = Both::new();
        b.put("Work/One.md", "first");
        b.put("Work/Two.md", "second");
        b.round();
        let id = b.page("One").id;
        // Taken away, looked for, and there again with the version from the phone.
        std::fs::remove_file(b.disk.root.join("Work/One.md")).unwrap();
        let look = b.disk.look().unwrap();
        assert!(look.gone.is_empty() && look.changed.is_empty());
        b.put("Work/One.md", "first, from the phone");
        let news = b.round();
        assert_eq!((news.changed, news.added, news.binned), (1, 0, 0));
        assert_eq!(b.page("One").id, id);
        assert!(b.page("One").body.contains("from the phone"));

        // A new file does not come in as a second page while its old name is only just gone.
        std::fs::rename(
            b.disk.root.join("Work/One.md"),
            b.disk.root.join("Work/Uno.md"),
        )
        .unwrap();
        assert!(b.disk.look().unwrap().changed.is_empty());
        let news = b.round();
        assert_eq!((news.added, news.binned), (0, 0));
        assert_eq!(b.page("Uno").id, id);
        assert_eq!(b.files(), ["Work/Two.md", "Work/Uno.md"]);
    }

    #[test]
    fn a_canvas_of_another_app_stays_where_it_is() {
        let mut b = Both::new();
        b.put("Canvas.canvas", "{\"nodes\":[1]}");
        let place = "Canvas.canvas".to_owned();
        let (mut file, mut was) = (place.clone(), None);
        for text in ["ours", "ours, later"] {
            let job = Job::Extra {
                place: place.clone(),
                file: file.clone(),
                text: text.into(),
                was: was.clone(),
            };
            let Some(Done::Extra { file: f, hash, .. }) = b.disk.run(job).unwrap() else {
                panic!("nothing was written");
            };
            (file, was) = (f, Some(hash));
            assert_eq!(b.read("Canvas.canvas"), "{\"nodes\":[1]}");
            assert_eq!(b.read("Canvas 2.canvas"), text);
        }
        assert_eq!(b.files(), ["Canvas 2.canvas", "Canvas.canvas"]);
        assert!(!b.disk.root.join(BIN).exists());
    }

    #[test]
    fn an_edit_leaves_the_rest_of_the_file_as_it_was() {
        let text = "---\ndate: 2026-01-02\naliases:\n  - Foo\n  - Bar\ntags: [a, b/c]\n\
            cssclasses: wide\n---\n# Head\n\nSome *text* with [[Other|alias]] and ![[pic.png|300]] ^b1\n\n\
            > [!tip]- Folded\n> inside\n> - item\n\n> [!warning] Mind\n> this\n\n```dataview\n\
            TABLE file.name\n\nFROM #a\n```\n\n%% secret %%\n\n* star\n    * nested\n\t- [/] half\n\n\
            | a | b |\n|:--|--:|\n| 1 | 2 |\n\nfoot[^1]\n\n[^1]: note\n\n<div class=\"x\">html</div>\n\n\
            $$\nx^2\n$$\n\n***\n\n#### Small\n\n1) one\n2) two\n\nlast\n";
        let mut b = Both::new();
        b.put("P.md", text);
        b.put("Dir/Q.md", "q");
        b.put("pic.png", "picture");
        b.round();
        assert_eq!(
            b.files(),
            ["Dir/Q.md", "P.md", "pic.png"],
            "nothing is added"
        );
        let last = b.page("P").blocks.len() - 1;
        b.edit("P", last, "LAST");
        b.round();
        let text = text.replace("last\n", "LAST\n");
        assert_eq!(b.read("P.md"), text);
        assert_eq!(b.round(), News::default());
        // Another line, a new one, and one that goes.
        let at = |b: &mut Both, t: &str| {
            let all = &b.page("P").blocks;
            all.iter().position(|b| b.text == t).unwrap()
        };
        let i = at(&mut b, "inside");
        b.edit("P", i, "in here");
        b.round();
        let text = text.replace("> inside", "> in here");
        assert_eq!(b.read("P.md"), text);
        let i = at(&mut b, "%% secret %%");
        let n = b.page("P");
        n.blocks.remove(i);
        n.blocks
            .push(NotionBlock::new(NotionBlockKind::BulletList, "more"));
        n.sync_body_from_blocks();
        b.round();
        let text = text.replace("%% secret %%\n\n", "") + "- more\n";
        assert_eq!(b.read("P.md"), text);
        // The other app goes on from there.
        b.put("P.md", &text.replace("LAST", "from the phone"));
        assert_eq!(b.round().changed, 1);
        assert_eq!(b.round(), News::default());
        // Choosing the folder again does not double anything.
        b.state = State::default();
        b.disk.known.clear();
        assert_eq!(b.round(), News::default());
        assert_eq!(b.files().len(), 3, "{:?}", b.files());
        std::fs::remove_file(b.disk.root.join("Dir/Q.md")).unwrap();
        b.round();
        assert!(b.ks.notes.iter().all(|n| n.trashed || n.title != "Dir"));
    }

    #[test]
    fn large_pages_and_backoff_respect_raised_limits() {
        assert_eq!(MAX_FILES, 200_000);
        assert_eq!(MAX_PAGE, 32 * 1024 * 1024);
        assert!(page_within_limit(9 * 1024 * 1024));
        assert!(page_within_limit(MAX_PAGE));
        assert!(!page_within_limit(MAX_PAGE + 1));

        assert_eq!(scan_pause(Duration::from_millis(10)), LOOK);
        assert_eq!(
            scan_pause(Duration::from_millis(500)),
            Duration::from_secs(5)
        );
        assert_eq!(scan_pause(Duration::from_secs(3)), LOOK_LATEST);

        let mut b = Both::new();
        let make_sized = |name: &str, len: u64| {
            let path = b.disk.root.join(name);
            let f = std::fs::File::create(&path).unwrap();
            f.set_len(len).unwrap();
            b.age(name, 1);
        };
        make_sized("nine_mib.md", 9 * 1024 * 1024);
        make_sized("thirty_three_mib.md", 33 * 1024 * 1024);

        let look = b.disk.look().unwrap();
        let seen: Vec<&str> = look.changed.iter().map(|s| s.file.as_str()).collect();
        assert_eq!(seen, ["nine_mib.md"]);
    }
}
