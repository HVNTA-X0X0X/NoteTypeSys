use fusion_ocr_core::Rect;

use crate::ir::{DocumentElement, ElementId, Page};

/// Spatial index over page elements supporting dirty-region queries for
/// incremental recognition without reprocessing unchanged regions.
#[derive(Debug, Default)]
pub struct SpatialIndex {
    items: Vec<(ElementId, Rect)>,
}

impl SpatialIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_page(page: &Page) -> Self {
        Self {
            items: page.elements.iter().map(|e| (e.id, e.bounds)).collect(),
        }
    }

    pub fn insert(&mut self, id: ElementId, bounds: Rect) {
        self.items.push((id, bounds));
    }

    pub fn query_intersects(&self, dirty: Rect) -> Vec<ElementId> {
        self.items
            .iter()
            .filter(|(_, r)| rects_intersect(*r, dirty))
            .map(|(id, _)| *id)
            .collect()
    }
}

#[inline]
pub fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

impl Page {
    /// Apply an incremental dirty-region update.
    ///
    /// Guarantees:
    /// 1. **Stale-result protection**: rejects updates where `generation_id < self.revision`.
    /// 2. **User-edit preservation**: elements with `user_edited == true` are never removed or overwritten.
    /// 3. **Locality**: elements outside `dirty` are preserved untouched.
    pub fn apply_incremental_update(
        &mut self,
        dirty: Rect,
        new_elements: Vec<DocumentElement>,
        generation_id: u64,
    ) -> bool {
        if generation_id < self.revision {
            return false;
        }

        let protected_bounds: Vec<Rect> = self
            .elements
            .iter()
            .filter(|e| e.user_edited && rects_intersect(e.bounds, dirty))
            .map(|e| e.bounds)
            .collect();

        self.elements
            .retain(|e| e.user_edited || !rects_intersect(e.bounds, dirty));

        let mut next_id = self.elements.iter().map(|e| e.id.0).max().unwrap_or(0) + 1;
        for mut el in new_elements {
            // Skip automated updates overlapping a user-edited element.
            if protected_bounds
                .iter()
                .any(|&pr| rects_intersect(el.bounds, pr))
            {
                continue;
            }
            el.id = ElementId(next_id);
            el.generation_id = generation_id;
            next_id += 1;
            self.elements.push(el);
        }

        for (idx, el) in self.elements.iter_mut().enumerate() {
            el.reading_order = idx;
        }
        self.rebuild_reading_order_links();
        self.revision = generation_id;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{ElementContent, ElementKind, PageId, SourceReference};
    use fusion_ocr_core::Quad;

    fn mk_el(id: u64, x: f32, y: f32, text: &str, user_edited: bool) -> DocumentElement {
        let bounds = Rect::new(x, y, 80.0, 20.0);
        DocumentElement {
            id: ElementId(id),
            kind: ElementKind::Text,
            quad: Quad::from_rect(bounds),
            bounds,
            content: ElementContent::Text(text.into()),
            confidence: Some(0.95),
            source: SourceReference::ImageCrop {
                page_id: PageId(1),
                rect: bounds,
                content_hash: id,
            },
            reading_order: id as usize,
            version: 1,
            generation_id: 1,
            user_edited,
            doubtful: false,
        }
    }

    #[test]
    fn incremental_update_preserves_untouched_and_user_edits_and_rejects_stale() {
        let mut page = Page::new(PageId(1), 400, 300);
        page.revision = 2;
        page.elements = vec![
            mk_el(1, 10.0, 10.0, "keep-me", false),
            mk_el(2, 10.0, 60.0, "edited-by-user", true),
            mk_el(3, 10.0, 120.0, "old-ocr", false),
        ];

        // Stale update (gen 1 < rev 2) must be rejected.
        assert!(!page.apply_incremental_update(
            Rect::new(0.0, 110.0, 200.0, 40.0),
            vec![mk_el(99, 10.0, 120.0, "stale", false)],
            1
        ));

        // Fresh update covering both user-edited element 2 and OCR element 3.
        assert!(page.apply_incremental_update(
            Rect::new(0.0, 50.0, 200.0, 100.0),
            vec![
                mk_el(10, 10.0, 60.0, "overwrite-attempt", false),
                mk_el(11, 10.0, 120.0, "fresh-ocr", false),
            ],
            3
        ));

        let texts: Vec<&str> = page
            .elements
            .iter()
            .filter_map(|e| match &e.content {
                ElementContent::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"keep-me"));
        assert!(texts.contains(&"edited-by-user"));
        assert!(texts.contains(&"fresh-ocr"));
        assert!(!texts.contains(&"overwrite-attempt"));
        assert!(!texts.contains(&"old-ocr"));
    }
}
