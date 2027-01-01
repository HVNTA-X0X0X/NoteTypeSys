//! Print job page selection (ranges, odd/even parity, reverse order, copies, collation)
//! producing a subset PDF ready for submission to the system print handler.

use std::sync::Arc;

use super::pdf_crop::parse_page_range;
use super::pdf_files::{Pick, Source, assemble};

pub const MAX_PRINT_COPIES: u32 = 99;
pub const MAX_PRINT_PAGES: usize = 2_000;

/// Odd/even sheet filter applied after page-range selection (1-based page numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageParity {
    #[default]
    All,
    Odd,
    Even,
}

/// User-selected options for preparing a print job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintPlan {
    /// Empty means all pages; otherwise a range like `"1-3, 5"`.
    pub range: String,
    pub parity: PageParity,
    pub reverse: bool,
    pub copies: u32,
    pub collate: bool,
}

impl Default for PrintPlan {
    fn default() -> Self {
        Self {
            range: String::new(),
            parity: PageParity::All,
            reverse: false,
            copies: 1,
            collate: true,
        }
    }
}

/// Expand a `PrintPlan` against `total_pages` into 0-based page indices in print order.
pub fn resolve_print_pages(total_pages: usize, plan: &PrintPlan) -> Result<Vec<usize>, String> {
    if total_pages == 0 {
        return Err("No pages match the print selection".to_owned());
    }
    let mut base: Vec<usize> = if plan.range.trim().is_empty() {
        (0..total_pages).collect()
    } else {
        parse_page_range(&plan.range, total_pages)
    };
    base.retain(|&idx| match plan.parity {
        PageParity::All => true,
        PageParity::Odd => (idx + 1) % 2 == 1,
        PageParity::Even => (idx + 1) % 2 == 0,
    });
    if plan.reverse {
        base.reverse();
    }
    if base.is_empty() {
        return Err("No pages match the print selection".to_owned());
    }
    let copies = plan.copies.clamp(1, MAX_PRINT_COPIES) as usize;
    let total_out = base.len().saturating_mul(copies);
    if total_out > MAX_PRINT_PAGES {
        return Err(format!(
            "Print selection has {total_out} pages (limit {MAX_PRINT_PAGES})"
        ));
    }
    let mut out = Vec::with_capacity(total_out);
    if plan.collate {
        for _ in 0..copies {
            out.extend_from_slice(&base);
        }
    } else {
        for &page in &base {
            for _ in 0..copies {
                out.push(page);
            }
        }
    }
    Ok(out)
}

/// Subset, reorder, and duplicate pages of `pdf_bytes` according to `plan`.
/// Returns `(prepared_pdf_bytes, output_page_count)`.
pub fn subset_pdf_for_print(
    pdf_bytes: &[u8],
    plan: &PrintPlan,
) -> Result<(Vec<u8>, usize), String> {
    let src = Source::open("print.pdf", pdf_bytes.to_vec())?;
    let order = resolve_print_pages(src.page_count(), plan)?;
    let picks: Vec<Pick> = order
        .into_iter()
        .map(|page| Pick {
            file: 0,
            page,
            turns: 0,
        })
        .collect();
    let count = picks.len();
    let out = assemble(&[Arc::new(src)], &picks, false)?;
    Ok((out, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pdf_files::tests::sample;

    #[test]
    fn resolves_ranges_parity_reverse_and_collation() {
        let plan = PrintPlan {
            range: "1-5".into(),
            parity: PageParity::Odd,
            reverse: true,
            copies: 2,
            collate: true,
        };
        assert_eq!(
            resolve_print_pages(6, &plan).unwrap(),
            vec![4, 2, 0, 4, 2, 0]
        );

        let uncollated = PrintPlan {
            range: "2, 4".into(),
            parity: PageParity::Even,
            reverse: false,
            copies: 2,
            collate: false,
        };
        assert_eq!(
            resolve_print_pages(6, &uncollated).unwrap(),
            vec![1, 1, 3, 3]
        );
    }

    #[test]
    fn rejects_empty_selection_and_excessive_page_count() {
        let empty = PrintPlan {
            range: "99".into(),
            ..Default::default()
        };
        assert!(resolve_print_pages(5, &empty).is_err());

        let only_even_of_one = PrintPlan {
            parity: PageParity::Even,
            ..Default::default()
        };
        assert!(resolve_print_pages(1, &only_even_of_one).is_err());

        let huge = PrintPlan {
            copies: 99,
            ..Default::default()
        };
        assert!(resolve_print_pages(30, &huge).is_err());
    }

    #[test]
    fn subset_pdf_for_print_rebuilds_exact_page_count() {
        let src = sample("doc.pdf", 6);
        let plan = PrintPlan {
            range: "1-4".into(),
            parity: PageParity::Even,
            reverse: true,
            copies: 2,
            collate: true,
        };
        let (bytes, count) = subset_pdf_for_print(&src.bytes, &plan).unwrap();
        assert_eq!(count, 4);
        let reopened = Source::open("out.pdf", bytes).unwrap();
        assert_eq!(reopened.page_count(), 4);
    }
}
