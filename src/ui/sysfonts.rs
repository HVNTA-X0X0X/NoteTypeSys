//! Fonts installed on the computer: found once in the background, loaded into egui on demand.
//!
//! The app font and any text box can use any of them. Only the family name and the file are kept
//! here; the font data is read when a family is first used.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Forgets kept text whenever egui has emptied its picture of all letters, which it does when the
/// picture is full or its options change. Text laid out before then points at the wrong letters.
///
/// egui does not report this. But it forgets its own texts at the same moment, so a text that is
/// asked for in every pass is the same object until then.
pub fn watch_letters(ctx: &egui::Context) {
    ctx.on_begin_pass(
        "letters",
        std::sync::Arc::new(|ui: &mut egui::Ui| {
            let ctx = ui.ctx();
            let now = ctx.fonts_mut(|f| {
                f.layout_no_wrap("a".into(), egui::FontId::default(), egui::Color32::WHITE)
            });
            let id = egui::Id::unique("letters").with(ctx.viewport_id());
            let before: Option<std::sync::Arc<egui::Galley>> = ctx.data_mut(|d| d.get_temp(id));
            if before.is_some_and(|b| std::sync::Arc::ptr_eq(&b, &now)) {
                return;
            }
            ctx.data_mut(|d| d.insert_temp(id, now));
            super::canvas::forget_kept_text();
            super::wordcraft_panels::forget_kept_text();
        }),
    );
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SysFont {
    pub family: String,
    /// Regular, bold, italic, bold italic; what there is of them.
    pub styles: [Option<Face>; 4],
}

impl SysFont {
    /// What draws plain text.
    pub fn plain(&self) -> Option<&Face> {
        self.styles.iter().flatten().next()
    }
}

/// A font in a file. Collections hold more than one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Face {
    pub path: PathBuf,
    pub index: u32,
}

fn store() -> &'static RwLock<Vec<SysFont>> {
    static S: OnceLock<RwLock<Vec<SysFont>>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(Vec::new()))
}

/// Directories that hold fonts on this platform.
pub fn font_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();

    if let Some(root) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
        v.push(PathBuf::from(root).join("Fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        v.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
        // Fonts that Office has fetched, such as Aptos.
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let office = Path::new("Microsoft").join("FontCache").join("4");
            v.push(PathBuf::from(local).join(office).join("CloudFonts"));
        }
    }

    v
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 4 {
                walk(&p, depth + 1, out);
            }
        } else if matches!(
            p.extension()
                .and_then(|x| x.to_str())
                .map(|x| x.to_ascii_lowercase())
                .as_deref(),
            Some("ttf" | "otf" | "ttc" | "otc")
        ) {
            out.push(p);
        }
    }
}

/// (family, style in small letters) from a font file's name table.
pub fn describe(bytes: &[u8], index: u32) -> Option<(String, String)> {
    let face = ttf_parser::Face::parse(bytes, index).ok()?;
    let name = |id: u16| {
        face.names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .find_map(|n| n.to_string())
    };
    let family = name(16).or_else(|| name(1))?;
    let style = name(17)
        .or_else(|| name(2))
        .unwrap_or_default()
        .to_ascii_lowercase();
    (!family.trim().is_empty()).then(|| (family.trim().to_string(), style))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FontCache {
    sig: u64,
    fonts: Vec<SysFont>,
}

fn dir_signature(files: &[PathBuf]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ (files.len() as u64);
    for p in files {
        if let Ok(m) = std::fs::metadata(p) {
            let len = m.len();
            let secs = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            h = h.wrapping_mul(0x100000001b3) ^ len ^ secs.rotate_left(19);
        }
    }
    h
}

fn be_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn decode_name_string(platform: u16, raw: &[u8]) -> Option<String> {
    if platform == 3 || platform == 0 {
        if raw.len() < 2 || !raw.len().is_multiple_of(2) {
            return None;
        }
        let u16s: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&u16s).ok()
    } else if platform == 1 {
        Some(raw.iter().map(|&b| b as char).collect())
    } else {
        None
    }
}

