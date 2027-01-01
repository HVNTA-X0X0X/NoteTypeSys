//! Letters, links, notes, tracked changes, comments and list numbers on their way to Word.

use super::body::{LINK_BLUE, bare_link, marked_link};
use super::*;
use crate::engine::richtext::{decode_runs, line_prefix};
use crate::engine::wordcraft::{
    DocBlock, DocComment, InlineDiffOp, RevisionKind, WordDocumentData, compare_documents,
    inline_word_diff, to_lower_roman,
};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// A note at the end of the text: its name, its words and how they look.
pub(super) struct Note {
    pub name: String,
    text: String,
    looks: Vec<CharStyle>,
}

pub(super) fn note_in(text: &str, looks: &[CharStyle]) -> Option<Note> {
    let def = footnote_defs(text.lines().next()?).into_iter().next()?;
    let head = text.lines().next()?.len() - def.text.len();
    let from = text[..head].chars().count().min(looks.len());
    Some(Note {
        name: def.id,
        text: text[head..].trim_end().to_owned(),
        looks: looks[from..].to_vec(),
    })
}

/// What is wrapped around the letters of a paragraph. All places are numbers of letters.
#[derive(Default)]
pub(super) struct Marks {
    /// For each letter whether it was added. Empty when none was.
    pub added: Vec<bool>,
    /// What stood there before, and XML that belongs there.
    pub at: Vec<(usize, Extra)>,
    /// The paragraph itself was added.
    pub new: bool,
}

pub(super) enum Extra {
    Gone(String),
    Xml(String),
}

/// Returns true when a note id uses the lowercase Roman endnote numbering convention.
pub(super) fn is_endnote_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 16 && (1..400).any(|n| to_lower_roman(n) == name)
}

/// Collects what the parts of the package need to know of each other.
#[derive(Default)]
pub(super) struct Out {
    pub links: Vec<(String, String)>,
    pub next_rid: u32,
    /// The number in the file of each footnote.
    pub notes: FxHashMap<String, usize>,
    /// The number in the file of each endnote.
    pub endnotes: FxHashMap<String, usize>,
    pub author: String,
    pub changes: u32,
}

impl Out {
    fn change(&mut self) -> String {
        self.changes += 1;
        let author = match self.author.trim() {
            "" => "NoteTypeSys",
            a => a,
        };
        format!(
            "w:id=\"{}\" w:author=\"{}\"",
            900_000 + self.changes,
            esc(author)
        )
    }

    pub fn deleted(&mut self, text: &str) -> String {
        let body = run_body(text, "w:delText");
        format!("<w:del {}><w:r>{body}</w:r></w:del>", self.change())
    }

    pub fn deleted_paragraph(&mut self, text: &str) -> String {
        let mark = format!("<w:pPr><w:rPr><w:del {}/></w:rPr></w:pPr>", self.change());
        format!("<w:p>{mark}{}</w:p>", self.deleted(text))
    }

    pub fn added_mark(&mut self) -> String {
        format!("<w:rPr><w:ins {}/></w:rPr>", self.change())
    }

