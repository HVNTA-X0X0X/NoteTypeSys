use std::collections::VecDeque;

use uuid::Uuid;

use crate::model::document::Page;
use crate::model::ink::{PageImage, Stroke, TextBox, VectorShape};

const MAX_UNDO_DEPTH: usize = 120;
/// Cap heavy full-page snapshots so NoteTypeSys stays well inside the <= 150 MiB RSS target.
const MAX_PAGE_SNAPSHOTS: usize = 8;
/// Hard byte budget for in-memory undo/redo history (24 MiB) so large notebooks never spike RAM.
const MAX_UNDO_BYTES: usize = 24 * 1024 * 1024;

#[derive(Debug, Clone)]
enum UndoEntry {
    PageSnapshot {
        page_index: usize,
        page: Box<Page>,
    },
    SpilledPageSnapshot {
        page_index: usize,
        page_id: Uuid,
        spill: Spill,
    },
    PushStroke {
        page_index: usize,
        page_id: Uuid,
        stroke: Stroke,
    },
}

impl UndoEntry {
    fn page_id(&self) -> Uuid {
        match self {
            UndoEntry::PageSnapshot { page, .. } => page.id,
            UndoEntry::SpilledPageSnapshot { page_id, .. }
            | UndoEntry::PushStroke { page_id, .. } => *page_id,
        }
    }

    fn approx_bytes(&self) -> usize {
        match self {
            UndoEntry::PageSnapshot { page, .. } => {
                let strokes: usize = page
                    .strokes
                    .iter()
                    .map(|s| 128 + s.samples.len() * 24)
                    .sum();
                1024 + strokes
                    + page.text_boxes.len() * 256
                    + page.shapes.len() * 256
                    + page.images.len() * 128
                    + page.pdf_text_spans.len() * 64
                    + page.ocr_spans.len() * 64
            }
            UndoEntry::PushStroke { stroke, .. } => 128 + stroke.samples.len() * 24,
            UndoEntry::SpilledPageSnapshot { .. } => 96,
        }
    }
}

/// Object-level difference entry used by the Visual Document Time Machine (C002/F320).
#[derive(Debug, Clone)]
pub enum ObjectDiffItem {
    Stroke {
        id: Uuid,
        summary: String,
        stroke: Stroke,
    },
    TextBox {
        id: Uuid,
        summary: String,
        text_box: TextBox,
    },
    Shape {
        id: Uuid,
        summary: String,
        shape: VectorShape,
    },
    Image {
        id: Uuid,
        summary: String,
        image: PageImage,
    },
}

impl ObjectDiffItem {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Stroke { .. } => "Ink Stroke",
            Self::TextBox { .. } => "Text Box",
            Self::Shape { .. } => "Vector Shape",
            Self::Image { .. } => "Image",
        }
    }
    pub fn summary(&self) -> &str {
        match self {
            Self::Stroke { summary, .. }
            | Self::TextBox { summary, .. }
            | Self::Shape { summary, .. }
            | Self::Image { summary, .. } => summary,
        }
    }
}

/// Compute object-level differences between an older revision of a page and the current page so the
/// user can selectively restore a single deleted or modified stroke, text box, shape, or image.
pub fn diff_page_objects(older: &Page, current: &Page) -> Vec<ObjectDiffItem> {
    use rustc_hash::FxHashMap;
    let mut diffs = Vec::new();
    let cur_strokes: FxHashMap<Uuid, &Stroke> = current.strokes.iter().map(|c| (c.id, c)).collect();
    for s in &older.strokes {
        let changed = cur_strokes.get(&s.id).is_none_or(|c| {
            c.samples.len() != s.samples.len()
                || c.color != s.color
                || (c.base_width_mm - s.base_width_mm).abs() > 1e-3
        });
        if changed {
            diffs.push(ObjectDiffItem::Stroke {
                id: s.id,
                summary: format!("{:?} stroke ({} pts)", s.tool, s.samples.len()),
                stroke: s.clone(),
            });
        }
    }
    let cur_boxes: FxHashMap<Uuid, &TextBox> =
        current.text_boxes.iter().map(|c| (c.id, c)).collect();
    for tb in &older.text_boxes {
        let changed = cur_boxes.get(&tb.id).is_none_or(|c| {
            c.text != tb.text || (c.x - tb.x).abs() > 0.2 || (c.y - tb.y).abs() > 0.2
        });
        if changed {
            let preview: String = tb.text.chars().take(42).collect();
            diffs.push(ObjectDiffItem::TextBox {
                id: tb.id,
                summary: format!("Text: \"{}\"", preview.replace('\n', " ")),
                text_box: tb.clone(),
            });
        }
    }
    let cur_shapes: FxHashMap<Uuid, &VectorShape> =
        current.shapes.iter().map(|c| (c.id, c)).collect();
    for sh in &older.shapes {
        let changed = cur_shapes
            .get(&sh.id)
            .is_none_or(|c| c.points != sh.points || c.stroke_color != sh.stroke_color);
        if changed {
            diffs.push(ObjectDiffItem::Shape {
                id: sh.id,
                summary: format!("{:?} shape ({} pts)", sh.kind, sh.points.len()),
                shape: sh.clone(),
            });
        }
    }
    let cur_images: FxHashMap<Uuid, &PageImage> =
        current.images.iter().map(|c| (c.id, c)).collect();
    for im in &older.images {
        let changed = cur_images.get(&im.id).is_none_or(|c| {
            (c.x - im.x).abs() > 0.2
                || (c.y - im.y).abs() > 0.2
                || (c.width - im.width).abs() > 0.2
                || (c.rotation_deg - im.rotation_deg).abs() > 0.2
        });
        if changed {
            diffs.push(ObjectDiffItem::Image {
                id: im.id,
                summary: format!(
                    "Image {} ({:.0}×{:.0} mm)",
                    im.asset_name, im.width, im.height
                ),
                image: im.clone(),
            });
        }
    }
    diffs
}

