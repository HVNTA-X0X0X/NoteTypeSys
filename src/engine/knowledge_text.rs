//! How a page is written into a file that other apps read, too.
//!
//! [`airy`] gives the text the empty lines Markdown needs between its parts, and writes a toggle as
//! a callout that folds. [`merged`] keeps the file as its author wrote it, apart from what has
//! changed on the page.

/// Positions of equal items in both lists, in order: the longest common subsequence, unless what
/// differs is huge.
pub(super) fn common(
    old: usize,
    new: usize,
    same: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let head = (0..old.min(new)).take_while(|&i| same(i, i)).count();
    let room = old.min(new) - head;
    let tail = (1..=room).take_while(|&i| same(old - i, new - i)).count();
    let mut out: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
    let (h, w) = (old - tail - head, new - tail - head);
    if w * h <= 4_000_000 {
        let mut len = vec![0u32; (w + 1) * (h + 1)];
        let at = |i: usize, j: usize| i * (w + 1) + j;
        for i in (0..h).rev() {
            for j in (0..w).rev() {
                len[at(i, j)] = if same(head + i, head + j) {
                    len[at(i + 1, j + 1)] + 1
                } else {
                    len[at(i + 1, j)].max(len[at(i, j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < h && j < w {
            if same(head + i, head + j) {
                out.push((head + i, head + j));
                i += 1;
                j += 1;
            } else if len[at(i + 1, j)] >= len[at(i, j + 1)] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..tail).rev().map(|i| (old - 1 - i, new - 1 - i)));
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Empty,
    Table,
    List,
    Quote,
    Rule,
    Text,
}

fn part(line: &str) -> Part {
    let t = line.trim_start();
    let numbered = || {
        let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
        rest.len() < t.len() && rest.starts_with(". ")
    };
    match t.as_bytes().first() {
        None => Part::Empty,
        Some(b'|') => Part::Table,
        Some(b'>') => Part::Quote,
        _ if t == "---" => Part::Rule,
        _ if t.len() < line.len() || t.starts_with("- ") || numbered() => Part::List,
        _ => Part::Text,
    }
}

fn depth(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The text of a page with empty lines where parts would run into each other without them, such as
/// a table and the text below it, and with toggles in the form Obsidian folds.
pub fn airy(body: &str) -> String {
    let lines: Vec<&str> = body.split('\n').collect();
    airy_lines(&lines).join("\n")
}

fn airy_lines(lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 8);
    let mut last = Part::Empty;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let toggle = t.strip_prefix("▸ ");
        let now = if toggle.is_some() {
            Part::Quote
        } else {
            part(line)
        };
        let apart = match (last, now) {
            (Part::Empty, _) | (_, Part::Empty) => false,
            (_, Part::Rule) => true,
            (Part::Quote, Part::Quote) => toggle.is_some() || t.starts_with("> [!"),
            (Part::Table | Part::Quote, n) => n != last,
            (l, Part::Table | Part::Quote) => l != now && depth(line) == 0,
            (Part::List, Part::Text) => true,
            _ => false,
        };
        if apart {
            out.push(String::new());
        }
        last = now;
        i += 1;
        if let Some(title) = toggle {
            let own = depth(line);
            let inside = lines[i..]
                .iter()
                .take_while(|l| depth(l) > own && !l.trim().is_empty())
                .count();
            let pad = " ".repeat(own);
            out.push(format!("{pad}> [!note]- {title}"));
            let inner: Vec<&str> = lines[i..i + inside]
                .iter()
                .map(|l| l.get(own + 4..).unwrap_or_else(|| l.trim_start()))
                .collect();
            for l in airy_lines(&inner) {
                out.push(format!("{pad}> {l}").trim_end().to_owned());
            }
            i += inside;
            continue;
        }
        out.push(line.to_owned());
        // What stands in a block of code or maths is left as it is.
        let end = ["```", "~~~"].into_iter().find(|f| t.starts_with(f));
        if let Some(end) = end.or((t == "$$").then_some("$$")) {
            while i < lines.len() {
                out.push(lines[i].to_owned());
                i += 1;
                if lines[i - 1].trim_start().starts_with(end) {
                    break;
                }
            }
            last = Part::Text;
        }
    }
    out
}

/// A line without what differs only in how it is written.
fn plain(line: &str) -> String {
    let mut t = line.trim();
    let mut quoted = false;
    while let Some(rest) = t.strip_prefix('>') {
        t = rest.trim_start();
        quoted = true;
    }
    if quoted
        && let Some((_, rest)) = t.strip_prefix("[!").and_then(|r| r.split_once(']'))
        && rest.starts_with(['-', '+'])
    {
        return format!("▸ {}", rest[1..].trim());
    }
    let bare: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if bare.len() >= 3
        && ['-', '*', '_']
            .iter()
            .any(|r| bare.chars().all(|c| c == *r))
    {
        return "---".into();
    }
    if t.starts_with('|') {
        let rule = bare.contains("-") && bare.chars().all(|c| "|-:".contains(c));
        return if rule {
            let cells = bare.trim_matches('|').split('|').count();
            "|-".repeat(cells)
        } else {
            bare.trim_end_matches('|').to_owned()
        };
    }
    if let Some(rest) = t.strip_prefix("* ").or_else(|| t.strip_prefix("+ ")) {
        return format!("- {}", rest.trim());
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && t[digits..].starts_with([')', '.']) && t[digits + 1..].starts_with(' ') {
        // The numbers of a list are counted anew by every app.
        return format!("1. {}", t[digits + 1..].trim());
    }
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    if hashes > 3 && t[hashes..].starts_with(' ') {
        return format!("### {}", t[hashes..].trim());
    }
    t.to_owned()
}

/// `file` with the changes that lead from `base` to `new`. `base` is how the page wrote itself when
/// it was the same as the file, so all that differs between these two is the author's hand.
pub fn merged(file: &str, base: &str, new: &str) -> String {
    let eol = if file.contains("\r\n") { "\r\n" } else { "\n" };
    let own: Vec<&str> = file.lines().collect();
    let was: Vec<&str> = base.lines().collect();
    let now: Vec<&str> = new.lines().collect();
    let (own_plain, was_plain): (Vec<_>, Vec<_>) = (
        own.iter().map(|l| plain(l)).collect(),
        was.iter().map(|l| plain(l)).collect(),
    );
    let mut to_own = vec![None; was.len()];
    for (b, o) in common(was.len(), own.len(), |b, o| was_plain[b] == own_plain[o]) {
        to_own[b] = Some(o);
    }
    let mut to_now = vec![None; was.len()];
    for (b, n) in common(was.len(), now.len(), |b, n| was[b] == now[n]) {
        to_now[b] = Some(n);
    }
    let mut out: Vec<&str> = Vec::with_capacity(own.len() + 8);
    let (mut b0, mut o0, mut n0) = (0, 0, 0);
    for b in 0..=was.len() {
        // A line that all three have, or the end.
        let (o, n) = if b == was.len() {
            (own.len(), now.len())
        } else if let (Some(o), Some(n)) = (to_own[b], to_now[b]) {
            (o, n)
        } else {
            continue;
        };
        let (mine, old, fresh) = (&own[o0..o], &was[b0..b], &now[n0..n]);
        if old == fresh {
            out.extend(mine);
        } else {
            // The empty lines around it are the author's.
            let blank = |l: &&&str| l.trim().is_empty();
            let above = mine.iter().take_while(blank).count();
            let below = mine[above..].iter().rev().take_while(blank).count();
            let head = fresh.iter().take_while(blank).count();
            let foot = fresh[head..].iter().rev().take_while(blank).count();
            let empty = |n: usize| std::iter::repeat_n("", n);
            let kept = &fresh[head..fresh.len() - foot];
            out.extend(empty(above.max(head)));
            out.extend(kept);
            if !kept.is_empty() {
                out.extend(empty(below.max(foot)));
            }
        }
        if b < was.len() {
            out.push(own[o]);
        }
        (b0, o0, n0) = (b + 1, o + 1, n + 1);
    }
    let mut text = out.join(eol);
    if file.is_empty() || file.ends_with('\n') {
        text.push_str(eol);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_that_would_run_together_get_an_empty_line() {
        let body =
            "one\ntwo\n| a |\n| --- |\n| 1 |\nafter\n---\n- x\n    - y\nend\n```\na\n---\n```";
        assert_eq!(
            airy(body),
            "one\ntwo\n\n| a |\n| --- |\n| 1 |\n\nafter\n\n---\n- x\n    - y\n\nend\n```\na\n---\n```"
        );
        assert_eq!(
            airy("▸ Top\n    in\n    ▸ Deep\n        - z\nout"),
            "> [!note]- Top\n> in\n>\n> > [!note]- Deep\n> > - z\n\nout"
        );
        assert_eq!(airy(&airy(body)), airy(body));
    }

    #[test]
    fn only_what_changed_is_written() {
        let file = "* one\n\n***\n\n#### small\n\n|a|b|\n|:-|-:|\n|1|2|\n\nlast\n";
        let base = "- one\n\n---\n### small\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\nlast\n";
        assert_eq!(merged(file, base, base), file);
        let new = base.replace("last", "LAST");
        assert_eq!(merged(file, base, &new), file.replace("last", "LAST"));
        let new = base.replace("- one\n", "- one\n- two\n");
        assert_eq!(
            merged(file, base, &new),
            file.replace("* one\n", "* one\n- two\n")
        );
        let crlf = file.replace('\n', "\r\n");
        let new = base.replace("| 1 |", "| 9 |");
        assert_eq!(
            merged(&crlf, base, &new),
            crlf.replace("|1|2|", "| 9 | 2 |")
        );
    }
}
