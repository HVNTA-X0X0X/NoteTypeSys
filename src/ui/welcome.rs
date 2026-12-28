//! The first minute with NoteTypeSys. Nothing is explained that one can do instead: write a name
//! with the real pen, pick a colour and a look and see the whole app change, put notes into a
//! folder. Everything that is done here stays done. It can be skipped at any time.

use crate::ui::spoken::Tip as _;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use egui::{Align2, Color32, FontId, Id, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::notesy::{NotebroMood, paint_notebro};
use super::state::NoteSysApp;
use super::theme::{
    accent_color, accent_ink, bg_library_main, border_subtle, display_family, fill_soft, is_dark,
    text_muted, text_primary, text_secondary,
};
use super::{magic_ui, motion, nsm, onboarding, surfaces, svg_icons};
use crate::appearance::{self, Material};
use crate::model::account::{self, Account};
use crate::model::ink;

/// So long after the last stroke, NoteBro reads what was written.
const READ_AFTER: f32 = 0.8;
/// How tall everything is together.
const SCENE: f32 = 512.0;
const PAD: Vec2 = vec2(560.0, 190.0);

const COLORS: [([u8; 3], &str); 9] = [
    ([0, 122, 255], "Blue"),
    ([88, 86, 214], "Indigo"),
    ([175, 82, 222], "Purple"),
    ([255, 45, 85], "Pink"),
    ([255, 59, 48], "Red"),
    ([255, 94, 58], "Coral"),
    ([255, 149, 0], "Amber"),
    ([52, 199, 89], "Green"),
    ([0, 180, 216], "Teal"),
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
enum Step {
    Write,
    Color,
    Look,
    Tidy,
    Begin,
}

const STEPS: [Step; 5] = [
    Step::Write,
    Step::Color,
    Step::Look,
    Step::Tidy,
    Step::Begin,
];

/// A point on the pad, from 0 to 1 both ways, how hard it was pressed, and when.
#[derive(Clone, Copy)]
struct Point {
    at: Vec2,
    press: f32,
    ms: i32,
}

/// One of the notes that are to be put away.
#[derive(Clone, Copy, Default)]
struct Loose {
    /// How far it was carried from where it lay.
    moved: Vec2,
    put: bool,
}

pub struct Welcome {
    step: Step,
    forward: bool,
    ink: Vec<Vec<Point>>,
    began: Instant,
    last_ink: Option<Instant>,
    reading: Option<Receiver<Option<String>>>,
    /// What NoteBro made of the writing.
    read: Option<String>,
    name: String,
    /// The name was typed, so reading does not change it.
    typed: bool,
    notes: [Loose; 3],
    held: Option<usize>,
}

impl Default for Welcome {
    fn default() -> Self {
        Self {
            step: Step::Write,
            forward: true,
            ink: Vec::new(),
            began: Instant::now(),
            last_ink: None,
            reading: None,
            read: None,
            name: String::new(),
            typed: false,
            notes: Default::default(),
            held: None,
        }
    }
}

enum Begin {
    Blank,
    File,
    Tour,
    Look,
    Folder,
}

/// Call every frame.
pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if app.started.elapsed().as_secs_f32() < super::splash::DURATION {
        return;
    }
    let Some(mut w) = app.account_ui.welcome.take() else {
        return;
    };
    w.listen();
    let screen = ctx.content_rect();
    let mut end = None;
    let mut skip = false;
    egui::Area::new(Id::unique("welcome"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            backdrop(ui, screen);
            // The scene is in the middle, and as large as the window lets it be.
            let k = ((screen.height() - 120.0) / SCENE).min((screen.width() - 32.0) / 760.0);
            let k = k.clamp(0.7, 1.3);
            let top = screen.top() + (screen.height() - 76.0 - SCENE * k).max(0.0) * 0.5;
            let bro = Rect::from_center_size(
                pos2(screen.center().x, top + 62.0 * k),
                Vec2::splat(124.0 * k),
            );
            notebro(ui, &w, bro);
            let (dx, seen) = motion::directional_slide_offset(
                ctx,
                Id::unique("welcome_slide"),
                w.step as usize,
                if w.forward { 1.0 } else { -1.0 },
                56.0,
            );
            let stage = Rect::from_min_max(
                pos2(screen.left(), bro.bottom() + 6.0),
                pos2(screen.right(), top + SCENE * k),
            );
            let builder = egui::UiBuilder::new().max_rect(stage.translate(vec2(dx, 0.0)));
            let mut stage_ui = ui.new_child(builder);
            stage_ui.set_opacity(seen);
            let (head, line) = w.words();
            words(&stage_ui, stage.translate(vec2(dx, 0.0)), &head, &line, k);
            let below = stage
                .translate(vec2(dx, 0.0))
                .with_min_y(stage.top() + 78.0 * k);
            match w.step {
                Step::Write => write(&mut stage_ui, &mut w, below),
                Step::Color => color(&mut stage_ui, app, &w, below),
                Step::Look => look(&mut stage_ui, app, below),
                Step::Tidy => tidy(&mut stage_ui, &mut w, below),
                Step::Begin => end = begin(&mut stage_ui, below),
            }
            skip = footer(ui, &mut w, screen);
        });
    if let Some(end) = end.or(skip.then_some(Begin::Look)) {
        finish(ctx, app, &w, &end);
    } else {
        app.account_ui.welcome = Some(w);
    }
}

fn backdrop(ui: &Ui, screen: Rect) {
    let p = ui.painter();
    p.rect_filled(screen, 0.0, bg_library_main());
    // The colour glows from above, so a change of it is felt everywhere.
    let c = pos2(screen.center().x, screen.top() + 60.0);
    let r = screen.width().max(screen.height()) * 0.62;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, accent_color().gamma_multiply(0.26));
    let n = 48_u32;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(c + Vec2::angled(a) * r, Color32::TRANSPARENT);
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(mesh);
}

