//! What the styles, lists and theme of a Word file come to for one paragraph or some letters.

use super::*;
use crate::engine::wordcraft::{TabLeader, TabStop, to_lower_roman};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// Styles are based on each other; a damaged file can lead back into itself.
const MAX_STEPS: usize = 32;

pub(super) fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn number(n: Node, name: &str) -> Option<f32> {
    attr(n, name)?.parse().ok().filter(|v: &f32| v.is_finite())
}

/// Twentieths of a point to millimetres.
fn mm(twips: f32) -> f32 {
    twips / 1440.0 * 25.4
}

/// The fonts of the theme for headings and for text.
#[derive(Clone, Copy, Default)]
struct Theme {
    major: u16,
    minor: u16,
}

const TOGGLES: [(&str, u8, u16); 7] = [
    ("b", BOLD, 0),
    ("i", ITALIC, 0),
    ("strike", STRIKE, 0),
    ("smallCaps", SMALL_CAPS, 0),
    ("caps", 0, CAPS),
    ("dstrike", STRIKE, DOUBLE_STRIKE),
    ("vanish", 0, HIDDEN),
];

/// What some `w:rPr` says of letters. What it leaves open comes from the style below it.
#[derive(Clone, Default)]
struct Look {
    toggles: [Option<bool>; 7],
    line: Option<Option<usize>>,
    script: Option<u8>,
    color: Option<u32>,
    half: Option<u16>,
    spacing: Option<i8>,
    bg: Option<u32>,
    font: Option<u16>,
}

impl Look {
    fn read(rpr: Node, theme: Theme) -> Self {
        let mut look = Self::default();
        let mut marked = None;
        for n in rpr.children().filter(Node::is_element) {
            let (name, val) = (n.tag_name().name(), w_val(n));
            if let Some(i) = TOGGLES.iter().position(|t| t.0 == name) {
                look.toggles[i] = Some(!matches!(val, Some("0" | "false" | "off")));
                continue;
            }
            let numeric = || val.and_then(|v| v.parse::<i32>().ok());
            match name {
                "u" => {
                    look.line = Some(match val.unwrap_or("single") {
                        "none" => None,
                        "double" | "wavyDouble" => Some(1),
                        "dotted" | "dottedHeavy" => Some(2),
                        v if v.contains("ash") => Some(3),
                        "wave" | "wavyHeavy" => Some(4),
                        "thick" => Some(5),
                        _ => Some(0),
                    });
                }
                "vertAlign" => {
                    look.script = Some(match val {
                        Some("superscript") => SUPER,
                        Some("subscript") => SUB,
                        _ => 0,
                    });
                }
                "color" => look.color = Some(val.and_then(parse_hex).unwrap_or(0)),
                "sz" => look.half = numeric().map(|v| v.clamp(2, 510) as u16),
                "spacing" => look.spacing = numeric().map(|v| (v / 2).clamp(-127, 127) as i8),
                "shd" => look.bg = attr(n, "fill").and_then(parse_hex),
                "highlight" => marked = val.map(highlight),
                "rFonts" => {
                    let themed = attr(n, "asciiTheme").map(|t| {
                        if t.starts_with("major") {
                            theme.major
                        } else {
                            theme.minor
                        }
                    });
                    let named = || attr(n, "ascii").or(attr(n, "hAnsi")).map(font_id);
                    look.font = themed
                        .filter(|f| *f != 0)
                        .or_else(named)
                        .filter(|f| *f != 0);
                }
                _ => {}
            }
        }
        look.bg = look.bg.or(marked);
        look
    }

    fn over(&mut self, top: &Self) {
        for (a, b) in self.toggles.iter_mut().zip(top.toggles) {
            *a = b.or(*a);
        }
        self.line = top.line.or(self.line);
        self.script = top.script.or(self.script);
        self.color = top.color.or(self.color);
        self.half = top.half.or(self.half);
        self.spacing = top.spacing.or(self.spacing);
        self.bg = top.bg.or(self.bg);
        self.font = top.font.or(self.font);
    }

