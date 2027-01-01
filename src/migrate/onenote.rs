//! OneNote sections (`.one`) and exported notebooks (`.onepkg`) into NoteTypeSys.
//!
//! `onenote_parser` reads the revision store and its objects (MS-ONESTORE and MS-ONE, from the
//! desktop app and from OneDrive). [`build`] turns its pages into pages of the app: titles, outlines
//! where they stood, text with its looks, lists, tables, pictures and ink as strokes. [`cabinet`]
//! unpacks a `.onepkg`. A section that cannot be read is searched for text and pictures ([`scan`]).
//!
//! The files come from anywhere: each section is read on its own thread with much room for nested
//! things, and a crash there is a section that cannot be read.

mod build;
mod cabinet;
mod flow;
mod scan;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

use onenote_parser::{FileSystem, Parser};
use typed_path::{TypedPath, TypedPathBuf};

use crate::model::archive::NotebookAssets;
use crate::model::document::{
    CoverStyle, Notebook, OutlineItem, Page, PaperSize, PaperTemplate, PaperTheme,
};
use crate::model::ink::RgbaColor;

const ONENOTE_GUID_HEADER: [u8; 16] = [
    0xE4, 0x52, 0x5C, 0x7B, 0x8C, 0xD8, 0xA7, 0x4D, 0xAE, 0xB1, 0x53, 0x78, 0xD0, 0x29, 0x96, 0xD3,
];
/// All that a package may unpack to.
const MAX_ALL: u64 = 1 << 30;
const STACK: usize = 64 << 20;

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Debug)]
pub struct OneNoteConversion {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub warnings: Vec<String>,
}

pub fn convert(src: &Path, title: &str) -> Result<OneNoteConversion, String> {
    let raw = std::fs::read(src).map_err(|e| format!("Read OneNote file: {e}"))?;
    if raw.is_empty() {
        return Err("OneNote file is empty".to_owned());
    }
    convert_bytes(&raw, title)
}

pub fn convert_bytes(raw: &[u8], title: &str) -> Result<OneNoteConversion, String> {
    let mut warnings = Vec::new();
    let files = if raw.starts_with(b"PK\x03\x04") {
        unzip(raw)
    } else if raw.starts_with(b"MSCF") {
        apart(|| cabinet::unpack(raw)).flatten().unwrap_or_default()
    } else {
        Files::new()
    };
    let files: Files = files.into_iter().map(|(n, b)| (clean(&n), b)).collect();
    let names = in_order(&files);

    let mut nb = Notebook::new(
        title.to_owned(),
        None,
        CoverStyle::Custom {
            background: RgbaColor::rgb(119, 25, 170),
            accent: RgbaColor::rgb(160, 72, 210),
        },
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.pages.clear();
    let mut rest = build::Rest::default();

    if names.is_empty() {
        if raw.len() >= 16 && raw[..16] != ONENOTE_GUID_HEADER && !raw.starts_with(b"MSCF") {
            warnings.push(
                "OneNote section header GUID did not match standard MS-ONESTORE; ran heuristic text/image recovery."
                    .to_owned(),
            );
        }
        let (pages, outline) = section(raw, None, &mut rest, 0);
        (nb.pages, nb.outline) = (pages, outline);
    }
    for name in &names {
        let Some(bytes) = files.get(name) else {
            continue;
        };
        let first = nb.pages.len();
        let mut folders: Vec<&str> = name.split('/').collect();
        let file = folders.pop().unwrap_or(name);
        let shown = file.rsplit_once('.').map_or(file, |f| f.0);
        let shown = (names.len() > 1).then_some(shown);
        let (pages, outline) = section(bytes, shown, &mut rest, first);
        nb.pages.extend(pages);
        // Groups of sections are folders in the package.
        let mut list = &mut nb.outline;
        for group in folders.into_iter().chain(shown) {
            if list.last().is_none_or(|i| i.title != group) {
                list.push(OutlineItem {
                    title: group.to_owned(),
                    page_index: first,
                    children: Vec::new(),
                });
            }
            let last = list.len() - 1;
            list = &mut list[last].children;
        }
        list.extend(outline);
    }

    if nb.pages.is_empty() {
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
    }
    if rest.skipped > 0 {
        warnings.push(format!(
            "{} pictures or objects could not be read",
            rest.skipped
        ));
    }
    if rest.recordings {
        warnings.push("Recordings are not taken over".into());
    }
    let mut assets = NotebookAssets::default();
    assets.files.extend(rest.files);
    Ok(OneNoteConversion {
        notebook: nb,
        assets,
        warnings,
    })
}

/// Runs `f` on a thread of its own. A crash gives nothing.
fn apart<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(s, f)
            .ok()?
            .join()
            .ok()
    })
}

