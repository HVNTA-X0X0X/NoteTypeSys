//! Interactive, freely draggable Notesy companion with tactile throw/bounce physics,
//! quick actions, and strictly event-driven zero-idle-CPU scheduling.

use crate::ui::spoken::Tip as _;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};

use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;

/// All 20 official Notebro moods (from `assets/notebro/notebro-*.svg`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum NotebroMood {
    #[default]
    Idle,
    Wave,
    Write,
    Read,
    Think,
    Cheer,
    Dance,
    Excited,
    Laugh,
    Love,
    Proud,
    Smug,
    Wink,
    Sip,
    Nap,
    Sad,
    Worried,
    Angry,
    Startled,
    Dizzy,
}

impl NotebroMood {
    pub const ALL: [Self; 20] = [
        Self::Idle,
        Self::Wave,
        Self::Write,
        Self::Read,
        Self::Think,
        Self::Cheer,
        Self::Dance,
        Self::Excited,
        Self::Laugh,
        Self::Love,
        Self::Proud,
        Self::Smug,
        Self::Wink,
        Self::Sip,
        Self::Nap,
        Self::Sad,
        Self::Worried,
        Self::Angry,
        Self::Startled,
        Self::Dizzy,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Wave => "Wave",
            Self::Write => "Writing",
            Self::Read => "Reading",
            Self::Think => "Thinking",
            Self::Cheer => "Cheering",
            Self::Dance => "Dancing",
            Self::Excited => "Excited",
            Self::Laugh => "Laughing",
            Self::Love => "Loving it",
            Self::Proud => "Proud",
            Self::Smug => "Smug",
            Self::Wink => "Winking",
            Self::Sip => "Coffee sip",
            Self::Nap => "Power nap",
            Self::Sad => "Sad",
            Self::Worried => "Worried",
            Self::Angry => "Grumpy",
            Self::Startled => "Startled",
            Self::Dizzy => "Dizzy",
        }
    }

    pub const fn svg(self) -> &'static str {
        match self {
            Self::Idle => include_str!("../../assets/notebro/notebro-idle.svg"),
            Self::Wave => include_str!("../../assets/notebro/notebro-wave.svg"),
            Self::Write => include_str!("../../assets/notebro/notebro-write.svg"),
            Self::Read => include_str!("../../assets/notebro/notebro-read.svg"),
            Self::Think => include_str!("../../assets/notebro/notebro-think.svg"),
            Self::Cheer => include_str!("../../assets/notebro/notebro-cheer.svg"),
            Self::Dance => include_str!("../../assets/notebro/notebro-dance.svg"),
            Self::Excited => include_str!("../../assets/notebro/notebro-excited.svg"),
            Self::Laugh => include_str!("../../assets/notebro/notebro-laugh.svg"),
            Self::Love => include_str!("../../assets/notebro/notebro-love.svg"),
            Self::Proud => include_str!("../../assets/notebro/notebro-proud.svg"),
            Self::Smug => include_str!("../../assets/notebro/notebro-smug.svg"),
            Self::Wink => include_str!("../../assets/notebro/notebro-wink.svg"),
            Self::Sip => include_str!("../../assets/notebro/notebro-sip.svg"),
            Self::Nap => include_str!("../../assets/notebro/notebro-nap.svg"),
            Self::Sad => include_str!("../../assets/notebro/notebro-sad.svg"),
            Self::Worried => include_str!("../../assets/notebro/notebro-worried.svg"),
            Self::Angry => include_str!("../../assets/notebro/notebro-angry.svg"),
            Self::Startled => include_str!("../../assets/notebro/notebro-startled.svg"),
            Self::Dizzy => include_str!("../../assets/notebro/notebro-dizzy.svg"),
        }
    }
}