    fn put(&self, c: &mut CharStyle) {
        for (on, (_, flag, fx)) in self.toggles.iter().zip(TOGGLES) {
            if *on == Some(true) {
                c.flags |= flag;
                c.fx |= fx;
            }
        }
        if let Some(Some(kind)) = self.line {
            c.set_line_below(kind);
        }
        c.flags |= self.script.unwrap_or(0);
        if let Some(v) = self.color.filter(|v| *v != 0) {
            c.color = v;
        }
        if let Some(h) = self.half {
            c.set_half_points(h);
        }
        c.spacing = self.spacing.unwrap_or(c.spacing);
        if let Some(v) = self.bg.filter(|v| *v != 0) {
            c.bg = v;
        }
        c.font = self.font.unwrap_or(c.font);
    }
}

fn highlight(name: &str) -> u32 {
    rgb_u32(match name {
        "yellow" => [255, 255, 0],
        "green" => [0, 255, 0],
        "cyan" => [0, 255, 255],
        "magenta" => [255, 0, 255],
        "blue" => [0, 0, 255],
        "red" => [255, 0, 0],
        "darkBlue" => [0, 0, 128],
        "darkCyan" => [0, 128, 128],
        "darkGreen" => [0, 128, 0],
        "darkMagenta" => [128, 0, 128],
        "darkRed" => [128, 0, 0],
        "darkYellow" => [128, 128, 0],
        "darkGray" => [128, 128, 128],
        "lightGray" => [211, 211, 211],
        "black" => [0, 0, 0],
        _ => return 0,
    })
}

/// Formatting written on the letters themselves.
pub(super) fn apply_rpr(rpr: Node, c: &mut CharStyle) {
    Look::read(rpr, Theme::default()).put(c);
}

/// What some `w:pPr` says.
#[derive(Clone, Default)]
pub(super) struct ParaLook {
    pub align: Option<u8>,
    pub before: Option<f32>,
    pub after: Option<f32>,
    pub line: Option<f32>,
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub first: Option<f32>,
    pub keep: Option<bool>,
    pub new_page: Option<bool>,
    pub close: Option<bool>,
    pub tabs: Vec<TabStop>,
    pub borders: Option<(u8, bool)>,
    pub shade: Option<u32>,
    pub list: Option<String>,
    pub level: Option<usize>,
}

impl ParaLook {
    pub fn read(ppr: Node) -> Self {
        let mut p = Self::default();
        let flag = |name| w(ppr, name).map(|_| on(ppr, name));
        p.align = w(ppr, "jc").and_then(w_val).and_then(|v| match v {
            "left" | "start" => Some(0),
            "center" => Some(1),
            "right" | "end" => Some(2),
            "both" | "distribute" => Some(3),
            _ => None,
        });
        if let Some(s) = w(ppr, "spacing") {
            p.before = number(s, "before").map(|v| v / 20.0);
            p.after = number(s, "after").map(|v| v / 20.0);
            let auto = attr(s, "lineRule").is_none_or(|r| r == "auto");
            p.line = number(s, "line").filter(|_| auto).map(|v| v / 240.0);
        }
        if let Some(i) = w(ppr, "ind") {
            p.left = number(i, "left").or(number(i, "start")).map(mm);
            p.right = number(i, "right").or(number(i, "end")).map(mm);
            let hanging = number(i, "hanging").map(|v| -mm(v));
            p.first = hanging.or(number(i, "firstLine").map(mm));
        }
        p.keep = flag("keepNext");
        p.new_page = flag("pageBreakBefore");
        p.close = flag("contextualSpacing");
        for t in w(ppr, "tabs").into_iter().flat_map(|t| t.children()) {
            let Some(pos) = number(t, "pos") else {
                continue;
            };
            p.tabs.push(TabStop {
                pos_mm: mm(pos),
                align: match w_val(t) {
                    Some("center") => 1,
                    Some("right" | "end") => 2,
                    Some("decimal") => 3,
                    Some("clear") => CLEARED,
                    _ => 0,
                },
                leader: match attr(t, "leader") {
                    Some("dot" | "middleDot") => TabLeader::Dots,
                    Some("hyphen") => TabLeader::Dashes,
                    Some("underscore" | "heavy") => TabLeader::Underscore,
                    _ => TabLeader::None,
                },
            });
        }
        p.borders = w(ppr, "pBdr").map(|b| {
            let (mut sides, mut bar) = (0, false);
            for (bit, side) in [(1u8, "top"), (2, "bottom"), (4, "left"), (8, "right")] {
                let Some(n) = w(b, side).filter(|n| !matches!(w_val(*n), Some("nil" | "none")))
                else {
                    continue;
                };
                if bit == 4 && number(n, "sz").is_some_and(|v| v >= 18.0) {
                    bar = true;
                } else {
                    sides |= bit;
                }
            }
            (sides, bar)
        });
        p.shade = w(ppr, "shd").map(|s| attr(s, "fill").and_then(parse_hex).unwrap_or(0));
        if let Some(n) = w(ppr, "numPr") {
            p.list = w(n, "numId").and_then(w_val).map(str::to_owned);
            p.level = w(n, "ilvl").and_then(w_val).and_then(|v| v.parse().ok());
        }
        p
    }

