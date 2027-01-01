//! Xournal++ (`.xopp`) and Xournal (`.xoj`) documents, both ways.
//!
//! Reads the gzipped, plain XML and zipped forms: ink with its true width at every point, fills and
//! dashes, text, links, pictures, LaTeX formulas, layers, and the PDF or pictures behind the pages.
//! Writes all of that back; shapes, sticky notes and markups become ink and text there.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::Compression;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use roxmltree::Node;
use uuid::Uuid;

use crate::model::archive::NotebookAssets;
use crate::model::document::{CoverStyle, Notebook, Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{
    DashStyle, HatchPattern, HyperlinkTarget, PageHyperlink, PageImage, PenTool, RgbaColor, Stroke,
    StrokeSample, TextAlign, TextBox, TextMarkupKind, VectorShape,
};
use crate::model::layers::DocLayer;

use super::text_outline::{self, PAD_MM, Style};

/// Largest unpacked document text.
const MAX_XML: u64 = 512 * 1024 * 1024;
pub(super) const PT_TO_MM: f32 = 25.4 / 72.0;
pub(super) const MM_TO_PT: f32 = 72.0 / 25.4;

fn parse_xopp_color(raw: Option<&str>) -> RgbaColor {
    let Some(s) = raw.map(str::trim) else {
        return RgbaColor::rgb(20, 22, 26);
    };
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 8
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            return RgbaColor::new(
                ((v >> 24) & 0xFF) as u8,
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            );
        }
        if hex.len() == 6
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            return RgbaColor::rgb(
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            );
        }
    }
    match s.to_ascii_lowercase().as_str() {
        "black" => RgbaColor::rgb(20, 22, 26),
        "blue" => RgbaColor::rgb(0, 102, 255),
        "red" => RgbaColor::rgb(225, 36, 36),
        "green" => RgbaColor::rgb(0, 168, 84),
        "gray" | "grey" => RgbaColor::rgb(128, 128, 134),
        "lightblue" => RgbaColor::rgb(96, 178, 255),
        "lightgreen" => RgbaColor::rgb(100, 220, 130),
        "magenta" => RgbaColor::rgb(214, 51, 132),
        "orange" => RgbaColor::rgb(255, 132, 0),
        "yellow" => RgbaColor::rgb(255, 220, 0),
        "white" => RgbaColor::rgb(255, 255, 255),
        _ => RgbaColor::rgb(20, 22, 26),
    }
}

pub(super) fn template_from_xopp_style(style: Option<&str>) -> PaperTemplate {
    match style.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "lined" | "ruled" => PaperTemplate::RuledWide,
        "graph" => PaperTemplate::Grid,
        "dotted" => PaperTemplate::Dotted,
        "isograph" | "isodotted" => PaperTemplate::Isometric,
        "staves" => PaperTemplate::MusicStaff,
        _ => PaperTemplate::Blank,
    }
}

pub(super) fn xopp_style_from_template(t: PaperTemplate) -> &'static str {
    match t {
        PaperTemplate::RuledWide | PaperTemplate::RuledNarrow | PaperTemplate::LegalPad => "ruled",
        PaperTemplate::Grid | PaperTemplate::Ledger => "graph",
        PaperTemplate::Dotted | PaperTemplate::DottedFive | PaperTemplate::DottedSeven => "dotted",
        PaperTemplate::Isometric => "isograph",
        PaperTemplate::MusicStaff => "staves",
        _ => "plain",
    }
}

fn theme_from_color(raw: Option<&str>) -> PaperTheme {
    // Page colours have their own names: pastels, not the pen colours.
    let c = match raw.map(str::trim) {
        None | Some("white") => return PaperTheme::White,
        Some("blue") => RgbaColor::rgb(160, 232, 255),
        Some("pink") => RgbaColor::rgb(255, 192, 212),
        Some("green") => RgbaColor::rgb(128, 255, 192),
        Some("orange") => RgbaColor::rgb(255, 192, 128),
        Some("yellow") => RgbaColor::rgb(255, 255, 128),
        named => parse_xopp_color(named),
    };
    match (c.r, c.g, c.b) {
        (255, 255, 255) => PaperTheme::White,
        (0x1c, 0x1c, 0x20) => PaperTheme::Dark,
        (0xfb, 0xf6, 0xe9) => PaperTheme::Cream,
        _ => {
            let dark = u32::from(c.r) * 299 + u32::from(c.g) * 587 + u32::from(c.b) * 114 < 110_000;
            let ink = if dark { 236 } else { 24 };
            PaperTheme::Custom {
                background: RgbaColor::rgb(c.r, c.g, c.b),
                foreground: RgbaColor::rgb(ink, ink, ink),
            }
        }
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Largest companion PDF or picture, and largest unpacked archive entry, that is read.
const MAX_FILE: u64 = 512 * 1024 * 1024;

/// Where the PDF and pictures an `.xopp` refers to are looked up.
enum SideFiles {
    /// The `.xopp` file itself: companions sit beside it.
    Beside(PathBuf),
    /// The zipped form carries its attachments.
    Packed(HashMap<String, Vec<u8>>),
}

impl SideFiles {
    fn read(&self, domain: &str, name: &str) -> Option<Vec<u8>> {
        match self {
            Self::Packed(files) => files.get(name.trim_start_matches("./")).cloned(),
            Self::Beside(document) => {
                let folder = document.parent()?;
                if domain == "attach" {
                    let own = document.file_name()?.to_str()?;
                    return read_file(&folder.join(format!("{own}.{}", file_name_of(name))));
                }
                // A network path would make Windows sign in to whatever server the file names.
                let slash = |c: char| c == '/' || c == '\\';
                let network = name.starts_with(slash) && name[1..].starts_with(slash);
                if !network
                    && !name.contains("://")
                    && let Some(bytes) = read_file(&folder.join(name))
                {
                    return Some(bytes);
                }
                // The note was moved together with its PDF: try beside it.
                read_file(&folder.join(file_name_of(name)))
            }
        }
    }
}

fn file_name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= MAX_FILE)
        .then(|| std::fs::read(path).ok())
        .flatten()
}

