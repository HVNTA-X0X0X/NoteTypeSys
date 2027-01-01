//! What is on a page, as PDF drawing commands.

use super::*;

/// A text box as the canvas shows it: background, wrapped and aligned lines, turned about its
/// centre. The letters are outlines, with the words written invisibly on top for searching and
/// copying.
pub(super) fn emit_text_box(ops: &mut Vec<Operation>, tb: &TextBox, h_pt: f32) {
    use super::super::text_outline::{PAD_MM, Style, layout};
    ops.push(Operation::new("q", vec![]));
    let (cx, cy) = (
        (tb.x + tb.width / 2.0) * PT_PER_MM,
        h_pt - (tb.y + tb.height / 2.0) * PT_PER_MM,
    );
    // Clockwise on the page is counter-clockwise in PDF's upward axes.
    let (sin, cos) = (-tb.rotation_deg).to_radians().sin_cos();
    let turn = [
        cos,
        sin,
        -sin,
        cos,
        cx - cos * cx + sin * cy,
        cy - sin * cx - cos * cy,
    ];
    if tb.rotation_deg.abs() > 1e-3 {
        ops.push(Operation::new("cm", turn.map(Object::from).to_vec()));
    }
    if let Some(c) = tb.background.filter(|c| c.a > 0) {
        ops.push(opacity(c.a));
        ops.push(Operation::new("rg", rgb_operands(c.r, c.g, c.b)));
        let sides = [
            tb.x * PT_PER_MM,
            h_pt - (tb.y + tb.height) * PT_PER_MM,
            tb.width * PT_PER_MM,
            tb.height * PT_PER_MM,
        ];
        ops.push(Operation::new("re", sides.map(Object::from).to_vec()));
        ops.push(Operation::new("f", vec![]));
    }
    ops.push(opacity(tb.color.a));
    ops.push(Operation::new(
        "rg",
        rgb_operands(tb.color.r, tb.color.g, tb.color.b),
    ));
    let (left, top) = (tb.x + PAD_MM, tb.y + PAD_MM);
    let lines = layout(&tb.text, &Style::of(tb));
    emit_lines(ops, &lines, left, top, h_pt, tb.font_size_pt);
    ops.push(Operation::new("Q", vec![]));
}

/// Searchable vector text. The same shaped lines are used for both visual and text layers.
fn emit_lines(
    ops: &mut Vec<Operation>,
    lines: &[super::super::text_outline::Line],
    left: f32,
    top: f32,
    h_pt: f32,
    size: f32,
) {
    use super::super::text_outline::Segment;
    let at = |x: f32, y: f32| -> [Object; 2] {
        [
            ((left + x) * PT_PER_MM).into(),
            (h_pt - (top + y) * PT_PER_MM).into(),
        ]
    };
    for segment in lines.iter().flat_map(|l| &l.outline) {
        ops.push(match *segment {
            Segment::Move(x, y) => Operation::new("m", at(x, y).to_vec()),
            Segment::Line(x, y) => Operation::new("l", at(x, y).to_vec()),
            Segment::Curve(ax, ay, bx, by, x, y) => {
                Operation::new("c", [at(ax, ay), at(bx, by), at(x, y)].concat())
            }
            Segment::Close => Operation::new("h", vec![]),
        });
    }
    if lines.iter().any(|l| !l.outline.is_empty()) {
        ops.push(Operation::new("f", vec![]));
    }
    ops.push(Operation::new("BT", vec![]));
    ops.push(Operation::new("Tr", vec![3.into()]));
    ops.push(Operation::new(
        "Tf",
        vec![Object::Name(UNICODE_FONT.as_bytes().to_vec()), size.into()],
    ));
    for line in lines.iter().filter(|l| !l.text.is_empty()) {
        let units: Vec<u16> = line.text.encode_utf16().collect();
        // Every character of the invisible font is half as wide as it is high.
        let plain = units.len() as f32 * 0.5 * size;
        let stretch = line.width * PT_PER_MM / plain.max(0.01) * 100.0;
        ops.push(Operation::new("Tz", vec![stretch.into()]));
        let [x, y] = at(line.x, line.baseline);
        let upright = [1, 0, 0, 1].map(Object::from);
        ops.push(Operation::new(
            "Tm",
            upright.into_iter().chain([x, y]).collect(),
        ));
        let bytes = units.iter().flat_map(|u| u.to_be_bytes()).collect();
        ops.push(Operation::new(
            "Tj",
            vec![Object::String(bytes, StringFormat::Hexadecimal)],
        ));
    }
    ops.push(Operation::new("ET", vec![]));
}