    pub fn over(&mut self, top: &Self) {
        self.align = top.align.or(self.align);
        self.before = top.before.or(self.before);
        self.after = top.after.or(self.after);
        self.line = top.line.or(self.line);
        self.left = top.left.or(self.left);
        self.right = top.right.or(self.right);
        self.first = top.first.or(self.first);
        self.keep = top.keep.or(self.keep);
        self.new_page = top.new_page.or(self.new_page);
        self.close = top.close.or(self.close);
        self.borders = top.borders.or(self.borders);
        self.shade = top.shade.or(self.shade);
        self.list = top.list.clone().or(self.list.take());
        self.level = top.level.or(self.level);
        for t in top.tabs.iter().take(64) {
            self.tabs.retain(|o| (o.pos_mm - t.pos_mm).abs() > 0.1);
            if t.align != CLEARED {
                self.tabs.push(*t);
            }
        }
    }
}

/// A tab stop that takes one of the style away.
const CLEARED: u8 = 255;

#[derive(Default)]
pub(super) struct Resolved {
    look: Look,
    pub para: ParaLook,
    /// What this app calls the style, or the one it is based on.
    pub style: Option<ParaStyle>,
}

impl Resolved {
    /// As in `ParaProps`.
    pub fn heading(&self) -> u8 {
        match self.style {
            Some(ParaStyle::Heading(n @ 1..=3)) => n,
            Some(ParaStyle::Title) => 4,
            _ => 0,
        }
    }
}

pub(super) struct Styles<'a, 'i> {
    by_id: FxHashMap<&'a str, Node<'a, 'i>>,
    names: StyleNames,
    theme: Theme,
    base: Resolved,
    usual: String,
    cache: RefCell<FxHashMap<(bool, String), Rc<Resolved>>>,
    /// The font and size of ordinary text, if the file says.
    pub font_and_half: Option<(u16, u16)>,
}

impl<'a, 'i> Styles<'a, 'i> {
    pub fn new(doc: Option<&'a roxmltree::Document<'i>>, theme_xml: &str) -> Self {
        let mut theme = Theme::default();
        if let Ok(t) = parse_xml(theme_xml) {
            let font = |kind: &str| {
                let n = t.descendants().find(|n| n.tag_name().name() == kind)?;
                w(n, "latin").and_then(|l| attr(l, "typeface")).map(font_id)
            };
            theme.major = font("majorFont").unwrap_or(0);
            theme.minor = font("minorFont").unwrap_or(0);
        }
        let mut out = Self {
            by_id: FxHashMap::default(),
            names: StyleNames::default(),
            theme,
            base: Resolved::default(),
            usual: String::new(),
            cache: RefCell::default(),
            font_and_half: None,
        };
        let Some(root) = doc.map(|d| d.root_element()) else {
            return out;
        };
        out.names = names_of(root);
        for n in root.children().filter(|n| n.tag_name().name() == "style") {
            let Some(id) = attr(n, "styleId") else {
                continue;
            };
            let default = matches!(attr(n, "default"), Some("1" | "true"));
            if default && attr(n, "type") == Some("paragraph") {
                out.usual = id.to_owned();
            }
            out.by_id.insert(id, n);
        }
        if let Some(d) = w(root, "docDefaults") {
            if let Some(r) = w(d, "rPrDefault").and_then(|n| w(n, "rPr")) {
                out.base.look = Look::read(r, theme);
            }
            if let Some(p) = w(d, "pPrDefault").and_then(|n| w(n, "pPr")) {
                out.base.para = ParaLook::read(p);
            }
        }
        if !out.by_id.is_empty() || w(root, "docDefaults").is_some() {
            // Word itself uses Times New Roman in 10 points where a file says nothing.
            out.base.look.half.get_or_insert(20);
            out.base.look.font.get_or_insert(4);
            let usual = out.paragraph(None);
            let (font, half) = (usual.look.font.unwrap_or(4), usual.look.half.unwrap_or(20));
            out.font_and_half = Some((font, half));
        }
        out
    }