fn notebro_texture(ctx: &egui::Context, mood: NotebroMood, px: u32) -> Option<egui::TextureHandle> {
    use rustc_hash::FxHashMap;
    use std::cell::RefCell;
    const MAX_CACHE: usize = 24;
    type Key = (NotebroMood, [u8; 3], u32);
    thread_local! {
        static CACHE: RefCell<FxHashMap<Key, (egui::TextureHandle, u64)>> = RefCell::new(FxHashMap::default());
    }
    let accent = accent_color();
    let bucket = px.clamp(64, 256).next_power_of_two().min(256);
    let key: Key = (mood, [accent.r(), accent.g(), accent.b()], bucket);
    let pass = ctx.cumulative_pass_nr();
    CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if let Some((tex, used)) = map.get_mut(&key) {
            *used = pass;
            return Some(tex.clone());
        }
        if map.len() >= MAX_CACHE
            && let Some(oldest) = map.iter().min_by_key(|(_, (_, u))| *u).map(|(k, _)| *k)
        {
            map.remove(&oldest);
        }
        let tinted = crate::brand::tint(mood.svg(), accent);
        let tree = resvg::usvg::Tree::from_str(&tinted, &resvg::usvg::Options::default()).ok()?;
        let mut pm = resvg::tiny_skia::Pixmap::new(bucket, bucket)?;
        let sz = tree.size();
        let t = resvg::tiny_skia::Transform::from_scale(
            bucket as f32 / sz.width(),
            bucket as f32 / sz.height(),
        );
        resvg::render(&tree, t, &mut pm.as_mut());
        let pixels: Vec<Color32> = pm
            .pixels()
            .iter()
            .map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()))
            .collect();
        let img = egui::ColorImage::new([bucket as usize, bucket as usize], pixels);
        let tex = ctx.load_texture(
            format!("notebro-{mood:?}-{bucket}"),
            img,
            egui::TextureOptions::LINEAR,
        );
        map.insert(key, (tex.clone(), pass));
        Some(tex)
    })
}

/// Paints Notebro in `mood` inside `rect` with live accent-color matching and squash-and-stretch.
pub fn paint_notebro(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    mood: NotebroMood,
    squash: Vec2,
) {
    let side = rect.width().min(rect.height());
    if side < 4.0 {
        return;
    }
    let px = (side * ctx.pixels_per_point()).round() as u32;
    if let Some(tex) = notebro_texture(ctx, mood, px) {
        let draw_rect = Rect::from_center_size(
            rect.center(),
            vec2(rect.width() * squash.x, rect.height() * squash.y),
        );
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(tex.id(), draw_rect, uv, Color32::WHITE);
    }
}

/// Interactive Notebro sprite for Onboarding, Focus Flight, and Empty States.
pub fn show_notebro_badge(
    ui: &mut egui::Ui,
    mood: NotebroMood,
    size: f32,
    hover_label: &str,
) -> egui::Response {
    let (area, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let ctx = ui.ctx();
    let reduced = super::motion::reduced(ctx);
    let target = if resp.is_pointer_button_down_on() {
        3.0_f32
    } else if resp.hovered() && !reduced {
        -4.0_f32
    } else {
        0.0_f32
    };
    let lift = if reduced {
        0.0
    } else {
        super::motion::spring_to(ctx, resp.id.with("notebro_hop"), target, 0.26, 0.56)
    };
    let squash = if resp.is_pointer_button_down_on() && !reduced {
        vec2(1.07, 0.92)
    } else if resp.hovered() && !reduced {
        vec2(0.97, 1.04)
    } else {
        vec2(1.0, 1.0)
    };
    let shadow_scale = (1.0 - (-lift).max(0.0) * 0.04).clamp(0.72, 1.05);
    let shadow_r = Rect::from_center_size(
        pos2(area.center().x, area.bottom() - size * 0.06),
        vec2(size * 0.56 * shadow_scale, size * 0.10 * shadow_scale),
    );
    ui.painter().rect_filled(
        shadow_r,
        CornerRadius::same((shadow_r.height() * 0.5).round() as u8),
        Color32::from_black_alpha(if is_dark() { 64 } else { 26 }),
    );
    let draw = Rect::from_center_size(area.center() + vec2(0.0, lift), area.size());
    paint_notebro(ctx, ui.painter(), draw, mood, squash);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), hover_label)
    });
    resp.tip(hover_label)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NotesyActivity {
    #[default]
    Peeking,
    ReadingBook,
    Studying,
    Flashcards,
    CoffeeBreak,
    Cheering,
    Startled,
    Napping,
    Flying,
    Dictating,
}

impl NotesyActivity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Peeking => crate::i18n::say("Peeking"),
            Self::ReadingBook => crate::i18n::say("Reading a book"),
            Self::Studying => crate::i18n::say("Studying & taking notes"),
            Self::Flashcards => crate::i18n::say("Reviewing flashcards"),
            Self::CoffeeBreak => crate::i18n::say("Coffee break"),
            Self::Cheering => crate::i18n::say("Cheering you on!"),
            Self::Startled => "Hey!!",
            Self::Napping => crate::i18n::say("Power napping"),
            Self::Flying => crate::i18n::say("Wheee!"),
            Self::Dictating => crate::i18n::say("Listening to dictation"),
        }
    }
}