fn notebro(ui: &Ui, w: &Welcome, rect: Rect) {
    let ctx = ui.ctx();
    let resp = ui.interact(rect, Id::unique("welcome_bro"), Sense::click());
    let mood = if resp.is_pointer_button_down_on() {
        NotebroMood::Laugh
    } else {
        w.mood()
    };
    // Each new mood lands with a small hop.
    let key = Id::unique("welcome_mood");
    let since = ctx.data_mut(|d| {
        let was = d.get_temp_mut_or_insert_with(key, || (mood, Instant::now()));
        if was.0 != mood {
            *was = (mood, Instant::now());
        }
        was.1.elapsed().as_secs_f32()
    });
    let mut hop = 0.0;
    if !motion::reduced(ctx) && since < 0.6 {
        hop = (since / 0.6 * std::f32::consts::PI * 2.0).sin().abs() * (1.0 - since / 0.6);
        ctx.request_repaint();
    }
    let rect = rect.translate(vec2(0.0, -14.0 * hop));
    let squash = vec2(1.0 - 0.05 * hop, 1.0 + 0.06 * hop);
    paint_notebro(ctx, ui.painter(), rect, mood, squash);
}

fn words(ui: &Ui, stage: Rect, head: &str, line: &str, k: f32) {
    let p = ui.painter();
    let x = stage.center().x;
    let font = FontId::new(30.0 * k, display_family());
    let top = pos2(x, stage.top() + 6.0);
    p.text(top, Align2::CENTER_TOP, head, font, text_primary());
    let font = FontId::proportional(15.0);
    let at = top + vec2(0.0, 40.0 * k);
    p.text(at, Align2::CENTER_TOP, line, font, text_secondary());
}

impl Welcome {
    fn words(&self) -> (String, String) {
        let name = self.name.trim();
        let (a, b) = match self.step {
            Step::Write => match (&self.read, name.is_empty()) {
                (Some(read), false) if !self.typed && read == name => {
                    return (
                        crate::i18n::fill("Nice to meet you, {name}!", &[&name]),
                        crate::i18n::say(
                            "I read that myself. Wrong? Write again, or fix it below.",
                        )
                        .into(),
                    );
                }
                (_, false) => {
                    return (
                        crate::i18n::fill("Hi, {name}!", &[&name]),
                        crate::i18n::say("That's a good name.").into(),
                    );
                }
                _ if !self.ink.is_empty() => (
                    crate::i18n::say("Lovely handwriting"),
                    crate::i18n::say("Now I know your pen."),
                ),
                _ => (
                    crate::i18n::say("Hi! What's your name?"),
                    crate::i18n::say("Write it here, with a pen, a finger or the mouse."),
                ),
            },
            Step::Color => (
                crate::i18n::say("Pick your colour"),
                crate::i18n::say("I'll wear it too."),
            ),
            Step::Look => (
                crate::i18n::say("How should it look?"),
                crate::i18n::say("Try them all. You can't break anything."),
            ),
            Step::Tidy => match self.notes.iter().filter(|n| n.put).count() {
                0 => (
                    crate::i18n::say("Grab a note, drop it in the folder"),
                    crate::i18n::say("Files, folders and pages all move like this."),
                ),
                3 => (
                    crate::i18n::say("Spotless!"),
                    crate::i18n::say("Drag several at once by drawing a frame around them."),
                ),
                _ => (
                    crate::i18n::say("Just like that"),
                    crate::i18n::say("Keep going\u{2026}"),
                ),
            },
            Step::Begin => (
                crate::i18n::say("What comes first?"),
                crate::i18n::say(
                    "Everything stays on this computer. No account, no cloud unless you want one.",
                ),
            ),
        };
        (a.into(), b.into())
    }

