//! The body of a Word file as blocks.

use super::look::{Lists, ParaLook, Resolved, Styles, attr};
use super::*;
use crate::engine::richtext::{decode_runs, encode_runs};
use crate::engine::wordcraft::{
    DocBlock, DocChart, DocFormControl, DocTable, DocTableStyle, FormControlKind, ImageWrap,
    ParaProps, WordDocumentData, to_lower_roman,
};
use rustc_hash::FxHashMap;

/// On the fields of a form that this app wrote.
pub(super) const OWN_FIELD: &str = "NoteTypeSys";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Same,
    Added,
    Gone,
}

enum Piece<'a, 'i> {
    Text(Words),
    Block(Box<DocBlock>),
    /// Paragraphs of a text box that stands in the line.
    Inside(Node<'a, 'i>),
}

#[derive(Default)]
struct Words {
    text: String,
    looks: Vec<CharStyle>,
    /// The same before the tracked changes.
    old: String,
}

/// Where a link began: the piece, its letters, and the bytes of its new and its old text.
type Place = (usize, usize, usize, usize);

struct Mark {
    comment: String,
    begins: bool,
    piece: usize,
    at: usize,
}

#[derive(Default)]
struct Line<'a, 'i> {
    pieces: Vec<Piece<'a, 'i>>,
    marks: Vec<Mark>,
    /// Equations stand among words, so they cannot have a block of their own.
    words_beside: bool,
}

impl Line<'_, '_> {
    fn words(&mut self) -> &mut Words {
        if !matches!(self.pieces.last(), Some(Piece::Text(_))) {
            self.pieces.push(Piece::Text(Words::default()));
        }
        match self.pieces.last_mut() {
            Some(Piece::Text(w)) => w,
            _ => unreachable!("just added"),
        }
    }

    fn put(&mut self, text: &str, style: CharStyle, mode: Mode) {
        let words = self.words();
        if mode != Mode::Added {
            words.old.push_str(text);
        }
        if mode != Mode::Gone {
            words.text.push_str(text);
            let count = text.chars().count();
            words.looks.extend(std::iter::repeat_n(style, count));
        }
    }

    fn place(&mut self) -> Place {
        let words = self.words();
        let place = (words.looks.len(), words.text.len(), words.old.len());
        (self.pieces.len() - 1, place.0, place.1, place.2)
    }

    /// Makes what was written since `from` a link.
    fn link(&mut self, from: Place, url: &str) {
        let last = self.pieces.len() - 1;
        let Piece::Text(words) = &mut self.pieces[last] else {
            return;
        };
        if from.0 != last {
            return;
        }
        let Some(url) = link_target(url) else {
            return;
        };
        for c in &mut words.looks[from.1..] {
            // Links are blue and underlined by themselves.
            if c.color == LINK_BLUE && c.has(UNDERLINE) {
                c.color = 0;
                c.flags &= !UNDERLINE;
            }
        }
        let wrapped = |label: &str| -> Option<(&str, String)> {
            if label.trim().is_empty() || label == url && bare_link(label) == Some(label.len()) {
                return None;
            }
            Some(if balanced(label) && !label.contains('\n') {
                ("[", format!("]({url})"))
            } else {
                ("", format!(" ({url})"))
            })
        };
        if let Some((open, close)) = wrapped(&words.old[from.3..]) {
            words.old.insert_str(from.3, open);
            words.old.push_str(&close);
        }
        if let Some((open, close)) = wrapped(&words.text[from.2..]) {
            words.text.insert_str(from.2, open);
            words.text.push_str(&close);
            let looks = &mut words.looks;
            for m in self
                .marks
                .iter_mut()
                .filter(|m| m.piece == last && m.at > from.1)
            {
                m.at += open.len();
            }
            looks.splice(from.1..from.1, open.chars().map(|_| CharStyle::default()));
            looks.extend(close.chars().map(|_| CharStyle::default()));
        }
    }
}

struct Field {
    instr: String,
    shown: bool,
    link: Option<(Place, String)>,
}

/// The lines of the text before the tracked changes: those of a block as they are, or their own.
enum Old {
    Block(usize),
    Text(String),
}

#[derive(Clone, Copy)]
struct Section {
    next_page: bool,
    landscape: bool,
    columns: u8,
}

/// The files a part refers to.
#[derive(Default)]
pub(super) struct Rels {
    pub media: FxHashMap<String, String>,
    pub charts: FxHashMap<String, String>,
    pub links: FxHashMap<String, String>,
    pub parts: FxHashMap<String, String>,
}

impl Rels {
    pub fn read(xml: &str) -> Self {
        let mut out = Self::default();
        let Ok(doc) = parse_xml(xml) else {
            return out;
        };
        for r in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "Relationship")
        {
            let (Some(id), Some(target)) = (attr(r, "Id"), attr(r, "Target")) else {
                continue;
            };
            let kind = attr(r, "Type").unwrap_or("").rsplit('/').next();
            let path = target.trim_start_matches('/').trim_start_matches("word/");
            let path = format!("word/{path}");
            match kind.unwrap_or("") {
                "image" => out.media.insert(id.to_owned(), path),
                "chart" => out.charts.insert(id.to_owned(), path),
                "hyperlink" => out.links.insert(id.to_owned(), target.to_owned()),
                _ => out.parts.insert(id.to_owned(), path),
            };
        }
        out
    }
}

/// Footnotes and endnotes by their kind and number, and what they are called in the text.
pub(super) type Notes = FxHashMap<(bool, String), String>;

/// The notes of a part with their names. Endnotes have roman numerals, as in Word.
pub(super) fn notes_of<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    end: bool,
) -> Vec<(String, String, Node<'a, 'i>)> {
    let kind = if end { "endnote" } else { "footnote" };
    let mut out = Vec::new();
    for n in doc.root_element().children() {
        let Some(id) = attr(n, "id").filter(|_| n.tag_name().name() == kind) else {
            continue;
        };
        let usual = attr(n, "type").is_none_or(|t| t == "normal");
        if !usual || id.is_empty() || !id.chars().all(|c| c.is_alphanumeric() || c == '-') {
            continue;
        }
        let name = match out.len() + 1 {
            _ if !end => id.to_owned(),
            n if n < 4000 => to_lower_roman(n),
            n => format!("e{n}"),
        };
        out.push((id.to_owned(), name, n));
    }
    out
}

