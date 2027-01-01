//! Paragraphs: letters to words, words to lines, lines to pages.

use std::rc::Rc;

use super::*;
use crate::engine::richtext::{
    CAPS, DOUBLE_STRIKE, HIDDEN, SMALL_CAP, SMALL_CAPS, SUB, SUPER, line_prefix, small_cap,
};

/// A piece that is not taken apart: letters of one style, a space or a tab.
#[derive(Clone)]
pub(super) enum Bit {
    Letters {
        set: Rc<[Set]>,
        ink: usize,
        /// A line may end after it.
        ends: bool,
    },
    Space {
        set: Rc<[Set]>,
        ink: usize,
    },
    Tab {
        ink: usize,
    },
    /// A new line in the same paragraph.
    Break,
    /// The place where a footnote is mentioned.
    Note(String),
}

/// Letters of one style beside each other.
pub(super) struct Run {
    pub x: f32,
    pub width: f32,
    pub ink: usize,
    pub set: Vec<Set>,
}

#[derive(Default)]
pub(super) struct Line {
    pub runs: Vec<Run>,
    pub height: f32,
    /// From its top to the line the letters stand on.
    pub base: f32,
    notes: Vec<String>,
}

/// How the lines of a paragraph lie.
#[derive(Clone, Copy)]
pub(super) struct Shape<'a> {
    pub width: f32,
    /// Where the first line begins, and the others.
    pub first: f32,
    pub rest: f32,
    /// 0 left, 1 middle, 2 right, 3 justified.
    pub align: u8,
    pub tabs: &'a [TabStop],
    /// Height of a line for text of size 1. 0 for what the font wants.
    pub spacing: f32,
}

fn ideograph(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

/// The address a word stands for.
fn address(word: &str) -> Option<&str> {
    let word = word
        .trim_start_matches(['(', '<', '"', '\u{201c}'])
        .trim_end_matches(['.', ',', ';', ':', ')', '>', '"', '!', '?', '\u{201d}']);
    let real = ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| word.strip_prefix(p).is_some_and(|rest| rest.len() > 3));
    real.then_some(word)
}

struct Laying<'a> {
    shape: Shape<'a>,
    lines: Vec<Line>,
    line: Vec<(f32, Bit)>,
    x: f32,
}

