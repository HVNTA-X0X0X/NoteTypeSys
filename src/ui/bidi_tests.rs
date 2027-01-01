//! Arabic runs from right to left, with numbers and Latin names inside it from left to right.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Galley, text::CharIndex,
};
use std::sync::Arc;

fn font(names: &[&str]) -> Option<Vec<u8>> {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
    names
        .iter()
        .find_map(|f| std::fs::read(format!("{windows}\\Fonts\\{f}")).ok())
}

/// Lays out text with a Windows font that has Arabic. `None` where there is none.
fn galley(text: &str, wrap: f32) -> Option<Arc<Galley>> {
    galley_in(
        font(&["segoeui.ttf", "DejaVuSans.ttf", "arial.ttf"])?,
        text,
        wrap,
    )
}

fn galley_in(font: Vec<u8>, text: &str, wrap: f32) -> Option<Arc<Galley>> {
    let ctx = egui::Context::default();
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("arabic".to_owned(), Arc::new(FontData::from_owned(font)));
    fonts
        .families
        .insert(FontFamily::Proportional, vec!["arabic".to_owned()]);
    ctx.set_fonts(fonts);
    let mut out = None;
    let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
        out = Some(ui.fonts_mut(|f| {
            f.layout(
                text.to_owned(),
                FontId::proportional(16.0),
                Color32::BLACK,
                wrap,
            )
        }));
    });
    drawn.textures_delta.clear();
    out
}

/// The text of a row, as it is seen from left to right.
fn seen(galley: &Galley, row: usize) -> String {
    let mut glyphs: Vec<_> = galley.rows[row]
        .glyphs
        .iter()
        .filter(|g| g.advance_width > 0.0)
        .collect();
    glyphs.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
    glyphs.iter().map(|g| g.chr).collect()
}

#[test]
fn arabic_is_laid_out_from_right_to_left() {
    let Some(galley) = galley("حفظ PDF 12 هنا", f32::INFINITY) else {
        return;
    };
    let row = &galley.rows[0];
    assert!(row.row.rtl);
    assert_eq!(row.glyphs.len(), galley.text().chars().count());
    assert_eq!(seen(&galley, 0), "انه PDF 12 ظفح");
    // Nothing overlaps, nothing is left out.
    let width: f32 = row.glyphs.iter().map(|g| g.advance_width).sum();
    assert!((width - row.size.x).abs() < 1.5, "{width} {}", row.size.x);
}

#[test]
fn latin_text_with_an_arabic_word_keeps_its_direction() {
    let Some(galley) = galley("Open قلم now, please", f32::INFINITY) else {
        return;
    };
    assert!(!galley.rows[0].row.rtl);
    assert_eq!(seen(&galley, 0), "Open ملق now, please");
}

#[test]
fn every_character_can_be_reached_and_clicked() {
    let Some(galley) = galley("ملف PDF جديد", f32::INFINITY) else {
        return;
    };
    let row = &galley.rows[0];
    // The start is at the right, the end at the left.
    assert!(row.x_offset(CharIndex(0)) > row.x_offset(CharIndex(row.glyphs.len())));
    for (i, glyph) in row.glyphs.iter().enumerate() {
        if glyph.advance_width > 0.0 {
            let start = if glyph.rtl { 0.9 } else { 0.1 };
            let x = glyph.pos.x + start * glyph.advance_width;
            assert_eq!(row.char_at(x), CharIndex(i), "{:?}", glyph.chr);
        }
    }
    // A selection over the Arabic word and the name is in one piece only if it is one on screen.
    assert_eq!(row.spans(0..row.glyphs.len()).len(), 1);
    assert_eq!(row.spans(0..5).len(), 2);
}

#[test]
fn wrapped_arabic_lines_end_at_the_same_right_edge() {
    let text = "تبقى ملاحظاتك على هذا الجهاز ولا تُرفع أبدًا إلى أي مكان آخر دون إذنك\nسطر قصير";
    let Some(galley) = galley(text, 160.0) else {
        return;
    };
    assert!(galley.rows.len() > 2);
    let right = |i: usize| galley.rows[i].rect().right();
    for i in 1..galley.rows.len() {
        assert!((right(i) - right(0)).abs() <= 1.0, "{i}");
    }
    let first = &galley.rows[0].glyphs;
    let start = first.first().map(|g| g.max_x());
    assert!(first.iter().all(|g| Some(g.max_x()) <= start));
}

#[test]
fn letters_drawn_in_pieces_stay_one_character_each() {
    // These fonts draw dots and split vowels on their own.
    for (names, text) in [
        (
            ["NotoSansArabic-Regular.ttf", "segoeui.ttf"],
            "نوٹ بک بنائیں، یا اس ونڈو میں PDF، تصویر یا پورا فولڈر چھوڑ دیں۔",
        ),
        (["Nirmala.ttc", "Nirmala.ttf"], "கொள்கை PDF போதும் சௌகரியம்"),
        (["Nirmala.ttc", "Nirmala.ttf"], "కొత్త నోట్‌బుక్‌లో PDF చేర్చండి"),
    ] {
        let Some(font) = font(&names) else {
            continue;
        };
        for wrap in [f32::INFINITY, 120.0] {
            let galley = galley_in(font.clone(), text, wrap).unwrap();
            let glyphs: Vec<_> = galley.rows.iter().flat_map(|r| &r.row.glyphs).collect();
            let read: String = glyphs.iter().map(|g| g.chr).collect();
            assert_eq!(read, text);
            for p in 0..galley.rows.len() {
                if galley.rows[p].text().contains("PDF") {
                    assert!(seen(&galley, p).contains("PDF"), "{}", seen(&galley, p));
                }
            }
        }
    }
}