fn attr_f32(node: Node, name: &str) -> Option<f32> {
    node.attribute(name)?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn numbers(text: Option<&str>) -> Vec<f32> {
    text.unwrap_or("")
        .split_whitespace()
        .filter_map(|t| t.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

/// A placement read from `matrix="xx yx xy yy x y"` for something `w` by `h` points: the unturned
/// box in mm `(x, y, width, height)` and its clockwise turn in degrees.
fn placed_by_matrix(m: &[f32], w: f32, h: f32) -> Option<(f32, f32, f32, f32, f32)> {
    let &[xx, yx, xy, yy, x, y] = m else {
        return None;
    };
    let (width, height) = (w * xx.hypot(yx), h * xy.hypot(yy));
    let centre = (x + (xx * w + xy * h) / 2.0, y + (yx * w + yy * h) / 2.0);
    Some((
        (centre.0 - width / 2.0) * PT_TO_MM,
        (centre.1 - height / 2.0) * PT_TO_MM,
        width * PT_TO_MM,
        height * PT_TO_MM,
        yx.atan2(xx).to_degrees(),
    ))
}

/// PNG or JPEG bytes the app can keep, converting other formats, with the size in pixels.
fn usable_picture(bytes: Vec<u8>) -> Option<(Vec<u8>, u32, u32)> {
    use image::ImageFormat::{Jpeg, Png};
    let format = image::guess_format(&bytes).ok()?;
    if matches!(format, Png | Jpeg) {
        let (w, h) = image::ImageReader::with_format(Cursor::new(&bytes), format)
            .into_dimensions()
            .ok()?;
        return Some((bytes, w, h));
    }
    let picture = image::load_from_memory(&bytes).ok()?;
    Some((
        png_bytes(&picture.to_rgba8())?,
        picture.width(),
        picture.height(),
    ))
}

fn png_bytes(picture: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// One PDF page as a PNG at `scale` pixels per point, on white or clear, and its size in points.
fn pdf_picture(pdf: Vec<u8>, index: usize, scale: f32, paper: bool) -> Option<(Vec<u8>, f32, f32)> {
    use hayro::vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
    use hayro::{RenderCache, RenderSettings, hayro_syntax::Pdf};
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let pdf = Pdf::new(Arc::new(pdf)).ok()?;
        let page = pdf.pages().get(index)?;
        let (w, h) = page.render_dimensions();
        let (px_w, px_h) = ((w * scale).ceil(), (h * scale).ceil());
        if !(1.0..=8192.0).contains(&px_w) || !(1.0..=8192.0).contains(&px_h) {
            return None;
        }
        let bitmap = hayro::render(
            page,
            &RenderCache::new(),
            &Default::default(),
            &RenderSettings {
                x_scale: scale,
                y_scale: scale,
                width: Some(px_w as u16),
                height: Some(px_h as u16),
                bg_color: if paper { WHITE } else { TRANSPARENT },
            },
        );
        let (bw, bh) = (u32::from(bitmap.width()), u32::from(bitmap.height()));
        let mut rgba = Vec::with_capacity((bw * bh * 4) as usize);
        for px in bitmap.data_as_u8_slice().as_chunks::<4>().0 {
            let a = u32::from(px[3]).max(1);
            // The renderer multiplies colours by their opacity; PNG keeps them apart.
            let plain = |c: u8| (u32::from(c) * 255 / a).min(255) as u8;
            rgba.extend([plain(px[0]), plain(px[1]), plain(px[2]), px[3]]);
        }
        let picture = image::RgbaImage::from_raw(bw, bh, rgba)?;
        Some((png_bytes(&picture)?, w, h))
    }))
    .ok()
    .flatten()
}

/// Set the brush pen's pressures so that it draws `width_mm` at every sample, its usual tapering at
/// both ends included.
fn press_for_widths(stroke: &mut Stroke, width_mm: impl Fn(usize) -> f32) {
    let radius = |stroke: &Stroke, i: usize| {
        super::smoothing_core::compute_sample_radius_mm(
            stroke.tool,
            stroke.base_width_mm,
            &stroke.samples,
            i,
        )
    };
    let pressures: Vec<f32> = (0..stroke.samples.len())
        .map(|i| {
            // The samples carry no pressure yet, so this is the brush barely touching the paper.
            let lightest = radius(stroke, i).max(1e-4);
            let flex = (width_mm(i) / 2.0 / lightest - 1.0) * 0.16 / 2.18;
            let (mut low, mut high) = (0.0f32, 1.0f32);
            for _ in 0..14 {
                let p = (low + high) * 0.5;
                if p * p * (1.28 - 0.28 * p) < flex {
                    low = p;
                } else {
                    high = p;
                }
            }
            (low + high) * 0.5
        })
        .collect();
    for (sample, pressure) in Arc::make_mut(&mut stroke.samples).iter_mut().zip(pressures) {
        sample.pressure = pressure;
    }
}

/// Straight pieces between far-apart points, so ruled lines and drawn boxes keep their corners when
/// the app smooths the stroke.
fn keep_corners(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        out.push(a);
        if len > 1.2 {
            let at = |d: f32| {
                let t = d / len;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            out.push(at(0.12));
            let steps = ((len / 2.0) as usize).clamp(1, 400);
            out.extend((1..steps).map(|i| at(len * i as f32 / steps as f32)));
            out.push(at(len - 0.12));
        }
    }
    out.extend(points.last());
    out
}

pub(super) fn dash_from_name(name: &str) -> DashStyle {
    match name.trim() {
        "dash" => DashStyle::Dashed,
        "dashdot" => DashStyle::DashDot,
        "dot" => DashStyle::Dotted,
        custom if custom.starts_with("cust:") => DashStyle::Dashed,
        _ => DashStyle::Solid,
    }
}

/// A stroke through `points` (mm): one even width, or a width for each point (both in points).
pub(super) fn stroke_through(
    points: &[(f32, f32)],
    highlighter: bool,
    color: RgbaColor,
    base_pt: f32,
    per_point: &[f32],
) -> Option<Stroke> {
    let first = *points.first()?;
    let mut clock = 0.0f32;
    let mut before = first;
    let mut sample = |(x, y): (f32, f32), pressure: f32| {
        // An even, unhurried pace: speed would thin the line.
        clock += ((x - before.0).hypot(y - before.1) * 20.0).max(4.0);
        before = (x, y);
        StrokeSample {
            x,
            y,
            pressure,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: clock as u64,
            twist: 0.0,
        }
    };
    Some(if highlighter || per_point.is_empty() {
        let tool = if highlighter {
            PenTool::Highlighter
        } else {
            PenTool::Fineliner
        };
        let samples = keep_corners(points)
            .into_iter()
            .map(|p| sample(p, 0.55))
            .collect();
        Stroke::new(tool, color, (base_pt * PT_TO_MM).clamp(0.05, 40.0), samples)
    } else {
        let widest = per_point.iter().copied().fold(0.1f32, f32::max);
        // Thick enough that the tapered ends can still be pressed out to their full width.
        let base = (widest / 0.6 * PT_TO_MM).clamp(0.1, 40.0);
        let samples = points.iter().map(|&p| sample(p, 0.0)).collect();
        let mut stroke = Stroke::new(PenTool::BrushPen, color, base, samples);
        press_for_widths(&mut stroke, |i| {
            per_point.get(i).or(per_point.last()).unwrap_or(&widest) * PT_TO_MM
        });
        stroke
    })
}

fn read_stroke(node: Node) -> Option<Stroke> {
    let tool = node.attribute("tool").unwrap_or("pen");
    if tool.eq_ignore_ascii_case("eraser") {
        return None;
    }
    let highlighter = tool.eq_ignore_ascii_case("highlighter");
    let mut color = parse_xopp_color(node.attribute("color"));
    if highlighter && color.a == 255 {
        color.a = 95;
    }
    let widths = numbers(node.attribute("width"));
    let base_pt = widths.first().copied().unwrap_or(1.41).max(0.1);
    // Files write the base width first, then one width per point (some old ones keep them apart).
    let per_point: Vec<f32> = match node.attribute("pressures") {
        Some(list) => numbers(Some(list)),
        None => widths.get(1..).unwrap_or(&[]).to_vec(),
    };
    let coords = numbers(node.text());
    let points: Vec<(f32, f32)> = coords
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| (p[0] * PT_TO_MM, p[1] * PT_TO_MM))
        .collect();
    let mut stroke = stroke_through(&points, highlighter, color, base_pt, &per_point)?;
    stroke.fill = attr_f32(node, "fill").map_or(0, |v| v.clamp(0.0, 255.0) as u8);
    stroke.dash = dash_from_name(node.attribute("style").unwrap_or(""));
    Some(stroke)
}

/// `Times New Roman, Bold` or `Sans Bold Italic` as a family (none for the generic ones) and styles.
pub(super) fn read_font(font: &str) -> (Option<String>, bool, bool) {
    let (mut bold, mut italic) = (false, false);
    let family: Vec<&str> = font
        .split([' ', ','])
        .filter(|word| match word.to_ascii_lowercase().as_str() {
            "" | "regular" => false,
            "bold" | "semi-bold" | "heavy" => {
                bold = true;
                false
            }
            "italic" | "oblique" => {
                italic = true;
                false
            }
            _ => true,
        })
        .collect();
    let family = family.join(" ");
    let generic = matches!(
        family.to_ascii_lowercase().as_str(),
        "" | "sans" | "sans-serif" | "system-ui" | "serif" | "monospace"
    );
    ((!generic).then_some(family), bold, italic)
}

