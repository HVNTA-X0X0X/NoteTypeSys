//! Text documents as PDF, set like a book: the document's own fonts, real letter widths, justified
//! lines, tables whose cells wrap, formulas and charts as shapes, footnotes at the foot of the page,
//! links and bookmarks.

use lopdf::{Document, Object, ObjectId, Stream, dictionary};

use super::*;
use crate::engine::pdf_compliance::{self, PdfAMeta, StructRole, StructTree};
use crate::engine::pdf_type::{Letters, Look, Set};

/// Accessibility and archival compliance options for text document PDF export.
#[derive(Clone, Debug)]
pub struct PdfExportOptions {
    /// Emit `/StructTreeRoot`, `/MarkInfo << /Marked true >>`, `/Lang`, `/ParentTree`,
    /// `/Tabs /S`, and `BDC`/`EMC` marked-content tags for screen readers.
    pub tagged: bool,
    /// Emit PDF/A-2b archival compliance metadata (uncompressed XMP with `pdfaid:part=2`
    /// and `pdfaid:conformance=B`, embedded sRGB ICC v2.1 `/OutputIntents`, trailer `/ID`,
    /// matching `/Info` dates). Implies `tagged`.
    pub pdf_a: bool,
    /// Optional BCP-47 language tag (defaults to `"en"`).
    pub lang: Option<String>,
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            tagged: true,
            pdf_a: false,
            lang: None,
        }
    }
}

#[path = "pdf_export/objects.rs"]
mod objects;
#[path = "pdf_export/paragraph.rs"]
mod paragraph;

use paragraph::Line;

const MM: f32 = 72.0 / 25.4;
/// Between two columns.
const GAP: f32 = 18.0;
const GREY: [u8; 3] = [115, 115, 118];
const NOTE_PT: f32 = 8.5;
/// Space above the first footnote, with its line.
const NOTE_TOP: f32 = 12.0;

/// How a piece of text is drawn.
#[derive(Clone, PartialEq)]
struct Ink {
    look: Look,
    size: f32,
    color: [u8; 3],
    /// Highlight, 0 for none.
    bg: u32,
    underline: bool,
    strike: bool,
    /// The kind of line below, and whether two go through.
    line: u8,
    twice: bool,
    /// Above the line, for exponents.
    rise: f32,
    spacing: f32,
    /// Opens this address.
    link: Option<std::rc::Rc<str>>,
}

/// The paper of a section, in points from the top left.
#[derive(Clone)]
struct Paper {
    w: f32,
    h: f32,
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
    columns: usize,
}

impl Paper {
    fn of(setup: &PageSetup) -> Self {
        let (w, h) = setup.paper_mm();
        let m = setup.safe_margins_mm();
        Self {
            w: w * MM,
            h: h * MM,
            top: m[0] * MM,
            right: m[1] * MM,
            bottom: m[2] * MM,
            left: m[3] * MM,
            columns: setup.columns() as usize,
        }
    }

    fn body(&self) -> f32 {
        (self.w - self.left - self.right).max(100.0)
    }

    fn column(&self) -> f32 {
        let n = self.columns.max(1) as f32;
        ((self.body() - GAP * (n - 1.0)) / n).max(60.0)
    }

    /// Height that text can fill.
    fn tall(&self) -> f32 {
        self.h - self.top - self.bottom
    }
}

struct Sheet {
    paper: Paper,
    ops: String,
    /// Footnotes on this page and their height together.
    notes: Vec<(String, Vec<Line>)>,
    notes_h: f32,
    /// Lowest place that is used, so notes never cover text of an earlier column.
    deepest: f32,
    /// Left, bottom, right, top, and where it leads.
    links: Vec<([f32; 4], std::rc::Rc<str>)>,
    /// Next marked-content ID (`MCID`) for Tagged PDF on this page.
    mcid_next: i64,
}

