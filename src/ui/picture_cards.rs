//! Cards from a picture: cover the parts to be learnt, and each becomes a card.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, dropdown, group, row, settings_sheet};
use crate::engine::knowledge_blocks as files;
use crate::model::library::{Flashcard, OcclusionMask};

#[derive(Default)]
pub struct PictureCards {
    open: bool,
    /// Name of the stored picture.
    image: Option<String>,
    from: Option<(Uuid, usize)>,
    masks: Vec<OcclusionMask>,
    drag: Option<Pos2>,
    /// The set the cards go to; none for a new one.
    set: Option<Uuid>,
}

pub fn open(app: &mut NoteSysApp) {
    let set = app.study.selected_deck_id.filter(|id| {
        let mut own = app.library.own_sets();
        own.any(|d| d.id == *id)
    });
    app.picture_cards = PictureCards {
        open: true,
        set,
        ..PictureCards::default()
    };
}

/// Where a part of the picture is on the screen.
fn place(pic: Rect, m: &OcclusionMask) -> Rect {
    Rect::from_min_size(
        pic.min + Vec2::new(m.x * pic.width(), m.y * pic.height()),
        Vec2::new(m.w * pic.width(), m.h * pic.height()),
    )
}

/// The picture scaled into the room there is. `None` while it is being read.
fn picture(ui: &mut Ui, name: &str, room: Vec2, sense: Sense) -> Option<(Rect, egui::Response)> {
    let Some(tex) = super::knowledge_blocks::texture(ui.ctx(), name) else {
        ui.allocate_exact_size(room, Sense::hover());
        return None;
    };
    let size = tex.resolution_vec2();
    let size = size * (room.x / size.x).min(room.y / size.y).min(1.5);
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
    let edge = Stroke::new(1.0_f32, border_subtle());
    ui.painter()
        .rect_stroke(rect, 0.0, edge, StrokeKind::Outside);
    Some((rect, resp))
}

/// The picture of a card with its parts covered. The one in question is open with the answer.
pub fn face(ui: &mut Ui, card: &Flashcard, open: bool) {
    let Some(name) = &card.image else { return };
    let room = Vec2::new(ui.available_width(), 340.0);
    let Some((pic, _)) = picture(ui, name, room, Sense::hover()) else {
        return;
    };
    let this = card.cloze_index.map(usize::from);
    for (i, m) in card.occlusion_masks.iter().enumerate() {
        let r = place(pic, m);
        let asked = this == Some(i);
        if asked && open {
            let line = Stroke::new(2.0_f32, accent_color());
            ui.painter().rect_stroke(r, 4.0, line, StrokeKind::Outside);
            continue;
        }
        let color = if asked { accent_color() } else { bg_popover() };
        ui.painter().rect_filled(r, 4.0, color);
        ui.painter().rect_stroke(
            r,
            4.0,
            Stroke::new(1.0_f32, border_subtle()),
            StrokeKind::Inside,
        );
        if asked {
            let font = FontId::new(15.0, semibold_family());
            let c = Color32::WHITE;
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, "?", font, c);
        }
    }
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.picture_cards.open {
        return;
    }
    let mut me = std::mem::take(&mut app.picture_cards);
    let n = me.masks.len();
    let done = match n {
        0 => "Close".to_owned(),
        1 => "Add 1 card".to_owned(),
        n => format!("Add {n} cards"),
    };
    let sheet = settings_sheet(
        ctx,
        "picture_cards",
        "Cards from a picture",
        &done,
        660.0,
        640.0,
        |ui| sources_and_masks(ui, app, &mut me),
    );
    if sheet.cancel || (sheet.done && n == 0) {
        return;
    }
    if !sheet.done {
        app.picture_cards = me;
        return;
    }
    let set = me
        .set
        .and_then(|id| app.library.flashcard_decks.iter_mut().find(|d| d.id == id));
    let deck = match set {
        Some(d) => d,
        None => app.library.set_named("Pictures"),
    };
    for (i, m) in me.masks.iter().enumerate() {
        let mut c = Flashcard::new("What is covered here?", m.label.trim());
        c.image.clone_from(&me.image);
        c.occlusion_masks.clone_from(&me.masks);
        c.cloze_index = Some(i as u8);
        c.source_notebook_id = me.from.map(|f| f.0);
        c.source_page = me.from.map(|f| f.1);
        deck.cards.push(c);
    }
    let title = deck.title.clone();
    app.persist_library();
    app.notify(if n == 1 {
        format!("1 card added to {title}")
    } else {
        format!("{n} cards added to {title}")
    });
}

fn store(app: &mut NoteSysApp, me: &mut PictureCards, name: &str, bytes: &[u8]) {
    match files::store_bytes(name, bytes) {
        Ok(name) => {
            me.image = Some(name);
            me.masks.clear();
            me.from = None;
        }
        Err(e) => app.notify(format!("Could not keep the picture: {e}")),
    }
}