fn read_text(node: Node) -> Option<TextBox> {
    let text = node.text().unwrap_or("").trim_end_matches('\0');
    if text.trim().is_empty() {
        return None;
    }
    let mut size = attr_f32(node, "size").unwrap_or(12.0);
    let (mut x, mut y, mut turn) = (
        attr_f32(node, "x").unwrap_or(20.0),
        attr_f32(node, "y").unwrap_or(20.0),
        0.0f32,
    );
    let mut stretch = 1.0;
    if let [xx, yx, xy, yy, mx, my] = numbers(node.attribute("matrix"))[..] {
        size *= xy.hypot(yy);
        stretch = xx.hypot(yx);
        (x, y, turn) = (mx, my, yx.atan2(xx).to_degrees());
    }
    let size = size.clamp(2.0, 300.0);
    let (font, bold, italic) = read_font(node.attribute("font").unwrap_or(""));
    let tb = TextBox {
        text: text.to_string(),
        font_size_pt: size,
        color: parse_xopp_color(node.attribute("color")),
        rotation_deg: turn,
        font,
        bold,
        italic,
        align: match node.attribute("align") {
            Some("center") => TextAlign::Center,
            Some("right") => TextAlign::Right,
            _ => TextAlign::Left,
        },
        ..Default::default()
    };
    let wrap = attr_f32(node, "wrap").filter(|w| *w > 0.0);
    let place = (x * PT_TO_MM, y * PT_TO_MM);
    Some(fit_text(tb, place, wrap.map(|w| w * stretch * PT_TO_MM)))
}

/// Give a text box its place and size: `x` and `y` are the corner of the text itself, and without
/// `wrap` (all in mm) it is as wide as its longest line.
pub(super) fn fit_text(mut tb: TextBox, (x, y): (f32, f32), wrap: Option<f32>) -> TextBox {
    // The app's boxes have a margin around their text; Xournal++ measures the text alone.
    let mut style = Style::of(&tb);
    style.width_mm = wrap.map_or(1.0e6, |w| w.max(2.0));
    let lines = text_outline::layout(&tb.text, &style);
    let widest = lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
    let inner = wrap.map_or(widest + 0.3, |w| w.max(2.0));
    let width = inner + 2.0 * PAD_MM;
    let line_mm = tb.font_size_pt * PT_TO_MM * text_outline::LINE_HEIGHT;
    let height = lines.len().max(1) as f32 * line_mm + 2.0 * PAD_MM;
    // Xournal++ turns text about its own top left corner, the app about the middle of the box.
    let (sin, cos) = tb.rotation_deg.to_radians().sin_cos();
    let (cx, cy) = (width / 2.0 - PAD_MM, height / 2.0 - PAD_MM);
    tb.x = x + cx * cos - cy * sin - width / 2.0;
    tb.y = y + cx * sin + cy * cos - height / 2.0;
    (tb.width, tb.height) = (width, height);
    tb
}

struct Reader {
    files: SideFiles,
    assets: NotebookAssets,
    /// Document layers made so far; pages share the ones with the same name.
    layers: Vec<DocLayer>,
    missing: Vec<String>,
}

impl Reader {
    fn keep(&mut self, prefix: &str, bytes: Vec<u8>) -> String {
        let ext = if bytes.starts_with(&[0xff, 0xd8]) {
            "jpg"
        } else {
            "png"
        };
        let name = format!("{prefix}_{}.{ext}", Uuid::new_v4());
        self.assets.files.insert(name.clone(), bytes);
        name
    }

    /// Picture bytes written into the file, or its attachment in the zipped form.
    fn embedded(&self, node: Node) -> Option<Vec<u8>> {
        if let Some(file) = node.children().find(|c| c.has_tag_name("attachment")) {
            return self.files.read("attach", file.attribute("path")?);
        }
        super::base64::decode(node.text()?).filter(|b| !b.is_empty())
    }

    fn read_picture(&mut self, node: Node) -> Option<PageImage> {
        let formula = node.has_tag_name("teximage");
        let latex = node.attribute("text").filter(|t| formula && !t.is_empty());
        let data = self.embedded(node);
        let drawn = match data {
            Some(pdf) if pdf.starts_with(b"%PDF") => pdf_picture(pdf, 0, 6.0, false),
            Some(bytes) => usable_picture(bytes).map(|(b, w, h)| (b, w as f32, h as f32)),
            None => None,
        }
        .or_else(|| {
            let ink = RgbaColor::rgb(20, 22, 26);
            let (png, w, h) = super::latex_svg::rasterize_latex_to_png(latex?, ink, 2.5).ok()?;
            Some((png, w as f32 / 6.0, h as f32 / 6.0))
        });
        let Some((bytes, w, h)) = drawn else {
            self.missing.push("a picture".to_owned());
            return None;
        };
        let matrix = numbers(node.attribute("matrix"));
        let (x, y, width, height, rotation_deg) = match placed_by_matrix(&matrix, w, h) {
            Some(place) => place,
            None => {
                let side = |name| attr_f32(node, name).map(|v| v * PT_TO_MM);
                let (left, top) = (side("left")?, side("top")?);
                (left, top, side("right")? - left, side("bottom")? - top, 0.0)
            }
        };
        if width.abs() < 0.01 || height.abs() < 0.01 {
            return None;
        }
        Some(PageImage {
            asset_name: self.keep("img", bytes),
            x: x.min(x + width),
            y: y.min(y + height),
            width: width.abs(),
            height: height.abs(),
            rotation_deg,
            latex_source: latex.map(str::to_owned),
            ..Default::default()
        })
    }

    /// The document layer for the `position`-th layer of a page, other than those it has `used`.
    fn layer(&mut self, position: usize, name: Option<&str>, used: &[Uuid]) -> Uuid {
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map_or_else(|| format!("Layer {}", position + 1), str::to_owned);
        let known = |l: &&DocLayer| l.name == name && !used.contains(&l.id);
        if let Some(layer) = self.layers.iter().find(known) {
            return layer.id;
        }
        let layer = DocLayer::new(name);
        let id = layer.id;
        self.layers.push(layer);
        id
    }

