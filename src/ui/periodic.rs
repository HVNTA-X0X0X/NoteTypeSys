//! The periodic table: one sheet for physics, one for chemistry, and all there is on an element.

use egui::{
    Align2, Color32, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::motion_components::tab_pill_compact;
use super::theme::*;
use super::widgets::{group, row};
use crate::engine::elements::{self, Element, Family, State};
use crate::i18n::{fill, say};
use crate::ui::spoken::Tip as _;

#[derive(Default)]
pub struct Look {
    /// 0 physics, 1 chemistry.
    sheet: usize,
    /// 0 fits the window, 1 shows everything in every cell.
    size: usize,
}

const LARGE: f32 = 124.0;

fn state_name(s: State) -> &'static str {
    say(match s {
        State::Solid => "Solid",
        State::Liquid => "Liquid",
        State::Gas => "Gas",
        State::Radioactive => "Radioactive",
        State::Artificial => "Artificial",
    })
}

fn color(e: &Element, sheet: usize) -> Color32 {
    let c = if sheet == 0 {
        match e.facts().state {
            State::Solid => [142, 142, 147],
            State::Liquid => [10, 122, 255],
            State::Gas => [48, 176, 85],
            State::Radioactive => [255, 149, 0],
            State::Artificial => [220, 190, 30],
        }
    } else {
        match e.family() {
            Family::Nonmetal => [48, 176, 85],
            Family::Noble => [94, 92, 230],
            Family::Metalloid => [220, 190, 30],
            Family::Unknown => [142, 142, 147],
            _ => [255, 99, 72],
        }
    };
    Color32::from_rgb(c[0], c[1], c[2])
}

fn unknown(v: f32) -> bool {
    v.is_nan()
}

fn density(e: &Element) -> Option<String> {
    let f = e.facts();
    if unknown(f.density) {
        return None;
    }
    // Gases are given per litre, as on school sheets.
    Some(if f.state == State::Gas {
        format!("{:.3} g/L", f.density * 1000.0)
    } else {
        format!("{} g/cm\u{b3}", f.density)
    })
}

/// The melting point of what is solid, the boiling point of the rest.
fn point(e: &Element) -> Option<String> {
    let f = e.facts();
    let solid = !matches!(f.state, State::Gas | State::Liquid);
    let v = if solid && !unknown(f.melt) {
        f.melt
    } else {
        f.boil
    };
    (!unknown(v)).then(|| format!("{v:.0} \u{b0}C"))
}

fn radii(e: &Element) -> String {
    let f = e.facts();
    let show = |v: u16| {
        if v == 0 {
            "\u{2013}".to_owned()
        } else {
            v.to_string()
        }
    };
    format!(
        "{} \u{b7} {} \u{b7} {}",
        show(f.atomic),
        show(f.covalent),
        show(f.vdw)
    )
}

/// The lines in a large cell, above and below the symbol.
fn lines(e: &Element, sheet: usize) -> (Vec<(String, Color32)>, Vec<(String, Color32)>) {
    let f = e.facts();
    let ink = text_primary();
    let red = status_danger();
    let blue = Color32::from_rgb(10, 122, 255);
    let green = Color32::from_rgb(48, 160, 80);
    let mut above = Vec::new();
    let mut below = Vec::new();
    if sheet == 0 {
        above.push((f.radio.to_owned(), red));
        for i in f.isotopes.split(" \u{b7} ") {
            above.push((i.to_owned(), green));
        }
        below.extend(density(e).map(|d| (d, blue)));
        if !unknown(f.ie) {
            below.push((format!("{:.3} eV", f.ie), ink));
        }
        below.extend(point(e).map(|p| (p, red)));
    } else {
        above.push((format!("{} pm", radii(e)), blue));
        above.push((f.ionic.to_owned(), red));
        above.push((e.electrons(), ink));
        above.push((f.ox.to_owned(), ink));
        if f.rochow > 0.0 {
            below.push((format!("EN {:.2}", f.rochow), green));
        }
        if !unknown(f.potential) {
            below.push((format!("{} {:+.2} V", f.couple, f.potential), ink));
        }
    }
    (above, below)
}