    /// The runs of a paragraph.
    pub fn runs(
        &mut self,
        text: &str,
        looks: &[CharStyle],
        base: &CharStyle,
        marks: &mut Marks,
    ) -> String {
        marks.at.sort_by_key(|m| m.0);
        let mut line = Line {
            bytes: text
                .char_indices()
                .map(|c| c.0)
                .chain([text.len()])
                .collect(),
            text,
            looks,
            base,
            marks,
            next: 0,
            xml: String::new(),
        };
        let end = line.bytes.len() - 1;
        let (mut from, mut i) = (0, 0);
        while i < end {
            let rest = &text[line.bytes[i]..];
            let to = |bytes: usize| i + rest[..bytes].chars().count();
            if rest.starts_with("[^")
                && let Some(close) = rest.chars().take(80).position(|c| c == ']')
                && let key = &text[line.bytes[i + 2]..line.bytes[i + close]]
                && let Some((tag, ref_id)) = self
                    .notes
                    .get(key)
                    .map(|&id| ("footnoteReference", id))
                    .or_else(|| self.endnotes.get(key).map(|&id| ("endnoteReference", id)))
            {
                line.letters(self, from, i, false);
                line.extras(self, i);
                let added = line.marks.added.get(i) == Some(&true);
                let note = format!(
                    "<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:{tag} w:id=\"{ref_id}\"/></w:r>"
                );
                line.xml += &if added {
                    format!("<w:ins {}>{note}</w:ins>", self.change())
                } else {
                    note
                };
                i += close + 1;
                from = i;
                continue;
            }
            let link = if rest.starts_with('[') {
                marked_link(rest)
                    .map(|(label, url, whole)| (url, i + 1, to(1 + label.len()), to(whole)))
            } else if rest.starts_with("http")
                && !(i > 0 && text[..line.bytes[i]].ends_with(char::is_alphanumeric))
            {
                bare_link(rest).map(|n| (&rest[..n], i, to(n), to(n)))
            } else {
                None
            };
            let Some((url, a, b, next)) = link else {
                i += 1;
                continue;
            };
            line.letters(self, from, i, false);
            line.extras(self, i);
            let rid = format!("rId{}", self.next_rid);
            self.next_rid += 1;
            self.links.push((rid.clone(), url.to_owned()));
            line.xml += &format!("<w:hyperlink r:id=\"{rid}\">");
            line.letters(self, a, b, true);
            line.xml += "</w:hyperlink>";
            (i, from) = (next, next);
        }
        line.letters(self, from, end, false);
        line.extras(self, usize::MAX);
        line.xml
    }
}

struct Line<'a> {
    text: &'a str,
    /// Where each letter begins, and the end.
    bytes: Vec<usize>,
    looks: &'a [CharStyle],
    base: &'a CharStyle,
    marks: &'a mut Marks,
    next: usize,
    xml: String,
}

impl Line<'_> {
    /// Everything that belongs at this place or before it.
    fn extras(&mut self, out: &mut Out, upto: usize) {
        while let Some((at, extra)) = self.marks.at.get(self.next)
            && *at <= upto
        {
            self.xml += &match extra {
                Extra::Gone(text) => out.deleted(text),
                Extra::Xml(xml) => xml.clone(),
            };
            self.next += 1;
        }
    }

    fn letters(&mut self, out: &mut Out, from: usize, to: usize, link: bool) {
        let mut i = from;
        while i < to {
            self.extras(out, i);
            let look = |i: usize| self.looks.get(i).copied().unwrap_or_default();
            let added = |i: usize| self.marks.added.get(i) == Some(&true);
            let stop = self.marks.at.get(self.next).map_or(to, |m| m.0.min(to));
            let (mut style, new) = (look(i), added(i));
            let mut j = i + 1;
            while j < stop && look(j) == style && added(j) == new {
                j += 1;
            }
            if link && style.color == 0 {
                style.color = LINK_BLUE;
                style.flags |= UNDERLINE;
            }
            let body = run_body(&self.text[self.bytes[i]..self.bytes[j]], "w:t");
            let run = format!("<w:r>{}{body}</w:r>", rpr(&style, self.base));
            self.xml += &if new {
                format!("<w:ins {}>{run}</w:ins>", out.change())
            } else {
                run
            };
            i = j;
        }
    }
}

/// Text with the signs Word has elements for.
fn run_body(text: &str, tag: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let special = |c| matches!(c, '\t' | '\n' | '\x0C' | '\u{2011}' | '\u{AD}');
        let n = rest.find(special).unwrap_or(rest.len());
        if n > 0 {
            out += &format!("<{tag} xml:space=\"preserve\">{}</{tag}>", esc(&rest[..n]));
        }
        let mut after = rest[n..].chars();
        out += match after.next() {
            Some('\t') => "<w:tab/>",
            Some('\n') => "<w:br/>",
            Some('\x0C') => "<w:br w:type=\"page\"/>",
            Some('\u{2011}') => "<w:noBreakHyphen/>",
            Some(_) => "<w:softHyphen/>",
            None => "",
        };
        rest = after.as_str();
    }
    out
}