pub(super) struct Body<'s, 'a, 'i> {
    styles: &'s Styles<'a, 'i>,
    lists: Lists,
    pub rels: Rels,
    pub notes: Notes,
    pub wd: WordDocumentData,
    pub images: Vec<(u32, String, String)>,
    pub chart_parts: Vec<(u32, String)>,
    /// Comments by their number in the file: the block, the letter and the words they are about.
    pub anchors: FxHashMap<String, (u32, usize, String)>,
    /// How wide the text is, in millimetres.
    pub room_mm: f32,
    waiting: Vec<String>,
    fields: Vec<Field>,
    old: Vec<Old>,
    revised: bool,
    cells_left: usize,
    sections: Vec<Section>,
    breaks: Vec<usize>,
    /// Letters by line spacing, in hundredths, and by alignment.
    spacings: FxHashMap<i32, usize>,
    aligned: [usize; 4],
}

fn named(n: Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn find<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|d| named(*d, name))
}

/// The children of this name, also when they are wrapped.
fn wrapped_children<'a, 'i>(n: Node<'a, 'i>, name: &str, out: &mut Vec<Node<'a, 'i>>) {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            own if own == name => out.push(c),
            "sdt" | "sdtContent" | "customXml" | "smartTag" | "ins" | "moveTo" => {
                wrapped_children(c, name, out);
            }
            _ => {}
        }
    }
}

/// `Choice` of what a newer Word understands, else the older form of the same.
fn chosen<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    w(n, "Choice").or(w(n, "Fallback"))
}

impl<'s, 'a, 'i> Body<'s, 'a, 'i> {
    pub fn new(styles: &'s Styles<'a, 'i>, lists: Lists, rels: Rels) -> Self {
        Self {
            styles,
            lists,
            rels,
            notes: Notes::default(),
            wd: WordDocumentData::default(),
            images: Vec::new(),
            chart_parts: Vec::new(),
            anchors: FxHashMap::default(),
            room_mm: 160.0,
            waiting: Vec::new(),
            fields: Vec::new(),
            old: Vec::new(),
            revised: false,
            cells_left: MAX_CELLS,
            sections: Vec::new(),
            breaks: Vec::new(),
            spacings: FxHashMap::default(),
            aligned: [0; 4],
        }
    }

    fn add(&mut self, block: DocBlock) {
        self.old.push(Old::Block(self.wd.blocks.len()));
        self.wd.blocks.push(block);
    }

