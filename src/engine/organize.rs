//! Keeping many documents in order: names, tags, saved searches, twins and templates that fill
//! themselves in.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, Utc};
use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::knowledge_standalone::{KnowledgeNote, NotionBlockKind, Page};
use crate::model::library::NotebookMeta;

// ---- names --------------------------------------------------------------------------------------

/// How many names are changed at once.
#[derive(Clone, Debug, Default)]
pub struct Renaming {
    pub find: String,
    pub replace: String,
    /// The new name as a whole. `{name}`, `{n}`, `{nn}`, `{date}` stand for what they say.
    pub pattern: String,
    pub first: usize,
}

impl Renaming {
    pub fn name(&self, old: &str, at: usize, day: DateTime<Utc>) -> String {
        let mut name = if self.find.is_empty() {
            old.to_owned()
        } else {
            replace_any_case(old, &self.find, &self.replace)
        };
        if !self.pattern.trim().is_empty() {
            let n = at + self.first;
            let day = day.with_timezone(&Local);
            name = self
                .pattern
                .replace("{nnn}", &format!("{n:03}"))
                .replace("{nn}", &format!("{n:02}"))
                .replace("{n}", &n.to_string())
                .replace("{date}", &day.format("%Y-%m-%d").to_string())
                .replace("{name}", &name);
        }
        let name = name.trim();
        if name.is_empty() { old } else { name }.to_owned()
    }
}

fn replace_any_case(text: &str, find: &str, with: &str) -> String {
    let pattern = regex::RegexBuilder::new(&regex::escape(find))
        .case_insensitive(true)
        .build();
    match pattern {
        Ok(p) => p.replace_all(text, regex::NoExpand(with)).into_owned(),
        Err(_) => text.to_owned(),
    }
}

// ---- tags ---------------------------------------------------------------------------------------

/// Every tag with the number of its documents and pages. Spelling with other capitals is one tag.
pub fn tags(books: &[NotebookMeta], notes: &[Page]) -> Vec<(String, usize)> {
    let mut all: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let of_books = books.iter().filter(|b| !b.trashed && !b.locked);
    let of_notes = notes.iter().filter(|n| !n.trashed);
    for tag in of_books
        .flat_map(|b| b.tags.iter().cloned())
        .chain(of_notes.flat_map(|n| super::knowledge_inline::note_tags(n)))
    {
        let one = all.entry(tag.to_lowercase()).or_insert((tag, 0));
        one.1 += 1;
    }
    let mut all: Vec<_> = all.into_values().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}

/// A tag as it can stand behind `#`.
pub fn tag_name(raw: &str) -> String {
    let raw = raw.trim().trim_start_matches('#');
    raw.split_whitespace().collect::<Vec<_>>().join("-")
}

/// Changes a tag in a list. `None` takes it out. True if something changed.
pub fn retag(list: &mut Vec<String>, old: &str, new: Option<&str>) -> bool {
    let before = list.clone();
    list.retain_mut(|t| {
        let same = t.trim_start_matches('#').to_lowercase() == old.to_lowercase();
        if let Some(new) = new.filter(|_| same) {
            new.clone_into(t);
        }
        !same || new.is_some()
    });
    let mut seen = std::collections::HashSet::new();
    list.retain(|t| seen.insert(t.to_lowercase()));
    *list != before
}

