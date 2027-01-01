//! SVG export: pages as real vector art (pressure-shaped pen outlines, shapes, text, paper).
//! The page-to-SVG idea comes from nebo-rs' exporter (MIT); the pen outlines reuse NoteTypeSys'
//! own variable-width ink geometry so exported strokes look like the on-screen ones.

use std::fmt::Write as _;

use crate::engine::smoothing::{catmull_rom_adaptive, centre_line, compute_sample_radius_mm};
use crate::model::archive::NotebookAssets;
use crate::model::document::{Notebook, Page};
use crate::model::ink::{DashStyle, HatchPattern, PageImage, PenTool, RgbaColor, Stroke};
use crate::model::shapes::apply_dash;

fn css(c: RgbaColor) -> String {
    format!("rgb({},{},{})", c.r, c.g, c.b)
}

fn ink(c: RgbaColor, dark: bool) -> RgbaColor {
    if dark { c.adapt_for_dark() } else { c }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

type StrokeOutline = (Vec<(f32, f32)>, Vec<(f32, f32, f32)>);

/// Closed outline polygon (mm) of a pen stroke plus its round end caps.
fn stroke_outline(stroke: &Stroke) -> Option<StrokeOutline> {
    if stroke.samples.len() < 2 {
        return None;
    }
    let pts = catmull_rom_adaptive(&stroke.samples, 4, 10.0);
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let (mut left, mut right) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (nx, ny) = (-dy / len, dx / len);
        let r = compute_sample_radius_mm(stroke.tool, stroke.base_width_mm, &pts, i).max(0.08);
        left.push((pts[i].x + nx * r, pts[i].y + ny * r));
        right.push((pts[i].x - nx * r, pts[i].y - ny * r));
    }
    let mut poly = left;
    poly.extend(right.into_iter().rev());
    let r0 = compute_sample_radius_mm(stroke.tool, stroke.base_width_mm, &pts, 0).max(0.08);
    let r1 = compute_sample_radius_mm(stroke.tool, stroke.base_width_mm, &pts, n - 1).max(0.08);
    Some((
        poly,
        vec![(pts[0].x, pts[0].y, r0), (pts[n - 1].x, pts[n - 1].y, r1)],
    ))
}

/// `M x y L x y ...` through the points.
fn path_data(pts: &[(f32, f32)]) -> String {
    pts.iter()
        .enumerate()
        .map(|(i, p)| format!("{}{:.2} {:.2}", if i == 0 { "M" } else { " L" }, p.0, p.1))
        .collect()
}

/// A picture with its rotation and crop, stored inside the file.
fn draw_text_box(s: &mut String, tb: &crate::model::ink::TextBox, color: &str) {
    use super::text_outline::{PAD_MM, Style, layout};
    let _ = write!(
        s,
        "  <g fill=\"{color}\" fill-opacity=\"{:.3}\" font-family=\"{}Allo, Segoe UI, Arial, sans-serif\" font-size=\"{:.3}\"{}{}{} transform=\"rotate({:.3} {:.2} {:.2})\">",
        f32::from(tb.color.a) / 255.0,
        tb.font
            .as_ref()
            .map_or(String::new(), |f| format!("{}, ", esc(f))),
        tb.font_size_pt * 25.4 / 72.0,
        if tb.bold { " font-weight=\"600\"" } else { "" },
        if tb.italic {
            " font-style=\"italic\""
        } else {
            ""
        },
        if tb.underline {
            " text-decoration=\"underline\""
        } else {
            ""
        },
        tb.rotation_deg,
        tb.x + tb.width / 2.0,
        tb.y + tb.height / 2.0,
    );
    if let Some(c) = tb.background.filter(|c| c.a > 0) {
        let _ = write!(
            s,
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"1\" fill=\"{}\" fill-opacity=\"{:.3}\"/>",
            tb.x,
            tb.y,
            tb.width,
            tb.height,
            css(c),
            f32::from(c.a) / 255.0
        );
    }
    for line in layout(&tb.text, &Style::of(tb)) {
        if !line.text.is_empty() {
            // The length keeps lines in place where another font has to stand in.
            let _ = write!(
                s,
                "<text x=\"{:.2}\" y=\"{:.2}\" textLength=\"{:.2}\" xml:space=\"preserve\">{}</text>",
                tb.x + PAD_MM + line.x,
                tb.y + PAD_MM + line.baseline,
                line.width,
                esc(&line.text)
            );
        }
    }
    s.push_str("</g>\n");
}

