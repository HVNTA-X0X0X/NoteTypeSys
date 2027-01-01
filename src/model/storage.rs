//! Where the library is kept, and how it moves to another folder.
//!
//! Without a choice that is `Documents\NoteTypeSys`. A chosen folder is remembered in
//! `%LOCALAPPDATA%\NoteTypeSys\storage.json`, on this computer only.
//!
//! A move has two halves. While the app runs, everything is copied and every copy is read back.
//! Then the app starts again, and before anything is open, [`open`] brings over what was written in
//! the meantime, and only then the new folder counts. If anything fails before that, the library
//! stays where it was. The old folder is never changed.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

pub const FOLDER: &str = "NoteTypeSys";
const INDEX: &str = "library_index.json";
/// Not notes: they stay on this computer and are made again, or have a place of their own.
const LEFT_BEHIND: [&str; 7] = [
    "ocr",
    "speech",
    "sysfonts_v1.json",
    "sysfonts_v2.json",
    "notesys_worker.log",
    "notesys_crash.log",
    "crash.log",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub path: PathBuf,
    /// The folder that was used before, until the user is done with it.
    pub before: Option<PathBuf>,
    /// There was a library in it. If it is gone, something is wrong with the folder.
    pub filled: bool,
}

/// Size, and when it was written.
type Stamp = (u64, u64);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Move {
    from: PathBuf,
    to: PathBuf,
    /// Knowledge is to be a folder of Markdown files here.
    knowledge: Option<PathBuf>,
    /// What was copied, and what it was like in the old folder.
    copied: BTreeMap<String, Stamp>,
    /// Nothing was in the old folder but what the app itself puts there.
    fresh: bool,
}

/// `%LOCALAPPDATA%\NoteTypeSys`: never synchronised.
fn local_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(FOLDER)
}

/// For caches, logs and downloaded models. With `NOTESYS_DATA_DIR`, everything stays together.
pub fn cache_dir() -> PathBuf {
    let dir = fixed().unwrap_or_else(local_dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The one folder everything must stay in: what `NOTESYS_DATA_DIR` says, or that of a portable
/// copy.
pub fn fixed() -> Option<PathBuf> {
    std::env::var_os("NOTESYS_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| portable().map(Path::to_path_buf))
}

/// `Data` beside the program, when a file `portable.txt` lies there too. Such a copy takes
/// everything with it when its folder is moved.
pub fn portable() -> Option<&'static Path> {
    static HERE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HERE.get_or_init(|| portable_in(std::env::current_exe().ok()?.parent()?))
        .as_deref()
}

fn portable_in(folder: &Path) -> Option<PathBuf> {
    folder
        .join("portable.txt")
        .is_file()
        .then(|| folder.join("Data"))
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn write<T: Serialize>(file: &Path, what: &T) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| said(dir, &e))?;
    }
    let bytes = serde_json::to_vec_pretty(what).map_err(|e| e.to_string())?;
    super::archive::write_file_atomically(file, &bytes)
}

fn said(path: &Path, e: &std::io::Error) -> String {
    format!("{}: {e}", path.display())
}

pub fn record() -> Option<Record> {
    record_in(&local_dir())
}

fn record_in(local: &Path) -> Option<Record> {
    read::<Record>(&local.join("storage.json")).filter(|r| !r.path.as_os_str().is_empty())
}

/// What is to be done with the folder that was picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub picked: PathBuf,
    pub to: PathBuf,
    /// There is a library already: use it instead of copying this one over it.
    pub there: bool,
    pub vault: bool,
}

/// The same folder, however it is written.
fn plain(path: &Path) -> PathBuf {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rest = Vec::new();
    let mut at = whole.as_path();
    // What does not exist yet has a parent that does.
    let base = loop {
        if let Ok(real) = at.canonicalize() {
            break real;
        }
        match (at.parent(), at.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name.to_owned());
                at = up;
            }
            _ => break whole.clone(),
        }
    };
    let full = rest.iter().rev().fold(base, |p, n| p.join(n));
    PathBuf::from(full.to_string_lossy().to_lowercase())
}

pub fn plan(picked: &Path, now: &Path) -> Result<Plan, String> {
    let named = picked
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(FOLDER));
    let to = if named || picked.join(INDEX).is_file() {
        picked.to_path_buf()
    } else {
        picked.join(FOLDER)
    };
    let (a, b) = (plain(now), plain(&to));
    if a == b {
        return Err("Your library is already in this folder".into());
    }
    if b.starts_with(&a) || a.starts_with(&b) {
        return Err("Choose a folder that is not inside the present one".into());
    }
    Ok(Plan {
        there: to.join(INDEX).is_file(),
        vault: picked.join(".obsidian").is_dir(),
        picked: picked.to_path_buf(),
        to,
    })
}

