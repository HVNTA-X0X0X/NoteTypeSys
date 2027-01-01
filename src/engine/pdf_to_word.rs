//! A PDF as a text that can be edited again: paragraphs, headings, lists, tables, pictures and links,
//! as a Word document or as Markdown.
//!
//! A PDF only knows where letters stand. Lines, columns and paragraphs are worked out from that, so a
//! page looks alike, but not the same to the millimetre.

mod page;
mod tables;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use image::ImageEncoder as _;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use self::page::{Area, Letter, Parts, Piece, Shared, Table, read};
use self::tables::{Sheet, open_table, over_the_page};
use super::docx::to_docx_full;
use super::pagesetup::PageSetup;
use super::pdf_files::{Source, list, save, sub};
use super::pdf_io::render_open_page;
use super::pdf_objects::Geometry;
use super::pdf_searchable::Progress;
use super::richtext::{BOLD, CharStyle, FlowMeta, ITALIC, encode_runs};
use super::styles::ParaStyle;
use super::wordcraft::{DocBlock, DocTable, DocTableStyle, ImageWrap, ParaProps, WordDocumentData};
use crate::model::archive::NotebookAssets;
use crate::model::document::Notebook;

/// Lines that belong together, one under the other, and how wide they may be.
struct Column {
    lines: Vec<Piece>,
    from: f32,
    to: f32,
}