fn text(ui: &Ui, at: Pos2, align: Align2, s: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    ui.painter().text(at, align, s, font, color);
}

/// One cell. Returns whether it is pointed at and whether it was clicked.
fn cell(ui: &mut Ui, r: Rect, e: &Element, sheet: usize, on: bool, picked: bool) -> (bool, bool) {
    let resp = ui.interact(r, Id::unique(("element", e.number)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, say(e.name)));
    let hot = resp.hovered() || resp.has_focus();
    if ui.is_rect_visible(r) {
        let c = color(e, sheet);
        let strong = match (on, picked || hot) {
            (false, _) => 0.05,
            (_, true) => 0.42,
            _ => 0.2,
        };
        let w = r.width();
        ui.painter().rect_filled(r, 6.0, c.gamma_multiply(strong));
        if picked {
            let line = Stroke::new(1.5_f32, c);
            ui.painter().rect_stroke(r, 6.0, line, StrokeKind::Inside);
        }
        let ink = if on {
            text_primary()
        } else {
            text_muted().gamma_multiply(0.6)
        };
        let symbol = |at: Pos2, size: f32| {
            let font = FontId::new(size, semibold_family());
            ui.painter()
                .text(at, Align2::CENTER_CENTER, e.symbol, font, ink);
        };
        if w >= 100.0 {
            let pad = Vec2::splat(4.0);
            let small = 9.5;
            text(
                ui,
                r.min + pad,
                Align2::LEFT_TOP,
                &e.number.to_string(),
                11.0,
                ink,
            );
            let right = Pos2::new(r.right() - 4.0, r.top() + 4.0);
            text(ui, right, Align2::RIGHT_TOP, e.facts().mass, 11.0, ink);
            let (above, below) = lines(e, sheet);
            let mut y = r.top() + 18.0;
            for (s, col) in above.iter().take(4) {
                let at = Pos2::new(r.left() + 4.0, y);
                text(ui, at, Align2::LEFT_TOP, s, small, *col);
                y += 11.0;
            }
            symbol(Pos2::new(r.center().x, r.top() + 76.0), 24.0);
            let at = Pos2::new(r.center().x, r.top() + 94.0);
            text(ui, at, Align2::CENTER_CENTER, say(e.name), 10.0, ink);
            let mut y = r.bottom() - 3.0;
            for (s, col) in below.iter().rev() {
                let at = Pos2::new(r.left() + 4.0, y);
                text(ui, at, Align2::LEFT_BOTTOM, s, small, *col);
                y -= 10.0;
            }
        } else {
            let named = w > 52.0;
            let up = if named { w * 0.04 } else { 0.0 };
            symbol(r.center() - Vec2::new(0.0, up), w * 0.34);
            if w > 32.0 {
                let at = r.min + Vec2::splat(w * 0.07);
                let n = e.number.to_string();
                text(
                    ui,
                    at,
                    Align2::LEFT_TOP,
                    &n,
                    w * 0.17,
                    ink.gamma_multiply(0.7),
                );
            }
            if named {
                let at = Pos2::new(r.center().x, r.bottom() - w * 0.14);
                let font = FontId::proportional(w * 0.14);
                let name = ui
                    .painter()
                    .layout_no_wrap(say(e.name).to_owned(), font, ink);
                let at = at - name.size() * 0.5;
                ui.painter().with_clip_rect(r).galley(at, name, ink);
            }
        }
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (hot, resp.clicked())
}

fn fits(e: &Element, find: &str) -> bool {
    find.is_empty()
        || e.name.to_lowercase().contains(find)
        || e.facts().latin.to_lowercase().contains(find)
        || say(e.name).to_lowercase().contains(find)
        || e.symbol.to_lowercase() == find
        || e.number.to_string() == find
        || say(e.family().label()).to_lowercase().contains(find)
}

fn table(ui: &mut Ui, look: &Look, picked: &mut u8, find: &str, cell_w: f32, tall: f32) {
    let size = Vec2::new(cell_w * 18.0, tall * 9.4);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let gap = (cell_w * 0.06).clamp(1.5, 4.0);
    let any = elements::all().any(|e| fits(&e, find));
    let mut show = *picked;
    for n in 1..=18 {
        let at = area.min + Vec2::new((n as f32 - 0.5) * cell_w, -2.0);
        let size = (cell_w * 0.2).clamp(9.0, 12.0);
        text(
            ui,
            at,
            Align2::CENTER_BOTTOM,
            &n.to_string(),
            size,
            text_muted(),
        );
    }
    for e in elements::all() {
        let (col, line) = match (e.group(), e.period()) {
            (0, 6) => (f32::from(e.number - 57) + 2.0, 7.4),
            (0, _) => (f32::from(e.number - 89) + 2.0, 8.4),
            (g, p) => (f32::from(g - 1), f32::from(p - 1)),
        };
        let at = area.min + Vec2::new(col * cell_w, line * tall);
        let r = Rect::from_min_size(at, Vec2::new(cell_w - gap, tall - gap));
        let on = !any || fits(&e, find);
        let (hot, clicked) = cell(ui, r, &e, look.sheet, on, *picked == e.number);
        if hot {
            show = e.number;
        }
        if clicked {
            *picked = e.number;
        }
    }
    // The empty place above the transition metals names the element.
    let place = Rect::from_min_max(
        area.min + Vec2::new(2.3 * cell_w, 0.0),
        area.min + Vec2::new(11.8 * cell_w, 2.9 * tall),
    );
    if let Some(e) = elements::element(show) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
        ui.spacing_mut().item_spacing.y = 2.0;
        let big = (cell_w * 0.42).clamp(13.0, 30.0);
        let name = RichText::new(format!("{}  {}", e.symbol, say(e.name)));
        ui.label(
            name.family(semibold_family())
                .size(big)
                .color(text_primary()),
        );
        let small = (cell_w * 0.24).clamp(10.0, 15.0);
        for line in [
            format!("{}: {}", say("Latin name"), e.facts().latin),
            format!("{}  \u{b7}  {}", e.number, say(e.family().label())),
            format!("{}: {}", say("Atomic mass"), e.facts().mass),
            e.electrons(),
        ] {
            ui.label(RichText::new(line).size(small).color(text_secondary()));
        }
    }
}