fn stamp(path: &Path) -> std::io::Result<Stamp> {
    let m = std::fs::metadata(path)?;
    let at = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok((m.len(), at.as_nanos() as u64))
}

/// Every file that belongs to the library, by its path in the folder.
fn files(root: &Path) -> Result<BTreeMap<String, Stamp>, String> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, at)) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|e| said(&dir, &e))? {
            let entry = entry.map_err(|e| said(&dir, &e))?;
            let (path, name) = (entry.path(), entry.file_name());
            let name = name
                .to_str()
                .ok_or_else(|| format!("{}: this name cannot be read", path.display()))?;
            if at.is_empty() && LEFT_BEHIND.contains(&name) {
                continue;
            }
            let kind = entry.file_type().map_err(|e| said(&path, &e))?;
            if kind.is_dir() {
                dirs.push((path, format!("{at}{name}/")));
            } else if path.is_dir() {
                return Err(format!("{} is a link to another folder", path.display()));
            } else {
                let s = stamp(&path).map_err(|e| said(&path, &e))?;
                out.insert(format!("{at}{name}"), s);
            }
        }
    }
    Ok(out)
}

fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 18], vec![0; 1 << 18]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Copies one file and reads the copy back.
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| said(dir, &e))?;
    }
    std::fs::copy(from, to).map_err(|e| said(to, &e))?;
    match same(from, to) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{} was not copied correctly", to.display())),
        Err(e) => Err(said(to, &e)),
    }
}

/// The first half of a move, on its way.
pub struct Moving {
    done: Arc<AtomicU64>,
    all: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    said: mpsc::Receiver<Result<(), String>>,
}

impl Moving {
    /// From 0 to 1.
    pub fn part(&self) -> f32 {
        let all = self.all.load(Relaxed).max(1);
        (self.done.load(Relaxed) as f32 / all as f32).min(1.0)
    }

    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }

    /// How it ended. `Ok` means: start the app again.
    pub fn poll(&self) -> Option<Result<(), String>> {
        match self.said.try_recv() {
            Ok(said) => Some(said),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The copying stopped".into())),
        }
    }
}

/// Copies the library to where `plan` says. With `knowledge`, the picked folder also becomes the
/// folder of Markdown files.
pub fn start(
    plan: Plan,
    now: PathBuf,
    knowledge: bool,
    wake: impl Fn() + Send + 'static,
) -> Moving {
    let (tell, told) = mpsc::channel();
    let moving = Moving {
        done: Arc::default(),
        all: Arc::default(),
        stop: Arc::default(),
        said: told,
    };
    let (done, all, stop) = (moving.done.clone(), moving.all.clone(), moving.stop.clone());
    std::thread::spawn(move || {
        let mut job = Move {
            from: now,
            knowledge: knowledge.then(|| plan.picked.clone()),
            to: plan.to,
            ..Move::default()
        };
        let local = local_dir();
        let result = first_half(&mut job, plan.there, &local, &done, &all, &stop)
            .and_then(|()| write(&local.join("storage-move.json"), &job));
        if result.is_err() {
            take_back(&job);
        }
        let _ = tell.send(result);
        wake();
    });
    moving
}

fn first_half(
    job: &mut Move,
    there: bool,
    local: &Path,
    done: &AtomicU64,
    all: &AtomicU64,
    stop: &AtomicBool,
) -> Result<(), String> {
    if there {
        // That library is used as it is.
        job.from = PathBuf::new();
        return Ok(());
    }
    let list = files(&job.from)?;
    // Nothing of the user is in it yet: moved during the introduction.
    let empty = |f: &String| !(f.starts_with("notebooks/") || f.contains("knowledge"));
    job.fresh = list.keys().all(empty) && list.values().map(|s| s.0).sum::<u64>() < 1 << 20;
    // Models are big and can be downloaded again, but nobody wants to.
    let (models, here) = (job.from.join("ocr"), local.join("ocr"));
    let models = match models.is_dir() && !here.exists() {
        true => files(&models)?,
        false => BTreeMap::new(),
    };
    let bytes = list.values().chain(models.values()).map(|s| s.0);
    all.store(bytes.sum(), Relaxed);
    let go_on = || match stop.load(Relaxed) {
        true => Err("Stopped. Nothing has changed".to_owned()),
        false => Ok(()),
    };
    for (file, s) in list {
        go_on()?;
        // The list of the library comes last of all: a folder without it is not a library.
        if file == INDEX {
            continue;
        }
        let (from, to) = (job.from.join(&file), job.to.join(&file));
        if to.exists() {
            if !same(&from, &to).unwrap_or(false) {
                return Err(format!("There is already another file {}", to.display()));
            }
        } else {
            // Noted first, so that half a file is taken back too.
            job.copied.insert(file, s);
            copy(&from, &to)?;
        }
        done.fetch_add(s.0, Relaxed);
    }
    for (file, s) in models {
        go_on()?;
        copy(&job.from.join("ocr").join(&file), &here.join(&file))?;
        done.fetch_add(s.0, Relaxed);
    }
    Ok(())
}