fn parse_sfnt_name_table(data: &[u8]) -> Option<(String, String)> {
    if data.len() < 6 {
        return None;
    }
    let count = be_u16(&data[2..4]) as usize;
    let string_offset = be_u16(&data[4..6]) as usize;
    let records_end = 6usize.checked_add(count.checked_mul(12)?)?;
    if records_end > data.len() || string_offset > data.len() {
        return None;
    }
    let pick_best = |target_id: u16| -> Option<String> {
        let mut best_rank = u8::MAX;
        let mut best = None;
        for idx in 0..count {
            let rec = &data[6 + idx * 12..18 + idx * 12];
            let platform = be_u16(&rec[0..2]);
            let lang = be_u16(&rec[4..6]);
            let name_id = be_u16(&rec[6..8]);
            if name_id != target_id {
                continue;
            }
            let len = be_u16(&rec[8..10]) as usize;
            let off = string_offset.checked_add(be_u16(&rec[10..12]) as usize)?;
            let end = off.checked_add(len)?;
            if end > data.len() {
                continue;
            }
            let rank = match (platform, lang) {
                (3, 0x0409) => 0,
                (3, _) => 1,
                (0, _) => 2,
                (1, 0) => 3,
                (1, _) => 4,
                _ => continue,
            };
            if rank < best_rank
                && let Some(s) = decode_name_string(platform, &data[off..end])
                && !s.trim().is_empty()
            {
                best_rank = rank;
                best = Some(s);
                if rank == 0 {
                    break;
                }
            }
        }
        best
    };
    let family = pick_best(16).or_else(|| pick_best(1))?;
    let style = pick_best(17)
        .or_else(|| pick_best(2))
        .unwrap_or_default()
        .to_ascii_lowercase();
    (!family.trim().is_empty()).then(|| (family.trim().to_string(), style))
}

/// Where a style belongs in [`SysFont::styles`], and how well it fits there (0 is best).
fn slot(style: &str) -> Option<(usize, u8)> {
    let slanted = style.contains("italic") || style.contains("oblique");
    let rest = style.replace("italic", "").replace("oblique", "");
    let i = 2 * usize::from(slanted);
    match rest.trim() {
        "" | "regular" | "normal" | "roman" => Some((i, 0)),
        "book" | "text" => Some((i, 1)),
        "medium" => Some((i, 2)),
        "bold" => Some((1 + i, 0)),
        "semibold" | "demibold" | "demi" | "heavy" | "black" => Some((1 + i, 1)),
        _ if !slanted => Some((0, 3)),
        _ => None,
    }
}

/// The fonts in a file: (family, style, index).
fn faces(path: &Path) -> Vec<(String, String, u32)> {
    let mut head = [0u8; 12];
    let read = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    if read.is_err() {
        return Vec::new();
    }
    let many = match &head[..4] == b"ttcf" {
        true => be_u32(&head[8..12]).min(64),
        false => 1,
    };
    (0..many)
        .filter_map(|i| describe_file(path, i).map(|(family, style)| (family, style, i)))
        .collect()
}

