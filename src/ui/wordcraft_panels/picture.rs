//! Changing a picture in a text document: turning, mirroring, cropping and its light.

use egui::{Color32, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use image::{DynamicImage, ImageFormat, imageops};

use crate::model::archive::NotebookAssets;
use crate::ui::icons::IconKind;
use crate::ui::theme::accent_color;
use crate::ui::widgets::{cmd_row, menu_divider, paper_menu, tool_chip};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Left,
    Right,
    Mirror,
    Flip,
    Grey,
    /// Lighter or darker, by levels of 255.
    Light(i32),
    Contrast(f32),
    /// What is kept: left, top, right and bottom as shares of the picture.
    Crop([f32; 4]),
}

/// The picture after an edit, in the format it had where that keeps everything.
pub fn edited(bytes: &[u8], edit: Edit) -> Result<Vec<u8>, String> {
    let format = image::guess_format(bytes).unwrap_or(ImageFormat::Png);
    let image = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let out = match edit {
        Edit::Left => image.rotate270(),
        Edit::Right => image.rotate90(),
        Edit::Mirror => image.fliph(),
        Edit::Flip => image.flipv(),
        Edit::Grey => image.grayscale(),
        Edit::Light(by) => image.brighten(by),
        Edit::Contrast(by) => image.adjust_contrast(by),
        Edit::Crop([l, t, r, b]) => {
            let (w, h) = (image.width() as f32, image.height() as f32);
            let at = |share: f32, whole: f32| (share.clamp(0.0, 1.0) * whole).round() as u32;
            let (x, y) = (at(l, w), at(t, h));
            let (wide, high) = (at(r, w).max(x + 1) - x, at(b, h).max(y + 1) - y);
            DynamicImage::ImageRgba8(
                imageops::crop_imm(&image.into_rgba8(), x, y, wide, high).to_image(),
            )
        }
    };
    let mut file = std::io::Cursor::new(Vec::new());
    let done = if format == ImageFormat::Jpeg {
        let coder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 92);
        out.into_rgb8().write_with_encoder(coder)
    } else {
        out.write_to(&mut file, ImageFormat::Png)
    };
    done.map_err(|e| e.to_string())?;
    Ok(file.into_inner())
}

/// Puts the changed picture beside the old one, so that a step back finds what was there.
pub fn change(assets: &mut NotebookAssets, key: &mut String, edit: Edit) -> Result<(), String> {
    let bytes = assets.files.materialize_lazy(key);
    let bytes = bytes.ok_or("The picture is missing")?;
    let new = edited(&bytes, edit)?;
    let (stem, end) = key.rsplit_once('.').unwrap_or((key, "png"));
    let stem = stem.split("-edit").next().unwrap_or(stem);
    let name = (1u32..)
        .map(|n| format!("{stem}-edit{n}.{end}"))
        .find(|k| !assets.files.contains_key(k))
        .unwrap_or_default();
    assets.files.insert(name.clone(), new);
    *key = name;
    Ok(())
}

fn crop_id(id: u32) -> egui::Id {
    egui::Id::unique(("word_picture_crop", id))
}

/// The button with everything that changes a picture.
/// Also says whether the description of the picture was written in.
pub fn tools(ui: &mut Ui, id: u32, alt: &mut String) -> (Option<Edit>, bool) {
    let mut out = None;
    let mut typed = false;
    let cropping = ui.data(|d| d.get_temp::<[f32; 4]>(crop_id(id)));
    if let Some(area) = cropping {
        if tool_chip(ui, "Crop", true).clicked() {
            out = Some(Edit::Crop(area));
        }
        if out.is_some() || tool_chip(ui, "Cancel", false).clicked() {
            ui.data_mut(|d| d.remove_temp::<[f32; 4]>(crop_id(id)));
        }
        return (out, typed);
    }
    let button = tool_chip(ui, "Edit picture", false);
    paper_menu(&button, |ui| {
        if cmd_row(ui, IconKind::ScaleDown, "Crop", false).clicked() {
            ui.data_mut(|d| d.insert_temp(crop_id(id), [0.0f32, 0.0, 1.0, 1.0]));
            ui.close();
        }
        menu_divider(ui);
        for (icon, label, edit) in [
            (IconKind::Rotate, "Turn right", Edit::Right),
            (IconKind::Undo, "Turn left", Edit::Left),
            (IconKind::Mirror, "Mirror", Edit::Mirror),
            (IconKind::Swap, "Flip upside down", Edit::Flip),
            (IconKind::Sun, "Lighter", Edit::Light(20)),
            (IconKind::Moon, "Darker", Edit::Light(-20)),
            (IconKind::Diamond, "More contrast", Edit::Contrast(18.0)),
            (IconKind::Palette, "Black and white", Edit::Grey),
        ] {
            if cmd_row(ui, icon, label, false).clicked() {
                out = Some(edit);
                ui.close();
            }
        }
        menu_divider(ui);
        let hint = crate::i18n::say("Description for screen readers");
        let field = egui::TextEdit::multiline(alt)
            .hint_text(hint)
            .desired_rows(2)
            .desired_width(190.0);
        typed = ui.add(field).changed();
    });
    (out, typed)
}