    fn mood(&self) -> NotebroMood {
        match self.step {
            Step::Write if self.reading.is_some() => NotebroMood::Read,
            Step::Write if !self.name.trim().is_empty() => NotebroMood::Cheer,
            Step::Write if !self.ink.is_empty() => NotebroMood::Write,
            Step::Write => NotebroMood::Wave,
            Step::Color => NotebroMood::Love,
            Step::Look => NotebroMood::Wink,
            Step::Tidy if self.notes.iter().all(|n| n.put) => NotebroMood::Dance,
            Step::Tidy if self.held.is_some() => NotebroMood::Startled,
            Step::Tidy => NotebroMood::Idle,
            Step::Begin => NotebroMood::Excited,
        }
    }

    fn go(&mut self, by: isize) {
        let to = (self.step as isize + by).clamp(0, STEPS.len() as isize - 1);
        self.forward = by > 0;
        self.step = STEPS[to as usize];
        self.held = None;
    }

    /// Has what was written read, off the main thread. No answer is fine: one can type.
    fn listen(&mut self) {
        if let Some(answer) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            if let Some(name) = answer
                && !self.typed
            {
                self.name.clone_from(&name);
                self.read = Some(name);
            }
        }
        let rested = self
            .last_ink
            .is_some_and(|t| t.elapsed().as_secs_f32() > READ_AFTER);
        if !rested || self.typed {
            return;
        }
        self.last_ink = None;
        let strokes: Vec<ink::Stroke> = self.ink.iter().map(|s| stroke(s)).collect();
        let (tell, answer) = channel();
        self.reading = Some(answer);
        std::thread::spawn(move || {
            let spans = crate::engine::recognition::recognize(&strokes).unwrap_or_default();
            let text: Vec<_> = spans.into_iter().map(|s| s.text).collect();
            let _ = tell.send(as_name(&text.join(" ")));
        });
    }
}

/// What was read, if it can be a name.
fn as_name(text: &str) -> Option<String> {
    let text = text.trim().trim_matches(|c: char| !c.is_alphanumeric());
    let words = text.split_whitespace().count();
    let letters = text
        .chars()
        .all(|c| c.is_alphabetic() || " '-\u{2019}".contains(c));
    let fits = (1..=4).contains(&words) && text.chars().count() >= 2;
    (fits && letters)
        .then(|| account::clean_name(text).ok())
        .flatten()
}

/// The pad is 160 mm wide.
fn stroke(points: &[Point]) -> ink::Stroke {
    let mm = 160.0 / PAD.x;
    let samples = points
        .iter()
        .map(|p| ink::StrokeSample {
            x: p.at.x * PAD.x * mm,
            y: p.at.y * PAD.y * mm,
            pressure: p.press,
            timestamp_ms: p.ms.max(0) as u64,
            ..Default::default()
        })
        .collect();
    let black = ink::RgbaColor::rgb(20, 20, 24);
    ink::Stroke::new(ink::PenTool::BallpointPen, black, 0.6, samples)
}

fn paint_ink(p: &egui::Painter, pad: Rect, ink: &[Vec<Point>]) {
    let color = accent_color();
    let scale = pad.width() / PAD.x;
    let at = |v: Vec2| pad.min + v * pad.size();
    for line in ink {
        // Between the middles of its pieces a line bends, so fast writing has no corners.
        let mut width = 3.0;
        for (i, b) in line.iter().enumerate() {
            let a = line[i.saturating_sub(1)];
            let c = line.get(i + 1).unwrap_or(b);
            let (from, to) = (at((a.at + b.at) * 0.5), at((b.at + c.at) * 0.5));
            let speed = (at(b.at) - at(a.at)).length() / scale;
            let wanted = (1.6 + 4.2 * b.press - 0.05 * speed).clamp(1.8, 5.6);
            width += (wanted - width) * 0.3;
            let w = width * scale;
            let mut last = from;
            for k in 1..=6 {
                let t = k as f32 / 6.0;
                let on = from.lerp(at(b.at), t).lerp(at(b.at).lerp(to, t), t);
                p.line_segment([last, on], Stroke::new(w, color));
                p.circle_filled(on, w * 0.5, color);
                last = on;
            }
        }
    }
}