/// Removes the copies again, and the folders that are empty then.
fn take_back(job: &Move) {
    if job.from.as_os_str().is_empty() {
        return;
    }
    for file in job.copied.keys() {
        let copy = job.to.join(file);
        let _ = std::fs::remove_file(&copy);
        let mut dir = copy.parent();
        while let Some(d) = dir.filter(|d| d.starts_with(&job.to)) {
            // Only works on an empty folder.
            if std::fs::remove_dir(d).is_err() {
                break;
            }
            dir = d.parent();
        }
    }
}

/// What happened at the start, in words for the user.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    Usual,
    Moved(PathBuf),
    /// Everything is where it was.
    Failed(String),
}

/// The second half of a move, if one is waiting. Call it before anything of the library is open.
pub fn open() -> Opened {
    if fixed().is_some() {
        return Opened::Usual;
    }
    open_in(&local_dir(), recycle)
}

fn open_in(local: &Path, bin: impl Fn(&Path) -> bool) -> Opened {
    let file = local.join("storage-move.json");
    let Some(job) = read::<Move>(&file) else {
        return Opened::Usual;
    };
    // Whatever happens, it is tried once.
    let _ = std::fs::remove_file(&file);
    match second_half(&job, local) {
        Ok(mut record) => {
            if job.fresh && bin(&job.from) {
                record.before = None;
                let _ = write(&local.join("storage.json"), &record);
            }
            Opened::Moved(job.to)
        }
        Err(e) => {
            take_back(&job);
            Opened::Failed(e)
        }
    }
}

fn second_half(job: &Move, local: &Path) -> Result<Record, String> {
    let used = !job.from.as_os_str().is_empty();
    if used {
        let list = files(&job.from)?;
        for (file, s) in list.iter().filter(|f| f.0 != INDEX) {
            if job.copied.get(file) != Some(s) {
                let to = job.to.join(file);
                let from = job.from.join(file);
                if to.exists() && !job.copied.contains_key(file) {
                    if same(&from, &to).unwrap_or(false) {
                        continue;
                    }
                    return Err(format!("There is already another file {}", to.display()));
                }
                copy(&from, &to)?;
            }
        }
        for gone in job.copied.keys().filter(|f| !list.contains_key(*f)) {
            let _ = std::fs::remove_file(job.to.join(gone));
        }
    }
    // The folder that was picked must be there; the one inside it may be new.
    if used && job.to.parent().is_some_and(Path::is_dir) {
        let _ = std::fs::create_dir(&job.to);
    }
    if !job.to.is_dir() {
        return Err(format!("{} is not there", job.to.display()));
    }
    if let Some(folder) = &job.knowledge {
        let state = job.to.join("knowledge_folder.json");
        let linked = read::<serde_json::Value>(&state)
            .and_then(|v| Some(PathBuf::from(v.get("path")?.as_str()?)));
        if linked.is_none_or(|l| plain(&l) != plain(folder)) {
            write(&state, &serde_json::json!({ "path": folder }))?;
        }
    }
    let index = job.from.join(INDEX);
    if used && index.is_file() {
        copy(&index, &job.to.join(INDEX))?;
    }
    let before = match used {
        true => Some(job.from.clone()),
        false => record_in(local).and_then(|r| r.before),
    };
    let record = Record {
        path: job.to.clone(),
        before,
        filled: job.to.join(INDEX).is_file(),
    };
    write(&local.join("storage.json"), &record)?;
    Ok(record)
}

/// Whether the chosen folder can be used. If not, the app must not start with an empty library.
pub fn missing() -> Option<PathBuf> {
    if fixed().is_some() {
        return None;
    }
    missing_in(&local_dir())
}

