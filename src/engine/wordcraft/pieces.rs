//! Parts of a document: copied and pasted with their looks, footnotes, links, and the words a
//! comment is about.

use super::*;
use crate::engine::html::Dom;
use crate::engine::richtext::{SUB, SUPER, font_id, font_name, replace_range, rgb_u32};
use std::ops::Range;

fn paragraph(text: String, looks: &[CharStyle], props: ParaProps) -> DocBlock {
    DocBlock::Paragraph {
        id: 0,
        text,
        runs: encode_runs(looks),
        props,
    }
}

/// Characters `a..b` of a paragraph as a paragraph.
pub fn part_of(block: &DocBlock, a: usize, b: usize) -> DocBlock {
    let DocBlock::Paragraph {
        text, runs, props, ..
    } = block
    else {
        return block.clone();
    };
    let looks = decode_runs(runs, char_len(text));
    let (b, a) = (b.min(looks.len()), a.min(b).min(looks.len()));
    let words = text.chars().skip(a).take(b - a).collect();
    paragraph(words, &looks[a..b], props.clone())
}

impl CrossBlockSelection {
    pub fn extract(self, blocks: &[DocBlock]) -> Vec<DocBlock> {
        let ((b0, c0), (b1, c1)) = self.ordered();
        let all = blocks.iter().enumerate().take(b1 + 1).skip(b0);
        all.map(|(i, b)| {
            let from = if i == b0 { c0 } else { 0 };
            part_of(b, from, if i == b1 { c1 } else { usize::MAX })
        })
        .collect()
    }
}

/// Plain words as paragraphs of one look.
pub fn plain_piece(text: &str, look: CharStyle) -> Vec<DocBlock> {
    let clean = text.replace("\r\n", "\n").replace('\r', "\n");
    let line = |l: &str| paragraph(l.to_owned(), &vec![look; char_len(l)], ParaProps::default());
    clean.split('\n').map(line).collect()
}

impl WordDocumentData {
    /// Puts `piece` in place of characters `a..b` of block `at`. Its first and last paragraph
    /// join what stands around them. Returns where the cursor goes.
    pub fn put_piece(
        &mut self,
        at: usize,
        (a, b): (usize, usize),
        mut piece: Vec<DocBlock>,
    ) -> (usize, usize) {
        if piece.is_empty() {
            return (at, a);
        }
        for block in &mut piece {
            block.set_id(self.alloc_id());
        }
        let Some(DocBlock::Paragraph {
            id, text, props, ..
        }) = self.blocks.get(at)
        else {
            let to = (at + 1).min(self.blocks.len());
            let end = to + piece.len() - 1;
            self.blocks.splice(to..to, piece);
            return (end, 0);
        };
        let (id, props, len) = (*id, props.clone(), char_len(text));
        let (a, b) = (a.min(len), b.clamp(a.min(len), len));
        let whole = &self.blocks[at];
        let (mut left, right) = (part_of(whole, 0, a), part_of(whole, b, len));
        left.set_id(id);
        let join = |to: &mut DocBlock, more: &DocBlock| {
            let (
                DocBlock::Paragraph { text, runs, .. },
                DocBlock::Paragraph {
                    text: t, runs: r, ..
                },
            ) = (to, more)
            else {
                return;
            };
            let mut looks = decode_runs(runs, char_len(text));
            looks.extend(decode_runs(r, char_len(t)));
            text.push_str(t);
            *runs = encode_runs(&looks);
        };
        let is_para = |b: &DocBlock| matches!(b, DocBlock::Paragraph { .. });
        let many = piece.len() > 1;
        let mut out = Vec::with_capacity(piece.len() + 2);
        let mut rest = piece.into_iter();
        let first = rest.next();
        if let Some(first) = first {
            if is_para(&first) {
                join(&mut left, &first);
                // An empty paragraph becomes the pasted one.
                if a == 0
                    && (many || b == len)
                    && let (
                        DocBlock::Paragraph { props: own, .. },
                        DocBlock::Paragraph { props: new, .. },
                    ) = (&mut left, &first)
                    && *new != ParaProps::default()
                {
                    own.clone_from(new);
                }
                out.push(left);
            } else {
                if a > 0 {
                    out.push(left);
                }
                out.push(first);
            }
        }
        out.extend(rest);
        let last = out.len() - 1;
        let caret;
        if is_para(&out[last]) {
            let DocBlock::Paragraph { text, .. } = &out[last] else {
                return (at, a);
            };
            caret = (at + last, char_len(text));
            join(&mut out[last], &right);
        } else {
            let mut right = right;
            if let DocBlock::Paragraph { props: p, .. } = &mut right {
                *p = props;
            }
            right.set_id(self.alloc_id());
            out.push(right);
            caret = (at + last + 1, 0);
        }
        self.blocks.splice(at..=at, out);
        caret
    }

