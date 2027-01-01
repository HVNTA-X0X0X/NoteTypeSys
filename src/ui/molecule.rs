//! The drawing board for structures of molecules. Bonds snap to the right angles, rings close by
//! themselves, and the result is a picture on the page that can be changed again.

use egui::{
    Align, Align2, Color32, ColorImage, FontId, Key, Layout, Painter, Pos2, Rect, RichText, Sense,
    Shape, Stroke, TextureHandle, Ui, Vec2, pos2, vec2,
};
use uuid::Uuid;

use super::icons::IconKind;
use super::spoken::Tip as _;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, cmd_row, sheet, switch};
use crate::engine::latex_svg::{svg_rgba, svg_to_png};
use crate::engine::molecule::{KNOWN, Kind, Molecule, P, dist};
use crate::i18n::{fill, say};
use crate::model::ink::{Aabb, PageImage, RgbaColor};

/// How long a bond is on the page, in millimetres.
const BOND_MM: f32 = 8.0;
const ELEMENTS: [&str; 11] = ["C", "H", "N", "O", "S", "P", "F", "Cl", "Br", "I", "B"];
const RINGS: [(usize, bool); 7] = [
    (6, true),
    (6, false),
    (5, false),
    (3, false),
    (4, false),
    (7, false),
    (8, false),
];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Bond(Kind),
    Atom,
    Ring(usize, bool),
    Charge(i8),
    Move,
    Erase,
}

struct Board {
    m: Molecule,
    /// The picture on a page that is being changed.
    on: Option<(usize, Uuid)>,
    tool: Tool,
    symbol: String,
    other: String,
    find: String,
    name: String,
    before: Vec<Molecule>,
    after: Vec<Molecule>,
    /// Where the middle of the board is, and how many points a bond is long.
    middle: P,
    zoom: f32,
    /// Where a drag began, with the atom there.
    from: Option<(P, Option<usize>)>,
    menu: Option<usize>,
    drawn: Option<(Molecule, u32, Color32, TextureHandle)>,
    problem: String,
}

impl Board {
    fn new(m: Molecule, on: Option<(usize, Uuid)>, name: String) -> Self {
        let mut out = Self {
            m,
            on,
            tool: Tool::Bond(Kind::Single),
            symbol: "O".into(),
            other: String::new(),
            find: String::new(),
            name,
            before: Vec::new(),
            after: Vec::new(),
            middle: [0.0; 2],
            zoom: 52.0,
            from: None,
            menu: None,
            drawn: None,
            problem: String::new(),
        };
        out.center();
        out
    }

    fn center(&mut self) {
        let [l, t, r, b] = self.m.bounds();
        self.middle = [(l + r) / 2.0, (t + b) / 2.0];
        self.zoom = (700.0 / (r - l).max(1.0))
            .min(330.0 / (b - t).max(1.0))
            .clamp(14.0, 52.0);
    }

    fn keep(&mut self) {
        self.after.clear();
        self.before.push(self.m.clone());
        if self.before.len() > 200 {
            self.before.remove(0);
        }
    }

    fn step(&mut self, back: bool) {
        self.problem.clear();
        let (from, to) = match back {
            true => (&mut self.before, &mut self.after),
            false => (&mut self.after, &mut self.before),
        };
        if let Some(m) = from.pop() {
            to.push(std::mem::replace(&mut self.m, m));
        }
    }

    /// Puts a whole molecule next to what is there.
    fn place(&mut self, mut new: Molecule) {
        self.keep();
        self.problem.clear();
        if !self.m.is_empty() {
            let (old, own) = (self.m.bounds(), new.bounds());
            let by = [
                old[2] - own[0] + 0.6,
                (old[1] + old[3] - own[1] - own[3]) / 2.0,
            ];
            for a in &mut new.atoms {
                a.at = [a.at[0] + by[0], a.at[1] + by[1]];
            }
        }
        let first = self.m.atoms.len();
        self.m.atoms.append(&mut new.atoms);
        for mut b in new.bonds {
            (b.a, b.b) = (b.a + first, b.b + first);
            self.m.bonds.push(b);
        }
        self.center();
    }
}