pub(super) fn notes_xml(notes: &[Note], out: &mut Out) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\">"
    );
    x += "<w:footnote w:type=\"separator\" w:id=\"0\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>";
    x += "<w:footnote w:type=\"continuationSeparator\" w:id=\"1\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>";
    for (n, note) in notes.iter().enumerate() {
        let base = CharStyle::default();
        let words = out.runs(&note.text, &note.looks, &base, &mut Marks::default());
        x += &format!(
            "<w:footnote w:id=\"{}\"><w:p><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{words}</w:p></w:footnote>",
            n + 2
        );
    }
    x + "</w:footnotes>"
}

pub(super) fn endnotes_xml(notes: &[Note], out: &mut Out) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:endnotes xmlns:w=\"{W_NS}\" xmlns:r=\"{REL_NS}\">"
    );
    x += "<w:endnote w:type=\"separator\" w:id=\"0\"><w:p><w:r><w:separator/></w:r></w:p></w:endnote>";
    x += "<w:endnote w:type=\"continuationSeparator\" w:id=\"1\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:endnote>";
    for (n, note) in notes.iter().enumerate() {
        let base = CharStyle::default();
        let words = out.runs(&note.text, &note.looks, &base, &mut Marks::default());
        x += &format!(
            "<w:endnote w:id=\"{}\"><w:p><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:endnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{words}</w:p></w:endnote>",
            n + 2
        );
    }
    x + "</w:endnotes>"
}

// ---- tracked changes ---------------------------------------------------------------------------

/// The changes since the text the reader started from, by the lines of the text as it is now.
#[derive(Default)]
pub(super) struct Changes {
    before: FxHashMap<usize, String>,
    new: rustc_hash::FxHashSet<usize>,
    gone: BTreeMap<usize, Vec<String>>,
}

impl Changes {
    pub fn of(data: &WordDocumentData) -> Self {
        let mut out = Self::default();
        let Some(base) = data.baseline_text.as_deref().filter(|_| data.track_changes) else {
            return out;
        };
        let now = data.flatten_blocks_to_flow();
        for r in compare_documents(base, &now, "", "") {
            match r.kind {
                RevisionKind::Insert => {
                    out.new.insert(r.new_line);
                }
                RevisionKind::Delete => out.gone.entry(r.new_line).or_default().push(r.before),
                _ => {
                    out.before.insert(r.new_line, r.before);
                }
            }
        }
        out
    }

    /// The paragraphs that stood before this line.
    pub fn gone_before(&mut self, line: usize) -> Vec<String> {
        let mut rest = self.gone.split_off(&line.saturating_add(1));
        std::mem::swap(&mut rest, &mut self.gone);
        let all = rest.into_values().flatten();
        all.filter(|t| !t.contains('\x0C') && footnote_defs(t).is_empty())
            .collect()
    }