    fn read_layer(&mut self, node: Node, page: &mut Page, layer_id: Option<Uuid>) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "stroke" => {
                    if let Some(mut stroke) = read_stroke(child) {
                        stroke.layer_id = layer_id;
                        page.strokes.push(stroke);
                    }
                }
                "text" | "link" => {
                    let Some(mut text) = read_text(child) else {
                        continue;
                    };
                    text.layer_id = layer_id;
                    if let Some(url) = child.attribute("url").filter(|u| !u.is_empty()) {
                        page.hyperlinks.push(PageHyperlink {
                            id: Uuid::new_v4(),
                            rect_mm: [text.x, text.y, text.x + text.width, text.y + text.height],
                            label: text.text.clone(),
                            target: HyperlinkTarget::ExternalUrl(url.to_owned()),
                            layer_id,
                        });
                    }
                    page.text_boxes.push(text);
                }
                "image" | "teximage" => {
                    if let Some(mut picture) = self.read_picture(child) {
                        picture.layer_id = layer_id;
                        page.images.push(picture);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Read a Xournal++ (`.xopp`) or Xournal (`.xoj`) document with the PDF or pictures it writes on.
/// Also names what the file refers to but could not be found.
pub fn import_xopp_file(
    path: &Path,
    title: &str,
) -> Result<(Notebook, NotebookAssets, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    import(&bytes, title, SideFiles::Beside(path.to_path_buf()))
}

fn unpack(bytes: &[u8]) -> Result<(String, HashMap<String, Vec<u8>>), String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Unreadable .xopp: {e}"))?;
    let (mut xml, mut files, mut total) = (None, HashMap::new(), 0u64);
    for i in 0..archive.len().min(10_000) {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = crate::model::zip_names::text(entry.name(), entry.name_raw());
        if name != "content.xml" && !name.starts_with("attachments/") || entry.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        (&mut entry)
            .take(MAX_FILE + 1 - total)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if total > MAX_FILE {
            return Err("The .xopp file is too large".into());
        }
        if name == "content.xml" {
            xml = Some(String::from_utf8(data).map_err(|e| e.to_string())?);
        } else {
            files.insert(name, data);
        }
    }
    Ok((xml.ok_or("The .xopp file has no content.xml")?, files))
}

fn import(
    bytes: &[u8],
    title: &str,
    mut files: SideFiles,
) -> Result<(Notebook, NotebookAssets, Vec<String>), String> {
    let xml = if bytes.starts_with(b"PK\x03\x04") {
        let (xml, packed) = unpack(bytes)?;
        files = SideFiles::Packed(packed);
        xml
    } else {
        let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
            // Old files are several gzip streams in a row.
            let decoder = MultiGzDecoder::new(bytes);
            crate::model::import_safety::read_bounded(decoder, MAX_XML, "xopp")
                .map_err(|e| format!("Invalid gzip .xopp stream: {e}"))?
        } else if bytes.len() as u64 > MAX_XML {
            return Err("xopp XML exceeds the 512 MiB safety limit".into());
        } else {
            bytes.to_vec()
        };
        String::from_utf8(raw).map_err(|e| format!("Invalid UTF-8 .xopp XML: {e}"))?
    };
    let options = roxmltree::ParsingOptions {
        nodes_limit: 20_000_000,
        ..Default::default()
    };
    let doc = crate::model::import_safety::parse_xml_with(&xml, options)
        .map_err(|e| format!("Malformed .xopp XML: {e}"))?;
    let root = doc.root_element();

    let mut doc_title = match title.trim() {
        "" => "Imported Xournal++".to_string(),
        given => given.to_string(),
    };
    if (title.trim().is_empty() || title == "Imported Document")
        && let Some(t) = root
            .children()
            .find(|n| n.has_tag_name("title"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|t| !t.is_empty() && !t.starts_with("Xournal++ document"))
    {
        doc_title = t.to_string();
    }

    let mut reader = Reader {
        files,
        assets: NotebookAssets::default(),
        layers: Vec::new(),
        missing: Vec::new(),
    };
    let page_nodes: Vec<Node> = root.children().filter(|n| n.has_tag_name("page")).collect();
    // One unnamed layer per page is Xournal++'s default and means "no layers".
    let layered = page_nodes.iter().any(|page| {
        let mut layers = page.children().filter(|n| n.has_tag_name("layer"));
        layers.any(|l| l.attribute("name").is_some_and(|n| !n.trim().is_empty()))
            || page.children().filter(|n| n.has_tag_name("layer")).count() > 1
    });

    let mut pdf: Option<(String, Option<hayro::hayro_syntax::Pdf>)> = None;
    let mut pages: Vec<Page> = Vec::with_capacity(page_nodes.len().max(1));
    for page_node in page_nodes {
        let side = |name, usual: f32| {
            attr_f32(page_node, name)
                .map_or(usual, |pt| pt * PT_TO_MM)
                .clamp(5.0, 5000.0)
        };
        let (w_mm, h_mm) = (side("width", 210.0), side("height", 297.0));
        let bg = page_node.children().find(|c| c.has_tag_name("background"));
        let attr = |name| bg.and_then(|b| b.attribute(name));
        let solid = attr("type").is_none_or(|t| t == "solid");
        let (mut template, mut theme) = (PaperTemplate::Blank, PaperTheme::White);
        if solid {
            template = template_from_xopp_style(attr("style"));
            theme = theme_from_color(attr("color"));
        }
        let mut page = Page::new(PaperSize::Custom, template, theme);
        page.width_mm = w_mm;
        page.height_mm = h_mm;

        match attr("type") {
            Some("pdf") => {
                if pdf.is_none()
                    && let Some(name) = attr("filename")
                {
                    let found = reader
                        .files
                        .read(attr("domain").unwrap_or("absolute"), name)
                        .filter(|b| b.starts_with(b"%PDF"));
                    if let Some(bytes) = found {
                        let asset = format!("xopp_{}.pdf", Uuid::new_v4());
                        let parsed = hayro::hayro_syntax::Pdf::new(Arc::new(bytes.clone())).ok();
                        reader.assets.files.insert(asset.clone(), bytes);
                        pdf = Some((asset, parsed));
                    }
                }
                let digits: String = attr("pageno")
                    .unwrap_or("1")
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                let index = digits.parse::<usize>().unwrap_or(1).saturating_sub(1);
                match &pdf {
                    Some((asset, parsed)) => {
                        page.pdf_asset = Some(asset.clone());
                        page.pdf_page_index = Some(index);
                        // Long documents read their text later, as when a PDF is imported.
                        if index < 150
                            && let Some(parsed) = parsed
                            && let Ok(spans) =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    super::pdf_text::extract_spans(parsed, index, (w_mm, h_mm))
                                }))
                        {
                            page.pdf_text_spans = Arc::new(spans);
                        }
                    }
                    None => reader.missing.push("the PDF it was written on".to_owned()),
                }
            }
            Some("pixmap") => {
                let name = attr("filename").unwrap_or("");
                if attr("domain") == Some("clone") {
                    page.background_asset = name
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| pages.get(i))
                        .and_then(|p| p.background_asset.clone());
                } else {
                    let packed = bg
                        .and_then(|b| b.children().find(|c| c.has_tag_name("attachment")))
                        .and_then(|a| a.attribute("path"));
                    let found = match packed {
                        Some(path) => reader.files.read("attach", path),
                        None => reader
                            .files
                            .read(attr("domain").unwrap_or("absolute"), name),
                    };
                    page.background_asset = found
                        .and_then(usable_picture)
                        .map(|(bytes, ..)| reader.keep("bg", bytes));
                }
                if page.background_asset.is_none() {
                    reader.missing.push("a background picture".to_owned());
                }
            }
            _ => {}
        }

        let mut used = Vec::new();
        for (position, node) in page_node
            .children()
            .filter(|n| n.has_tag_name("layer"))
            .enumerate()
        {
            let layer = layered.then(|| {
                let id = reader.layer(position, node.attribute("name"), &used);
                used.push(id);
                id
            });
            reader.read_layer(node, &mut page, layer);
        }
        pages.push(page);
    }

    if pages.is_empty() {
        pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::RuledWide,
            PaperTheme::White,
        ));
    }
    let mut nb = Notebook::new(
        doc_title,
        None,
        CoverStyle::Navy,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    );
    nb.pages = pages;
    nb.active_layer_id = reader.layers.first().map(|l| l.id);
    nb.layers = reader.layers;
    reader.missing.sort();
    reader.missing.dedup();
    Ok((nb, reader.assets, reader.missing))
}

/// An exported document and what has to be saved next to it.
pub struct XoppExport {
    pub xopp: Vec<u8>,
    /// PDF and pictures behind the pages. Each is saved as `<document>.xopp.<name>`.
    pub companions: Vec<(String, Vec<u8>)>,
    /// Kinds of content Xournal++ has no place for.
    pub left_out: Vec<&'static str>,
}

/// A clockwise turn about the centre as the `matrix` attribute, for content `w` by `h` units big
/// that fills `rect` (x, y, width, height in mm).
fn matrix_attr(rect: [f32; 4], w: f32, h: f32, turn_deg: f32) -> String {
    let (sin, cos) = turn_deg.to_radians().sin_cos();
    let [x, y, width, height] = rect.map(|v| v * MM_TO_PT);
    let (sx, sy) = (width / w, height / h);
    let (cx, cy) = (x + width / 2.0, y + height / 2.0);
    format!(
        "matrix=\"{:.6} {:.6} {:.6} {:.6} {:.4} {:.4}\"",
        cos * sx,
        sin * sx,
        -sin * sy,
        cos * sy,
        cx - (cos * width - sin * height) / 2.0,
        cy - (sin * width + cos * height) / 2.0,
    )
}

fn hex(c: RgbaColor) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

fn dash_attr(dash: DashStyle) -> &'static str {
    match dash {
        DashStyle::Solid => "",
        DashStyle::Dashed => " style=\"dash\"",
        DashStyle::DashDot => " style=\"dashdot\"",
        DashStyle::Dotted => " style=\"dot\"",
    }
}