    /// A footnote, or an endnote, at character `caret` of paragraph `at`. The notes are numbered
    /// again in the order they are mentioned. Returns the place behind the mention.
    pub fn put_note(&mut self, at: usize, caret: usize, end: bool, words: &str) -> usize {
        const NEW: &str = "\u{1}";
        let mention = format!("[^{NEW}]");
        let Some(DocBlock::Paragraph { text, runs, .. }) = self.blocks.get_mut(at) else {
            return caret;
        };
        let mut looks = decode_runs(runs, char_len(text));
        let look = looks
            .get(caret.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        replace_range(text, &mut looks, caret, caret, &mention, look);
        *runs = encode_runs(&looks);
        let nth = notes_in(text).iter().filter(|r| r.0.start < caret).count();
        let id = self.alloc_id();
        self.blocks.push(DocBlock::Paragraph {
            id,
            text: format!("[^{NEW}]: {words}"),
            runs: Vec::new(),
            props: ParaProps::default(),
        });
        number_notes(&mut self.blocks, end);
        let Some(DocBlock::Paragraph { text, .. }) = self.blocks.get(at) else {
            return caret;
        };
        notes_in(text).get(nth).map_or(caret, |r| r.0.end)
    }

    /// Where block `at` begins in the flat text, in characters.
    pub fn start_of(&self, at: usize) -> usize {
        let (mut flat, mut attrs, mut start) = (String::new(), Vec::new(), 0);
        for b in self.blocks.iter().take(at) {
            flat.clear();
            attrs.clear();
            b.flatten_into(&mut flat, &mut attrs);
            start += attrs.len() + 1;
        }
        start
    }

    /// Keeps every comment at its words after an edit. `seen` is what the paragraphs said before.
    pub fn follow_comments(&mut self, seen: &mut CommentPlaces) {
        if self.comments.is_empty() {
            seen.0.clear();
            return;
        }
        let mut starts = Vec::with_capacity(self.blocks.len());
        let (mut flat, mut attrs, mut start) = (String::new(), Vec::new(), 0);
        for b in &self.blocks {
            starts.push(start);
            flat.clear();
            attrs.clear();
            b.flatten_into(&mut flat, &mut attrs);
            start += attrs.len() + 1;
        }
        let place = |id: u32| self.blocks.iter().position(|b| b.id() == id);
        let text = |i: usize| match &self.blocks[i] {
            DocBlock::Paragraph { text, .. } => text.as_str(),
            _ => "",
        };
        for c in &mut self.comments {
            let bi = place(c.block_id);
            let range = match (seen.0.get(&c.id), bi) {
                (Some((r, old)), Some(i)) if old != text(i) => Some((i, moved(old, text(i), r))),
                (Some((r, _)), Some(i)) => Some((i, r.clone())),
                (Some(_), None) => None,
                (None, Some(i)) => {
                    let near = c.char_offset.saturating_sub(starts[i]);
                    nearest(text(i), &c.anchor_excerpt, near).map(|r| (i, r))
                }
                (None, None) => None,
            };
            // The paragraph was split or joined: the words are in another one now.
            let range = range.filter(|r| !r.1.is_empty() || c.anchor_excerpt.is_empty());
            let range = range.or_else(|| {
                let from = bi.unwrap_or(0);
                let all = (from..starts.len()).chain(0..from);
                let mut hits =
                    all.filter_map(|i| nearest(text(i), &c.anchor_excerpt, 0).map(|r| (i, r)));
                hits.next().filter(|_| !c.anchor_excerpt.is_empty())
            });
            if let Some((i, r)) = range {
                c.block_id = self.blocks[i].id();
                c.char_offset = starts[i] + r.start;
                if !r.is_empty() {
                    c.anchor_excerpt = text(i).chars().skip(r.start).take(r.len()).collect();
                }
                seen.0.insert(c.id, (r, text(i).to_owned()));
            } else {
                seen.0.insert(c.id, (0..0, String::new()));
            }
        }
        let ids: Vec<u32> = self.comments.iter().map(|c| c.id).collect();
        seen.0.retain(|id, _| ids.contains(id));
    }
}

/// The characters each comment is about, and what its paragraph said then.
#[derive(Clone, Debug, Default)]
pub struct CommentPlaces(rustc_hash::FxHashMap<u32, (Range<usize>, String)>);

impl CommentPlaces {
    pub fn get(&self, comment: u32) -> Option<Range<usize>> {
        self.0.get(&comment).map(|p| p.0.clone())
    }

