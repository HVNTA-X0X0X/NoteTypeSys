//! The mark of NoteTypeSys: NoteBro, a page with a folded corner, two eyes and a smile.
//!
//! `assets/brand/notesys.svg` is the drawing and `notesys-small.svg` the one for 32 pixels and less.
//! The icon of the program is blue. Inside the app the mark wears the accent colour, as [`tint`] says.

use egui::{Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};

pub const BRAND_SVG: &str = include_str!("../assets/brand/notesys.svg");
const SMALL_SVG: &str = include_str!("../assets/brand/notesys-small.svg");

pub const APP_NAME: &str = "NoteTypeSys";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_DISPLAY_TITLE: &str = "NoteTypeSys v0.7";

/// NoteBro in the colours of `accent`: the page is the accent itself, its fold a light tint, hands and
/// props a dark shade. On a light accent the face is dark, so that it can always be read.
pub fn tint(svg: &str, accent: Color32) -> String {
    let [r, g, b, _] = accent.to_array();
    let towards = |to: u8, t: f32| {
        let [r, g, b] =
            [r, g, b].map(|c| egui::lerp(f32::from(c)..=f32::from(to), t).round() as u8);
        format!("#{r:02X}{g:02X}{b:02X}")
    };
    let light = egui::Rgba::from(accent).intensity() > 0.45;
    let fold = if light {
        towards(0, 0.22)
    } else {
        towards(255, 0.64)
    };
    // The face first: a white accent would be taken for it.
    svg.replace("#FFFFFF", if light { "#1C1C1E" } else { "#fff" })
        .replace("#A9D2FF", &fold)
        .replace("#0862CC", &towards(0, 0.3))
        .replace("#0A7AFF", &towards(0, 0.0))
}

/// The icon of the program, as `size` by `size` pixels of RGBA.
pub fn rasterize(size: u32) -> Vec<u8> {
    raster(if size <= 32 { SMALL_SVG } else { BRAND_SVG }, size)
}

fn raster(svg: &str, size: u32) -> Vec<u8> {
    let n = size.max(1);
    let mut out = vec![0u8; (n as usize) * (n as usize) * 4];
    let Ok(tree) = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()) else {
        return out;
    };
    let Some(mut pm) = resvg::tiny_skia::Pixmap::new(n, n) else {
        return out;
    };
    let sz = tree.size();
    let t = resvg::tiny_skia::Transform::from_scale(n as f32 / sz.width(), n as f32 / sz.height());
    resvg::render(&tree, t, &mut pm.as_mut());
    for (dst, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(pm.pixels()) {
        let a = p.alpha();
        if a == 0 {
            dst.copy_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            dst.copy_from_slice(&[p.red(), p.green(), p.blue(), 255]);
        } else {
            let af = a as f32 / 255.0;
            dst[0] = ((p.red() as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[1] = ((p.green() as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[2] = ((p.blue() as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[3] = a;
        }
    }
    out
}

pub fn paint_emblem(painter: &Painter, rect: Rect, accent: Color32) {
    let side = rect.width().min(rect.height());
    if side < 1.0 {
        return;
    }
    let sq = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let ctx = painter.ctx();
    let px = ((side * ctx.pixels_per_point()).round() as u32)
        .clamp(32, 256)
        .next_power_of_two()
        .min(256);
    let id = egui::Id::unique(("notetypesys_brand_emblem_tex", px, accent));
    let tex = ctx
        .data(|d| d.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let svg = if px <= 32 { SMALL_SVG } else { BRAND_SVG };
            let rgba = raster(&tint(svg, accent), px);
            let img = ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba);
            let h = ctx.load_texture(
                format!("notetypesys-emblem-{px}"),
                img,
                TextureOptions::LINEAR,
            );
            ctx.data_mut(|d| d.insert_temp(id, h.clone()));
            h
        });
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(tex.id(), sq, uv, Color32::WHITE);
}

pub fn window_icon() -> egui::IconData {
    icon_data(BRAND_SVG)
}

/// The icon of the window and the taskbar in the user's accent colour.
pub fn accent_icon(accent: Color32) -> egui::IconData {
    icon_data(&tint(BRAND_SVG, accent))
}

fn icon_data(svg: &str) -> egui::IconData {
    let size = 128;
    egui::IconData {
        rgba: raster(svg, size),
        width: size,
        height: size,
    }
}

pub fn svg() -> String {
    BRAND_SVG.to_owned()
}

fn png(size: u32) -> Result<Vec<u8>, String> {
    let rgba = rasterize(size);
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    image::ImageEncoder::write_image(encoder, &rgba, size, size, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn ico() -> Result<Vec<u8>, String> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let mut images = Vec::with_capacity(SIZES.len());
    for s in SIZES {
        images.push(png(s)?);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6u32 + (SIZES.len() as u32) * 16;
    for (&s, data) in SIZES.iter().zip(&images) {
        let dim = if s >= 256 { 0u8 } else { s as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in images {
        out.extend_from_slice(&data);
    }
    Ok(out)
}

pub fn export_assets(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("notesys.svg"), svg()).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("notesys-1024.png"), png(1024)?).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("notesys.ico"), ico()?).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn the_icon_is_a_page_with_a_folded_corner_and_a_face() {
        let (n, blue) = (128, [0x0A, 0x7A, 0xFF, 255]);
        let b = rasterize(n);
        assert_eq!(px(&b, n, 0, 0)[3], 0, "round corners");
        assert_eq!(px(&b, n, n - 12, 12)[3], 0, "the cut corner");
        assert_eq!(px(&b, n, n / 2, 24), blue);
        assert_eq!(px(&b, n, 84, 40), [0xA9, 0xD2, 0xFF, 255], "the fold");
        assert_eq!(px(&b, n, 46, 68), [255; 4], "an eye");
        // The small drawing fills its square.
        assert_eq!(px(&rasterize(16), 16, 8, 0), blue);
    }

    #[test]
    fn notebro_wears_the_accent_and_keeps_a_readable_face() {
        for accent in [
            [0x0A, 0x7A, 0xFF],
            [0xFF, 0xD6, 0x0A],
            [0x1C, 0x1C, 0x1E],
            [0xFF; 3],
        ] {
            let [r, g, b] = accent;
            let colour = Color32::from_rgb(r, g, b);
            let icon = raster(&tint(BRAND_SVG, colour), 128);
            assert_eq!(px(&icon, 128, 64, 24)[..3], accent);
            let eye = px(&icon, 128, 46, 68);
            let light =
                |c: [u8; 3]| egui::Rgba::from(Color32::from_rgb(c[0], c[1], c[2])).intensity();
            let (a, e) = (light(accent), light([eye[0], eye[1], eye[2]]));
            assert!(
                (a.max(e) + 0.05) / (a.min(e) + 0.05) > 2.0,
                "{accent:?} {eye:?}"
            );
        }
    }

    #[test]
    fn svg_and_ico_are_well_formed_and_unbranded() {
        let s = svg();
        assert!(s.starts_with("<svg") && s.trim_end().ends_with("</svg>"));
        assert!(!s.to_lowercase().contains("folio"));
        let ico = ico().unwrap();
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 7);
    }
}