/// The picture as it shows: cut to its crop rectangle and its hand-drawn outline.
fn visible_picture(img: &PageImage, bytes: &[u8]) -> Option<Vec<u8>> {
    if img.crop_uv.is_none() && img.crop_polygon.len() < 3 {
        return usable_picture(bytes.to_vec()).map(|(b, ..)| b);
    }
    let mut picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    if let Some([u0, v0, u1, v1]) = img.crop_uv {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let px = |v: f32, side: f32| (v.clamp(0.0, 1.0) * side).round() as u32;
        let (x, y) = (px(u0, w), px(v0, h));
        let (cw, ch) = (
            px(u1, w).saturating_sub(x).max(1),
            px(v1, h).saturating_sub(y).max(1),
        );
        picture = image::imageops::crop_imm(&picture, x, y, cw, ch).to_image();
    }
    if img.crop_polygon.len() >= 3 {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let poly = &img.crop_polygon;
        for (x, y, px) in picture.enumerate_pixels_mut() {
            let (u, v) = ((x as f32 + 0.5) / w, (y as f32 + 0.5) / h);
            let mut inside = false;
            for (i, a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                if (a.1 > v) != (b.1 > v) && u < (b.0 - a.0) * (v - a.1) / (b.1 - a.1) + a.0 {
                    inside = !inside;
                }
            }
            if !inside {
                px.0[3] = 0;
            }
        }
    }
    png_bytes(&picture)
}

struct Writer {
    xml: String,
    /// `matrix` and `link` only exist from file version 5 on.
    version: u8,
    left_out: std::collections::BTreeSet<&'static str>,
}

impl Writer {
    fn solid_background(&mut self, page: &Page) {
        let c = page.theme.bg_color();
        let _ = writeln!(
            self.xml,
            "<background type=\"solid\" color=\"{}\" style=\"{}\"/>",
            hex(c.with_alpha(255)),
            xopp_style_from_template(page.template)
        );
    }

    fn line(&mut self, points: &[(f32, f32)], color: RgbaColor, width_mm: f32, more: &str) {
        self.stroke("pen", points, color, width_mm, &[], more);
    }

    fn stroke(
        &mut self,
        tool: &str,
        points: &[(f32, f32)],
        color: RgbaColor,
        width_mm: f32,
        per_segment_mm: &[f32],
        more: &str,
    ) {
        if points.is_empty() {
            return;
        }
        let _ = write!(
            self.xml,
            "<stroke tool=\"{tool}\" color=\"{}\" width=\"{:.3}",
            hex(color),
            (width_mm * MM_TO_PT).max(0.1)
        );
        for w in per_segment_mm {
            let _ = write!(self.xml, " {:.3}", (w * MM_TO_PT).max(0.05));
        }
        let _ = write!(self.xml, "\"{more} capStyle=\"round\">");
        // A single dot is a line of no length: Xournal++ drops strokes with one point.
        let again = (points.len() == 1).then(|| points[0]);
        for (i, (x, y)) in points.iter().copied().chain(again).enumerate() {
            let gap = if i > 0 { " " } else { "" };
            let _ = write!(self.xml, "{gap}{:.3} {:.3}", x * MM_TO_PT, y * MM_TO_PT);
        }
        self.xml.push_str("</stroke>\n");
    }