pub struct NotesyCompanion {
    pub activity: NotesyActivity,
    pub mood_override: Option<NotebroMood>,
    pub snap_to_edges: bool,
    /// Free screen position (center of Notesy sprite). `None` anchors in the bottom-left corner.
    pub pos: Option<Pos2>,
    /// Damped glide velocity (px/s) after releasing a drag toss.
    pub vel: Vec2,
    /// Where it waits: the place above, or the nearest where it covers nothing.
    spot: Option<Pos2>,
    /// There is no room for all of it, only for the small icon.
    crowded: bool,
    /// What must stay uncovered, and when that was looked up.
    taken: Vec<Rect>,
    looked: Option<Instant>,
    pub dragging: bool,
    pub last_switch: Instant,
    pub last_interaction: Instant,
    pub last_section: LibrarySection,
    pub last_screen: AppScreen,
    pub last_toast_ts: Option<Instant>,
    pub poke_count: u8,
    pub pet_accum: f32,
    pub drag_quips: usize,
    greeted: u8,
    pub speech: Option<(String, Instant, Duration)>,
}

impl Default for NotesyCompanion {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            activity: NotesyActivity::ReadingBook,
            mood_override: None,
            spot: None,
            crowded: false,
            taken: Vec::new(),
            looked: None,
            snap_to_edges: false,
            pos: None,
            vel: Vec2::ZERO,
            dragging: false,
            last_switch: now,
            last_interaction: now,
            last_section: LibrarySection::Documents,
            last_screen: AppScreen::Library,
            last_toast_ts: None,
            poke_count: 0,
            pet_accum: 0.0,
            drag_quips: 0,
            greeted: 0,
            speech: Some((
                crate::i18n::say("Hey! Drag me anywhere on your screen!").into(),
                now,
                Duration::from_secs(4),
            )),
        }
    }
}

impl NotesyCompanion {
    /// Says something the first time a place is visited, not on every visit.
    fn greet(&mut self, place: u8, msg: &str) {
        if self.greeted & place == 0 {
            self.greeted |= place;
            self.say(msg, 3.0);
        }
    }

    pub fn say(&mut self, msg: impl Into<String>, secs: f32) {
        if !crate::appearance::get().notesy_quiet {
            self.speech = Some((msg.into(), Instant::now(), Duration::from_secs_f32(secs)));
        }
    }

    pub fn reset_position(&mut self) {
        self.pos = None;
        self.vel = Vec2::ZERO;
        self.dragging = false;
        crate::appearance::update(|look| look.notesy_small = false);
    }
}

const AREA: &str = "notesy_corner_companion";
/// Its size, and that of the small icon.
const FULL: f32 = 76.0;
const SMALL: f32 = 36.0;