    pub fn knows(&self, comments: &[DocComment]) -> bool {
        comments.len() == self.0.len()
    }
}

/// Where the characters `r` of `old` are in `new`.
fn moved(old: &str, new: &str, r: &Range<usize>) -> Range<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let short = a.len().min(b.len()) - head;
    let tail = a.iter().rev().zip(b.iter().rev());
    let tail = tail.take_while(|(x, y)| x == y).count().min(short);
    let to = |at: usize, end: bool| {
        if at < head || (at == head && (end || a.len() - tail > head)) {
            at
        } else if at >= a.len() - tail {
            at + b.len() - a.len()
        } else if end {
            b.len() - tail
        } else {
            head
        }
    };
    let start = to(r.start, false);
    start..to(r.end, true).max(start)
}

/// The place of `words` in `text` that is nearest to character `near`.
fn nearest(text: &str, words: &str, near: usize) -> Option<Range<usize>> {
    if words.is_empty() {
        return Some(0..0);
    }
    let n = char_len(words);
    let all = text.match_indices(words).map(|(b, _)| char_len(&text[..b]));
    all.min_by_key(|at| at.abs_diff(near)).map(|at| at..at + n)
}

/// Mentions of notes in a text: which characters, and the name. Not the name of a note's own text.
fn notes_in(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let (mut from, mut chars) = (0, 0);
    while let Some(p) = text[from..].find("[^") {
        chars += char_len(&text[from..from + p]);
        let rest = &text[from + p..];
        let name = rest.find(']').map(|e| &rest[2..e]);
        let good = name.filter(|n| !n.is_empty() && n.len() < 40 && !n.contains(['[', ' ', '\n']));
        let Some(name) = good else {
            chars += 2;
            from += p + 2;
            continue;
        };
        let n = char_len(name) + 3;
        let own = chars == 0 && rest[name.len() + 3..].starts_with(':');
        if !own {
            out.push((chars..chars + n, name.to_owned()));
        }
        chars += n;
        from += p + name.len() + 3;
    }
    out
}

fn note_text_of(text: &str) -> Option<&str> {
    let (name, _) = text.strip_prefix("[^")?.split_once("]:")?;
    (!name.contains([']', ' ', '['])).then_some(name)
}