    fn ink(&mut self, stroke: &Stroke) {
        let points = super::smoothing_core::centre_line(stroke);
        let fill = if stroke.fill > 0 {
            format!(" fill=\"{}\"", stroke.fill)
        } else {
            String::new()
        };
        let more = format!("{fill}{}", dash_attr(stroke.dash));
        if stroke.tool == PenTool::Highlighter {
            let color = stroke.color;
            self.stroke(
                "highlighter",
                &points,
                color,
                stroke.base_width_mm,
                &[],
                &more,
            );
            return;
        }
        let mut samples: Vec<StrokeSample> = stroke
            .samples
            .iter()
            .filter(|s| s.x.is_finite() && s.y.is_finite())
            .copied()
            .collect();
        // The app draws a smooth curve through the samples, Xournal++ straight pieces: put points
        // in between where that would show.
        let sparse = |w: &[StrokeSample]| (w[1].x - w[0].x).hypot(w[1].y - w[0].y) > 1.5;
        if samples.len() > 2 && samples.windows(2).any(sparse) {
            samples = super::smoothing_core::catmull_rom_adaptive(&samples, 4, 10.0);
        }
        let radius: Vec<f32> = (0..samples.len())
            .map(|i| {
                super::smoothing_core::compute_sample_radius_mm(
                    stroke.tool,
                    stroke.base_width_mm,
                    &samples,
                    i,
                )
            })
            .collect();
        let (low, high) = radius
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), &r| (l.min(r), h.max(r)));
        if high - low < 0.01 {
            let width = if high > 0.0 {
                high * 2.0
            } else {
                stroke.base_width_mm
            };
            self.stroke("pen", &points, stroke.color, width, &[], &more);
        } else {
            let points: Vec<(f32, f32)> = samples.iter().map(|s| (s.x, s.y)).collect();
            let widths: Vec<f32> = radius[..radius.len() - 1].iter().map(|r| r * 2.0).collect();
            self.stroke("pen", &points, stroke.color, high * 2.0, &widths, &more);
        }
    }

    fn shape(&mut self, shape: &VectorShape) {
        let fade = |c: RgbaColor| c.with_alpha((f32::from(c.a) * shape.opacity) as u8);
        let color = fade(shape.stroke_color);
        let width = shape.stroke_width_mm;
        for (i, path) in crate::model::shapes::outline(shape).into_iter().enumerate() {
            let mut points = path.pts;
            let area = (path.fill && path.closed)
                .then_some(shape.fill_color)
                .flatten()
                .map(fade)
                .filter(|c| c.a > 0);
            if path.closed && shape.hatch != HatchPattern::None && points.len() >= 3 {
                for (a, b) in crate::model::shapes::hatch_lines(&points, shape.hatch, 2.8) {
                    self.line(
                        &[a, b],
                        color.with_alpha((f32::from(color.a) * 0.7) as u8),
                        width * 0.55,
                        "",
                    );
                }
            }
            if path.closed {
                points.extend(points.first().copied());
            }
            let dash = dash_attr(if i == 0 { shape.dash } else { DashStyle::Solid });
            let same = area.filter(|f| (f.r, f.g, f.b) == (color.r, color.g, color.b));
            match (area, same) {
                (_, Some(f)) => {
                    self.line(&points, color, width, &format!(" fill=\"{}\"{dash}", f.a));
                }
                (Some(f), None) => {
                    self.line(&points, f, 0.035, &format!(" fill=\"{}\"", f.a));
                    self.line(&points, color, width, dash);
                }
                (None, _) => self.line(&points, color, width, dash),
            }
        }
        if shape.callout_text.as_deref().is_some_and(|t| !t.is_empty()) {
            self.left_out.insert("text in callouts");
        }
    }

    fn text(&mut self, text: &TextBox, url: Option<&str>) {
        if text.text.trim().is_empty() {
            return;
        }
        let rect = [text.x, text.y, text.width, text.height];
        // Xournal++ measures the text without the margin the app puts around it.
        let inner = [
            text.x + PAD_MM,
            text.y + PAD_MM,
            (text.width - 2.0 * PAD_MM).max(1.0),
            (text.height - 2.0 * PAD_MM).max(1.0),
        ];
        let turned = text.rotation_deg.abs() > 0.05;
        let place = if turned || url.is_some() {
            self.version = 5;
            let [_, _, w, h] = inner.map(|v| v * MM_TO_PT);
            matrix_attr(inner, w, h, text.rotation_deg)
        } else {
            format!(
                "x=\"{:.3}\" y=\"{:.3}\"",
                inner[0] * MM_TO_PT,
                inner[1] * MM_TO_PT
            )
        };
        let mut font = text.font.clone().unwrap_or_else(|| "Sans".to_owned());
        for (on, name) in [(text.bold, " Bold"), (text.italic, " Italic")] {
            if on {
                font.push_str(name);
            }
        }
        let align = match text.align {
            TextAlign::Left => "",
            TextAlign::Center => " align=\"center\"",
            TextAlign::Right => " align=\"right\"",
        };
        let (tag, more) = match url {
            Some(url) => ("link", format!("{align} url=\"{}\"", xml_escape(url))),
            None => (
                "text",
                format!(" wrap=\"{:.3}\"{align}", inner[2] * MM_TO_PT),
            ),
        };
        if let Some(c) = text.background.filter(|c| c.a > 0) {
            self.panel(rect, c, text.rotation_deg);
        }
        let _ = writeln!(
            self.xml,
            "<{tag} font=\"{}\" size=\"{:.2}\" {place} color=\"{}\"{more}>{}</{tag}>",
            xml_escape(&font),
            text.font_size_pt.max(1.0),
            hex(text.color),
            xml_escape(&text.text),
        );
    }

    /// A filled box `[x, y, width, height]`, turned about its centre.
    fn panel(&mut self, [x, y, w, h]: [f32; 4], color: RgbaColor, turn_deg: f32) {
        let (sin, cos) = turn_deg.to_radians().sin_cos();
        let corner = |sx: f32, sy: f32| {
            let (dx, dy) = (sx * w / 2.0, sy * h / 2.0);
            (
                x + w / 2.0 + dx * cos - dy * sin,
                y + h / 2.0 + dx * sin + dy * cos,
            )
        };
        let start = corner(-1.0, -1.0);
        let ring = [
            start,
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
            start,
        ];
        self.line(&ring, color, 0.035, &format!(" fill=\"{}\"", color.a));
    }

    fn picture(&mut self, img: &PageImage, assets: &NotebookAssets) {
        let Some((bytes, w, h)) = assets
            .files
            .get(&img.asset_name)
            .and_then(|bytes| visible_picture(img, bytes))
            .and_then(usable_picture)
        else {
            self.left_out.insert("a picture that could not be read");
            return;
        };
        let place = if img.rotation_deg.abs() > 0.05 {
            self.version = 5;
            matrix_attr(
                [img.x, img.y, img.width, img.height],
                w as f32,
                h as f32,
                img.rotation_deg,
            )
        } else {
            format!(
                "left=\"{:.3}\" top=\"{:.3}\" right=\"{:.3}\" bottom=\"{:.3}\"",
                img.x * MM_TO_PT,
                img.y * MM_TO_PT,
                (img.x + img.width) * MM_TO_PT,
                (img.y + img.height) * MM_TO_PT
            )
        };
        let (tag, formula) = match &img.latex_source {
            Some(tex) => ("teximage", format!("text=\"{}\" ", xml_escape(tex))),
            None => ("image", String::new()),
        };
        let _ = writeln!(
            self.xml,
            "<{tag} {formula}{place}>{}</{tag}>",
            super::base64::encode(&bytes)
        );
    }

    fn layer(&mut self, page: &Page, assets: &NotebookAssets) {
        for img in &page.images {
            self.picture(img, assets);
        }
        for markup in &page.text_markups {
            let color = markup
                .color
                .with_alpha((f32::from(markup.color.a) * markup.opacity) as u8);
            for &[x0, y0, x1, y1] in &markup.quads_mm {
                let line = |y| [(x0, y), (x1, y)];
                match markup.kind {
                    TextMarkupKind::Highlight => {
                        let points = line((y0 + y1) / 2.0);
                        self.stroke("highlighter", &points, color, (y1 - y0).abs(), &[], "");
                    }
                    TextMarkupKind::Strikeout => {
                        self.line(&line((y0 + y1) / 2.0), color, 0.35, "");
                    }
                    TextMarkupKind::Underline | TextMarkupKind::Squiggly => {
                        self.line(&line(y1), color, 0.35, "");
                    }
                }
            }
        }
        for stroke in page
            .strokes
            .iter()
            .filter(|s| s.tool == PenTool::Highlighter)
        {
            self.ink(stroke);
        }
        for shape in &page.shapes {
            self.shape(shape);
        }
        for stroke in page
            .strokes
            .iter()
            .filter(|s| s.tool != PenTool::Highlighter)
        {
            self.ink(stroke);
        }
        for tape in page.tape_strips.iter().filter(|t| !t.revealed) {
            self.line(&tape.points, tape.color, tape.width_mm, "");
        }
        for note in &page.sticky_notes {
            self.panel([note.x, note.y, note.width, note.height], note.color, 0.0);
            let words = [note.title.trim(), note.text.trim()].join("\n");
            self.text(
                &TextBox {
                    x: note.x + 2.0,
                    y: note.y + 2.0,
                    width: (note.width - 4.0).max(4.0),
                    height: (note.height - 4.0).max(4.0),
                    text: words.trim().to_owned(),
                    font_size_pt: 11.0,
                    color: RgbaColor::rgb(20, 22, 26),
                    ..Default::default()
                },
                None,
            );
            for stroke in &note.strokes {
                self.ink(stroke);
            }
        }
        for text in &page.text_boxes {
            let url = page.hyperlinks.iter().find_map(|link| {
                let [x0, y0, ..] = link.rect_mm;
                match &link.target {
                    HyperlinkTarget::ExternalUrl(url)
                        if (x0 - text.x).abs() < 0.5 && (y0 - text.y).abs() < 0.5 =>
                    {
                        Some(url.as_str())
                    }
                    _ => None,
                }
            });
            self.text(text, url);
        }
    }
}

/// Export a notebook as a gzip-compressed Xournal++ document with its layers, pictures, formulas
/// and page backgrounds.
pub fn export_xopp(nb: &Notebook, assets: &NotebookAssets) -> Result<XoppExport, String> {
    let clean = super::pdf_redact::safe(nb, &assets.files)?;
    let (nb, assets) = clean.as_ref().map_or((nb, assets), |c| (&c.0, &c.1));
    let mut out = Writer {
        xml: String::with_capacity(16 * 1024),
        version: 4,
        left_out: std::collections::BTreeSet::new(),
    };
    let mut companions: Vec<(String, Vec<u8>)> = Vec::new();
    // Xournal++ writes on one PDF per document; pages of any other PDF go along as pictures.
    let main_pdf = nb
        .pages
        .iter()
        .find(|p| p.pdf_page_index.is_some() && p.rotation_deg == 0)
        .map(|p| pdf_name(p).to_owned())
        .filter(|name| assets.files.get(name).is_some());
    let mut pdf_named = false;
    let mut pictures: Vec<(String, usize)> = Vec::new();

    for (page_no, page) in nb.pages.iter().enumerate() {
        let (w_mm, h_mm) = page.effective_dimensions_mm();
        let _ = writeln!(
            out.xml,
            "<page width=\"{:.3}\" height=\"{:.3}\">",
            w_mm * MM_TO_PT,
            h_mm * MM_TO_PT
        );
        let on_main = page.rotation_deg == 0
            && main_pdf.as_deref() == page.pdf_page_index.map(|_| pdf_name(page));
        if let (Some(index), Some(name), true) = (page.pdf_page_index, &main_pdf, on_main) {
            out.xml.push_str("<background type=\"pdf\"");
            if !pdf_named {
                out.xml.push_str(" domain=\"attach\" filename=\"bg.pdf\"");
                let bytes = assets.files.get(name).ok_or("The PDF is missing")?;
                companions.push(("bg.pdf".to_owned(), bytes.to_vec()));
                pdf_named = true;
            }
            let _ = writeln!(out.xml, " pageno=\"{}\"/>", index + 1);
        } else if page.pdf_page_index.is_some() || page.background_asset.is_some() {
            let key = format!(
                "{:?} {:?} {:?} {}",
                page.background_asset, page.pdf_asset, page.pdf_page_index, page.rotation_deg
            );
            if let Some((_, first)) = pictures.iter().find(|(k, _)| *k == key) {
                let _ = writeln!(
                    out.xml,
                    "<background type=\"pixmap\" domain=\"clone\" filename=\"{first}\"/>"
                );
            } else if let Some(png) = background_picture(page, assets) {
                pictures.push((key, page_no));
                let name = format!("bg_{}.png", pictures.len());
                let _ = writeln!(
                    out.xml,
                    "<background type=\"pixmap\" domain=\"attach\" filename=\"{name}\"/>"
                );
                companions.push((name, png));
            } else {
                out.left_out
                    .insert("a page background that could not be read");
                out.solid_background(page);
            }
        } else {
            out.solid_background(page);
        }

        let on_page = crate::model::layers::layers_on_page(nb, page);
        if on_page.is_empty() {
            out.xml.push_str("<layer/>\n");
        }
        for id in &on_page {
            let layer = id.and_then(|id| nb.layers.iter().find(|l| l.id == id));
            if layer.is_some_and(|l| !l.visible) {
                out.left_out.insert("hidden layers");
                if on_page.len() == 1 {
                    out.xml.push_str("<layer/>\n");
                }
                continue;
            }
            match layer {
                Some(l) => {
                    let _ = writeln!(out.xml, "<layer name=\"{}\">", xml_escape(&l.name));
                }
                None => out.xml.push_str("<layer>\n"),
            }
            let mut part = page.clone();
            crate::model::layers::retain_layers(&mut part, |on| {
                on.filter(|on| nb.layers.iter().any(|l| l.id == *on)) == *id
            });
            out.layer(&part, assets);
            out.xml.push_str("</layer>\n");
        }
        out.xml.push_str("</page>\n");
        for (there, what) in [
            (!page.measurements.is_empty(), "measurements"),
            (!page.canvas_notations.is_empty(), "notation blocks"),
            (!page.watermarks.is_empty(), "watermarks"),
        ] {
            if there {
                out.left_out.insert(what);
            }
        }
    }

    let xml = format!(
        "<?xml version=\"1.0\" standalone=\"no\"?>\n<xournal creator=\"NoteTypeSys v{}\" fileversion=\"{}\">\n<title>{}</title>\n{}</xournal>\n",
        env!("CARGO_PKG_VERSION"),
        out.version,
        xml_escape(&nb.title),
        out.xml
    );
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    Ok(XoppExport {
        xopp: enc.finish().map_err(|e| e.to_string())?,
        companions,
        left_out: out.left_out.into_iter().collect(),
    })
}

