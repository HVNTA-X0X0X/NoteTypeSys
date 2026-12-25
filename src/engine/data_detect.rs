//! Zero-allocation-friendly pure-Rust Data Detection for typed Text Boxes & Sticky Notes.
//!
//! Detects tappable URLs, email addresses, ISO/European dates, and phone numbers inside note text.

use std::sync::OnceLock;

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedKind {
    Url,
    Email,
    Date,
    Phone,
}

impl DetectedKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Url => "Link",
            Self::Email => "Email",
            Self::Date => "Date",
            Self::Phone => "Phone",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedSpan {
    pub kind: DetectedKind,
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: String,
}

fn detectors() -> &'static [(DetectedKind, Regex)] {
    static RE: OnceLock<Vec<(DetectedKind, Regex)>> = OnceLock::new();
    RE.get_or_init(|| {
        let specs = [
            (DetectedKind::Url, r"https?://[^\s<>()]+"),
            (
                DetectedKind::Email,
                r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b",
            ),
            (
                DetectedKind::Date,
                r"\b(?:\d{4}-\d{2}-\d{2}|\d{1,2}\.\d{1,2}\.\d{4})\b",
            ),
            (
                DetectedKind::Phone,
                r"(?:\+\d{1,3}[\s-]?)?(?:\(?\d{2,4}\)?[\s-]?)\d{3}[\s-]?\d{2,4}\b",
            ),
        ];
        specs
            .into_iter()
            .filter_map(|(k, pat)| Regex::new(pat).ok().map(|r| (k, r)))
            .collect()
    })
}

/// Detect all non-overlapping URLs, emails, dates, and phone numbers in `text` (ordered by offset).
pub fn detect_data_spans(text: &str) -> Vec<DetectedSpan> {
    if text.len() < 5 {
        return Vec::new();
    }
    let mut hits: Vec<DetectedSpan> = Vec::new();
    for (kind, rx) in detectors() {
        for m in rx.find_iter(text) {
            let trimmed = m.as_str().trim_end_matches(['.', ',', ';', ':', ')', ']']);
            if trimmed.is_empty() {
                continue;
            }
            let s = m.start();
            let e = s + trimmed.len();
            if hits.iter().any(|h| s < h.byte_end && e > h.byte_start) {
                continue;
            }
            hits.push(DetectedSpan {
                kind: *kind,
                byte_start: s,
                byte_end: e,
                text: trimmed.to_owned(),
            });
        }
    }
    hits.sort_unstable_by_key(|h| h.byte_start);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_url_email_date_and_phone() {
        let s =
            "Check https://notesys.app or mail hi@notesys.app before 2026-12-21 (+41 44 123 4567).";
        let spans = detect_data_spans(s);
        assert!(
            spans
                .iter()
                .any(|d| d.kind == DetectedKind::Url && d.text == "https://notesys.app")
        );
        assert!(
            spans
                .iter()
                .any(|d| d.kind == DetectedKind::Email && d.text == "hi@notesys.app")
        );
        assert!(
            spans
                .iter()
                .any(|d| d.kind == DetectedKind::Date && d.text == "2026-12-21")
        );
        assert!(spans.iter().any(|d| d.kind == DetectedKind::Phone));
    }
}