    pub fn read(&mut self, node: Node<'a, 'i>) -> Result<(), String> {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "p" => self.paragraph(child)?,
                "tbl" => self.table(child)?,
                "sdt" => {
                    if let Some(kind) = form_control(child) {
                        self.form(child, kind);
                    } else {
                        self.read(child)?;
                    }
                }
                "sectPr" => self.sections.push(section(child)),
                "commentRangeStart" => self.waiting.extend(attr(child, "id").map(str::to_owned)),
                "AlternateContent" => {
                    if let Some(c) = chosen(child) {
                        self.read(c)?;
                    }
                }
                "sdtPr" | "sdtEndPr" | "customXmlPr" | "altChunk" | "del" | "moveFrom" => {}
                _ => self.read(child)?,
            }
        }
        Ok(())
    }

    fn form(&mut self, sdt: Node, kind: FormControlKind) {
        let pr = w(sdt, "sdtPr");
        let label = pr.and_then(|p| w(p, "alias")).and_then(w_val);
        let id = self.wd.alloc_id();
        self.add(DocBlock::FormControl(DocFormControl {
            id,
            label: label.unwrap_or("Field").to_owned(),
            kind,
        }));
    }

    fn hidden(&self) -> bool {
        self.fields.iter().any(|f| !f.shown)
    }

    /// Everything in a paragraph, in its order.
    fn inline(
        &mut self,
        node: Node<'a, 'i>,
        para: &Resolved,
        style: CharStyle,
        mode: Mode,
        out: &mut Line<'a, 'i>,
    ) {
        for n in node.children().filter(Node::is_element) {
            let name = n.tag_name().name();
            match name {
                "pPr" | "rPr" | "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr"
                | "proofErr" | "rt" | "rubyPr" | "ffData" => {}
                "r" => {
                    let style = self.styles.letters(para, w(n, "rPr"));
                    self.inline(n, para, style, mode, out);
                }
                "ins" | "moveTo" | "del" | "moveFrom" => {
                    self.revised = true;
                    let gone = mode == Mode::Gone || matches!(name, "del" | "moveFrom");
                    let mode = if gone { Mode::Gone } else { Mode::Added };
                    self.inline(n, para, style, mode, out);
                }
                "t" | "delText" => {
                    if !self.hidden() {
                        out.put(n.text().unwrap_or(""), style, mode);
                    }
                }
                "tab" | "ptab" => out.put("\t", style, mode),
                "br" if attr(n, "type") == Some("page") && mode != Mode::Gone => {
                    let id = self.wd.alloc_id();
                    out.pieces
                        .push(Piece::Block(DocBlock::PageBreak { id }.into()));
                }
                "br" | "cr" => out.put("\n", style, mode),
                "noBreakHyphen" => out.put("\u{2011}", style, mode),
                "softHyphen" => out.put("\u{AD}", style, mode),
                "sym" => {
                    let (c, font) = symbol(n);
                    let mut style = style;
                    style.font = font.map_or(style.font, font_id);
                    out.put(c.encode_utf8(&mut [0; 4]), style, mode);
                }
                "footnoteReference" | "endnoteReference" => {
                    let id = attr(n, "id").unwrap_or("0");
                    let name = self.notes.get(&(name == "endnoteReference", id.to_owned()));
                    if let Some(name) = name {
                        out.put(&format!("[^{name}]"), CharStyle::default(), mode);
                    }
                }
                "hyperlink" => {
                    let from = out.place();
                    self.inline(n, para, style, mode, out);
                    let url = attr(n, "id").and_then(|id| self.rels.links.get(id));
                    if let Some(url) = url {
                        let part = attr(n, "anchor").map(|a| format!("#{a}"));
                        out.link(from, &format!("{url}{}", part.unwrap_or_default()));
                    }
                }
                "fldSimple" => {
                    let from = out.place();
                    self.inline(n, para, style, mode, out);
                    if let Some(url) = attr(n, "instr").and_then(field_link) {
                        out.link(from, &url);
                    }
                }
                "fldChar" => self.field(n, style, mode, out),
                "instrText" => {
                    if let Some(f) = self.fields.last_mut().filter(|f| !f.shown) {
                        f.instr.push_str(n.text().unwrap_or(""));
                    }
                }
                "oMath" if out.words_beside && !n.ancestors().any(|a| named(a, "oMathPara")) => {
                    let mut all = Vec::new();
                    super::math::letters(n, style, &mut all);
                    for (c, style) in all {
                        out.put(c.encode_utf8(&mut [0; 4]), style, mode);
                    }
                }
                "oMath" => {
                    let latex = super::math::latex(n).trim().to_owned();
                    if !latex.is_empty() && mode != Mode::Gone {
                        let id = self.wd.alloc_id();
                        out.pieces.push(Piece::Block(Box::new(DocBlock::Equation {
                            id,
                            latex,
                            caption: String::new(),
                            numbered: true,
                        })));
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = chosen(n) {
                        self.inline(c, para, style, mode, out);
                    }
                }
                "drawing" | "pict" | "object" if mode != Mode::Gone => self.drawing(n, out),
                "drawing" | "pict" | "object" => {}
                "blip" => self.picture(n, n, out),
                "ruby" => {
                    self.inline(n, para, style, mode, out);
                    let above: String = w(n, "rt")
                        .into_iter()
                        .flat_map(|r| r.descendants())
                        .filter(|d| named(*d, "t"))
                        .filter_map(|t| t.text())
                        .collect();
                    if !above.is_empty() {
                        out.put(&format!("({above})"), style, mode);
                    }
                }
                "commentRangeStart" | "commentRangeEnd" | "commentReference" => {
                    if let Some(id) = attr(n, "id") {
                        let place = out.place();
                        out.marks.push(Mark {
                            comment: id.to_owned(),
                            begins: name != "commentRangeEnd",
                            piece: place.0,
                            at: place.1,
                        });
                    }
                }
                _ => self.inline(n, para, style, mode, out),
            }
        }
    }

    fn field(&mut self, n: Node, style: CharStyle, mode: Mode, out: &mut Line) {
        match attr(n, "fldCharType") {
            Some("begin") => {
                if let Some(b) = w(n, "ffData").and_then(|f| w(f, "checkBox")) {
                    let ticked = on(b, "checked") || w(b, "checked").is_none() && on(b, "default");
                    out.put(if ticked { "☒" } else { "☐" }, style, mode);
                }
                if self.fields.len() < 64 {
                    self.fields.push(Field {
                        instr: String::new(),
                        shown: false,
                        link: None,
                    });
                }
            }
            Some("separate") => {
                let place = out.place();
                if let Some(f) = self.fields.last_mut() {
                    f.shown = true;
                    f.link = field_link(&f.instr).map(|url| (place, url));
                }
            }
            Some("end") => {
                if let Some((from, url)) = self.fields.pop().and_then(|f| f.link) {
                    out.words();
                    out.link(from, &url);
                }
            }
            _ => {}
        }
    }

    fn drawing(&mut self, n: Node<'a, 'i>, out: &mut Line<'a, 'i>) {
        for c in n.descendants().filter(|d| named(*d, "chart")) {
            if let Some(path) = attr(c, "id").and_then(|id| self.rels.charts.get(id)) {
                let id = self.wd.alloc_id();
                self.chart_parts.push((id, path.clone()));
                let chart = DocBlock::Chart(DocChart::sample(id));
                out.pieces.push(Piece::Block(chart.into()));
            }
        }
        // A picture's own box is not a shape, and what stands inside a shape is read with it.
        let outer = |d: &Node, name: &str| {
            let above = d.ancestors().skip(1).take_while(|a| *a != n);
            named(*d, name) && !above.into_iter().any(|a| named(a, name))
        };
        let anchor = find(n, "anchor");
        for shape in n.descendants().filter(|d| outer(d, "wsp")) {
            if let Some(anchor) = anchor {
                let mut float = read_float(anchor, shape);
                float.id = self.wd.alloc_id();
                out.pieces.push(Piece::Block(DocBlock::Float(float).into()));
            } else if let Some(words) = find(shape, "txbxContent") {
                out.pieces.push(Piece::Inside(words));
            }
        }
        if n.tag_name().name() != "drawing" {
            let boxes = n.descendants().filter(|d| outer(d, "txbxContent"));
            out.pieces.extend(boxes.map(Piece::Inside));
        }
        for p in n
            .descendants()
            .filter(|d| named(*d, "blip") || named(*d, "imagedata"))
        {
            // Those in the paragraphs of a box come with them.
            let above = p.ancestors().take_while(|a| *a != n);
            let mut above = above.map(|a| a.tag_name().name());
            if !above.any(|a| a == "txbxContent" && (anchor.is_none())) {
                self.picture(n, p, out);
            }
        }
    }

    fn picture(&mut self, drawing: Node, p: Node, out: &mut Line) {
        let rid = attr(p, "embed").or_else(|| attr(p, "id"));
        let Some(path) = rid.and_then(|id| self.rels.media.get(id)) else {
            return;
        };
        let id = self.wd.alloc_id();
        let ext = path.rsplit('.').next().unwrap_or("png");
        let key = format!("docx_img_{id}.{ext}");
        self.images.push((id, path.clone(), key.clone()));
        // As wide as in Word, against the width of the text.
        let wide = find(drawing, "extent").and_then(|d| attr(d, "cx")?.parse::<f32>().ok());
        let wide = wide.filter(|w| *w > 0.0);
        let width_pct = wide.map_or(0.72, |w| (w / 36_000.0 / self.room_mm).clamp(0.05, 1.0));
        let alt = find(drawing, "docPr").and_then(|d| attr(d, "descr"));
        if let Some(alt) = alt.filter(|a| !a.trim().is_empty()) {
            self.wd.alts.insert(key.clone(), alt.to_owned());
        }
        let wrap = find(drawing, "anchor").map(|a| {
            let side = find(a, "positionH").and_then(|p| find(p, "align"));
            if side.and_then(|s| s.text()) == Some("right") {
                ImageWrap::FloatRight
            } else {
                ImageWrap::FloatLeft
            }
        });
        out.pieces.push(Piece::Block(Box::new(DocBlock::Image {
            id,
            asset_key: key,
            width_pct,
            align: 1,
            wrap: wrap.unwrap_or(ImageWrap::Inline),
            side_note: String::new(),
            caption: String::new(),
        })));
    }

    /// Reads one paragraph to its end.
    fn line(&mut self, p: Node<'a, 'i>, para: &Resolved) -> Line<'a, 'i> {
        let mut out = Line::default();
        if find(p, "oMath").is_some() {
            let own = p.tag_name().namespace();
            let text = |d: &Node| named(*d, "t") && d.tag_name().namespace() == own;
            let filled = |d: Node| d.text().is_some_and(|t| !t.trim().is_empty());
            out.words_beside = p.descendants().filter(text).any(filled);
        }
        for comment in self.waiting.drain(..) {
            out.marks.push(Mark {
                comment,
                begins: true,
                piece: 0,
                at: 0,
            });
        }
        let base = self.styles.letters(para, None);
        self.inline(p, para, base, Mode::Same, &mut out);
        // A field can go on in the next paragraph, a link cannot.
        out.words();
        for f in &mut self.fields {
            f.shown = true;
            if let Some((from, url)) = f.link.take() {
                out.link(from, &url);
            }
        }
        out
    }

    fn paragraph(&mut self, p: Node<'a, 'i>) -> Result<(), String> {
        let own = |c: &Node| form_tag(*c) == Some(OWN_FIELD);
        if let Some(sdt) = p.children().find(own)
            && let Some(kind) = form_control(sdt)
        {
            self.form(sdt, kind);
            return Ok(());
        }
        let ppr = w(p, "pPr");
        let para = self.styles.paragraph(ppr);
        let mut look = para.para.clone();
        if let Some(ppr) = ppr {
            look.over(&ParaLook::read(ppr));
        }
        let mut line = self.line(p, &para);
        let is_block = |p: &Piece| !matches!(p, Piece::Text(_));
        if line.pieces.iter().any(is_block) {
            self.side_note(p, &mut line);
            // Nothing but blanks around a picture is no paragraph.
            let mut kept = 0;
            let mut moved = Vec::with_capacity(line.pieces.len());
            line.pieces.retain(|p| {
                moved.push(kept);
                let keep = match p {
                    Piece::Text(w) => !w.text.trim().is_empty() || !w.old.trim().is_empty(),
                    _ => true,
                };
                kept += usize::from(keep);
                keep
            });
            for m in &mut line.marks {
                m.piece = moved.get(m.piece).copied().unwrap_or(0);
            }
        }
        // The end of a section often is a paragraph of its own.
        if ppr.is_some_and(|p| w(p, "sectPr").is_some()) && line.marks.is_empty() {
            let empty =
                |p: &Piece| matches!(p, Piece::Text(w) if w.text.is_empty() && w.old.is_empty());
            line.pieces.retain(|p| !empty(p));
        }
        let mark = ppr.and_then(|p| w(p, "rPr"));
        let mark = |name| mark.is_some_and(|r| w(r, name).is_some());
        let mut props = self.props(&look, &para);
        let mut first = true;
        let mut ids: Vec<(u32, usize, Vec<char>)> = Vec::new();
        for piece in line.pieces {
            let mut words = match piece {
                Piece::Text(words) => words,
                Piece::Block(block) => {
                    ids.push((block.id(), 0, Vec::new()));
                    self.add(*block);
                    continue;
                }
                Piece::Inside(n) => {
                    ids.push((0, 0, Vec::new()));
                    self.read(n)?;
                    continue;
                }
            };
            if words.text.is_empty() && !words.old.is_empty() && (mark("del") || mark("moveFrom")) {
                // The whole paragraph was taken out.
                ids.push((0, 0, Vec::new()));
                self.old.push(Old::Text(words.old));
                continue;
            }
            let mut shift = 0;
            if std::mem::take(&mut first)
                && let Some(list) = look.list.as_deref().filter(|l| *l != "0")
            {
                let sign = self.lists.sign(list, look.level.unwrap_or(0));
                if !words.text.starts_with(&sign) {
                    shift = sign.chars().count();
                    words.text.insert_str(0, &sign);
                    words.old.insert_str(0, &sign);
                    let plain = std::iter::repeat_n(CharStyle::default(), shift);
                    words.looks.splice(0..0, plain);
                }
            }
            let count = words.looks.len();
            if let Some(l) = props.line_spacing {
                *self.spacings.entry((l * 100.0).round() as i32).or_default() += count;
            }
            self.aligned[usize::from(look.align.unwrap_or(0))] += count;
            let id = self.wd.alloc_id();
            let letters = if line.marks.is_empty() {
                Vec::new()
            } else {
                words.text.chars().collect()
            };
            ids.push((id, shift, letters));
            let is_new = words.old.is_empty() && (mark("ins") || mark("moveTo"));
            if !is_new {
                self.old.push(Old::Text(words.old));
            }
            self.wd.blocks.push(DocBlock::Paragraph {
                id,
                text: words.text,
                runs: encode_runs(&words.looks),
                props: props.clone(),
            });
            props.page_break_before = false;
        }
        self.settle(&line.marks, &ids);
        if let Some(s) = ppr.and_then(|p| w(p, "sectPr")) {
            self.sections.push(section(s));
            self.breaks.push(self.wd.blocks.len());
            let id = self.wd.alloc_id();
            self.add(DocBlock::SectionBreak {
                id,
                next_page: true,
                landscape: None,
                columns: None,
            });
        }
        Ok(())
    }

    /// Words that this app wrote beside a picture go back there.
    fn side_note(&self, p: Node, line: &mut Line) {
        let [Piece::Text(before), Piece::Block(block), Piece::Text(note)] = &mut line.pieces[..]
        else {
            return;
        };
        let DocBlock::Image {
            wrap, side_note, ..
        } = &mut **block
        else {
            return;
        };
        let own = find(p, "docPr").is_some_and(|d| attr(d, "title") == Some(OWN_FIELD));
        let plain = note.looks.iter().all(|l| *l == CharStyle::default());
        if own && plain && *wrap != ImageWrap::Inline && before.text.is_empty() {
            *side_note = std::mem::take(&mut note.text);
            *note = Words::default();
        }
    }

    fn props(&self, look: &ParaLook, para: &Resolved) -> ParaProps {
        let known = self.styles.font_and_half.is_some();
        let mut pp = ParaProps {
            line_spacing: look.line.or(known.then_some(1.0)),
            align: look.align,
            space_before_pt: look.before.unwrap_or(0.0).clamp(0.0, 48.0),
            space_after_pt: look.after.map(|v| v.clamp(0.0, 48.0)),
            indent_left_mm: look.left.unwrap_or(0.0).clamp(0.0, 50.0),
            indent_right_mm: look.right.unwrap_or(0.0).clamp(0.0, 50.0),
            first_line_mm: look.first.unwrap_or(0.0).clamp(-50.0, 100.0),
            keep_with_next: look.keep.unwrap_or(false),
            page_break_before: look.new_page.unwrap_or(false),
            heading_level: para.heading(),
            tab_stops: look.tabs.clone(),
            shade: look.shade.unwrap_or(0),
            ..Default::default()
        };
        if known {
            pp.space_after_pt.get_or_insert(0.0);
        }
        (pp.borders, pp.quote_bar) = look.borders.unwrap_or_default();
        // Code and callouts have their colour behind the letters already.
        if pp.shade != 0 && para.style.is_some_and(|s| s.signature().bg == pp.shade) {
            pp.shade = 0;
        }
        if look.list.as_deref().is_some_and(|l| l != "0") {
            // How far a point is indented is its level, and the text hangs by itself.
            let level = look.level.unwrap_or(0).min(8) as f32;
            let left = pp.indent_left_mm + pp.first_line_mm.min(0.0);
            pp.indent_left_mm = if (left / 10.0).round() == level {
                left.max(0.0)
            } else {
                (level * 10.0).min(50.0)
            };
            pp.first_line_mm = 0.0;
            if look.close == Some(true) {
                pp.space_after_pt = Some(0.0);
            }
        }
        pp
    }

    /// Finds the words each comment is about.
    fn settle(&mut self, marks: &[Mark], blocks: &[(u32, usize, Vec<char>)]) {
        for (i, m) in marks.iter().enumerate().filter(|(_, m)| m.begins) {
            let Some((id, shift, text)) = blocks.get(m.piece.min(blocks.len().max(1) - 1)) else {
                continue;
            };
            if self.anchors.contains_key(&m.comment) {
                continue;
            }
            let from = (m.at + shift).min(text.len());
            let ends = |e: &&Mark| !e.begins && e.comment == m.comment && e.piece == m.piece;
            let to = marks[i..].iter().find(ends).map(|e| e.at + shift);
            let to = to.unwrap_or(text.len()).clamp(from, text.len());
            let excerpt = text[from..to].iter().take(200).collect();
            self.anchors.insert(m.comment.clone(), (*id, from, excerpt));
        }
    }

    /// The words of a cell, one line for each paragraph. Pictures come after the table.
    fn cell(
        &mut self,
        node: Node<'a, 'i>,
        table: u32,
        align: &mut Option<u8>,
        lines: &mut Vec<Words>,
        after: &mut Vec<Piece<'a, 'i>>,
    ) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "tcPr" | "sdtPr" | "del" | "moveFrom" => {}
                "p" => {
                    let ppr = w(child, "pPr");
                    let para = self.styles.paragraph(ppr);
                    let mut look = para.para.clone();
                    if let Some(ppr) = ppr {
                        look.over(&ParaLook::read(ppr));
                    }
                    align.get_or_insert(look.align.unwrap_or(0));
                    let line = self.line(child, &para);
                    let mut all = Words::default();
                    if let Some(list) = look.list.as_deref().filter(|l| *l != "0") {
                        all.text = self.lists.sign(list, look.level.unwrap_or(0));
                        all.looks = vec![CharStyle::default(); all.text.chars().count()];
                    }
                    let mut ids = Vec::new();
                    for piece in line.pieces {
                        if let Piece::Text(words) = piece {
                            ids.push((table, 0, words.text.chars().collect()));
                            all.text += &words.text;
                            all.looks.extend(words.looks);
                        } else {
                            ids.push((table, 0, Vec::new()));
                            after.push(piece);
                        }
                    }
                    self.settle(&line.marks, &ids);
                    lines.push(all);
                }
                // A table inside a cell: its cells beside each other.
                "tr" => {
                    let mut row = Words::default();
                    let mut cells = Vec::new();
                    wrapped_children(child, "tc", &mut cells);
                    for (i, tc) in cells.into_iter().enumerate() {
                        let mut inner = Vec::new();
                        self.cell(tc, table, align, &mut inner, after);
                        for (j, l) in inner.into_iter().enumerate() {
                            if i + j > 0 {
                                let between = if j == 0 { "\t" } else { "\n" };
                                row.text += between;
                                row.looks.push(CharStyle::default());
                            }
                            row.text += &l.text;
                            row.looks.extend(l.looks);
                        }
                    }
                    lines.push(row);
                }
                _ => self.cell(child, table, align, lines, after),
            }
        }
    }

    fn table(&mut self, tbl: Node<'a, 'i>) -> Result<(), String> {
        let id = self.wd.alloc_id();
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut spans: Vec<Vec<u8>> = Vec::new();
        let mut merged: Vec<Vec<u8>> = Vec::new();
        let mut looks = Vec::new();
        let mut after = Vec::new();
        let mut head = false;
        let mut trs = Vec::new();
        wrapped_children(tbl, "tr", &mut trs);
        for tr in trs {
            let pr = w(tr, "trPr");
            if pr.is_some_and(|p| w(p, "del").is_some()) {
                continue;
            }
            head |= rows.is_empty() && pr.is_some_and(|p| on(p, "tblHeader"));
            let (mut texts, mut wide, mut tall) = (Vec::new(), Vec::new(), Vec::new());
            let mut cells = Vec::new();
            wrapped_children(tr, "tc", &mut cells);
            for tc in cells {
                let pr = w(tc, "tcPr");
                let span = pr.and_then(|p| w(p, "gridSpan")).and_then(w_val);
                let span = span.and_then(|v| v.parse::<u8>().ok()).unwrap_or(1);
                let span = span.clamp(1, 63);
                tall.push(match pr.and_then(|p| w(p, "vMerge")) {
                    Some(n) if w_val(n) == Some("restart") => 1,
                    Some(_) => 2,
                    None => 0,
                });
                let mut lines = Vec::new();
                let mut align = None;
                self.cell(tc, id, &mut align, &mut lines, &mut after);
                let mut all = Words::default();
                for (i, l) in lines.into_iter().enumerate() {
                    if i > 0 {
                        all.text.push('\n');
                        let same = all.looks.last().copied().unwrap_or_default();
                        all.looks.push(same);
                    }
                    all.text += &l.text;
                    all.looks.extend(l.looks);
                }
                all.text.truncate(all.text.trim_end().len());
                all.looks.truncate(all.text.chars().count());
                let mut look = cell_look(pr);
                // A cell can be to the left, centred or to the right.
                look.align = align.filter(|a| *a < 3).unwrap_or(0);
                if texts.len() < 63 {
                    looks.push((rows.len(), texts.len(), look, all.looks));
                }
                texts.push(all.text);
                wide.push(span);
                for _ in 1..span {
                    texts.push(String::new());
                    wide.push(0);
                    tall.push(0);
                }
            }
            if !texts.is_empty() {
                rows.push(texts);
                spans.push(wide);
                merged.push(tall);
            }
        }
        if !rows.is_empty() {
            let cols = rows.iter().map(Vec::len).max().unwrap_or(1).clamp(1, 63);
            let all = rows.len().saturating_mul(cols);
            self.cells_left = self.cells_left.checked_sub(all).ok_or(FAR_LARGER)?;
            for ((r, s), v) in rows.iter_mut().zip(&mut spans).zip(&mut merged) {
                r.resize(cols, String::new());
                s.resize(cols, 1);
                v.resize(cols, 0);
            }
            let mut table = DocTable::new(id, rows.len(), cols);
            table.row_spans = heights(&merged, cols);
            table.rows = rows;
            table.col_spans = spans;
            table.header_row = head;
            let grid = w(tbl, "tblGrid").into_iter().flat_map(|g| g.children());
            let grid = grid.filter(|c| named(*c, "gridCol"));
            let widths: Vec<f32> = grid
                .filter_map(|c| attr(c, "w")?.parse().ok())
                .take(64)
                .collect();
            let sum: f32 = widths.iter().sum();
            if widths.len() == cols && sum.is_finite() && sum > 0.0 {
                let weight = |w: &f32| w / sum * cols as f32;
                table.col_weights = widths.iter().map(weight).collect();
            }
            table.style = lines_of(w(tbl, "tblPr")).unwrap_or(table.style);
            table.ensure_grid_invariants();
            for (r, c, look, letters) in looks {
                if look != Default::default() {
                    table.restyle((r, c), (r, c), |l| *l = look.clone());
                }
                if letters.iter().any(|l| *l != CharStyle::default()) {
                    table.set_cell_letters(r, c, &letters);
                }
            }
            self.add(DocBlock::Table(table));
        }
        for piece in after {
            match piece {
                Piece::Block(b) => self.add(*b),
                Piece::Inside(n) => self.read(n)?,
                Piece::Text(_) => {}
            }
        }
        Ok(())
    }

    /// Notes stand at the end, as `[^1]: words`.
    pub fn add_note(&mut self, name: &str, note: Node<'a, 'i>) {
        let mut all = Words::default();
        for p in note.descendants().filter(|n| named(*n, "p")) {
            let para = self.styles.paragraph(w(p, "pPr"));
            for piece in self.line(p, &para).pieces {
                let Piece::Text(words) = piece else {
                    continue;
                };
                let start = words.text.len() - words.text.trim_start().len();
                let cut = words.text[..start].chars().count();
                if !all.text.is_empty() && !words.text.trim().is_empty() {
                    all.text.push(' ');
                    all.looks.push(CharStyle::default());
                }
                all.text += &words.text[start..].replace('\n', " ");
                all.looks.extend(&words.looks[cut..]);
            }
        }
        all.text.truncate(all.text.trim_end().len());
        let head = format!("[^{name}]: ");
        let mut looks = vec![CharStyle::default(); head.chars().count()];
        looks.extend(all.looks);
        let text = head + &all.text;
        looks.truncate(text.chars().count());
        let id = self.wd.alloc_id();
        self.add(DocBlock::Paragraph {
            id,
            text,
            runs: encode_runs(&looks),
            props: ParaProps::default(),
        });
    }

    /// What can only be said once all of it was read.
    pub fn finish(&mut self, meta: &mut FlowMeta, setup: &mut PageSetup) {
        if let Some((font, half)) = self.styles.font_and_half {
            meta.default_font = font;
            meta.default_size_pt = (half / 2).clamp(6, 72) as u8;
            if half != u16::from(meta.default_size_pt) * 2 {
                self.set_sizes(half);
            }
        }
        // The spacing and alignment most of the text has are those of the document.
        if let Some((l, _)) = self.spacings.iter().max_by_key(|(l, n)| (**n, **l)) {
            meta.line_spacing = (*l as f32 / 100.0).clamp(0.8, 3.0);
        }
        if let Some((a, _)) = self.aligned.iter().enumerate().max_by_key(|(_, n)| **n)
            && self.aligned.iter().any(|n| *n > 0)
        {
            meta.align = a as u8;
        }
        for b in &mut self.wd.blocks {
            if let DocBlock::Paragraph { props, .. } = b {
                if props.align.is_none() && meta.align != 0 {
                    props.align = Some(0);
                }
                let same = |l: &f32| (l - meta.line_spacing).abs() < 0.01;
                props.line_spacing = props.line_spacing.filter(|l| !same(l));
            }
        }
        // Word keeps what a section is like at its end, the app where it begins.
        if let Some(first) = self.sections.first().filter(|_| !self.breaks.is_empty()) {
            setup.landscape = first.landscape;
            setup.columns = first.columns;
        }
        for (i, at) in self.breaks.iter().enumerate() {
            let (Some(from), Some(to)) = (self.sections.get(i), self.sections.get(i + 1)) else {
                continue;
            };
            if let Some(DocBlock::SectionBreak {
                next_page,
                landscape,
                columns,
                ..
            }) = self.wd.blocks.get_mut(*at)
            {
                *next_page = to.next_page;
                *landscape = (to.landscape != from.landscape).then_some(to.landscape);
                *columns = (to.columns != from.columns).then_some(to.columns);
            }
        }
        if self.revised {
            self.wd.track_changes = true;
            let lines = self.old.iter().map(|o| match o {
                Old::Text(t) => t.clone(),
                Old::Block(i) => {
                    let mut text = String::new();
                    if let Some(b) = self.wd.blocks.get(*i) {
                        b.flatten_into(&mut text, &mut Vec::new());
                    }
                    text
                }
            });
            self.wd.baseline_text = Some(lines.collect::<Vec<_>>().join("\n"));
        }
    }

    /// A document in 10.5 points: the app has whole points only, so its letters say it themselves.
    fn set_sizes(&mut self, half: u16) {
        for b in &mut self.wd.blocks {
            if let DocBlock::Paragraph {
                runs, text, props, ..
            } = b
                && props.heading_level == 0
                && !text.is_empty()
            {
                let mut looks = decode_runs(runs, text.chars().count());
                for l in looks.iter_mut().filter(|l| l.size_pt == 0) {
                    l.set_half_points(half);
                }
                *runs = encode_runs(&looks);
            }
        }
    }
}

