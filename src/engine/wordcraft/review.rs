//! Comparing two documents, and checking that everybody can read one.

use super::*;

/// The changed lines from `baseline` to `revised`, in order. Lines are what `\n` separates, so a
/// trailing newline counts too.
pub fn compare_documents(
    baseline: &str,
    revised: &str,
    author: &str,
    timestamp: &str,
) -> Vec<TrackedRevision> {
    if baseline == revised {
        return Vec::new();
    }
    let old: Vec<&str> = baseline.split('\n').collect();
    let new: Vec<&str> = revised.split('\n').collect();
    let mut out: Vec<TrackedRevision> = Vec::new();
    let (mut old_line, mut new_line) = (0, 0);
    for pair in crate::engine::text_diff::pair_lines(&old, &new) {
        let (kind, before, after) = match pair {
            (Some(a), Some(b)) => (RevisionKind::Replace, old[a], new[b]),
            (Some(a), None) => (RevisionKind::Delete, old[a], ""),
            (None, Some(b)) => (RevisionKind::Insert, "", new[b]),
            (None, None) => continue,
        };
        if kind != RevisionKind::Replace || before != after {
            out.push(TrackedRevision {
                id: out.len() as u32 + 1,
                old_line,
                new_line,
                author: author.to_owned(),
                kind,
                before: before.to_owned(),
                after: after.to_owned(),
                timestamp: timestamp.to_owned(),
            });
        }
        old_line += usize::from(pair.0.is_some());
        new_line += usize::from(pair.1.is_some());
    }
    out
}

/// The baseline with one change taken into it.
pub fn accept_single_revision(baseline: &str, rev: &TrackedRevision) -> String {
    let mut lines: Vec<&str> = baseline.split('\n').collect();
    let at = rev.old_line;
    match rev.kind {
        RevisionKind::Replace => {
            if let Some(slot) = lines.get_mut(at) {
                *slot = &rev.after;
            }
        }
        RevisionKind::Insert => lines.insert(at.min(lines.len()), &rev.after),
        RevisionKind::Delete => {
            if at < lines.len() {
                lines.remove(at);
            }
        }
    }
    lines.join("\n")
}

/// The current text with one change undone. The document itself does this with its blocks.
#[cfg(test)]
pub fn reject_single_revision(current: &str, rev: &TrackedRevision) -> String {
    let mut lines: Vec<&str> = current.split('\n').collect();
    let at = rev.new_line;
    match rev.kind {
        RevisionKind::Replace => {
            if let Some(slot) = lines.get_mut(at) {
                *slot = &rev.before;
            }
        }
        RevisionKind::Insert => {
            if at < lines.len() {
                lines.remove(at);
            }
        }
        RevisionKind::Delete => lines.insert(at.min(lines.len()), &rev.before),
    }
    lines.join("\n")
}

/// The baseline's words for the paragraph `text` whose first line is `line` of the current text,
/// or `None` when nothing in it changed. An added paragraph had no words.
pub fn baseline_paragraph(revs: &[TrackedRevision], line: usize, text: &str) -> Option<String> {
    let mut at = revs.partition_point(|r| r.new_line < line);
    let mut changed = false;
    let mut out: Vec<&str> = Vec::new();
    for (k, now) in text.split('\n').enumerate() {
        let mut before = Some(now);
        while let Some(r) = revs.get(at).filter(|r| r.new_line <= line + k) {
            at += 1;
            if r.new_line == line + k && r.kind != RevisionKind::Delete {
                before = (r.kind == RevisionKind::Replace).then_some(r.before.as_str());
                changed = true;
            }
        }
        out.extend(before);
    }
    changed.then(|| out.join("\n"))
}

/// Above this much text (both sides, in bytes) comparing moves to a background job.
const BACKGROUND_BYTES: usize = 100_000;

type Inputs = std::sync::Arc<(String, String)>;
type Revisions = std::sync::Arc<Vec<TrackedRevision>>;

/// The last comparison, made again only when one of the texts changes.
#[derive(Clone, Debug, Default)]
pub struct CompareCache {
    done: Option<(Inputs, Revisions)>,
    job: Option<(Inputs, std::sync::Arc<std::sync::OnceLock<Revisions>>)>,
}

impl CompareCache {
    /// The changes and whether they are those of these two texts. While a long comparison runs
    /// they are not: they are the last ones (or none), and `wake` is called when it is ready.
    pub fn get(
        &mut self,
        old: &str,
        new: &str,
        author: &str,
        timestamp: &str,
        wake: impl FnOnce() + Send + 'static,
    ) -> (Revisions, bool) {
        if let Some((inputs, job)) = &self.job
            && let Some(revs) = job.get()
        {
            self.done = Some((inputs.clone(), revs.clone()));
            self.job = None;
        }
        if let Some((inputs, revs)) = &self.done
            && inputs.0 == old
            && inputs.1 == new
        {
            return (revs.clone(), true);
        }
        let inputs = || std::sync::Arc::new((old.to_owned(), new.to_owned()));
        if old.len() + new.len() <= BACKGROUND_BYTES {
            let revs = std::sync::Arc::new(compare_documents(old, new, author, timestamp));
            self.done = Some((inputs(), revs.clone()));
            return (revs, true);
        }
        // One job at a time: what is typed meanwhile is compared when it has finished.
        if self.job.is_none() {
            let (inputs, out) = (inputs(), std::sync::Arc::default());
            self.job = Some((inputs.clone(), std::sync::Arc::clone(&out)));
            let (author, timestamp) = (author.to_owned(), timestamp.to_owned());
            crate::engine::job_pool::JobPool::global().spawn_interactive(
                crate::engine::job_pool::CancelToken::new(),
                move || {
                    let revs = compare_documents(&inputs.0, &inputs.1, &author, &timestamp);
                    let _ = std::sync::OnceLock::set(&out, std::sync::Arc::new(revs));
                    wake();
                },
            );
        }
        let last = self.done.as_ref().map(|(_, revs)| revs.clone());
        (last.unwrap_or_default(), false)
    }
}

