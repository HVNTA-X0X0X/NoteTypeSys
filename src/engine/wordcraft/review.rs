//! Comparing two documents, and checking that everybody can read one.

use super::*;

pub fn compare_documents(
    baseline: &str,
    revised: &str,
    author: &str,
    timestamp: &str,
) -> Vec<TrackedRevision> {
    if baseline == revised {
        return Vec::new();
    }
    let old_lines: Vec<&str> = baseline.lines().collect();
    let new_lines: Vec<&str> = revised.lines().collect();
    let mut pref = 0usize;
    while pref < old_lines.len() && pref < new_lines.len() && old_lines[pref] == new_lines[pref] {
        pref += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > pref && new_end > pref && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let mid_old = &old_lines[pref..old_end];
    let mid_new = &new_lines[pref..new_end];
    let pairs = mid_old.len().max(mid_new.len());
    let mut out = Vec::with_capacity(pairs.min(64));
    let mut next_id = 1u32;

    for k in 0..pairs {
        let line_idx = pref + k;
        match (mid_old.get(k).copied(), mid_new.get(k).copied()) {
            (Some(a), Some(b)) if a != b => {
                out.push(TrackedRevision {
                    id: next_id,
                    line_idx,
                    author: author.to_owned(),
                    kind: RevisionKind::Replace,
                    before: a.to_owned(),
                    after: b.to_owned(),
                    timestamp: timestamp.to_owned(),
                });
                next_id += 1;
            }
            (None, Some(b)) if !b.is_empty() => {
                out.push(TrackedRevision {
                    id: next_id,
                    line_idx,
                    author: author.to_owned(),
                    kind: RevisionKind::Insert,
                    before: String::new(),
                    after: b.to_owned(),
                    timestamp: timestamp.to_owned(),
                });
                next_id += 1;
            }
            (Some(a), None) if !a.is_empty() => {
                out.push(TrackedRevision {
                    id: next_id,
                    line_idx,
                    author: author.to_owned(),
                    kind: RevisionKind::Delete,
                    before: a.to_owned(),
                    after: String::new(),
                    timestamp: timestamp.to_owned(),
                });
                next_id += 1;
            }
            _ => {}
        }
    }
    out
}

pub fn accept_single_revision(baseline: &str, rev: &TrackedRevision) -> String {
    let mut lines: Vec<String> = baseline.lines().map(str::to_owned).collect();
    match rev.kind {
        RevisionKind::Replace => {
            if let Some(slot) = lines.get_mut(rev.line_idx) {
                *slot = rev.after.clone();
            }
        }
        RevisionKind::Insert => {
            let at = rev.line_idx.min(lines.len());
            lines.insert(at, rev.after.clone());
        }
        RevisionKind::Delete => {
            if rev.line_idx < lines.len() {
                lines.remove(rev.line_idx);
            }
        }
    }
    lines.join("\n")
}

pub fn reject_single_revision(current: &str, rev: &TrackedRevision) -> String {
    let mut lines: Vec<String> = current.lines().map(str::to_owned).collect();
    match rev.kind {
        RevisionKind::Replace => {
            if let Some(slot) = lines.get_mut(rev.line_idx) {
                *slot = rev.before.clone();
            }
        }
        RevisionKind::Insert => {
            if rev.line_idx < lines.len() {
                lines.remove(rev.line_idx);
            }
        }
        RevisionKind::Delete => {
            let at = rev.line_idx.min(lines.len());
            lines.insert(at, rev.before.clone());
        }
    }
    lines.join("\n")
}

// ============================================================================
// 9. WCAG 2.1 Contrast & Structural Accessibility Checker
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11ySeverity {
    Error,
    Warning,
    Tip,
}

impl A11ySeverity {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warning => "Warning",
            Self::Tip => "Tip",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityIssue {
    pub severity: A11ySeverity,
    pub rule: &'static str,
    pub detail: String,
    pub line_1based: usize,
}

#[inline]
pub(super) fn rel_luminance(rgb: [u8; 3]) -> f32 {
    let ch = |c: u8| {
        let s = c as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(rgb[0]) + 0.7152 * ch(rgb[1]) + 0.0722 * ch(rgb[2])
}

#[inline]
pub fn wcag_contrast(fg: [u8; 3], bg: [u8; 3]) -> f32 {
    let l1 = rel_luminance(fg);
    let l2 = rel_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn check_accessibility_with_runs(
    text: &str,
    attrs: &[CharStyle],
    paper_rgb: [u8; 3],
    title: &str,
) -> Vec<AccessibilityIssue> {
    let mut issues = Vec::new();
    if title.trim().is_empty() || title.trim().eq_ignore_ascii_case("untitled document") {
        issues.push(AccessibilityIssue {
            severity: A11ySeverity::Warning,
            rule: "Missing Document Title",
            detail: "Give the document a descriptive title for screen readers and PDF export."
                .to_owned(),
            line_1based: 1,
        });
    }
    let mut low_contrast_reported = false;
    for st in attrs {
        if st.color != 0 && !low_contrast_reported {
            let fg = u32_rgb(st.color);
            let bg = if st.bg != 0 {
                u32_rgb(st.bg)
            } else {
                paper_rgb
            };
            let min_ratio = if st.size_pt >= 18 { 3.0 } else { 4.5 };
            let ratio = wcag_contrast(fg, bg);
            if ratio < min_ratio {
                issues.push(AccessibilityIssue { severity: A11ySeverity::Error, rule: "Low Text Contrast (WCAG AA)", detail: format!("Custom text color has contrast {ratio:.1}:1 against background (minimum {min_ratio:.1}:1)."), line_1based: 1 });
                low_contrast_reported = true;
            }
        }
    }
    let mut blank_run = 0usize;
    let mut has_heading = false;
    let mut prev_h_level = 0usize;
    let mut line_count = 0usize;
    for (idx, line) in text.lines().enumerate() {
        let ln = idx + 1;
        line_count += 1;
        let t = line.trim();
        if t.is_empty() {
            blank_run += 1;
            if blank_run == 3 {
                issues.push(AccessibilityIssue {
                    severity: A11ySeverity::Warning,
                    rule: "Repeated Blank Paragraphs",
                    detail: format!(
                        "3+ empty lines near line {ln}; use Paragraph Spacing instead of Enter."
                    ),
                    line_1based: ln,
                });
            }
            continue;
        }
        blank_run = 0;
        let h_level = t.bytes().take_while(|&b| b == b'#').count();
        if h_level > 0 && h_level <= 6 && t.as_bytes().get(h_level) == Some(&b' ') {
            has_heading = true;
            if prev_h_level > 0 && h_level > prev_h_level + 1 {
                issues.push(AccessibilityIssue {
                    severity: A11ySeverity::Warning,
                    rule: "Skipped Heading Level",
                    detail: format!("Jumped from H{prev_h_level} to H{h_level} at line {ln}."),
                    line_1based: ln,
                });
            }
            prev_h_level = h_level;
        }
        let mut alpha_cnt = 0usize;
        let mut all_upper = true;
        for c in t.chars() {
            if c.is_alphabetic() {
                alpha_cnt += 1;
                if !c.is_uppercase() {
                    all_upper = false;
                }
            }
        }
        if alpha_cnt >= 28 && all_upper {
            issues.push(AccessibilityIssue {
                severity: A11ySeverity::Tip,
                rule: "Long All-Caps Passage",
                detail: format!(
                    "Line {ln} is all uppercase ({alpha_cnt} letters); sentence case reads faster."
                ),
                line_1based: ln,
            });
        }
        if (t.contains("https://") || t.contains("http://")) && !t.contains("](") {
            issues.push(AccessibilityIssue {
                severity: A11ySeverity::Tip,
                rule: "Bare URL",
                detail: format!(
                    "Line {ln} contains a raw URL; consider adding descriptive link text."
                ),
                line_1based: ln,
            });
        }
        if issues.len() >= 100 {
            break;
        }
    }
    // Headings are usually styles; `#` marks are only one way to write them.
    let has_heading = has_heading || !crate::engine::styles::outline(text, attrs).is_empty();
    if line_count >= 12 && !has_heading {
        issues.push(AccessibilityIssue {
            severity: A11ySeverity::Tip,
            rule: "No Headings Found",
            detail: "Long documents benefit from H1/H2 headings for Navigation Pane & TOC."
                .to_owned(),
            line_1based: 1,
        });
    }
    issues
}

// ============================================================================
// 10. Mail Merge Engine (CSV Recipients + «Field» Replacement + Batch Merge)
// ============================================================================

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailMergeTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}