fn write(ui: &mut Ui, w: &mut Welcome, below: Rect) {
    let k = ((below.height() - 60.0) / PAD.y).clamp(0.6, 1.3);
    let pad = Rect::from_center_size(
        pos2(below.center().x, below.top() + PAD.y * k * 0.5),
        PAD * k,
    );
    let paper = if is_dark() {
        Color32::from_rgb(28, 28, 31)
    } else {
        Color32::WHITE
    };
    let shadow = egui::Shadow {
        offset: [0, 6],
        blur: 28,
        spread: 0,
        color: surfaces::SHADOW,
    };
    let p = ui.painter().clone();
    p.add(shadow.as_shape(pad, 18));
    p.rect_filled(pad, 18.0, paper);
    let base = pad.bottom() - 54.0 * k;
    let rule = text_muted().gamma_multiply(0.35);
    let line = [
        pos2(pad.left() + 34.0, base),
        pos2(pad.right() - 34.0, base),
    ];
    p.extend(egui::Shape::dashed_line(
        &line,
        Stroke::new(1.0_f32, rule),
        5.0,
        6.0,
    ));
    let resp = ui.interact(pad, Id::unique("welcome_pad"), Sense::drag());
    let resp = resp.on_hover_cursor(egui::CursorIcon::Crosshair);
    if w.ink.is_empty() {
        let seen = 0.35 + 0.15 * (ui.input(|i| i.time) as f32 * 2.2).sin();
        let hint = Rect::from_center_size(pos2(pad.left() + 52.0, base - 26.0), Vec2::splat(30.0));
        svg_icons::paint(&p, hint, "pen", accent_color().gamma_multiply(seen + 0.3));
        if !motion::reduced(ui.ctx()) {
            let slow = std::time::Duration::from_millis(33);
            ui.ctx().request_repaint_after(slow);
        }
    }
    // Every point since the last frame, not only the last one.
    let (moves, press) = ui.input(|i| {
        let mut at = Vec::new();
        let mut press = None;
        for e in &i.events {
            match e {
                egui::Event::PointerMoved(p) => at.push(*p),
                egui::Event::Touch { force: Some(f), .. } => press = Some(*f),
                _ => {}
            }
        }
        (at, press)
    });
    let ms = w.began.elapsed().as_millis() as i32;
    let point = |at: Pos2| Point {
        at: (pad.clamp(at) - pad.min) / pad.size(),
        press: press.unwrap_or(0.5),
        ms,
    };
    if resp.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        w.ink.push(vec![point(at)]);
        w.last_ink = None;
    }
    if resp.dragged()
        && let Some(line) = w.ink.last_mut()
    {
        for at in moves {
            let next = point(at);
            let far = line
                .last()
                .is_none_or(|l| (l.at - next.at).length() > 0.0015);
            if far {
                line.push(next);
            }
        }
    }
    if resp.drag_stopped() {
        w.last_ink = Some(Instant::now());
    }
    if w.last_ink.is_some() || w.reading.is_some() {
        let soon = std::time::Duration::from_millis(100);
        ui.ctx().request_repaint_after(soon);
    }
    paint_ink(&p.with_clip_rect(pad), pad, &w.ink);
    if !w.ink.is_empty() {
        let at = Rect::from_center_size(pad.right_top() + vec2(-24.0, 24.0), Vec2::splat(18.0));
        let again = ui.interact(at.expand(9.0), Id::unique("welcome_again"), Sense::click());
        let on = motion::hover_fade(ui.ctx(), again.id, again.hovered());
        p.circle_filled(at.center(), 16.0, fill_soft().gamma_multiply(on));
        svg_icons::paint(&p, at, "undo", text_secondary());
        if again.tip("Write it again").clicked() {
            w.ink.clear();
            w.last_ink = None;
            w.reading = None;
            if !w.typed {
                w.name.clear();
                w.read = None;
            }
        }
    }
    let field = Rect::from_center_size(
        pos2(below.center().x, pad.bottom() + 34.0),
        vec2(260.0, 36.0),
    );
    p.rect_filled(field, 18.0, fill_soft());
    let edit = egui::TextEdit::singleline(&mut w.name)
        .id(Id::unique("welcome_name"))
        .hint_text(crate::i18n::say("or type it"))
        .font(FontId::proportional(15.0))
        .frame(egui::Frame::NONE)
        .align(Align2::CENTER_CENTER);
    if ui.put(field.shrink2(vec2(14.0, 4.0)), edit).changed() {
        w.typed = !w.name.is_empty();
    }
}