struct Picture {
    key: String,
    size: (u32, u32),
    data: Vec<u8>,
    /// Kept as the JPEG it was, grey or in colour.
    jpeg: Option<bool>,
}

struct Writer<'a> {
    letters: Letters,
    inks: Vec<Ink>,
    sheets: Vec<Sheet>,
    pictures: Vec<Picture>,
    marks: Vec<(u8, String, usize, f32)>,
    column: usize,
    /// How far down the column text goes.
    y: f32,
    line_no: usize,
    notes: BTreeMap<String, String>,
    options: PdfExportOptions,
    tags: StructTree,
    open_list: Option<usize>,
    meta: &'a FlowMeta,
    setup: &'a PageSetup,
    words: &'a WordDocumentData,
    assets: &'a NotebookAssets,
}

fn rgb(c: [u8; 3]) -> String {
    let c = c.map(|v| f32::from(v) / 255.0);
    format!("{:.3} {:.3} {:.3}", c[0], c[1], c[2])
}

/// A colour as if it was painted this thinly on white.
fn thin(c: [u8; 3], a: f32) -> [u8; 3] {
    c.map(|v| (255.0 - (255.0 - f32::from(v)) * a).round() as u8)
}

/// Writes a text document as a tagged PDF.
pub fn export_text_document_pdf(
    title: &str,
    text: &str,
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &WordDocumentData,
    assets: &NotebookAssets,
) -> Vec<u8> {
    export_text_document_pdf_with_options(
        title,
        text,
        meta,
        setup,
        word_data,
        assets,
        &PdfExportOptions::default(),
    )
}

/// Writes a text document as a PDF with explicit Tagged PDF and PDF/A-2b options.
pub fn export_text_document_pdf_with_options(
    title: &str,
    text: &str,
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &WordDocumentData,
    assets: &NotebookAssets,
    options: &PdfExportOptions,
) -> Vec<u8> {
    let mut options = options.clone();
    if options.pdf_a {
        options.tagged = true;
    }
    // Documents from before there were blocks.
    let old: Vec<DocBlock>;
    let blocks = if word_data.blocks.is_empty() {
        let lines = text.split('\n').enumerate().map(|(i, line)| {
            let id = i as u32;
            if line.contains('\x0C') || line.starts_with("──────────") {
                return DocBlock::PageBreak { id };
            }
            DocBlock::Paragraph {
                id,
                text: line.to_owned(),
                runs: Vec::new(),
                props: word_data.para_props.get(&i).cloned().unwrap_or_default(),
            }
        });
        let tables = word_data.tables.iter().cloned().map(DocBlock::Table);
        old = lines.chain(tables).collect();
        &old
    } else {
        &word_data.blocks
    };
    let mut w = Writer {
        letters: Letters::default(),
        inks: Vec::new(),
        sheets: Vec::new(),
        pictures: Vec::new(),
        marks: Vec::new(),
        column: 0,
        y: 0.0,
        line_no: 0,
        notes: collect_footnote_defs(blocks),
        options,
        tags: StructTree::default(),
        open_list: None,
        meta,
        setup,
        words: word_data,
        assets,
    };
    w.sheet(Paper::of(setup));
    let mut formulas = 0;
    for (i, block) in blocks.iter().enumerate() {
        w.block(block, blocks.get(i + 1), &mut formulas);
    }
    w.finish(title)
}