#[derive(Default)]
pub struct Molecules(Option<Box<Board>>);

pub fn open(app: &mut NoteSysApp) {
    app.molecules.0 = Some(Box::new(Board::new(
        Molecule::default(),
        None,
        String::new(),
    )));
}

/// Opens the structure in this picture, if it is one.
pub fn change(app: &mut NoteSysApp, page: usize, id: Uuid) -> bool {
    let images = app
        .active_doc_mut()
        .and_then(|d| d.notebook.pages.get(page));
    let image = images.and_then(|p| p.images.iter().find(|i| i.id == id));
    let Some(text) = image.and_then(|i| i.molecule.as_deref()) else {
        return false;
    };
    let Some(m) = Molecule::from_molfile(text) else {
        return false;
    };
    let name = text.lines().next().unwrap_or("").to_owned();
    app.molecules.0 = Some(Box::new(Board::new(m, Some((page, id)), name)));
    true
}

fn tool_button(
    ui: &mut Ui,
    on: bool,
    tip: &str,
    draw: impl FnOnce(&Painter, Rect, Color32),
) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let back = match (on, resp.hovered()) {
        (true, _) => accent_color(),
        (_, true) => fill_control(),
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(r, 8, back);
    let ink = if on { on_accent() } else { text_primary() };
    draw(ui.painter(), r.shrink(7.0), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .tip(tip)
        .clicked()
}

fn letter(p: &Painter, r: Rect, ink: Color32, text: &str) {
    let font = FontId::new(15.0, semibold_family());
    p.text(r.center(), Align2::CENTER_CENTER, text, font, ink);
}

fn draw_bond(p: &Painter, r: Rect, ink: Color32, kind: Kind) {
    let (a, b) = (r.left_bottom(), r.right_top());
    let up = vec2(0.7, 0.7);
    let line = Stroke::new(1.7_f32, ink);
    match kind {
        Kind::Single => _ = p.line_segment([a, b], line),
        Kind::Double | Kind::Triple => {
            let off = if kind == Kind::Double { 2.4 } else { 4.4 };
            p.line_segment([a + up * off, b + up * off], line);
            p.line_segment([a - up * off, b - up * off], line);
            if kind == Kind::Triple {
                p.line_segment([a, b], line);
            }
        }
        Kind::Up => {
            let corners = vec![a, b + up * 4.5, b - up * 4.5];
            p.add(Shape::convex_polygon(corners, ink, Stroke::NONE));
        }
        Kind::Down => {
            for i in 0..7 {
                let t = i as f32 / 6.0;
                let (at, half) = (a.lerp(b, t), up * (0.7 + 4.2 * t));
                p.line_segment([at + half, at - half], Stroke::new(1.3_f32, ink));
            }
        }
    }
}

fn draw_ring(p: &Painter, r: Rect, ink: Color32, n: usize, aromatic: bool) {
    let first = match n {
        6 => std::f32::consts::FRAC_PI_6,
        n => std::f32::consts::FRAC_PI_2 + std::f32::consts::PI / n as f32,
    };
    let corner = |i: usize, size: f32| {
        let a = first + std::f32::consts::TAU * i as f32 / n as f32;
        r.center() + Vec2::angled(a) * size
    };
    let line = Stroke::new(1.6_f32, ink);
    p.add(Shape::closed_line(
        (0..n).map(|i| corner(i, 9.5)).collect(),
        line,
    ));
    if aromatic {
        for i in [0, 2, 4] {
            p.line_segment(
                [corner(i, 6.0), corner(i + 1, 6.0)],
                Stroke::new(1.3_f32, ink),
            );
        }
    }
}

fn tools(ui: &mut Ui, b: &mut Board) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (kind, tip) in [
            (Kind::Single, say("Single bond")),
            (Kind::Double, say("Double bond")),
            (Kind::Triple, say("Triple bond")),
            (Kind::Up, say("Bond towards you")),
            (Kind::Down, say("Bond away from you")),
        ] {
            let on = b.tool == Tool::Bond(kind);
            if tool_button(ui, on, tip, |p, r, ink| {
                draw_bond(p, r.shrink(1.0), ink, kind)
            }) {
                b.tool = Tool::Bond(kind);
            }
        }
        ui.add_space(8.0);
        for (n, aromatic) in RINGS {
            let on = b.tool == Tool::Ring(n, aromatic);
            let tip = match aromatic {
                true => say("Benzene ring").to_owned(),
                false => fill("Ring of {n}", &[&n]),
            };
            if tool_button(ui, on, &tip, |p, r, ink| draw_ring(p, r, ink, n, aromatic)) {
                b.tool = Tool::Ring(n, aromatic);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let icon = |kind| {
                move |p: &Painter, r: Rect, ink: Color32| super::icons::paint_icon(p, r, kind, ink)
            };
            if tool_button(ui, false, say("Redo"), icon(IconKind::Redo)) {
                b.step(false);
            }
            if tool_button(ui, false, say("Undo"), icon(IconKind::Undo)) {
                b.step(true);
            }
            ui.add_space(8.0);
            if tool_button(
                ui,
                b.tool == Tool::Erase,
                say("Eraser"),
                icon(IconKind::Eraser),
            ) {
                b.tool = Tool::Erase;
            }
            if tool_button(ui, b.tool == Tool::Move, say("Move"), icon(IconKind::Hand)) {
                b.tool = Tool::Move;
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for symbol in ELEMENTS {
            let on = b.tool == Tool::Atom && b.symbol == symbol;
            let name = crate::engine::elements::by_symbol(symbol).map_or("", |e| e.name);
            if tool_button(ui, on, say(name), |p, r, ink| letter(p, r, ink, symbol)) {
                (b.tool, b.symbol) = (Tool::Atom, symbol.into());
            }
        }
        let other = ui.add(
            line_edit(&mut b.other)
                .hint_text(say("Other"))
                .char_limit(2)
                .desired_width(66.0),
        );
        if other.changed()
            && let Some(e) = crate::engine::elements::by_symbol(b.other.trim())
        {
            (b.tool, b.symbol) = (Tool::Atom, e.symbol.into());
        }
        ui.add_space(8.0);
        for (by, text, tip) in [
            (1, "+", say("More positive")),
            (-1, "\u{2212}", say("More negative")),
        ] {
            let on = b.tool == Tool::Charge(by);
            if tool_button(ui, on, tip, |p, r, ink| letter(p, r, ink, text)) {
                b.tool = Tool::Charge(by);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            switch(ui, &mut b.m.pairs);
            ui.label(
                RichText::new(say("Free pairs"))
                    .size(13.0)
                    .color(text_secondary()),
            );
            ui.add_space(8.0);
            switch(ui, &mut b.m.carbons);
            ui.label(
                RichText::new(say("Write C"))
                    .size(13.0)
                    .color(text_secondary()),
            );
        });
    });
}

/// Names and SMILES.
fn find(ui: &mut Ui, b: &mut Board) {
    let text = b.find.trim().to_lowercase();
    let hits: Vec<_> = KNOWN
        .iter()
        .filter(|(name, _)| {
            text.is_empty()
                || say(name).to_lowercase().contains(&text)
                || name.to_lowercase().contains(&text)
        })
        .collect();
    let mut take = None;
    ui.horizontal(|ui| {
        let field = ui.add(
            line_edit(&mut b.find)
                .hint_text(say("Name or SMILES"))
                .desired_width(180.0),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if enter && !b.find.trim().is_empty() {
            let known = hits.first().and_then(|k| Molecule::from_smiles(k.1));
            let new = Molecule::from_smiles(&b.find);
            // A whole name first, so that "Ethan" is not read as something else.
            match known.or(new) {
                Some(m) => take = Some((m, hits.first().map(|k| say(k.0).to_owned()))),
                None => b.problem = say("This is neither a known name nor SMILES.").to_owned(),
            }
        }
        for (name, smiles) in &hits {
            let text = say(name);
            let wide = text.chars().count() as f32 * 8.0 + 24.0;
            if ui.available_width() < wide {
                break;
            }
            if action_button(ui, None, text, false).clicked() {
                take = Molecule::from_smiles(smiles).map(|m| (m, Some(text.to_owned())));
            }
        }
    });
    if let Some((m, name)) = take {
        if b.m.is_empty() {
            b.name = name.unwrap_or_default();
        }
        b.place(m);
        b.find.clear();
        b.problem.clear();
    }
}

fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// The structure as it will be on the page, drawn anew after each change.
fn picture(ui: &Ui, b: &mut Board, ink: Color32) -> Option<TextureHandle> {
    if b.m.is_empty() {
        return None;
    }
    let scale = b.zoom * ui.ctx().pixels_per_point();
    let key = scale.to_bits();
    if let Some((m, k, c, t)) = &b.drawn
        && (*k, *c) == (key, ink)
        && *m == b.m
    {
        return Some(t.clone());
    }
    let (svg, w, h) = b.m.svg(&hex(ink), scale);
    let (rgba, w, h) = svg_rgba(&svg, w, h).ok()?;
    let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let t = ui
        .ctx()
        .load_texture("molecule", image, egui::TextureOptions::LINEAR);
    b.drawn = Some((b.m.clone(), key, ink, t.clone()));
    Some(t)
}

fn board(ui: &mut Ui, b: &mut Board) {
    let size = vec2(ui.available_width(), 360.0);
    let (area, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let p = ui.painter_at(area);
    p.rect_filled(area, 12, fill_control().gamma_multiply(0.45));
    p.rect_stroke(
        area,
        12,
        Stroke::new(1.0_f32, border_subtle()),
        egui::StrokeKind::Inside,
    );
    if resp.hovered() {
        let (by, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta.y));
        let by = by * (scroll / 300.0).exp();
        if by != 1.0 {
            b.zoom = (b.zoom * by).clamp(12.0, 160.0);
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }
    let (middle, zoom) = (b.middle, b.zoom);
    let to_screen =
        |at: P| -> Pos2 { area.center() + vec2(at[0] - middle[0], at[1] - middle[1]) * zoom };
    let to_board = |at: Pos2| -> P {
        let d = (at - area.center()) / zoom;
        [d.x + middle[0], d.y + middle[1]]
    };
    let ink = text_primary();
    if let Some(t) = picture(ui, b, ink) {
        let [l, top, r, bottom] = b.m.bounds();
        let at = Rect::from_min_max(to_screen([l, top]), to_screen([r, bottom]));
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        p.image(t.id(), at, uv, Color32::WHITE);
    } else {
        let text = say("Click or drag to draw the first bond, or choose a molecule above.");
        p.text(
            area.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(14.0),
            text_muted(),
        );
    }
    for i in b.m.too_many() {
        let at = to_screen(b.m.atoms[i].at);
        p.circle_stroke(at, zoom * 0.36, Stroke::new(2.0_f32, status_danger()));
    }
    let Some(at) = resp.hover_pos().or_else(|| resp.interact_pointer_pos()) else {
        if !ui.ctx().egui_wants_keyboard_input() {
            keys(ui, b, None, None);
        }
        return;
    };
    let here = to_board(at);
    let atom = b.m.near(here, 0.36);
    let bond = if atom.is_none() {
        b.m.bond_near(here, 0.22)
    } else {
        None
    };

    // What a click would change.
    let glow = accent_color().gamma_multiply(0.28);
    if b.from.is_none() {
        if let Some(i) = atom {
            p.circle_filled(to_screen(b.m.atoms[i].at), zoom * 0.3, glow);
        } else if let Some(x) = bond.map(|i| b.m.bonds[i]) {
            let ends = [x.a, x.b].map(|i| to_screen(b.m.atoms[i].at));
            p.line_segment(ends, Stroke::new(zoom * 0.28, glow));
        } else if let Tool::Ring(n, aromatic) = b.tool {
            let mut ghost = Molecule::default();
            ghost.add_ring(n, aromatic, here);
            for x in &ghost.bonds {
                let ends = [x.a, x.b].map(|i| to_screen(ghost.atoms[i].at));
                p.line_segment(
                    ends,
                    Stroke::new(2.0_f32, accent_color().gamma_multiply(0.5)),
                );
            }
        }
    }

    // Drawing.
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .map_or(here, to_board);
        let on = b.m.near(origin, 0.36);
        let origin = on.map_or(origin, |i| b.m.atoms[i].at);
        b.from = Some((origin, on));
        if matches!(b.tool, Tool::Erase) || (b.tool == Tool::Move && on.is_some()) {
            b.keep();
        }
    }
    if let Some((from, on)) = b.from {
        match (b.tool, on) {
            (Tool::Move, Some(i)) if i < b.m.atoms.len() => b.m.atoms[i].at = here,
            (Tool::Move, _) => {
                let d = resp.drag_delta() / zoom;
                b.middle = [b.middle[0] - d.x, b.middle[1] - d.y];
            }
            (Tool::Erase, _) => {
                if let Some(i) = atom {
                    b.m.remove_atom(i);
                } else if let Some(i) = bond {
                    b.m.remove_bond(i);
                }
            }
            (Tool::Bond(_) | Tool::Atom, _) if dist(from, here) > 0.3 => {
                let (end, hit) = b.m.snap(from, on, here);
                let ends = [to_screen(from), to_screen(end)];
                p.line_segment(ends, Stroke::new(3.0_f32, accent_color()));
                p.circle_filled(
                    ends[1],
                    if hit.is_some() { 9.0 } else { 5.0 },
                    accent_color(),
                );
                if resp.drag_stopped() {
                    b.keep();
                    let kind = match b.tool {
                        Tool::Bond(kind) => kind,
                        _ => Kind::Single,
                    };
                    let symbol = if b.tool == Tool::Atom {
                        b.symbol.clone()
                    } else {
                        "C".into()
                    };
                    let a = on.unwrap_or_else(|| b.m.add_atom("C", from));
                    let z = hit.unwrap_or_else(|| b.m.add_atom(&symbol, end));
                    b.m.connect(a, z, kind);
                }
            }
            _ => {}
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            b.from = None;
        }
    }
    if resp.clicked() {
        click(b, here, atom, bond);
    }
    if resp.secondary_clicked() {
        b.menu = atom;
    }
    if let Some(i) = b.menu.filter(|i| *i < b.m.atoms.len()) {
        resp.context_menu(|ui| {
            ui.set_width(190.0);
            if cmd_row(ui, IconKind::Plus, say("More positive"), false).clicked() {
                b.keep();
                b.m.atoms[i].charge = (b.m.atoms[i].charge + 1).min(9);
            }
            if cmd_row(ui, IconKind::Minus, say("More negative"), false).clicked() {
                b.keep();
                b.m.atoms[i].charge = (b.m.atoms[i].charge - 1).max(-9);
            }
            if cmd_row(ui, IconKind::Trash, say("Delete"), true).clicked() {
                b.keep();
                b.m.remove_atom(i);
                b.menu = None;
            }
        });
    }
    if !ui.ctx().egui_wants_keyboard_input() {
        keys(ui, b, atom, bond);
    }
}

fn click(b: &mut Board, here: P, atom: Option<usize>, bond: Option<usize>) {
    let before = b.m.clone();
    b.keep();
    match (b.tool, atom, bond) {
        (Tool::Bond(kind), Some(i), _) => _ = b.m.grow(i, "C", kind),
        (Tool::Bond(kind), _, Some(i)) => {
            let x = &mut b.m.bonds[i];
            match (kind, x.kind) {
                (Kind::Single, Kind::Single) => x.kind = Kind::Double,
                (Kind::Single, Kind::Double) => x.kind = Kind::Triple,
                // Once more turns the point to the other end.
                (new, old) if new == old => (x.a, x.b) = (x.b, x.a),
                (new, _) => x.kind = new,
            }
        }
        (Tool::Bond(kind), ..) => {
            let i = b.m.add_atom("C", here);
            b.m.grow(i, "C", kind);
        }
        (Tool::Atom, Some(i), _) => b.m.atoms[i].symbol = b.symbol.clone(),
        (Tool::Atom, None, None) => _ = b.m.add_atom(&b.symbol, here),
        (Tool::Ring(n, aromatic), ..) => b.m.add_ring(n, aromatic, here),
        (Tool::Charge(by), Some(i), _) => {
            let c = &mut b.m.atoms[i].charge;
            *c = (*c + by).clamp(-9, 9);
        }
        (Tool::Erase, Some(i), _) => b.m.remove_atom(i),
        (Tool::Erase, _, Some(i)) => b.m.remove_bond(i),
        _ => {}
    }
    if b.m == before {
        b.before.pop();
    }
}

/// Letters change the atom under the pointer, 1 to 3 the bond, as in other chemistry programs.
fn keys(ui: &Ui, b: &mut Board, atom: Option<usize>, bond: Option<usize>) {
    let (command, shift, typed, delete, undo, redo) = ui.input(|i| {
        let typed: Vec<String> = i
            .events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        (
            i.modifiers.command,
            i.modifiers.shift,
            typed,
            i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
            i.key_pressed(Key::Z),
            i.key_pressed(Key::Y),
        )
    });
    if command {
        if undo || redo {
            b.step(undo && !shift);
        }
        return;
    }
    if delete && (atom.is_some() || bond.is_some()) {
        b.keep();
        match (atom, bond) {
            (Some(i), _) => b.m.remove_atom(i),
            (_, Some(i)) => b.m.remove_bond(i),
            _ => {}
        }
        return;
    }
    for t in typed {
        if let Some(i) = atom {
            let symbol = match t.as_str() {
                "l" => "Cl",
                "r" => "Br",
                "+" | "-" => {
                    b.keep();
                    let by = if t == "+" { 1 } else { -1 };
                    b.m.atoms[i].charge = (b.m.atoms[i].charge + by).clamp(-9, 9);
                    continue;
                }
                t => match ELEMENTS.iter().find(|e| e.eq_ignore_ascii_case(t)) {
                    Some(e) => e,
                    None => continue,
                },
            };
            b.keep();
            b.m.atoms[i].symbol = symbol.to_owned();
        } else if let Some(i) = bond {
            let kind = match t.as_str() {
                "1" => Kind::Single,
                "2" => Kind::Double,
                "3" => Kind::Triple,
                _ => continue,
            };
            b.keep();
            b.m.bonds[i].kind = kind;
        }
    }
}

fn numbers(ui: &mut Ui, b: &mut Board) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(b.m.formula())
                .size(19.0)
                .family(semibold_family())
                .color(text_primary()),
        );
        if !b.m.is_empty() {
            let mass = fill("{n} g/mol", &[&format_args!("{:.3}", b.m.mass())]);
            ui.label(RichText::new(mass).size(14.0).color(text_secondary()));
        }
        if !b.m.too_many().is_empty() {
            let text = say("An atom has too many bonds.");
            ui.label(RichText::new(text).size(13.0).color(status_danger()));
        } else if !b.problem.is_empty() {
            ui.label(RichText::new(&b.problem).size(13.0).color(status_danger()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = action_button(ui, Some(IconKind::MoreDots), "", false);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_width(250.0);
                more_menu(ui, b);
            });
            let hidden = (0..b.m.atoms.len()).any(|i| b.m.hydrogens(i) > 0);
            let text = if hidden {
                say("Draw every H")
            } else {
                say("Hide H")
            };
            if !b.m.is_empty() && action_button(ui, None, text, false).clicked() {
                b.keep();
                match hidden {
                    true => b.m.show_hydrogens(),
                    false => b.m.hide_hydrogens(),
                }
                b.center();
            }
        });
    });
}