/// Renders the freely draggable, interactive Notesy companion with zero idle CPU burn.
pub fn show_corner_companion(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !crate::appearance::show_notesy_mascot() || app.split_ui.presentation_mode {
        return;
    }

    let now = Instant::now();
    let (now_seconds, dt, screen) = ctx.input(|i| {
        (
            i.time as f32,
            i.stable_dt.clamp(0.001, 0.05),
            i.content_rect(),
        )
    });
    let inking = app.active_capture.is_some() || app.pen_input.session.in_contact;
    let reduced_motion = super::motion::reduced(ctx);
    let low_power = crate::perf::is_low_power();

    // 1. React to workspace / section transitions
    if app.screen != app.notesy.last_screen || app.library_ui.section != app.notesy.last_section {
        app.notesy.last_screen = app.screen;
        app.notesy.last_section = app.library_ui.section;
        app.notesy.last_interaction = now;
        app.notesy.last_switch = now;
        match app.screen {
            AppScreen::Workspace => {
                app.notesy.activity = NotesyActivity::Studying;
                app.notesy.greet(
                    4,
                    crate::i18n::say("Locking in! Drag me aside if I'm in your way."),
                );
            }
            AppScreen::Library => match app.library_ui.section {
                LibrarySection::Knowledge => {
                    app.notesy.activity = NotesyActivity::ReadingBook;
                    app.notesy
                        .greet(1, crate::i18n::say("Connecting dots in Knowledge?"));
                }
                LibrarySection::StudyDecks => {
                    app.notesy.activity = NotesyActivity::Flashcards;
                    app.notesy.greet(
                        2,
                        crate::i18n::say("Flashcards or Focus Flight? You've got this."),
                    );
                }
                LibrarySection::Documents => {
                    app.notesy.activity = NotesyActivity::Peeking;
                }
                _ => {}
            },
        }
    }

    // 2. React to fresh success toasts
    if let Some((msg, ts)) = &app.toast_ui.current
        && app.notesy.last_toast_ts != Some(*ts)
    {
        app.notesy.last_toast_ts = Some(*ts);
        if super::orb::is_success_message(msg) {
            app.notesy.activity = NotesyActivity::Cheering;
            app.notesy.last_switch = now;
            app.notesy.last_interaction = now;
            app.notesy.say("Nice work! Tiny victory dance!", 2.8);
        }
    }

    // 3. Autonomous idle activity cycle (zero-cost timer check)
    if !app.notesy.dragging {
        if now.duration_since(app.notesy.last_interaction) > Duration::from_secs(600) {
            app.notesy.activity = NotesyActivity::Napping;
        } else if now.duration_since(app.notesy.last_switch) > Duration::from_secs(28) {
            app.notesy.last_switch = now;
            app.notesy.activity = match app.notesy.activity {
                NotesyActivity::Peeking => NotesyActivity::ReadingBook,
                NotesyActivity::ReadingBook => NotesyActivity::Studying,
                NotesyActivity::Studying => NotesyActivity::Flashcards,
                NotesyActivity::Flashcards => NotesyActivity::CoffeeBreak,
                _ => NotesyActivity::Peeking,
            };
        }
    }

    // 4. Expire speech bubble
    if let Some((_, start, dur)) = &app.notesy.speech
        && now.duration_since(*start) > *dur
    {
        app.notesy.speech = None;
    }

    // 5. Resolve screen position & damped throw/bounce physics
    let pad = 42.0f32;
    let min_x = (screen.left() + pad).min(screen.center().x);
    let max_x = (screen.right() - pad).max(screen.center().x);
    let min_y = (screen.top() + pad + 32.0).min(screen.center().y);
    let max_y = (screen.bottom() - pad).max(screen.center().y);
    // Text documents keep a status bar and proofing strip at the bottom, and their bottom-left
    // corner holds controls, so the companion waits higher up in the right margin.
    let in_text_doc = app.screen == AppScreen::Workspace
        && app
            .open_docs
            .get(app.active_tab)
            .is_some_and(|d| d.notebook.kind == crate::model::document::DocumentKind::TextDocument);
    let bottom_clearance = if in_text_doc {
        132.0
    } else if app.screen == AppScreen::Workspace {
        78.0
    } else {
        44.0
    };
    let home_x = if in_text_doc {
        screen.right() - 52.0
    } else {
        screen.left() + 52.0
    };
    let default_pos = pos2(
        home_x.clamp(min_x, max_x),
        (screen.bottom() - bottom_clearance).clamp(min_y, max_y),
    );

    let mut center = app.notesy.pos.unwrap_or(default_pos);
    let mut physics_moving = false;
    if !app.notesy.dragging && app.notesy.vel.length_sq() > 25.0 {
        center += app.notesy.vel * dt;
        // Soft bounce off screen edges
        if center.x < min_x {
            center.x = min_x;
            app.notesy.vel.x = app.notesy.vel.x.abs() * 0.45;
        } else if center.x > max_x {
            center.x = max_x;
            app.notesy.vel.x = -app.notesy.vel.x.abs() * 0.45;
        }
        if center.y < min_y {
            center.y = min_y;
            app.notesy.vel.y = app.notesy.vel.y.abs() * 0.45;
        } else if center.y > max_y {
            center.y = max_y;
            app.notesy.vel.y = -app.notesy.vel.y.abs() * 0.45;
        }
        let damping = (-7.5 * dt).exp();
        app.notesy.vel *= damping;
        if app.notesy.vel.length_sq() <= 25.0 {
            app.notesy.vel = Vec2::ZERO;
            if app.notesy.snap_to_edges {
                let d_left = (center.x - min_x).abs();
                let d_right = (max_x - center.x).abs();
                center.x = if d_left <= d_right { min_x } else { max_x };
            }
            if app.notesy.activity == NotesyActivity::Flying {
                app.notesy.activity = NotesyActivity::Cheering;
                app.notesy.last_switch = now;
            }
        } else {
            physics_moving = true;
        }
        app.notesy.pos = Some(center);
    } else {
        center = pos2(center.x.clamp(min_x, max_x), center.y.clamp(min_y, max_y));
        if app.notesy.pos.is_some() {
            app.notesy.pos = Some(center);
        }
    }

    // Good manners: look a few times a second for text and buttons, and step aside.
    let small = crate::appearance::notesy_small();
    let own = egui::LayerId::new(egui::Order::Middle, egui::Id::unique(AREA));
    let due = app
        .notesy
        .looked
        .is_none_or(|t| now.duration_since(t) > Duration::from_millis(350));
    if due && !app.notesy.dragging && !physics_moving {
        let me = &mut app.notesy;
        me.looked = Some(now);
        me.taken = super::clear_space::taken(ctx, own);
        let room = Rect::from_min_max(pos2(min_x, min_y), pos2(max_x, max_y)).expand(pad - 4.0);
        let find = |side: f32| {
            let size = Vec2::splat(side);
            let free = |at: &Pos2| {
                room.contains(*at)
                    && super::clear_space::is_free(Rect::from_center_size(*at, size), &me.taken)
            };
            // Its own place first, then where it already is.
            Some(center)
                .filter(free)
                .or_else(|| me.spot.filter(free))
                .or_else(|| super::clear_space::nearest(center, size, room, &me.taken))
        };
        let whole = if small { None } else { find(FULL - 8.0) };
        me.crowded = whole.is_none();
        me.spot = whole.or_else(|| find(SMALL)).or(Some(center));
    }
    let resting = app
        .notesy
        .spot
        .filter(|_| !app.notesy.dragging && !physics_moving);
    let goal = resting.unwrap_or(center);
    let part = f32::from(small || (app.notesy.crowded && !app.notesy.dragging));
    let glide =
        |name: &str, to: f32| super::motion::spring_to(ctx, own.id.with(name), to, 0.42, 0.86);
    let away = if resting.is_some() {
        goal - center
    } else {
        Vec2::ZERO
    };
    let shift = vec2(glide("x", away.x), glide("y", away.y));
    let shrunk = glide("small", part).clamp(0.0, 1.0);
    let center = center + shift;
    let side = egui::lerp(FULL..=SMALL, shrunk);
    // While someone writes next to it, it fades out of the way.
    let near = inking
        && ctx
            .input(|i| i.pointer.latest_pos())
            .is_some_and(|p| p.distance(center) < 170.0);
    let seen = glide("seen", if near { 0.15 } else { 1.0 }).clamp(0.0, 1.0);
    let mut animating_this_frame = app.notesy.dragging || physics_moving;

    let speech_text = app.notesy.speech.as_ref().map(|(s, _, _)| s.clone());
    let area_origin = center - Vec2::splat(side * 0.5);
    let mut start_flight = false;
    let mut open_palette = false;
    let mut quick_note = false;
    if app.stt.is_active() {
        app.notesy.activity = NotesyActivity::Dictating;
    } else if app.notesy.activity == NotesyActivity::Dictating {
        app.notesy.activity = NotesyActivity::Studying;
    }

    egui::Area::new(own.id)
        .fixed_pos(area_origin)
        .constrain(false)
        .interactable(!near)
        // Below Foreground so side panels and menus cover the companion, not the reverse.
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.set_opacity(seen);
            // Beside it if there is room, or above. Without room for its words it says nothing.
            let bubble = speech_text.filter(|_| !app.notesy.dragging).and_then(|text| {
                let font = FontId::proportional(12.0);
                let text = ui.painter().layout(text, font, text_primary(), 216.0);
                let size = text.size() + vec2(24.0, 16.0);
                let far = side * 0.5 + 8.0;
                let places = [
                    center + vec2(far + size.x * 0.5, 0.0),
                    center - vec2(far + size.x * 0.5, 0.0),
                    center - vec2(0.0, far + size.y * 0.5),
                ];
                let places = places.map(|at| Rect::from_center_size(at, size));
                let fits = |r: &Rect| {
                    screen.shrink(6.0).contains_rect(*r)
                        && super::clear_space::is_free(*r, &app.notesy.taken)
                };
                places.into_iter().find(fits).map(|r| (r, text))
            });
            if let Some((rect, text)) = bubble {
                ui.painter().rect(
                    rect,
                    CornerRadius::same(12),
                    bg_popover(),
                    Stroke::new(1.0_f32, border_subtle()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().galley(rect.min + vec2(12.0, 8.0), text, text_primary());
                let resp = ui.interact(rect, own.id.with("words"), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::i18n::say("Dismiss Notebro message")));
                if resp.tip("Click to dismiss").clicked() {
                    app.notesy.speech = None;
                }
            }
            let (area, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
            let hovered = resp.hovered();

            if resp.drag_started() {
                app.notesy.dragging = true;
                app.notesy.pos = Some(center);
                app.notesy.vel = Vec2::ZERO;
                app.notesy.activity = NotesyActivity::Flying;
                app.notesy.last_interaction = now;
                let quips = [
                    crate::i18n::say("Wheee! Where are we going?"),
                    crate::i18n::say("Careful, my bookmarks!"),
                    crate::i18n::say("Taking me for a spin?"),
                    crate::i18n::say("Drop me anywhere on screen!"),
                ];
                let pick = quips[app.notesy.drag_quips % quips.len()];
                app.notesy.drag_quips = app.notesy.drag_quips.wrapping_add(1);
                app.notesy.say(pick, 2.2);
            }
            if resp.dragged() {
                let delta = resp.drag_delta();
                let next = pos2(
                    (center.x + delta.x).clamp(min_x, max_x),
                    (center.y + delta.y).clamp(min_y, max_y),
                );
                app.notesy.pos = Some(next);
                app.notesy.vel = (delta / dt.max(0.008)).clamp(vec2(-900.0, -900.0), vec2(900.0, 900.0));
                app.notesy.last_interaction = now;
                animating_this_frame = true;
            }
            let released = app.notesy.dragging && !super::chrome::primary_button_down(ctx);
            if resp.drag_stopped() || released {
                super::chrome::restore_arrow_cursor(ctx);
                app.notesy.dragging = false;
                app.notesy.last_interaction = now;
                app.notesy.last_switch = now;
                if app.notesy.vel.length_sq() < 2500.0 {
                    app.notesy.vel = Vec2::ZERO;
                    if app.notesy.snap_to_edges
                        && let Some(mut p) = app.notesy.pos
                    {
                        p.x = if (p.x - min_x).abs() <= (max_x - p.x).abs() { min_x } else { max_x };
                        app.notesy.pos = Some(p);
                    }
                    app.notesy.activity = NotesyActivity::Studying;
                    app.notesy.say("Comfy spot!", 1.8);
                } else {
                    animating_this_frame = true;
                }
            }

            // Petting detection (only when hovering without dragging)
            if hovered && !app.notesy.dragging {
                let dx = ctx.input(|i| i.pointer.delta().x.abs());
                app.notesy.pet_accum += dx;
                if app.notesy.pet_accum > 140.0 {
                    app.notesy.pet_accum = 0.0;
                    app.notesy.activity = NotesyActivity::Cheering;
                    app.notesy.last_switch = now;
                    app.notesy.last_interaction = now;
                    app.notesy.say("Hehe! Careful, you'll tickle my bookmarks.", 2.8);
                }
            } else {
                app.notesy.pet_accum = (app.notesy.pet_accum - 4.0).max(0.0);
            }

            if resp.double_clicked() || (small && resp.clicked()) {
                crate::appearance::update(|look| look.notesy_small = !small);
                app.notesy.looked = None;
                app.notesy.last_interaction = now;
                app.notesy.speech = None;
            } else if resp.clicked() {
                app.notesy.last_interaction = now;
                app.notesy.last_switch = now;
                app.notesy.poke_count = app.notesy.poke_count.saturating_add(1);
                if app.notesy.poke_count >= 4 {
                    app.notesy.activity = NotesyActivity::Startled;
                    app.notesy.say("Hey! Drag me or right-click for quick tools!", 3.0);
                    app.notesy.poke_count = 0;
                } else {
                    let quips = [
                        crate::i18n::say("Need a Focus Flight or one more page?"),
                        crate::i18n::say("Tip: Ctrl+K opens the Command Palette!"),
                        crate::i18n::say("I step aside for your text and buttons."),
                    ];
                    let pick = quips[(app.notesy.poke_count as usize) % quips.len()];
                    app.notesy.say(pick, 2.8);
                }
            }

            if hovered || app.notesy.dragging {
                ctx.set_cursor_icon(if app.notesy.dragging {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            }

            // Interactive quick-action + activity context menu
            super::widgets::clean_context_menu(&resp, "notesy_ctx", |ui| {
                ui.label(
                    RichText::new(crate::i18n::fill("Notebro · {}", &[&crate::i18n::say(app.notesy.activity.label())]))
                        .strong()
                        .color(text_primary()),
                );
                ui.separator();
                if super::widgets::cmd_row(ui, super::icons::IconKind::Airplane, "Start 25m Focus Flight", false).clicked() {
                    start_flight = true;
                    ui.close();
                }
                if super::widgets::cmd_row(ui, super::icons::IconKind::Search, "Command palette", false).clicked() {
                    open_palette = true;
                    ui.close();
                }
                if super::widgets::cmd_row(ui, super::icons::IconKind::Pen, "New quick note", false).clicked() {
                    quick_note = true;
                    ui.close();
                }
                ui.separator();
                for (act, lbl, line) in [
                    (NotesyActivity::ReadingBook, crate::i18n::say("Read a book"), crate::i18n::say("Ooh, good chapter.")),
                    (NotesyActivity::Studying, crate::i18n::say("Study with me"), crate::i18n::say("Stylus ready. Let's focus!")),
                    (NotesyActivity::Flashcards, crate::i18n::say("Review flashcards"), crate::i18n::say("Active recall time!")),
                    (NotesyActivity::CoffeeBreak, crate::i18n::say("Coffee break"), crate::i18n::say("Fresh brew. Take a breath.")),
                    (NotesyActivity::Napping, crate::i18n::say("Power nap (0% CPU)"), "Zzz…"),
                ] {
                    if ui.button(lbl).clicked() {
                        app.notesy.activity = act;
                        app.notesy.last_switch = now;
                        app.notesy.say(line, 2.2);
                        ui.close();
                    }
                }
                ui.menu_button(crate::i18n::say("Notebro mood (20)…"), |ui| {
                    if ui.selectable_label(app.notesy.mood_override.is_none(), crate::i18n::say("Auto (match activity)")).clicked() {
                        app.notesy.mood_override = None;
                        ui.close();
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for m in NotebroMood::ALL {
                            if ui.selectable_label(app.notesy.mood_override == Some(m), crate::i18n::say(m.label())).clicked() {
                                app.notesy.mood_override = Some(m);
                                app.notesy.say(crate::i18n::fill("Mood: {}!", &[&crate::i18n::say(m.label())]), 2.0);
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
                ui.checkbox(&mut app.notesy.snap_to_edges, crate::i18n::say("Snap to screen edges"));
                if ui.button(crate::i18n::say("Reset to bottom-left corner")).clicked() {
                    app.notesy.reset_position();
                    ui.close();
                }
                let label = if small { crate::i18n::say("Show in full size") } else { crate::i18n::say("Shrink to a small icon") };
                if ui.button(label).clicked() {
                    crate::appearance::update(|look| look.notesy_small = !small);
                    app.notesy.looked = None;
                    ui.close();
                }
                let quiet = crate::appearance::get().notesy_quiet;
                if ui.button(if quiet { crate::i18n::say("Speak again") } else { crate::i18n::say("Stay silent") }).clicked() {
                    crate::appearance::update(|look| look.notesy_quiet = !quiet);
                    app.notesy.speech = None;
                    ui.close();
                }
            });

            // Only animate continuously during active burst or drag; hover/peek springs self-settle cleanly to 0% idle CPU.
            let burst_active = matches!(
                app.notesy.activity,
                NotesyActivity::Cheering | NotesyActivity::Startled | NotesyActivity::Flying
            ) && now.duration_since(app.notesy.last_interaction) < Duration::from_secs(4);
            let t = if reduced_motion || inking || (!burst_active && !app.notesy.dragging) {
                0.0
            } else {
                animating_this_frame = true;
                now_seconds
            };

            let hop_target = if app.notesy.dragging {
                -4.0
            } else if resp.is_pointer_button_down_on() {
                4.0
            } else if hovered {
                -6.0
            } else if burst_active && app.notesy.activity == NotesyActivity::Cheering {
                -6.0 * (t * 8.0).sin().abs()
            } else {
                0.0
            };
            let lift = super::motion::spring_to(ctx, resp.id.with("hop"), hop_target, 0.24, 0.58);
            if (lift - hop_target).abs() > 0.25 {
                animating_this_frame = true;
            }
            let wiggle_x = if burst_active && app.notesy.activity == NotesyActivity::Startled {
                (t * 28.0).sin() * 3.0
            } else {
                0.0
            };

            let mood = app.notesy.mood_override.unwrap_or(match app.notesy.activity {
                NotesyActivity::Peeking => if hovered { NotebroMood::Wave } else { NotebroMood::Idle },
                NotesyActivity::ReadingBook => NotebroMood::Read,
                NotesyActivity::Studying => NotebroMood::Write,
                NotesyActivity::Flashcards => NotebroMood::Think,
                NotesyActivity::CoffeeBreak => NotebroMood::Sip,
                NotesyActivity::Cheering => if app.notesy.poke_count.is_multiple_of(2) { NotebroMood::Cheer } else { NotebroMood::Dance },
                NotesyActivity::Startled => NotebroMood::Startled,
                NotesyActivity::Napping => NotebroMood::Nap,
                NotesyActivity::Flying => NotebroMood::Excited,
                NotesyActivity::Dictating => NotebroMood::Wink,
            });
            let squash = if app.notesy.dragging && !reduced_motion {
                vec2(0.93, 1.08)
            } else if resp.is_pointer_button_down_on() && !reduced_motion {
                vec2(1.08, 0.90)
            } else if burst_active && !reduced_motion {
                let b = (t * 10.0).sin() * 0.05;
                vec2(1.0 - b, 1.0 + b)
            } else {
                vec2(1.0, 1.0)
            };
            let sprite_rect = Rect::from_center_size(
                area.center() + vec2(wiggle_x, lift),
                Vec2::splat(side - egui::lerp(6.0..=2.0, shrunk)),
            );
            paint_notebro(ctx, ui.painter(), sprite_rect, mood, squash);

            // The poses carry their own props. Only the voice is live.
            if app.notesy.activity == NotesyActivity::Dictating && shrunk <= 0.2 {
                let p = ui.painter();
                    // Bars that follow the microphone.
                    let st = app.stt.status();
                    let base_x = sprite_rect.right() - 18.0;
                    let base_y = sprite_rect.top() + 12.0;
                    for b in 0..4 {
                        let lvl = st.levels.get(b * 3).copied().unwrap_or(0.3);
                        let h = (4.0 + lvl * 12.0).clamp(4.0, 16.0);
                        p.rect_filled(
                            Rect::from_center_size(pos2(base_x + b as f32 * 4.5, base_y), vec2(2.6, h)),
                            1.3,
                            accent_color(),
                        );
                    }
                    animating_this_frame = true;
                }

            resp.tip(crate::i18n::fill("Notebro · {}\nDrag to move, double-click to change size, right-click for quick tools", &[&crate::i18n::say(app.notesy.activity.label())]));
        });

    if start_flight {
        app.study.flight.quick_start(25);
        app.notesy
            .say("Boarding complete! 25m Focus Flight started.", 3.0);
    }
    if open_palette {
        super::command_palette::toggle(ctx);
    }
    if quick_note {
        app.create_quick_scratchpad();
    }

    // Event-driven repaint scheduling: 0% idle CPU when stationary!
    if !inking {
        if animating_this_frame && !reduced_motion {
            ctx.request_repaint_after(Duration::from_millis(if low_power { 32 } else { 16 }));
        } else if let Some((_, started, duration)) = &app.notesy.speech {
            let rem = duration.saturating_sub(now.duration_since(*started));
            ctx.request_repaint_after(rem.max(Duration::from_millis(120)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notesy_paints_the_first_library_frame_without_locking_up() {
        let _look_lock = crate::appearance::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let original = crate::appearance::get();
        crate::appearance::update(|look| look.show_notesy_mascot = true);
        let (done, painted) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = crate::bench::test_data_dir();
            let ctx = egui::Context::default();
            let mut app = NoteSysApp::with_context(&ctx, None);
            let mut frame = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
                    ..Default::default()
                },
                |ctx| show_corner_companion(ctx, &mut app),
            );
            frame.textures_delta.clear();
            let _ = done.send(!frame.shapes.is_empty());
        });
        let result = painted.recv_timeout(Duration::from_secs(10));
        crate::appearance::set(original);
        assert!(result.expect("Notesy must return control to the UI thread"));
    }
}
