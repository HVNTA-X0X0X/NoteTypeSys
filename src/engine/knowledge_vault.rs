//! Reading and writing Knowledge as plain files: Markdown pages, Obsidian vaults, Notion exports,
//! CSV databases and JSON Canvas boards. Pure logic: no UI types.

use std::collections::{BTreeMap, HashMap};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::knowledge_blocks::{self, MAX_INDENT};
use super::knowledge_standalone::{
    CategoryTint, KnowledgeBase, KnowledgeCanvasCard, KnowledgeNote, KnowledgeSpace, NotionBlock,
    NotionBlockKind as Kind,
};

/// The property with the address a page was saved from.
pub const SOURCE: &str = "source";

/// A single file larger than this is left out of an import.
const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

// ------------------------------------------------------------------------------------------------
// Markdown
// ------------------------------------------------------------------------------------------------

/// The properties at the top of a Markdown file.
#[derive(Debug, Default, PartialEq)]
pub struct FrontMatter {
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub properties: BTreeMap<String, String>,
}

fn plain_value(v: &serde_yaml::Value) -> String {
    use serde_yaml::Value as V;
    match v {
        V::String(s) => s.trim().to_owned(),
        V::Bool(b) => b.to_string(),
        V::Number(n) => n.to_string(),
        V::Sequence(list) => list
            .iter()
            .map(plain_value)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

/// Splits the properties from the text. A block that is not valid YAML is read line by line, so a
/// stray colon does not lose the rest.
pub fn front_matter(text: &str) -> (FrontMatter, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let none = || (FrontMatter::default(), text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return none();
    };
    let mut at = 0;
    let mut end = None;
    for line in rest.split_inclusive('\n') {
        if matches!(line.trim_end(), "---" | "...") {
            end = Some((at, at + line.len()));
            break;
        }
        at += line.len();
    }
    let Some((stop, body)) = end else {
        return none();
    };
    let raw = &rest[..stop];
    let mut values: Vec<(String, String)> = Vec::new();
    match serde_yaml::from_str::<serde_yaml::Mapping>(raw) {
        Ok(map) => values.extend(map.iter().map(|(k, v)| (plain_value(k), plain_value(v)))),
        Err(_) => values.extend(raw.lines().filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((
                k.trim().to_owned(),
                v.trim().trim_matches(['"', '\'', '[', ']']).to_owned(),
            ))
        })),
    }
    let mut out = FrontMatter::default();
    for (key, value) in values {
        if key.is_empty() || value.is_empty() {
            continue;
        }
        match key.to_lowercase().as_str() {
            "title" => out.title = Some(value),
            "tags" | "tag" => {
                for tag in value.split([',', ' ']) {
                    let tag = tag.trim().trim_start_matches('#');
                    if !tag.is_empty() && !out.tags.iter().any(|t| t == tag) {
                        out.tags.push(tag.to_owned());
                    }
                }
            }
            "alias" | "aliases" => {
                out.properties.insert("aliases".into(), value);
            }
            _ => {
                out.properties.insert(key, value);
            }
        }
    }
    (out, rest[body..].trim_start_matches(['\r', '\n']))
}

fn columns(line: &str) -> usize {
    line.chars()
        .map_while(|c| match c {
            ' ' => Some(1),
            '\t' => Some(4),
            _ => None,
        })
        .sum()
}

/// `| a | b |` as cells. An escaped bar or one inside `[[Page|label]]` or code is text.
fn table_cells(line: &str) -> Vec<String> {
    let inner = line.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let mut cells = vec![String::new()];
    let (mut link, mut code) = (false, false);
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        let cell = cells.last_mut().expect("starts with one cell");
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cell.push('|');
            }
            '|' if !link && !code => cells.push(String::new()),
            _ => {
                match c {
                    '`' => code = !code,
                    '[' if chars.peek() == Some(&'[') => link = true,
                    ']' => link = false,
                    _ => {}
                }
                cell.push(c);
            }
        }
    }
    if inner.ends_with('|') && cells.last().is_some_and(|c| c.trim().is_empty()) {
        cells.pop();
    }
    cells.iter().map(|c| c.trim().to_owned()).collect()
}

fn is_table_rule(line: &str) -> bool {
    let t = line.trim();
    t.contains('-') && t.contains('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn ordered(t: &str) -> Option<&str> {
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=9).contains(&digits) {
        return None;
    }
    t[digits..]
        .strip_prefix(". ")
        .or_else(|| t[digits..].strip_prefix(") "))
}

fn callout_style(kind: &str) -> (&'static str, CategoryTint) {
    match kind.to_lowercase().as_str() {
        "tip" | "hint" | "success" | "check" | "done" => ("✓", CategoryTint::Mint),
        "warning" | "caution" | "attention" | "question" | "help" | "faq" => {
            ("!", CategoryTint::Amber)
        }
        "danger" | "error" | "bug" | "failure" | "fail" | "missing" => ("!", CategoryTint::Rose),
        "example" | "quote" | "cite" => ("✦", CategoryTint::Lavender),
        _ => ("✦", CategoryTint::Sky),
    }
}

fn single_line(kind: Kind, text: &str) -> NotionBlock {
    NotionBlock::new(kind, text.trim())
}