fn more_menu(ui: &mut Ui, b: &mut Board) {
    if cmd_row(ui, IconKind::Copy, say("Copy as picture"), false).clicked() {
        let (svg, w, h) = b.m.svg("#000000", 120.0);
        if let Ok((mut rgba, w, h)) = svg_rgba(&svg, w, h) {
            // On white: many programs show a clear background as black.
            for px in rgba.as_chunks_mut::<4>().0 {
                let a = u32::from(px[3]);
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8;
                }
                px[3] = 255;
            }
            let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            ui.ctx().copy_image(image);
        }
    }
    if cmd_row(ui, IconKind::AlignGuides, say("Set all angles anew"), false).clicked() {
        b.keep();
        b.m.lay_out();
        b.center();
    }
    if cmd_row(ui, IconKind::Import, say("Open molfile\u{2026}"), false).clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Molfile", &["mol", "sdf"])
            .pick_file()
    {
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() < 1 << 20);
        let text = small.then(|| std::fs::read_to_string(&path).ok()).flatten();
        match text.as_deref().and_then(Molecule::from_molfile) {
            Some(m) => b.place(m),
            None => b.problem = say("This file has no structure that can be read.").to_owned(),
        }
    }
    if cmd_row(ui, IconKind::Export, say("Save as molfile\u{2026}"), false).clicked() {
        let name = if b.name.is_empty() {
            say("Molecule")
        } else {
            &b.name
        };
        let file = format!("{}.mol", crate::model::places::plain_name(name));
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(file)
            .add_filter("Molfile", &["mol"])
            .save_file()
            && let Err(e) =
                crate::model::archive::write_file_atomically(&path, b.m.to_molfile(name).as_bytes())
        {
            b.problem = fill("Export failed: {e}", &[&e]);
        }
    }
    if cmd_row(ui, IconKind::Trash, say("Clear"), true).clicked() {
        b.keep();
        let (carbons, pairs) = (b.m.carbons, b.m.pairs);
        b.m = Molecule {
            carbons,
            pairs,
            ..Molecule::default()
        };
        b.center();
    }
}