enum Item {
    Text(Column),
    Table(Table),
    Picture(Area),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Align {
    #[default]
    Left,
    Middle,
    Right,
    Both,
}

#[derive(Debug, Default)]
struct Paragraph {
    letters: Vec<Letter>,
    size: f32,
    align: Align,
    /// Of its first page's text, in millimetres.
    indent: f32,
    /// Its last line is full, so it may go on over the page.
    open: bool,
}

enum Block {
    Text(Paragraph, u8),
    Table(Table),
    /// On which page and where.
    Picture(usize, Area),
    NewPage,
}

/// A document taken from a PDF.
struct Content {
    blocks: Vec<Block>,
    links: Vec<String>,
    /// Font size of plain text.
    body: f32,
    serif: bool,
    setup: PageSetup,
}

// ---------------------------------------------------------------------------------------------
// The order in which a page is read
// ---------------------------------------------------------------------------------------------

/// Pieces on the same height, from left to right, and the rows from top to bottom.
fn rows_of(mut pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    pieces.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut rows: Vec<Vec<Piece>> = Vec::new();
    for p in pieces {
        let high = p.area[3] - p.area[1];
        match rows.last_mut() {
            Some(row) if p.base - row[0].base < high * 0.35 => row.push(p),
            _ => rows.push(vec![p]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.area[0].total_cmp(&b.area[0]));
    }
    rows
}

/// The empty stripes between what `taken` covers.
fn stripes(taken: &[(f32, f32)], least: f32) -> Vec<(f32, f32)> {
    let gaps = taken.windows(2).map(|w| (w[0].1, w[1].0));
    gaps.filter(|(a, b)| b - a >= least).collect()
}

fn cover(taken: &mut Vec<(f32, f32)>, from: f32, to: f32) {
    let (mut from, mut to) = (from, to);
    taken.retain(|(a, b)| {
        let apart = *b < from || *a > to;
        if !apart {
            (from, to) = (from.min(*a), to.max(*b));
        }
        apart
    });
    let at = taken.partition_point(|t| t.0 < from);
    taken.insert(at, (from, to));
}

fn middle(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let at = v.len() / 2;
    *v.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Rows `from..to` with empty stripes all the way through.
struct Split {
    from: usize,
    to: usize,
    stripes: Vec<(f32, f32)>,
}

/// The longest part of a page that an empty stripe runs through.
fn split(rows: &[Vec<Piece>]) -> Option<Split> {
    let size = middle(rows.iter().flatten().map(|p| p.size).collect()) * 0.353;
    let least = (size * 1.2).max(3.0);
    let mut best: Option<Split> = None;
    for from in 0..rows.len() {
        if best
            .as_ref()
            .is_some_and(|b| (rows.len() - from) * 4 <= b.to - b.from)
        {
            break;
        }
        let mut taken = Vec::new();
        let mut found = Vec::new();
        let mut to = from;
        for row in &rows[from..] {
            let before = taken.clone();
            for p in row {
                cover(&mut taken, p.area[0], p.area[2]);
            }
            let open = stripes(&taken, least);
            // A line with fewer gaps than the table above it is not one of its rows.
            let ends_table = open.len() < found.len() && found.len() > 1;
            if open.is_empty() && !found.is_empty() || ends_table {
                taken = before;
                break;
            }
            found = open;
            to += 1;
        }
        // Rows that end or begin on one side only may be a heading or the next paragraph.
        let whole = |r: &Vec<Piece>| r.len() > 1;
        while to > from && !whole(&rows[to - 1]) && !beside(&rows[from..to], &found) {
            to -= 1;
        }
        let worth = |rows: usize, stripes: usize| rows * stripes.min(4);
        let longer = best
            .as_ref()
            .is_none_or(|b| worth(to - from, found.len()) > worth(b.to - b.from, b.stripes.len()));
        if to - from >= 3
            && !found.is_empty()
            && longer
            && (whole(&rows[from]) || staggered(&rows[from..]))
        {
            best = Some(Split {
                from,
                to,
                stripes: found,
            });
        }
    }
    best
}

/// The lines of two columns do not always stand at the same heights.
fn staggered(rows: &[Vec<Piece>]) -> bool {
    let (Some(a), Some(b)) = (rows.first(), rows.get(1)) else {
        return false;
    };
    let (a, b) = (a[0].area, b[0].area);
    b[1] < a[3] - (a[3] - a[1]) * 0.3 && (b[0] > a[2] || b[2] < a[0])
}

/// The last row continues a column rather than following both.
fn beside(rows: &[Vec<Piece>], stripes: &[(f32, f32)]) -> bool {
    let (Some(last), Some(s)) = (rows.last(), stripes.first()) else {
        return false;
    };
    let left = last[0].area[2] <= s.0 + 0.1;
    let same_side = rows
        .iter()
        .flatten()
        .filter(|p| (p.area[2] <= s.0 + 0.1) == left);
    let above = same_side.rev().nth(1);
    above.is_some_and(|a| last[0].base - a.base < a.size * 0.353 * 1.9)
}

/// Whether what the stripes divide are columns of running text, and not of a table.
fn is_text(rows: &[Vec<Piece>], stripe: (f32, f32)) -> bool {
    let sides = [true, false].map(|left| {
        let of = |p: &&Piece| (p.area[2] <= stripe.0 + 0.1) == left;
        let side: Vec<&Piece> = rows.iter().flatten().filter(of).collect();
        let words = middle(
            side.iter()
                .map(|p| p.text().split_whitespace().count() as f32)
                .collect(),
        );
        let from = side.iter().map(|p| p.area[0]).fold(f32::MAX, f32::min);
        let to = side.iter().map(|p| p.area[2]).fold(0.0, f32::max);
        let wide = middle(side.iter().map(|p| p.area[2] - p.area[0]).collect());
        side.len() >= 3 && words >= 3.0 && wide > (to - from) * 0.6 && to - from > 30.0
    });
    sides[0] && sides[1]
}

/// Pieces that share a height in running text, such as a name and a date at the other side.
fn in_one_line(row: Vec<Piece>) -> Option<Piece> {
    let mut row = row.into_iter();
    let mut line = row.next()?;
    for p in row {
        let tab = Letter {
            c: '\t',
            x: p.area[0],
            style: CharStyle::default(),
            link: None,
        };
        line.letters.push(tab);
        line.letters.extend(p.letters);
        line.area[2] = p.area[2].max(line.area[2]);
    }
    Some(line)
}

fn order(mut rows: Vec<Vec<Piece>>, width: (f32, f32), depth: u8, out: &mut Vec<Item>) {
    if rows.is_empty() {
        return;
    }
    let Some(s) = split(&rows).filter(|_| depth < 6) else {
        let lines: Vec<Piece> = rows.into_iter().filter_map(in_one_line).collect();
        out.push(Item::Text(Column {
            lines,
            from: width.0,
            to: width.1,
        }));
        return;
    };
    let mut after = rows.split_off(s.to);
    let mut part = rows.split_off(s.from);
    order(rows, width, depth + 1, out);
    let widest = |a: &&(f32, f32), b: &&(f32, f32)| (a.1 - a.0).total_cmp(&(b.1 - b.0));
    let text = s
        .stripes
        .iter()
        .filter(|x| is_text(&part, **x))
        .max_by(widest);
    if let Some(stripe) = text.copied() {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for p in part.into_iter().flatten() {
            if p.area[2] <= stripe.0 + 0.1 {
                left.push(p);
            } else {
                right.push(p);
            }
        }
        for side in [left, right] {
            let from = side.iter().map(|p| p.area[0]).fold(f32::MAX, f32::min);
            let to = side.iter().map(|p| p.area[2]).fold(0.0, f32::max);
            order(rows_of(side), (from, to), depth + 1, out);
        }
    } else if part.iter().filter(|r| r.len() > 1).count() * 2 > part.len() {
        // Single lines under a table are the text after it.
        let mut end = part.iter().rposition(|r| r.len() > 1).map_or(0, |i| i + 1);
        // Unless they are more lines of a cell.
        let first = s.stripes.first().map_or(f32::MAX, |x| x.1);
        while end > 0
            && let Some(next) = part.get(end).and_then(|r| r.first())
            && next.area[0] >= first - 0.1
            && next.base - part[end - 1][0].base < next.size * 0.353 * 1.45
        {
            end += 1;
        }
        after.splice(0..0, part.split_off(end));
        out.push(Item::Table(open_table(part)));
    } else {
        let lines = part.into_iter().filter_map(in_one_line).collect();
        let (from, to) = width;
        out.push(Item::Text(Column { lines, from, to }));
    }
    order(after, width, depth + 1, out);
}

fn items(parts: Parts) -> Vec<Item> {
    let from = parts
        .pieces
        .iter()
        .map(|p| p.area[0])
        .fold(f32::MAX, f32::min);
    let to = parts.pieces.iter().map(|p| p.area[2]).fold(0.0, f32::max);
    let mut out = Vec::new();
    order(rows_of(parts.pieces), (from, to), 0, &mut out);
    let tables = parts.tables.into_iter().map(|t| (t.area, Item::Table(t)));
    let pictures = parts.pictures.into_iter().map(|a| (a, Item::Picture(a)));
    let mut solid: Vec<(Area, Item)> = tables.chain(pictures).collect();
    solid.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    for (area, item) in solid {
        place(&mut out, area, item);
    }
    out
}

/// Puts a table or picture in front of the first text that is under it and in the same column.
fn place(out: &mut Vec<Item>, area: Area, item: Item) {
    let y = (area[1] + area[3]) / 2.0;
    let beside = |from: f32, to: f32| {
        let shared = to.min(area[2]) - from.max(area[0]);
        shared > 0.3 * (to - from).min(area[2] - area[0])
    };
    for i in 0..out.len() {
        match &mut out[i] {
            Item::Table(t) if t.area[1] > y && beside(t.area[0], t.area[2]) => {
                out.insert(i, item);
                return;
            }
            Item::Picture(a) if a[1] > y && beside(a[0], a[2]) => {
                out.insert(i, item);
                return;
            }
            Item::Text(c) if beside(c.from, c.to) => {
                let Some(at) = c.lines.iter().position(|l| l.base > y) else {
                    continue;
                };
                let rest = c.lines.split_off(at);
                let rest = Item::Text(Column {
                    lines: rest,
                    from: c.from,
                    to: c.to,
                });
                out.insert(i + 1, item);
                out.insert(i + 2, rest);
                return;
            }
            _ => {}
        }
    }
    out.push(item);
}

// ---------------------------------------------------------------------------------------------
// Paragraphs
// ---------------------------------------------------------------------------------------------

/// The text after a bullet, and whether there was one.
fn bullet(text: &str) -> Option<&str> {
    const MARKS: &[char] = &[
        '•', '◦', '▪', '●', '○', '■', '□', '‣', '∙', '·', '\u{f0b7}', '\u{f0a7}', '–', '-', '*',
        '➢', '✓',
    ];
    let rest = text.trim_start().strip_prefix(MARKS)?;
    rest.starts_with([' ', '\u{a0}', '\t'])
        .then(|| rest.trim_start())
}

/// Like `3.`, `2.1`, `b)` or `(iv)`.
fn numbered(text: &str) -> bool {
    let Some((head, rest)) = text.trim_start().split_once([' ', '\u{a0}', '\t']) else {
        return false;
    };
    let core = head.trim_start_matches('(').trim_end_matches(['.', ')']);
    let short = core.len() <= 4 && core.chars().all(|c| c.is_ascii_alphanumeric());
    let digits = core.split('.').all(|p| !p.is_empty() && p.len() < 4)
        && core.chars().all(|c| c.is_ascii_digit() || c == '.');
    !rest.trim().is_empty()
        && (short
            && head.ends_with([')', '.'])
            && core.len() < head.len()
            && (core.len() == 1
                || core
                    .chars()
                    .all(|c| c.is_ascii_digit() || "ivxIVX".contains(c)))
            || digits && core.contains('.'))
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

fn all_bold(letters: &[Letter]) -> bool {
    letters
        .iter()
        .all(|l| l.c.is_whitespace() || l.style.has(BOLD))
}

/// Adds the next line, without the hyphen that only the end of the line needed.
fn go_on(letters: &mut Vec<Letter>, next: &[Letter], words: &FxHashSet<String>) {
    let start = next.iter().position(|l| !l.c.is_whitespace()).unwrap_or(0);
    let next = &next[start..];
    while letters.last().is_some_and(|l| l.c.is_whitespace()) {
        letters.pop();
    }
    let (Some(last), Some(first)) = (letters.last().copied(), next.first()) else {
        letters.extend(next);
        return;
    };
    let before = letters.len().checked_sub(2).map(|i| letters[i].c);
    let word = before.is_some_and(char::is_alphabetic) && first.c.is_lowercase();
    let hyphen = matches!(last.c, '-' | '\u{2010}') && word;
    // “long-term” is broken at its own hyphen: both halves are words here, and the whole is not.
    let own = hyphen && {
        let part = |l: &&Letter| l.c.is_alphabetic();
        let a: String = letters[..letters.len() - 1]
            .iter()
            .rev()
            .take_while(part)
            .map(|l| l.c)
            .collect();
        let a = a.chars().rev().collect::<String>().to_lowercase();
        let b: String = next.iter().take_while(part).map(|l| l.c).collect();
        let whole = format!("{a}{b}");
        !words.contains(&whole) && words.contains(&a) && words.contains(&b)
    };
    if last.c == '\u{ad}' || hyphen && !own {
        letters.pop();
    } else if !(is_cjk(last.c) && is_cjk(first.c) || last.c == '-') {
        let link = last.link.filter(|l| first.link == Some(*l));
        letters.push(Letter {
            c: ' ',
            link,
            ..last
        });
    }
    letters.extend(next);
}

fn paragraphs(column: &Column, page: (f32, f32), words: &FxHashSet<String>) -> Vec<Paragraph> {
    let lines = &column.lines;
    let mut out = Vec::new();
    // Between lines of the same size, the usual step.
    let steps = lines.windows(2).filter_map(|w| {
        let step = (w[1].base - w[0].base) / (w[0].size * 0.353);
        ((w[0].size - w[1].size).abs() < 0.5 && (0.8..2.6).contains(&step)).then_some(step)
    });
    let usual = middle(steps.collect()).max(1.0);
    let mut start = 0;
    while start < lines.len() {
        let mut end = start + 1;
        while end < lines.len() {
            let (a, b) = (&lines[end - 1], &lines[end]);
            let em = a.size * 0.353;
            let step = (b.base - a.base) / em;
            let (text, next) = (a.text(), b.text());
            let first_word = next.split_whitespace().next().unwrap_or("").chars().count();
            let each = (b.area[2] - b.area[0]) / b.letters.len().max(1) as f32;
            // The next word would have fitted, so the line was ended on purpose.
            let short = column.to - a.area[2] > (first_word as f32 + 1.5) * each + em * 0.3;
            let mut end_of = text.trim_end().chars().rev();
            let broken = matches!(end_of.next(), Some('-' | '\u{2010}' | '\u{ad}'))
                && end_of.next().is_some_and(char::is_alphabetic)
                && next.starts_with(char::is_lowercase);
            let short = short && !broken;
            let same = (a.size - b.size).abs() < a.size * 0.06;
            let indented = end - start > 1 && b.area[0] > a.area[0] + em * 0.8;
            let apart = !same
                || step > usual.min(1.9) * 1.25
                || step < 0.5
                || short
                || indented
                || bullet(&next).is_some()
                || numbered(&next)
                || text.contains('\t')
                || next.contains('\t')
                || all_bold(&a.letters) != all_bold(&b.letters);
            // A long title is broken where it reads well, and is centred.
            let centred = |p: &Piece| {
                let (l, r) = (p.area[0] - column.from, column.to - p.area[2]);
                l > em && (l - r).abs() < em
            };
            let title = same && step < 1.6 && a.size > 13.0 && centred(a) && centred(b);
            if apart && !title {
                break;
            }
            end += 1;
        }
        let part = &lines[start..end];
        let mut letters = Vec::new();
        for l in part {
            go_on(&mut letters, &l.letters, words);
        }
        letters.retain(|l| l.c != '\u{ad}');
        let em = part[0].size * 0.353;
        let (l, r) = (
            |p: &Piece| p.area[0] - column.from,
            |p: &Piece| column.to - p.area[2],
        );
        let all = |f: &dyn Fn(&Piece) -> bool| part.iter().all(f);
        let wide = column.to - column.from > page.0 * 0.3;
        let align = if wide && all(&|p| l(p) > em * 1.5 && (l(p) - r(p)).abs() < em) {
            Align::Middle
        } else if wide && all(&|p| r(p) < em * 0.5 && l(p) > (column.to - column.from) * 0.4) {
            Align::Right
        } else if part.len() > 2 && part[..part.len() - 1].iter().all(|p| r(p) < em * 0.15) {
            Align::Both
        } else {
            Align::Left
        };
        let last = &part[part.len() - 1];
        let open = r(last) < em * 4.0 && !last.text().trim_end().ends_with(['.', '!', '?', ':']);
        let inner = part.iter().map(l).fold(f32::MAX, f32::min);
        out.push(Paragraph {
            letters,
            size: part[0].size,
            align,
            indent: if matches!(align, Align::Left | Align::Both) {
                inner
            } else {
                0.0
            },
            open,
        });
        start = end;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The whole file
// ---------------------------------------------------------------------------------------------

/// Where the links to web pages are, page by page, and their addresses.
fn links(file: &Source) -> (Vec<Vec<(Area, u16)>>, Vec<String>) {
    let mut all: Vec<String> = Vec::new();
    let doc = &file.doc;
    let of_page = |id| -> Option<Vec<(Area, u16)>> {
        let place = Geometry::read(doc, id)?;
        let page = doc.get_dictionary(id).ok()?;
        let mut out = Vec::new();
        for note in list(doc, page, b"Annots") {
            let Ok(note) = doc.dereference(note).and_then(|o| o.1.as_dict()) else {
                continue;
            };
            let to = sub(doc, note, b"A").and_then(|a| a.get(b"URI").ok()?.as_str().ok());
            let Some(to) = to.map(|u| String::from_utf8_lossy(u).into_owned()) else {
                continue;
            };
            let web = to.starts_with("http://") || to.starts_with("https://");
            let to = to.replace(')', "%29").replace(char::is_whitespace, "%20");
            let rect: Vec<f32> = list(doc, note, b"Rect")
                .iter()
                .filter_map(|v| v.as_float().ok())
                .collect();
            let (&[a, b, c, d], true) = (&rect[..], web && all.len() < 60_000) else {
                continue;
            };
            let ((x0, y0), (x1, y1)) = (place.point_mm(a, b), place.point_mm(c, d));
            let area = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
            let number = all.iter().position(|u| *u == to).unwrap_or_else(|| {
                all.push(to);
                all.len() - 1
            });
            out.push((area, number as u16));
        }
        Some(out)
    };
    let pages = file.pages.iter().copied().map(of_page);
    let pages = pages.map(Option::unwrap_or_default).collect();
    (pages, all)
}

/// Takes out what stands on most pages at the same place: titles at the top and page numbers at the
/// bottom. Word repeats them by itself.
fn furniture(pages: &mut [Parts], setup: &mut PageSetup) {
    if pages.len() < 3 {
        return;
    }
    let key = |p: &Piece, h: f32| {
        let edge = p.base < h * 0.11 || p.base > h * 0.9;
        let text = p.text();
        let plain: String = text
            .chars()
            .map(|c| if c.is_ascii_digit() { '#' } else { c })
            .collect();
        let plain = plain.replace("##", "#").replace("##", "#");
        edge.then(|| (plain.trim().to_owned(), (p.base / 3.0).round() as i32))
    };
    // For each line that comes again: the page, its words and how far from the left it is.
    let mut seen: FxHashMap<_, Vec<(usize, String, f32)>> = FxHashMap::default();
    for (i, page) in pages.iter().enumerate() {
        for p in &page.pieces {
            // The last line of a paragraph is no footer, however often the page comes again.
            let top = p.base < page.size.1 / 2.0;
            let next = page.pieces.iter().any(|o| {
                let step = if top {
                    o.base - p.base
                } else {
                    p.base - o.base
                };
                let beside = o.area[0] < p.area[2] && o.area[2] > p.area[0];
                beside && step > 0.5 && step < p.size * 0.353 * 1.5
            });
            if let Some(k) = key(p, page.size.1).filter(|_| !next) {
                seen.entry(k)
                    .or_default()
                    .push((i, p.text().trim().to_owned(), p.area[0]));
            }
        }
    }
    // Left and right pages may differ.
    let least = (pages.len() * 2 / 5).max(3);
    seen.retain(|_, on| on.len() >= least);
    let h = pages[0].size.1;
    let mut found: Vec<_> = seen.iter().collect();
    found.sort_by(|(a, on), (b, other)| {
        let left = on[0].2.total_cmp(&other[0].2);
        a.1.cmp(&b.1).then(left).then_with(|| a.0.cmp(&b.0))
    });
    // At which height the header and the footer were found, and on which pages.
    let mut placed: [Option<(i32, FxHashSet<usize>)>; 2] = [None, None];
    for ((_, at), on) in found {
        let (page, text, _) = &on[on.len() - 1];
        // The number that goes up with the pages.
        let numbers = |s: &str| -> Vec<usize> {
            s.split(|c: char| !c.is_ascii_digit())
                .filter_map(|n| n.parse().ok())
                .collect()
        };
        let (first, last) = (numbers(&on[0].1), numbers(text));
        let counts = first
            .iter()
            .zip(&last)
            .position(|(a, b)| *b > *a && b - a == page - on[0].0);
        let line = match counts {
            Some(i) => text.replacen(&last[i].to_string(), "{page}", 1),
            None => text.clone(),
        };
        let low = usize::from((*at as f32) * 3.0 >= h / 2.0);
        let slot = [&mut setup.header, &mut setup.footer].into_iter().nth(low);
        let Some(slot) = slot else { continue };
        if slot.is_empty() {
            *slot = line;
            placed[low] = Some((*at, on.iter().map(|o| o.0).collect()));
        } else if let Some((y, pages)) = &placed[low]
            && y == at
            && on.iter().any(|o| pages.contains(&o.0))
        {
            // A second part of the same line, such as a name beside the page number. Left and
            // right pages that differ share no page.
            slot.push_str("    ");
            slot.push_str(&line);
        }
    }
    for page in pages {
        let h = page.size.1;
        let stays = |p: &Piece| key(p, h).is_none_or(|k| !seen.contains_key(&k));
        if page.pieces.iter().any(stays) {
            page.pieces.retain(stays);
        }
    }
}

fn setup_of(pages: &[Parts]) -> PageSetup {
    let mut setup = PageSetup::default();
    let Some(first) = pages.first() else {
        return setup;
    };
    let (w, h) = first.size;
    setup.landscape = w > h;
    let (short, long) = (w.min(h), w.max(h));
    const SIZES: [(f32, f32); 4] = [
        (210.0, 297.0),
        (215.9, 279.4),
        (148.0, 210.0),
        (215.9, 355.6),
    ];
    let off = |s: &(f32, f32)| (s.0 - short).abs() + (s.1 - long).abs();
    let nearest = (0..4).min_by(|a, b| off(&SIZES[*a]).total_cmp(&off(&SIZES[*b])));
    setup.size = nearest.unwrap_or(0) as u8;
    let text = pages.iter().flat_map(|p| p.pieces.iter().map(|x| x.area));
    let mut ends = [f32::MAX, f32::MAX, 0.0f32];
    for a in text {
        ends = [ends[0].min(a[0]), ends[1].min(a[1]), ends[2].max(a[2])];
    }
    if ends[2] > ends[0] {
        let side = |v: f32| v.clamp(12.0, 45.0);
        setup.margins_mm = [side(ends[1]), side(w - ends[2]), 20.0, side(ends[0])];
    }
    setup
}

fn read_all<'a>(
    all: &'a [Page<'a>],
    links: &[Vec<(Area, u16)>],
    progress: &Progress,
) -> Result<Vec<Parts>, String> {
    let one = |shared: &mut Shared<'a>, i: usize| {
        progress.go_on()?;
        let parts = read(&all[i], links.get(i).map_or(&[], Vec::as_slice), shared);
        progress.done.fetch_add(1, Ordering::Relaxed);
        Ok(parts)
    };
    let pages = (0..all.len()).into_par_iter();
    pages.map_init(Shared::default, one).collect()
}

fn content(file: &Source, pdf: &Pdf, progress: &Progress) -> Result<Content, String> {
    let (places, links) = links(file);
    let count = pdf.pages().len();
    progress.total.store(count, Ordering::Relaxed);
    let mut pages = read_all(pdf.pages(), &places, progress)?;
    let mut setup = setup_of(&pages);
    furniture(&mut pages, &mut setup);
    if !setup.header.is_empty() {
        setup.margins_mm[0] = setup.margins_mm[0].max(22.0);
    }

    // Halves of a broken word do not count as words.
    let mut words = FxHashSet::default();
    for p in pages.iter().flat_map(|p| &p.pieces) {
        let text = p.text().to_lowercase();
        let all: Vec<&str> = text
            .split(|c: char| !c.is_alphabetic() && c != '-')
            .collect();
        let inner = all.get(1..all.len() - 1).unwrap_or_default();
        let whole = inner.iter().filter(|w| w.len() > 1 && !w.contains('-'));
        words.extend(whole.map(|w| (*w).to_owned()));
    }
    let mut sizes: FxHashMap<u32, usize> = FxHashMap::default();
    for p in pages.iter().flat_map(|p| &p.pieces) {
        *sizes.entry((p.size * 2.0).round() as u32).or_default() += p.letters.len();
    }
    let body = sizes.iter().max_by_key(|(s, n)| (**n, **s));
    let body = body.map_or(11.0, |(s, _)| *s as f32 / 2.0);
    let (serifs, letters) = pages
        .iter()
        .fold((0, 0), |n, p| (n.0 + p.serifs.0, n.1 + p.serifs.1));

    struct Look {
        size: (f32, f32),
        low: f32,
        left: f32,
    }
    let mut looks = Vec::with_capacity(count);
    let mut sheets = Vec::with_capacity(count);
    for parts in pages {
        let text = || parts.pieces.iter().map(|p| p.area);
        let low = text().chain(parts.tables.iter().map(|t| t.area));
        let low = low.chain(parts.pictures.iter().copied());
        looks.push(Look {
            size: parts.size,
            low: low.map(|a| a[3]).fold(0.0, f32::max),
            left: text().map(|a| a[0]).fold(f32::MAX, f32::min),
        });
        sheets.push(Sheet {
            high: parts.size.1,
            items: items(parts),
        });
    }
    over_the_page(&mut sheets);

    let mut blocks: Vec<Block> = Vec::new();
    for (n, (sheet, look)) in sheets.into_iter().zip(looks).enumerate() {
        let Look { size, low, left } = look;
        let mut first = true;
        for item in sheet.items {
            match item {
                Item::Text(column) => {
                    for mut p in paragraphs(&column, size, &words) {
                        if p.letters.iter().all(|l| l.c.is_whitespace()) {
                            continue;
                        }
                        p.indent += (column.from - left).max(0.0);
                        if column.to - column.from < size.0 * 0.45 {
                            // The columns of a page become one.
                            p.indent -= (column.from - left).max(0.0);
                        }
                        let goes_on = p.letters[0].c.is_lowercase();
                        if let Some(Block::Text(last, 0)) = blocks.last_mut()
                            && last.open
                            && goes_on
                            && (last.size - p.size).abs() < 0.6
                        {
                            go_on(&mut last.letters, &p.letters, &words);
                            last.open = p.open;
                        } else {
                            blocks.push(Block::Text(p, 0));
                        }
                        first = false;
                    }
                }
                Item::Table(t) => {
                    blocks.push(Block::Table(t));
                    first = false;
                }
                Item::Picture(area) => {
                    blocks.push(Block::Picture(n, area));
                    first = false;
                }
            }
        }
        // Whoever left much of a page empty wanted a new one.
        if n + 1 < count && !first && low < size.1 * 0.7 {
            blocks.push(Block::NewPage);
        }
    }
    while matches!(blocks.last(), Some(Block::NewPage)) {
        blocks.pop();
    }
    headings(&mut blocks, body);
    Ok(Content {
        blocks,
        links,
        body,
        serif: serifs * 2 > letters,
        setup,
    })
}

/// Short text that is larger than the rest is a heading; so is a bold line of its own.
fn headings(blocks: &mut [Block], body: f32) {
    let text = |p: &Paragraph| p.letters.iter().map(|l| l.c).collect::<String>();
    let short = |p: &Paragraph| {
        let t = text(p);
        let words = t.split_whitespace().count();
        p.letters.len() < 200
            && (1..25).contains(&words)
            && !t.contains('\t')
            && bullet(&t).is_none()
            && t.chars().any(char::is_alphabetic)
    };
    let step = |p: &Paragraph| (p.size * 2.0).round() as u32;
    let large = |p: &Paragraph| p.size > body * 1.12 && p.size > body + 0.9 && short(p);
    let mut sizes: Vec<u32> = Vec::new();
    for b in blocks.iter() {
        if let Block::Text(p, _) = b
            && large(p)
        {
            sizes.push(step(p));
        }
    }
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    // Sizes that differ by a hair are the same kind of heading.
    sizes.dedup_by(|b, a| *a - *b <= 1);
    for b in blocks {
        let Block::Text(p, level) = b else { continue };
        if large(p) {
            let at = sizes.iter().position(|s| *s <= step(p) + 1).unwrap_or(2);
            *level = at.min(2) as u8 + 1;
        } else if (p.size - body).abs() < 1.5
            && p.letters.len() < 90
            && short(p)
            && all_bold(&p.letters)
            && !text(p).trim_end().ends_with(['.', ',', ':', ';'])
        {
            *level = (sizes.len().min(2) + 1) as u8;
        }
    }
}

/// The text with links as `[words](address)`, and a look for every character.
fn linked(letters: &[Letter], links: &[String]) -> (String, Vec<CharStyle>) {
    let (mut text, mut looks) = (String::new(), Vec::new());
    let mut add = |s: &str, look: CharStyle| {
        text.push_str(s);
        looks.extend(std::iter::repeat_n(look, s.chars().count()));
    };
    let mut buffer = [0; 4];
    for run in letters.chunk_by(|a, b| a.link == b.link) {
        let words: String = run.iter().map(|l| l.c).collect();
        let to = run[0].link.and_then(|l| links.get(usize::from(l)));
        match to.filter(|_| !words.contains([']', '\t']) && !words.trim().is_empty()) {
            Some(to) => add(&format!("[{words}]({to})"), CharStyle::default()),
            None => run
                .iter()
                .for_each(|l| add(l.c.encode_utf8(&mut buffer), l.style)),
        }
    }
    (text, looks)
}

/// A PDF as the text editor holds a document.
pub struct TextDocument {
    pub title: String,
    /// The whole text in one, and the look of each of its characters.
    pub text: String,
    pub looks: Vec<CharStyle>,
    pub meta: FlowMeta,
    pub setup: PageSetup,
    /// Paragraphs, tables and pictures, as they are edited.
    pub data: WordDocumentData,
    pub assets: NotebookAssets,
    /// The pages are pictures only: there is no text to edit until they have been read.
    pub scan: bool,
}

impl TextDocument {
    /// As a new text document of the app.
    pub fn into_notebook(self, folder: Option<uuid::Uuid>) -> (Notebook, NotebookAssets) {
        let mut nb = Notebook::new_text_document(self.title, folder);
        nb.flow_text = self.text;
        nb.flow_attrs = encode_runs(&self.looks);
        nb.flow_meta = self.meta;
        nb.page_setup = self.setup;
        nb.word_data = self.data;
        (nb, self.assets)
    }
}

/// The PDF as a text that can be edited.
pub fn to_document(file: &Source, progress: &Progress) -> Result<TextDocument, String> {
    let bytes = Arc::new(save(&mut file.copy())?);
    let pdf = Pdf::new(bytes).map_err(|_| "The PDF cannot be read")?;
    let content = content(file, &pdf, progress)?;
    if content.blocks.is_empty() {
        return Err("There is nothing in this PDF that Word could show".into());
    }
    let written = |b: &Block| matches!(b, Block::Text(..) | Block::Table(_));
    let scan = !content.blocks.iter().any(written);
    let mut pictures = pictures(&pdf, &content.blocks, progress)?.into_iter();
    let mut assets = NotebookAssets::default();
    let mut blocks = Vec::with_capacity(content.blocks.len());
    let [_, right, _, left] = content.setup.margins_mm;
    let mut id = 0;
    for block in &content.blocks {
        id += 1;
        progress.go_on()?;
        blocks.push(match block {
            Block::NewPage => DocBlock::PageBreak { id },
            Block::Text(p, level) => word_paragraph(id, p, *level, &content),
            Block::Table(t) => {
                let widest = t.widths.iter().copied().fold(1.0, f32::max);
                DocBlock::Table(DocTable {
                    id,
                    caption: String::new(),
                    style: DocTableStyle::Grid,
                    header_row: true,
                    banded_rows: false,
                    rows: t.rows.clone(),
                    col_spans: t.across.clone(),
                    row_spans: t.down.clone(),
                    col_weights: t.widths.iter().map(|w| w / widest).collect(),
                    looks: Vec::new(),
                })
            }
            Block::Picture(n, area) => {
                let wide = pdf.pages()[*n].render_dimensions().0 * 25.4 / 72.0;
                let key = format!("picture{id}.jpg");
                let picture = pictures.next().ok_or("A page is missing")?;
                assets.files.insert(key.clone(), picture);
                let room = (wide - left - right).max(60.0);
                DocBlock::Image {
                    id,
                    asset_key: key,
                    width_pct: ((area[2] - area[0]) / room).clamp(0.05, 1.0),
                    align: 1,
                    wrap: ImageWrap::Inline,
                    side_note: String::new(),
                    caption: String::new(),
                }
            }
        });
    }
    let data = WordDocumentData {
        blocks,
        next_id: id + 1,
        ..Default::default()
    };
    let (text, looks) = data.flatten_blocks_with_attrs();
    let meta = FlowMeta {
        default_font: if content.serif { 4 } else { 2 },
        default_size_pt: content.body.round().clamp(6.0, 40.0) as u8,
        ..Default::default()
    };
    Ok(TextDocument {
        title: file.name.trim_end_matches(".pdf").to_owned(),
        text,
        looks,
        meta,
        setup: content.setup,
        data,
        assets,
        scan,
    })
}

/// The pictures as JPEG files, in the order of their blocks. Each page is drawn once, several at a
/// time.
fn pictures(pdf: &Pdf, blocks: &[Block], progress: &Progress) -> Result<Vec<Vec<u8>>, String> {
    const WIDTH: u32 = 1900;
    let wanted: Vec<(usize, Area)> = blocks
        .iter()
        .filter_map(|b| match b {
            Block::Picture(n, area) => Some((*n, *area)),
            _ => None,
        })
        .collect();
    let pages: Vec<&[(usize, Area)]> = wanted.chunk_by(|a, b| a.0 == b.0).collect();
    let cut = |on: &&[(usize, Area)]| -> Result<Vec<Vec<u8>>, String> {
        progress.go_on()?;
        let n = on[0].0;
        let page = pdf.pages().get(n).ok_or("A page is missing")?;
        let drawn = render_open_page(page, n, WIDTH)?;
        let wide = page.render_dimensions().0 * 25.4 / 72.0;
        on.iter().map(|a| cut_out(&drawn, a.1, wide)).collect()
    };
    let cut: Result<Vec<_>, String> = pages.par_iter().map(cut).collect();
    Ok(cut?.into_iter().flatten().collect())
}

/// The PDF as a Word document.
pub fn to_word(file: &Source, progress: &Progress) -> Result<Vec<u8>, String> {
    let d = to_document(file, progress)?;
    to_docx_full(
        &d.title, &d.text, &d.looks, &d.meta, &d.setup, &d.data, &d.assets,
    )
}

fn word_paragraph(id: u32, p: &Paragraph, level: u8, content: &Content) -> DocBlock {
    let (mut text, mut looks) = linked(&p.letters, &content.links);
    let mut props = ParaProps {
        align: match p.align {
            Align::Left => None,
            Align::Middle => Some(1),
            Align::Right => Some(2),
            Align::Both => Some(3),
        },
        heading_level: level,
        ..Default::default()
    };
    if level > 0 {
        // The heading brings its own look; only a colour of the original stays.
        let own = ParaStyle::Heading(level).signature();
        for l in &mut looks {
            let color = if l.color == 0 { own.color } else { l.color };
            *l = CharStyle { color, ..own };
        }
    } else {
        let halves = (p.size * 2.0).round().clamp(8.0, 400.0);
        if (halves / 2.0 - content.body.round()).abs() >= 0.5 {
            looks
                .iter_mut()
                .for_each(|l| l.set_half_points(halves as u16));
        }
        if p.indent > 4.0 {
            props.indent_left_mm = p.indent.min(60.0);
        }
    }
    if let Some(rest) = bullet(&text) {
        text = format!("• {rest}");
        looks = Vec::new();
        props.indent_left_mm = if p.indent > 12.0 { 10.0 } else { 0.0 };
    } else if text.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
        // Word would count by itself, and maybe differently.
        text = text.replacen(". ", ".\u{a0}", 1);
    }
    DocBlock::Paragraph {
        id,
        runs: encode_runs(&looks),
        text,
        props,
    }
}

fn cut_out(page: &image::RgbImage, area: Area, wide: f32) -> Result<Vec<u8>, String> {
    let scale = page.width() as f32 / wide.max(1.0);
    let at = |v: f32, most: u32| ((v * scale).round().max(0.0) as u32).min(most);
    let (x0, y0) = (
        at(area[0], page.width() - 1),
        at(area[1], page.height() - 1),
    );
    let (x1, y1) = (at(area[2], page.width()), at(area[3], page.height()));
    let part = image::imageops::crop_imm(
        page,
        x0,
        y0,
        (x1.saturating_sub(x0)).max(1),
        (y1.saturating_sub(y0)).max(1),
    )
    .to_image();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
        .write_image(
            part.as_raw(),
            part.width(),
            part.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// The PDF as Markdown, with a table wherever it has one. Pictures are left out.
pub fn to_markdown(
    bytes: Vec<u8>,
    table: impl Fn(&[Vec<String>]) -> String,
) -> Result<String, String> {
    let file = Source::open("The PDF", bytes)?;
    let pdf = Pdf::new(Arc::new(save(&mut file.copy())?)).map_err(|_| "The PDF cannot be read")?;
    let content = content(&file, &pdf, &Progress::default())?;
    let mut out = String::new();
    for block in &content.blocks {
        match block {
            Block::NewPage | Block::Picture(..) => continue,
            Block::Table(t) => out.push_str(&table(&t.rows)),
            Block::Text(p, level) => {
                let (text, looks) = linked(&p.letters, &content.links);
                let text = text.replace('\t', "    ");
                let text = text.trim();
                if let Some(rest) = bullet(text) {
                    out.push_str("- ");
                    out.push_str(rest);
                } else if *level > 0 {
                    out.push_str(&"#".repeat(usize::from(*level)));
                    out.push(' ');
                    out.push_str(text);
                } else if looks.iter().any(|l| l.flags & (BOLD | ITALIC) != 0) {
                    out.push_str(marked(&p.letters, &content.links).trim());
                } else {
                    out.push_str(text);
                }
                out.push('\n');
            }
        }
        out.push('\n');
    }
    Ok(out)
}

/// Bold and slanted words between stars.
fn marked(letters: &[Letter], links: &[String]) -> String {
    let flags = |l: &Letter| l.style.flags & (BOLD | ITALIC);
    let mut out = String::new();
    for run in letters.chunk_by(|a, b| flags(a) == flags(b)) {
        let words = linked(run, links).0.replace('\t', "    ");
        let stars = match flags(&run[0]) {
            f if f == BOLD => "**",
            f if f == ITALIC => "*",
            0 => "",
            _ => "***",
        };
        // Stars must touch their words.
        let core = words.trim();
        if core.is_empty() || stars.is_empty() {
            out.push_str(&words);
            continue;
        }
        let start = words.len() - words.trim_start().len();
        out.push_str(&words[..start]);
        out.push_str(&format!("{stars}{core}{stars}"));
        out.push_str(&words[start + core.len()..]);
    }
    out
}

#[cfg(test)]
#[path = "pdf_to_word/made.rs"]
mod made;

#[cfg(test)]
#[path = "pdf_to_word/tests.rs"]
mod tests;