fn block_of_line(raw: &str) -> NotionBlock {
    let t = raw.trim();
    if let Some(block) = knowledge_blocks::block_from_link(t) {
        return block;
    }
    if let Some(inner) = t.strip_prefix("![[").and_then(|s| s.strip_suffix("]]"))
        && !inner.contains("]]")
    {
        let target = inner.split('|').next().unwrap_or(inner);
        return single_line(Kind::Embed, target);
    }
    if t.len() >= 3
        && ["---", "***", "___"].iter().any(|r| {
            t.replace(' ', "")
                .trim_matches(r.as_bytes()[0] as char)
                .is_empty()
        })
        && t.chars().filter(|c| !c.is_whitespace()).count() >= 3
    {
        return NotionBlock::new(Kind::Divider, "");
    }
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
        let kind = match hashes {
            1 => Kind::Heading1,
            2 => Kind::Heading2,
            _ => Kind::Heading3,
        };
        return single_line(kind, t[hashes..].trim_end_matches('#'));
    }
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|p| t.strip_prefix(p)) {
        for (mark, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
            if let Some(task) = rest.strip_prefix(mark) {
                let mut block = single_line(Kind::Todo, task);
                block.checked = done;
                return block;
            }
        }
        return single_line(Kind::BulletList, rest);
    }
    if let Some(rest) = ordered(t) {
        return single_line(Kind::NumberedList, rest);
    }
    if let Some(rest) = t.strip_prefix("▸ ") {
        return single_line(Kind::Toggle, rest);
    }
    if t == "[TOC]" {
        return NotionBlock::new(Kind::TableOfContents, "");
    }
    if t.len() > 4
        && let Some(eq) = t.strip_prefix("$$").and_then(|s| s.strip_suffix("$$"))
    {
        return single_line(Kind::Equation, eq);
    }
    // A web link on a line of its own is a bookmark.
    if let Some((label, url)) = t
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once("]("))
        && (url.starts_with("https://") || url.starts_with("http://"))
        && !label.contains(['[', ']'])
        && !url.contains([' ', '('])
    {
        let mut block = single_line(Kind::Bookmark, label);
        block.details = url.to_owned();
        return block;
    }
    NotionBlock::new(Kind::Paragraph, t)
}

/// Reads Markdown (CommonMark's common part, plus the task, table, callout, embed and maths forms
/// that Obsidian and Notion write) into a page's blocks. There is always at least one block.
pub fn blocks_from_markdown(text: &str) -> Vec<NotionBlock> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<NotionBlock> = Vec::new();
    // Columns of the open list levels: two, three or four spaces and tabs all nest.
    let mut open: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let t = raw.trim();
        i += 1;
        if t.is_empty() {
            continue;
        }
        let col = columns(raw);
        while open.last().is_some_and(|c| *c >= col) {
            open.pop();
        }
        let indent = (open.len() as u8).min(MAX_INDENT);
        open.push(col);
        let mut add = |mut block: NotionBlock, extra: u8| {
            block.indent = (indent + extra).min(MAX_INDENT);
            out.push(block);
        };
        // Fenced code, and a search block written the way Obsidian does.
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            let lang = t.trim_start_matches(fence.as_bytes()[0] as char).trim();
            let mut code = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                let line = lines[i];
                let skip = line
                    .char_indices()
                    .take(col)
                    .take_while(|(_, c)| c.is_whitespace())
                    .count();
                code.push(&line[skip..]);
                i += 1;
            }
            i += 1;
            let code = code.join("\n");
            if lang.eq_ignore_ascii_case("query") {
                add(NotionBlock::new(Kind::Query, code.trim()), 0);
            } else {
                let mut block = NotionBlock::new(Kind::Code, code);
                block.details = if lang.is_empty() { "text" } else { lang }.to_owned();
                add(block, 0);
            }
            continue;
        }
        if t == "$$" {
            let from = i;
            while i < lines.len() && lines[i].trim() != "$$" {
                i += 1;
            }
            add(single_line(Kind::Equation, &lines[from..i].join("\n")), 0);
            i += 1;
            continue;
        }
        if t.starts_with('|') && lines.get(i).is_some_and(|l| is_table_rule(l)) {
            let mut rows = vec![table_cells(t)];
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                rows.push(table_cells(lines[i]));
                i += 1;
            }
            let width = rows.iter().map(Vec::len).max().unwrap_or(1);
            rows.iter_mut().for_each(|r| r.resize(width, String::new()));
            let mut block = NotionBlock::new(Kind::SimpleTable, "");
            block.table_rows = rows;
            add(block, 0);
            continue;
        }
        if let Some(first) = t.strip_prefix('>') {
            let mut body = vec![first.trim()];
            while i < lines.len()
                && let Some(more) = lines[i].trim().strip_prefix('>')
            {
                body.push(more.strip_prefix(' ').unwrap_or(more));
                i += 1;
            }
            let head = body[0]
                .strip_prefix("[!")
                .and_then(|s| s.split_once(']'))
                .map(|(k, rest)| (k.trim(), rest));
            if let Some((kind, rest)) = head {
                let foldable = rest.starts_with(['-', '+']);
                let title = rest.trim_start_matches(['-', '+']).trim();
                let inner = body[1..].join("\n");
                if foldable {
                    let mut toggle = single_line(Kind::Toggle, title);
                    toggle.checked = rest.starts_with('+');
                    add(toggle, 0);
                    for mut child in blocks_from_markdown(&inner) {
                        let extra = child.indent + 1;
                        child.indent = 0;
                        add(child, extra);
                    }
                    continue;
                }
                let (icon, tint) = callout_style(kind);
                let mut block = NotionBlock::new(
                    Kind::Callout,
                    [title, inner.trim()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                // The page's own icon is kept in front of the text.
                if let Some((glyph, text)) = block.text.split_once(' ')
                    && glyph.chars().count() <= 2
                    && !glyph.chars().any(char::is_alphanumeric)
                    && (glyph == icon || !glyph.is_ascii())
                {
                    block.details = glyph.to_owned();
                    block.text = text.to_owned();
                } else {
                    block.details = icon.to_owned();
                }
                block.tint = Some(tint);
                add(block, 0);
            } else {
                add(single_line(Kind::Quote, body.join("\n").trim()), 0);
            }
            continue;
        }
        add(block_of_line(raw), 0);
    }
    knowledge_blocks::settle(&mut out);
    if out.is_empty() {
        out.push(NotionBlock::new(Kind::Paragraph, ""));
    }
    out
}

// ------------------------------------------------------------------------------------------------
// Links between pages
// ------------------------------------------------------------------------------------------------

/// The page a link names, without the heading or block after `#`.
pub fn link_page(target: &str) -> &str {
    target.split('#').next().unwrap_or(target).trim()
}

/// The heading a link names, if any.
pub fn link_heading(target: &str) -> Option<&str> {
    let (_, h) = target.split_once('#')?;
    let h = h.rsplit('#').next().unwrap_or(h).trim();
    (!h.is_empty() && !h.starts_with('^')).then_some(h)
}