fn form_tag<'a>(sdt: Node<'a, '_>) -> Option<&'a str> {
    let sdt = Some(sdt).filter(|n| named(*n, "sdt"))?;
    w(sdt, "sdtPr").and_then(|p| w(p, "tag")).and_then(w_val)
}

/// A field to fill in. Everything else in a content control is ordinary content: a table of
/// contents, a cover page, or paragraphs somebody put a frame around.
fn form_control(sdt: Node) -> Option<FormControlKind> {
    let pr = w(sdt, "sdtPr")?;
    let content = w(sdt, "sdtContent")?;
    let paragraphs = content.descendants().filter(|d| named(*d, "p")).count();
    let rich = |d: Node| {
        let name = d.tag_name().name();
        matches!(
            name,
            "tbl" | "drawing" | "pict" | "sdt" | "docPartObj" | "docPartList"
        )
    };
    if paragraphs > 1 || content.descendants().any(rich) || pr.children().any(rich) {
        return None;
    }
    let value: String = content
        .descendants()
        .filter(|d| named(*d, "t"))
        .filter_map(|t| t.text())
        .collect();
    let own = form_tag(sdt) == Some(OWN_FIELD);
    for c in pr.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "checkbox" => {
                let checked = on(c, "checked");
                let words = value.trim_matches(['☐', '☒', '☑', ' ']);
                // The app shows the name of the box only, so other words would be gone.
                return (own || words.is_empty()).then_some(FormControlKind::Checkbox { checked });
            }
            "dropDownList" | "comboBox" => {
                let items = c.children().filter(|i| named(*i, "listItem"));
                let words = |i: Node| {
                    attr(i, "displayText")
                        .or(attr(i, "value"))
                        .map(str::to_owned)
                };
                let mut options: Vec<String> = items.filter_map(words).collect();
                let at = options.iter().position(|o| *o == value);
                let selected = at.unwrap_or_else(|| {
                    options.insert(0, value.clone());
                    0
                });
                return Some(FormControlKind::Dropdown { options, selected });
            }
            "date" => {
                let full = attr(c, "fullDate").and_then(|d| d.get(..10));
                let iso_date = full.map_or(value, str::to_owned);
                return Some(FormControlKind::DatePicker { iso_date });
            }
            _ => {}
        }
    }
    let label = w(pr, "alias").and_then(w_val)?;
    if own {
        let empty = w(pr, "showingPlcHdr").is_some();
        return Some(FormControlKind::TextField {
            value: if empty { String::new() } else { value.clone() },
            placeholder: if empty { value } else { label.to_owned() },
        });
    }
    // As this app wrote them before.
    if let Some(b) = ["[x] ", "[ ] "].iter().find(|b| value.starts_with(**b)) {
        let checked = *b == "[x] ";
        return Some(FormControlKind::Checkbox { checked });
    }
    let value = value.strip_prefix(label)?.strip_prefix(": ")?.to_owned();
    Some(FormControlKind::TextField {
        value,
        placeholder: label.to_owned(),
    })
}

