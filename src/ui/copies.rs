//! A PDF or a Word file next to every notebook, for all the other apps.
//!
//! The copies are made in the background, some time after a notebook was saved. What another
//! program does to a copy is never overwritten: a changed Word file is read into its document, a
//! changed PDF is kept under another name.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::state::NoteSysApp;
use crate::engine::pdf_io::{
    ExportLayers, export_pdf_layers_to_bytes, render_page_png, render_pdf_asset_thumb_png,
};
use crate::engine::{office, snapshots};
use crate::i18n::{fill, say};
use crate::model::archive::{self, NotebookAssets, app_data_dir};
use crate::model::document::{DocumentKind, Notebook};
use crate::model::{places, recovery};

/// So long after a save the copy is made, so that writing does not make one every few seconds.
const QUIET: Duration = Duration::from_secs(20);

type Stamp = (u64, u64);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Copy {
    file: String,
    /// The notebook that it shows, and what was written.
    of: Stamp,
    stamp: Stamp,
    sha: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    on: bool,
    made: BTreeMap<Uuid, Copy>,
}

enum Told {
    /// A Word file was changed by another program.
    Word(Uuid, Box<(Notebook, NotebookAssets)>, Changed),
    /// A PDF was changed by another program and has this name now.
    Kept(String),
    Trouble(String),
    Done(BTreeMap<Uuid, Copy>),
}

#[derive(Clone, Copy, PartialEq)]
enum Changed {
    OnlyTheCopy,
    Both,
}

#[derive(Default)]
pub struct Copies {
    state: Option<State>,
    due: Option<Instant>,
    working: Option<Receiver<Told>>,
    /// Said once, not after every save.
    troubled: bool,
}

fn state_file() -> PathBuf {
    app_data_dir().join("copies.json")
}

impl Copies {
    fn state(&mut self) -> &mut State {
        self.state.get_or_insert_with(|| {
            let bytes = std::fs::read(state_file()).ok();
            let state = bytes.and_then(|b| serde_json::from_slice(&b).ok());
            state.unwrap_or_default()
        })
    }

    fn save(&mut self) {
        if let Ok(b) = serde_json::to_vec(self.state()) {
            let _ = archive::write_file_atomically(&state_file(), &b);
        }
    }

    pub fn is_on(&mut self) -> bool {
        self.state().on
    }

    pub fn set(&mut self, on: bool) {
        if self.is_on() != on {
            self.state().on = on;
            self.save();
            self.due = on.then(Instant::now);
        }
    }

    /// Something was saved, renamed or deleted.
    pub fn later(&mut self) {
        self.due = Some(Instant::now() + QUIET);
    }
}

fn stamp(file: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(file).ok()?;
    let at = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((m.len(), at.as_nanos() as u64))
}

fn sha(file: &Path) -> Option<String> {
    Some(snapshots::sha256_hex(&std::fs::read(file).ok()?))
}

/// A notebook, for the thread that makes the copies.
struct Job {
    id: Uuid,
    /// Its place, without the ending.
    place: String,
    word: bool,
}

fn jobs(app: &NoteSysApp) -> Vec<Job> {
    let all = app.library.notebooks.iter();
    let open = all.filter(|n| !n.trashed && !n.locked);
    let job = |n: &crate::model::library::NotebookMeta| {
        let place = n.file.as_ref()?.rsplit_once('.')?.0.to_owned();
        let word = n.kind == DocumentKind::TextDocument;
        Some(Job {
            id: n.id,
            place,
            word,
        })
    };
    open.filter_map(job).collect()
}