fn color(ui: &mut Ui, app: &mut NoteSysApp, w: &Welcome, below: Rect) {
    let p = ui.painter().clone();
    let s = below.height() / 300.0;
    let top = below.top() + 40.0 * s;
    let pitch = (58.0 * s).min((below.width() - 40.0) / COLORS.len() as f32);
    let x0 = below.center().x - pitch * (COLORS.len() as f32 - 1.0) * 0.5;
    for (i, (rgb, name)) in COLORS.into_iter().enumerate() {
        let name = crate::i18n::say(name);
        let c = pos2(x0 + pitch * i as f32, top);
        let id = Id::unique(("welcome_color", i));
        let hit = Rect::from_center_size(c, Vec2::splat(pitch * 0.9));
        let resp = ui.interact(hit, id, Sense::click());
        let on = app.tools.accent_color == rgb;
        let big = if on {
            1.18
        } else if resp.hovered() {
            1.08
        } else {
            1.0
        };
        let big = motion::spring_to(ui.ctx(), id.with("big"), big, 0.28, 0.6);
        let [r, g, b] = rgb;
        let fill = Color32::from_rgb(r, g, b);
        p.circle_filled(c, 18.0 * s * big, fill);
        let ring = motion::tween(
            ui.ctx(),
            id.with("ring"),
            f32::from(u8::from(on)),
            0.18,
            motion::EASE_OUT,
        );
        if ring > 0.01 {
            let line = Stroke::new(2.5_f32, fill.gamma_multiply(ring));
            p.circle_stroke(c, 18.0 * s * big + 3.0 + 2.0 * ring, line);
        }
        if resp.tip(name).clicked() {
            app.tools.accent_color = rgb;
        }
    }
    // What was written takes the colour at once.
    let k = ((below.bottom() - top - 60.0) / PAD.y).clamp(0.4, 1.3);
    let at = pos2(below.center().x, top + 52.0 + PAD.y * k * 0.5);
    if w.ink.is_empty() {
        let text = if w.name.trim().is_empty() {
            crate::i18n::say("Hello!")
        } else {
            w.name.trim()
        };
        let font = FontId::new(64.0 * k, display_family());
        p.text(at, Align2::CENTER_CENTER, text, font, accent_ink());
    } else {
        paint_ink(&p, Rect::from_center_size(at, PAD * k), &w.ink);
    }
}

/// A small window that shows a look. Returns whether it was chosen.
fn look_card(ui: &Ui, rect: Rect, name: &str, on: bool, dark: [bool; 2], glass: bool) -> bool {
    let id = Id::unique(("welcome_look", name));
    let resp = ui.interact(rect, id, Sense::click());
    let up = motion::spring_to(
        ui.ctx(),
        id.with("up"),
        f32::from(u8::from(resp.hovered())),
        0.26,
        0.62,
    );
    let press = motion::press_scale(ui.ctx(), id, resp.is_pointer_button_down_on(), false);
    let label = pos2(rect.center().x, rect.bottom() - 10.0);
    let r = rect.with_max_y(rect.bottom() - 28.0);
    let r = Rect::from_center_size(r.center() - vec2(0.0, 4.0 * up), r.size() * press);
    let p = ui.painter();
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: surfaces::SHADOW,
    };
    p.add(shadow.as_shape(r, 14));
    let halves = [r.with_max_x(r.center().x), r.with_min_x(r.center().x)];
    for (half, dark) in halves.into_iter().zip(dark) {
        let p = p.with_clip_rect(half.intersect(ui.clip_rect()));
        let (back, bar, mark) = if dark {
            (
                Color32::from_rgb(18, 18, 20),
                Color32::from_rgb(44, 44, 48),
                Color32::from_white_alpha(70),
            )
        } else {
            (
                Color32::from_rgb(247, 247, 249),
                Color32::WHITE,
                Color32::from_black_alpha(50),
            )
        };
        p.rect_filled(r, 14.0, back);
        let accent = accent_color();
        for (i, long) in [0.7, 0.86, 0.55].into_iter().enumerate() {
            let y = r.top() + r.height() * (0.42 + 0.17 * i as f32);
            let line = Rect::from_min_size(
                pos2(r.left() + 14.0, y),
                vec2((r.width() - 28.0) * long, 5.0),
            );
            p.rect_filled(line, 2.5, if i == 0 { accent } else { mark });
        }
        let top = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(r.width() - 24.0, 20.0));
        if glass {
            // Colour behind the bar, and the bar lets it through.
            let behind = top.with_max_x(top.left() + top.width() * 0.45);
            p.rect_filled(behind.translate(vec2(18.0, 9.0)), 8.0, accent);
            p.rect_filled(top, 10.0, bar.gamma_multiply(0.62));
            let rim = Color32::from_white_alpha(if dark { 90 } else { 220 });
            let rim = Stroke::new(1.0_f32, rim);
            p.rect_stroke(top, 10.0, rim, egui::StrokeKind::Inside);
        } else {
            p.rect_filled(top, 6.0, bar);
        }
    }
    let ring = motion::tween(
        ui.ctx(),
        id.with("on"),
        f32::from(u8::from(on)),
        0.18,
        motion::EASE_OUT,
    );
    let line = Stroke::new(
        1.0 + 1.5 * ring,
        border_subtle().lerp_to_gamma(accent_color(), ring),
    );
    p.rect_stroke(
        r.expand(3.0 * ring),
        14.0 + 3.0 * ring,
        line,
        egui::StrokeKind::Outside,
    );
    let color = if on { text_primary() } else { text_secondary() };
    p.text(
        label,
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(13.5),
        color,
    );
    resp.clicked()
}