    fn resolve(&self, id: &str, paragraph: bool) -> Rc<Resolved> {
        let key = (paragraph, id.to_owned());
        if let Some(hit) = self.cache.borrow().get(&key) {
            return hit.clone();
        }
        let mut chain = Vec::new();
        let mut at = id;
        while let Some(n) = self.by_id.get(at).filter(|_| chain.len() < MAX_STEPS) {
            chain.push((at, *n));
            match w(*n, "basedOn").and_then(w_val) {
                Some(next) => at = next,
                None => break,
            }
        }
        let mut out = Resolved::default();
        if paragraph {
            out.look = self.base.look.clone();
            out.para = self.base.para.clone();
        }
        for (_, n) in chain.iter().rev() {
            if let Some(r) = w(*n, "rPr") {
                out.look.over(&Look::read(r, self.theme));
            }
            if let Some(p) = w(*n, "pPr") {
                out.para.over(&ParaLook::read(p));
            }
        }
        if paragraph {
            // The heading above a table of contents looks like one and is none.
            let plain = chain.first().is_some_and(|(_, n)| {
                let level = w(*n, "pPr").and_then(|p| w(p, "outlineLvl"));
                level.and_then(w_val) == Some("9")
            });
            let of = |id: &str| ParaStyle::from_word_id(self.names.get(id).map_or(id, |n| n));
            let ids = chain.iter().map(|c| c.0).chain([id]);
            out.style = ids.filter_map(of).next().filter(|_| !plain);
        }
        let out = Rc::new(out);
        self.cache.borrow_mut().insert(key, out.clone());
        out
    }

    pub fn paragraph(&self, ppr: Option<Node>) -> Rc<Resolved> {
        let id = ppr.and_then(|p| w(p, "pStyle")).and_then(w_val);
        self.resolve(id.unwrap_or(&self.usual), true)
    }

    /// How letters look, as far as it differs from ordinary text or from the heading.
    pub fn letters(&self, para: &Resolved, rpr: Option<Node>) -> CharStyle {
        let mut look = para.look.clone();
        if let Some(rpr) = rpr {
            if let Some(id) = w(rpr, "rStyle").and_then(w_val) {
                let mut top = self.resolve(id, false).look.clone();
                // Bold in both the paragraph's and the letters' style is not bold.
                for (t, below) in top.toggles.iter_mut().zip(look.toggles) {
                    if *t == Some(true) && below == Some(true) {
                        *t = Some(false);
                    }
                }
                look.over(&top);
            }
            look.over(&Look::read(rpr, self.theme));
        }
        let mut c = CharStyle::default();
        look.put(&mut c);
        let Some((font, half)) = self.font_and_half else {
            return c;
        };
        if c.font == font {
            c.font = 0;
        }
        let mut same = half;
        if para.heading() > 0 {
            let own = para.style.unwrap_or(ParaStyle::Normal).signature();
            same = own.half_points(0);
            if c.color == own.color {
                c.color = 0;
            }
            c.flags &= !(own.flags & BOLD);
        }
        if c.half_points(0) == same {
            c.size_pt = 0;
            c.flags &= !crate::engine::richtext::HALF;
        }
        c
    }
}

struct Level {
    format: String,
    text: String,
    start: u32,
}