/// Other names a page answers to (its `aliases` property).
pub fn aliases(note: &KnowledgeNote) -> impl Iterator<Item = &str> {
    note.properties
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("aliases") || k.eq_ignore_ascii_case("alias"))
        .flat_map(|(_, v)| v.split(','))
        .map(str::trim)
        .filter(|a| !a.is_empty())
}

/// Calls `change` with every `[[target]]` in `text`; the answer replaces the page part.
fn map_links(text: &str, change: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    while let Some(at) = rest.find("[[") {
        let Some(len) = rest[at + 2..].find("]]") else {
            break;
        };
        let inner = &rest[at + 2..at + 2 + len];
        out.push_str(&rest[..at + 2]);
        let page_len = inner.find(['#', '|']).unwrap_or(inner.len());
        match change(inner[..page_len].trim()) {
            Some(new) => {
                changed = true;
                out.push_str(&new);
                out.push_str(&inner[page_len..]);
            }
            None => out.push_str(inner),
        }
        out.push_str("]]");
        rest = &rest[at + len + 4..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// After a page was renamed: every link to it follows. Returns how many pages were touched.
/// Nothing changes when another page still has the old name, because the links are that page's.
pub fn rename_links(ks: &mut KnowledgeSpace, page: Uuid, old: &str, new: &str) -> usize {
    let (old, new) = (old.trim(), new.trim());
    if old.is_empty() || new.is_empty() || old == new || new.contains(['[', ']', '|', '#']) {
        return 0;
    }
    let same = |t: &str| t.trim().to_lowercase() == old.to_lowercase();
    if ks
        .notes
        .iter()
        .any(|n| n.id != page && !n.trashed && same(&n.title))
    {
        return 0;
    }
    let change = |t: &str| same(t).then(|| new.to_owned());
    let mut touched = 0;
    let links = |b: &NotionBlock| {
        let own_title = matches!(b.kind, Kind::PageLink) && b.target_id == Some(page);
        b.kind != Kind::Code
            && ((own_title && b.text != new)
                || (b.kind == Kind::Embed && same(link_page(&b.text)))
                || [&b.text, &b.details]
                    .into_iter()
                    .chain(b.table_rows.iter().flatten())
                    .any(|t| map_links(t, &change).is_some()))
    };
    for note in &mut ks.notes {
        // Pages without such a link are left shared with a running save.
        if !note.blocks.iter().any(links) {
            continue;
        }
        let mut hit = false;
        for b in &mut note.blocks {
            if b.kind == Kind::Code {
                continue;
            }
            let own_title = matches!(b.kind, Kind::PageLink) && b.target_id == Some(page);
            if own_title && b.text != new {
                new.clone_into(&mut b.text);
                hit = true;
            }
            if b.kind == Kind::Embed && same(link_page(&b.text)) {
                let tail = b.text.find('#').map_or("", |i| &b.text[i..]);
                b.text = format!("{new}{tail}");
                hit = true;
            }
            for text in [&mut b.text, &mut b.details]
                .into_iter()
                .chain(b.table_rows.iter_mut().flatten())
            {
                if let Some(t) = map_links(text, &change) {
                    *text = t;
                    hit = true;
                }
            }
        }
        if hit {
            note.sync_body_from_blocks();
            note.updated_at = chrono::Utc::now();
            touched += 1;
        }
    }
    for text in ks.canvas_cards.iter_mut().map(|c| &mut c.body) {
        if let Some(t) = map_links(text, &change) {
            *text = t;
            touched += 1;
        }
    }
    ks.dirty |= touched > 0;
    touched
}

// ------------------------------------------------------------------------------------------------
// Import
// ------------------------------------------------------------------------------------------------

/// What an import brought in.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Imported {
    pub pages: usize,
    pub databases: usize,
    pub files: usize,
    pub canvases: usize,
    /// Files that could not be read or are too large.
    pub skipped: usize,
}

impl Imported {
    pub fn summary(&self) -> String {
        let part = |n: usize, one: &str, many: &str| {
            (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
        };
        let parts: Vec<String> = [
            part(self.pages, "page", "pages"),
            part(self.databases, "database", "databases"),
            part(self.files, "file", "files"),
            part(self.canvases, "canvas", "canvases"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut s = if parts.is_empty() {
            "Nothing to import was found".to_owned()
        } else {
            format!("Imported {}", parts.join(", "))
        };
        if let Some(p) = part(self.skipped, "file was skipped", "files were skipped") {
            s.push_str(&format!(" ({p})"));
        }
        s
    }
}

enum Source {
    /// A folder, or only the named file in it.
    Folder(PathBuf, Option<String>),
    Zip(Box<zip::ZipArchive<std::fs::File>>),
}

impl Source {
    /// Relative paths with `/`, sorted. Hidden folders (`.obsidian`, `.git`) are left out.
    fn names(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        match self {
            Self::Folder(_, Some(name)) => out.push(name.clone()),
            Self::Folder(root, None) => {
                let mut stack = vec![(root.clone(), String::new())];
                while let Some((dir, prefix)) = stack.pop() {
                    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let Ok(kind) = e.file_type() else { continue };
                        // A link could lead out of the folder or around in a circle.
                        if name.starts_with('.') || kind.is_symlink() || out.len() >= MAX_ENTRIES {
                            continue;
                        }
                        let rel = format!("{prefix}{name}");
                        if kind.is_dir() {
                            stack.push((e.path(), format!("{rel}/")));
                        } else {
                            out.push(rel);
                        }
                    }
                }
            }
            Self::Zip(zip) => {
                out.extend(crate::model::zip_names::all(zip).take(MAX_ENTRIES));
                out.retain(|n| {
                    !n.ends_with('/')
                        && !n.starts_with("__MACOSX/")
                        && !n.split('/').any(|p| p.starts_with('.'))
                });
            }
        }
        out.sort();
        out
    }

    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut buf = Vec::new();
        match self {
            Self::Folder(root, _) => {
                let f = std::fs::File::open(root.join(name)).ok()?;
                f.take(MAX_FILE + 1).read_to_end(&mut buf).ok()?;
            }
            Self::Zip(zip) => {
                let f = zip.by_name(name).ok()?;
                f.take(MAX_FILE + 1).read_to_end(&mut buf).ok()?;
            }
        }
        (buf.len() as u64 <= MAX_FILE).then_some(buf)
    }
}

/// Strip the 32 hex digits Notion adds to file names: `Project Hub 9f3a…e12` is `Project Hub`.
pub fn without_notion_id(raw: &str) -> &str {
    let t = raw.trim();
    match t.rsplit_once(' ') {
        Some((name, id)) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            name.trim()
        }
        _ => t,
    }
}

fn split_name(path: &str) -> (&str, &str, String) {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    match file.rsplit_once('.') {
        Some((stem, ext)) => (dir, stem, ext.to_lowercase()),
        None => (dir, file, String::new()),
    }
}

fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// `../Other/Page.md` seen from `dir`, as a path from the top.
fn joined(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    parts.join("/")
}

/// Which imported file a link means.
pub struct Index {
    /// Lower-case path without extension, and lower-case file name, to page title.
    pages: HashMap<String, String>,
    /// Lower-case path and lower-case file name to the path of any other file.
    files: HashMap<String, String>,
}

impl Index {
    /// All files of a folder, as paths with `/`.
    pub fn of_folder<'a>(files: impl Iterator<Item = &'a str>) -> Self {
        let mut me = Self {
            pages: HashMap::new(),
            files: HashMap::new(),
        };
        for name in files {
            let low = name.to_lowercase();
            let short = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
            if let Some(path) = low.strip_suffix(".md") {
                let title = short(&name[..name.len() - 3]);
                me.pages.entry(short(path)).or_insert_with(|| title.clone());
                me.pages.insert(path.to_owned(), title);
            } else {
                me.files
                    .entry(short(&low))
                    .or_insert_with(|| name.to_owned());
                me.files.insert(low, name.to_owned());
            }
        }
        me
    }

    fn page(&self, dir: &str, target: &str) -> Option<&String> {
        let t = target.trim().to_lowercase();
        let t = t.strip_suffix(".md").unwrap_or(&t);
        self.pages
            .get(&joined(&dir.to_lowercase(), t))
            .or_else(|| self.pages.get(t))
            .or_else(|| self.pages.get(t.rsplit('/').next().unwrap_or(t)))
    }

    fn file(&self, dir: &str, target: &str) -> Option<&String> {
        let t = target.trim().to_lowercase();
        self.files
            .get(&joined(&dir.to_lowercase(), &t))
            .or_else(|| self.files.get(&t))
            .or_else(|| self.files.get(t.rsplit('/').next().unwrap_or(&t)))
    }
}

/// Rewrites one file's links to this app's form: page links become `[[Title]]`, and a picture or
/// file is copied in and stands on a line of its own.
pub fn localized(
    text: &str,
    dir: &str,
    index: &Index,
    store: &mut dyn FnMut(&str) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_code = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
        }
        if in_code || !(line.contains("[[") || line.contains("](")) {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let pad = &line[..line.len() - t.len()];
        let mut now = String::new();
        let mut files: Vec<String> = Vec::new();
        let mut rest = line;
        while let Some(at) = rest.find('[') {
            let bang = rest[..at].ends_with('!');
            let before = &rest[..at - usize::from(bang)];
            let tail = &rest[at..];
            // `[[target|label]]`
            if let Some(len) = tail.strip_prefix("[[").and_then(|s| s.find("]]")) {
                let inner = &tail[2..2 + len];
                let (target, label) = match inner.split_once('|') {
                    Some((t, l)) => (t, Some(l)),
                    None => (inner, None),
                };
                let page = link_page(target);
                now.push_str(before);
                if let Some(title) = index.page(dir, page) {
                    let anchor = target.find('#').map_or("", |i| &target[i..]);
                    now.push_str(if bang { "![[" } else { "[[" });
                    now.push_str(title);
                    now.push_str(anchor);
                    if let Some(l) = label.filter(|_| !bang) {
                        now.push('|');
                        now.push_str(l);
                    }
                    now.push_str("]]");
                } else if let Some(name) = index.file(dir, page)
                    && let Some(stored) = store(name)
                {
                    let shown = name.rsplit('/').next().unwrap_or(name);
                    let picture = is_picture(&stored);
                    files.push(format!(
                        "{}[{}]({}{stored})",
                        if picture { "!" } else { "" },
                        if picture { "" } else { shown },
                        knowledge_blocks::LINK_DIR
                    ));
                } else {
                    now.push_str(if bang { "![[" } else { "[[" });
                    now.push_str(inner);
                    now.push_str("]]");
                }
                rest = &tail[len + 4..];
                continue;
            }
            // `[label](target)`
            if let Some(mid) = tail.find("](")
                && !tail[1..mid].contains('[')
                && let Some(len) = tail[mid + 2..].find(')')
            {
                let label = &tail[1..mid];
                let target = tail[mid + 2..mid + 2 + len].trim_matches(['<', '>']);
                let web = target.contains("://") || target.starts_with("mailto:");
                let path = percent_decoded(target.split(['#', '?']).next().unwrap_or(target));
                now.push_str(before);
                if !web
                    && !bang
                    && path.to_lowercase().ends_with(".md")
                    && let Some(title) = index.page(dir, &path)
                {
                    if label == title || label.is_empty() {
                        now.push_str(&format!("[[{title}]]"));
                    } else {
                        now.push_str(&format!("[[{title}|{label}]]"));
                    }
                } else if !web
                    && !path.is_empty()
                    && let Some(name) = index.file(dir, &path)
                    && let Some(stored) = store(name)
                {
                    let picture = is_picture(&stored);
                    files.push(format!(
                        "{}[{label}]({}{stored})",
                        if picture { "!" } else { "" },
                        knowledge_blocks::LINK_DIR
                    ));
                } else {
                    now.push_str(&rest[before.len()..at + mid + 3 + len]);
                }
                rest = &tail[mid + 3 + len..];
                continue;
            }
            now.push_str(&rest[..=at]);
            rest = &tail[1..];
        }
        now.push_str(rest);
        if files.is_empty() || !now.trim().trim_matches(['-', '*', ' ']).is_empty() {
            out.push_str(&now);
            out.push('\n');
        }
        for f in files {
            out.push_str(pad);
            out.push_str(&f);
            out.push('\n');
        }
    }
    out
}