/// A source-PDF edit must follow the source sheet's rotation, not reflow into the
/// swapped width/height of the display rectangle.
pub(super) fn emit_pdf_replacement(
    ops: &mut Vec<Operation>,
    edit: &crate::model::ink::PdfTextOverride,
    page: &Page,
) -> Result<(), String> {
    let h = page.height_mm * PT_PER_MM;
    let Some(turn) = super::sheet_turn(page) else {
        return emit_replacement(ops, edit, h, false);
    };
    use super::super::pdf_redact::{Place, on_sheet};
    let Place::Sheet(area, _) = on_sheet(page, edit.rect_mm) else {
        return Err("Invalid PDF text replacement selection".into());
    };
    let mut unturned = edit.clone();
    let mm = |pt: f64| (pt / f64::from(PT_PER_MM)) as f32;
    unturned.rect_mm = [
        mm(area.x0),
        page.height_mm - mm(area.y1),
        mm(area.x1),
        page.height_mm - mm(area.y0),
    ];
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("cm", turn.map(Object::from).to_vec()));
    let result = emit_replacement(ops, &unturned, h, false);
    ops.push(Operation::new("Q", vec![]));
    result
}

/// Fit replacement text inside its original bounding rectangle. A failed fit must not create a
/// partly clipped edit. Simple one-line edits need a single layout pass.
pub(super) fn emit_replacement(
    ops: &mut Vec<Operation>,
    ov: &crate::model::ink::PdfTextOverride,
    h_pt: f32,
    paint_background: bool,
) -> Result<(), String> {
    use super::super::text_outline::{LINE_HEIGHT, Segment, Style, layout};
    if ov.replacement_text.len() > 32 * 1024 {
        return Err("Replacement text does not fit its selection".into());
    }
    let [x0, y0, x1, y1] = ov.rect_mm;
    if !ov.rect_mm.iter().all(|v| v.is_finite()) || !ov.font_size_pt.is_finite() {
        return Err("Invalid PDF text replacement geometry".into());
    }
    let (x, y, w, h) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
    if w <= 0.0 || h <= 0.0 {
        return Err("Invalid PDF text replacement geometry".into());
    }
    let mut size = ov
        .font_size_pt
        .clamp(3.0, 220.0)
        .min(h * PT_PER_MM / LINE_HEIGHT);
    let mut chosen = None;
    if !ov.replacement_text.trim().is_empty() {
        // Avoid silently losing any part of long replacements or placing them outside the box.
        for _ in 0..16 {
            if size < 3.0 {
                break;
            }
            let style = Style {
                family: None,
                size_pt: size,
                bold: ov.bold,
                italic: ov.italic,
                underline: false,
                align: crate::model::ink::TextAlign::Left,
                line_spacing: 1.0,
                letter_spacing: 0.0,
                width_mm: w,
            };
            let lines = layout(&ov.replacement_text, &style);
            let inside =
                |u: f32, v: f32| u >= -0.05 && u <= w + 0.05 && v >= -0.05 && v <= h + 0.05;
            let fits = !lines.is_empty()
                && lines.iter().any(|l| !l.outline.is_empty())
                && lines.iter().all(|l| {
                    l.width <= w + 0.05
                        && l.baseline <= h
                        && l.outline.iter().all(|s| match *s {
                            Segment::Move(a, b) | Segment::Line(a, b) => inside(a, b),
                            Segment::Curve(a, b, c, d, e, f) => {
                                inside(a, b) && inside(c, d) && inside(e, f)
                            }
                            Segment::Close => true,
                        })
                });
            if fits {
                chosen = Some(lines);
                break;
            }
            size *= 0.86;
        }
        if chosen.is_none() {
            return Err("Replacement text does not fit its selection".into());
        }
    }
    ops.push(Operation::new("q", vec![]));
    if paint_background {
        let c = ov.bg_color;
        ops.push(opacity(c.a));
        ops.push(Operation::new("rg", rgb_operands(c.r, c.g, c.b)));
        ops.push(Operation::new(
            "re",
            [
                x * PT_PER_MM,
                h_pt - (y + h) * PT_PER_MM,
                w * PT_PER_MM,
                h * PT_PER_MM,
            ]
            .map(Object::from)
            .to_vec(),
        ));
        ops.push(Operation::new("f", vec![]));
    }
    if let Some(lines) = chosen {
        let c = ov.color;
        ops.push(opacity(c.a));
        ops.push(Operation::new("rg", rgb_operands(c.r, c.g, c.b)));
        emit_lines(ops, &lines, x, y, h_pt, size);
    }
    ops.push(Operation::new("Q", vec![]));
    Ok(())
}