fn missing_in(local: &Path) -> Option<PathBuf> {
    let mut record = record_in(local)?;
    let there = record.path.join(INDEX).is_file();
    if !record.path.is_dir() || (record.filled && !there) {
        return Some(record.path);
    }
    if there && !record.filled {
        record.filled = true;
        let _ = write(&local.join("storage.json"), &record);
    }
    None
}

/// Uses the library in the folder that was picked, without copying anything. An error if there is none.
pub fn point_to(picked: &Path) -> Result<(), String> {
    let inside = [picked.to_path_buf(), picked.join(FOLDER)];
    let Some(path) = inside.into_iter().find(|p| p.join(INDEX).is_file()) else {
        return Err("There is no NoteTypeSys library in this folder.".into());
    };
    let record = Record {
        path,
        before: record().and_then(|r| r.before),
        filled: true,
    };
    write(&local_dir().join("storage.json"), &record)
}

/// The old folder goes to the recycle bin of Windows.
pub fn drop_before() -> Result<(), String> {
    let mut r = record().ok_or("There is no old folder")?;
    let old = r.before.take().ok_or("There is no old folder")?;
    let (a, b) = (plain(&old), plain(&r.path));
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err("The old folder is still needed".into());
    }
    if old.is_dir() && !recycle(&old) {
        return Err("Windows could not move the old folder to the Recycle Bin".into());
    }
    write(&local_dir().join("storage.json"), &r)
}

#[cfg(windows)]
fn recycle(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell as shell;
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags = shell::FOF_ALLOWUNDO
        | shell::FOF_NOCONFIRMATION
        | shell::FOF_SILENT
        | shell::FOF_NOERRORUI
        | shell::FOF_WANTNUKEWARNING;
    // SAFETY: All zeros is a valid value of this plain C struct, and `from` ends in two zeros and
    // lives until the call returns.
    let failed = unsafe {
        let mut op: shell::SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = shell::FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = flags as u16;
        shell::SHFileOperationW(&mut op) != 0 || op.fAnyOperationsAborted != 0
    };
    !failed && !path.exists()
}