/// Read only the OpenType table directory + `name` table from disk instead of reading full font files.
fn describe_file(path: &Path, index: u32) -> Option<(String, String)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 12];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..4] == b"ttcf" {
        // Where each font of the collection starts.
        f.seek(SeekFrom::Start(12 + 4 * u64::from(index))).ok()?;
        let mut at = [0u8; 4];
        f.read_exact(&mut at).ok()?;
        f.seek(SeekFrom::Start(u64::from(be_u32(&at)))).ok()?;
        f.read_exact(&mut hdr).ok()?;
    }
    let tag = &hdr[0..4];
    let is_sfnt = tag == [0, 1, 0, 0] || tag == b"OTTO" || tag == b"true";
    if is_sfnt {
        let num_tables = be_u16(&hdr[4..6]) as usize;
        if num_tables > 0 && num_tables <= 256 {
            let mut dir = vec![0u8; num_tables * 16];
            if f.read_exact(&mut dir).is_ok() {
                for rec in dir.as_chunks::<16>().0 {
                    if &rec[0..4] == b"name" {
                        let off = be_u32(&rec[8..12]) as u64;
                        let len = (be_u32(&rec[12..16]) as usize).min(512 * 1024);
                        if len >= 6 && f.seek(SeekFrom::Start(off)).is_ok() {
                            let mut buf = vec![0u8; len];
                            if f.read_exact(&mut buf).is_ok()
                                && let Some(res) = parse_sfnt_name_table(&buf)
                            {
                                return Some(res);
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
    let meta_len = f.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    if meta_len > 40_000_000 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    describe(&bytes, index)
}

fn scan() {
    let mut files = Vec::new();
    for d in font_dirs() {
        walk(&d, 0, &mut files);
    }
    files.sort();
    let sig = dir_signature(&files);
    let cache_path = crate::model::storage::cache_dir().join("sysfonts_v2.json");
    if let Ok(bytes) = std::fs::read(&cache_path)
        && let Ok(cached) = serde_json::from_slice::<FontCache>(&bytes)
        && cached.sig == sig
    {
        if let Ok(mut w) = store().write() {
            *w = cached.fonts;
        }
        return;
    }
    type Found = [Option<(u8, Face)>; 4];
    let mut found: std::collections::BTreeMap<String, Found> = Default::default();
    for path in files {
        for (family, style, index) in faces(&path) {
            // Names with an at sign are the upright halves of East Asian fonts.
            let Some((i, rank)) = slot(&style).filter(|_| !family.starts_with('@')) else {
                continue;
            };
            let place = &mut found.entry(family).or_default()[i];
            if place.as_ref().is_none_or(|p| rank < p.0) {
                let path = path.clone();
                *place = Some((rank, Face { path, index }));
            }
        }
    }
    let list: Vec<SysFont> = found
        .into_iter()
        .map(|(family, styles)| SysFont {
            family,
            styles: styles.map(|s| s.map(|s| s.1)),
        })
        .collect();
    if let Ok(json) = serde_json::to_vec(&FontCache {
        sig,
        fonts: list.clone(),
    }) {
        let _ = std::fs::create_dir_all(cache_path.parent().unwrap_or_else(|| Path::new(".")));
        let _ = std::fs::write(&cache_path, json);
    }
    if let Ok(mut w) = store().write() {
        *w = list;
    }
}

/// Start finding fonts on a background thread (once).
pub fn start_scan() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_ok() {
        crate::engine::job_pool::JobPool::global().spawn_background(scan);
    }
}

/// Find the fonts right here, for a command-line run.
pub fn scan_now() {
    scan();
}

/// The fonts found so far (empty until the scan finishes), sorted by family.
pub fn list() -> Vec<SysFont> {
    store().read().map(|l| l.clone()).unwrap_or_default()
}

/// The file of an installed font, for exports. Waits for nothing: before the first scan is done the
/// app's own font stands in.
pub fn font_file(
    family: &str,
    bold: bool,
    italic: bool,
) -> Option<crate::engine::text_outline::NamedFont> {
    let styles = styles_of(family)?;
    // The style itself, or what is nearest: weight counts more than slant.
    let wanted = usize::from(bold) + 2 * usize::from(italic);
    let near = [wanted, wanted & 1, wanted & 2, 0, 1, 2, 3];
    let (style, face) = near
        .into_iter()
        .find_map(|i| Some((i, styles[i].as_ref()?)))?;
    let bytes = std::fs::read(&face.path).ok()?;
    Some(crate::engine::text_outline::NamedFont {
        file: (std::sync::Arc::new(bytes), face.index),
        bold: style & 1 != 0,
        italic: style & 2 != 0,
    })
}

pub fn styles_of(family: &str) -> Option<[Option<Face>; 4]> {
    let fonts = store().read().ok()?;
    let font = fonts
        .iter()
        .find(|f| f.family.eq_ignore_ascii_case(family))?;
    Some(font.styles.clone())
}

pub fn face_of(family: &str) -> Option<Face> {
    styles_of(family)?.into_iter().flatten().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_font_describes_itself() {
        let bytes = crate::ui::theme::NOTESYS_SANS_TTF;
        let (family, style) = describe(bytes, 0).expect("name table");
        assert!(family.contains("Allo"), "{family}");
        assert_eq!(slot(&style), Some((0, 0)), "{style}");
    }

    #[test]
    fn styles_find_their_place() {
        for (style, place) in [
            ("regular", Some((0, 0))),
            ("bold", Some((1, 0))),
            ("italic", Some((2, 0))),
            ("bold italic", Some((3, 0))),
            ("semibold", Some((1, 1))),
            ("light", Some((0, 3))),
            ("light italic", None),
        ] {
            assert_eq!(slot(style), place, "{style}");
        }
    }

    #[test]
    fn garbage_is_not_a_font() {
        assert!(describe(b"not a font at all", 0).is_none());
        assert!(describe(&[], 0).is_none());
    }
}