/// Call this every frame.
pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut b) = app.molecules.0.take() else {
        return;
    };
    let done = if b.on.is_some() { "Save" } else { "Insert" };
    let out = sheet(ctx, "molecule", say("Molecule"), done, 860.0, 640.0, |ui| {
        find(ui, &mut b);
        ui.add_space(8.0);
        tools(ui, &mut b);
        ui.add_space(8.0);
        board(ui, &mut b);
        ui.add_space(8.0);
        numbers(ui, &mut b);
    });
    if out.cancel {
        return;
    }
    if out.done && !b.m.is_empty() {
        let color = app.tools.active_pen_color();
        let text = app
            .active_doc_mut()
            .is_some_and(|d| d.notebook.kind == crate::model::document::DocumentKind::TextDocument);
        let done = if text {
            into_text(ctx, &b)
        } else {
            put(app, &b, color)
        };
        match done {
            Ok(()) => return,
            Err(e) => b.problem = e,
        }
    }
    app.molecules.0 = Some(b);
}

/// As a picture below the paragraph with the cursor, in black for the white paper.
fn into_text(ctx: &egui::Context, b: &Board) -> Result<(), String> {
    let [l, t, r, bottom] = b.m.bounds();
    let scale = (1900.0 / (r - l).max(bottom - t)).min(150.0);
    let (svg, w, h) = b.m.svg("#000000", scale);
    let (png, ..) = svg_to_png(&svg, w, h)?;
    // Bonds are 1.2 cm long.
    super::text_editor::bring_sharp(ctx, b.name.clone(), png, scale / 45.0);
    Ok(())
}