// Never substitute permanent deletion for an unavailable operating-system recycle bin.
#[cfg(not(windows))]
fn recycle(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod portable_tests {
    #[test]
    fn a_marker_beside_the_program_keeps_everything_there() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(super::portable_in(folder.path()), None);
        std::fs::write(folder.path().join("portable.txt"), "").unwrap();
        assert_eq!(
            super::portable_in(folder.path()),
            Some(folder.path().join("Data"))
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Desk {
        _dir: tempfile::TempDir,
        local: PathBuf,
        old: PathBuf,
        vault: PathBuf,
    }

    fn put(root: &Path, file: &str, text: &str) {
        let p = root.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn get(root: &Path, file: &str) -> String {
        std::fs::read_to_string(root.join(file)).unwrap()
    }

    fn desk() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        let d = Desk {
            local: at("Local"),
            old: at("Documents").join(FOLDER),
            vault: at("Vault"),
            _dir: dir,
        };
        put(&d.old, INDEX, "index 1");
        put(&d.old, "notebooks/a.notesysnote", "ink");
        put(&d.old, "notebooks/b.notesysnote", "more ink");
        put(&d.old, "crash.log", "x");
        put(&d.old, "ocr/fusioncore/m.onnx", "model");
        put(&d.vault, ".obsidian/app.json", "{}");
        put(&d.vault, "Biology.md", "# Cells");
        d
    }

    fn first(d: &Desk) -> Result<Move, String> {
        let p = plan(&d.vault, &d.old)?;
        let mut job = Move {
            from: d.old.clone(),
            to: p.to,
            knowledge: Some(p.picked),
            ..Move::default()
        };
        let n = AtomicU64::new(0);
        let r = first_half(
            &mut job,
            p.there,
            &d.local,
            &n,
            &AtomicU64::new(0),
            &AtomicBool::new(false),
        );
        if let Err(e) = r {
            take_back(&job);
            return Err(e);
        }
        write(&d.local.join("storage-move.json"), &job)?;
        Ok(job)
    }

    #[test]
    fn a_library_moves_into_a_vault_with_what_was_written_meanwhile() {
        let d = desk();
        let job = first(&d).unwrap();
        let new = d.vault.join(FOLDER);
        assert!(!new.join(INDEX).exists() && record_in(&d.local).is_none());
        // Closing the app writes once more.
        put(&d.old, INDEX, "index 2");
        put(&d.old, "notebooks/a.notesysnote", "ink and a last word");
        put(&d.old, "notebooks/c.notesysnote", "new");
        std::fs::remove_file(d.old.join("notebooks/b.notesysnote")).unwrap();
        assert_eq!(
            open_in(&d.local, |_| panic!("not fresh")),
            Opened::Moved(job.to)
        );
        assert_eq!(get(&new, INDEX), "index 2");
        assert_eq!(get(&new, "notebooks/a.notesysnote"), "ink and a last word");
        assert_eq!(get(&new, "notebooks/c.notesysnote"), "new");
        assert!(!new.join("notebooks/b.notesysnote").exists());
        assert!(!new.join("crash.log").exists() && !new.join("ocr").exists());
        assert_eq!(get(&d.local, "ocr/fusioncore/m.onnx"), "model");
        assert!(get(&new, "knowledge_folder.json").contains("Vault"));
        // The vault and the old folder are as they were.
        assert_eq!(get(&d.vault, "Biology.md"), "# Cells");
        assert_eq!(
            get(&d.old, "notebooks/a.notesysnote"),
            "ink and a last word"
        );
        let r = record_in(&d.local).unwrap();
        assert_eq!(
            (r.path, r.before, r.filled),
            (new, Some(d.old.clone()), true)
        );
        assert_eq!(open_in(&d.local, |_| false), Opened::Usual, "only once");
        assert_eq!(missing_in(&d.local), None);
    }

    #[test]
    fn files_of_someone_else_stop_the_move_and_stay() {
        let d = desk();
        put(&d.vault, "NoteTypeSys/notebooks/b.notesysnote", "mine");
        assert!(first(&d).is_err());
        let new = d.vault.join(FOLDER);
        assert_eq!(get(&new, "notebooks/b.notesysnote"), "mine");
        assert!(!new.join("notebooks/a.notesysnote").exists(), "taken back");
    }

    #[test]
    fn a_failed_second_half_leaves_everything_as_it_was() {
        let d = desk();
        first(&d).unwrap();
        put(&d.old, "tasks.json", "late");
        put(&d.vault, "NoteTypeSys/tasks.json", "of someone else");
        assert!(matches!(open_in(&d.local, |_| false), Opened::Failed(_)));
        assert_eq!(record_in(&d.local), None);
        assert_eq!(get(&d.vault, "NoteTypeSys/tasks.json"), "of someone else");
        assert!(!d.vault.join("NoteTypeSys/notebooks").exists());
    }

    #[test]
    fn a_fresh_library_leaves_nothing_in_documents() {
        let d = desk();
        std::fs::remove_dir_all(d.old.join("notebooks")).unwrap();
        first(&d).unwrap();
        let bin = |p: &Path| std::fs::remove_dir_all(p).is_ok();
        assert!(matches!(open_in(&d.local, bin), Opened::Moved(_)));
        assert!(!d.old.exists());
        assert_eq!(record_in(&d.local).unwrap().before, None);
    }

    #[test]
    fn a_library_that_is_there_is_used_and_not_written_over() {
        let d = desk();
        put(
            &d.vault,
            "NoteTypeSys/library_index.json",
            "from the other computer",
        );
        let p = plan(&d.vault, &d.old).unwrap();
        assert!(p.there && p.vault);
        first(&d).unwrap();
        assert!(matches!(open_in(&d.local, |_| panic!()), Opened::Moved(_)));
        let new = d.vault.join(FOLDER);
        assert_eq!(get(&new, INDEX), "from the other computer");
        assert!(!new.join("notebooks").exists());
    }

    #[test]
    fn folders_inside_each_other_are_refused() {
        let d = desk();
        assert!(
            plan(d.old.parent().unwrap(), &d.old).is_err(),
            "it is there"
        );
        assert!(plan(&d.old, &d.old).is_err());
        assert!(plan(&d.old.join("notebooks"), &d.old).is_err());
    }

    #[test]
    fn a_folder_that_is_gone_or_empty_is_noticed() {
        let d = desk();
        first(&d).unwrap();
        open_in(&d.local, |_| false);
        let new = d.vault.join(FOLDER);
        std::fs::remove_file(new.join(INDEX)).unwrap();
        assert_eq!(
            missing_in(&d.local),
            Some(new.clone()),
            "not synchronised yet"
        );
        std::fs::remove_dir_all(&d.vault).unwrap();
        assert_eq!(missing_in(&d.local), Some(new));
    }
}
