//! Inline Markdown for Knowledge blocks (`**bold**`, `[[Page]]`, `#tag`, …) and the link graph and
//! Markdown vault export built on it. Pure logic: no UI types.

use super::{knowledge_blocks, knowledge_vault};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rustc_hash::{FxHashMap, FxHashSet};
use uuid::Uuid;

use super::knowledge_standalone::{KnowledgeNote, KnowledgeSpace, NotionBlockKind, Page};

/// Where a click on an inline link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// `[[Title]]`, matched against page titles without regard to case.
    Page(String),
    Tag(String),
    Url(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// A formula in TeX.
    pub math: bool,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub mark: bool,
    /// Part of a card: the `::` between question and answer, or a `{{hidden}}` word.
    pub card: bool,
    pub link: Option<LinkTarget>,
}

/// A run of text with one style. `src` is the character index in the source where `text` starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub src: usize,
}

/// Cheap test that lets plain blocks skip parsing.
pub fn has_markup(text: &str) -> bool {
    text.contains(['*', '_', '~', '=', '`', '[', '#', '$'])
        || text.contains("://")
        || super::page_cards::may_hold(text)
}

pub fn parse(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    walk(&chars, 0, chars.len(), &Style::default(), &mut out);
    out
}

fn push(out: &mut Vec<Span>, c: char, style: &Style, src: usize) {
    if let Some(last) = out.last_mut()
        && last.style == *style
        && last.src + last.text.chars().count() == src
    {
        last.text.push(c);
        return;
    }
    out.push(Span {
        text: c.to_string(),
        style: style.clone(),
        src,
    });
}