impl Writer<'_> {
    fn sheet(&mut self, paper: Paper) {
        self.y = paper.top;
        self.column = 0;
        self.sheets.push(Sheet {
            deepest: paper.top,
            paper,
            ops: String::with_capacity(4096),
            notes: Vec::new(),
            notes_h: 0.0,
            links: Vec::new(),
            mcid_next: 0,
        });
    }

    fn begin_mcid(&mut self, role: StructRole, elem: usize) -> Option<i64> {
        let page_idx = self.sheets.len().checked_sub(1)?;
        self.begin_mcid_on(page_idx, role, elem)
    }

    fn begin_mcid_on(&mut self, page_idx: usize, role: StructRole, elem: usize) -> Option<i64> {
        if !self.options.tagged {
            return None;
        }
        let page = self.sheets.last_mut()?;
        let mcid = page.mcid_next;
        page.mcid_next += 1;
        let _ = writeln!(page.ops, "/{} <</MCID {mcid}>> BDC", role.pdf_name());
        self.tags.add_mcid(elem, page_idx, mcid);
        Some(mcid)
    }

    fn end_mcid(&mut self, opened: Option<i64>) {
        if opened.is_some() {
            self.page().ops.push_str("EMC\n");
        }
    }

    fn begin_artifact(&mut self) {
        if self.options.tagged {
            self.page().ops.push_str("/Artifact BMC\n");
        }
    }

    fn end_artifact(&mut self) {
        if self.options.tagged {
            self.page().ops.push_str("EMC\n");
        }
    }

    fn page(&mut self) -> &mut Sheet {
        let last = self.sheets.len() - 1;
        &mut self.sheets[last]
    }

    fn paper(&self) -> &Paper {
        &self.sheets[self.sheets.len() - 1].paper
    }

    /// Left edge and width of the column.
    fn span(&self) -> (f32, f32) {
        let p = self.paper();
        let w = p.column();
        (p.left + self.column as f32 * (w + GAP), w)
    }

    /// Space left in the column.
    fn room(&self) -> f32 {
        let s = &self.sheets[self.sheets.len() - 1];
        s.paper.h - s.paper.bottom - s.notes_h - self.y
    }

    fn at_top(&self) -> bool {
        self.y <= self.paper().top + 0.01
    }

    /// On to the next column or page.
    fn next(&mut self) {
        let paper = self.paper().clone();
        if self.column + 1 < paper.columns {
            self.column += 1;
            self.y = paper.top;
        } else {
            self.sheet(paper);
        }
    }

    fn need(&mut self, height: f32) {
        if height > self.room() && !self.at_top() {
            self.next();
        }
    }

    fn down(&mut self, by: f32) {
        self.y += by;
        let y = self.y;
        let page = self.page();
        page.deepest = page.deepest.max(y);
    }

    fn ink(&mut self, ink: Ink) -> usize {
        let known = self.inks.iter().rposition(|i| *i == ink);
        known.unwrap_or_else(|| {
            self.inks.push(ink);
            self.inks.len() - 1
        })
    }

    /// The document's font in one style.
    fn plain(&self, size: f32, bold: bool, italic: bool, color: [u8; 3]) -> Ink {
        Ink {
            look: Look {
                font: self.meta.default_font,
                bold,
                italic,
            },
            size,
            color,
            bg: 0,
            underline: false,
            strike: false,
            line: 0,
            twice: false,
            rise: 0.0,
            spacing: 0.0,
            link: None,
        }
    }

    fn rect(&mut self, [x, y, w, h]: [f32; 4], color: [u8; 3]) {
        let page = self.page();
        let y = page.paper.h - y - h;
        let _ = writeln!(
            page.ops,
            "{} rg {x:.2} {y:.2} {w:.2} {h:.2} re f",
            rgb(color)
        );
    }

    /// A box with round corners, filled, outlined or both.
    fn round(
        &mut self,
        [x, y, w, h]: [f32; 4],
        r: f32,
        fill: Option<[u8; 3]>,
        line: Option<([u8; 3], f32)>,
    ) {
        let page = self.page();
        let (b, t) = (page.paper.h - y - h, page.paper.h - y);
        let (l, rt) = (x, x + w);
        let r = r.min(w / 2.0).min(h / 2.0);
        // The usual distance for a quarter of a circle.
        let k = r * 0.4477;
        if let Some(c) = fill {
            let _ = write!(page.ops, "{} rg ", rgb(c));
        }
        if let Some((c, thick)) = line {
            let _ = write!(page.ops, "{} RG {thick:.2} w ", rgb(c));
        }
        let _ = write!(
            page.ops,
            "{:.2} {b:.2} m {:.2} {b:.2} l {:.2} {b:.2} {rt:.2} {:.2} {rt:.2} {:.2} c \
             {rt:.2} {:.2} l {rt:.2} {:.2} {:.2} {t:.2} {:.2} {t:.2} c \
             {:.2} {t:.2} l {:.2} {t:.2} {l:.2} {:.2} {l:.2} {:.2} c \
             {l:.2} {:.2} l {l:.2} {:.2} {:.2} {b:.2} {:.2} {b:.2} c h ",
            l + r,
            rt - r,
            rt - k,
            b + k,
            b + r,
            t - r,
            t - k,
            rt - k,
            rt - r,
            l + r,
            l + k,
            t - k,
            t - r,
            b + r,
            b + k,
            l + k,
            l + r,
        );
        page.ops.push_str(match (fill, line) {
            (Some(_), Some(_)) => "B\n",
            (Some(_), None) => "f\n",
            _ => "S\n",
        });
    }

    fn rule(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, color: [u8; 3]) {
        let page = self.page();
        let h = page.paper.h;
        let _ = writeln!(
            page.ops,
            "{} RG {thick:.2} w {:.2} {:.2} m {:.2} {:.2} l S",
            rgb(color),
            a.0,
            h - a.1,
            b.0,
            h - b.1
        );
    }

    /// One line of text on its baseline. `anchor` is 0 for text that begins at `x`, 0.5 for text
    /// around it and 1 for text that ends there.
    fn label(&mut self, text: &str, (x, y): (f32, f32), anchor: f32, ink: &Ink) {
        let set = self.letters.set(text, ink.look);
        let x = x - Letters::width(&set, ink.size, ink.spacing) * anchor;
        let last = self.sheets.len() - 1;
        let page = &mut self.sheets[last];
        let _ = write!(page.ops, "{} rg ", rgb(ink.color));
        let at = (x, page.paper.h - y);
        self.letters
            .draw(&mut page.ops, &set, at, ink.size, ink.spacing);
    }

    /// Draws a laid out line whose top is at `y`.
    fn line(&mut self, line: &Line, x: f32, y: f32) {
        let last = self.sheets.len() - 1;
        let page = &mut self.sheets[last];
        let base = page.paper.h - y - line.base;
        for run in &line.runs {
            let ink = &self.inks[run.ink];
            let (l, w) = (x + run.x, run.width);
            if ink.bg != 0 {
                let _ = writeln!(
                    page.ops,
                    "{} rg {l:.2} {:.2} {w:.2} {:.2} re f",
                    rgb(u32_rgb(ink.bg)),
                    base + ink.rise - ink.size * 0.24,
                    ink.size * 1.2
                );
            }
        }
        for run in &line.runs {
            let ink = &self.inks[run.ink];
            let (l, w, at) = (x + run.x, run.width, base + ink.rise);
            let _ = write!(page.ops, "{} rg ", rgb(ink.color));
            self.letters
                .draw(&mut page.ops, &run.set, (l, at), ink.size, ink.spacing);
            let thick = (ink.size / 16.0).max(0.4);
            let mut rule = |up: f32| {
                let _ = writeln!(page.ops, "{l:.2} {:.2} {w:.2} {thick:.2} re f", at + up);
            };
            let low = -ink.size * 0.13;
            if ink.underline && matches!(ink.line, 0 | 1) {
                rule(low - thick / 2.0);
            }
            if ink.underline && ink.line == 1 {
                rule(low - thick * 2.5);
            }
            if ink.strike && ink.twice {
                rule(ink.size * 0.26 - thick);
                rule(ink.size * 0.26 + thick);
            } else if ink.strike {
                rule(ink.size * 0.26);
            }
            if ink.underline && ink.line > 1 {
                let y = at + low - thick / 2.0;
                let pen = match ink.line {
                    2 => format!("1 J [0 {:.2}] 0 d", thick * 3.0),
                    3 => format!("[{:.2} {:.2}] 0 d", thick * 5.0, thick * 3.0),
                    _ => String::new(),
                };
                let wide = if ink.line == 5 { thick * 2.2 } else { thick };
                let _ = write!(
                    page.ops,
                    "q {} RG {wide:.2} w {pen} {l:.2} {y:.2} m ",
                    rgb(ink.color)
                );
                if ink.line == 4 {
                    let step = thick * 2.4;
                    let n = (w / step).ceil().max(1.0) as usize;
                    for i in 1..=n {
                        let up = if i % 2 == 0 { -thick } else { thick };
                        let x = (l + step * i as f32).min(l + w);
                        let _ = write!(page.ops, "{x:.2} {:.2} l ", y + up);
                    }
                } else {
                    let _ = write!(page.ops, "{:.2} {y:.2} l ", l + w);
                }
                page.ops.push_str("S Q\n");
            }
            if let Some(to) = &ink.link {
                let area = [l, at - ink.size * 0.25, l + w, at + ink.size * 0.9];
                match page.links.last_mut() {
                    // Words of the same link on the same line.
                    Some((before, same)) if same == to && (before[1] - area[1]).abs() < 0.5 => {
                        before[2] = area[2];
                    }
                    _ => page.links.push((area, to.clone())),
                }
            }
        }
    }

    fn finish(mut self, title: &str) -> Vec<u8> {
        let count = self.sheets.len();
        let today = crate::i18n::when::on_paper(chrono::Local::now().date_naive());
        let mut sheets = std::mem::take(&mut self.sheets);
        let mut pages = Vec::with_capacity(count);
        for (i, sheet) in sheets.drain(..).enumerate() {
            pages.push(self.around(sheet, i, count, title, &today));
        }
        let mut doc = Document::with_version("1.7");
        let tree = doc.new_object_id();
        let mut pictures = lopdf::Dictionary::new();
        for (i, p) in self.pictures.into_iter().enumerate() {
            let mut dict = dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => i64::from(p.size.0),
                "Height" => i64::from(p.size.1),
                "BitsPerComponent" => 8,
                "ColorSpace" => if p.jpeg == Some(true) { "DeviceGray" } else { "DeviceRGB" },
            };
            let filter = if p.jpeg.is_some() {
                "DCTDecode"
            } else {
                "FlateDecode"
            };
            dict.set("Filter", filter);
            let mut stream = Stream::new(dict, p.data);
            stream.allows_compression = false;
            pictures.set(format!("P{i}"), doc.add_object(stream));
        }
        let fonts = self.letters.finish(&mut doc);
        let resources = doc.add_object(dictionary! { "Font" => fonts, "XObject" => pictures });
        let mut kids: Vec<ObjectId> = Vec::with_capacity(count);
        let mut page_annot_ids: Vec<Vec<ObjectId>> = Vec::with_capacity(count);
        for page in &pages {
            let mut ops = Stream::new(lopdf::Dictionary::new(), page.ops.as_bytes().to_vec());
            let _ = ops.compress();
            let ops = doc.add_object(ops);
            let mut dict = dictionary! {
                "Type" => "Page",
                "Parent" => tree,
                "MediaBox" => vec![0.into(), 0.into(), page.paper.w.into(), page.paper.h.into()],
                "Resources" => resources,
                "Contents" => ops,
            };
            let mut annot_ids = Vec::with_capacity(page.links.len());
            let links: Vec<Object> = page
                .links
                .iter()
                .map(|(area, to)| {
                    let annot_id = doc.add_object(dictionary! {
                        "Type" => "Annot",
                        "Subtype" => "Link",
                        "Rect" => area.iter().map(|v| Object::from(*v)).collect::<Vec<_>>(),
                        "Border" => vec![0.into(), 0.into(), 0.into()],
                        // Print flag (bit 3) is required by PDF/A-2b.
                        "F" => 4,
                        "A" => dictionary! {
                            "S" => "URI",
                            "URI" => Object::string_literal(to.as_bytes()),
                        },
                    });
                    annot_ids.push(annot_id);
                    Object::Reference(annot_id)
                })
                .collect();
            if !links.is_empty() {
                dict.set("Annots", links);
            }
            page_annot_ids.push(annot_ids);
            kids.push(doc.add_object(dict));
        }
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => tree };
        if let Some(outline) = bookmarks(&mut doc, &self.marks, &kids) {
            catalog.set("Outlines", outline);
        }
        doc.objects.insert(
            tree,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => count as i64,
                "Kids" => kids.iter().copied().map(Object::from).collect::<Vec<_>>(),
            }),
        );
        let catalog = doc.add_object(catalog);
        doc.trailer.set("Root", catalog);
        let mut info = dictionary! {
            "Title" => lopdf::text_string(title),
            "Producer" => Object::string_literal("NoteTypeSys"),
        };
        let about = &self.words.about;
        for (key, value) in [
            ("Author", &about.author),
            ("Subject", &about.subject),
            ("Keywords", &about.keywords),
        ] {
            if !value.trim().is_empty() {
                info.set(key, lopdf::text_string(value.trim()));
            }
        }
        let info = doc.add_object(info);
        doc.trailer.set("Info", info);
        let lang = self
            .options
            .lang
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("en")
            .to_owned();
        if self.options.tagged {
            for (page_idx, annots) in page_annot_ids.iter().enumerate() {
                for annot_idx in 0..annots.len() {
                    let link_elem = self.tags.add_elem(self.tags.root(), StructRole::Link, None);
                    self.tags.add_annot_objr(link_elem, page_idx, annot_idx);
                }
            }
            pdf_compliance::write_struct_tree(
                &mut doc,
                catalog,
                &kids,
                &page_annot_ids,
                &lang,
                &self.tags,
            );
        }
        if self.options.pdf_a {
            let meta = PdfAMeta {
                title,
                author: about.author.trim(),
                subject: about.subject.trim(),
                keywords: about.keywords.trim(),
                producer: "NoteTypeSys",
                creator_tool: concat!("NoteTypeSys ", env!("CARGO_PKG_VERSION")),
                lang: &lang,
                timestamp_utc: chrono::Utc::now(),
            };
            let seed = pages.first().map_or(&[][..], |p| p.ops.as_bytes());
            let _ = pdf_compliance::apply_pdfa_2b(&mut doc, catalog, info, &meta, seed);
        }
        let mut out = Vec::new();
        let _ = doc.save_to(&mut out);
        out
    }

    /// Everything around the text: watermark, frame, header, footer and footnotes.
    fn around(&mut self, sheet: Sheet, i: usize, count: usize, title: &str, today: &str) -> Sheet {
        let Paper {
            w,
            h,
            top,
            right,
            bottom,
            left,
            ..
        } = sheet.paper;
        let text = sheet.ops;
        let notes = sheet.notes;
        let mcid_next = sheet.mcid_next;
        self.sheets = vec![Sheet {
            ops: String::with_capacity(text.len() + 512),
            notes: Vec::new(),
            mcid_next,
            ..sheet
        }];
        self.begin_artifact();
        let mark = self.setup.watermark.trim().to_owned();
        if !mark.is_empty() {
            let ink = self.plain((w * 0.11).clamp(28.0, 64.0), true, false, [232; 3]);
            self.label(&mark, (w / 2.0, h / 2.0), 0.5, &ink);
        }
        for (inset, thick) in match self.setup.page_border {
            0 => &[][..],
            1 => &[(24.0, 0.6)],
            2 => &[(24.0, 1.6)],
            _ => &[(22.0, 0.6), (25.0, 0.6)],
        } {
            let all = [*inset, *inset, w - 2.0 * inset, h - 2.0 * inset];
            self.round(all, 3.0, None, Some(([125; 3], *thick)));
        }
        let ink = self.plain(9.0, false, false, GREY);
        let header = self.setup.header_for_page(i + 1).to_owned();
        let footer = self.setup.footer_for_page(i + 1).to_owned();
        for (text, y) in [(header, top * 0.55), (footer, h - bottom * 0.45)] {
            let text = PageSetup::expand(&text, i + 1, count, title, today);
            // With tabs, as in Word: left, middle and right.
            let parts: Vec<&str> = text.trim_end().splitn(3, '\t').collect();
            let places = [(left, 0.0), (w / 2.0, 0.5), (w - right, 1.0)];
            for (part, (x, anchor)) in parts.into_iter().zip(places) {
                if !part.trim().is_empty() {
                    self.label(part.trim(), (x, y), anchor, &ink);
                }
            }
        }
        self.end_artifact();
        if !notes.is_empty() {
            let height: f32 = notes.iter().flat_map(|n| &n.1).map(|l| l.height).sum();
            let mut y = h - bottom - height;
            self.begin_artifact();
            self.rule((left, y - 4.0), (left + 110.0, y - 4.0), 0.5, [140; 3]);
            self.end_artifact();
            for (_, lines) in &notes {
                let note_elem = self.tags.add_elem(self.tags.root(), StructRole::Note, None);
                let mc = self.begin_mcid_on(i, StructRole::Note, note_elem);
                for line in lines {
                    self.line(line, left, y);
                    y += line.height;
                }
                self.end_mcid(mc);
            }
        }
        self.page().ops.push_str(&text);
        let mut done = std::mem::take(&mut self.sheets);
        done.remove(0)
    }
}