/// Write the document and its companion files next to each other; what could not be exported.
pub fn export_xopp_file(
    nb: &Notebook,
    assets: &NotebookAssets,
    dest: &Path,
) -> Result<Vec<&'static str>, String> {
    let export = export_xopp(nb, assets)?;
    let own = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("The file needs a name")?;
    for (name, bytes) in &export.companions {
        let beside = dest.with_file_name(format!("{own}.{name}"));
        crate::model::archive::write_file_atomically(&beside, bytes).map_err(|e| e.to_string())?;
    }
    crate::model::archive::write_file_atomically(dest, &export.xopp).map_err(|e| e.to_string())?;
    Ok(export.left_out)
}

fn pdf_name(page: &Page) -> &str {
    page.pdf_asset.as_deref().unwrap_or("source.pdf")
}

/// What lies under the page's ink as a PNG, turned with the page.
fn background_picture(page: &Page, assets: &NotebookAssets) -> Option<Vec<u8>> {
    let png = match (&page.background_asset, page.pdf_page_index) {
        (Some(name), _) => assets.files.get(name)?.to_vec(),
        (None, Some(index)) => {
            pdf_picture(assets.files.get(pdf_name(page))?.to_vec(), index, 2.5, true)?.0
        }
        _ => return None,
    };
    let picture = image::load_from_memory(&png).ok()?;
    let picture = match page.rotation_deg {
        90 => picture.rotate90(),
        180 => picture.rotate180(),
        270 => picture.rotate270(),
        _ => picture,
    };
    png_bytes(&picture.to_rgba8())
}

#[cfg(test)]
/// Parse `.xopp` bytes on their own: a PDF or picture stored beside the file is not looked for.
pub fn import_xopp_bytes(bytes: &[u8], title: &str) -> Result<(Notebook, NotebookAssets), String> {
    import(bytes, title, SideFiles::Packed(HashMap::new())).map(|(nb, assets, _)| (nb, assets))
}