/// The pages of a section, and their titles as an outline. `first` is where its pages begin.
fn section(
    bytes: &[u8],
    name: Option<&str>,
    rest: &mut build::Rest,
    first: usize,
) -> (Vec<Page>, Vec<OutlineItem>) {
    let read = apart(|| {
        let parser = Parser::new_with_fs(Package::default());
        let section = parser.parse_section_buffer(bytes, "section.one".into());
        let mut rest = build::Rest::default();
        let made = build::pages(&section.ok()?, &mut rest);
        Some((made, rest))
    });
    let Some((made, more)) = read.flatten().filter(|r| !r.0.is_empty()) else {
        // Handwriting is lost at least, so this counts as something that could not be read.
        rest.skipped += 1;
        return (scan::pages(bytes, name, &mut rest.files), Vec::new());
    };
    rest.files.extend(more.files);
    rest.skipped += more.skipped;
    rest.recordings |= more.recordings;
    let mut pages = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();
    for m in made {
        let item = OutlineItem {
            title: m.title,
            page_index: first + pages.len(),
            children: Vec::new(),
        };
        pages.extend(m.pages);
        if item.title.is_empty() {
            continue;
        }
        // A page below another one belongs to it.
        let mut list = &mut outline;
        for _ in 1..m.level {
            if list.is_empty() {
                break;
            }
            let last = list.len() - 1;
            list = &mut list[last].children;
        }
        list.push(item);
    }
    (pages, outline)
}

// ---- packages -----------------------------------------------------------------------------------

/// The path of a file in a package, with nothing in it that leads out of the package.
fn clean(name: &str) -> String {
    let parts = name.split(['/', '\\']);
    let parts: Vec<_> = parts.filter(|p| !matches!(*p, "" | "." | "..")).collect();
    parts.join("/")
}

fn has_ending(name: &str, ending: &str) -> bool {
    let at = name.len().checked_sub(ending.len());
    at.and_then(|at| name.get(at..))
        .is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

fn unzip(raw: &[u8]) -> Files {
    let mut out = Files::new();
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(raw)) else {
        return out;
    };
    let mut left = MAX_ALL;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index(i) else { continue };
        let name = crate::model::zip_names::text(entry.name(), entry.name_raw());
        if !has_ending(&name, ".one") && !has_ending(&name, ".onetoc2") {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.take(left).read_to_end(&mut bytes).is_ok() {
            left -= bytes.len() as u64;
            out.insert(name, bytes);
        }
    }
    out
}

/// The sections of a package in the order the notebook shows them. Those it does not name are last.
fn in_order(files: &Files) -> Vec<String> {
    let contents = files.keys().filter(|n| has_ending(n, ".onetoc2"));
    let contents = contents.min_by_key(|n| n.matches('/').count());
    let named = contents.and_then(|toc| {
        apart(|| {
            let seen = Mutex::new(Vec::new());
            let package = Package {
                files: Some(files),
                seen: Some(&seen),
            };
            // It opens the sections one after the other, which is all that is wanted here.
            let _ = Parser::new_with_fs(package).parse_notebook(toc.as_str().into());
            seen.into_inner().unwrap_or_default()
        })
    });
    let mut out: Vec<String> = Vec::new();
    let mut known = rustc_hash::FxHashSet::default();
    for name in named.unwrap_or_default().iter().chain(files.keys()) {
        let is_section = has_ending(name, ".one") && files.contains_key(name);
        let is_thrown_away = name.split('/').any(|p| p == "OneNote_RecycleBin");
        if is_section && !is_thrown_away && known.insert(name) {
            out.push(name.clone());
        }
    }
    out
}