/// Resource name of the font for invisible text.
pub(in crate::engine) const UNICODE_FONT: &str = "FU";

/// A font for invisible text: its character codes are Unicode, and nothing is ever drawn with it.
pub(in crate::engine) fn add_unicode_font(doc: &mut Document) -> lopdf::ObjectId {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapType 2 def\n\
         /CMapName /NTS-Unicode def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    for first in (0..256).step_by(64) {
        cmap.push_str("64 beginbfrange\n");
        for high in first..first + 64 {
            cmap.push_str(&format!("<{high:02X}00> <{high:02X}FF> <{high:02X}00>\n"));
        }
        cmap.push_str("endbfrange\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let mut stream = lopdf::Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = stream.compress();
    let to_unicode = doc.add_object(stream);
    let name = |n: &str| Object::Name(n.as_bytes().to_vec());
    let descriptor = doc.add_object(Dictionary::from_iter(vec![
        ("Type", name("FontDescriptor")),
        ("FontName", name("Helvetica")),
        ("Flags", 32.into()),
        (
            "FontBBox",
            vec![0.into(), (-200).into(), 1000.into(), 900.into()].into(),
        ),
        ("ItalicAngle", 0.into()),
        ("Ascent", 800.into()),
        ("Descent", (-200).into()),
        ("CapHeight", 700.into()),
        ("StemV", 80.into()),
    ]));
    let system = Dictionary::from_iter(vec![
        ("Registry", Object::string_literal("Adobe")),
        ("Ordering", Object::string_literal("Identity")),
        ("Supplement", 0.into()),
    ]);
    let descendant = doc.add_object(Dictionary::from_iter(vec![
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("BaseFont", name("Helvetica")),
        ("CIDSystemInfo", Object::Dictionary(system)),
        ("FontDescriptor", Object::Reference(descriptor)),
        ("CIDToGIDMap", name("Identity")),
        ("DW", 500.into()),
    ]));
    doc.add_object(Dictionary::from_iter(vec![
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("Identity-H")),
        (
            "DescendantFonts",
            vec![Object::Reference(descendant)].into(),
        ),
        ("ToUnicode", Object::Reference(to_unicode)),
    ]))
}

pub(super) fn emit_pdf_text(
    ops: &mut Vec<Operation>,
    font: &str,
    size_pt: f32,
    x_pt: f32,
    y_pt: f32,
    text: &str,
) {
    let (encoded, format) = if font == UNICODE_FONT {
        let bytes = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        (bytes, StringFormat::Hexadecimal)
    } else {
        (encode_winansi(text), StringFormat::Literal)
    };
    ops.push(Operation::new("BT", vec![]));
    ops.push(Operation::new(
        "Tf",
        vec![Object::Name(font.as_bytes().to_vec()), size_pt.into()],
    ));
    ops.push(Operation::new("Td", vec![x_pt.into(), y_pt.into()]));
    ops.push(Operation::new("Tj", vec![Object::String(encoded, format)]));
    ops.push(Operation::new("ET", vec![]));
}

/// Emit a vector stroke as smooth Catmull-Rom -> Cubic Bezier PDF curve segments (`c`).
/// Name of the graphics state that paints at `alpha` (0 to 255).
pub(super) fn opacity_name(alpha: u8) -> String {
    format!("GSA{alpha}")
}

pub(super) fn opacity(alpha: u8) -> Operation {
    Operation::new("gs", vec![Object::Name(opacity_name(alpha).into_bytes())])
}

pub(super) fn scaled_alpha(alpha: u8, by: f32) -> u8 {
    (f32::from(alpha) * by.clamp(0.0, 1.0)).round() as u8
}

/// Add one graphics state for every opacity the page's ink and shapes paint at.
pub(super) fn add_opacity_states(resources: &mut Dictionary, page: &Page) {
    let mut used = std::collections::BTreeSet::new();
    for s in &page.strokes {
        used.insert(s.color.a);
        used.extend(s.fill_color().map(|c| c.a));
    }
    for s in &page.shapes {
        used.insert(scaled_alpha(s.stroke_color.a, s.opacity));
        used.insert(scaled_alpha(s.stroke_color.a, s.opacity * 0.7));
        used.extend(s.fill_color.map(|c| scaled_alpha(c.a, s.opacity)));
    }
    for t in &page.text_boxes {
        used.insert(t.color.a);
        used.extend(t.background.map(|c| c.a));
    }
    for ov in &page.pdf_text_overrides {
        used.insert(ov.color.a);
        used.insert(ov.bg_color.a);
    }
    if !page.sticky_notes.is_empty() {
        used.insert(255);
    }
    if let Ok(states) = resources
        .get_mut(b"ExtGState")
        .and_then(Object::as_dict_mut)
    {
        for a in used {
            let level = f32::from(a) / 255.0;
            states.set(
                opacity_name(a),
                lopdf::dictionary! { "Type" => "ExtGState", "CA" => level, "ca" => level },
            );
        }
    }
}

/// Append the points (mm from the page's top left) as one open path.
pub(super) fn emit_path(ops: &mut Vec<Operation>, pts: &[(f32, f32)], page_h_pt: f32) {
    for (i, &(x, y)) in pts.iter().enumerate() {
        ops.push(Operation::new(
            if i == 0 { "m" } else { "l" },
            vec![(x * PT_PER_MM).into(), (page_h_pt - y * PT_PER_MM).into()],
        ));
    }
}

/// Place a picture with its rotation, cropped to its rectangle or freehand outline.
pub(super) fn emit_image(
    ops: &mut Vec<Operation>,
    img: &crate::model::ink::PageImage,
    name: &str,
    page_h_pt: f32,
) {
    let (w, h) = (img.width * PT_PER_MM, img.height * PT_PER_MM);
    let centre = (
        img.x * PT_PER_MM + w / 2.0,
        page_h_pt - img.y * PT_PER_MM - h / 2.0,
    );
    let matrix = |m: [f32; 6]| Operation::new("cm", m.iter().map(|v| Object::from(*v)).collect());
    ops.push(Operation::new("q", vec![]));
    // Turns are clockwise on the page; PDF's y axis points up.
    let (sin, cos) = img.rotation_deg.to_radians().sin_cos();
    ops.push(matrix([cos, -sin, sin, cos, centre.0, centre.1]));
    let [u0, v0, u1, v1] = img.crop_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (du, dv) = ((u1 - u0).max(1e-4), (v1 - v0).max(1e-4));
    if img.crop_polygon.len() >= 3 {
        for (i, &(u, v)) in img.crop_polygon.iter().enumerate() {
            let x = (u.clamp(0.0, 1.0) - 0.5) * w;
            let y = (0.5 - v.clamp(0.0, 1.0)) * h;
            ops.push(Operation::new(
                if i == 0 { "m" } else { "l" },
                vec![x.into(), y.into()],
            ));
        }
        ops.push(Operation::new("W", vec![]));
        ops.push(Operation::new("n", vec![]));
    } else if img.crop_uv.is_some() {
        ops.push(Operation::new(
            "re",
            vec![(-w / 2.0).into(), (-h / 2.0).into(), w.into(), h.into()],
        ));
        ops.push(Operation::new("W", vec![]));
        ops.push(Operation::new("n", vec![]));
    }
    let (full_w, full_h) = (w / du, h / dv);
    ops.push(matrix([
        full_w,
        0.0,
        0.0,
        full_h,
        -w / 2.0 - u0 * full_w,
        h / 2.0 + v0 * full_h - full_h,
    ]));
    ops.push(Operation::new(
        "Do",
        vec![Object::Name(name.as_bytes().to_vec())],
    ));
    ops.push(Operation::new("Q", vec![]));
}

pub(super) fn emit_vector_shape(ops: &mut Vec<Operation>, shape: &VectorShape, page_h_pt: f32) {
    use crate::model::ink::{DashStyle, HatchPattern};
    use crate::model::shapes::{apply_dash, hatch_lines, outline};
    if shape.points.len() < 2 {
        return;
    }
    let sc = shape.stroke_color;
    let width = (shape.stroke_width_mm * PT_PER_MM).max(0.5);
    let line_state = opacity(scaled_alpha(sc.a, shape.opacity));
    ops.push(Operation::new("RG", rgb_operands(sc.r, sc.g, sc.b)));
    ops.push(Operation::new("w", vec![width.into()]));
    ops.push(Operation::new("J", vec![1.into()])); // round caps
    ops.push(Operation::new("j", vec![1.into()])); // round joins
    ops.push(line_state.clone());

    for (i, path) in outline(shape).into_iter().enumerate() {
        if path.pts.is_empty() {
            continue;
        }
        if let Some(fc) = shape.fill_color.filter(|_| path.fill && path.closed) {
            ops.push(Operation::new("rg", rgb_operands(fc.r, fc.g, fc.b)));
            ops.push(opacity(scaled_alpha(fc.a, shape.opacity)));
            emit_path(ops, &path.pts, page_h_pt);
            ops.push(Operation::new("f", vec![]));
            ops.push(line_state.clone());
        }
        if shape.hatch != HatchPattern::None && path.closed && path.pts.len() >= 3 {
            ops.push(opacity(scaled_alpha(sc.a, shape.opacity * 0.7)));
            ops.push(Operation::new("w", vec![(width * 0.55).into()]));
            for (a, b) in hatch_lines(&path.pts, shape.hatch, 2.8) {
                emit_path(ops, &[a, b], page_h_pt);
            }
            ops.push(Operation::new("S", vec![]));
            ops.push(Operation::new("w", vec![width.into()]));
            ops.push(line_state.clone());
        }
        if i == 0 && shape.dash != DashStyle::Solid {
            for dash in apply_dash(&path.pts, path.closed, shape.dash, shape.stroke_width_mm) {
                emit_path(ops, &dash, page_h_pt);
            }
            ops.push(Operation::new("S", vec![]));
        } else {
            emit_path(ops, &path.pts, page_h_pt);
            ops.push(Operation::new(if path.closed { "s" } else { "S" }, vec![]));
        }
    }
}

pub(super) fn begin_ocg(
    ops: &mut Vec<Operation>,
    layer_id: Option<uuid::Uuid>,
    ocg_tags: &HashMap<uuid::Uuid, String>,
) -> bool {
    if let Some(lid) = layer_id
        && let Some(tag) = ocg_tags.get(&lid)
    {
        ops.push(Operation::new(
            "BDC",
            vec![
                Object::Name(b"OC".to_vec()),
                Object::Name(tag.as_bytes().to_vec()),
            ],
        ));
        true
    } else {
        false
    }
}

pub(super) fn end_ocg(ops: &mut Vec<Operation>, opened: bool) {
    if opened {
        ops.push(Operation::new("EMC", vec![]));
    }
}

pub(super) fn emit_watermark_pdf(
    ops: &mut Vec<Operation>,
    wm: &crate::model::document::WatermarkSpec,
    w_pt: f32,
    h_pt: f32,
) {
    let Some(txt) = wm.text.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    ops.push(Operation::new("q", vec![]));
    let (s, c) = (-wm.rotation_deg).to_radians().sin_cos();
    let cx = w_pt * 0.5;
    let cy = h_pt * 0.5;
    ops.push(Operation::new(
        "cm",
        vec![
            c.into(),
            s.into(),
            (-s).into(),
            c.into(),
            cx.into(),
            cy.into(),
        ],
    ));
    let blend = |v: u8| {
        let a = wm.opacity.clamp(0.08, 0.9);
        (v as f32 * a + 255.0 * (1.0 - a)).round() as u8
    };
    ops.push(Operation::new(
        "rg",
        rgb_operands(blend(wm.color.r), blend(wm.color.g), blend(wm.color.b)),
    ));
    let est_w = txt.len() as f32 * wm.font_size_pt * 0.28;
    emit_pdf_text(
        ops,
        "F2",
        wm.font_size_pt.clamp(12.0, 96.0),
        -est_w,
        -wm.font_size_pt * 0.3,
        txt,
    );
    ops.push(Operation::new("Q", vec![]));
}

pub(super) fn emit_measurement_pdf(
    ops: &mut Vec<Operation>,
    page: &Page,
    m: &crate::model::measurements::Measurement,
    page_h_pt: f32,
) {
    use crate::model::measurements::MeasurementKind;
    if m.points.is_empty() {
        return;
    }
    let y_pt = |y_mm: f32| page_h_pt - y_mm * PT_PER_MM;
    ops.push(Operation::new(
        "RG",
        rgb_operands(m.color.r, m.color.g, m.color.b),
    ));
    ops.push(Operation::new(
        "w",
        vec![(m.stroke_width_mm.max(0.2) * PT_PER_MM).into()],
    ));
    match m.kind {
        MeasurementKind::Count => {
            for &(px, py) in &m.points {
                let cx = px * PT_PER_MM;
                let cy = y_pt(py);
                let r = 3.0 * PT_PER_MM;
                ops.push(Operation::new(
                    "re",
                    vec![
                        (cx - r).into(),
                        (cy - r).into(),
                        (r * 2.0).into(),
                        (r * 2.0).into(),
                    ],
                ));
                ops.push(Operation::new("S", vec![]));
            }
        }
        MeasurementKind::RectangleArea => {
            if m.points.len() >= 2 {
                let (a, b) = (m.points[0], m.points[1]);
                let x = a.0.min(b.0) * PT_PER_MM;
                let top = a.1.min(b.1);
                let w = (b.0 - a.0).abs() * PT_PER_MM;
                let h = (b.1 - a.1).abs() * PT_PER_MM;
                ops.push(Operation::new(
                    "re",
                    vec![
                        x.into(),
                        (page_h_pt - (top * PT_PER_MM + h)).into(),
                        w.into(),
                        h.into(),
                    ],
                ));
                ops.push(Operation::new("S", vec![]));
            }
        }
        MeasurementKind::LinearLength
        | MeasurementKind::PolylineLength
        | MeasurementKind::Perimeter
        | MeasurementKind::PolygonArea
        | MeasurementKind::Volume => {
            if m.points.len() >= 2 {
                ops.push(Operation::new(
                    "m",
                    vec![
                        (m.points[0].0 * PT_PER_MM).into(),
                        y_pt(m.points[0].1).into(),
                    ],
                ));
                for &(px, py) in m.points.iter().skip(1) {
                    ops.push(Operation::new(
                        "l",
                        vec![(px * PT_PER_MM).into(), y_pt(py).into()],
                    ));
                }
                let closed = matches!(
                    m.kind,
                    MeasurementKind::Perimeter
                        | MeasurementKind::PolygonArea
                        | MeasurementKind::Volume
                );
                ops.push(Operation::new(if closed { "s" } else { "S" }, vec![]));
            }
        }
    }
    if m.show_caption {
        let anchor = crate::engine::measure::measurement_anchor_mm(m);
        let label_pos = m
            .leader_anchor_mm
            .unwrap_or((anchor.0 + 3.0, anchor.1 - 3.0));
        if m.leader_anchor_mm.is_some() {
            ops.push(Operation::new(
                "m",
                vec![(anchor.0 * PT_PER_MM).into(), y_pt(anchor.1).into()],
            ));
            ops.push(Operation::new(
                "l",
                vec![(label_pos.0 * PT_PER_MM).into(), y_pt(label_pos.1).into()],
            ));
            ops.push(Operation::new("S", vec![]));
        }
        let (_, cap) = crate::engine::measure::evaluate_measurement(page, m);
        ops.push(Operation::new(
            "rg",
            rgb_operands(m.color.r, m.color.g, m.color.b),
        ));
        emit_pdf_text(
            &mut *ops,
            "F1",
            9.5,
            label_pos.0 * PT_PER_MM,
            y_pt(label_pos.1),
            &cap,
        );
    }
}

pub(super) fn emit_template_ops(
    ops: &mut Vec<Operation>,
    page: &Page,
    w_mm: f32,
    h_mm: f32,
    h_pt: f32,
) {
    use crate::model::templates::{Align, Prim, Tone, geometry, strong_line, text_width};
    let lc = page.theme.line_color();
    let mc = strong_line(page.template, page.paper_look, page.theme);
    let y = |mm: f32| h_pt - mm * PT_PER_MM;
    let theme = page.theme;
    let paint = |op: &str, t: Tone| {
        let c = t.on(theme);
        Operation::new(op, rgb_operands(c.r, c.g, c.b))
    };
    let mut light = true;
    ops.push(Operation::new("RG", rgb_operands(lc.r, lc.g, lc.b)));
    ops.push(Operation::new("w", vec![0.45.into()]));
    for prim in geometry(page.template, page.paper_look, w_mm, h_mm).iter() {
        // Colour changes only when the weight of the primitive changes.
        let want_light = match prim {
            Prim::Line { heavy, .. } | Prim::Rect { heavy, .. } => !*heavy,
            Prim::Dot { .. } => true,
            Prim::Text { .. } => false,
            // These set their own colours, so the next line has to set its colour again.
            Prim::Rule { .. } | Prim::Panel { .. } | Prim::Label { .. } => light,
        };
        if want_light != light {
            light = want_light;
            let c = if light { lc } else { mc };
            ops.push(Operation::new("RG", rgb_operands(c.r, c.g, c.b)));
        }
        match prim {
            Prim::Line { a, b, .. } => {
                ops.push(Operation::new(
                    "m",
                    vec![(a.0 * PT_PER_MM).into(), y(a.1).into()],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![(b.0 * PT_PER_MM).into(), y(b.1).into()],
                ));
                ops.push(Operation::new("S", vec![]));
            }
            Prim::Rect { min, max, .. } => {
                ops.push(Operation::new(
                    "re",
                    vec![
                        (min.0 * PT_PER_MM).into(),
                        y(max.1).into(),
                        ((max.0 - min.0) * PT_PER_MM).into(),
                        ((max.1 - min.1) * PT_PER_MM).into(),
                    ],
                ));
                ops.push(Operation::new("S", vec![]));
            }
            Prim::Dot { p, r } => {
                // A filled square of the dot's diameter: crisp at any zoom and cheap.
                ops.push(Operation::new("rg", rgb_operands(lc.r, lc.g, lc.b)));
                ops.push(Operation::new(
                    "re",
                    vec![
                        ((p.0 - r) * PT_PER_MM).into(),
                        y(p.1 + r).into(),
                        (2.0 * r * PT_PER_MM).into(),
                        (2.0 * r * PT_PER_MM).into(),
                    ],
                ));
                ops.push(Operation::new("f", vec![]));
            }
            Prim::Text { p, s, size } => {
                ops.push(Operation::new("rg", rgb_operands(mc.r, mc.g, mc.b)));
                // `size` is the cap height in mm; Helvetica's em is about 1.4x that.
                emit_pdf_text(
                    ops,
                    "F1",
                    size * PT_PER_MM * 1.4,
                    p.0 * PT_PER_MM,
                    y(p.1) - size * PT_PER_MM * 0.5,
                    s,
                );
            }
            Prim::Rule { a, b, tone } => {
                ops.push(Operation::new("q", vec![]));
                ops.push(paint("RG", *tone));
                for (op, q) in [("m", a), ("l", b)] {
                    ops.push(Operation::new(
                        op,
                        vec![(q.0 * PT_PER_MM).into(), y(q.1).into()],
                    ));
                }
                ops.push(Operation::new("S", vec![]));
                ops.push(Operation::new("Q", vec![]));
            }
            Prim::Panel {
                min,
                max,
                round,
                fill,
                edge,
            } => {
                ops.push(Operation::new("q", vec![]));
                if let Some(t) = fill {
                    ops.push(paint("rg", *t));
                }
                if let Some(t) = edge {
                    ops.push(paint("RG", *t));
                }
                let (x0, x1) = (min.0 * PT_PER_MM, max.0 * PT_PER_MM);
                emit_round_rect(ops, [x0, y(max.1), x1, y(min.1)], round * PT_PER_MM);
                let op = match (fill, edge) {
                    (Some(_), Some(_)) => "B",
                    (Some(_), None) => "f",
                    _ => "S",
                };
                ops.push(Operation::new(op, vec![]));
                ops.push(Operation::new("Q", vec![]));
            }
            Prim::Label {
                p,
                s,
                size,
                align,
                tone,
                bold,
            } => {
                ops.push(paint("rg", *tone));
                let w = text_width(s, *size, *bold);
                let x = match align {
                    Align::Left => p.0,
                    Align::Center => p.0 - w * 0.5,
                    Align::Right => p.0 - w,
                };
                // Half of the height of a capital letter below the middle
                emit_pdf_text(
                    ops,
                    if *bold { "F2" } else { "F1" },
                    size * PT_PER_MM,
                    x * PT_PER_MM,
                    y(p.1 + size * 0.36),
                    s,
                );
            }
        }
    }
}

/// Outline of a box `[left, bottom, right, top]` in points with corners of radius `r`.
pub(super) fn emit_round_rect(ops: &mut Vec<Operation>, [x0, y0, x1, y1]: [f32; 4], r: f32) {
    let mut op = |name: &str, v: &[f32]| {
        ops.push(Operation::new(
            name,
            v.iter().map(|n| (*n).into()).collect(),
        ));
    };
    let r = r.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
    if r < 0.05 {
        op("re", &[x0, y0, x1 - x0, y1 - y0]);
        return;
    }
    // Control points at this distance make a curve that is a quarter circle to the eye.
    let k = r * 0.447_715;
    op("m", &[x0 + r, y0]);
    op("l", &[x1 - r, y0]);
    op("c", &[x1 - k, y0, x1, y0 + k, x1, y0 + r]);
    op("l", &[x1, y1 - r]);
    op("c", &[x1, y1 - k, x1 - k, y1, x1 - r, y1]);
    op("l", &[x0 + r, y1]);
    op("c", &[x0 + k, y1, x0, y1 - k, x0, y1 - r]);
    op("l", &[x0, y0 + r]);
    op("c", &[x0, y0 + k, x0 + k, y0, x0 + r, y0]);
    op("h", &[]);
}

/// Test fixture: append a text-annotation object to verify old revision bytes are safe.
/// Not a production save: this object is not attached to the page annotation array.
#[cfg(test)]
pub fn save_linked_pdf_incremental_checked(
    dest: &std::path::Path,
    original_pdf: &[u8],
    note_summary: &str,
    expected_rev: Option<&crate::engine::atomic_save::FileRevision>,
) -> Result<crate::engine::atomic_save::FileRevision, String> {
    let tr = crate::engine::pdf_incremental::parse_existing_trailer(original_pdf)?;
    let esc = note_summary
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    let body = format!("<< /Type /Annot /Subtype /Text /T (NoteTypeSys) /Contents ({esc}) >>")
        .into_bytes();
    let updated = crate::engine::pdf_incremental::append_incremental_update(
        original_pdf,
        &[crate::engine::pdf_incremental::IncrementalObject {
            obj_num: tr.size,
            gen_num: 0,
            body,
        }],
    )?;
    crate::engine::atomic_save::write_atomic_checked(dest, &updated, expected_rev)
}