fn is_picture(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    knowledge_blocks::IMAGE_TYPES.contains(&ext.as_str())
}

/// Adds a page read from Markdown.
pub fn add_markdown_page(
    ks: &mut KnowledgeSpace,
    name: &str,
    text: &str,
    parent: Option<Uuid>,
) -> Uuid {
    let name = without_notion_id(name);
    let (front, body) = front_matter(text);
    let mut properties = front.properties;
    let title = front.title.unwrap_or_else(|| name.to_owned());
    if !name.is_empty() && !title.eq_ignore_ascii_case(name) {
        // Links in the vault use the file name; keep answering to it.
        let list = properties.entry("aliases".into()).or_default();
        if !list.split(',').any(|a| a.trim().eq_ignore_ascii_case(name)) {
            if !list.is_empty() {
                list.push_str(", ");
            }
            list.push_str(name);
        }
    }
    let title = match title.trim() {
        "" => "Imported page".to_owned(),
        t => t.to_owned(),
    };
    let mut blocks = blocks_from_markdown(body);
    // Notion repeats the page's title as its first heading.
    if blocks.len() > 1
        && blocks[0].kind == Kind::Heading1
        && blocks[0].text.trim().eq_ignore_ascii_case(&title)
    {
        blocks.remove(0);
        knowledge_blocks::settle(&mut blocks);
    }
    let mut note = KnowledgeNote {
        title,
        parent_id: parent,
        tags: front.tags,
        properties,
        blocks,
        ..Default::default()
    };
    note.sync_body_from_blocks();
    let id = note.id;
    ks.notes.push(note.into());
    ks.dirty = true;
    id
}