/// Puts the structure on the page, or in place of the one that was opened.
fn put(app: &mut NoteSysApp, b: &Board, color: RgbaColor) -> Result<(), String> {
    let [l, t, r, bottom] = b.m.bounds();
    let color = format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b);
    let scale = (1900.0 / (r - l).max(bottom - t)).min(150.0);
    let (svg, w, h) = b.m.svg(&color, scale);
    let (png, ..) = svg_to_png(&svg, w, h)?;
    let Some(doc) = app.active_doc_mut() else {
        return Err(say("Open a notebook first.").to_owned());
    };
    let page = b.on.map_or(doc.active_page, |o| o.0);
    let Some((wide, high)) = doc
        .notebook
        .pages
        .get(page)
        .map(|p| p.effective_dimensions_mm())
    else {
        return Err(say("Open a notebook first.").to_owned());
    };
    doc.push_undo_snapshot(page);
    let key = format!("molecule_{}.png", Uuid::new_v4());
    doc.assets.files.insert(key.clone(), png);
    let known = format!("{} {}", b.name, plain(&b.m.formula()));
    let molfile = b.m.to_molfile(&b.name);
    let layer_id = doc.notebook.active_layer_id;
    let images = &mut doc.notebook.pages[page].images;
    let old =
        b.on.and_then(|(_, id)| images.iter_mut().find(|i| i.id == id));
    let mut unused = None;
    let (id, bounds) = if let Some(i) = old {
        // Bonds stay as long as they were on the page.
        let was = i.molecule.as_deref().and_then(Molecule::from_molfile);
        let mm = was.map_or(BOND_MM, |m| {
            let [l, _, r, _] = m.bounds();
            i.width / (r - l).max(0.1)
        });
        (i.width, i.height) = ((r - l) * mm, (bottom - t) * mm);
        unused = Some(std::mem::replace(&mut i.asset_name, key));
        i.molecule = Some(molfile);
        i.ocr_text = Some(known.trim().to_owned());
        (i.id, Aabb::from_rect(i.x, i.y, i.width, i.height))
    } else {
        let mm = BOND_MM
            .min((wide - 16.0) / (r - l))
            .min((high - 16.0) / (bottom - t));
        let (w, h) = ((r - l) * mm, (bottom - t) * mm);
        let image = PageImage {
            asset_name: key,
            x: (wide - w) / 2.0,
            y: ((high - h) * 0.38).max(8.0),
            width: w,
            height: h,
            molecule: Some(molfile),
            ocr_text: Some(known.trim().to_owned()),
            layer_id,
            ..PageImage::default()
        };
        let out = (image.id, Aabb::from_rect(image.x, image.y, w, h));
        images.push(image);
        out
    };
    if let Some(name) = unused {
        doc.forget_image(&name);
    }
    doc.active_text_box_id = None;
    doc.lasso = crate::engine::lasso::LassoSelection {
        page_index: page,
        image_ids: vec![id],
        bounds: Some(bounds),
        ..Default::default()
    };
    doc.notebook.pages[page].bump_dirty();
    doc.notebook.touch();
    doc.dirty = true;
    Ok(())
}