/// First position in `from..end` where `pat` starts.
fn find(chars: &[char], from: usize, end: usize, pat: &[char]) -> Option<usize> {
    (from..(end + 1).saturating_sub(pat.len())).find(|&i| chars[i..].starts_with(pat))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn push_all(out: &mut Vec<Span>, chars: &[char], from: usize, to: usize, style: &Style) {
    if from < to {
        out.push(Span {
            text: chars[from..to].iter().collect(),
            style: style.clone(),
            src: from,
        });
    }
}

fn walk(chars: &[char], start: usize, end: usize, style: &Style, out: &mut Vec<Span>) {
    let mut i = start;
    while i < end {
        let c = chars[i];
        let prev = (i > 0).then(|| chars[i - 1]);
        if c == '`'
            && let Some(close) = find(chars, i + 1, end, &['`'])
            && close > i + 1
        {
            let code = Style {
                code: true,
                ..style.clone()
            };
            push_all(out, chars, i + 1, close, &code);
            i = close + 1;
            continue;
        }
        // `$x^2$`, but not `$5 and $6`.
        if c == '$'
            && chars
                .get(i + 1)
                .is_some_and(|n| !n.is_whitespace() && *n != '$')
            && prev != Some('$')
            && let Some(close) = find(chars, i + 1, end, &['$'])
            && !chars[close - 1].is_whitespace()
            && !chars
                .get(close + 1)
                .is_some_and(|n| n.is_alphanumeric() || *n == '$')
        {
            let math = Style {
                math: true,
                ..style.clone()
            };
            push_all(out, chars, i + 1, close, &math);
            i = close + 1;
            continue;
        }
        if style.link.is_none() {
            if c == '['
                && chars.get(i + 1) == Some(&'[')
                && let Some(close) = find(chars, i + 2, end, &[']', ']'])
                && close > i + 2
            {
                let bar = find(chars, i + 2, close, &['|']);
                let target: String = chars[i + 2..bar.unwrap_or(close)].iter().collect();
                let link = Style {
                    link: Some(LinkTarget::Page(target.trim().to_owned())),
                    ..style.clone()
                };
                let from = bar.filter(|b| b + 1 < close).map_or(i + 2, |b| b + 1);
                push_all(out, chars, from, close, &link);
                i = close + 2;
                continue;
            }
            if c == '['
                && let Some(mid) = find(chars, i + 1, end, &[']', '('])
                && mid > i + 1
                && let Some(close) = find(chars, mid + 2, end, &[')'])
                && close > mid + 2
            {
                let link = Style {
                    link: Some(LinkTarget::Url(chars[mid + 2..close].iter().collect())),
                    ..style.clone()
                };
                walk(chars, i + 1, mid, &link, out);
                i = close + 1;
                continue;
            }
            if matches!(c, 'h' | 'n')
                && !prev.is_some_and(is_word)
                && ["http://", "https://", "notesys://"].iter().any(|p| {
                    let p: Vec<char> = p.chars().collect();
                    i + p.len() < end && chars[i..end].starts_with(&p)
                })
            {
                let mut stop = (i..end).find(|&j| chars[j].is_whitespace()).unwrap_or(end);
                while stop > i && matches!(chars[stop - 1], '.' | ',' | ')' | ';' | '!' | '?') {
                    stop -= 1;
                }
                let link = Style {
                    link: Some(LinkTarget::Url(chars[i..stop].iter().collect())),
                    ..style.clone()
                };
                push_all(out, chars, i, stop, &link);
                i = stop;
                continue;
            }
            if c == '#' && !prev.is_some_and(|p| is_word(p) || p == '#') {
                let stop = (i + 1..end)
                    .find(|&j| !is_tag_char(chars[j]))
                    .unwrap_or(end);
                // `#1` is a number, not a tag.
                if chars[i + 1..stop].iter().any(|t| t.is_alphabetic()) {
                    let link = Style {
                        link: Some(LinkTarget::Tag(chars[i + 1..stop].iter().collect())),
                        ..style.clone()
                    };
                    push_all(out, chars, i, stop, &link);
                    i = stop;
                    continue;
                }
            }
        }
        let double = chars.get(i + 1) == Some(&c);
        if double
            && c == '{'
            && !style.card
            && let Some(close) = find(chars, i + 2, end, &['}', '}'])
            && close > i + 2
        {
            let hidden = Style {
                card: true,
                ..style.clone()
            };
            walk(chars, i + 2, close, &hidden, out);
            i = close + 2;
            continue;
        }
        if double && c == ':' && prev.is_some_and(char::is_whitespace) {
            let n = chars[i..end].iter().take_while(|c| **c == ':').count();
            let own = chars[..end].get(i + n).is_none_or(|c| c.is_whitespace());
            let sign = Style {
                card: own && n <= 3,
                ..style.clone()
            };
            push_all(out, chars, i, i + n, &sign);
            i += n;
            continue;
        }
        if double && matches!(c, '*' | '_' | '~' | '=') {
            if let Some(close) = find(chars, i + 2, end, &[c, c])
                && close > i + 2
                && !chars[i + 2].is_whitespace()
                && !chars[close - 1].is_whitespace()
            {
                let mut inner = style.clone();
                match c {
                    '~' => inner.strike = true,
                    '=' => inner.mark = true,
                    _ => inner.bold = true,
                }
                walk(chars, i + 2, close, &inner, out);
                i = close + 2;
                continue;
            }
            push(out, c, style, i);
            push(out, c, style, i + 1);
            i += 2;
            continue;
        }
        if matches!(c, '*' | '_')
            && !(c == '_' && prev.is_some_and(is_word))
            && let Some(close) = find(chars, i + 1, end, &[c])
            && close > i + 1
            && !chars[i + 1].is_whitespace()
            && !chars[close - 1].is_whitespace()
            && !(c == '_' && chars.get(close + 1).copied().is_some_and(is_word))
        {
            let inner = Style {
                italic: true,
                ..style.clone()
            };
            walk(chars, i + 1, close, &inner, out);
            i = close + 1;
            continue;
        }
        push(out, c, style, i);
        i += 1;
    }
}

/// The text after an unclosed `[[` that ends at character `caret`, with the index of the first `[`.
pub fn open_link_query(text: &str, caret: usize) -> Option<(usize, String)> {
    let before: Vec<char> = text.chars().take(caret).collect();
    let start = (0..before.len().saturating_sub(1))
        .rev()
        .find(|&i| before[i] == '[' && before[i + 1] == '[')?;
    let query: String = before[start + 2..].iter().collect();
    (!query.contains(['[', ']', '\n']) && query.chars().count() <= 60).then_some((start, query))
}

/// Replace the open link at `start..caret` with `[[title]]`. Returns the new caret.
pub fn complete_link(text: &mut String, start: usize, caret: usize, title: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut rest = &chars[caret..];
    if rest.starts_with(&[']', ']']) {
        rest = &rest[2..];
    }
    let link = format!("[[{title}]]");
    let end = start + link.chars().count();
    *text = chars[..start]
        .iter()
        .collect::<String>()
        .chars()
        .chain(link.chars())
        .chain(rest.iter().copied())
        .collect();
    end
}

/// Tags typed inline in a page together with the ones in its Tags property, sorted, no duplicates.
pub fn note_tags(note: &KnowledgeNote) -> Vec<String> {
    let mut seen = FxHashSet::default();
    let mut out = Vec::new();
    let mut add = |t: &str| {
        let t = t.trim().trim_start_matches('#');
        if !t.is_empty() && seen.insert(t.to_lowercase()) {
            out.push(t.to_owned());
        }
    };
    note.tags.iter().for_each(|t| add(t));
    for b in &note.blocks {
        if b.kind != NotionBlockKind::Code && b.text.contains('#') {
            for s in parse(&b.text) {
                if let Some(LinkTarget::Tag(t)) = s.style.link {
                    add(&t);
                }
            }
        }
    }
    out.sort_by_key(|t| t.to_lowercase());
    out
}

/// Who links to whom, resolved once and shared by the side panel, graph and status bar.
#[derive(Default)]
pub struct LinkIndex {
    pub titles: FxHashMap<String, Uuid>,
    pub out: FxHashMap<Uuid, Vec<Uuid>>,
    pub back: FxHashMap<Uuid, Vec<Uuid>>,
    /// Links to pages that do not exist yet.
    pub missing: FxHashMap<Uuid, Vec<String>>,
    pub tags: BTreeMap<String, Vec<Uuid>>,
}

impl LinkIndex {
    pub fn build(notes: &[Page]) -> Self {
        let mut ix = Self::default();
        let live = || notes.iter().filter(|n| !n.trashed);
        for n in live() {
            let t = n.title.trim().to_lowercase();
            if !t.is_empty() {
                ix.titles.entry(t).or_insert(n.id);
            }
        }
        // A page's own title wins over another page's other name.
        for n in live() {
            for a in knowledge_vault::aliases(n) {
                ix.titles.entry(a.to_lowercase()).or_insert(n.id);
            }
        }
        let ids: FxHashSet<Uuid> = live().map(|n| n.id).collect();
        for n in live() {
            let mut seen = FxHashSet::default();
            let mut link = |ix: &mut Self, to: Uuid| {
                if to != n.id && seen.insert(to) {
                    ix.out.entry(n.id).or_default().push(to);
                    ix.back.entry(to).or_default().push(n.id);
                }
            };
            for title in n.wikilinks() {
                match ix.titles.get(&title.to_lowercase()).copied() {
                    Some(to) => link(&mut ix, to),
                    None => {
                        let m = ix.missing.entry(n.id).or_default();
                        if !m.contains(&title) {
                            m.push(title);
                        }
                    }
                }
            }
            for b in &n.blocks {
                if b.kind == NotionBlockKind::PageLink
                    && let Some(to) = b.target_id.filter(|t| ids.contains(t))
                {
                    link(&mut ix, to);
                }
            }
            for t in note_tags(n) {
                ix.tags.entry(t.to_lowercase()).or_default().push(n.id);
            }
        }
        ix
    }
}

pub fn safe_name(title: &str) -> String {
    let s: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|#^[]".contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    let s = s.trim_matches([' ', '.']).to_owned();
    // Windows keeps these names for devices, whatever comes after a dot.
    let device = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let taken = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (device.len() == 4
            && (device.starts_with("COM") || device.starts_with("LPT"))
            && device.ends_with(|c: char| c.is_ascii_digit()));
    if s.is_empty() {
        "Untitled".into()
    } else if taken {
        format!("{s} page")
    } else {
        s
    }
}

/// Where the pages are in a Markdown vault: a sub-page sits in a folder named after its parent, which is the
/// layout Obsidian and other Markdown apps read. Names are unique without regard to case.
pub fn page_paths(ks: &KnowledgeSpace) -> Vec<(Uuid, PathBuf)> {
    let mut names: FxHashMap<Uuid, String> = FxHashMap::default();
    let mut used: FxHashSet<(Option<Uuid>, String)> = FxHashSet::default();
    let live: Vec<&KnowledgeNote> = ks
        .notes
        .iter()
        .filter(|n| !n.trashed)
        .map(|n| &**n)
        .collect();
    let parents: FxHashMap<Uuid, Option<Uuid>> = live.iter().map(|n| (n.id, n.parent_id)).collect();
    let parent = |id: Uuid| {
        parents
            .get(&id)
            .copied()
            .flatten()
            .filter(|p| parents.contains_key(p))
    };
    for n in &live {
        let base = safe_name(&n.title);
        let mut name = base.clone();
        let mut i = 2;
        while !used.insert((parent(n.id), name.to_lowercase())) {
            name = format!("{base} {i}");
            i += 1;
        }
        names.insert(n.id, name);
    }
    live.iter()
        .map(|n| {
            let mut dirs = Vec::new();
            if n.journal_day().is_some() {
                dirs.push(super::knowledge_journal::FOLDER.to_owned());
            }
            let mut at = parent(n.id);
            while let Some(p) = at {
                if dirs.len() >= 12 || p == n.id {
                    break;
                }
                dirs.push(names[&p].clone());
                at = parent(p);
            }
            let mut path: PathBuf = dirs.iter().rev().collect();
            path.push(format!("{}.md", names[&n.id]));
            (n.id, path)
        })
        .collect()
}

/// The databases and the canvas as files.
pub fn extra_files(ks: &KnowledgeSpace) -> Vec<(PathBuf, String)> {
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let paged = ks.bases.iter().any(|b| b.pages.is_some());
    let at: FxHashMap<Uuid, String> = if paged || !ks.canvas_cards.is_empty() {
        let slash = |p: PathBuf| p.to_string_lossy().replace('\\', "/");
        let paths = page_paths(ks).into_iter();
        paths.map(|(id, p)| (id, slash(p))).collect()
    } else {
        FxHashMap::default()
    };
    if !ks.canvas_cards.is_empty() {
        let json = knowledge_vault::canvas_json(ks, &|id| at.get(&id).cloned());
        files.push(("Canvas.canvas".into(), json));
    }
    let mut taken = FxHashSet::default();
    for base in &ks.bases {
        let name = safe_name(&base.name);
        let mut free = name.clone();
        let mut i = 2;
        while !taken.insert(free.to_lowercase()) {
            free = format!("{name} {i}");
            i += 1;
        }
        let folder = Path::new("Databases");
        // Rows that are pages are in the folder already; the database only says which.
        files.push(match &base.pages {
            Some(_) => (folder.join(format!("{free}.base")), base.obsidian_base(&at)),
            None => (
                folder.join(format!("{free}.csv")),
                knowledge_vault::database_csv(base),
            ),
        });
    }
    files
}

/// All files of a Markdown vault.
pub fn vault_files(ks: &KnowledgeSpace) -> Vec<(PathBuf, String)> {
    let notes: FxHashMap<Uuid, &KnowledgeNote> = ks.notes.iter().map(|n| (n.id, &**n)).collect();
    let mut files: Vec<(PathBuf, String)> = page_paths(ks)
        .into_iter()
        .map(|(id, path)| (path, notes[&id].to_folder_markdown()))
        .collect();
    files.extend(extra_files(ks));
    files
}

/// Write the vault into a new folder inside `dir`; nothing that exists is overwritten.
pub fn write_vault(dir: &Path, files: &[(PathBuf, String)]) -> std::io::Result<PathBuf> {
    let root = (1..1000)
        .map(|i| {
            dir.join(if i == 1 {
                "NoteTypeSys Vault".to_owned()
            } else {
                format!("NoteTypeSys Vault {i}")
            })
        })
        .find(|p| !p.exists())
        .ok_or_else(|| std::io::Error::other("too many vault folders"))?;
    std::fs::create_dir_all(&root)?;
    for (rel, text) in files {
        let path = root.join(rel);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, text)?;
        for name in knowledge_blocks::linked_files(text) {
            // A page may point at a file that is gone; the rest of the vault still exports.
            if let Some(from) = knowledge_blocks::stored_file(name).filter(|f| f.exists()) {
                let dir = root.join(knowledge_blocks::LINK_DIR);
                std::fs::create_dir_all(&dir)?;
                std::fs::copy(from, dir.join(name))?;
            }
        }
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_standalone::NotionBlock;

    fn plain(s: &str) -> String {
        parse(s).into_iter().map(|s| s.text).collect()
    }

    fn note(title: &str, text: &str) -> KnowledgeNote {
        let mut n = KnowledgeNote {
            title: title.into(),
            blocks: vec![NotionBlock::new(NotionBlockKind::Paragraph, text)],
            ..Default::default()
        };
        n.tags.clear();
        n.parent_id = None;
        n.sync_body_from_blocks();
        n
    }

    #[test]
    fn formulas_are_not_mistaken_for_money() {
        let math = |t: &str| -> Vec<String> {
            let all = parse(t).into_iter();
            all.filter(|s| s.style.math).map(|s| s.text).collect()
        };
        assert_eq!(math("so $x^2$, and $\\lambda$."), ["x^2", "\\lambda"]);
        assert!(math("$5 and $6, or $5-$6").is_empty());
        assert!(math("$$x$$ `$y$`").is_empty());
    }

    #[test]
    fn styles_nest_and_markers_disappear() {
        let s = parse("a **b *c* d** `x*y` ~~z~~ ==m==");
        assert_eq!(plain("a **b *c* d** `x*y`"), "a b c d x*y");
        let c = s.iter().find(|s| s.text == "c").unwrap();
        assert!(c.style.bold && c.style.italic);
        assert!(s.iter().any(|s| s.text == "x*y" && s.style.code));
        assert!(s.iter().any(|s| s.text == "z" && s.style.strike));
        assert!(s.iter().any(|s| s.text == "m" && s.style.mark));
    }

    #[test]
    fn unclosed_or_ordinary_symbols_stay_as_typed() {
        for t in [
            "2 * 3 * 4",
            "snake_case_name",
            "**open",
            "[[",
            "a == b",
            "#1 and C#",
            "`",
            "[x](",
            "é*",
        ] {
            assert_eq!(plain(t), t);
        }
    }

    #[test]
    fn links_tags_and_urls_have_targets() {
        let t = |s: &str| parse(s).into_iter().find_map(|s| s.style.link);
        assert_eq!(
            t("see [[Plan|the plan]]"),
            Some(LinkTarget::Page("Plan".into()))
        );
        assert_eq!(plain("see [[Plan|the plan]]"), "see the plan");
        assert_eq!(
            t("x #bio/cells."),
            Some(LinkTarget::Tag("bio/cells".into()))
        );
        assert_eq!(
            t("(https://a.b/c)."),
            Some(LinkTarget::Url("https://a.b/c".into()))
        );
        assert_eq!(
            t("[site](https://a.b)"),
            Some(LinkTarget::Url("https://a.b".into()))
        );
    }

    #[test]
    fn source_positions_point_at_the_visible_text() {
        let src = "é **bold** [[P|q]]";
        let chars: Vec<char> = src.chars().collect();
        for s in parse(src) {
            let n = s.text.chars().count();
            assert_eq!(chars[s.src..s.src + n].iter().collect::<String>(), s.text);
        }
    }

    #[test]
    fn link_completion_replaces_only_the_open_link() {
        let mut t = "é see [[pl and more".to_owned();
        let (start, q) = open_link_query(&t, 10).unwrap();
        assert_eq!((start, q.as_str()), (6, "pl"));
        let caret = complete_link(&mut t, start, 10, "Plan");
        assert_eq!(t, "é see [[Plan]] and more");
        assert_eq!(caret, 14);
        assert!(open_link_query(&t, 14).is_none());
    }

    #[test]
    fn index_finds_both_directions_and_missing_pages() {
        let (a, b) = (
            note("Alpha", "to [[beta]] and [[Ghost]] #Bio"),
            note("Beta", "plain"),
        );
        let ix = LinkIndex::build(&[a.clone().into(), b.clone().into()]);
        assert_eq!(ix.out[&a.id], vec![b.id]);
        assert_eq!(ix.back[&b.id], vec![a.id]);
        assert_eq!(ix.missing[&a.id], vec!["Ghost".to_owned()]);
        assert_eq!(ix.tags["bio"], vec![a.id]);
    }

    #[test]
    fn vault_paths_are_safe_unique_and_nested() {
        let mut ks = KnowledgeSpace::seeded();
        let (a, mut b, c) = (
            note("A/B: ..", "x"),
            note("Child", "y"),
            note("a-b- ..", "z"),
        );
        b.parent_id = Some(a.id);
        ks.notes = vec![a.into(), b.into(), c.into()];
        ks.canvas_cards.clear();
        ks.bases.clear();
        let paths: Vec<_> = vault_files(&ks)
            .into_iter()
            .map(|(p, _)| p.to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(paths, ["A-B-.md", "A-B-/Child.md", "a-b- 2.md"]);
        let dir = std::env::temp_dir().join(format!("nts-vault-{}", Uuid::new_v4()));
        let one = write_vault(&dir, &vault_files(&ks)).unwrap();
        let two = write_vault(&dir, &vault_files(&ks)).unwrap();
        assert!(one != two && one.join("A-B-/Child.md").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