fn image_tag(img: &PageImage, bytes: &[u8], clip_id: usize) -> Option<String> {
    let mime = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        _ => return None,
    };
    let [u0, v0, u1, v1] = img.crop_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (w, h) = (
        img.width / (u1 - u0).max(1e-4),
        img.height / (v1 - v0).max(1e-4),
    );
    let outline: Vec<(f32, f32)> = if img.crop_polygon.len() >= 3 {
        img.crop_polygon.clone()
    } else {
        vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
    };
    let outline: Vec<(f32, f32)> = outline
        .iter()
        .map(|&(u, v)| {
            (
                img.x + u.clamp(0.0, 1.0) * img.width,
                img.y + v.clamp(0.0, 1.0) * img.height,
            )
        })
        .collect();
    let (clip, clip_ref) = if img.crop_uv.is_some() || img.crop_polygon.len() >= 3 {
        (
            format!(
                "<clipPath id=\"crop{clip_id}\"><path d=\"{} Z\"/></clipPath>",
                path_data(&outline)
            ),
            format!(" clip-path=\"url(#crop{clip_id})\""),
        )
    } else {
        (String::new(), String::new())
    };
    Some(format!(
        "  <g transform=\"rotate({:.3} {:.2} {:.2})\">{clip}<g{clip_ref}><image x=\"{:.2}\" y=\"{:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" preserveAspectRatio=\"none\" href=\"data:{mime};base64,{}\"/></g></g>\n",
        img.rotation_deg,
        img.x + img.width / 2.0,
        img.y + img.height / 2.0,
        img.x - u0 * w,
        img.y - v0 * h,
        super::base64::encode(bytes)
    ))
}

/// One page of a notebook with its pictures and, for an annotated PDF, the PDF page underneath.
/// Hidden layers are left out.
pub fn notebook_page_to_svg(
    nb: &Notebook,
    assets: &NotebookAssets,
    index: usize,
) -> Result<String, String> {
    use crate::model::layers::{is_layer_visible, retain_layers};
    let clean = super::pdf_redact::safe(nb, &assets.files)?;
    let (nb, assets) = clean.as_ref().map_or((nb, assets), |c| (&c.0, &c.1));
    let mut page = nb.pages.get(index).ok_or("No such page")?.clone();
    retain_layers(&mut page, |id| {
        is_layer_visible(&nb.layers, nb.focus_layer_id, id)
    });
    let (w, h) = page.effective_dimensions_mm();
    let mut under = String::new();
    if page.pdf_page_index.is_some() || page.background_asset.is_some() {
        let paper = super::pdf_io::render_page_png(
            nb,
            assets,
            index,
            2000,
            super::pdf_io::ExportLayers {
                annotations: false,
                ..Default::default()
            },
        )?;
        let full = PageImage {
            width: w,
            height: h,
            ..Default::default()
        };
        under.extend(image_tag(&full, &paper, 0));
    }
    for (i, img) in page.images.iter().enumerate() {
        if let Some(bytes) = assets.files.get(&img.asset_name) {
            under.extend(image_tag(img, bytes, i + 1));
        }
    }
    Ok(draw_page(&page, true, &under))
}