fn look(ui: &mut Ui, app: &mut NoteSysApp, below: Rect) {
    let gap = 18.0;
    let rows = 2.0;
    let h = ((below.height() - gap) / rows).clamp(96.0, 190.0);
    let size = vec2((h * 1.35).min((below.width() - 4.0 * gap) / 3.0), h);
    let place = |row: usize, col: usize, of: usize| {
        let w = size.x * of as f32 + gap * (of as f32 - 1.0);
        let x = below.center().x - w * 0.5 + (size.x + gap) * col as f32;
        let y = below.top() + (size.y + gap) * row as f32;
        Rect::from_min_size(pos2(x, y), size)
    };
    let glass = appearance::material().0 != Material::Standard;
    let modes = [
        (0, crate::i18n::say("Same as Windows"), [false, true]),
        (1, crate::i18n::say("Light"), [false, false]),
        (2, crate::i18n::say("Dark"), [true, true]),
    ];
    for (col, (mode, name, dark)) in modes.into_iter().enumerate() {
        let rect = place(0, col, 3);
        if look_card(ui, rect, name, app.tools.theme_mode == mode, dark, glass) {
            let wants = match mode {
                1 => false,
                2 => true,
                _ => app.os_dark,
            };
            if wants == is_dark() {
                app.tools.theme_mode = mode;
            } else {
                magic_ui::request_animated_theme_toggle(ui.ctx(), rect.center(), mode);
            }
        }
    }
    let now = is_dark();
    for (col, (name, is_glass)) in [
        (crate::i18n::say("Clean"), false),
        (crate::i18n::say("Liquid Glass"), true),
    ]
    .into_iter()
    .enumerate()
    {
        if look_card(
            ui,
            place(1, col, 2),
            name,
            glass == is_glass,
            [now; 2],
            is_glass,
        ) {
            appearance::update(|a| {
                a.material = if is_glass {
                    Material::Glass
                } else {
                    Material::Standard
                };
            });
        }
    }
}

fn tidy(ui: &mut Ui, w: &mut Welcome, below: Rect) {
    let ctx = ui.ctx().clone();
    let s = below.height() / 300.0;
    let folder = below.center() + vec2(170.0, -6.0) * s;
    let folder = Rect::from_center_size(folder, vec2(190.0, 156.0) * s);
    let size = vec2(78.0, 98.0) * s;
    let home = |i: usize| {
        let lies = [vec2(-250.0, -34.0), vec2(-168.0, 26.0), vec2(-96.0, -40.0)][i];
        below.center() + lies * s
    };
    let near = w
        .held
        .is_some_and(|i| folder.expand(16.0).contains(home(i) + w.notes[i].moved));
    let peek = motion::spring_to(
        &ctx,
        Id::unique("welcome_peek"),
        if near { 1.0 } else { 0.35 },
        0.3,
        0.6,
    );
    let count = w.notes.iter().filter(|n| n.put).count();
    let bump = motion::spring_to(
        &ctx,
        Id::unique("welcome_bump"),
        1.0 + 0.04 * count as f32,
        0.3,
        0.42,
    );
    let art = Rect::from_center_size(folder.center(), folder.size() * bump);
    let [r, g, b, _] = accent_color().to_array();
    super::folder_3d_peek::paint_static_folder(ui.painter(), art, [r, g, b], peek);
    if count > 0 {
        let n = count.to_string();
        let font = FontId::new(26.0, display_family());
        ui.painter().text(
            art.center() + vec2(0.0, 26.0),
            Align2::CENTER_CENTER,
            n,
            font,
            Color32::WHITE,
        );
    }
    motion::paint_particle_burst(
        &ctx,
        ui.painter(),
        art.center(),
        count as u64,
        accent_color(),
        16,
    );

    for i in 0..w.notes.len() {
        let id = Id::unique(("welcome_note", i));
        let to = if w.notes[i].put {
            folder.center() - home(i)
        } else {
            w.notes[i].moved
        };
        let held = w.held == Some(i);
        // In the hand it is where the pointer is; let go, it springs.
        let (x, y) = if held {
            ctx.data_mut(|d| d.insert_temp(id.with("held"), true));
            (to.x, to.y)
        } else {
            (
                motion::spring_to(&ctx, id.with("x"), to.x, 0.34, 0.72),
                motion::spring_to(&ctx, id.with("y"), to.y, 0.34, 0.72),
            )
        };
        if held {
            // The springs follow along unseen, so that they start from here.
            motion::spring_to(&ctx, id.with("x"), to.x, 0.01, 1.0);
            motion::spring_to(&ctx, id.with("y"), to.y, 0.01, 1.0);
        }
        let shown = f32::from(u8::from(!w.notes[i].put));
        let shown = motion::tween(&ctx, id.with("in"), shown, 0.26, motion::EASE_OUT);
        if shown < 0.02 {
            continue;
        }
        let up = motion::spring_to(&ctx, id.with("up"), f32::from(u8::from(held)), 0.22, 0.6);
        let c = home(i) + vec2(x, y);
        let r = Rect::from_center_size(c, size * (0.3 + 0.7 * shown) * (1.0 + 0.08 * up));
        let shadow = egui::Shadow {
            offset: [0, (3.0 + 9.0 * up) as i8],
            blur: (12.0 + 18.0 * up) as u8,
            spread: 0,
            color: surfaces::SHADOW,
        };
        let p = ui.painter();
        p.add(shadow.as_shape(r, 8));
        p.rect_filled(
            r,
            8.0,
            Color32::from_rgb(252, 252, 253).gamma_multiply(shown),
        );
        for (n, long) in [0.5, 0.78, 0.7, 0.4 + 0.1 * i as f32]
            .into_iter()
            .enumerate()
        {
            let y = r.top() + r.height() * (0.2 + 0.17 * n as f32);
            let line = Rect::from_min_size(
                pos2(r.left() + r.width() * 0.13, y),
                vec2(r.width() * 0.74 * long, 4.0),
            );
            let color = if n == 0 {
                accent_color()
            } else {
                Color32::from_gray(205)
            };
            p.rect_filled(line, 2.0, color.gamma_multiply(shown));
        }
        if w.notes[i].put {
            continue;
        }
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::Grab);
        // A tap is enough for who cannot drag.
        if resp.clicked() {
            w.notes[i].put = true;
        }
        if resp.drag_started() {
            w.held = Some(i);
        }
        if resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            w.notes[i].moved += resp.drag_delta();
        }
        if resp.drag_stopped() {
            w.held = None;
            w.notes[i].put = near;
            if !near {
                w.notes[i].moved = Vec2::ZERO;
            }
        }
    }
}