/// Restore one single object from an older revision onto `target_page` without rolling back newer edits.
pub fn restore_single_object(target_page: &mut Page, item: &ObjectDiffItem) {
    match item {
        ObjectDiffItem::Stroke { id, stroke, .. } => {
            if let Some(slot) = target_page.strokes.iter_mut().find(|s| s.id == *id) {
                *slot = stroke.clone();
            } else {
                target_page.strokes.push(stroke.clone());
            }
            target_page.bump_ink();
        }
        ObjectDiffItem::TextBox { id, text_box, .. } => {
            if let Some(slot) = target_page.text_boxes.iter_mut().find(|t| t.id == *id) {
                *slot = text_box.clone();
            } else {
                target_page.text_boxes.push(text_box.clone());
            }
            target_page.bump_dirty();
        }
        ObjectDiffItem::Shape { id, shape, .. } => {
            if let Some(slot) = target_page.shapes.iter_mut().find(|s| s.id == *id) {
                *slot = shape.clone();
            } else {
                target_page.shapes.push(shape.clone());
            }
            target_page.bump_shape();
        }
        ObjectDiffItem::Image { id, image, .. } => {
            if let Some(slot) = target_page.images.iter_mut().find(|im| im.id == *id) {
                *slot = image.clone();
            } else {
                target_page.images.push(image.clone());
            }
            target_page.bump_dirty();
        }
    }
}

/// An older page that lies in the temporary folder to save memory. Windows deletes the file when it
/// is closed, also after a crash, and it can only be read while the app runs: the key is nowhere
/// else. Pages of locked notebooks pass through here too.
#[derive(Debug, Clone)]
struct Spill(std::sync::Arc<std::sync::Mutex<std::fs::File>>, [u8; 12]);

fn spill_cipher() -> Option<chacha20poly1305::ChaCha20Poly1305> {
    use chacha20poly1305::KeyInit as _;
    static KEY: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
    let key = KEY.get_or_init(|| {
        let mut key = [0; 32];
        getrandom::getrandom(&mut key).ok().map(|()| key)
    });
    key.as_ref()
        .map(|k| chacha20poly1305::ChaCha20Poly1305::new(k.into()))
}

impl Spill {
    fn write(page: &Page) -> Option<Self> {
        use chacha20poly1305::aead::Aead as _;
        use flate2::{Compression, write::GzEncoder};
        use std::io::Write as _;
        let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
        serde_json::to_writer(std::io::BufWriter::new(&mut packed), page).ok()?;
        let packed = packed.finish().ok()?;
        let mut nonce = [0; 12];
        getrandom::getrandom(&mut nonce).ok()?;
        let sealed = spill_cipher()?
            .encrypt(&nonce.into(), packed.as_slice())
            .ok()?;
        let mut file = tempfile::tempfile().ok()?;
        file.write_all(&sealed).ok()?;
        Some(Self(
            std::sync::Arc::new(std::sync::Mutex::new(file)),
            nonce,
        ))
    }