    /// The changes inside a paragraph that begins at `line`, without its first `cut` letters.
    pub fn marks(&mut self, line: usize, text: &str, cut: usize) -> Marks {
        let mut out = Marks::default();
        let lines = text.split('\n').count();
        let touched = |i| self.new.contains(&i) || self.before.contains_key(&i);
        let inside = (line + 1)..(line + lines);
        if !(line..line + lines).any(touched) && self.gone.range(inside).next().is_none() {
            return out;
        }
        out.added = vec![false; text.chars().count().saturating_sub(cut)];
        out.new = (line..line + lines).all(|i| self.new.contains(&i));
        let mut at = 0;
        for (i, words) in text.split('\n').enumerate() {
            let skip = if i == 0 { cut } else { 0 };
            let start = (at + skip).saturating_sub(cut);
            let words: &str = words
                .char_indices()
                .nth(skip)
                .map_or("", |(b, _)| &words[b..]);
            let count = words.chars().count();
            if i > 0 {
                for t in self.gone.remove(&(line + i)).into_iter().flatten() {
                    out.at.push((start, Extra::Gone(t + "\n")));
                }
            }
            if self.new.contains(&(line + i)) {
                let from = start.saturating_sub(usize::from(i > 0));
                out.added[from..start + count].fill(true);
            } else if let Some(old) = self.before.get(&(line + i)) {
                let head = line_prefix(old).filter(|_| skip > 0).map_or(0, |p| p.1);
                let old: String = old.chars().skip(head).collect();
                let mut here = start;
                for op in inline_word_diff(&old, words) {
                    match op {
                        InlineDiffOp::Equal(s) => here += s.chars().count(),
                        InlineDiffOp::Insert(s) => {
                            let to = here + s.chars().count();
                            out.added[here..to].fill(true);
                            here = to;
                        }
                        InlineDiffOp::Delete(s) => match out.at.last_mut() {
                            Some((p, Extra::Gone(t))) if *p == here => t.push_str(s),
                            _ => out.at.push((here, Extra::Gone(s.to_owned()))),
                        },
                    }
                }
            }
            at += skip + count + 1;
        }
        out
    }
}

// ---- comments ----------------------------------------------------------------------------------

/// The numbers of the replies to each comment; Word has them as comments of their own.
pub(super) type Replies = FxHashMap<u32, Vec<u32>>;

pub(super) fn replies_of(comments: &[DocComment]) -> Replies {
    let mut next = comments.iter().map(|c| c.id).max().unwrap_or(0);
    let mut number = || {
        next = next.wrapping_add(1);
        next
    };
    let all = comments.iter().filter(|c| !c.replies.is_empty());
    all.map(|c| (c.id, c.replies.iter().map(|_| number()).collect()))
        .collect()
}

pub(super) fn comment_reference(id: u32, replies: &Replies) -> String {
    let more = replies.get(&id).into_iter().flatten();
    [id].iter()
        .chain(more)
        .map(|id| format!("<w:r><w:commentReference w:id=\"{id}\"/></w:r>"))
        .collect()
}

/// Marks the words of a paragraph each comment is about. `start` is where the paragraph begins in
/// the whole text.
pub(super) fn comment_marks(
    comments: &[&DocComment],
    replies: &Replies,
    text: &str,
    start: usize,
    cut: usize,
    marks: &mut Marks,
) {
    for c in comments {
        let words = c.anchor_excerpt.as_str();
        let near = c.char_offset.saturating_sub(start);
        let places = text.match_indices(words).filter(|_| !words.is_empty());
        let places = places.take(1000).map(|(b, _)| text[..b].chars().count());
        let place = places.min_by_key(|p| p.abs_diff(near));
        let (from, to) = match place {
            Some(p) => (p, p + words.chars().count()),
            None => (0, text.chars().count()),
        };
        let (from, to) = (from.saturating_sub(cut), to.saturating_sub(cut));
        let begin = format!("<w:commentRangeStart w:id=\"{}\"/>", c.id);
        marks.at.push((from, Extra::Xml(begin)));
        let end = format!(
            "<w:commentRangeEnd w:id=\"{}\"/>{}",
            c.id,
            comment_reference(c.id, replies)
        );
        marks.at.push((to, Extra::Xml(end)));
    }
}

// ---- lists -------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Count {
    Numbers,
    Letters,
    Roman,
}

struct Num {
    kind: Count,
    level: usize,
    start: u32,
    counted: [Option<u32>; 9],
}

/// The numbered lists of a document. Each that starts anew gets a definition of its own.
#[derive(Default)]
pub(super) struct NumsOut(Vec<Num>);