fn sources_and_masks(ui: &mut Ui, app: &mut NoteSysApp, me: &mut PictureCards) {
    ui.horizontal(|ui| {
        let first = me.image.is_none();
        if action_button(ui, Some(IconKind::Image), "Choose a picture\u{2026}", first).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Pictures", &files::IMAGE_TYPES)
                .pick_file()
        {
            match std::fs::read(&path) {
                Ok(bytes) => store(app, me, &path.to_string_lossy(), &bytes),
                Err(e) => app.notify(format!("Could not read the picture: {e}")),
            }
        }
        if action_button(ui, None, "Paste", false).clicked() {
            match super::state::clipboard_png() {
                Some(png) => store(app, me, "pasted.png", &png),
                None => app.notify("There is no picture to paste"),
            }
        }
        if !app.open_docs.is_empty()
            && action_button(ui, Some(IconKind::Page), "Page of the notebook", false).clicked()
        {
            let page = app.active_doc().map(|d| {
                let i = d.active_page;
                let png =
                    crate::engine::pdf_io::render_page_preview_png(&d.notebook, &d.assets, i, 1400);
                (d.notebook.id, i, png)
            });
            match page {
                Some((id, i, Ok(png))) => {
                    store(app, me, "page.png", &png);
                    me.from = Some((id, i));
                }
                Some((_, _, Err(e))) => app.notify(format!("Could not draw the page: {e}")),
                None => {}
            }
        }
    });
    ui.add_space(10.0);
    let Some(name) = me.image.clone() else {
        ui.label(
            egui::RichText::new(
                "Pick a diagram, a map or a page. Then drag over the parts you want to learn.",
            )
            .color(text_secondary()),
        );
        return;
    };
    let room = Vec2::new(ui.available_width(), 360.0);
    let shown = ui.vertical_centered(|ui| picture(ui, &name, room, Sense::click_and_drag()));
    let Some((pic, resp)) = shown.inner else {
        return;
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Picture to cover"));
    edit_masks(ui, me, pic, &resp);
    ui.label(
        egui::RichText::new(if me.masks.is_empty() {
            "Drag over the parts you want to learn."
        } else {
            "Click a part to uncover it again."
        })
        .size(12.5)
        .color(text_muted()),
    );
    if !me.masks.is_empty() {
        group(ui, "What is there", "You can leave these empty.", |ui| {
            for (i, m) in me.masks.iter_mut().enumerate() {
                row(ui, i == 0, &format!("Part {}", i + 1), |ui| {
                    ui.add(
                        line_edit(&mut m.label)
                            .hint_text("Name")
                            .desired_width(320.0),
                    );
                });
            }
        });
    }
    group(ui, "", "", |ui| {
        row(ui, true, "Add to", |ui| {
            let mut sets: Vec<(Option<Uuid>, String)> = vec![(None, "Pictures".into())];
            let own = app.library.own_sets().filter(|d| d.title != "Pictures");
            sets.extend(own.map(|d| (Some(d.id), d.title.clone())));
            let list: Vec<(Option<Uuid>, &str)> =
                sets.iter().map(|(id, t)| (*id, t.as_str())).collect();
            let label = list
                .iter()
                .find(|s| s.0 == me.set)
                .map_or("Pictures", |s| s.1);
            dropdown(ui, "picture_cards_set", label, &mut me.set, &list);
        });
    });
}

fn edit_masks(ui: &Ui, me: &mut PictureCards, pic: Rect, resp: &egui::Response) {
    if resp.drag_started() {
        me.drag = ui.input(|i| i.pointer.press_origin());
    }
    let to = resp.interact_pointer_pos();
    if let (Some(a), Some(b)) = (me.drag, to) {
        let live = Rect::from_two_pos(a, b).intersect(pic);
        let fill = accent_color().gamma_multiply(0.35);
        ui.painter().rect_filled(live, 4.0, fill);
        if resp.drag_stopped() {
            me.drag = None;
            // 200 parts are far more than a picture can hold; the number has to fit a byte.
            if live.width() > 6.0 && live.height() > 6.0 && me.masks.len() < 200 {
                me.masks.push(OcclusionMask {
                    x: (live.left() - pic.left()) / pic.width(),
                    y: (live.top() - pic.top()) / pic.height(),
                    w: live.width() / pic.width(),
                    h: live.height() / pic.height(),
                    label: String::new(),
                });
            }
        }
    }
    if resp.clicked()
        && let Some(p) = to
        && let Some(i) = me.masks.iter().rposition(|m| place(pic, m).contains(p))
    {
        me.masks.remove(i);
    }
    for (i, m) in me.masks.iter().enumerate() {
        let r = place(pic, m);
        ui.painter()
            .rect_filled(r, 4.0, accent_color().gamma_multiply(0.85));
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            i + 1,
            FontId::new(13.0, semibold_family()),
            Color32::WHITE,
        );
    }
}