fn begin(ui: &mut Ui, below: Rect) -> Option<Begin> {
    let tiles = [
        (
            "pen",
            crate::i18n::say("A blank page"),
            crate::i18n::say("Start writing"),
            Begin::Blank,
        ),
        (
            "import",
            crate::i18n::say("Open a file"),
            crate::i18n::say("PDF, picture, Word"),
            Begin::File,
        ),
        (
            "compass",
            crate::i18n::say("Show me around"),
            crate::i18n::say("Two minutes, hands on"),
            Begin::Tour,
        ),
        (
            "home",
            crate::i18n::say("Just look"),
            crate::i18n::say("I'll find my way"),
            Begin::Look,
        ),
    ];
    let gap = 16.0;
    let s = below.height() / 300.0;
    let wide = ((below.width() - 5.0 * gap) / 4.0).min(168.0 * s);
    let tall = 156.0 * s;
    let x0 = below.center().x - (wide * 4.0 + gap * 3.0) * 0.5;
    let mut chosen = None;
    for (i, (icon, name, about, what)) in tiles.into_iter().enumerate() {
        let id = Id::unique(("welcome_begin", i));
        let rect = Rect::from_min_size(
            pos2(x0 + (wide + gap) * i as f32, below.top() + 30.0 * s),
            vec2(wide, tall),
        );
        let resp = ui.interact(rect, id, Sense::click());
        let up = f32::from(u8::from(resp.hovered()));
        let up = motion::spring_to(ui.ctx(), id.with("up"), up, 0.26, 0.6);
        let press = motion::press_scale(ui.ctx(), id, resp.is_pointer_button_down_on(), false);
        let r = Rect::from_center_size(rect.center() - vec2(0.0, 5.0 * up), rect.size() * press);
        surfaces::paint(
            ui.painter(),
            r,
            22.0,
            is_dark(),
            surfaces::Elevation::Popover,
        );
        let p = ui.painter();
        let badge = r.center_top() + vec2(0.0, 50.0 * s);
        p.circle_filled(badge, 24.0 * s, accent_color());
        let art = Rect::from_center_size(badge, Vec2::splat(23.0 * s));
        svg_icons::paint(p, art, icon, crate::ui::theme::on_accent());
        let font = FontId::new(15.0, super::theme::semibold_family());
        let at = badge + vec2(0.0, 46.0 * s);
        p.text(at, Align2::CENTER_CENTER, name, font, text_primary());
        let font = FontId::proportional(12.0);
        let at = at + vec2(0.0, 21.0);
        p.text(at, Align2::CENTER_CENTER, about, font, text_muted());
        if resp.clicked() {
            chosen = Some(what);
        }
    }
    if crate::model::storage::fixed().is_none() {
        let line = Rect::from_center_size(
            pos2(below.center().x, below.top() + 30.0 * s + tall + 34.0 * s),
            vec2(below.width().min(700.0), 30.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
            let words = crate::i18n::say(
                "Keep everything in another folder, such as an Obsidian vault\u{2026}",
            );
            let b = nsm::ButtonVariant::Ghost;
            ui.vertical_centered(|ui| {
                if nsm::button(ui, "welcome_folder", None, words, b, 30.0).clicked() {
                    chosen = Some(Begin::Folder);
                }
            });
        });
    }
    chosen
}