/// Numbers the footnotes (or the endnotes, which have Roman numbers) in the order they are
/// mentioned, and puts their texts in that order. Notes with a name keep it.
pub fn number_notes(blocks: &mut [DocBlock], end: bool) {
    let ours = |name: &str| {
        name == "\u{1}"
            || if end {
                (1..400).any(|n| to_lower_roman(n) == name)
            } else {
                name.parse::<u32>().is_ok()
            }
    };
    let mut order: Vec<String> = Vec::new();
    let mut note = |name: &str| {
        if ours(name) && !order.iter().any(|o| o == name) {
            order.push(name.to_owned());
        }
    };
    for b in &*blocks {
        match b {
            DocBlock::Paragraph { text, .. } => notes_in(text).iter().for_each(|n| note(&n.1)),
            DocBlock::Table(t) => {
                let cells = t.rows.iter().flatten();
                cells.for_each(|c| notes_in(c).iter().for_each(|n| note(&n.1)));
            }
            _ => {}
        }
    }
    for b in &*blocks {
        if let DocBlock::Paragraph { text, .. } = b
            && let Some(name) = note_text_of(text)
        {
            note(name);
        }
    }
    let number = |name: &str| {
        let n = order.iter().position(|o| o == name)? + 1;
        Some(if end {
            to_lower_roman(n)
        } else {
            n.to_string()
        })
    };
    let rename = |text: &mut String, looks: &mut Vec<CharStyle>| {
        let mut all = notes_in(text);
        if let Some(name) = note_text_of(text) {
            all.insert(0, (0..char_len(name) + 3, name.to_owned()));
        }
        for (r, name) in all.into_iter().rev() {
            if let Some(now) = number(&name).filter(|n| *n != name) {
                let look = looks.get(r.start).copied().unwrap_or_default();
                replace_range(text, looks, r.start + 2, r.end - 1, &now, look);
            }
        }
    };
    let mut slots = Vec::new();
    for (i, b) in blocks.iter_mut().enumerate() {
        match b {
            DocBlock::Paragraph { text, runs, .. } => {
                let mut looks = decode_runs(runs, char_len(text));
                let own = note_text_of(text).and_then(|n| order.iter().position(|o| o == n));
                rename(text, &mut looks);
                *runs = encode_runs(&looks);
                slots.extend(own.map(|n| (n, i)));
            }
            DocBlock::Table(t) => {
                for r in 0..t.rows.len() {
                    for c in 0..t.rows[r].len() {
                        if t.rows[r][c].contains("[^") {
                            let mut looks = t.cell_letters(r, c);
                            rename(&mut t.rows[r][c], &mut looks);
                            t.set_cell_letters(r, c, &looks);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let texts: Vec<usize> = slots.iter().map(|s| s.1).collect();
    slots.sort_by_key(|s| s.0);
    let sorted: Vec<DocBlock> = slots.iter().map(|s| blocks[s.1].clone()).collect();
    for (i, b) in texts.into_iter().zip(sorted) {
        blocks[i] = b;
    }
}

/// A link written as `[words](address)`, or the mention of a note: `[^1]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// All of it, in characters.
    pub all: Range<usize>,
    /// What is shown of it.
    pub shown: Range<usize>,
    /// Empty for a note.
    pub address: String,
}

pub fn marks_in(text: &str) -> Vec<Mark> {
    if !text.contains('[') {
        return Vec::new();
    }
    let note = |(r, _): (Range<usize>, String)| Mark {
        shown: r.start + 2..r.end - 1,
        all: r,
        address: String::new(),
    };
    let mut out: Vec<Mark> = notes_in(text).into_iter().map(note).collect();
    let mut from = 0;
    while let Some(p) = text[from..].find("](") {
        let mid = from + p;
        from = mid + 2;
        let open = text[..mid].rfind('[');
        let close = text[from..].find([')', '\n']).map(|e| from + e);
        if let (Some(open), Some(close)) = (open, close)
            && text[close..].starts_with(')')
            && !text[open..mid].contains([']', '\n'])
            && open + 1 < mid
            && ["http://", "https://", "mailto:"]
                .iter()
                .any(|s| text[from..].starts_with(s))
        {
            let at = |b: usize| char_len(&text[..b]);
            out.push(Mark {
                all: at(open)..at(close) + 1,
                shown: at(open) + 1..at(mid),
                address: text[from..close].to_owned(),
            });
            from = close;
        }
    }
    out
}

// ---- pieces as HTML, for other programs --------------------------------------------------------

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html_letters(text: &str, looks: &[CharStyle], out: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    let look = |i: usize| looks.get(i).copied().unwrap_or_default();
    let mut from = 0;
    while from < chars.len() {
        let st = look(from);
        let to = (from..chars.len())
            .find(|i| look(*i) != st)
            .unwrap_or(chars.len());
        let mut css = String::new();
        if st.color != 0 {
            let [r, g, b] = u32_rgb(st.color);
            let _ = write!(css, "color:#{r:02x}{g:02x}{b:02x};");
        }
        if st.bg != 0 {
            let [r, g, b] = u32_rgb(st.bg);
            let _ = write!(css, "background-color:#{r:02x}{g:02x}{b:02x};");
        }
        if let Some(pt) = st.points() {
            let _ = write!(css, "font-size:{pt}pt;");
        }
        if st.font != 0 {
            let _ = write!(
                css,
                "font-family:'{}';",
                font_name(st.font).replace(['\'', '<', '"'], "")
            );
        }
        let mut tags: Vec<&str> = Vec::new();
        for (flag, tag) in [
            (BOLD, "b"),
            (ITALIC, "i"),
            (UNDERLINE, "u"),
            (STRIKE, "s"),
            (SUPER, "sup"),
            (SUB, "sub"),
        ] {
            if st.has(flag) {
                tags.push(tag);
            }
        }
        for t in &tags {
            let _ = write!(out, "<{t}>");
        }
        if !css.is_empty() {
            let _ = write!(out, "<span style=\"{css}\">");
        }
        let words: String = chars[from..to].iter().collect();
        out.push_str(
            &escaped(&words)
                .replace('\n', "<br>")
                .replace("  ", "&nbsp; "),
        );
        if !css.is_empty() {
            out.push_str("</span>");
        }
        for t in tags.iter().rev() {
            let _ = write!(out, "</{t}>");
        }
        from = to;
    }
}

pub fn piece_to_html(piece: &[DocBlock]) -> String {
    let mut out = String::new();
    for b in piece {
        match b {
            DocBlock::Paragraph {
                text, runs, props, ..
            } => {
                let tag = match b.heading_level() {
                    1 | 4 => "h1",
                    2 => "h2",
                    3 => "h3",
                    _ => "p",
                };
                let align = ["left", "center", "right", "justify"];
                let align = props.align.and_then(|a| align.get(usize::from(a)));
                let _ = write!(out, "<{tag}");
                if let Some(a) = align {
                    let _ = write!(out, " style=\"text-align:{a}\"");
                }
                out.push('>');
                let looks = decode_runs(runs, char_len(text));
                let mut at = 0;
                let part = |r: Range<usize>, out: &mut String| {
                    let words: String = text.chars().skip(r.start).take(r.len()).collect();
                    html_letters(&words, &looks[r.start.min(looks.len())..], out);
                };
                let mut marks = marks_in(text);
                marks.retain(|m| !m.address.is_empty());
                for m in marks {
                    part(at..m.all.start, &mut out);
                    let _ = write!(out, "<a href=\"{}\">", escaped(&m.address));
                    part(m.shown.clone(), &mut out);
                    out.push_str("</a>");
                    at = m.all.end;
                }
                part(at..char_len(text), &mut out);
                let _ = write!(out, "</{tag}>");
            }
            DocBlock::Table(t) => {
                out.push_str("<table>");
                for r in 0..t.rows.len() {
                    out.push_str("<tr>");
                    for c in 0..t.rows[r].len() {
                        out.push_str("<td>");
                        html_letters(&t.rows[r][c], &t.cell_letters(r, c), &mut out);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
            }
            _ => {}
        }
    }
    out
}

struct Reader<'a> {
    dom: &'a Dom,
    out: Vec<DocBlock>,
    text: String,
    looks: Vec<CharStyle>,
    props: ParaProps,
    /// Lists around: the next number, or none for points.
    lists: Vec<Option<usize>>,
    mark: Option<String>,
}

fn css_color(v: &str) -> Option<[u8; 3]> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let wide = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            6 => hex.to_owned(),
            _ => return None,
        };
        let n = u32::from_str_radix(&wide, 16).ok()?;
        return Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
    }
    if let Some(inner) = v.strip_prefix("rgb").and_then(|s| s.split_once('(')) {
        let parts = inner.1.trim_end_matches(')').split([',', ' ', '/']);
        let n: Vec<f32> = parts.filter_map(|p| p.trim().parse().ok()).collect();
        if n.len() < 3 || n.get(3) == Some(&0.0) {
            return None;
        }
        return Some([n[0] as u8, n[1] as u8, n[2] as u8]);
    }
    Some(match v.as_str() {
        "black" | "windowtext" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 128, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "gray" | "grey" => [128, 128, 128],
        _ => return None,
    })
}

impl Reader<'_> {
    fn end_line(&mut self) {
        let text = self.text.trim_end_matches(' ').to_owned();
        self.looks.truncate(char_len(&text));
        if !text.is_empty() {
            let props = self.props.clone();
            self.out.push(paragraph(text, &self.looks, props));
        }
        self.text.clear();
        self.looks.clear();
    }

    fn put(&mut self, words: &str, look: CharStyle, pre: bool) {
        for c in words.chars() {
            if pre && c == '\n' {
                self.end_line();
                continue;
            }
            let c = if !pre && c.is_whitespace() && c != '\u{A0}' {
                ' '
            } else {
                c
            };
            if c == ' ' && !pre && (self.text.is_empty() || self.text.ends_with(' ')) {
                continue;
            }
            if self.text.is_empty()
                && let Some(mark) = self.mark.take()
            {
                self.looks
                    .extend(std::iter::repeat_n(look, char_len(&mark)));
                self.text.push_str(&mark);
            }
            self.text.push(if c == '\u{A0}' { ' ' } else { c });
            self.looks.push(look);
        }
    }

    fn read(&mut self, at: usize, mut look: CharStyle, mut pre: bool) {
        let node = &self.dom.nodes[at];
        if node.is_text() {
            self.put(&node.text, look, pre);
            return;
        }
        let tag = node.tag.as_str();
        let block = matches!(
            tag,
            "p" | "div"
                | "li"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "pre"
                | "blockquote"
                | "ul"
                | "ol"
                | "section"
                | "article"
                | "header"
                | "footer"
                | "dt"
                | "dd"
        );
        match tag {
            "head" | "style" | "script" | "title" | "meta" | "template" | "noscript" => return,
            "br" => {
                self.end_line();
                return;
            }
            "table" => {
                self.end_line();
                self.table(at);
                return;
            }
            "b" | "strong" => look.flags |= BOLD,
            "i" | "em" => look.flags |= ITALIC,
            "u" | "ins" => look.flags |= UNDERLINE,
            "s" | "del" | "strike" => look.flags |= STRIKE,
            "sup" => look.flags |= SUPER,
            "sub" => look.flags |= SUB,
            _ => {}
        }
        let before = self.props.clone();
        if block {
            self.end_line();
        }
        if let Some(level @ 1..=3) = tag.strip_prefix('h').and_then(|n| n.parse().ok()) {
            let style = crate::engine::styles::ParaStyle::Heading(level);
            look = style.signature();
            self.props.heading_level = level;
        }
        match tag {
            "pre" => pre = true,
            "blockquote" => self.props.quote_bar = true,
            "ul" => self.lists.push(None),
            "ol" => {
                let start = node.attr("start").and_then(|s| s.parse().ok());
                self.lists.push(Some(start.unwrap_or(1)));
            }
            "li" => {
                let level = self.lists.len().saturating_sub(1).min(5);
                self.props.indent_left_mm = level as f32 * 10.0;
                self.mark = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n = n.saturating_add(1);
                        format!("{}. ", *n - 1)
                    }
                    _ => ["• ", "◦ ", "▪ "][level % 3].to_owned(),
                });
            }
            _ => {}
        }
        let css = node.attr("style").unwrap_or_default().to_owned();
        if css.contains("mso-list") && css.to_ascii_lowercase().contains("ignore") {
            // The marker of a list item from Word stands in the text.
            let mark = self.dom.text(at);
            let number = mark.trim().trim_end_matches(['.', ')']);
            let is_number = number.chars().all(|c| c.is_ascii_digit()) && !number.is_empty();
            self.mark = Some(if is_number {
                format!("{number}. ")
            } else {
                "• ".to_owned()
            });
            return;
        }
        for one in css.split(';') {
            let Some((key, value)) = one.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let flag = |look: &mut CharStyle, f: u8, on: bool| {
                look.flags = if on { look.flags | f } else { look.flags & !f };
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "font-weight" => {
                    let heavy = value.parse::<u32>().is_ok_and(|n| n >= 600);
                    flag(&mut look, BOLD, heavy || value.starts_with("bold"));
                }
                "font-style" => flag(&mut look, ITALIC, value == "italic" || value == "oblique"),
                "text-decoration" | "text-decoration-line" => {
                    if value.contains("underline") {
                        look.flags |= UNDERLINE;
                    }
                    if value.contains("line-through") {
                        look.flags |= STRIKE;
                    }
                }
                "vertical-align" if value == "super" => look.flags |= SUPER,
                "vertical-align" if value == "sub" => look.flags |= SUB,
                "color" => {
                    // Black is what the paper makes of it, so it can be read on dark paper too.
                    let c = css_color(value).filter(|c| c.iter().any(|v| *v > 48));
                    look.color = c.filter(|c| *c != [255; 3]).map_or(0, rgb_u32);
                }
                "background" | "background-color" if !block => {
                    look.bg = css_color(value)
                        .filter(|c| *c != [255; 3])
                        .map_or(0, rgb_u32);
                }
                "font-size" => {
                    let number = |unit: &str| value.strip_suffix(unit)?.trim().parse::<f32>().ok();
                    let pt = number("pt").or_else(|| number("px").map(|p| p * 0.75));
                    if let Some(pt) = pt.filter(|p| (4.0..=200.0).contains(p)) {
                        look.set_half_points((pt * 2.0).round() as u16);
                    }
                }
                "font-family" => {
                    let name = value.split(',').next().unwrap_or_default();
                    let name = name.trim_matches(|c: char| c.is_whitespace() || "\"'".contains(c));
                    let own = name.len() < 60 && !name.starts_with('-') && !name.contains("system");
                    let common = ["serif", "sans-serif", "monospace", "inherit"].contains(&name);
                    look.font = if own && !common { font_id(name) } else { 0 };
                }
                "text-align" if block => {
                    let all = ["left", "center", "right", "justify"];
                    self.props.align = all.iter().position(|a| *a == value).map(|a| a as u8);
                }
                _ => {}
            }
        }
        let address = if tag == "a" { node.attr("href") } else { None };
        let address = address.filter(|a| a.starts_with("http://") || a.starts_with("https://"));
        let address = address.filter(|a| !a.contains([')', '\n', ' ']));
        let address = address.filter(|_| {
            let words = self.dom.text(at);
            let breaks = |i: usize| {
                let tag = self.dom.nodes[i].tag.as_str();
                i != at && (tag == "br" || crate::engine::html::is_block(tag))
            };
            !words.trim().is_empty()
                && !words.contains(['[', ']'])
                && !self.dom.walk(at).any(breaks)
        });
        if address.is_some() {
            self.put("[", look, pre);
        }
        let open = self.looks.len();
        for &c in &node.children {
            self.read(c, look, pre);
        }
        if let Some(a) = address {
            // The marks look as the words they stand at.
            let last = self.looks.last().copied().unwrap_or(look);
            self.put(&format!("]({a})"), last, pre);
            self.looks[open - 1] = self.looks[open];
        }
        if block {
            self.end_line();
            self.props = before;
            self.mark = None;
        }
        if matches!(tag, "ul" | "ol") {
            self.lists.pop();
        }
    }

    fn table(&mut self, at: usize) {
        let named = |i: usize| self.dom.nodes[i].tag.as_str();
        let mut rows: Vec<Vec<String>> = Vec::new();
        for i in self.dom.walk(at).filter(|i| named(*i) == "tr").take(2000) {
            let cells = self.dom.nodes[i].children.iter();
            let cells = cells.filter(|c| matches!(named(**c), "td" | "th")).take(60);
            rows.push(cells.map(|c| self.dom.text(*c)).collect());
        }
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        if wide == 0 {
            return;
        }
        rows.iter_mut().for_each(|r| r.resize(wide, String::new()));
        let mut table = DocTable::new(0, rows.len(), wide);
        table.caption.clear();
        table.rows = rows;
        table.ensure_grid_invariants();
        self.out.push(DocBlock::Table(table));
    }
}