/// Imports a folder of Markdown files (an Obsidian vault), or a `.zip` such as Notion's export.
pub fn import(ks: &mut KnowledgeSpace, path: &Path) -> Result<Imported, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let source = if path.is_dir() {
        Source::Folder(path.to_owned(), None)
    } else if ext != "zip" {
        // One file, read as if it were alone in its folder.
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let dir = path.parent().ok_or("There is no such file")?;
        Source::Folder(dir.to_owned(), name)
    } else {
        let f = std::fs::File::open(path).map_err(|e| format!("Could not open the file: {e}"))?;
        Source::Zip(Box::new(
            zip::ZipArchive::new(f).map_err(|e| format!("This is not a readable ZIP: {e}"))?,
        ))
    };
    import_from(ks, source, &mut knowledge_blocks::store_bytes)
}

fn import_from(
    ks: &mut KnowledgeSpace,
    mut source: Source,
    save: &mut dyn FnMut(&str, &[u8]) -> std::io::Result<String>,
) -> Result<Imported, String> {
    let mut done = Imported::default();
    let names = source.names();
    let mut index = Index {
        pages: HashMap::new(),
        files: HashMap::new(),
    };
    let mut pages: Vec<(String, String)> = Vec::new();
    let mut tables: Vec<String> = Vec::new();
    let mut boards: Vec<String> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    let mut bases: Vec<String> = Vec::new();
    for name in names {
        let (dir, stem, ext) = split_name(&name);
        let low = name.to_lowercase();
        match ext.as_str() {
            "md" | "markdown" => {
                let Some(bytes) = source.read(&name) else {
                    done.skipped += 1;
                    continue;
                };
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let title = front_matter(&text)
                    .0
                    .title
                    .unwrap_or_else(|| without_notion_id(stem).to_owned());
                let path = low.rsplit_once('.').map_or(low.as_str(), |(p, _)| p);
                index.pages.insert(path.to_owned(), title.clone());
                let short = path.rsplit('/').next().unwrap_or(path).to_owned();
                index.pages.entry(short).or_insert(title);
                pages.push((name, text));
            }
            "csv" => tables.push(name),
            "canvas" => boards.push(name),
            "base" => {
                let title = stem.to_owned();
                index.pages.insert(low.clone(), title.clone());
                let short = low.rsplit('/').next().unwrap_or(&low).to_owned();
                index.pages.entry(short).or_insert(title);
                bases.push(name);
            }
            _ => {
                let short = low.rsplit('/').next().unwrap_or(&low).to_owned();
                index.files.entry(short).or_insert_with(|| name.clone());
                index.files.insert(low.clone(), name.clone());
                let _ = dir;
                if super::to_markdown::accepts(&name) {
                    others.push(name);
                }
            }
        }
    }
    // Not a vault, but documents: each becomes a page. In a vault they stay what they are.
    if pages.is_empty() && tables.is_empty() && boards.is_empty() && bases.is_empty() {
        for some in others.chunks(16) {
            use rayon::prelude::*;
            let read: Vec<_> = some.iter().map(|n| (n, source.read(n))).collect();
            let texts: Vec<_> = read
                .into_par_iter()
                .map(|(n, b)| {
                    b.ok_or(String::new())
                        .and_then(|b| super::to_markdown::convert(n, &b))
                })
                .collect();
            for text in texts {
                match text {
                    Ok(c) => {
                        add_markdown_page(ks, &c.title, &c.markdown, None);
                        done.pages += 1;
                    }
                    Err(e) if others.len() == 1 && !e.is_empty() => return Err(e),
                    Err(_) => done.skipped += 1,
                }
            }
        }
        return Ok(done);
    }
    // Pages, outer folders first, so a folder's own page exists before what is inside it.
    pages.sort_by(|a, b| {
        let depth = |p: &str| p.matches('/').count();
        (depth(&a.0), &a.0).cmp(&(depth(&b.0), &b.0))
    });
    let mut stored: HashMap<String, Option<String>> = HashMap::new();
    let mut folder: HashMap<String, Uuid> = HashMap::new();
    let mut ids: HashMap<String, Uuid> = HashMap::new();
    for (name, text) in &pages {
        let (dir, stem, _) = split_name(name);
        let mut parent = None;
        let mut at = String::new();
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            if !at.is_empty() {
                at.push('/');
            }
            at.push_str(part);
            // The folder belongs to the page of the same name beside it, or gets a page.
            let id = match folder.get(&at) {
                Some(id) => *id,
                None => {
                    let id = add_markdown_page(ks, part, "", parent);
                    done.pages += 1;
                    folder.insert(at.clone(), id);
                    id
                }
            };
            parent = Some(id);
        }
        let mut store = |file: &str| {
            stored
                .entry(file.to_owned())
                .or_insert_with(|| {
                    let kept = source.read(file).and_then(|b| save(file, &b).ok());
                    if kept.is_some() {
                        done.files += 1;
                    } else {
                        done.skipped += 1;
                    }
                    kept
                })
                .clone()
        };
        let text = localized(text, dir, &index, &mut store);
        let id = add_markdown_page(ks, stem, &text, parent);
        done.pages += 1;
        let own = name.rsplit_once('.').map_or(name.as_str(), |(p, _)| p);
        folder.entry(own.to_owned()).or_insert(id);
        ids.insert(name.to_lowercase(), id);
    }
    // A base becomes a page that shows it.
    for name in &bases {
        let (dir, stem, _) = split_name(name);
        let Some(bytes) = source.read(name) else {
            done.skipped += 1;
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let page = format!("```base\n{}\n```", text.trim_end());
        add_markdown_page(ks, stem, &page, folder.get(dir).copied());
        done.pages += 1;
    }
    for name in &tables {
        // Notion writes the visible rows and all rows; the second one has everything.
        let full = name.replace(".csv", "_all.csv");
        if tables.contains(&full) {
            continue;
        }
        let (_, stem, _) = split_name(name);
        let title = without_notion_id(stem.strip_suffix("_all").unwrap_or(stem));
        match source.read(name) {
            Some(b) if ks.import_csv_bytes(title, &b).is_ok() => done.databases += 1,
            _ => done.skipped += 1,
        }
    }
    for name in &boards {
        let read = source.read(name).and_then(|b| {
            let (dir, _, _) = split_name(name);
            read_canvas(ks, &b, &|file| {
                let low = file.to_lowercase();
                ids.get(&low)
                    .or_else(|| ids.get(&joined(dir, &low)))
                    .copied()
            })
        });
        match read {
            Some(()) => done.canvases += 1,
            None => done.skipped += 1,
        }
    }
    if done == Imported::default() {
        return Err("No Markdown, CSV or canvas files were found there".into());
    }
    ks.dirty = true;
    Ok(done)
}