    fn read(&self) -> Option<Page> {
        use chacha20poly1305::aead::Aead as _;
        use std::io::{Read as _, Seek as _};
        let mut sealed = Vec::new();
        {
            let mut file = self.0.lock().ok()?;
            file.rewind().ok()?;
            file.read_to_end(&mut sealed).ok()?;
        }
        let packed = spill_cipher()?
            .decrypt(&self.1.into(), sealed.as_slice())
            .ok()?;
        let json = flate2::read::GzDecoder::new(packed.as_slice());
        serde_json::from_reader(std::io::BufReader::new(json)).ok()
    }
}

/// Per-document Undo/Redo stack storing `VecDeque` entries with lightweight deltas for
/// single stroke appends and full page snapshots for complex edits.
#[derive(Debug, Clone, Default)]
pub struct UndoStack {
    undo_frames: VecDeque<UndoEntry>,
    redo_frames: VecDeque<UndoEntry>,
}

impl UndoStack {
    fn total_undo_bytes(&self) -> usize {
        self.undo_frames.iter().map(UndoEntry::approx_bytes).sum()
    }

    fn enforce_limits(&mut self) {
        while self.undo_frames.len() > MAX_UNDO_DEPTH {
            self.undo_frames.pop_front();
        }
        let mut snapshots = self
            .undo_frames
            .iter()
            .filter(|e| matches!(e, UndoEntry::PageSnapshot { .. }))
            .count();
        while snapshots > MAX_PAGE_SNAPSHOTS {
            if let Some(pos) = self
                .undo_frames
                .iter()
                .position(|e| matches!(e, UndoEntry::PageSnapshot { .. }))
            {
                if let Some(UndoEntry::PageSnapshot { page_index, page }) =
                    self.undo_frames.remove(pos)
                    && let Some(spill) = Spill::write(&page)
                {
                    self.undo_frames.insert(
                        pos,
                        UndoEntry::SpilledPageSnapshot {
                            page_index,
                            page_id: page.id,
                            spill,
                        },
                    );
                }
                snapshots -= 1;
            } else {
                break;
            }
        }
        let mut total = self.total_undo_bytes();
        while self.undo_frames.len() > 1 && total > MAX_UNDO_BYTES {
            if let Some(dropped) = self.undo_frames.pop_front() {
                total = total.saturating_sub(dropped.approx_bytes());
            } else {
                break;
            }
        }
    }

    pub fn push(&mut self, page_index: usize, page_before: Page) {
        self.undo_frames.push_back(UndoEntry::PageSnapshot {
            page_index,
            page: Box::new(page_before),
        });
        self.enforce_limits();
        self.redo_frames.clear();
        self.redo_frames.shrink_to_fit();
    }

    pub fn push_stroke(&mut self, page_index: usize, page_id: Uuid, stroke: Stroke) {
        self.undo_frames.push_back(UndoEntry::PushStroke {
            page_index,
            page_id,
            stroke,
        });
        self.enforce_limits();
        self.redo_frames.clear();
        self.redo_frames.shrink_to_fit();
    }

    /// Takes a change that someone else made into the kept pages, so that undo leaves it alone.
    pub fn follow(&mut self, patch: &super::live::Patch) {
        let touched: Vec<Uuid> = patch.pages().collect();
        for frames in [&mut self.undo_frames, &mut self.redo_frames] {
            // What lies on the disk would bring back the old page.
            frames.retain(|e| {
                !matches!(e, UndoEntry::SpilledPageSnapshot { page_id, .. } if touched.contains(page_id))
            });
            for e in frames {
                if let UndoEntry::PageSnapshot { page, .. } = e {
                    patch.apply_to_page(page);
                }
            }
        }
    }