/// The frame for cropping over a picture, with a handle at every corner and side.
pub fn crop_frame(ui: &mut Ui, id: u32, picture: Rect) {
    let Some(mut area) = ui.data(|d| d.get_temp::<[f32; 4]>(crop_id(id))) else {
        return;
    };
    let place = |a: [f32; 4]| {
        Rect::from_min_max(
            picture.lerp_inside(vec2(a[0], a[1])),
            picture.lerp_inside(vec2(a[2], a[3])),
        )
    };
    const LEAST: f32 = 0.05;
    for (n, (x, y)) in [
        (0, 0),
        (1, 0),
        (2, 0),
        (0, 1),
        (2, 1),
        (0, 2),
        (1, 2),
        (2, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let kept = place(area);
        let at = kept.lerp_inside(vec2(x as f32 / 2.0, y as f32 / 2.0));
        let grip = Rect::from_center_size(at, Vec2::splat(22.0));
        let r = ui.interact(grip, crop_id(id).with(n), Sense::drag());
        let cursor = match (x, y) {
            (0, 0) | (2, 2) => egui::CursorIcon::ResizeNwSe,
            (2, 0) | (0, 2) => egui::CursorIcon::ResizeNeSw,
            (1, _) => egui::CursorIcon::ResizeVertical,
            _ => egui::CursorIcon::ResizeHorizontal,
        };
        let r = r.on_hover_cursor(cursor);
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let share = (p - picture.min) / picture.size();
            match x {
                0 => area[0] = share.x.clamp(0.0, area[2] - LEAST),
                2 => area[2] = share.x.clamp(area[0] + LEAST, 1.0),
                _ => {}
            }
            match y {
                0 => area[1] = share.y.clamp(0.0, area[3] - LEAST),
                2 => area[3] = share.y.clamp(area[1] + LEAST, 1.0),
                _ => {}
            }
        }
    }
    let kept = place(area);
    let shade = Color32::from_black_alpha(130);
    let p = ui.painter();
    for dark in [
        Rect::from_min_max(picture.min, pos2(picture.right(), kept.top())),
        Rect::from_min_max(pos2(picture.left(), kept.bottom()), picture.max),
        Rect::from_min_max(pos2(picture.left(), kept.top()), kept.left_bottom()),
        Rect::from_min_max(kept.right_top(), pos2(picture.right(), kept.bottom())),
    ] {
        p.rect_filled(dark, 0.0, shade);
    }
    let line = Stroke::new(1.5_f32, accent_color());
    p.rect_stroke(kept, 0.0, line, egui::StrokeKind::Inside);
    for (x, y) in [
        (0.0, 0.0),
        (0.5, 0.0),
        (1.0, 0.0),
        (0.0, 0.5),
        (1.0, 0.5),
        (0.0, 1.0),
        (0.5, 1.0),
        (1.0, 1.0),
    ] {
        let at = kept.lerp_inside(vec2(x, y));
        p.circle(at, 5.0, Color32::WHITE, line);
    }
    ui.data_mut(|d| d.insert_temp(crop_id(id), area));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_turned_and_cropped() {
        let mut img = image::RgbaImage::new(8, 4);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let read = |b: &[u8]| image::load_from_memory(b).unwrap().into_rgba8();
        let right = read(&edited(&png, Edit::Right).unwrap());
        assert_eq!(right.dimensions(), (4, 8));
        assert_eq!(right.get_pixel(3, 0).0, [255, 0, 0, 255]);
        let back = edited(&edited(&png, Edit::Right).unwrap(), Edit::Left).unwrap();
        assert_eq!(read(&back), img);
        let part = read(&edited(&png, Edit::Crop([0.0, 0.0, 0.5, 0.5])).unwrap());
        assert_eq!(part.dimensions(), (4, 2));
        let mut assets = NotebookAssets::default();
        assets.files.insert("a.png".into(), png);
        let mut key = "a.png".to_owned();
        change(&mut assets, &mut key, Edit::Grey).unwrap();
        change(&mut assets, &mut key, Edit::Flip).unwrap();
        assert_eq!(key, "a-edit2.png");
        assert!(assets.files.contains_key("a.png"), "the old one stays");
    }
}