fn about(ui: &mut Ui, e: &Element) {
    let f = e.facts();
    let mut rows: Vec<(&str, String)> = vec![
        ("Latin name", f.latin.to_owned()),
        ("Atomic number", e.number.to_string()),
        ("Atomic mass", format!("{} u", f.mass)),
        ("State at 20 \u{b0}C", state_name(f.state).to_owned()),
    ];
    let mut add = |name: &'static str, v: Option<String>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            rows.push((name, v));
        }
    };
    let temp = |v: f32| (!unknown(v)).then(|| format!("{v:.1} \u{b0}C"));
    add("Density", density(e));
    add("Melting point", temp(f.melt));
    add("Boiling point", temp(f.boil));
    add(
        "First ionization energy",
        (!unknown(f.ie)).then(|| format!("{:.3} eV", f.ie)),
    );
    add(
        "Natural nuclides",
        (f.natural > 0).then(|| format!("{}   ({})", f.natural, f.isotopes)),
    );
    add(
        "Longest-lived radioactive nuclide",
        Some(f.radio.to_owned()),
    );
    add("Electron configuration", Some(e.electrons()));
    add("Oxidation numbers", Some(f.ox.to_owned()));
    add(
        "Electronegativity (Pauling)",
        (e.negativity > 0.0).then(|| e.negativity.to_string()),
    );
    add(
        "Electronegativity (Allred-Rochow)",
        (f.rochow > 0.0).then(|| format!("{:.2}", f.rochow)),
    );
    let pm = |v: u16| (v > 0).then(|| format!("{v} pm"));
    add("Atomic radius", pm(f.atomic));
    add("Covalent radius", pm(f.covalent));
    add(
        "Ionic radius",
        (!f.ionic.is_empty()).then(|| format!("{} pm", f.ionic)),
    );
    add("Van der Waals radius", pm(f.vdw));
    add(
        "Standard potential",
        (!unknown(f.potential)).then(|| format!("{}: {:+.2} V", f.couple, f.potential)),
    );
    add(
        "Share of the Earth's crust",
        (f.crust > 0.0).then(|| fill("{} g per tonne", &[&f.crust])),
    );
    let life = match f.life {
        1 => Some("Essential for all living things"),
        2 => Some("Essential for at least one species"),
        3 => Some("A role in living things is suspected"),
        _ => None,
    };
    add("In living things", life.map(|s| say(s).to_owned()));
    let human = match f.human {
        1 => Some("Essential"),
        2 => Some("Probably essential"),
        _ => None,
    };
    add("For people", human.map(|s| say(s).to_owned()));
    let title = format!("{}  \u{b7}  {}", say(e.name), e.symbol);
    group(ui, &title, "", |ui| {
        for (i, (name, v)) in rows.iter().enumerate() {
            row(ui, i == 0, say(name), |ui| {
                ui.add(egui::Label::new(v.as_str()).selectable(true));
            });
        }
    });
}