fn section(s: Node) -> Section {
    let size = w(s, "pgSz");
    let of = |n: Option<Node>, name: &str| n.and_then(|n| attr(n, name)?.parse::<f32>().ok());
    let wide = of(size, "w").unwrap_or(0.0) > of(size, "h").unwrap_or(0.0);
    Section {
        next_page: w(s, "type").and_then(w_val) != Some("continuous"),
        landscape: wide || size.and_then(|n| attr(n, "orient")) == Some("landscape"),
        columns: of(w(s, "cols"), "num").unwrap_or(1.0).clamp(1.0, 3.0) as u8,
    }
}

fn heights(merged: &[Vec<u8>], cols: usize) -> Vec<Vec<u8>> {
    let rows = merged.len();
    let mut out = vec![vec![1u8; cols]; rows];
    for c in 0..cols {
        let mut r = 0;
        while r < rows {
            let mut span = 1;
            if merged[r][c] == 1 {
                while r + span < rows && span < 255 && merged[r + span][c] == 2 {
                    out[r + span][c] = 0;
                    span += 1;
                }
                out[r][c] = span as u8;
            }
            r += span;
        }
    }
    out
}

/// Which of the app's tables has these lines.
fn lines_of(pr: Option<Node>) -> Option<DocTableStyle> {
    let pr = pr?;
    let Some(b) = w(pr, "tblBorders") else {
        let style = w(pr, "tblStyle").and_then(w_val);
        return (style == Some("TableGrid")).then_some(DocTableStyle::Grid);
    };
    let on = |side| w(b, side).is_some_and(|n| !matches!(w_val(n), Some("none" | "nil")));
    Some(
        match (on("top"), on("left"), on("insideH"), on("insideV")) {
            (false, false, false, false) => DocTableStyle::Plain,
            (_, true, _, true) => DocTableStyle::Grid,
            (_, false, true, false) => DocTableStyle::Lines,
            _ => DocTableStyle::Modern,
        },
    )
}