/// What another program copied, as paragraphs and tables. Pictures are not taken.
pub fn piece_from_html(html: &str) -> Vec<DocBlock> {
    if html.len() > 8_000_000 {
        return Vec::new();
    }
    let dom = Dom::parse(html);
    let mut reader = Reader {
        dom: &dom,
        out: Vec::new(),
        text: String::new(),
        looks: Vec::new(),
        props: ParaProps::default(),
        lists: Vec::new(),
        mark: None,
    };
    reader.read(0, CharStyle::default(), false);
    reader.end_line();
    reader.out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: CharStyle = CharStyle {
        flags: BOLD,
        size_pt: 0,
        font: 0,
        color: 0,
        bg: 0,
        spacing: 0,
        fx: 0,
    };

    fn doc(lines: &[&str]) -> WordDocumentData {
        let mut d = WordDocumentData::default();
        for l in lines {
            let id = d.alloc_id();
            let mut b = paragraph((*l).into(), &vec![SET; char_len(l)], ParaProps::default());
            b.set_id(id);
            d.blocks.push(b);
        }
        d
    }

    fn told(blocks: &[DocBlock]) -> Vec<&str> {
        blocks
            .iter()
            .map(|b| match b {
                DocBlock::Paragraph { text, .. } => text.as_str(),
                _ => "#",
            })
            .collect()
    }

    #[test]
    fn a_piece_is_pasted_with_its_looks_and_blocks() {
        let mut d = doc(&["one two", "three"]);
        let table = DocBlock::Table(DocTable::new(50, 1, 1));
        d.blocks.insert(1, table);
        let all = CrossBlockSelection {
            anchor_block: 2,
            anchor_char: 3,
            focus_block: 0,
            focus_char: 4,
        };
        let piece = all.extract(&d.blocks);
        assert_eq!(told(&piece), ["two", "#", "thr"]);
        let mut to = doc(&["ab"]);
        if let DocBlock::Paragraph { runs, .. } = &mut to.blocks[0] {
            runs.clear();
        }
        assert_eq!(to.put_piece(0, (1, 1), piece), (2, 3));
        assert_eq!(told(&to.blocks), ["atwo", "#", "thrb"]);
        let DocBlock::Paragraph { runs, .. } = &to.blocks[0] else {
            unreachable!()
        };
        assert_eq!(runs, &vec![(1, CharStyle::default()), (3, SET)]);
        let ids: std::collections::BTreeSet<_> = to.blocks.iter().map(DocBlock::id).collect();
        assert_eq!(ids.len(), 3);
        // Lines become paragraphs, and one line stays in its own.
        let mut d = doc(&["ab"]);
        assert_eq!(d.put_piece(0, (0, 1), plain_piece("x\r\ny", SET)), (1, 1));
        assert_eq!(told(&d.blocks), ["x", "yb"]);
        assert_eq!(d.put_piece(1, (1, 1), plain_piece("z", SET)), (1, 2));
        assert_eq!(told(&d.blocks), ["x", "yzb"]);
    }

    #[test]
    fn html_goes_out_and_comes_back() {
        let mut d = doc(&["plain bold", "see [here](https://a.ch/x) now"]);
        if let DocBlock::Paragraph { runs, props, .. } = &mut d.blocks[0] {
            let mut red = SET;
            red.color = rgb_u32([200, 0, 0]);
            red.set_half_points(27);
            *runs = vec![(6, CharStyle::default()), (4, red)];
            props.align = Some(1);
        }
        let mut t = DocTable::new(9, 1, 2);
        t.rows = vec![vec!["a < b".into(), "c".into()]];
        d.blocks.push(DocBlock::Table(t));
        let back = piece_from_html(&piece_to_html(&d.blocks));
        assert_eq!(back.len(), 3);
        for (a, b) in d.blocks.iter().zip(&back).take(2) {
            let mut b = b.clone();
            b.set_id(a.id());
            assert_eq!(*a, b);
        }
        assert!(matches!(&back[2], DocBlock::Table(t) if t.rows[0][0] == "a < b"));
    }

    #[test]
    fn lists_and_headings_come_from_other_programs() {
        let html = "<html><head><style>p{}</style></head><body><!--StartFragment-->\
            <h2>Head</h2><ol start=3><li>c<ul><li>in</li></ul></li><li><b>d</b></li></ol>\
            <p style='mso-list:l0 level1'><span style='mso-list:Ignore'>·<span>&nbsp; </span></span>\
            word\r\n   list</p><p>one<br>two</p><!--EndFragment--></body></html>";
        let got = piece_from_html(html);
        assert_eq!(
            told(&got),
            ["Head", "3. c", "◦ in", "4. d", "• word list", "one", "two"]
        );
        assert_eq!(got[0].heading_level(), 2);
        assert!(matches!(&got[3], DocBlock::Paragraph { runs, .. } if runs[0].1.has(BOLD)));
    }

    #[test]
    fn a_note_goes_to_the_cursor_and_all_are_in_order() {
        let mut d = doc(&[
            "one two[^1] three",
            "four[^2]",
            "[^1]: A",
            "[^2]: B",
            "after",
        ]);
        assert_eq!(d.put_note(0, 3, false, "New"), 7);
        assert_eq!(
            told(&d.blocks),
            [
                "one[^1] two[^2] three",
                "four[^3]",
                "[^1]: New",
                "[^2]: A",
                "after",
                "[^3]: B"
            ]
        );
        d.put_note(1, 0, true, "End");
        assert_eq!(told(&d.blocks)[1], "[^i]four[^3]");
        assert_eq!(told(&d.blocks)[6], "[^i]: End");
    }

    #[test]
    fn links_and_notes_are_found() {
        let got = marks_in("é [a b](https://x.ch) [^12] [no](file) [x](");
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].all.clone(), got[0].shown.clone()), (22..27, 24..26));
        assert_eq!((got[1].all.clone(), got[1].shown.clone()), (2..21, 3..6));
        assert_eq!(got[1].address, "https://x.ch");
    }

    #[test]
    fn a_comment_stays_at_its_words() {
        let mut d = doc(&["first", "the cat sat on the mat"]);
        d.comments.push(DocComment {
            id: 7,
            anchor_excerpt: "the".into(),
            char_offset: 6 + 15,
            block_id: d.blocks[1].id(),
            ..Default::default()
        });
        let mut seen = CommentPlaces::default();
        d.follow_comments(&mut seen);
        assert_eq!(seen.get(7), Some(15..18));
        let set = |d: &mut WordDocumentData, i: usize, now: &str| {
            if let DocBlock::Paragraph { text, .. } = &mut d.blocks[i] {
                *text = now.into();
            }
        };
        set(&mut d, 1, "Now the cat sat on the mat");
        d.follow_comments(&mut seen);
        assert_eq!((seen.get(7), d.comments[0].char_offset), (Some(19..22), 25));
        set(&mut d, 1, "Now the cat sat on thXe mat");
        d.follow_comments(&mut seen);
        assert_eq!(d.comments[0].anchor_excerpt, "thXe");
        // Enter before the words, then the paragraph is gone.
        set(&mut d, 1, "Now the cat");
        d.put_piece(1, (11, 11), plain_piece("\n sat on thXe mat", SET));
        d.follow_comments(&mut seen);
        assert_eq!(d.comments[0].block_id, d.blocks[2].id());
        assert_eq!(seen.get(7), Some(8..12));
    }
}