/// The formula in letters that can be typed, for the search.
fn plain(formula: &str) -> String {
    let one = |c: char| match c as u32 {
        n @ 0x2080..=0x2089 => char::from_digit(n - 0x2080, 10).unwrap_or(c),
        _ => c,
    };
    formula.chars().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_and_drags_build_a_molecule_that_can_be_taken_back() {
        let mut b = Board::new(Molecule::default(), None, String::new());
        click(&mut b, [0.0, 0.0], None, None);
        assert_eq!(plain(&b.m.formula()), "C2H6");
        (b.tool, b.symbol) = (Tool::Atom, "O".into());
        let end = b.m.atoms[1].at;
        click(&mut b, end, Some(1), None);
        assert_eq!(plain(&b.m.formula()), "CH4O");
        b.tool = Tool::Bond(Kind::Single);
        click(&mut b, [0.0; 2], None, Some(0));
        assert_eq!(plain(&b.m.formula()), "CH2O");
        // Nothing changed, so there is nothing to take back.
        b.tool = Tool::Move;
        click(&mut b, [9.0, 9.0], None, None);
        assert_eq!(b.before.len(), 3);
        b.step(true);
        b.step(true);
        assert_eq!(plain(&b.m.formula()), "C2H6");
        b.step(false);
        assert_eq!(plain(&b.m.formula()), "CH4O");
        b.place(Molecule::from_smiles("O").unwrap());
        assert_eq!(b.m.atoms.len(), 3);
        assert!(b.m.atoms[2].at[0] > b.m.atoms[1].at[0] + 0.5);
    }
}
