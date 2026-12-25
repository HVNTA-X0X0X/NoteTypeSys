//! PDF Outline / Table-of-Contents Editor, Chapter Splitter, and Smart Dark-Paper Ink Adaptation.

use uuid::Uuid;

use crate::model::document::{Notebook, OutlineItem};
use crate::model::ink::RgbaColor;

/// Insert a new top-level outline bookmark into `nb.outline` (keeps items sorted by page index).
pub fn add_outline_entry(nb: &mut Notebook, title: impl Into<String>, page_index: usize) {
    let clamped = page_index.min(nb.pages.len().saturating_sub(1));
    nb.outline.push(OutlineItem {
        title: title.into(),
        page_index: clamped,
        children: Vec::new(),
    });
    nb.outline.sort_unstable_by_key(|o| o.page_index);
    nb.touch();
}

/// Split a multi-chapter [`Notebook`] along its top-level `outline` chapters into standalone notebooks.
pub fn split_notebook_by_outline(nb: &Notebook) -> Vec<Notebook> {
    if nb.outline.is_empty() || nb.pages.is_empty() {
        return Vec::new();
    }
    let mut chapters: Vec<(String, usize)> = nb
        .outline
        .iter()
        .map(|o| (o.title.clone(), o.page_index.min(nb.pages.len() - 1)))
        .collect();
    chapters.sort_unstable_by_key(|&(_, p)| p);
    chapters.dedup_by_key(|(_, p)| *p);

    let mut out = Vec::with_capacity(chapters.len());
    for (i, (title, start)) in chapters.iter().enumerate() {
        let end = chapters
            .get(i + 1)
            .map_or(nb.pages.len(), |&(_, next_p)| next_p.max(*start + 1))
            .min(nb.pages.len());
        if *start >= end {
            continue;
        }
        let mut child = nb.clone();
        child.id = Uuid::new_v4();
        child.title = format!("{} — {}", nb.title, title);
        child.pages = nb.pages[*start..end].to_vec();
        child.outline = vec![OutlineItem {
            title: title.clone(),
            page_index: 0,
            children: Vec::new(),
        }];
        child.touch();
        out.push(child);
    }
    out
}

/// Smart Dark-Paper Ink Adaptation: remaps dark ink (`luma < 92`) to legible off-white or
/// luminous accent on dark paper/Night Mode while preserving bright colors and leaving photos untouched.
#[inline]
pub fn adapt_ink_for_dark_paper(color: RgbaColor) -> RgbaColor {
    let luma = (77u32 * color.r as u32 + 150u32 * color.g as u32 + 29u32 * color.b as u32) >> 8;
    if luma >= 92 {
        return color;
    }
    color.adapt_for_dark()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{CoverStyle, Page, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn splits_notebook_into_outline_chapters() {
        let mut nb = Notebook::new(
            "Textbook",
            None,
            CoverStyle::default(),
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        for _ in 0..5 {
            nb.pages.push(Page::new(
                PaperSize::A4,
                PaperTemplate::Blank,
                PaperTheme::White,
            ));
        }
        add_outline_entry(&mut nb, "Ch 1", 0);
        add_outline_entry(&mut nb, "Ch 2", 3);
        let split = split_notebook_by_outline(&nb);
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].pages.len(), 3);
        assert_eq!(split[1].pages.len(), 3);
    }
}