#[cfg(test)]
mod compare_tests {
    use super::*;

    fn revs(old: &str, new: &str) -> Vec<TrackedRevision> {
        compare_documents(old, new, "t", "now")
    }

    /// Changes applied from the last to the first, so the lines above keep their numbers.
    fn apply(
        text: &str,
        revs: &[TrackedRevision],
        one: fn(&str, &TrackedRevision) -> String,
    ) -> String {
        revs.iter().rev().fold(text.to_owned(), |t, r| one(&t, r))
    }

    #[test]
    fn a_line_inserted_at_the_top_is_one_change() {
        let old = "one\ntwo\nthree\nfour";
        let new = "zero\none\ntwo\nthree\nfour";
        let r = revs(old, new);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(
            (r[0].kind, r[0].old_line, r[0].new_line),
            (RevisionKind::Insert, 0, 0)
        );
        assert_eq!(baseline_paragraph(&r, 0, "zero").as_deref(), Some(""));
        assert_eq!(baseline_paragraph(&r, 1, "one"), None);
    }

    #[test]
    fn accept_and_reject_give_the_two_texts_exactly() {
        const LINES: [&str; 8] = [
            "",
            "a",
            "the cat sat",
            "the dog sat",
            "b c",
            "é 漢字 🙂",
            "a\r",
            " ",
        ];
        let mut seed = 3u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        for _ in 0..3000 {
            let mut make = || -> String {
                let n = random(9);
                let mut t: Vec<&str> = (0..n).map(|_| LINES[random(LINES.len())]).collect();
                if random(3) == 0 {
                    t.push("");
                }
                t.join("\n")
            };
            let (old, new) = (make(), make());
            let all = revs(&old, &new);
            assert_eq!(
                apply(&old, &all, accept_single_revision),
                new,
                "{old:?} {new:?}"
            );
            assert_eq!(
                apply(&new, &all, reject_single_revision),
                old,
                "{old:?} {new:?}"
            );
            if all.is_empty() {
                continue;
            }
            // One from the middle, then the rest as they are found again.
            let one = &all[random(all.len())];
            let base = accept_single_revision(&old, one);
            assert_eq!(
                apply(&base, &revs(&base, &new), accept_single_revision),
                new
            );
            let text = reject_single_revision(&new, one);
            assert_eq!(
                apply(&text, &revs(&old, &text), reject_single_revision),
                old
            );
        }
    }

    #[test]
    fn one_change_in_the_middle_leaves_the_others_in_place() {
        let old = "1\n2\n3\n4\n5\n6\n7";
        let new = "0\n1\ntwo\n3\n5\nsix\n7\n";
        let all = revs(old, new);
        for (k, one) in all.iter().enumerate() {
            let base = accept_single_revision(old, one);
            let left: Vec<_> = revs(&base, new)
                .into_iter()
                .map(|r| (r.before, r.after))
                .collect();
            let mut want: Vec<_> = all
                .iter()
                .map(|r| (r.before.clone(), r.after.clone()))
                .collect();
            want.remove(k);
            assert_eq!(left, want);
        }
    }

    #[test]
    fn word_changes_keep_both_texts() {
        let both = |old: &str, new: &str| {
            let (mut a, mut b, mut changed) = (String::new(), String::new(), Vec::new());
            for op in inline_word_diff(old, new) {
                match op {
                    InlineDiffOp::Equal(s) => {
                        a += s;
                        b += s;
                    }
                    InlineDiffOp::Delete(s) => {
                        a += s;
                        changed.push(s);
                    }
                    InlineDiffOp::Insert(s) => {
                        b += s;
                        changed.push(s);
                    }
                }
            }
            assert_eq!((a.as_str(), b.as_str()), (old, new));
            changed.concat()
        };
        assert_eq!(both("The end", "The end."), ".");
        assert_eq!(both("one two", "one two three"), " three");
        assert_eq!(both("", ""), "");
        assert_eq!(both("", "new"), "new");
        assert_eq!(both("漢字テスト", "漢語テスト"), "字語");
        both("é 🙂 x\u{301}  y\t", "e 🙃 x  y");
    }

    #[test]
    fn a_long_comparison_runs_in_the_background() {
        let old = "a line of ordinary words that stays the same\n".repeat(3000);
        let new = format!("top\n{old}");
        let mut cache = CompareCache::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let (first, fresh) = cache.get(&old, &new, "t", "now", move || {
            let _ = tx.send(());
        });
        assert!(first.is_empty() && !fresh);
        rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
        let (revs, fresh) = cache.get(&old, &new, "t", "now", || {});
        assert!(fresh);
        assert_eq!(revs.len(), 1);
    }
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