pub fn tick(app: &mut NoteSysApp, ctx: &egui::Context) {
    if app.copies.working.is_some() {
        hear(app);
        return;
    }
    if !app.shown_window {
        return;
    }
    let due = *app.copies.due.get_or_insert_with(|| Instant::now() + QUIET);
    let left = due.saturating_duration_since(Instant::now());
    // Once a quarter of an hour without a reason, as other programs may have changed a copy.
    if !left.is_zero() || app.saver.any_busy() || app.files.is_unsettled() {
        ctx.request_repaint_after(left.max(Duration::from_secs(1)));
        return;
    }
    app.copies.due = Some(Instant::now() + Duration::from_secs(900));
    let (tell, told) = std::sync::mpsc::channel();
    let (jobs, on) = (jobs(app), app.copies.is_on());
    let made = app.copies.state().made.clone();
    let (root, wake) = (places::root(), ctx.clone());
    let started = std::thread::Builder::new()
        .name("notesys-copies".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            crate::perf::lower_background_thread_priority();
            let made = match on {
                true => work(&root, &jobs, made, &tell),
                false => made,
            };
            pictures(&root, &jobs, &previews());
            let _ = tell.send(Told::Done(made));
            wake.request_repaint();
        });
    app.copies.working = started.is_ok().then_some(told);
}