/// The files of a package for the parser, which cannot reach the files on the computer. It notes the
/// sections that are asked for and gives none of them.
#[derive(Clone, Copy, Default)]
struct Package<'a> {
    files: Option<&'a Files>,
    seen: Option<&'a Mutex<Vec<String>>>,
}

impl Package<'_> {
    fn names(&self) -> impl Iterator<Item = &String> {
        self.files.into_iter().flat_map(|f| f.keys())
    }
}

fn no<T>() -> std::io::Result<T> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn path_of(path: TypedPath) -> String {
    clean(&path.to_string_lossy())
}

impl FileSystem for Package<'_> {
    fn is_directory(&self, path: TypedPath) -> std::io::Result<bool> {
        let folder = path_of(path) + "/";
        Ok(self.names().any(|n| n.starts_with(&folder)))
    }

    fn read_dir(&self, path: TypedPath) -> std::io::Result<Vec<TypedPathBuf>> {
        let folder = path_of(path) + "/";
        let inside = self.names().filter(|n| {
            n.strip_prefix(&folder)
                .is_some_and(|rest| !rest.contains('/'))
        });
        Ok(inside.map(TypedPathBuf::from_unix).collect())
    }

    fn read_file(&self, path: TypedPath) -> std::io::Result<Vec<u8>> {
        let name = path_of(path);
        if has_ending(&name, ".onetoc2") {
            let found = self.files.and_then(|f| f.get(&name));
            return found.cloned().ok_or(std::io::ErrorKind::NotFound.into());
        }
        if let Some(Ok(mut seen)) = self.seen.map(Mutex::lock) {
            seen.push(name);
        }
        no()
    }

    fn exists(&self, path: TypedPath) -> std::io::Result<bool> {
        let name = path_of(path);
        let is_file = self.files.is_some_and(|f| f.contains_key(&name));
        let folder = name + "/";
        Ok(is_file || self.names().any(|n| n.starts_with(&folder)))
    }

    fn canonicalize(&self, path: TypedPath) -> std::io::Result<TypedPathBuf> {
        Ok(path.to_path_buf())
    }

    fn write_file(&self, _: TypedPath, _: &[u8]) -> std::io::Result<()> {
        no()
    }

    fn stream_to_file(&self, _: TypedPath, _: &mut dyn Read) -> std::io::Result<()> {
        no()
    }

    fn make_dir(&self, _: TypedPath) -> std::io::Result<()> {
        no()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A section of OneNote 2016, from the tests of Microsoft (MIT, see the licence beside it). The
    /// names of people in it were written over.
    const SECTION: &[u8] = include_bytes!("../../tests/data/onenote/OneWithFileData.one");

    fn texts(nb: &Notebook) -> Vec<&str> {
        let boxes = nb.pages.iter().flat_map(|p| &p.text_boxes);
        boxes.map(|b| b.text.as_str()).collect()
    }

    #[test]
    fn extracts_utf16le_notes_from_onenote_section_bytes() {
        let mut data = ONENOTE_GUID_HEADER.to_vec();
        data.extend_from_slice(&[0u8; 8]);
        for u in "Organic Chemistry Lecture 4".encode_utf16() {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.extend_from_slice(&[0, 0, 0, 0]);
        let conv = convert_bytes(&data, "Chem Section").unwrap();
        assert_eq!(conv.notebook.pages.len(), 1);
        assert!(
            conv.notebook.pages[0]
                .text_boxes
                .iter()
                .any(|tb| tb.text.contains("Organic Chemistry"))
        );
    }

    #[test]
    fn reads_a_real_section() {
        let c = convert_bytes(SECTION, "Work").unwrap();
        assert_eq!(c.notebook.pages.len(), 1);
        assert_eq!(
            texts(&c.notebook),
            ["2019年3月14日   17:06", "testing.docx"]
        );
        let date = &c.notebook.pages[0].text_boxes[0];
        assert_eq!(date.font_size_pt, 10.0);
        assert_eq!(date.color, RgbaColor::rgb(118, 118, 118));
        assert_eq!(c.warnings, ["1 pictures or objects could not be read"]);
    }

    #[test]
    fn a_damaged_section_gives_a_note_and_no_crash() {
        for cut in (0..SECTION.len()).step_by(1777).filter(|n| *n > 0) {
            assert!(
                !convert_bytes(&SECTION[..cut], "x")
                    .unwrap()
                    .notebook
                    .pages
                    .is_empty()
            );
        }
        // The same places each time.
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize
        };
        for _ in 0..40 {
            let mut bad = SECTION.to_vec();
            for _ in 0..12 {
                let at = next() % bad.len();
                bad[at] = next() as u8;
            }
            assert!(!convert_bytes(&bad, "x").unwrap().notebook.pages.is_empty());
        }
    }

    #[test]
    fn a_package_has_all_its_sections() {
        let mut all = SECTION.to_vec();
        all.extend(b"broken");
        all.extend(SECTION);
        let blocks: Vec<_> = all.chunks(32768).map(|c| (c.to_vec(), c.len())).collect();
        let size = SECTION.len();
        let files = [
            ("Group\\Second.one", size),
            ("A broken one.one", 6),
            ("OneNote_RecycleBin\\Old.one", size),
        ];
        let c = convert_bytes(&cabinet::pack(0, &blocks, &files), "Work").unwrap();
        let nb = &c.notebook;
        assert_eq!(nb.pages.len(), 2);
        assert!(texts(nb).contains(&"testing.docx"));
        assert_eq!(nb.outline[0].title, "A broken one");
        assert_eq!(
            (nb.outline[1].title.as_str(), nb.outline[1].page_index),
            ("Group", 1)
        );
        assert_eq!(nb.outline[1].children[0].title, "Second");
        // A package that cannot be unpacked is still a note.
        assert!(convert_bytes(b"MSCF and no more of it", "x").is_ok());
    }

    fn contents(all: &[OutlineItem]) -> String {
        let one = |i: &OutlineItem| match i.children.is_empty() {
            true => format!("{} {}", i.title, i.page_index),
            false => format!("{} {} [{}]", i.title, i.page_index, contents(&i.children)),
        };
        all.iter().map(one).collect::<Vec<_>>().join(", ")
    }

    /// `NOTESYS_ONENOTE_SAMPLES` names a folder with sections. Other people's cannot be kept here.
    #[test]
    fn reads_the_samples_of_this_computer() {
        let Some(root) = std::env::var_os("NOTESYS_ONENOTE_SAMPLES") else {
            return;
        };
        let mut folders = vec![std::path::PathBuf::from(&root)];
        let mut report = String::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = path.to_string_lossy().into_owned();
                if !has_ending(&name, ".one") && !has_ending(&name, ".onepkg") {
                    continue;
                }
                let start = std::time::Instant::now();
                let c = convert(&path, "Sample").unwrap();
                report += &format!("{name}: {:?} {:?}\n", start.elapsed(), c.warnings);
                report += &format!("  {}\n", contents(&c.notebook.outline));
                for p in &c.notebook.pages {
                    report += &format!(
                        "  {:.0}x{:.0} mm: {} strokes, {} boxes, {} pictures, {} shapes, {} links, {} marks\n",
                        p.width_mm,
                        p.height_mm,
                        p.strokes.len(),
                        p.text_boxes.len(),
                        p.images.len(),
                        p.shapes.len(),
                        p.hyperlinks.len(),
                        p.text_markups.len(),
                    );
                }
                let bytes = crate::model::archive::encode_notesysnote(&c.notebook, &c.assets);
                let (back, _) = crate::model::archive::decode_notesysnote(&bytes.unwrap()).unwrap();
                assert_eq!(back.pages.len(), c.notebook.pages.len());
                if let Some(out) = std::env::var_os("NOTESYS_ONENOTE_OUT") {
                    let safe: String = name
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                        .collect();
                    let short = &safe[safe.len().saturating_sub(60)..];
                    let json = serde_json::to_string(&c.notebook.pages).unwrap();
                    std::fs::write(Path::new(&out).join(format!("{short}.json")), json).unwrap();
                    for (n, b) in &c.assets.files {
                        std::fs::write(Path::new(&out).join(n), b).unwrap();
                    }
                }
            }
        }
        if let Some(out) = std::env::var_os("NOTESYS_ONENOTE_OUT") {
            std::fs::write(Path::new(&out).join("report.txt"), report).unwrap();
        }
    }
}