pub fn show(ui: &mut Ui, look: &mut Look, picked: &mut u8, find: &str) {
    ui.horizontal(|ui| {
        let sheets = [say("Physics"), say("Chemistry")];
        tab_pill_compact(ui, "table_sheet", &sheets, &mut look.sheet);
        ui.add_space(8.0);
        let sizes = [say("Overview"), say("Every detail")];
        tab_pill_compact(ui, "table_size", &sizes, &mut look.size);
    });
    ui.add_space(20.0);
    if look.size == 0 {
        let w = ((ui.available_width() - 8.0) / 18.0).clamp(20.0, 72.0);
        table(ui, look, picked, find, w, w);
    } else {
        egui::ScrollArea::horizontal()
            .id_salt("table_large")
            .show(ui, |ui| {
                ui.add_space(14.0);
                table(ui, look, picked, find, LARGE, LARGE + 24.0);
            });
    }
    // What the colours stand for.
    ui.horizontal_wrapped(|ui| {
        let kinds: &[(&str, [u8; 3])] = if look.sheet == 0 {
            &[
                ("Solid", [142, 142, 147]),
                ("Liquid", [10, 122, 255]),
                ("Gas", [48, 176, 85]),
                ("Radioactive", [255, 149, 0]),
                ("Artificial", [220, 190, 30]),
            ]
        } else {
            &[
                ("Metal", [255, 99, 72]),
                ("Metalloid", [220, 190, 30]),
                ("Nonmetal", [48, 176, 85]),
                ("Noble gas", [94, 92, 230]),
            ]
        };
        for (name, c) in kinds {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            let c = Color32::from_rgb(c[0], c[1], c[2]);
            ui.painter().circle_filled(r.center(), 5.0, c);
            ui.label(RichText::new(say(name)).size(12.0).color(text_secondary()));
            ui.add_space(10.0);
        }
    });
    if look.sheet == 1 {
        let note = say("Radii in order: atomic, covalent, van der Waals.");
        ui.label(RichText::new(note).size(12.0).color(text_muted()))
            .tip("Radii in order: atomic, covalent, van der Waals.");
    }
    ui.add_space(12.0);
    if let Some(e) = elements::element(*picked) {
        about(ui, &e);
    }
}