    /// Return all stored full-page snapshots for a given page ID (newest first) for Visual Time Machine diffs.
    pub fn snapshots_for_page(&self, page_id: Uuid) -> Vec<&Page> {
        self.undo_frames
            .iter()
            .rev()
            .filter_map(|e| match e {
                UndoEntry::PageSnapshot { page, .. } if page.id == page_id => Some(page.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// Page-local undo (C002/F245): undo the most recent edit belonging to `target_page_id`
    /// without rolling back unrelated edits on other pages.
    pub fn undo_for_page(&mut self, pages: &mut [Page], target_page_id: Uuid) -> Option<usize> {
        let pos = self
            .undo_frames
            .iter()
            .rposition(|e| e.page_id() == target_page_id)?;
        let entry = self.undo_frames.remove(pos)?;
        self.apply_undo_entry(entry, pages)
    }

    /// Page-local redo (C002/F245): redo the most recent undone edit belonging to `target_page_id`.
    pub fn redo_for_page(&mut self, pages: &mut [Page], target_page_id: Uuid) -> Option<usize> {
        let pos = self
            .redo_frames
            .iter()
            .rposition(|e| e.page_id() == target_page_id)?;
        let entry = self.redo_frames.remove(pos)?;
        self.apply_redo_entry(entry, pages)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_frames.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_frames.is_empty()
    }

    fn find_page(pages: &[Page], hint: usize, page_id: Uuid) -> Option<usize> {
        if pages.get(hint).is_some_and(|p| p.id == page_id) {
            Some(hint)
        } else {
            pages.iter().position(|p| p.id == page_id)
        }
    }

    fn apply_undo_entry(&mut self, entry: UndoEntry, pages: &mut [Page]) -> Option<usize> {
        match entry {
            UndoEntry::PageSnapshot {
                page_index,
                page: snapshot,
            } => {
                let idx = Self::find_page(pages, page_index, snapshot.id)?;
                let mut restored = *snapshot;
                restored.bump_ink();
                restored.bump_shape();
                let current = std::mem::replace(&mut pages[idx], restored);
                self.redo_frames.push_back(UndoEntry::PageSnapshot {
                    page_index: idx,
                    page: Box::new(current),
                });
                Some(idx)
            }
            UndoEntry::SpilledPageSnapshot {
                page_index,
                page_id,
                spill,
            } => {
                let idx = Self::find_page(pages, page_index, page_id)?;
                let mut restored = spill.read()?;
                restored.bump_ink();
                restored.bump_shape();
                let current = std::mem::replace(&mut pages[idx], restored);
                self.redo_frames.push_back(UndoEntry::PageSnapshot {
                    page_index: idx,
                    page: Box::new(current),
                });
                Some(idx)
            }
            UndoEntry::PushStroke {
                page_index,
                page_id,
                stroke,
            } => {
                let idx = Self::find_page(pages, page_index, page_id)?;
                let page = &mut pages[idx];
                let removed = if page.strokes.last().is_some_and(|s| s.id == stroke.id) {
                    page.strokes.pop()
                } else if let Some(pos) = page.strokes.iter().rposition(|s| s.id == stroke.id) {
                    Some(page.strokes.remove(pos))
                } else {
                    None
                };
                let restored_stroke = removed.unwrap_or(stroke);
                page.bump_ink();
                self.redo_frames.push_back(UndoEntry::PushStroke {
                    page_index: idx,
                    page_id,
                    stroke: restored_stroke,
                });
                Some(idx)
            }
        }
    }

    fn apply_redo_entry(&mut self, entry: UndoEntry, pages: &mut [Page]) -> Option<usize> {
        match entry {
            UndoEntry::PageSnapshot {
                page_index,
                page: snapshot,
            } => {
                let idx = Self::find_page(pages, page_index, snapshot.id)?;
                let mut restored = *snapshot;
                restored.bump_ink();
                restored.bump_shape();
                let current = std::mem::replace(&mut pages[idx], restored);
                self.undo_frames.push_back(UndoEntry::PageSnapshot {
                    page_index: idx,
                    page: Box::new(current),
                });
                Some(idx)
            }
            UndoEntry::SpilledPageSnapshot {
                page_index,
                page_id,
                spill,
            } => {
                let idx = Self::find_page(pages, page_index, page_id)?;
                let mut restored = spill.read()?;
                restored.bump_ink();
                restored.bump_shape();
                let current = std::mem::replace(&mut pages[idx], restored);
                self.undo_frames.push_back(UndoEntry::PageSnapshot {
                    page_index: idx,
                    page: Box::new(current),
                });
                Some(idx)
            }
            UndoEntry::PushStroke {
                page_index,
                page_id,
                stroke,
            } => {
                let idx = Self::find_page(pages, page_index, page_id)?;
                let page = &mut pages[idx];
                page.strokes.push(stroke.clone());
                page.bump_ink();
                self.undo_frames.push_back(UndoEntry::PushStroke {
                    page_index: idx,
                    page_id,
                    stroke,
                });
                Some(idx)
            }
        }
    }

    pub fn undo(&mut self, pages: &mut [Page]) -> Option<usize> {
        while let Some(entry) = self.undo_frames.pop_back() {
            if let Some(idx) = self.apply_undo_entry(entry, pages) {
                return Some(idx);
            }
        }
        None
    }

    pub fn redo(&mut self, pages: &mut [Page]) -> Option<usize> {
        while let Some(entry) = self.redo_frames.pop_back() {
            if let Some(idx) = self.apply_redo_entry(entry, pages) {
                return Some(idx);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{PaperSize, PaperTemplate, PaperTheme};
    #[test]
    fn a_page_on_the_disk_comes_back_and_cannot_be_read_by_others() {
        use std::io::{Read as _, Seek as _};
        let mut page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        page.bookmarked = true;
        let spill = Spill::write(&page).unwrap();
        // A copy of the stack may use the same file.
        assert!(spill.clone().read().unwrap().bookmarked);
        assert_eq!(spill.read().unwrap().id, page.id);
        let mut raw = Vec::new();
        let mut file = spill.0.lock().unwrap();
        file.rewind().unwrap();
        file.read_to_end(&mut raw).unwrap();
        assert!(
            flate2::read::GzDecoder::new(raw.as_slice())
                .read_to_end(&mut Vec::new())
                .is_err()
        );
    }

    #[test]
    fn undo_follows_page_across_reorder_and_deletion() {
        let new_page = || Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        let mut pages = vec![new_page(), new_page()];
        let mut undo = UndoStack::default();
        undo.push(0, pages[0].clone());
        pages[0].bookmarked = true;
        undo.push(1, pages[1].clone());
        let deleted = pages.remove(1);
        pages.insert(0, new_page());
        assert_eq!(undo.undo(&mut pages), Some(1));
        assert!(!pages[1].bookmarked);
        assert_ne!(pages[1].id, deleted.id);
        assert_eq!(undo.redo(&mut pages), Some(1));
        assert!(pages[1].bookmarked);
    }

    #[test]
    fn delta_push_stroke_undo_redo_keeps_rev_and_strokes() {
        use crate::model::ink::{PenTool, RgbaColor, StrokeSample};
        let mut pages = vec![Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        )];
        let pid = pages[0].id;
        let s = Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(0, 0, 0),
            0.5,
            vec![StrokeSample {
                x: 1.0,
                y: 1.0,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: 0,
                twist: 0.0,
            }],
        );
        let mut undo = UndoStack::default();
        undo.push_stroke(0, pid, s.clone());
        pages[0].strokes.push(s);
        let rev0 = pages[0].ink_rev;
        assert_eq!(undo.undo(&mut pages), Some(0));
        assert!(pages[0].strokes.is_empty());
        assert_ne!(pages[0].ink_rev, rev0);
        assert_eq!(undo.redo(&mut pages), Some(0));
        assert_eq!(pages[0].strokes.len(), 1);
    }
}

#[cfg(test)]
mod property_undo_tests {
    use super::*;
    use crate::model::document::{PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::{PenTool, RgbaColor, StrokeSample};

    #[test]
    fn property_undo_redo_sequence_restores_exact_stroke_counts_and_caps_snapshots() {
        let mut pages = vec![Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        )];
        let page_id = pages[0].id;
        let mut stack = UndoStack::default();

        for i in 0..50usize {
            let s = Stroke::new(
                PenTool::BallpointPen,
                RgbaColor::rgb(0, 0, 0),
                0.5,
                vec![StrokeSample {
                    x: i as f32,
                    y: 10.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: i as u64,
                    twist: 0.0,
                }],
            );
            pages[0].strokes.push(s.clone());
            stack.push_stroke(0, page_id, s);
        }
        assert_eq!(pages[0].strokes.len(), 50);
        for expected in (0..50).rev() {
            assert_eq!(stack.undo(&mut pages), Some(0));
            assert_eq!(pages[0].strokes.len(), expected);
        }
        for expected in 1..=50 {
            assert_eq!(stack.redo(&mut pages), Some(0));
            assert_eq!(pages[0].strokes.len(), expected);
        }
        for _ in 0..60 {
            stack.push(0, pages[0].clone());
        }
        let snap_count = stack
            .undo_frames
            .iter()
            .filter(|e| matches!(e, UndoEntry::PageSnapshot { .. }))
            .count();
        assert!(snap_count <= MAX_PAGE_SNAPSHOTS);
    }

    #[test]
    fn undo_stack_enforces_24mib_byte_budget() {
        let mut stack = UndoStack::default();
        let page_id = Uuid::new_v4();
        let big_samples: Vec<StrokeSample> = (0..100_000)
            .map(|i| StrokeSample {
                x: i as f32,
                y: 1.0,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i as u64,
                twist: 0.0,
            })
            .collect();
        for _ in 0..20 {
            let s = Stroke::new(
                PenTool::BallpointPen,
                RgbaColor::rgb(0, 0, 0),
                0.5,
                big_samples.clone(),
            );
            stack.push_stroke(0, page_id, s);
        }
        assert!(stack.total_undo_bytes() <= MAX_UNDO_BYTES);
    }
}