/// How a cell looks, by its own settings.
fn cell_look(pr: Option<Node>) -> crate::engine::wordcraft::CellLook {
    let fill = pr.and_then(|p| w(p, "shd")).and_then(|s| attr(s, "fill"));
    let fill = fill.and_then(parse_hex).map(|f| f & 0xFF_FFFF);
    crate::engine::wordcraft::CellLook {
        // White is what an uncoloured cell looks like, and the head's own shade is the table's.
        fill: fill
            .filter(|f| *f != 0xFF_FFFF && *f != 0xF2_F4F8)
            .map_or(0, |f| 0xFF00_0000 | f),
        valign: match pr.and_then(|p| w(p, "vAlign")).and_then(w_val) {
            Some("center") => 1,
            Some("bottom") => 2,
            _ => 0,
        },
        ..Default::default()
    }
}

/// The address in a `HYPERLINK "address"` field.
fn field_link(instr: &str) -> Option<String> {
    let rest = instr.trim().strip_prefix("HYPERLINK")?.trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_owned())
}

/// A letter by its number in a symbol font. With its font where Unicode has no name for it here.
pub(super) fn symbol<'a>(n: Node<'a, '_>) -> (char, Option<&'a str>) {
    const GREEK: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
    const SMALL: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
    let font = attr(n, "font");
    let code = attr(n, "char").and_then(|c| u32::from_str_radix(c, 16).ok());
    let code = code.unwrap_or(0xFFFD);
    let low = if (0xF000..0xF100).contains(&code) {
        code - 0xF000
    } else {
        code
    };
    let nth = |s: &str, first: u32| s.chars().nth((low - first) as usize);
    let known = match font {
        Some("Symbol") => match low {
            0x41..=0x5A => nth(GREEK, 0x41),
            0x61..=0x7A => nth(SMALL, 0x61),
            0xA3 => Some('≤'),
            0xA5 => Some('∞'),
            0xAE => Some('→'),
            0xB0 => Some('°'),
            0xB1 => Some('±'),
            0xB3 => Some('≥'),
            0xB4 => Some('×'),
            0xB7 => Some('•'),
            0xB9 => Some('≠'),
            0xBB => Some('≈'),
            0xE5 => Some('∑'),
            0xF2 => Some('∫'),
            0x20..=0x3F => char::from_u32(low),
            _ => None,
        },
        Some("Wingdings") => match low {
            0x4A => Some('☺'),
            0x4C => Some('☹'),
            0x6C => Some('●'),
            0x6E => Some('■'),
            0x6F | 0xA8 => Some('☐'),
            0xA7 => Some('▪'),
            0xD8 => Some('➢'),
            0xDF => Some('←'),
            0xE0 | 0xE8 => Some('→'),
            0xFB | 0xFD => Some(if low == 0xFB { '✗' } else { '☒' }),
            0xFC => Some('✓'),
            0xFE => Some('☑'),
            _ => None,
        },
        _ => None,
    };
    match known {
        Some(c) => (c, None),
        None => (char::from_u32(code).unwrap_or('\u{FFFD}'), font),
    }
}