/// Changes `#old` in a text. Taken out, the word stays without its `#`.
fn retag_text(text: &str, old: &str, new: Option<&str>) -> Option<String> {
    let low = text.to_lowercase();
    if !low.contains(&format!("#{}", old.to_lowercase())) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let want: Vec<char> = old.chars().collect();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    let (mut out, mut i, mut changed) = (String::with_capacity(text.len()), 0, false);
    while i < chars.len() {
        let after = i + 1 + want.len();
        let fits = chars[i] == '#'
            && (i == 0 || !(part(chars[i - 1]) || chars[i - 1] == '#'))
            && chars.get(i + 1..after).is_some_and(|w| {
                w.iter()
                    .zip(&want)
                    .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
            })
            && chars.get(after).is_none_or(|c| !part(*c));
        if fits {
            match new {
                Some(new) => {
                    out.push('#');
                    out.push_str(new);
                }
                None => out.extend(&chars[i + 1..after]),
            }
            i = after;
            changed = true;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    changed.then_some(out)
}

/// Changes a tag everywhere in a page.
pub fn carries_tag(note: &KnowledgeNote, old: &str, new: Option<&str>) -> bool {
    retag(&mut note.tags.clone(), old, new)
        || note
            .blocks
            .iter()
            .any(|b| b.kind != NotionBlockKind::Code && retag_text(&b.text, old, new).is_some())
}

pub fn retag_note(note: &mut KnowledgeNote, old: &str, new: Option<&str>) -> bool {
    let mut changed = retag(&mut note.tags, old, new);
    for block in &mut note.blocks {
        if block.kind != NotionBlockKind::Code
            && let Some(text) = retag_text(&block.text, old, new)
        {
            block.text = text;
            changed = true;
        }
    }
    if changed {
        note.sync_body_from_blocks();
        note.updated_at = Utc::now();
    }
    changed
}

// ---- smart folders ------------------------------------------------------------------------------

pub use crate::model::library::{SmartFolder, Sort};

impl SmartFolder {
    pub fn holds(&self, n: &NotebookMeta, now: DateTime<Utc>) -> bool {
        use crate::model::document::DocumentKind::TextDocument;
        if n.trashed || (self.starred && !n.favorite) {
            return false;
        }
        let sort = match self.sort {
            Sort::Any => true,
            Sort::Pdfs => n.is_pdf_document,
            Sort::Texts => n.kind == TextDocument,
            Sort::Notebooks => !n.is_pdf_document && n.kind != TextDocument,
        };
        if !sort || (self.days > 0 && n.modified_at < now - Duration::days(self.days.into())) {
            return false;
        }
        // The words and tags of a locked notebook are not known here.
        let tagged = |t: &String| n.tags.iter().any(|x| x.eq_ignore_ascii_case(t));
        if !self.tags.is_empty() && (n.locked || !self.tags.iter().any(tagged)) {
            return false;
        }
        let words = self.words.to_lowercase();
        let (title, text) = (n.title.to_lowercase(), n.search_corpus.to_lowercase());
        words
            .split_whitespace()
            .all(|w| title.contains(w) || (!n.locked && text.contains(w)))
    }
}

// ---- twins --------------------------------------------------------------------------------------

/// Documents that seem to be the same, each group with the newest first.
///
/// `print` gives something that is equal for equal content, or nothing if that cannot be said.
pub fn twins(
    books: &[NotebookMeta],
    print: impl Fn(&NotebookMeta) -> Option<u64>,
) -> Vec<Vec<Uuid>> {
    let mut groups: FxHashMap<(usize, u64), Vec<&NotebookMeta>> = FxHashMap::default();
    let live = || books.iter().filter(|b| !b.trashed && !b.locked);
    // Only what has the same number of pages is looked at more closely.
    let mut pages: FxHashMap<usize, usize> = FxHashMap::default();
    for b in live() {
        *pages.entry(b.page_count).or_default() += 1;
    }
    for b in live().filter(|b| pages[&b.page_count] > 1) {
        if let Some(p) = print(b) {
            groups.entry((b.page_count, p)).or_default().push(b);
        }
    }
    let mut out: Vec<Vec<&NotebookMeta>> = groups.into_values().filter(|g| g.len() > 1).collect();
    for group in &mut out {
        group.sort_by_key(|b| std::cmp::Reverse(b.modified_at));
    }
    out.sort_by_key(|g| std::cmp::Reverse(g[0].modified_at));
    out.into_iter()
        .map(|g| g.into_iter().map(|b| b.id).collect())
        .collect()
}

/// What is in a saved notebook, without the names and times that every copy has of its own.
pub fn print_of(path: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let (book, assets) = crate::model::archive::load_notes_archive(path).ok()?;
    let mut h = rustc_hash::FxHasher::default();
    let mut any = false;
    for page in &book.pages {
        page.strokes.len().hash(&mut h);
        for s in &page.strokes {
            s.samples.len().hash(&mut h);
            for p in s.samples.iter().step_by(4) {
                (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
            }
            any = true;
        }
        for t in &page.text_boxes {
            t.text.hash(&mut h);
            any = true;
        }
    }
    let mut prints: Vec<u64> = Vec::new();
    for (_, bytes) in assets.files.iter() {
        let mut one = rustc_hash::FxHasher::default();
        bytes.hash(&mut one);
        prints.push(one.finish());
        any = true;
    }
    prints.sort_unstable();
    prints.hash(&mut h);
    any.then(|| h.finish())
}

// ---- templates that fill themselves in ----------------------------------------------------------

/// What a template can ask for.
pub struct Facts<'a> {
    pub title: &'a str,
    pub now: NaiveDateTime,
    /// Subject, room and teacher of the lesson, if there is one.
    pub lesson: [&'a str; 3],
    pub author: &'a str,
}

/// Replaces `{{date}}`, `{{date:DD.MM.YYYY}}`, `{{date+7}}`, `{{time}}`, `{{title}}`, `{{week}}`,
/// `{{weekday}}`, `{{subject}}`, `{{room}}`, `{{teacher}}` and `{{author}}`. What it does not know
/// stays as it is.
pub fn fill(text: &str, facts: &Facts<'_>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let Some((inside, next)) = after.split_once("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        match value(inside.trim(), facts) {
            Some(v) => out.push_str(&v),
            None => {
                out.push_str("{{");
                out.push_str(inside);
                out.push_str("}}");
            }
        }
        rest = next;
    }
    out.push_str(rest);
    out
}

fn value(asked: &str, facts: &Facts<'_>) -> Option<String> {
    let (name, format) = match asked.split_once(':') {
        Some((n, f)) => (n.trim(), Some(f.trim())),
        None => (asked, None),
    };
    let mut now = facts.now;
    let name = match name.find(['+', '-']) {
        Some(at) => {
            let days: i64 = name[at..].trim().parse().ok()?;
            now = now.checked_add_signed(Duration::try_days(days)?)?;
            name[..at].trim()
        }
        None => name,
    };
    Some(match name.to_lowercase().as_str() {
        "date" => moment(now, format.unwrap_or("YYYY-MM-DD")),
        "time" => moment(now, format.unwrap_or("HH:mm")),
        "yesterday" => moment(now - Duration::days(1), format.unwrap_or("YYYY-MM-DD")),
        "tomorrow" => moment(now + Duration::days(1), format.unwrap_or("YYYY-MM-DD")),
        "title" => facts.title.to_owned(),
        "week" => now.iso_week().week().to_string(),
        "weekday" => now.format("%A").to_string(),
        "subject" => facts.lesson[0].to_owned(),
        "room" => facts.lesson[1].to_owned(),
        "teacher" => facts.lesson[2].to_owned(),
        "author" | "name" => facts.author.to_owned(),
        _ => return None,
    })
}

/// Writes a date the way Obsidian's templates describe it.
fn moment(at: NaiveDateTime, format: &str) -> String {
    const PARTS: [(&str, &str); 19] = [
        ("YYYY", "%Y"),
        ("YY", "%y"),
        ("MMMM", "%B"),
        ("MMM", "%b"),
        ("MM", "%m"),
        ("M", "%-m"),
        ("DDDD", "%j"),
        ("DD", "%d"),
        ("D", "%-d"),
        ("dddd", "%A"),
        ("ddd", "%a"),
        ("HH", "%H"),
        ("H", "%-H"),
        ("hh", "%I"),
        ("h", "%-I"),
        ("mm", "%M"),
        ("ss", "%S"),
        ("A", "%p"),
        ("WW", "%V"),
    ];
    let mut out = String::new();
    let mut rest = format;
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some((word, next)) = rest[1..].split_once(']')
        {
            out.push_str(word);
            rest = next;
        } else if let Some((part, how)) = PARTS.iter().find(|(p, _)| rest.starts_with(p)) {
            out.push_str(&at.format(how).to_string());
            rest = &rest[part.len()..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// A new page made from another one, with its placeholders filled in.
pub fn page_from(template: &KnowledgeNote, title: &str, facts: &Facts<'_>) -> KnowledgeNote {
    let mut page = template.clone();
    page.id = Uuid::new_v4();
    page.title = title.to_owned();
    page.tags.retain(|t| !t.eq_ignore_ascii_case(TEMPLATE_TAG));
    page.history.clear();
    page.comments.clear();
    page.pinned = false;
    page.locked = false;
    (page.created_at, page.updated_at) = (Utc::now(), Utc::now());
    let filled = |t: &mut String| {
        if t.contains("{{") {
            *t = fill(t, facts);
        }
    };
    for block in &mut page.blocks {
        block.id = Uuid::new_v4();
        filled(&mut block.text);
        filled(&mut block.details);
        block.table_rows.iter_mut().flatten().for_each(filled);
    }
    page.properties.values_mut().for_each(filled);
    page.sync_body_from_blocks();
    page
}

/// Pages with this tag are offered as templates.
pub const TEMPLATE_TAG: &str = "template";

pub fn is_template(note: &KnowledgeNote) -> bool {
    !note.trashed
        && (note
            .tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case(TEMPLATE_TAG))
            || note.folder.eq_ignore_ascii_case("templates"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_standalone::NotionBlock;

    fn at(s: &str) -> NaiveDateTime {
        s.parse().unwrap()
    }

    #[test]
    fn many_names_change_at_once() {
        let day = "2026-03-04T12:00:00Z".parse().unwrap();
        let mut r = Renaming {
            find: "scan".into(),
            replace: "$1 Page".into(),
            ..Default::default()
        };
        assert_eq!(r.name("My SCAN scan", 0, day), "My $1 Page $1 Page");
        r = Renaming {
            pattern: "{date} Bio {nn} {name}".into(),
            first: 1,
            ..Default::default()
        };
        assert_eq!(r.name("x", 8, day), "2026-03-04 Bio 09 x");
        r.pattern = " ".into();
        assert_eq!(r.name("stays", 0, day), "stays");
    }

    #[test]
    fn a_tag_is_changed_everywhere_and_only_where_it_is_meant() {
        let mut n = KnowledgeNote {
            tags: vec!["Bio".into(), "biology".into(), "x".into()],
            blocks: vec![
                NotionBlock::new(NotionBlockKind::Paragraph, "#bio and #biology, a#bio #Bio."),
                NotionBlock::new(NotionBlockKind::Code, "#bio"),
            ],
            ..Default::default()
        };
        assert!(retag_note(&mut n, "bio", Some("biology")));
        assert_eq!(n.tags, ["biology", "x"]);
        assert_eq!(n.blocks[0].text, "#biology and #biology, a#bio #biology.");
        assert_eq!(n.blocks[1].text, "#bio");
        assert!(retag_note(&mut n, "biology", None));
        assert_eq!(n.blocks[0].text, "biology and biology, a#bio biology.");
        assert!(!retag_note(&mut n, "biology", None));
        assert_eq!(tag_name(" #my new  tag "), "my-new-tag");
    }

    #[test]
    fn templates_fill_themselves_in() {
        let facts = Facts {
            title: "Cells",
            now: at("2026-12-31T09:05:00"),
            lesson: ["Biology", "R 12", ""],
            author: "Me",
        };
        let text = "{{title}} {{date}} {{date:dddd, D. MMMM YYYY [at] HH:mm}} {{date+1:DD.MM.YY}} \
                    {{ week }} {{subject}}/{{room}} {{hidden}} {{open";
        assert_eq!(
            fill(text, &facts),
            "Cells 2026-12-31 Thursday, 31. December 2026 at 09:05 01.01.27 53 Biology/R 12 \
             {{hidden}} {{open"
        );
        let t = KnowledgeNote {
            tags: vec!["Template".into(), "a".into()],
            blocks: vec![NotionBlock::new(NotionBlockKind::Heading1, "{{title}}")],
            ..Default::default()
        };
        assert!(is_template(&t));
        let p = page_from(&t, "Cells", &facts);
        assert!(p.id != t.id && p.blocks[0].id != t.blocks[0].id && !is_template(&p));
        assert_eq!(
            (p.blocks[0].text.as_str(), &p.tags[..]),
            ("Cells", &["a".to_owned()][..])
        );
    }
}