/// The lists of `numbering.xml`, and how far each has been counted.
#[derive(Default)]
pub(super) struct Lists {
    levels: FxHashMap<String, Vec<Level>>,
    /// The definition of a list, and the levels at which it starts anew.
    nums: FxHashMap<String, (String, Vec<(usize, u32)>)>,
    counted: FxHashMap<String, [Option<u32>; 9]>,
}

impl Lists {
    pub fn read(xml: &str) -> Self {
        let mut out = Self::default();
        let Ok(doc) = parse_xml(xml) else {
            return out;
        };
        let of = |n: Node, name: &str| w(n, name).and_then(w_val).map(str::to_owned);
        for n in doc.root_element().children().filter(Node::is_element) {
            match n.tag_name().name() {
                "abstractNum" => {
                    let levels = n.children().filter(|c| c.tag_name().name() == "lvl");
                    let levels = levels.take(9).map(|l| Level {
                        format: of(l, "numFmt").unwrap_or_else(|| "decimal".to_owned()),
                        text: of(l, "lvlText").unwrap_or_default(),
                        start: of(l, "start").and_then(|v| v.parse().ok()).unwrap_or(1),
                    });
                    if let Some(id) = attr(n, "abstractNumId") {
                        out.levels.insert(id.to_owned(), levels.collect());
                    }
                }
                "num" => {
                    let anew = n.children().filter_map(|o| {
                        let start = w(o, "startOverride").and_then(w_val)?.parse().ok()?;
                        Some((attr(o, "ilvl")?.parse().ok()?, start))
                    });
                    if let (Some(id), Some(def)) = (attr(n, "numId"), of(n, "abstractNumId")) {
                        out.nums
                            .insert(id.to_owned(), (def, anew.take(9).collect()));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The sign before the next point, with a space after it.
    pub fn sign(&mut self, id: &str, level: usize) -> String {
        let level = level.min(8);
        let (def, anew) = match self.nums.get(id) {
            Some((def, anew)) => (def.as_str(), anew.as_slice()),
            None => ("", &[][..]),
        };
        let levels = self.levels.get(def).map_or(&[][..], Vec::as_slice);
        let bullet = match levels.get(level) {
            Some(l) => l.format == "bullet",
            None => levels.is_empty() && self.nums.is_empty() && id == "1",
        };
        if bullet {
            return ["• ", "◦ ", "▪ "][level % 3].to_owned();
        }
        // Lists with the same definition count on, unless they start anew.
        let key = if anew.is_empty() && !def.is_empty() {
            format!("a{def}")
        } else {
            format!("n{id}")
        };
        let start = |l: usize| {
            let own = anew.iter().find(|a| a.0 == l).map(|a| a.1);
            own.or(levels.get(l).map(|l| l.start)).unwrap_or(1)
        };
        let counted = self.counted.entry(key).or_default();
        counted[level] = Some(counted[level].map_or_else(|| start(level), |n| n.saturating_add(1)));
        counted[level + 1..].fill(None);
        let Some(own) = levels.get(level) else {
            return format!("{}. ", counted[level].unwrap_or(1));
        };
        let mut out = String::new();
        let mut signs = own.text.chars().take(64).peekable();
        while let Some(c) = signs.next() {
            let of = signs
                .peek()
                .and_then(|d| d.to_digit(10))
                .filter(|d| (1..=9).contains(d));
            if let Some(l) = of.filter(|_| c == '%').map(|d| d as usize - 1) {
                signs.next();
                let n = counted[l].unwrap_or_else(|| start(l));
                out += &counted_as(n, levels.get(l).map_or("decimal", |l| &l.format));
            } else {
                out.push(c);
            }
        }
        if !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out
    }
}

fn counted_as(n: u32, format: &str) -> String {
    match format {
        "none" => String::new(),
        "decimalZero" => format!("{n:02}"),
        "lowerRoman" if n < 4000 => to_lower_roman(n as usize),
        "upperRoman" if n < 4000 => to_lower_roman(n as usize).to_uppercase(),
        "lowerLetter" | "upperLetter" if n > 0 => {
            let first = if format == "lowerLetter" { b'a' } else { b'A' };
            let letter = char::from(first + ((n - 1) % 26) as u8);
            letter
                .to_string()
                .repeat(((n - 1) / 26 + 1).min(8) as usize)
        }
        _ => n.to_string(),
    }
}