// ---- links in the text -------------------------------------------------------------------------

/// `0563C1`, as Word has them.
pub(super) const LINK_BLUE: u32 = 0xFF05_63C1;

/// The address as it stands in `[words](address)`. Nothing that runs something.
pub(super) fn link_target(url: &str) -> Option<String> {
    let url = url.trim();
    let scheme = url.split_once(':')?.0;
    let fine = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && (scheme.chars()).all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let runs = ["javascript", "vbscript", "data"];
    if !fine || runs.iter().any(|r| scheme.eq_ignore_ascii_case(r)) {
        return None;
    }
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            ')' => out.push_str("%29"),
            c if c.is_whitespace() => out.push_str("%20"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

fn balanced(label: &str) -> bool {
    let mut open = 0i32;
    for c in label.chars() {
        open += i32::from(c == '[') - i32::from(c == ']');
        if open < 0 {
            return false;
        }
    }
    open == 0
}

/// How many bytes at the start of `text` are a web address without words of its own.
pub(super) fn bare_link(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|s| text.starts_with(s))?;
    let end = text.find(|c: char| c.is_whitespace() || "<>\"[]".contains(c));
    let url = &text[..end.unwrap_or(text.len())];
    let mut url = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '”']);
    // A bracket that began before the address ends after it.
    while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
        url = &url[..url.len() - 1];
    }
    (url.len() > scheme.len()).then_some(url.len())
}

/// The words and the address of `[words](address)` at the start of `text`, and where it ends.
pub(super) fn marked_link(text: &str) -> Option<(&str, &str, usize)> {
    let mut open = 0;
    let mut close = None;
    for (i, c) in text.char_indices().take(4000) {
        match c {
            '[' => open += 1,
            ']' if open == 1 => {
                close = Some(i);
                break;
            }
            ']' => open -= 1,
            '\n' => return None,
            _ => {}
        }
        if open == 0 {
            return None;
        }
    }
    let close = close?;
    let rest = text[close + 1..].strip_prefix('(')?;
    let url = &rest[..rest.find([')', '\n'])?];
    let valid = rest[url.len()..].starts_with(')') && link_target(url).as_deref() == Some(url);
    let label = &text[1..close];
    (valid && !label.is_empty() && !label.starts_with('^')).then_some((
        label,
        url,
        close + 1 + 1 + url.len() + 1,
    ))
}
