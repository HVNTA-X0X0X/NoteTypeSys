//! Non-Destructive Page Cropping (`CropBox` / `MediaBox` margins) across Current Page,
//! All Pages, or Custom Page Ranges (`"1-3, 5, 8-10"`).

use serde::{Deserialize, Serialize};

use crate::model::document::Notebook;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CropScope {
    #[default]
    CurrentPage,
    AllPages,
    Range,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CropMarginsMm {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

pub fn parse_page_range(raw: &str, page_count: usize) -> Vec<usize> {
    if page_count == 0 {
        return Vec::new();
    }
    let mut set = std::collections::BTreeSet::new();
    for part in raw.split([',', ';']) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(s), Ok(e)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                let lo = s.min(e).max(1);
                let hi = s.max(e).min(page_count);
                for page_one in lo..=hi {
                    set.insert(page_one - 1);
                }
            }
        } else if let Ok(v) = p.parse::<usize>()
            && v >= 1
            && v <= page_count
        {
            set.insert(v - 1);
        }
    }
    set.into_iter().collect()
}

pub fn apply_crop_to_notebook(
    nb: &mut Notebook,
    active_page: usize,
    scope: CropScope,
    range_str: &str,
    margins: CropMarginsMm,
) -> usize {
    let targets = resolve_targets(nb.pages.len(), active_page, scope, range_str);
    let m_arr = [
        margins.left.max(0.0),
        margins.top.max(0.0),
        margins.right.max(0.0),
        margins.bottom.max(0.0),
    ];
    let is_zero = m_arr.iter().all(|&v| v < 0.05);
    for &idx in &targets {
        if let Some(pg) = nb.pages.get_mut(idx) {
            pg.crop_margins_mm = if is_zero { None } else { Some(m_arr) };
        }
    }
    if !targets.is_empty() {
        nb.touch();
    }
    targets.len()
}

pub fn reset_crop_in_notebook(
    nb: &mut Notebook,
    active_page: usize,
    scope: CropScope,
    range_str: &str,
) -> usize {
    apply_crop_to_notebook(nb, active_page, scope, range_str, CropMarginsMm::default())
}

fn resolve_targets(
    page_count: usize,
    active_page: usize,
    scope: CropScope,
    range_str: &str,
) -> Vec<usize> {
    match scope {
        CropScope::CurrentPage => {
            if active_page < page_count {
                vec![active_page]
            } else {
                Vec::new()
            }
        }
        CropScope::AllPages => (0..page_count).collect(),
        CropScope::Range => parse_page_range(range_str, page_count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_custom_page_ranges_cleanly() {
        assert_eq!(
            parse_page_range("1-3, 5, 10-8", 12),
            vec![0, 1, 2, 4, 7, 8, 9]
        );
        assert_eq!(parse_page_range("99", 5), Vec::<usize>::new());
    }
}