fn draw_page(page: &Page, include_background: bool, under_ink: &str) -> String {
    let (w, h) = page.effective_dimensions_mm();
    let dark = page.theme.dark_paper();
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}mm\" height=\"{h:.2}mm\" viewBox=\"0 0 {w:.2} {h:.2}\">\n"
    );
    if include_background {
        s.push_str(&format!(
            "  <rect width=\"{w:.2}\" height=\"{h:.2}\" fill=\"{}\"/>\n",
            css(page.theme.bg_color())
        ));
        let light = css(page.theme.line_color());
        let heavy = css(crate::model::templates::strong_line(
            page.template,
            page.paper_look,
            page.theme,
        ));
        for prim in crate::model::templates::geometry(page.template, page.paper_look, w, h).iter() {
            use crate::model::templates::{Align, Prim};
            match prim {
                Prim::Line { a, b, heavy: hv } => s.push_str(&format!(
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"0.16\"/>\n",
                    a.0, a.1, b.0, b.1, if *hv { &heavy } else { &light }
                )),
                Prim::Rect { min, max, heavy: hv } => s.push_str(&format!(
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"0.16\"/>\n",
                    min.0, min.1, max.0 - min.0, max.1 - min.1, if *hv { &heavy } else { &light }
                )),
                Prim::Dot { p, r } => s.push_str(&format!("  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{}\"/>\n", p.0, p.1, r, light)),
                Prim::Text { p, s: text, size } => s.push_str(&format!(
                    "  <text x=\"{:.2}\" y=\"{:.2}\" font-size=\"{:.2}\" font-family=\"Helvetica, Arial, sans-serif\" dominant-baseline=\"middle\" fill=\"{}\">{}</text>\n",
                    p.0, p.1, size * 1.4, heavy, text.replace('&', "&amp;").replace('<', "&lt;")
                )),
                Prim::Rule { a, b, tone } => s.push_str(&format!(
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"0.16\"/>\n",
                    a.0, a.1, b.0, b.1, css(tone.on(page.theme))
                )),
                Prim::Panel { min, max, round, fill, edge } => s.push_str(&format!(
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{round:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"0.16\"/>\n",
                    min.0, min.1, max.0 - min.0, max.1 - min.1,
                    fill.map_or_else(|| "none".to_owned(), |t| css(t.on(page.theme))),
                    edge.map_or_else(|| "none".to_owned(), |t| css(t.on(page.theme))),
                )),
                Prim::Label { p, s: text, size, align, tone, bold } => s.push_str(&format!(
                    "  <text x=\"{:.2}\" y=\"{:.2}\" font-size=\"{size:.2}\" font-family=\"Helvetica, Arial, sans-serif\" font-weight=\"{}\" text-anchor=\"{}\" fill=\"{}\">{}</text>\n",
                    p.0, p.1 + size * 0.36,
                    if *bold { 700 } else { 400 },
                    match align { Align::Left => "start", Align::Center => "middle", Align::Right => "end" },
                    css(tone.on(page.theme)),
                    text.replace('&', "&amp;").replace('<', "&lt;")
                )),
            }
        }
    }

    s.push_str(under_ink);

    // Highlighters underneath, then pens.
    let mut order: Vec<&Stroke> = page
        .strokes
        .iter()
        .filter(|s| s.tool == PenTool::Highlighter)
        .collect();
    order.extend(
        page.strokes
            .iter()
            .filter(|s| s.tool != PenTool::Highlighter),
    );
    for st in order {
        let col = ink(st.color, dark);
        let alpha = |a: u8| f32::from(a) / 255.0;
        if let Some(fill) = st.fill_color() {
            s.push_str(&format!(
                "  <path d=\"{} Z\" fill=\"{}\" fill-opacity=\"{:.3}\"/>\n",
                path_data(&centre_line(st)),
                css(col),
                alpha(fill.a)
            ));
        }
        if st.tool == PenTool::Highlighter || st.dash != DashStyle::Solid {
            let d: String = apply_dash(&centre_line(st), false, st.dash, st.base_width_mm)
                .iter()
                .map(|dash| path_data(dash))
                .collect();
            s.push_str(&format!(
                "  <path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{:.2}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                css(col),
                alpha(col.a),
                st.base_width_mm
            ));
        } else if let Some((poly, caps)) = stroke_outline(st) {
            let d: String = poly
                .iter()
                .enumerate()
                .map(|(i, p)| format!("{}{:.2} {:.2}", if i == 0 { "M" } else { " L" }, p.0, p.1))
                .collect();
            s.push_str(&format!("  <path d=\"{d} Z\" fill=\"{}\"/>\n", css(col)));
            for (cx, cy, r) in caps {
                s.push_str(&format!(
                    "  <circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\" fill=\"{}\"/>\n",
                    css(col)
                ));
            }
        }
    }

    for sh in &page.shapes {
        if sh.points.len() < 2 {
            continue;
        }
        let col = css(ink(sh.stroke_color, dark));
        let fill = sh
            .fill_color
            .map(|c| css(ink(c, dark)))
            .unwrap_or_else(|| "none".into());
        let sw = sh.stroke_width_mm;
        let opacity = |a: u8| f32::from(a) / 255.0 * sh.opacity.clamp(0.0, 1.0);
        let line = opacity(sh.stroke_color.a);
        for (i, path) in crate::model::shapes::outline(sh).into_iter().enumerate() {
            if let Some(c) = sh.fill_color.filter(|_| path.fill && path.closed) {
                s.push_str(&format!(
                    "  <path d=\"{} Z\" fill=\"{fill}\" fill-opacity=\"{:.3}\"/>\n",
                    path_data(&path.pts),
                    opacity(c.a)
                ));
            }
            if sh.hatch != HatchPattern::None && path.closed && path.pts.len() >= 3 {
                let d: String = crate::model::shapes::hatch_lines(&path.pts, sh.hatch, 2.8)
                    .iter()
                    .map(|&(a, b)| path_data(&[a, b]))
                    .collect();
                s.push_str(&format!(
                    "  <path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-opacity=\"{:.3}\" stroke-width=\"{:.2}\"/>\n",
                    line * 0.7,
                    sw * 0.55
                ));
            }
            let d = if i == 0 && sh.dash != DashStyle::Solid {
                apply_dash(&path.pts, path.closed, sh.dash, sw)
                    .iter()
                    .map(|dash| path_data(dash))
                    .collect()
            } else if path.closed {
                path_data(&path.pts) + " Z"
            } else {
                path_data(&path.pts)
            };
            s.push_str(&format!("  <path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-opacity=\"{line:.3}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n"));
        }
    }

    for tb in &page.text_boxes {
        draw_text_box(&mut s, tb, &css(ink(tb.color, dark)));
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
pub fn page_to_svg(page: &Page, include_background: bool) -> String {
    draw_page(page, include_background, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::StrokeSample;

    #[test]
    fn svg_contains_vector_ink_and_valid_envelope() {
        let mut page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::White);
        let samples: Vec<StrokeSample> = (0..20)
            .map(|i| StrokeSample {
                x: 20.0 + i as f32 * 3.0,
                y: 40.0 + (i as f32 * 0.4).sin() * 5.0,
                pressure: 0.3 + i as f32 * 0.03,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i * 8,
                twist: 0.0,
            })
            .collect();
        page.strokes.push(Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(10, 20, 30),
            0.7,
            samples,
        ));
        let svg = page_to_svg(&page, true);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<path d=\"M") && svg.contains(" Z\""));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(page_to_svg(&page, false).len() < svg.len());
    }

    #[test]
    fn dump_demo_svg_when_asked() {
        let Ok(out) = std::env::var("NOTESYS_DUMP_SVG") else {
            return;
        };
        let mut page = Page::new(PaperSize::A4, PaperTemplate::RuledNarrow, PaperTheme::Cream);
        let wave: Vec<StrokeSample> = (0..80)
            .map(|i| StrokeSample {
                x: 25.0 + i as f32 * 1.8,
                y: 60.0 + (i as f32 * 0.22).sin() * 12.0,
                pressure: 0.25 + 0.7 * ((i as f32 / 80.0) * std::f32::consts::PI).sin(),
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_ms: i * 8,
                twist: 0.0,
            })
            .collect();
        page.strokes.push(Stroke::new(
            PenTool::FountainPen,
            RgbaColor::rgb(20, 40, 120),
            1.4,
            wave,
        ));
        let loopy: Vec<StrokeSample> = (0..120)
            .map(|i| {
                let a = i as f32 * 0.16;
                StrokeSample {
                    x: 105.0 + (8.0 + a * 1.4) * a.cos(),
                    y: 130.0 + (8.0 + a * 1.4) * a.sin(),
                    pressure: 0.6,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: i * 8,
                    twist: 0.0,
                }
            })
            .collect();
        page.strokes.push(Stroke::new(
            PenTool::BrushPen,
            RgbaColor::rgb(190, 40, 60),
            1.6,
            loopy,
        ));
        std::fs::write(out, page_to_svg(&page, true)).unwrap();
    }
}

#[cfg(test)]
mod template_sheet {
    use super::*;
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};

    /// `TEMPLATE_SHEET=/some/dir cargo test template_sheet::dump -- --ignored` writes one SVG per
    /// template, to eyeball the paper.
    #[test]
    #[ignore]
    fn dump() {
        let Ok(dir) = std::env::var("TEMPLATE_SHEET") else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        for t in PaperTemplate::ALL {
            let nb = Notebook::new(
                "t",
                None,
                CoverStyle::Bright,
                PaperSize::A4,
                t,
                PaperTheme::White,
            );
            let page = nb.pages.last().unwrap();
            std::fs::write(format!("{dir}/{t:?}.svg"), page_to_svg(page, true)).unwrap();
        }
    }
}