/// The headings as a tree beside the pages.
fn bookmarks(
    doc: &mut Document,
    marks: &[(u8, String, usize, f32)],
    pages: &[ObjectId],
) -> Option<ObjectId> {
    if marks.is_empty() {
        return None;
    }
    let root = doc.new_object_id();
    let ids: Vec<ObjectId> = marks.iter().map(|_| doc.new_object_id()).collect();
    // The nearest heading above that is higher.
    let above: Vec<Option<usize>> = (0..marks.len())
        .map(|i| (0..i).rev().find(|j| marks[*j].0 < marks[i].0))
        .collect();
    let children = |of: Option<usize>| -> Vec<usize> {
        (0..marks.len()).filter(|i| above[*i] == of).collect()
    };
    let family = |dict: &mut lopdf::Dictionary, list: &[usize]| {
        if let (Some(a), Some(b)) = (list.first(), list.last()) {
            dict.set("First", ids[*a]);
            dict.set("Last", ids[*b]);
            dict.set("Count", list.len() as i64);
        }
    };
    for (i, (_, text, page, y)) in marks.iter().enumerate() {
        let beside = children(above[i]);
        let at = beside.iter().position(|j| *j == i).unwrap_or(0);
        let mut dict = dictionary! {
            "Title" => lopdf::text_string(text),
            "Parent" => above[i].map_or(root, |p| ids[p]),
            "Dest" => vec![pages[*page].into(), "XYZ".into(), 0.into(), (*y).into(), 0.into()],
        };
        if at > 0 {
            dict.set("Prev", ids[beside[at - 1]]);
        }
        if let Some(next) = beside.get(at + 1) {
            dict.set("Next", ids[*next]);
        }
        family(&mut dict, &children(Some(i)));
        doc.objects.insert(ids[i], Object::Dictionary(dict));
    }
    let mut dict = dictionary! { "Type" => "Outlines" };
    family(&mut dict, &children(None));
    doc.objects.insert(root, Object::Dictionary(dict));
    Some(root)
}

#[cfg(test)]
#[path = "pdf_export/tests.rs"]
mod tests;