#[cfg(test)]
/// Export a notebook with no pictures or PDF pages of its own to `.xopp` bytes.
pub fn export_notebook_to_xopp_bytes(nb: &Notebook) -> Result<Vec<u8>, String> {
    export_xopp(nb, &NotebookAssets::default()).map(|e| e.xopp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xopp_export_and_import_roundtrips_strokes_highlighter_and_text() {
        let mut nb = Notebook::new(
            "Xournal Roundtrip",
            None,
            CoverStyle::Navy,
            PaperSize::A4,
            PaperTemplate::Grid,
            PaperTheme::White,
        );
        nb.pages[0].strokes.push(Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(0, 110, 240),
            0.8,
            vec![
                StrokeSample {
                    x: 20.0,
                    y: 30.0,
                    pressure: 0.4,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 0,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 60.0,
                    y: 45.0,
                    pressure: 0.9,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 16,
                    twist: 0.0,
                },
            ],
        ));
        nb.pages[0].strokes.push(Stroke::new(
            PenTool::Highlighter,
            RgbaColor::new(255, 224, 0, 110),
            5.0,
            vec![
                StrokeSample {
                    x: 15.0,
                    y: 80.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 0,
                    twist: 0.0,
                },
                StrokeSample {
                    x: 95.0,
                    y: 80.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: 16,
                    twist: 0.0,
                },
            ],
        ));
        nb.pages[0].text_boxes.push(TextBox {
            x: 25.0,
            y: 120.0,
            width: 80.0,
            height: 20.0,
            text: "Theorem 1 & Proof".into(),
            font_size_pt: 13.0,
            color: RgbaColor::rgb(20, 22, 26),
            ..Default::default()
        });

        let gz = export_notebook_to_xopp_bytes(&nb).expect("export .xopp");
        assert!(gz.starts_with(&[0x1f, 0x8b]), "must be gzipped");
        let (back, _) = import_xopp_bytes(&gz, "").expect("import .xopp");
        assert_eq!(back.title, "Xournal Roundtrip");
        assert_eq!(back.pages.len(), 1);
        assert_eq!(back.pages[0].template, PaperTemplate::Grid);
        assert_eq!(back.pages[0].strokes.len(), 2);
        // Highlighter goes beneath the ink, as the app draws it.
        assert_eq!(back.pages[0].strokes[0].tool, PenTool::Highlighter);
        assert_eq!(back.pages[0].text_boxes.len(), 1);
        assert_eq!(back.pages[0].text_boxes[0].text, "Theorem 1 & Proof");
    }

    #[test]
    fn xopp_accepts_uncompressed_xml_with_named_colors() {
        let raw = r#"<?xml version="1.0"?>
<xournal fileversion="4">
  <title>Physics Notes</title>
  <page width="595.28" height="841.89">
    <background type="solid" color="white" style="lined"/>
    <layer>
      <stroke tool="pen" color="blue" width="2.0 1.0">10 20 80 40</stroke>
      <text font="Sans" size="12" x="40" y="90" color="red">Hello XOPP</text>
    </layer>
  </page>
</xournal>"#;
        let (nb, _) = import_xopp_bytes(raw.as_bytes(), "").expect("parse plain xopp xml");
        assert_eq!(nb.pages[0].template, PaperTemplate::RuledWide);
        assert_eq!(nb.pages[0].strokes.len(), 1);
        assert!(widths(&nb.pages[0].strokes[0])[1] < 0.5);
        assert_eq!(nb.pages[0].text_boxes[0].text, "Hello XOPP");
    }

    fn blank(title: &str) -> Notebook {
        Notebook::new(
            title,
            None,
            CoverStyle::Navy,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        )
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        png_bytes(&image::RgbaImage::from_pixel(
            w,
            h,
            image::Rgba([200, 30, 30, 255]),
        ))
        .unwrap()
    }

    /// Drawn width in mm at every sample.
    fn widths(s: &Stroke) -> Vec<f32> {
        (0..s.samples.len())
            .map(|i| {
                2.0 * crate::engine::smoothing_core::compute_sample_radius_mm(
                    s.tool,
                    s.base_width_mm,
                    &s.samples,
                    i,
                )
            })
            .collect()
    }

    #[test]
    fn ink_keeps_its_width_fill_and_dashes() {
        let xml = r##"<xournal fileversion="4"><page width="600" height="800">
<background type="solid" color="#ffffffff" style="plain"/><layer>
<stroke tool="pen" color="#ff0000ff" width="2.83" fill="128" style="dashdot">100 100 300 100 300 300</stroke>
<stroke tool="pen" color="#0000ffff" width="2 1 1.5 2 2.5 3 3 2">10 10 13 10 16 10 19 10 22 10 25 10 28 10 31 10</stroke>
</layer></page></xournal>"##;
        let (nb, _) = import_xopp_bytes(xml.as_bytes(), "x").unwrap();
        let [plain, pressed] = &nb.pages[0].strokes[..] else {
            panic!("two strokes")
        };
        assert_eq!((plain.fill, plain.dash), (128, DashStyle::DashDot));
        for w in widths(plain) {
            assert!((w - 2.83 * PT_TO_MM).abs() < 0.03, "{w}");
        }
        let drawn = widths(pressed);
        for (i, want) in [1.0, 1.5, 2.0, 2.5, 3.0, 3.0].iter().enumerate() {
            let want = want * PT_TO_MM;
            assert!(
                (drawn[i] - want).abs() < want * 0.1,
                "{i}: {} for {want}",
                drawn[i]
            );
        }
        // And back out again.
        let out = export_xopp(&nb, &NotebookAssets::default()).unwrap();
        let (again, _) = import_xopp_bytes(&out.xopp, "x").unwrap();
        let [plain2, pressed2] = &again.pages[0].strokes[..] else {
            panic!("two strokes")
        };
        assert_eq!((plain2.fill, plain2.dash), (128, DashStyle::DashDot));
        assert!(plain2.samples.iter().any(
            |s| (s.x - 300.0 * PT_TO_MM).abs() < 0.05 && (s.y - 100.0 * PT_TO_MM).abs() < 0.05
        ));
        let again = widths(pressed2);
        for i in 0..7 {
            assert!(
                (again[i] - drawn[i]).abs() < drawn[i] * 0.1,
                "{again:?} {drawn:?}"
            );
        }
    }

    #[test]
    fn layers_pictures_and_formulas_survive_a_round_trip() {
        let mut nb = blank("Layers");
        let front = DocLayer::new("Answers");
        let mut assets = NotebookAssets::default();
        assets.files.insert("img_a.png".into(), png(40, 20));
        let page = &mut nb.pages[0];
        page.images.push(PageImage {
            asset_name: "img_a.png".into(),
            x: 50.0,
            y: 60.0,
            width: 40.0,
            height: 20.0,
            rotation_deg: 30.0,
            layer_id: Some(front.id),
            ..Default::default()
        });
        page.images.push(PageImage {
            asset_name: "img_a.png".into(),
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
            crop_uv: Some([0.0, 0.0, 0.5, 1.0]),
            latex_source: Some("x < y".into()),
            ..Default::default()
        });
        page.text_boxes.push(TextBox {
            x: 30.0,
            y: 200.0,
            width: 60.0,
            height: 10.0,
            text: "turned".into(),
            rotation_deg: 90.0,
            bold: true,
            align: TextAlign::Center,
            layer_id: Some(front.id),
            ..Default::default()
        });
        nb.layers.push(front);

        let out = export_xopp(&nb, &assets).unwrap();
        assert!(out.companions.is_empty() && out.left_out.is_empty());
        let (back, files) = import_xopp_bytes(&out.xopp, "").unwrap();
        let names: Vec<&str> = back.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Layer 1", "Answers"]);
        let page = &back.pages[0];
        let turned = page
            .images
            .iter()
            .find(|i| i.latex_source.is_none())
            .unwrap();
        assert_eq!(turned.layer_id, Some(back.layers[1].id));
        assert!((turned.x - 50.0).abs() < 0.05 && (turned.y - 60.0).abs() < 0.05);
        assert!((turned.width - 40.0).abs() < 0.05 && (turned.rotation_deg - 30.0).abs() < 0.05);
        let formula = page
            .images
            .iter()
            .find(|i| i.latex_source.is_some())
            .unwrap();
        assert_eq!(formula.latex_source.as_deref(), Some("x < y"));
        let bytes = files.files.get(&formula.asset_name).unwrap();
        let cropped = image::load_from_memory(bytes).unwrap();
        assert_eq!((cropped.width(), cropped.height()), (20, 20));
        let text = &page.text_boxes[0];
        assert!(text.bold && text.align == TextAlign::Center);
        assert!((text.rotation_deg - 90.0).abs() < 0.05);
        // The box is measured again on import; its turned top left corner stays put.
        let corner = |t: &TextBox| {
            (
                t.x + (t.width + t.height) / 2.0,
                t.y + (t.height - t.width) / 2.0,
            )
        };
        let (a, b) = (corner(text), corner(&nb.pages[0].text_boxes[0]));
        assert!(
            (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn page_backgrounds_are_saved_beside_the_document_and_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut nb = blank("Backgrounds");
        let mut assets = NotebookAssets::default();
        let pdf = crate::engine::pdf_io::export_pdf_layers_to_bytes(
            &nb,
            &assets,
            &[0],
            crate::engine::pdf_io::ExportLayers::default(),
        )
        .unwrap();
        assets.files.insert("source.pdf".into(), pdf.clone());
        assets.files.insert("bg.png".into(), png(30, 30));
        nb.pages[0].pdf_page_index = Some(0);
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
        nb.pages[1].background_asset = Some("bg.png".into());
        nb.pages.push(nb.pages[1].clone());
        let dest = dir.path().join("note.xopp");
        assert!(export_xopp_file(&nb, &assets, &dest).unwrap().is_empty());
        assert!(dir.path().join("note.xopp.bg.pdf").exists());
        assert!(dir.path().join("note.xopp.bg_1.png").exists());

        let (back, files, missing) = import_xopp_file(&dest, "note").unwrap();
        assert!(missing.is_empty());
        let asset = back.pages[0].pdf_asset.as_ref().unwrap();
        assert_eq!(*files.files.get(asset).unwrap(), pdf);
        assert!(back.pages[1].background_asset.is_some());
        assert_eq!(
            back.pages[1].background_asset,
            back.pages[2].background_asset
        );

        std::fs::remove_file(dir.path().join("note.xopp.bg.pdf")).unwrap();
        let (back, _, missing) = import_xopp_file(&dest, "note").unwrap();
        assert!(back.pages[0].pdf_page_index.is_none());
        assert_eq!(missing, ["the PDF it was written on"]);
    }

    #[test]
    fn network_paths_in_a_document_are_never_opened() {
        let here = SideFiles::Beside(PathBuf::from("/nonexistent/a.xopp"));
        for path in [
            "//server/share/a.pdf",
            "\\\\server\\share\\a.pdf",
            "https://x/a.pdf",
        ] {
            assert!(here.read("absolute", path).is_none(), "{path}");
        }
    }

    #[test]
    fn the_zipped_form_brings_its_attachments() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default();
        zip.start_file("content.xml", plain).unwrap();
        zip.write_all(br#"<xournal><page width="100" height="100"><background type="solid" color="blue" style="staves"/><layer><image left="10" top="10" right="50" bottom="30"><attachment path="attachments/a.png"/></image></layer></page></xournal>"#).unwrap();
        zip.start_file("attachments/a.png", plain).unwrap();
        zip.write_all(&png(8, 4)).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let (nb, assets) = import_xopp_bytes(&bytes, "z").unwrap();
        assert_eq!(nb.pages[0].template, PaperTemplate::MusicStaff);
        assert!(matches!(nb.pages[0].theme, PaperTheme::Custom { .. }));
        assert!(
            assets
                .files
                .get(&nb.pages[0].images[0].asset_name)
                .is_some()
        );
    }
}