// ------------------------------------------------------------------------------------------------
// JSON Canvas (jsoncanvas.org), the open format of Obsidian's canvases
// ------------------------------------------------------------------------------------------------

/// The format's six preset colours, in its order.
const CANVAS_COLORS: [CategoryTint; 6] = [
    CategoryTint::Rose,
    CategoryTint::Coral,
    CategoryTint::Amber,
    CategoryTint::Mint,
    CategoryTint::Teal,
    CategoryTint::Lavender,
];

/// Adds a canvas file's cards to the right of what is already there.
fn read_canvas(
    ks: &mut KnowledgeSpace,
    bytes: &[u8],
    page: &dyn Fn(&str) -> Option<Uuid>,
) -> Option<()> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let nodes = v.get("nodes")?.as_array()?;
    let num = |n: &serde_json::Value, k: &str, or: f64| {
        n.get(k)
            .and_then(serde_json::Value::as_f64)
            .filter(|x| x.is_finite())
            .unwrap_or(or)
            .clamp(-1e6, 1e6) as f32
    };
    let text = |n: &serde_json::Value, k: &str| {
        n.get(k)
            .and_then(|t| t.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let left = nodes
        .iter()
        .map(|n| num(n, "x", 0.0))
        .fold(f32::MAX, f32::min);
    let top = nodes
        .iter()
        .map(|n| num(n, "y", 0.0))
        .fold(f32::MAX, f32::min);
    let right = ks
        .canvas_cards
        .iter()
        .map(|c| c.x + c.w)
        .fold(20.0f32, f32::max);
    let mut ids = HashMap::new();
    for n in nodes {
        let kind = text(n, "type");
        let mut card = KnowledgeCanvasCard {
            x: num(n, "x", 0.0) - left + right + 60.0,
            y: num(n, "y", 0.0) - top + 80.0,
            w: num(n, "width", 220.0).clamp(80.0, 4000.0),
            h: num(n, "height", 124.0).clamp(40.0, 4000.0),
            ..Default::default()
        };
        match kind.as_str() {
            "text" => {
                let t = text(n, "text");
                let (first, rest) = t.split_once('\n').unwrap_or((&t, ""));
                card.title = first.trim_start_matches(['#', ' ']).trim().to_owned();
                card.body = rest.trim().to_owned();
            }
            "file" => {
                let file = text(n, "file");
                card.linked_note_id = page(&file);
                card.title = split_name(&file).1.to_owned();
            }
            "link" => {
                card.title = text(n, "url");
            }
            "group" => {
                card.title = text(n, "label");
            }
            _ => continue,
        }
        if let Ok(i) = text(n, "color").parse::<usize>()
            && let Some(tint) = i.checked_sub(1).and_then(|i| CANVAS_COLORS.get(i))
        {
            card.tint = *tint;
        }
        ids.insert(text(n, "id"), card.id);
        ks.canvas_cards.push(card);
    }
    for e in v
        .get("edges")
        .and_then(|e| e.as_array())
        .into_iter()
        .flatten()
    {
        if let (Some(a), Some(b)) = (ids.get(&text(e, "fromNode")), ids.get(&text(e, "toNode"))) {
            ks.canvas_edges.push((*a, *b));
        }
    }
    Some(())
}

/// The canvas as a `.canvas` file. `path` gives the exported file of a page.
pub fn canvas_json(ks: &KnowledgeSpace, path: &dyn Fn(Uuid) -> Option<String>) -> String {
    let nodes: Vec<_> = ks
        .canvas_cards
        .iter()
        .map(|c| {
            let mut n = serde_json::json!({
                "id": c.id.simple().to_string(),
                "x": c.x.round() as i64,
                "y": c.y.round() as i64,
                "width": c.w.round() as i64,
                "height": c.h.round() as i64,
            });
            if let Some(i) = CANVAS_COLORS.iter().position(|t| *t == c.tint) {
                n["color"] = (i + 1).to_string().into();
            }
            match c.linked_note_id.and_then(path) {
                Some(file) => {
                    n["type"] = "file".into();
                    n["file"] = file.into();
                }
                None => {
                    n["type"] = "text".into();
                    n["text"] = if c.body.trim().is_empty() {
                        c.title.clone()
                    } else {
                        format!("## {}\n{}", c.title, c.body)
                    }
                    .into();
                }
            }
            n
        })
        .collect();
    let edges: Vec<_> = ks
        .canvas_edges
        .iter()
        .enumerate()
        .map(|(i, (a, b))| {
            serde_json::json!({
                "id": format!("edge{i}"),
                "fromNode": a.simple().to_string(),
                "toNode": b.simple().to_string(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "nodes": nodes, "edges": edges }))
        .unwrap_or_default()
}

/// A database as CSV, readable by Notion, Excel and others.
pub fn database_csv(base: &KnowledgeBase) -> String {
    let mut w = csv::Writer::from_writer(Vec::new());
    let _ = w.write_record(&base.columns);
    for row in &base.rows {
        let _ = w.write_record(
            base.columns
                .iter()
                .map(|c| row.get(c).map_or("", String::as_str)),
        );
    }
    w.into_inner()
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(md: &str) -> Vec<(Kind, u8, String)> {
        blocks_from_markdown(md)
            .into_iter()
            .map(|b| (b.kind, b.indent, b.text))
            .collect()
    }

    #[test]
    fn properties_are_read_as_yaml_and_survive_mistakes() {
        let (f, body) = front_matter(
            "---\ntitle: \"Plan: B\"\ntags:\n  - bio\n  - cells/dna\naliases: [One, Two]\ndone: true\n---\n\nText",
        );
        assert_eq!(f.title.as_deref(), Some("Plan: B"));
        assert_eq!(f.tags, ["bio", "cells/dna"]);
        assert_eq!(f.properties["aliases"], "One, Two");
        assert_eq!(f.properties["done"], "true");
        assert_eq!(body, "Text");
        let (f, _) = front_matter("---\na: b: c\ntags: #x, y\n---\n");
        assert_eq!(f.tags, ["x", "y"]);
        assert_eq!(front_matter("--- not\nclosed").1, "--- not\nclosed");
        assert_eq!(front_matter("---\nnever closed").1, "---\nnever closed");
    }

    #[test]
    fn lists_nest_with_any_indent() {
        for pad in ["  ", "    ", "\t"] {
            let md = format!("- a\n{pad}- b\n{pad}{pad}- [x] c\n- d\n10. ten");
            let k = kinds(&md);
            assert_eq!(
                k.iter().map(|k| k.1).collect::<Vec<_>>(),
                [0, 1, 2, 0, 0],
                "{pad:?}"
            );
            assert_eq!((k[2].0, k[4].0), (Kind::Todo, Kind::NumberedList));
            assert_eq!(k[4].2, "ten");
        }
    }

    #[test]
    fn tables_callouts_code_maths_and_embeds_become_blocks() {
        let b = blocks_from_markdown(
            "| A | B |\n|---|:-:|\n| [[P|q]] | x\\|y |\n| only |\n\n> [!warning] Care\n> more\n\n> [!note]- Fold\n> - in\n\n```rust\nfn a() {}\n\n```\n$$\nx^2\n$$\n![[Page#Part]]\n#### Deep\n***\n[Site](https://a.b/c)\n~~~query\ntag:bio\n~~~",
        );
        let k: Vec<Kind> = b.iter().map(|b| b.kind).collect();
        use Kind::*;
        assert_eq!(
            k,
            [
                SimpleTable,
                Callout,
                Toggle,
                BulletList,
                Code,
                Equation,
                Embed,
                Heading3,
                Divider,
                Bookmark,
                Query
            ]
        );
        assert_eq!(b[0].table_rows[1], ["[[P|q]]", "x|y"]);
        assert_eq!(b[0].table_rows[2], ["only", ""]);
        assert_eq!(b[1].text, "Care\nmore");
        assert_eq!((b[3].indent, b[4].text.as_str()), (1, "fn a() {}\n"));
        assert_eq!(
            (b[6].text.as_str(), b[10].text.as_str()),
            ("Page#Part", "tag:bio")
        );
    }

    #[test]
    fn odd_markdown_never_panics() {
        for md in [
            "",
            "\n\n",
            "|",
            "|-|",
            "> ",
            ">",
            "```",
            "$$",
            "![[",
            "[[]]",
            "- ",
            "#",
            "é. x",
            "1.",
            "| a |\n|---|",
            "\u{feff}---\n---\n",
            "-\t- x",
            "   ```\n é\n   ```",
        ] {
            assert!(!blocks_from_markdown(md).is_empty(), "{md:?}");
        }
    }

    #[test]
    fn a_page_reads_back_what_it_writes() {
        let md = "# H\ntext **b**\n- a\n    - b\n1. x\n- [x] t\n> quote\n| A | B |\n| --- | --- |\n| 1 | 2 |\n```rust\nlet a;\n```\n$$x$$\n![[Other]]\n```query\ntag:a\n```";
        let mut n = KnowledgeNote {
            blocks: blocks_from_markdown(md),
            ..Default::default()
        };
        n.sync_body_from_blocks();
        assert_eq!(n.body, md);
        let mut c = NotionBlock::new(Kind::Callout, "Mind this");
        c.details = "★".into();
        n.blocks = vec![c];
        n.sync_body_from_blocks();
        let back = blocks_from_markdown(&n.body);
        assert_eq!(
            (
                back[0].kind,
                back[0].details.as_str(),
                back[0].text.as_str()
            ),
            (Kind::Callout, "★", "Mind this")
        );
    }

    #[test]
    fn renaming_a_page_moves_its_links_but_not_a_namesakes() {
        let mut ks = KnowledgeSpace::empty();
        let a = add_markdown_page(&mut ks, "Old", "x", None);
        let b = add_markdown_page(
            &mut ks,
            "B",
            "see [[old]], [[Old#Part|p]] and [[Older]]\n`[[x]]`\n![[Old#Part]]\n| [[Old]] |\n|---|",
            None,
        );
        ks.notes[0].title = "New".into();
        assert_eq!(rename_links(&mut ks, a, "Old", "New"), 1);
        let n = ks.notes.iter().find(|n| n.id == b).unwrap();
        assert_eq!(
            n.blocks[0].text,
            "see [[New]], [[New#Part|p]] and [[Older]]"
        );
        assert_eq!(n.blocks[2].text, "New#Part");
        assert_eq!(n.blocks[3].table_rows[0], ["[[New]]"]);
        assert!(n.body.contains("![[New#Part]]"));
        // Another page is called "New" too: links stay with it.
        add_markdown_page(&mut ks, "New", "", None);
        assert_eq!(rename_links(&mut ks, a, "New", "Third"), 0);
    }

    #[test]
    fn a_vault_comes_in_with_folders_links_and_pictures() {
        let d = tempfile::tempdir().unwrap();
        let put = |p: &str, t: &str| {
            let p = d.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        put(
            "Home.md",
            "[[Bio/Cells|cells]] ![[pic.png]] tail\n[doc](files/a%20b.pdf)\n[[Nowhere]]",
        );
        put("Bio.md", "---\ntitle: Biology\n---\n[go](Bio/Cells.md)");
        put("Bio/Cells.md", "back to [[Bio]] and [[Home#Top]]");
        put("img/pic.png", "x");
        put("files/a b.pdf", "x");
        put(".obsidian/app.json", "{}");
        put(
            "Board.canvas",
            r##"{"nodes":[{"id":"1","type":"text","text":"# Idea\nbody","x":-100,"y":0,"width":200,"height":80,"color":"4"},{"id":"2","type":"file","file":"Bio/Cells.md","x":200,"y":0,"width":200,"height":80}],"edges":[{"id":"e","fromNode":"1","toNode":"2"}]}"##,
        );
        let mut ks = KnowledgeSpace::empty();
        let mut n = 0;
        let mut save = |name: &str, _: &[u8]| {
            n += 1;
            Ok(format!("f{n}.{}", name.rsplit('.').next().unwrap()))
        };
        let got = import_from(&mut ks, Source::Folder(d.path().into(), None), &mut save).unwrap();
        assert_eq!(
            (got.pages, got.files, got.canvases, got.skipped),
            (3, 2, 1, 0)
        );
        let page = |t: &str| ks.notes.iter().find(|n| n.title == t).unwrap();
        assert_eq!(
            page("Cells").parent_id,
            Some(page("Biology").id),
            "no second page for the folder"
        );
        assert_eq!(page("Cells").body, "back to [[Biology]] and [[Home#Top]]");
        assert_eq!(page("Biology").body, "[[Cells|go]]");
        assert_eq!(aliases(page("Biology")).collect::<Vec<_>>(), ["Bio"]);
        let home = page("Home");
        let k: Vec<Kind> = home.blocks.iter().map(|b| b.kind).collect();
        assert_eq!(
            k,
            [Kind::Paragraph, Kind::Image, Kind::File, Kind::Paragraph]
        );
        assert_eq!(home.blocks[0].text.trim_end(), "[[Cells|cells]]  tail");
        assert_eq!(home.blocks[2].text, "doc");
        assert_eq!(ks.canvas_cards.len(), 2);
        assert_eq!(ks.canvas_cards[0].title, "Idea");
        assert_eq!(ks.canvas_cards[0].tint, CategoryTint::Mint);
        assert_eq!(ks.canvas_cards[1].linked_note_id, Some(page("Cells").id));
        assert_eq!(ks.canvas_edges.len(), 1);
        // Out and back in.
        let id = page("Cells").id;
        let json = canvas_json(&ks, &|p| (p == id).then(|| "Bio/Cells.md".to_owned()));
        let mut again = KnowledgeSpace::empty();
        read_canvas(&mut again, json.as_bytes(), &|f| {
            (f == "Bio/Cells.md").then_some(id)
        })
        .unwrap();
        assert_eq!(again.canvas_cards[1].linked_note_id, Some(id));
        assert_eq!(
            (
                again.canvas_cards[0].title.as_str(),
                again.canvas_edges.len()
            ),
            ("Idea", 1)
        );
    }

    #[test]
    fn a_notion_export_loses_its_ids_and_uses_the_full_table() {
        use std::io::Write as _;
        let id = "0123456789abcdef0123456789abcdef";
        let d = tempfile::tempdir().unwrap();
        let zip_path = d.path().join("export.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            (
                format!("Home {id}.md"),
                format!("# Home\n\nSee [Tasks](Home%20{id}/Plan%20{id}.md)."),
            ),
            (
                format!("Home {id}/Plan {id}.md"),
                "# Plan\n\n- one".to_owned(),
            ),
            (format!("Home {id}/Tasks {id}.csv"), "Name\nA\n".to_owned()),
            (
                format!("Home {id}/Tasks {id}_all.csv"),
                "Name,Done\nA,Yes\nB,No\n".to_owned(),
            ),
        ] {
            z.start_file(name, o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let mut ks = KnowledgeSpace::empty();
        let got = import(&mut ks, &zip_path).unwrap();
        assert_eq!((got.pages, got.databases), (2, 1));
        assert_eq!(ks.bases[0].name, "Tasks");
        assert_eq!(ks.bases[0].rows.len(), 2);
        let home = ks.notes.iter().find(|n| n.title == "Home").unwrap();
        assert_eq!(home.body, "See [[Plan|Tasks]].");
        let plan = ks.notes.iter().find(|n| n.title == "Plan").unwrap();
        assert_eq!(plan.parent_id, Some(home.id));
        assert!(database_csv(&ks.bases[0]).starts_with("Name,Done"));
    }
}