/// Back, where one is, and on. Returns whether it was skipped.
fn footer(ui: &mut Ui, w: &mut Welcome, screen: Rect) -> bool {
    let row = Rect::from_center_size(
        pos2(screen.center().x, screen.bottom() - 42.0),
        vec2((screen.width() - 48.0).min(760.0), 40.0),
    );
    let ctx = ui.ctx().clone();
    let gap = 14.0;
    let x0 = row.center().x - gap * (STEPS.len() as f32 - 1.0) * 0.5;
    for (i, step) in STEPS.into_iter().enumerate() {
        let on = f32::from(u8::from(step == w.step));
        let on = motion::spring_to(&ctx, Id::unique(("welcome_dot", i)), on, 0.3, 0.7);
        let c = pos2(x0 + gap * i as f32, row.center().y);
        let r = Rect::from_center_size(c, vec2(7.0 + 7.0 * on.max(0.0), 7.0));
        let color = text_muted().gamma_multiply(0.45);
        let color = color.lerp_to_gamma(accent_color(), on.clamp(0.0, 1.0));
        ui.painter().rect_filled(r, 3.5, color);
    }
    let mut skip = false;
    let mut by = 0;
    ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
        ui.horizontal_centered(|ui| {
            use nsm::ButtonVariant::{Ghost, Primary};
            if w.step == Step::Write {
                skip = nsm::button(
                    ui,
                    "welcome_skip",
                    None,
                    crate::i18n::say("Skip"),
                    Ghost,
                    36.0,
                )
                .clicked();
            } else if nsm::button(
                ui,
                "welcome_back",
                None,
                crate::i18n::say("Back"),
                Ghost,
                36.0,
            )
            .clicked()
            {
                by = -1;
            }
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                if w.step == Step::Begin {
                    return;
                }
                let next =
                    nsm::button_wide(ui, "welcome_next", None, "Continue", Primary, 38.0, 118.0);
                if next.clicked() {
                    by = 1;
                }
                if w.step != Step::Write {
                    skip = nsm::button(
                        ui,
                        "welcome_skip",
                        None,
                        crate::i18n::say("Skip"),
                        Ghost,
                        36.0,
                    )
                    .clicked();
                }
            });
        });
    });
    if by == 0 && w.step != Step::Begin && ctx.input(|i| i.key_pressed(Key::Enter)) {
        by = 1;
    }
    if by != 0 {
        ctx.memory_mut(|m| m.surrender_focus(Id::unique("welcome_name")));
        w.go(by);
    }
    skip
}

/// Keeps what was made on the way, and opens what comes first.
fn finish(ctx: &egui::Context, app: &mut NoteSysApp, w: &Welcome, what: &Begin) {
    app.tools.welcomed = true;
    let name = w.name.trim();
    if app.account_ui.account.is_none() && !name.is_empty() {
        let mut username = onboarding::suggest_username(name);
        while username.len() < account::USERNAME_MIN {
            username.push('0');
        }
        if let Ok(mut acct) = Account::new(name, &username, chrono::Utc::now()) {
            let part = |v: f32| (v * 10_000.0).round() as i32;
            let line = |s: &Vec<Point>| {
                let point = |p: &Point| [part(p.at.x), part(p.at.y), p.ms];
                s.iter().map(point).collect::<Vec<_>>()
            };
            acct.signature_strokes = w.ink.iter().map(line).collect();
            acct.intro_done = !matches!(what, Begin::Tour);
            match acct.save() {
                Ok(()) => app.account_ui.account = Some(acct),
                Err(e) => app.notify(crate::i18n::fill(
                    "Your name could not be saved: {e}",
                    &[&e],
                )),
            }
        }
    }
    match what {
        Begin::Blank => {
            use crate::model::document::{
                CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme,
            };
            let nb = Notebook::new(
                crate::i18n::say("My first notebook"),
                None,
                CoverStyle::NoCover,
                PaperSize::A4,
                PaperTemplate::Dotted,
                PaperTheme::White,
            );
            app.create_and_open_notebook(nb, Default::default());
        }
        Begin::File => super::sheets::open_import(app, false),
        Begin::Tour => onboarding::start_tour(ctx, app),
        Begin::Look => {}
        Begin::Folder => super::storage_page::choose(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_is_taken_for_a_name() {
        assert_eq!(as_name(" Ada "), Some("Ada".into()));
        assert_eq!(
            as_name("Zo\u{eb} O'Brien."),
            Some("Zo\u{eb} O'Brien".into())
        );
        for not in ["", "x", "3+4=7", "a b c d e f", "~~"] {
            assert_eq!(as_name(not), None, "{not}");
        }
    }

    #[test]
    fn one_can_go_back_and_not_past_the_ends() {
        let mut w = Welcome::default();
        w.go(-1);
        assert_eq!(w.step, Step::Write);
        for _ in 0..9 {
            w.go(1);
        }
        assert_eq!(w.step, Step::Begin);
        w.go(-1);
        assert_eq!(w.step, Step::Tidy);
    }
}