fn hear(app: &mut NoteSysApp) {
    loop {
        let Some(heard) = app.copies.working.as_ref().map(Receiver::try_recv) else {
            return;
        };
        match heard {
            Ok(Told::Word(id, read, changed)) => take_word(app, id, *read, changed),
            Ok(Told::Kept(name)) => app.notify(fill(
                "Another app changed a PDF. It is kept as \u{201c}{}\u{201d}",
                &[&name],
            )),
            Ok(Told::Trouble(e)) => {
                if !std::mem::replace(&mut app.copies.troubled, true) {
                    app.notify(fill("A copy could not be made: {}", &[&e]));
                }
            }
            Ok(Told::Done(made)) => {
                app.copies.working = None;
                if app.copies.state().made != made {
                    app.copies.state().made = made;
                    app.copies.save();
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => app.copies.working = None,
        }
    }
}

/// One round over everything. Returns what there is afterwards.
fn work(
    root: &Path,
    jobs: &[Job],
    mut made: BTreeMap<Uuid, Copy>,
    tell: &Sender<Told>,
) -> BTreeMap<Uuid, Copy> {
    let trouble = |e: String| {
        let _ = tell.send(Told::Trouble(e));
    };
    let wanted: HashSet<Uuid> = jobs.iter().map(|j| j.id).collect();
    made.retain(|id, copy| {
        if wanted.contains(id) {
            return true;
        }
        // Deleted, or locked: a readable copy would give it away.
        let file = root.join(&copy.file);
        if sha(&file).is_none_or(|s| s == copy.sha) {
            let _ = std::fs::remove_file(&file);
            places::clear_empty(root, &file);
        }
        false
    });
    let mut taken: HashMap<String, Uuid> = made
        .iter()
        .map(|(id, c)| (c.file.to_lowercase(), *id))
        .collect();
    for job in jobs {
        // The notebook keeps its name until its copy is there.
        let held = places::hold();
        let Some(source) = places::of(root, job.id).filter(|f| f.is_file()) else {
            continue;
        };
        let Some(of) = stamp(&source) else { continue };
        let fresh = SystemTime::now().duration_since(source_time(of)).ok();
        if fresh.is_none_or(|age| age < QUIET / 2) {
            continue;
        }
        let end = if job.word { "docx" } else { "pdf" };
        let free = |rel: &String| {
            let own = taken.get(&rel.to_lowercase());
            own.is_some_and(|id| *id == job.id) || (own.is_none() && !root.join(rel).exists())
        };
        let before = made.get(&job.id).cloned();
        let best = format!("{}.{end}", job.place);
        // The whole folder was moved in the Explorer, with the copy.
        let came_along = |c: &Copy| {
            !root.join(&c.file).exists() && sha(&root.join(&best)).as_ref() == Some(&c.sha)
        };
        let mut now = before.unwrap_or_default();
        if now.file != best && !now.file.is_empty() && came_along(&now) {
            now.file.clone_from(&best);
            now.stamp = stamp(&root.join(&best)).unwrap_or_default();
        }
        let names = (1..100).map(|i| match i {
            1 => best.clone(),
            i => format!("{} ({i}).{end}", job.place),
        });
        let is_ours = |c: &Copy| {
            let own = c
                .file
                .strip_prefix(&job.place)
                .and_then(|r| r.strip_suffix(end));
            own.is_some_and(|r| r == "." || (r.starts_with(" (") && r.ends_with(").")))
        };
        if !is_ours(&now) {
            let Some(name) = names.into_iter().find(free) else {
                continue;
            };
            let (from, to) = (root.join(&now.file), root.join(&name));
            if !now.file.is_empty() && from.is_file() {
                let dir = to.parent().map(std::fs::create_dir_all);
                if dir.is_none_or(|d| d.is_err()) || std::fs::rename(&from, &to).is_err() {
                    // Open in another program: next time.
                    continue;
                }
                places::clear_empty(root, &from);
            }
            taken.remove(&now.file.to_lowercase());
            now.file = name;
        }
        taken.insert(now.file.to_lowercase(), job.id);
        let file = root.join(&now.file);
        if let Some(is) = stamp(&file).filter(|s| *s != now.stamp) {
            let Some(hash) = sha(&file) else { continue };
            if hash != now.sha && !now.sha.is_empty() {
                let changed = match of == now.of {
                    true => Changed::OnlyTheCopy,
                    false => Changed::Both,
                };
                if let Err(e) = keep(&source, &file, job, changed, tell) {
                    trouble(e);
                    continue;
                }
                if job.word {
                    // It stays as the other program has left it, until there is something new.
                    (now.sha, now.stamp) = (hash, is);
                    now.of = of;
                    made.insert(job.id, now);
                    continue;
                }
            }
            now.stamp = is;
        }
        if now.of == of && file.is_file() {
            made.insert(job.id, now);
            continue;
        }
        let read = archive::load_notes_archive(&source);
        drop(held);
        let bytes = read.and_then(|(nb, assets)| draw(&nb, &assets, job.word));
        let result = bytes.and_then(|b| {
            if places::of(root, job.id).as_deref() != Some(&source) {
                return Ok(None);
            }
            archive::write_file_atomically(&file, &b)?;
            Ok(Some(snapshots::sha256_hex(&b)))
        });
        match result {
            Ok(Some(hash)) => {
                (now.of, now.sha) = (of, hash);
                now.stamp = stamp(&file).unwrap_or_default();
                made.insert(job.id, now);
            }
            Ok(None) => {}
            Err(e) => trouble(e),
        }
    }
    made
}

/// Where the pictures for the File Explorer are, see `crates/notesys-shell`.
fn previews() -> PathBuf {
    crate::model::storage::cache_dir().join("previews")
}

/// The notebook as it was when its picture was made, and the page after which that is named.
type Shown = BTreeMap<Uuid, (Stamp, Option<Uuid>)>;

/// Sharp pictures of the first pages, for the preview pane. They are on this computer only.
fn pictures(root: &Path, jobs: &[Job], dir: &Path) {
    let list = dir.join("made.json");
    let read = std::fs::read(&list).ok();
    let mut shown: Shown = read
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let was = shown.clone();
    let file = |page: &Uuid| dir.join(format!("{page}.png"));
    let wanted: HashSet<Uuid> = jobs.iter().map(|j| j.id).collect();
    shown.retain(|id, (_, page)| {
        let keep = wanted.contains(id);
        if let Some(page) = page.as_ref().filter(|_| !keep) {
            let _ = std::fs::remove_file(file(page));
        }
        keep
    });
    for job in jobs {
        let Some(source) = places::of(root, job.id) else {
            continue;
        };
        let Some(of) = stamp(&source) else { continue };
        let before = shown.get(&job.id).cloned();
        let there = |page: &Option<Uuid>| page.as_ref().is_none_or(|p| file(p).is_file());
        if before
            .as_ref()
            .is_some_and(|(s, page)| *s == of && there(page))
        {
            continue;
        }
        let Ok((nb, assets)) = archive::load_notes_archive(&source) else {
            continue;
        };
        let page = nb.pages.first().map(|p| p.id);
        if let Some((_, Some(old))) = before.filter(|b| b.1 != page) {
            let _ = std::fs::remove_file(file(&old));
        }
        let png = page.and_then(|page| Some((page, picture(&nb, &assets, job.word)?)));
        let _ = std::fs::create_dir_all(dir);
        if let Some((page, png)) = &png {
            let _ = archive::write_file_atomically(&file(page), png);
        }
        shown.insert(job.id, (of, png.map(|p| p.0)));
        // A large library takes a while, and the app may close.
        if let Ok(b) = serde_json::to_vec(&shown) {
            let _ = std::fs::write(&list, b);
        }
    }
    if was != shown
        && let Ok(b) = serde_json::to_vec(&shown)
    {
        let _ = archive::write_file_atomically(&list, &b);
    }
}

/// So many pages are in the preview pane, below each other.
const PAGES: usize = 4;
const WIDE: u32 = 900;

fn picture(nb: &Notebook, assets: &NotebookAssets, word: bool) -> Option<Vec<u8>> {
    use image::{RgbImage, imageops};
    let read = |png: &[u8]| Some(image::load_from_memory(png).ok()?.to_rgb8());
    let pages: Vec<RgbImage> = if word {
        let pdf = std::sync::Arc::new(crate::engine::wordcraft::export_text_document_pdf(
            &nb.title,
            &nb.flow_text,
            &nb.flow_meta,
            &nb.page_setup,
            &nb.word_data,
            assets,
        ));
        let page = |i| render_pdf_asset_thumb_png(pdf.clone(), i, WIDE).ok();
        (0..PAGES)
            .map_while(page)
            .filter_map(|p| read(&p))
            .collect()
    } else {
        let layers = ExportLayers::default();
        let page = |i| render_page_png(nb, assets, i, WIDE, layers).ok();
        let all = 0..nb.pages.len().min(PAGES);
        all.filter_map(page).filter_map(|p| read(&p)).collect()
    };
    let gap = 14;
    let tall = pages
        .iter()
        .map(|p| p.height() + gap)
        .sum::<u32>()
        .checked_sub(gap)?;
    let mut all = RgbImage::from_pixel(WIDE, tall, image::Rgb([222, 222, 226]));
    let mut y = 0;
    for p in &pages {
        imageops::replace(&mut all, p, 0, i64::from(y));
        y += p.height() + gap;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    all.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn source_time(s: Stamp) -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(s.1)
}

/// Another program has changed the copy.
fn keep(
    source: &Path,
    file: &Path,
    job: &Job,
    changed: Changed,
    tell: &Sender<Told>,
) -> Result<(), String> {
    let day = chrono::Local::now().format("%Y-%m-%d");
    let name = |i: usize| match i {
        1 => format!("{} ({day})", say("changed")),
        i => format!("{} ({day}, {i})", say("changed")),
    };
    if !job.word {
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("PDF");
        let mut all = (1..1000).map(|i| file.with_file_name(format!("{stem} {}.pdf", name(i))));
        let to = all.find(|f| !f.exists()).ok_or("no free name")?;
        std::fs::rename(file, &to).map_err(|e| e.to_string())?;
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let _ = tell.send(Told::Kept(name.into_owned()));
        return Ok(());
    }
    // As it is, before the next copy takes its place.
    if let Some(dir) = recovery::directory(source) {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut all = (1..1000).map(|i| dir.join(format!("{}.docx", name(i))));
        let to = all.find(|f| !f.exists()).ok_or("no free name")?;
        std::fs::copy(file, to).map_err(|e| e.to_string())?;
    }
    let read = office::import_with_assets(file, true, None)?;
    let _ = tell.send(Told::Word(job.id, Box::new(read), changed));
    Ok(())
}

fn draw(nb: &Notebook, assets: &NotebookAssets, word: bool) -> Result<Vec<u8>, String> {
    if word {
        let looks =
            crate::engine::richtext::decode_runs(&nb.flow_attrs, nb.flow_text.chars().count());
        return crate::engine::docx::to_docx_full(
            &nb.title,
            &nb.flow_text,
            &looks,
            &nb.flow_meta,
            &nb.page_setup,
            &nb.word_data,
            assets,
        );
    }
    if nb
        .pages
        .iter()
        .any(|p| p.text_boxes.iter().any(|t| t.font.is_some()))
    {
        super::sysfonts::scan_now();
    }
    let layers = ExportLayers {
        searchable_ink: true,
        ..ExportLayers::default()
    };
    let pages: Vec<usize> = (0..nb.pages.len()).collect();
    export_pdf_layers_to_bytes(nb, assets, &pages, layers)
}

fn put(nb: &mut Notebook, assets: &mut NotebookAssets, read: (Notebook, NotebookAssets)) {
    let (new, more) = read;
    nb.flow_text = new.flow_text;
    nb.flow_attrs = new.flow_attrs;
    nb.flow_meta = new.flow_meta;
    nb.page_setup = new.page_setup;
    nb.word_data = new.word_data;
    nb.modified_at = chrono::Utc::now();
    for (name, bytes) in more.files.iter() {
        assets.files.insert(name.clone(), bytes.clone());
    }
}

/// A Word file that was changed outside goes into its document. If the document has changed too,
/// it becomes one of its own.
fn take_word(
    app: &mut NoteSysApp,
    id: Uuid,
    mut read: (Notebook, NotebookAssets),
    changed: Changed,
) {
    let Some(meta) = app.library.notebooks.iter().find(|n| n.id == id) else {
        return;
    };
    let (title, folder, space) = (meta.title.clone(), meta.folder_id, meta.workspace.clone());
    let open = app.open_docs.iter().position(|d| d.notebook.id == id);
    let unsaved = open.is_some_and(|i| {
        app.open_docs[i].dirty || app.text_sessions.contains_key(&id) && app.active_tab == i
    });
    if changed == Changed::Both || unsaved {
        let nb = &mut read.0;
        nb.title = fill("{} (from Word)", &[&title]);
        nb.folder_id = folder;
        nb.workspace = space;
        let mut new = archive::build_notebook_meta(nb, 0);
        new.workspace.clone_from(&nb.workspace);
        app.library.notebooks.push(new);
        places::name_new(&places::root(), &mut app.library, nb.id);
        let file = archive::notebook_archive_path(nb.id);
        match archive::save_notes_archive(&file, nb, &read.1) {
            Ok(_) => app.notify(fill(
                "\u{201c}{}\u{201d} was changed here and in Word. The Word version is a document of its own now",
                &[&title],
            )),
            Err(e) => app.notify(e),
        }
        app.persist_library();
        return;
    }
    let before = say("Before the changes from Word");
    let result = match open {
        Some(i) => {
            let d = &mut app.open_docs[i];
            let kept = snapshots::capture_snapshot(&app_data_dir(), &d.notebook, &d.assets, before);
            kept.map(|_| {
                put(&mut d.notebook, &mut d.assets, read);
                d.notebook.touch();
                d.dirty = true;
                app.text_sessions.remove(&id);
            })
        }
        None => {
            let file = archive::notebook_archive_path(id);
            let lock = crate::model::replaced::lock(id);
            let _alone = lock.lock().unwrap_or_else(|e| e.into_inner());
            archive::load_notes_archive(&file).and_then(|(mut nb, mut assets)| {
                snapshots::capture_snapshot(&app_data_dir(), &nb, &assets, before)?;
                put(&mut nb, &mut assets, read);
                let size = archive::save_notes_archive(&file, &nb, &assets)?;
                let fresh = archive::build_notebook_meta(&nb, size);
                if let Some(m) = app.library.notebooks.iter_mut().find(|n| n.id == id) {
                    m.search_corpus = fresh.search_corpus;
                    m.modified_at = fresh.modified_at;
                    m.file_size_bytes = size;
                }
                Ok(())
            })
        }
    };
    match result {
        Ok(()) => app.notify(fill(
            "\u{201c}{}\u{201d} has the changes from Word",
            &[&title],
        )),
        Err(e) => app.notify(e),
    }
    app.persist_library();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::library::LibraryIndex;

    fn round(root: &Path, jobs: &[Job], made: &mut BTreeMap<Uuid, Copy>) -> Vec<Told> {
        let (tell, told) = std::sync::mpsc::channel();
        *made = work(root, jobs, std::mem::take(made), &tell);
        drop(tell);
        told.iter().collect()
    }

    fn age(file: &Path) {
        let f = std::fs::File::options().write(true).open(file).unwrap();
        let step = SystemTime::now() - Duration::from_secs(60);
        f.set_modified(step - Duration::from_nanos(u64::from(rand_step()) * 1000))
            .unwrap();
    }

    fn rand_step() -> u32 {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static N: AtomicU32 = AtomicU32::new(1);
        N.fetch_add(1, Relaxed)
    }

    #[test]
    fn copies_follow_and_changes_from_outside_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notebooks");
        let mut lib = LibraryIndex::default();
        let mut add = |mut nb: Notebook, text: &str| {
            nb.flow_text = text.into();
            lib.notebooks.push(archive::build_notebook_meta(&nb, 0));
            places::name_new(&root, &mut lib, nb.id);
            let file = places::of(&root, nb.id).unwrap();
            std::fs::create_dir_all(&root).unwrap();
            archive::save_notes_archive(&file, &nb, &NotebookAssets::default()).unwrap();
            age(&file);
            (nb, file)
        };
        let (mut essay, essay_file) =
            add(Notebook::new_text_document("Essay", None), "First words");
        let (sheet, _) = add(Notebook::new_whiteboard("Board", None), "");
        // Something of the user that is there already is not touched.
        std::fs::write(root.join("Board.pdf"), b"mine").unwrap();
        let job = |id, place: &str, word| Job {
            id,
            place: place.into(),
            word,
        };
        let jobs = [job(essay.id, "Essay", true), job(sheet.id, "Board", false)];
        let mut made = BTreeMap::new();
        assert!(round(&root, &jobs, &mut made).is_empty());
        assert_eq!(std::fs::read(root.join("Board.pdf")).unwrap(), b"mine");
        let pdf = std::fs::read(root.join("Board (2).pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let word = root.join("Essay.docx");
        let (nb, _) = office::import_with_assets(&word, true, None).unwrap();
        assert_eq!(nb.flow_text.trim(), "First words");
        let first = made.clone();
        assert!(round(&root, &jobs, &mut made).is_empty() && made == first);
        let seen = dir.path().join("previews");
        pictures(&root, &jobs, &seen);
        for nb in [&essay, &sheet] {
            let png = image::open(seen.join(format!("{}.png", nb.pages[0].id))).unwrap();
            assert_eq!(png.width(), WIDE);
        }
        pictures(&root, &jobs[..1], &seen);
        assert!(!seen.join(format!("{}.png", sheet.pages[0].id)).exists());

        // Another program writes the Word file and the PDF.
        essay.flow_text = "Words from outside".into();
        let bytes = draw(&essay, &NotebookAssets::default(), true).unwrap();
        std::fs::write(&word, &bytes).unwrap();
        std::fs::write(root.join("Board (2).pdf"), b"%PDF marked").unwrap();
        let told = round(&root, &jobs, &mut made);
        let [Told::Word(id, read, changed), Told::Kept(kept)] = &told[..] else {
            panic!("{}", told.len());
        };
        assert_eq!(*id, essay.id);
        assert_eq!(read.0.flow_text.trim(), "Words from outside");
        assert!(*changed == Changed::OnlyTheCopy);
        assert_eq!(std::fs::read(root.join(kept)).unwrap(), b"%PDF marked");
        assert_eq!(std::fs::read(&word).unwrap(), bytes);
        assert!(std::fs::read(root.join("Board (2).pdf")).unwrap() != b"%PDF marked");
        assert!(round(&root, &jobs, &mut made).is_empty());

        // Both have changed.
        essay.flow_text = "Words from here".into();
        archive::save_notes_archive(&essay_file, &essay, &NotebookAssets::default()).unwrap();
        age(&essay_file);
        essay.flow_text = "Words from there".into();
        let there = draw(&essay, &NotebookAssets::default(), true).unwrap();
        std::fs::write(&word, there).unwrap();
        let told = round(&root, &jobs, &mut made);
        assert!(matches!(&told[..], [Told::Word(_, _, Changed::Both)]));

        // Renamed, then deleted.
        places::hold();
        let renamed = [job(essay.id, "Essay 2", true)];
        std::fs::rename(&essay_file, root.join("Essay 2.notesysnote")).unwrap();
        lib.notebooks[0].file = Some("Essay 2.notesysnote".into());
        places::learn(&root, &lib);
        round(&root, &renamed, &mut made);
        assert!(root.join("Essay 2.docx").is_file() && !word.exists());
        assert!(!root.join("Board (2).pdf").exists() && root.join("Board.pdf").exists());
        round(&root, &[], &mut made);
        assert!(!root.join("Essay 2.docx").exists() && made.is_empty());
    }
}