impl Writer<'_> {
    /// Letters with one style each as pieces that lines are made of.
    pub(super) fn bits(&mut self, text: &[(char, usize)]) -> Vec<Bit> {
        let mut out: Vec<Bit> = Vec::new();
        for word in text.chunk_by(|a, b| a.0.is_whitespace() == b.0.is_whitespace()) {
            if word[0].0.is_whitespace() {
                for run in word.chunk_by(|a, b| a == b) {
                    let (c, ink) = run[0];
                    match c {
                        '\t' => out.extend(run.iter().map(|_| Bit::Tab { ink })),
                        '\n' | '\u{b}' | '\u{2028}' => out.extend(run.iter().map(|_| Bit::Break)),
                        _ => {
                            let set = self.letters.set(" ", self.inks[ink].look);
                            let fixed = matches!(c, '\u{a0}' | '\u{202f}');
                            out.extend(run.iter().map(|_| {
                                let set = Rc::clone(&set);
                                if fixed {
                                    Bit::Letters {
                                        set,
                                        ink,
                                        ends: false,
                                    }
                                } else {
                                    Bit::Space { set, ink }
                                }
                            }));
                        }
                    }
                }
                continue;
            }
            let whole: String = word.iter().map(|w| w.0).collect();
            let link: Option<Rc<str>> = address(&whole).map(Into::into);
            let mut from = 0;
            for i in 0..word.len() {
                let (c, ink) = word[i];
                let next = word.get(i + 1);
                let ends = next.is_some_and(|n| {
                    i > 0 && matches!(c, '-' | '\u{2013}' | '\u{2014}') && n.0.is_alphanumeric()
                        || link.is_some() && c == '/'
                        || ideograph(c)
                            && !matches!(n.0, '\u{3001}' | '\u{3002}' | '\u{ff0c}' | '\u{ff0e}')
                        || ideograph(n.0)
                });
                if !ends && next.is_some_and(|n| n.1 == ink) {
                    continue;
                }
                let part: String = word[from..=i].iter().map(|w| w.0).collect();
                from = i + 1;
                let ink = match &link {
                    Some(to) => {
                        let linked = Ink {
                            link: Some(Rc::clone(to)),
                            ..self.inks[ink].clone()
                        };
                        self.ink(linked)
                    }
                    None => ink,
                };
                let set = self.letters.set(&part, self.inks[ink].look);
                out.push(Bit::Letters { set, ink, ends });
            }
        }
        out
    }

    fn wide(&self, bit: &Bit) -> f32 {
        match bit {
            Bit::Letters { set, ink, .. } | Bit::Space { set, ink } => {
                let ink = &self.inks[*ink];
                Letters::width(set, ink.size, ink.spacing)
            }
            _ => 0.0,
        }
    }

    /// Breaks pieces into lines. `usual` is the style of an empty line.
    pub(super) fn lines(&mut self, bits: &[Bit], shape: Shape<'_>, usual: usize) -> Vec<Line> {
        let mut l = Laying {
            shape,
            lines: Vec::new(),
            line: Vec::new(),
            x: shape.first,
        };
        let mut i = 0;
        while i < bits.len() {
            match &bits[i] {
                Bit::Break => {
                    self.end_line(&mut l, false, usual);
                    i += 1;
                }
                Bit::Tab { ink } => {
                    self.tab(&mut l, &bits[i + 1..], *ink);
                    i += 1;
                }
                Bit::Space { .. } => {
                    let w = self.wide(&bits[i]);
                    l.line.push((l.x, bits[i].clone()));
                    l.x += w;
                    i += 1;
                }
                Bit::Letters { .. } | Bit::Note(_) => {
                    // Everything up to the next place where a line may end belongs together.
                    let mut end = i;
                    let mut wide = 0.0;
                    while let Some(bit @ (Bit::Letters { .. } | Bit::Note(_))) = bits.get(end) {
                        wide += self.wide(bit);
                        end += 1;
                        if matches!(bit, Bit::Letters { ends: true, .. }) {
                            break;
                        }
                    }
                    let start = if l.lines.is_empty() {
                        shape.first
                    } else {
                        shape.rest
                    };
                    if l.x + wide > shape.width + 0.05 && l.x > start + 0.05 {
                        self.end_line(&mut l, true, usual);
                    }
                    for bit in &bits[i..end] {
                        self.put(&mut l, bit, usual);
                    }
                    i = end;
                }
            }
        }
        self.end_line(&mut l, false, usual);
        l.lines
    }

    fn put(&mut self, l: &mut Laying<'_>, bit: &Bit, usual: usize) {
        let wide = self.wide(bit);
        if let Bit::Letters { set, ink, ends } = bit
            && l.x + wide > l.shape.width + 0.05
        {
            // A word longer than the line is cut where the line ends.
            let i = &self.inks[*ink];
            let (size, spacing) = (i.size, i.spacing);
            let mut from = 0;
            let mut x = l.x;
            for (n, g) in set.iter().enumerate() {
                let w = g.advance * size + spacing;
                if x + w > l.shape.width + 0.05 && n > from {
                    let part = Bit::Letters {
                        set: set[from..n].into(),
                        ink: *ink,
                        ends: *ends,
                    };
                    l.line.push((l.x, part));
                    self.end_line(l, false, usual);
                    x = l.x;
                    from = n;
                }
                x += w;
            }
            let part = Bit::Letters {
                set: set[from..].into(),
                ink: *ink,
                ends: *ends,
            };
            l.line.push((l.x, part));
            l.x = x;
            return;
        }
        l.line.push((l.x, bit.clone()));
        l.x += wide;
    }

    fn tab(&mut self, l: &mut Laying<'_>, after: &[Bit], ink: usize) {
        let usual = TabStop {
            // Every half inch, as Word does.
            pos_mm: (((l.x / 36.0).floor() + 1.0) * 36.0) / MM,
            align: 0,
            leader: TabLeader::None,
        };
        let stops = l.shape.tabs.iter().filter(|t| t.pos_mm * MM > l.x + 0.5);
        let stop = stops
            .min_by(|a, b| a.pos_mm.total_cmp(&b.pos_mm))
            .copied()
            .unwrap_or(usual);
        let follows: f32 = after
            .iter()
            .take_while(|b| !matches!(b, Bit::Tab { .. } | Bit::Break))
            .map(|b| self.wide(b))
            .sum();
        let at = (stop.pos_mm * MM).min(l.shape.width);
        let to = match stop.align {
            0 => at,
            1 => at - follows / 2.0,
            _ => at - follows,
        };
        let to = to.max(l.x);
        let dot = match stop.leader {
            TabLeader::None => "",
            TabLeader::Dots => ".",
            TabLeader::Dashes => "-",
            TabLeader::Underscore => "_",
        };
        // Kept as a tab: spaces before it do not grow when the line is justified.
        l.line.push((l.x, Bit::Tab { ink }));
        if !dot.is_empty() {
            let set = self.letters.set(dot, self.inks[ink].look);
            let one = Letters::width(&set, self.inks[ink].size, self.inks[ink].spacing);
            let fits = ((to - l.x - 4.0) / one.max(0.1)).floor().max(0.0) as usize;
            let many: Vec<Set> = set.iter().copied().cycle().take(set.len() * fits).collect();
            let from = to - 2.0 - fits as f32 * one;
            let set = many.into();
            l.line.push((
                from,
                Bit::Letters {
                    set,
                    ink,
                    ends: false,
                },
            ));
        }
        l.x = to;
    }

    /// Lays the pieces of a line in their place. `full` if the text goes on because it was full.
    fn end_line(&mut self, l: &mut Laying<'_>, full: bool, usual: usize) {
        let mut bits = std::mem::take(&mut l.line);
        while matches!(bits.last(), Some((_, Bit::Space { .. }))) {
            bits.pop();
        }
        let start = if l.lines.is_empty() {
            l.shape.first
        } else {
            l.shape.rest
        };
        let end = bits.last().map_or(start, |(x, b)| x + self.wide(b));
        let free = (l.shape.width - end).max(0.0);
        let shift = match l.shape.align {
            1 => free / 2.0,
            2 => free,
            _ => 0.0,
        };
        let after_tab = bits
            .iter()
            .rposition(|(_, b)| matches!(b, Bit::Tab { .. }))
            .map_or(0, |i| i + 1);
        let gaps = bits[after_tab..]
            .iter()
            .filter(|(_, b)| matches!(b, Bit::Space { .. }))
            .count();
        let grow = if full && l.shape.align == 3 && gaps > 0 {
            free / gaps as f32
        } else {
            0.0
        };
        let mut line = Line::default();
        let mut grown = 0.0;
        // Above and below the line the letters stand on.
        let mut room = (0.0f32, 0.0f32);
        let tall = |w: &mut Self, ink: usize, room: &mut (f32, f32)| {
            let ink = &w.inks[ink];
            let (size, rise, look) = (ink.size, ink.rise, ink.look);
            let (up, down) = w.letters.height(look);
            // Exponents do not push lines apart.
            if rise == 0.0 {
                let own = (up + down) * size;
                let wanted = if l.shape.spacing > 0.0 {
                    l.shape.spacing * size
                } else {
                    own
                };
                let edge = (wanted - own) / 2.0;
                room.0 = room.0.max(up * size + edge);
                room.1 = room.1.max(down * size + edge);
            }
        };
        for (i, (x, bit)) in bits.iter().enumerate() {
            let (set, ink) = match bit {
                Bit::Letters { set, ink, .. } | Bit::Space { set, ink } => (set, *ink),
                Bit::Note(id) => {
                    line.notes.push(id.clone());
                    continue;
                }
                _ => continue,
            };
            if set.is_empty() {
                continue;
            }
            tall(self, ink, &mut room);
            let x = x + shift + grown;
            let mut width = self.wide(bit);
            let mut set = set.to_vec();
            if matches!(bit, Bit::Space { .. }) && i >= after_tab && grow > 0.0 {
                if let Some(last) = set.last_mut() {
                    last.advance += grow / self.inks[ink].size;
                }
                width += grow;
                grown += grow;
            }
            match line.runs.last_mut() {
                Some(r) if r.ink == ink && (r.x + r.width - x).abs() < 0.05 => {
                    r.set.extend(set);
                    r.width += width;
                }
                _ => line.runs.push(Run { x, width, ink, set }),
            }
        }
        if room.0 + room.1 <= 0.0 {
            tall(self, usual, &mut room);
        }
        line.height = room.0 + room.1;
        line.base = room.0;
        l.lines.push(line);
        l.x = l.shape.rest;
    }

    /// The styles of a paragraph's letters as they are drawn, without marks like `# `.
    fn letters_of(
        &mut self,
        text: &str,
        runs: &AttrRuns,
        level: u8,
    ) -> (Vec<(char, usize)>, usize) {
        let size = self.size_of(level);
        let heading = (1..=4).contains(&level);
        let all = decode_runs(runs, char_len(text));
        let skip = if heading {
            let mark = text.trim_start().trim_start_matches('#');
            let marked = mark.len() < text.trim_start().len() && mark.starts_with(' ');
            let rest = if marked { mark.trim_start() } else { text };
            char_len(text) - char_len(rest)
        } else {
            0
        };
        let theme = self.words.theme;
        let mut plain = self.plain(size, heading, false, [26, 26, 30]);
        if heading {
            plain.color = theme.colors().0;
        }
        let usual = self.ink(plain.clone());
        let mut kept: Option<(CharStyle, bool, usize)> = None;
        let mut out = Vec::with_capacity(all.len());
        for (c, st) in text.chars().zip(all).skip(skip) {
            if st.fx & HIDDEN != 0 {
                continue;
            }
            let c = if st.fx & CAPS != 0 {
                small_cap(c).unwrap_or(c)
            } else {
                c
            };
            let cap = st.has(SMALL_CAPS).then(|| small_cap(c)).flatten();
            let ink = match kept {
                Some((same, small, ink)) if same == st && small == cap.is_some() => ink,
                _ => {
                    let script = st.has(SUPER) || st.has(SUB);
                    let full = st.points().unwrap_or(size);
                    let ink = Ink {
                        look: Look {
                            font: if st.font == 0 {
                                plain.look.font
                            } else {
                                st.font
                            },
                            bold: heading || st.has(BOLD),
                            italic: st.has(ITALIC),
                        },
                        size: full
                            * if script { 0.68 } else { 1.0 }
                            * if cap.is_some() { SMALL_CAP } else { 1.0 },
                        color: if st.color == 0 {
                            plain.color
                        } else {
                            u32_rgb(theme.tint(st.color))
                        },
                        bg: st.bg,
                        underline: st.has(UNDERLINE),
                        strike: st.has(STRIKE),
                        line: st.line_below().unwrap_or(0) as u8,
                        twice: st.fx & DOUBLE_STRIKE != 0,
                        rise: if st.has(SUPER) {
                            full * 0.34
                        } else if st.has(SUB) {
                            full * -0.14
                        } else {
                            0.0
                        },
                        spacing: f32::from(st.spacing) / 10.0,
                        link: None,
                    };
                    let ink = self.ink(ink);
                    kept = Some((st, cap.is_some(), ink));
                    ink
                }
            };
            out.push((cap.unwrap_or(c), ink));
        }
        (out, usual)
    }

    pub(super) fn size_of(&self, level: u8) -> f32 {
        f32::from(self.meta.default_size_pt.clamp(6, 72))
            + match level {
                1 => 7.0,
                2 => 4.0,
                3 => 2.0,
                4 => 12.0,
                _ => 0.0,
            }
    }

    pub(super) fn spacing(&self, own: Option<f32>) -> f32 {
        // As on the screen: what the font wants, or a multiple of the size.
        let s = own.unwrap_or(self.meta.line_spacing);
        if (s - 1.0).abs() < 0.08 {
            0.0
        } else {
            1.12 * s
        }
    }

    /// Mentions of footnotes become small raised numbers.
    fn with_notes(&mut self, text: &[(char, usize)]) -> Vec<Bit> {
        let mut out = Vec::new();
        let mut from = 0;
        let mut i = 0;
        while !self.notes.is_empty() && i + 2 < text.len() {
            if text[i].0 == '[' && text[i + 1].0 == '^' {
                let id = text[i + 2..].iter().take(24).take_while(|c| c.0 != ']');
                let id: String = id.map(|c| c.0).collect();
                let end = i + 2 + char_len(&id);
                if self.notes.contains_key(id.trim()) && text.get(end).is_some_and(|c| c.0 == ']') {
                    out.extend(self.bits(&text[from..i]));
                    let ink = self.inks[text[i].1].clone();
                    let ink = self.ink(Ink {
                        rise: ink.size * 0.34,
                        size: ink.size * 0.68,
                        ..ink
                    });
                    let set = self.letters.set(id.trim(), self.inks[ink].look);
                    out.push(Bit::Letters {
                        set,
                        ink,
                        ends: false,
                    });
                    out.push(Bit::Note(id.trim().to_owned()));
                    from = end + 1;
                    i = from;
                    continue;
                }
            }
            i += 1;
        }
        out.extend(self.bits(&text[from..]));
        out
    }

    /// Lines of a paragraph for a column this wide, before it is put on a page.
    fn lay(
        &mut self,
        text: &str,
        runs: &AttrRuns,
        props: &ParaProps,
        level: u8,
        width: f32,
    ) -> Vec<Line> {
        let (letters, usual) = self.letters_of(text, runs, level);
        let bits = self.with_notes(&letters);
        let first = props.first_line_mm.clamp(-50.0, 100.0) * MM;
        // The lines of a point in a list begin below its text, not below its bullet.
        let hang = match line_prefix(text) {
            Some((_, n)) if level == 0 && !text.contains('\t') => {
                let marks = letters.len().min(n);
                let marks = self.bits(&letters[..marks]);
                marks.iter().map(|b| self.wide(b)).sum()
            }
            _ => 0.0,
        };
        let shape = Shape {
            width,
            first: first.max(0.0),
            rest: (-first).max(0.0) + hang,
            align: props.align.unwrap_or(self.meta.align),
            tabs: &props.tab_stops,
            spacing: self.spacing(props.line_spacing),
        };
        self.lines(&bits, shape, usual)
    }

    /// Footnotes that a line mentions and that are not on the page yet.
    fn new_notes(&mut self, line: &Line) -> Vec<(String, Vec<Line>)> {
        let mut out: Vec<(String, Vec<Line>)> = Vec::new();
        for id in &line.notes {
            let here = self
                .sheets
                .last()
                .is_some_and(|s| s.notes.iter().any(|n| n.0 == *id));
            if here || out.iter().any(|n| n.0 == *id) {
                continue;
            }
            let Some(text) = self.notes.get(id).cloned() else {
                continue;
            };
            let number = self.plain(NOTE_PT * 0.75, false, false, [64, 64, 70]);
            let number = self.ink(Ink {
                rise: NOTE_PT * 0.3,
                ..number
            });
            let ink = self.plain(NOTE_PT, false, false, [64, 64, 70]);
            let ink = self.ink(ink);
            let mark = id.chars().map(|c| (c, number));
            let words = std::iter::once(' ').chain(text.chars()).map(|c| (c, ink));
            let letters: Vec<_> = mark.chain(words).collect();
            let bits = self.bits(&letters);
            let shape = Shape {
                width: self.paper().body(),
                first: 0.0,
                rest: 0.0,
                align: 0,
                tabs: &[],
                spacing: 0.0,
            };
            out.push((id.clone(), self.lines(&bits, shape, ink)));
        }
        out
    }

    pub(super) fn paragraph(&mut self, block: &DocBlock, next: Option<&DocBlock>) {
        let DocBlock::Paragraph {
            text, runs, props, ..
        } = block
        else {
            return;
        };
        // Notes stand at the foot of the page that mentions them.
        if let Some((id, _)) = text
            .trim_start()
            .strip_prefix("[^")
            .and_then(|t| t.split_once("]:"))
            && self.mentioned(id.trim())
        {
            return;
        }
        let level = block.heading_level();
        let (role, elem) = if (1..=4).contains(&level) {
            self.open_list = None;
            let role = match level {
                1 | 4 => StructRole::H1,
                2 => StructRole::H2,
                _ => StructRole::H3,
            };
            (role, self.tags.add_elem(self.tags.root(), role, None))
        } else if line_prefix(text).is_some() {
            let list = *self
                .open_list
                .get_or_insert_with(|| self.tags.add_elem(self.tags.root(), StructRole::L, None));
            let li = self.tags.add_elem(list, StructRole::LI, None);
            let body = self.tags.add_elem(li, StructRole::LBody, None);
            (StructRole::LBody, body)
        } else {
            self.open_list = None;
            (
                StructRole::P,
                self.tags.add_elem(self.tags.root(), StructRole::P, None),
            )
        };
        if props.page_break_before && !(self.at_top() && self.column == 0) {
            self.new_page();
        }
        if !self.at_top() {
            self.down(props.space_before_pt.clamp(0.0, 144.0));
        }
        let (_, column) = self.span();
        let left = props.indent_left_mm.clamp(0.0, 150.0) * MM;
        let right = props.indent_right_mm.clamp(0.0, 150.0) * MM;
        let width = (column - left - right).max(40.0);
        let lines = self.lay(text, runs, props, level, width);
        let mut from = 0;
        let keep = props.keep_with_next || (1..=4).contains(&level);
        if keep && let Some(next) = next {
            let own: f32 = lines.iter().map(|l| l.height).sum();
            let more = self.at_least(next, column);
            if own + more > self.room() && own + more <= self.paper().tall() {
                self.need(own + more);
            }
        }
        while from < lines.len() {
            let mut height = 0.0;
            let mut count = 0;
            for line in &lines[from..] {
                let notes = self.new_notes(line);
                let more: f32 = notes.iter().flat_map(|n| &n.1).map(|l| l.height).sum();
                let empty = self.sheets.last().is_some_and(|s| s.notes.is_empty());
                let more = more
                    + if empty && !notes.is_empty() {
                        NOTE_TOP
                    } else {
                        0.0
                    };
                let first = self.at_top() && count == 0;
                let page = self.page();
                let floor = page.paper.h - page.paper.bottom - page.notes_h - more;
                let covers = more > 0.0 && page.deepest > floor;
                if (height + line.height + more > self.room() || covers) && !first {
                    break;
                }
                height += line.height;
                count += 1;
                let page = self.page();
                page.notes_h += more;
                page.notes.extend(notes);
            }
            let left_over = lines.len() - from - count;
            if self.setup.widow_orphan && left_over > 0 && !self.at_top() {
                // Neither one line alone at the foot of a page nor one alone at the top.
                if from == 0 && count == 1 && lines.len() > 1 {
                    count = 0;
                } else if left_over == 1 && count > 0 {
                    count = if count == 2 && from == 0 {
                        0
                    } else {
                        count - 1
                    };
                }
            }
            if count == 0 && self.at_top() {
                count = 1;
            }
            self.draw_part(&lines, from..from + count, props, left, width, role, elem);
            from += count;
            if from < lines.len() {
                self.next();
            }
        }
        if (1..=4).contains(&level) {
            let title = text.trim().trim_start_matches('#').trim().to_owned();
            if !title.is_empty() {
                let (h, page) = (self.paper().h, self.sheets.len() - 1);
                let own: f32 = lines.iter().map(|l| l.height).sum();
                let y = (h - self.y + own + 6.0).min(h);
                self.marks
                    .push((if level == 4 { 0 } else { level }, title, page, y));
            }
        }
        let after = props.space_after_pt.unwrap_or(self.setup.para_after_pt);
        self.down(after.clamp(0.0, 72.0) * 0.65);
    }

    fn mentioned(&self, id: &str) -> bool {
        let mark = format!("[^{id}]");
        self.words.blocks.iter().any(|b| {
            matches!(b, DocBlock::Paragraph { text, .. }
                if text.match_indices(&mark).any(|(i, _)| !text[i + mark.len()..].starts_with(':')))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_part(
        &mut self,
        lines: &[Line],
        range: std::ops::Range<usize>,
        props: &ParaProps,
        left: f32,
        width: f32,
        role: StructRole,
        elem: usize,
    ) {
        if range.is_empty() {
            return;
        }
        let (x, _) = self.span();
        let x = x + left;
        let top = self.y;
        let height: f32 = lines[range.clone()].iter().map(|l| l.height).sum();
        let (l, r, b) = (x - 4.0, x + width + 4.0, top + height);
        let has_chrome = props.shade != 0 || props.borders != 0 || props.quote_bar;
        if has_chrome {
            self.begin_artifact();
            if props.shade != 0 {
                self.rect([l, top, r - l, height], u32_rgb(props.shade));
            }
            let grey = [90; 3];
            let sides = [
                (
                    props.borders & 1 != 0 && range.start == 0,
                    (l, top),
                    (r, top),
                ),
                (
                    props.borders & 2 != 0 && range.end == lines.len(),
                    (l, b),
                    (r, b),
                ),
                (props.borders & 4 != 0, (l, top), (l, b)),
                (props.borders & 8 != 0, (r, top), (r, b)),
            ];
            for (_, from, to) in sides.into_iter().filter(|s| s.0) {
                self.rule(from, to, 0.75, grey);
            }
            if props.quote_bar {
                let accent = self.words.theme.colors().1;
                self.rect([x - 9.0, top, 2.0, height], accent);
            }
            self.end_artifact();
        }
        if self.setup.line_numbers {
            for line in &lines[range] {
                self.line_no += 1;
                let ink = self.plain(7.5, false, false, [150; 3]);
                let (at, _) = self.span();
                let place = (at - 10.0, self.y + line.base);
                self.begin_artifact();
                self.label(&self.line_no.to_string(), place, 1.0, &ink);
                self.end_artifact();
                let mc = self.begin_mcid(role, elem);
                self.line(line, x, self.y);
                self.end_mcid(mc);
                self.down(line.height);
            }
        } else {
            let mc = self.begin_mcid(role, elem);
            for line in &lines[range] {
                self.line(line, x, self.y);
                self.down(line.height);
            }
            self.end_mcid(mc);
        }
    }

    /// The least height of a block that stays below its heading.
    fn at_least(&mut self, block: &DocBlock, column: f32) -> f32 {
        match block {
            DocBlock::Paragraph {
                text, runs, props, ..
            } => {
                let level = block.heading_level();
                let cut: String = text.chars().take(400).collect();
                let lines = self.lay(&cut, runs, props, level, column);
                lines.iter().take(2).map(|l| l.height).sum::<f32>() + props.space_before_pt.max(0.0)
            }
            DocBlock::Table(_) => 60.0,
            DocBlock::Chart(_) | DocBlock::Image { .. } => 160.0,
            DocBlock::PageBreak { .. } | DocBlock::SectionBreak { .. } => 0.0,
            _ => 40.0,
        }
    }
}