impl NumsOut {
    /// The list a paragraph belongs to, and how many letters its sign takes. `None` when Word
    /// would not count as the text does; the sign then stays text.
    pub fn of(&mut self, text: &str, level: usize) -> Option<(usize, usize)> {
        let blank = text.len() - text.trim_start_matches(' ').len();
        let words = &text[blank..];
        if ["• ", "◦ ", "▪ "].iter().any(|b| words.starts_with(b)) {
            return Some((1, blank + 2));
        }
        let head = words.split_once(". ")?.0;
        let cut = blank + head.len() + 2;
        if head.is_empty() || head.len() > 6 || !head.is_ascii() || head.starts_with('0') {
            return None;
        }
        if head.bytes().all(|b| b.is_ascii_digit()) {
            return Some((
                self.take(Count::Numbers, level, head.parse().ok()?, true)?,
                cut,
            ));
        }
        let letter = head.as_bytes()[0];
        if head.len() == 1 && letter.is_ascii_lowercase() {
            let n = u32::from(letter - b'a') + 1;
            let roman = "ivxlc".contains(head);
            if let Some(id) = self.take(Count::Letters, level, n, !roman) {
                return Some((id, cut));
            }
        }
        if !head.bytes().all(|b| b"ivxlc".contains(&b)) {
            return None;
        }
        let n = (1..400).find(|n| to_lower_roman(*n) == head)?;
        Some((self.take(Count::Roman, level, n as u32, true)?, cut))
    }

    fn take(&mut self, kind: Count, level: usize, n: u32, begin: bool) -> Option<usize> {
        let level = level.min(8);
        let last = self.0.len().saturating_sub(8);
        let fits = |l: &Num| l.kind == kind && l.counted[level].map_or(1, |c| c + 1) == n;
        // A single letter alone does not say whether it is `i` or 1.
        let goes_on = |l: &Num| begin || l.counted[level].is_some();
        let found = (last..self.0.len())
            .rev()
            .find(|i| fits(&self.0[*i]) && goes_on(&self.0[*i]));
        let at = match found {
            Some(at) => at,
            None if begin => {
                self.0.push(Num {
                    kind,
                    level,
                    start: n,
                    counted: [None; 9],
                });
                self.0.len() - 1
            }
            None => return None,
        };
        let counted = &mut self.0[at].counted;
        counted[level] = Some(n);
        counted[level + 1..].fill(None);
        Some(at + 2)
    }

    pub fn xml(&self) -> String {
        let mut x = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{W_NS}\">"
        );
        let mut define = |id: usize, level: &dyn Fn(usize) -> (u32, &'static str, String)| {
            x += &format!(
                "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"multilevel\"/>"
            );
            for l in 0..9 {
                let (start, format, sign) = level(l);
                x += &format!(
                    "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"{start}\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{sign}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"{HANG}\"/></w:pPr></w:lvl>",
                    l * 567 + HANG
                );
            }
            x += "</w:abstractNum>";
        };
        define(0, &|l| (1, "bullet", ["•", "◦", "▪"][l % 3].to_owned()));
        for (i, n) in self.0.iter().enumerate() {
            let format = match n.kind {
                Count::Numbers => "decimal",
                Count::Letters => "lowerLetter",
                Count::Roman => "lowerRoman",
            };
            define(i + 1, &|l| {
                (
                    if l == n.level { n.start } else { 1 },
                    format,
                    format!("%{}.", l + 1),
                )
            });
        }
        for i in 0..=self.0.len() {
            x += &format!(
                "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{i}\"/></w:num>",
                i + 1
            );
        }
        x + "</w:numbering>"
    }
}

/// How far the text of a point hangs behind its sign, in twentieths of a point.
pub(super) const HANG: usize = 360;

/// The notes of a document.
pub(super) fn notes_in(data: &WordDocumentData) -> Vec<Note> {
    let of = |b: &DocBlock| match b {
        DocBlock::Paragraph { text, runs, .. } if text.starts_with("[^") => {
            note_in(text, &decode_runs(runs, text.chars().count()))
        }
        _ => None,
    };
    data.blocks.iter().filter_map(of).collect()
}
