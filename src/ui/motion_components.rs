//! NoteTypeSys v0.7 native Rust/egui motion components:
//! - `tab_pill` / `tab_pill_compact`: DesignBookmark stretchy dual-spring pill (leading k=620 c=40, trailing k=170 c=19, 4x substeps, 0% idle CPU)
//! - `show_morph_tooltip`: Shared spring-morphing tooltip bar across hovered controls (`db-morph-tooltip.mp4`)
//! - `morph_action_banner`: Action banner smoothly morphing into a compact status pill (`db-cookie-bite.mp4`)
//! - `show_lecture_voice_bar`: Kokonut UI `ai-voice` visual redesign for NoteTypeSys Lecture Recording
//! - `BpStatus`, `FlapTracker`, `paint_kokonut_barcode`: Kokonut UI notched split-flap Boarding Pass primitives

use crate::ui::spoken::Tip as _;
use crate::ui::surfaces::OrGlass as _;
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Id, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, Ui, Vec2, pos2, vec2,
};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use super::icons::{IconKind, dark_icon_button};
use super::motion;
use super::theme::*;

// ----------------------------------------------------------------------------
// 1. Stretchy Dual-Spring Tab Pill (DesignBookmark port)
// ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Spring1D {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    pub k: f32,
    pub c: f32,
}

impl Spring1D {
    pub const fn new(x: f32, k: f32, c: f32) -> Self {
        Self {
            x,
            v: 0.0,
            target: x,
            k,
            c,
        }
    }

    pub fn tune(&mut self, k: f32, c: f32, reduce_motion: bool) {
        self.k = k;
        self.c = if reduce_motion { 2.0 * k.sqrt() } else { c };
    }

    #[inline]
    pub fn step(&mut self, dt: f32) {
        let _ = notesys_design_system::motion::step_stiffness_damping(
            &mut self.x,
            &mut self.v,
            self.target,
            self.k,
            self.c,
            dt,
            0.05,
            0.5,
        );
    }

    #[inline]
    pub fn is_settled(&self) -> bool {
        (self.x - self.target).abs() < 0.05 && self.v.abs() < 0.5
    }

    #[inline]
    pub fn snap(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }
}

#[derive(Clone, Debug)]
struct TabPillState {
    edge_a: Spring1D,
    edge_b: Spring1D,
    initialized: bool,
    last_selected: usize,
}

impl Default for TabPillState {
    fn default() -> Self {
        Self {
            edge_a: Spring1D::new(0.0, 400.0, 30.0),
            edge_b: Spring1D::new(0.0, 400.0, 30.0),
            initialized: false,
            last_selected: 0,
        }
    }
}

/// Stretchy dual-spring Tab Pill (DesignBookmark physics).
/// Uses 0% CPU once settled (no repaint requested after convergence).
pub fn tab_pill(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tab_pill_sized(ui, id_salt, labels, selected, 12.5, 11.0, 5.0)
}

/// Compact variant for tight sidebars/inspectors.
pub fn tab_pill_compact(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tab_pill_sized(ui, id_salt, labels, selected, 11.5, 9.0, 4.0)
}

fn tab_pill_sized(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    selected: &mut usize,
    font_size: f32,
    pad_x: f32,
    pad_y: f32,
) -> bool {
    if labels.is_empty() {
        return false;
    }
    *selected = (*selected).min(labels.len() - 1);

    let pal = design_palette();
    let surface = token_color(pal.surface_secondary);
    let pill_col = accent_color();
    let text_active = crate::ui::theme::on_accent();
    let text_muted_col = text_secondary();
    let track_pad = 3.0_f32;

    let font_id = FontId::new(font_size, semibold_family());
    let id = ui.make_persistent_id(id_salt);
    let reduce_motion = motion::reduced(ui.ctx());

    let mut item_widths = SmallVec::<[f32; 8]>::with_capacity(labels.len());
    let mut max_text_h = 0.0_f32;
    let mut total_inner_w = 0.0_f32;

    for &label in labels {
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font_id.clone(), text_muted_col);
        let w = (galley.size().x + pad_x * 2.0).ceil();
        max_text_h = max_text_h.max(galley.size().y);
        item_widths.push(w);
        total_inner_w += w;
    }

    let avail = ui.available_width().max(80.0);
    let needed = total_inner_w + track_pad * 2.0;
    if needed > avail {
        let scale_x = (avail - track_pad * 2.0) / total_inner_w.max(1.0);
        total_inner_w = 0.0;
        for w in &mut item_widths {
            *w = (*w * scale_x).max(24.0);
            total_inner_w += *w;
        }
    }

    let item_h = (max_text_h + pad_y * 2.0).ceil().max(22.0);
    let track_size = vec2(total_inner_w + track_pad * 2.0, item_h + track_pad * 2.0);
    let (track_rect, _) = ui.allocate_exact_size(track_size, Sense::hover());
    let pill_radius = CornerRadius::same((track_size.y * 0.5).round().min(255.0) as u8);

    ui.painter().rect_filled(track_rect, pill_radius, surface);

    let mut cursor_x = track_rect.left() + track_pad;
    let mut tab_rects = SmallVec::<[Rect; 8]>::with_capacity(labels.len());
    let mut changed = false;

    for (i, &w) in item_widths.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(cursor_x, track_rect.top() + track_pad),
            vec2(w, item_h),
        );
        cursor_x += w;
        tab_rects.push(r);

        let resp = ui.interact(r, id.with(i), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        let (on, label) = (*selected == i, labels[i]);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    }

    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<TabPillState>(id).unwrap_or_default());
    let target_rect = tab_rects[*selected];
    let target_a = target_rect.left() - track_rect.left();
    let target_b = target_rect.right() - track_rect.left();

    if !state.initialized {
        state.edge_a.target = target_a;
        state.edge_b.target = target_b;
        state.edge_a.snap();
        state.edge_b.snap();
        state.last_selected = *selected;
        state.initialized = true;
    } else if state.last_selected != *selected {
        let moving_right = *selected > state.last_selected;
        state.last_selected = *selected;
        state.edge_a.target = target_a;
        state.edge_b.target = target_b;
        if moving_right {
            state.edge_b.tune(620.0, 40.0, reduce_motion);
            state.edge_a.tune(170.0, 19.0, reduce_motion);
        } else {
            state.edge_a.tune(620.0, 40.0, reduce_motion);
            state.edge_b.tune(170.0, 19.0, reduce_motion);
        }
    } else {
        state.edge_a.target = target_a;
        state.edge_b.target = target_b;
    }

    if !state.edge_a.is_settled() || !state.edge_b.is_settled() {
        if reduce_motion {
            state.edge_a.snap();
            state.edge_b.snap();
        } else {
            let dt = ui.input(|i| i.unstable_dt).min(1.0 / 30.0);
            let sub_dt = dt * 0.25;
            for _ in 0..4 {
                state.edge_a.step(sub_dt);
                state.edge_b.step(sub_dt);
            }
            if state.edge_a.is_settled() && state.edge_b.is_settled() {
                state.edge_a.snap();
                state.edge_b.snap();
            } else {
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            }
        }
    }

    let pill_left = track_rect.left() + state.edge_a.x;
    let pill_right = (track_rect.left() + state.edge_b.x).max(pill_left + 8.0);
    let pill_rect = Rect::from_min_max(
        pos2(pill_left, track_rect.top() + track_pad),
        pos2(pill_right, track_rect.bottom() - track_pad),
    );
    let inner_radius = CornerRadius::same((item_h * 0.5).round().min(255.0) as u8);
    ui.painter().rect_filled(pill_rect, inner_radius, pill_col);

    for (i, (&label, &r)) in labels.iter().zip(tab_rects.iter()).enumerate() {
        let color = if i == *selected {
            text_active
        } else {
            text_muted_col
        };
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font_id.clone(),
            color,
        );
    }

    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    changed
}

// ----------------------------------------------------------------------------
// 2. Morphing Dock + Shared Spring Tooltip (`db-morph-tooltip.mp4`)
// ----------------------------------------------------------------------------

#[derive(Clone)]
struct MorphDockState {
    left: Spring1D,
    right: Spring1D,
    rect: Rect,
    opacity: f32,
}

pub struct DockHover {
    pub rect: Rect,
}

pub fn paint_morph_dock(
    ui: &Ui,
    dock: Rect,
    background: egui::layers::ShapeIdx,
    highlight: egui::layers::ShapeIdx,
    hovered: Option<DockHover>,
) {
    let ctx = ui.ctx();
    let id = ui.scope_id().with("markup_dock");
    let reduce = motion::reduced(ctx);
    let dt = ctx.input(|i| i.stable_dt.min(1.0 / 30.0));
    // The dock follows the bar it sits on: light on a light bar, near-black otherwise.
    let (shell, mark_fill) = if crate::ui::theme::toolbar_is_light() {
        (crate::ui::theme::seg_track(), Color32::from_black_alpha(18))
    } else {
        (crate::ui::theme::NEAR_BLACK, Color32::from_gray(63))
    };
    let glass = crate::ui::floating::on();
    let shell = if glass {
        crate::ui::floating::shape(ui, dock)
    } else {
        Shape::rect_filled(dock, 18, shell)
    };
    ui.painter().set(background, shell);

    let mut st = ctx.data_mut(|d| d.get_temp::<MorphDockState>(id));
    if let Some(hover) = hovered.as_ref() {
        let state = st.get_or_insert_with(|| MorphDockState {
            left: Spring1D::new(hover.rect.left(), 640.0, 38.0),
            right: Spring1D::new(hover.rect.right(), 150.0, 16.0),
            rect: hover.rect,
            opacity: 0.0,
        });
        let going_right = hover.rect.center().x >= state.rect.center().x;
        if hover.rect != state.rect {
            (state.left.k, state.left.c, state.right.k, state.right.c) = if going_right {
                (150.0, 16.0, 640.0, 38.0)
            } else {
                (640.0, 38.0, 150.0, 16.0)
            };
        }
        state.left.target = hover.rect.left();
        state.right.target = hover.rect.right();
        state.rect = hover.rect;
    }
    let Some(mut st) = st else { return };
    let goal = u8::from(hovered.is_some()) as f32;
    st.opacity += (goal - st.opacity) * (1.0 - (-20.0 * dt).exp());
    if reduce || (goal - st.opacity).abs() < 0.01 {
        st.opacity = goal;
    }
    if st.opacity == 0.0 {
        ctx.data_mut(|d| d.remove::<MorphDockState>(id));
        return;
    }
    let mut moving = st.opacity != goal;
    for spring in [&mut st.left, &mut st.right] {
        if reduce {
            spring.snap();
        } else {
            for _ in 0..4 {
                spring.step(dt * 0.25);
            }
            moving |= !spring.is_settled();
        }
    }

    let mark = Rect::from_min_max(
        pos2(st.left.x.min(st.right.x - 8.0), st.rect.top()),
        pos2(st.right.x, st.rect.bottom()),
    );
    ui.painter().set(
        highlight,
        Shape::rect_filled(
            mark.intersect(dock),
            12,
            mark_fill.gamma_multiply(st.opacity),
        ),
    );
    if moving {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

// ----------------------------------------------------------------------------
// 3. Morphing Action Banner -> Status Pill (`db-cookie-bite.mp4`)
// ----------------------------------------------------------------------------

// ----------------------------------------------------------------------------
// 6. Kokonut UI `ai-voice` — New Look for NoteTypeSys Lecture Recording
// ----------------------------------------------------------------------------

#[derive(Clone)]
struct LectureVoiceUiState {
    bars: [f32; 40],
}

impl Default for LectureVoiceUiState {
    fn default() -> Self {
        Self { bars: [0.10; 40] }
    }
}

#[derive(Default)]
pub struct LectureVoiceActions {
    pub toggle_record: bool,
    pub toggle_play: bool,
    pub seek_ms: Option<u64>,
    pub cycle_speed: bool,
    pub add_bookmark: bool,
    pub stop_playback: bool,
}

pub fn voice_bar_id() -> Id {
    Id::unique("notesys_ai_voice_lecture_bar")
}

/// Kokonut UI `ai-voice` visual redesign for NoteTypeSys Lecture Recording.
/// Anchored cleanly at bottom-center (never overlaps OCG Layers or sidebars) and
/// throttled to ~24 Hz (42 ms) during active capture to keep CPU well under 1%.
pub fn show_lecture_voice_bar(
    ctx: &egui::Context,
    is_recording: bool,
    recording_ms: u64,
    live_rms: f32,
    playing_peaks: Option<(&[f32], u64, u64, bool, f32)>,
) -> LectureVoiceActions {
    let mut acts = LectureVoiceActions::default();
    if !is_recording && playing_peaks.is_none() {
        return acts;
    }

    let id = voice_bar_id();
    let mut vst = ctx.data_mut(|d| d.get_temp::<LectureVoiceUiState>(id).unwrap_or_default());
    let dark = is_dark();
    let fg = if dark {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x18, 0x18, 0x1B)
    };
    let muted = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 145)
    } else {
        Color32::from_rgba_unmultiplied(24, 24, 27, 145)
    };
    let bar_active = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 200)
    } else {
        Color32::from_rgba_unmultiplied(24, 24, 27, 200)
    };
    let bar_idle = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    } else {
        Color32::from_rgba_unmultiplied(24, 24, 27, 36)
    };
    let now = ctx.input(|i| i.time) as f32;
    let dt = ctx.input(|i| i.unstable_dt).min(0.05);

    if is_recording || playing_peaks.is_some_and(|(_, _, _, playing, _)| playing) {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::VoiceWaveform);
    }

    egui::Area::new(id)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -14.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::new()
                .fill(if dark {
                    token_color(design_palette().surface_primary)
                } else {
                    Color32::WHITE
                })
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::symmetric(12, 8))
                .stroke(Stroke::new(1.0_f32, border_subtle()))
                .show_or_glass(ui, crate::ui::surfaces::Elevation::Popover, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;

                        if is_recording {
                            let (btn_r, resp) =
                                ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                            if resp.clicked() {
                                acts.toggle_record = true;
                            }
                            let p = ui.painter();
                            p.rect_filled(
                                btn_r,
                                CornerRadius::same(12),
                                ACCENT_DANGER.gamma_multiply(0.16),
                            );
                            let angle = if motion::reduced(ctx) { 0.0 } else { now * 2.1 };
                            let half = 8.5_f32;
                            let c = btn_r.center();
                            let (s, co) = angle.sin_cos();
                            let rot = |dx: f32, dy: f32| {
                                pos2(c.x + dx * co - dy * s, c.y + dx * s + dy * co)
                            };
                            let poly = vec![
                                rot(-half, -half),
                                rot(half, -half),
                                rot(half, half),
                                rot(-half, half),
                            ];
                            p.add(Shape::convex_polygon(poly, ACCENT_DANGER, Stroke::NONE));

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let secs = recording_ms / 1000;
                                ui.label(
                                    RichText::new(format!("{:02}:{:02}", secs / 60, secs % 60))
                                        .size(14.0)
                                        .family(mono_family())
                                        .strong()
                                        .color(fg),
                                );
                                ui.label(
                                    RichText::new(crate::i18n::say(
                                        "Listening · Lecture synced to ink",
                                    ))
                                    .size(11.0)
                                    .color(muted),
                                );
                            });

                            let (viz_r, _) =
                                ui.allocate_exact_size(vec2(196.0, 30.0), Sense::hover());
                            let step = viz_r.width() / vst.bars.len() as f32;
                            let rms_boost = (live_rms * 3.2).clamp(0.10, 1.0);
                            for (i, bar) in vst.bars.iter_mut().enumerate() {
                                let phase = now * 6.2 + i as f32 * 0.42;
                                let center_bias = 1.0 - ((i as f32 / 39.0) - 0.5).abs() * 1.35;
                                let wave = 0.25 + 0.75 * (phase.sin() * 0.5 + 0.5);
                                let target = (0.12 + rms_boost * wave * center_bias.max(0.28))
                                    .clamp(0.12, 1.0);
                                *bar += (target - *bar) * (1.0 - (-15.0 * dt).exp());
                                let h = (*bar * viz_r.height()).max(3.0);
                                let x = viz_r.left() + i as f32 * step + step * 0.3;
                                let br =
                                    Rect::from_center_size(pos2(x, viz_r.center().y), vec2(2.2, h));
                                ui.painter()
                                    .rect_filled(br, CornerRadius::same(1), bar_active);
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(crate::i18n::say("Stop & Save"))
                                            .size(12.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_DANGER)
                                    .corner_radius(12),
                                )
                                .clicked()
                            {
                                acts.toggle_record = true;
                            }
                        } else if let Some((peaks, pos_ms, dur_ms, playing, speed)) = playing_peaks
                        {
                            if dark_icon_button(
                                ui,
                                if playing {
                                    IconKind::Pause
                                } else {
                                    IconKind::Play
                                },
                                playing,
                                if playing {
                                    crate::i18n::say("Pause lecture")
                                } else {
                                    crate::i18n::say("Play lecture")
                                },
                                34.0,
                            )
                            .clicked()
                            {
                                acts.toggle_play = true;
                            }
                            let (wave_r, wave_resp) =
                                ui.allocate_exact_size(vec2(210.0, 28.0), Sense::click_and_drag());
                            let frac = (pos_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0);
                            let wp = ui.painter();
                            let count = peaks.len().max(1);
                            let bw = wave_r.width() / count as f32;
                            for (i, &pk) in peaks.iter().enumerate() {
                                let x = wave_r.left() + (i as f32 + 0.5) * bw;
                                let h = (pk * (wave_r.height() - 4.0)).max(3.0);
                                let played = (i as f32 / count as f32) <= frac;
                                let col = if played { accent_color() } else { bar_idle };
                                wp.rect_filled(
                                    Rect::from_center_size(
                                        pos2(x, wave_r.center().y),
                                        vec2((bw * 0.55).clamp(1.8, 3.0), h),
                                    ),
                                    CornerRadius::same(1),
                                    col,
                                );
                            }
                            let px = wave_r.left() + frac * wave_r.width();
                            wp.line_segment(
                                [
                                    pos2(px, wave_r.top() + 2.0),
                                    pos2(px, wave_r.bottom() - 2.0),
                                ],
                                Stroke::new(2.0_f32, fg),
                            );
                            if (wave_resp.clicked() || wave_resp.dragged())
                                && let Some(pt) = wave_resp.interact_pointer_pos()
                            {
                                let t = ((pt.x - wave_r.left()) / wave_r.width().max(1.0))
                                    .clamp(0.0, 1.0);
                                acts.seek_ms = Some((t * dur_ms.max(1) as f32) as u64);
                            }
                            let s_pos = pos_ms / 1000;
                            let s_dur = dur_ms / 1000;
                            ui.label(
                                RichText::new(format!(
                                    "{:02}:{:02} / {:02}:{:02}",
                                    s_pos / 60,
                                    s_pos % 60,
                                    s_dur / 60,
                                    s_dur % 60
                                ))
                                .size(11.5)
                                .family(mono_family())
                                .color(muted),
                            );
                            if ui
                                .small_button(format!("{speed:.2}×"))
                                .tip("Cycle playback speed")
                                .clicked()
                            {
                                acts.cycle_speed = true;
                            }
                            if ui
                                .small_button(crate::i18n::say("+ Mark"))
                                .tip("Drop lecture timestamp bookmark")
                                .clicked()
                            {
                                acts.add_bookmark = true;
                            }
                            if dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Close lecture player"),
                                26.0,
                            )
                            .clicked()
                            {
                                acts.stop_playback = true;
                            }
                        }
                    });
                });
        });

    ctx.data_mut(|d| d.insert_temp(id, vst));
    acts
}

// ----------------------------------------------------------------------------
// 7. Kokonut UI Split-Flap Boarding Pass (`boarding-pass`)
// ----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BpStatus {
    OnTime,
    Boarding,
}

impl BpStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnTime => crate::i18n::say("On time"),
            Self::Boarding => crate::i18n::say("Boarding"),
        }
    }

    pub fn colors(self, dark: bool) -> (Color32, Color32) {
        let pal = design_palette();
        let base = match self {
            Self::OnTime => token_color(pal.success),
            Self::Boarding => token_color(pal.accent),
        };
        let bg = base.gamma_multiply(if dark { 0.16 } else { 0.12 });
        (bg, base)
    }
}

#[derive(Clone, Default)]
pub struct FlapTracker {
    entries: FxHashMap<String, (String, String, f64)>,
}

#[inline]
fn ease_out_kokonut(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv
}

impl FlapTracker {
    pub fn paint_flap(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        key: &str,
        value: &str,
        pos: Pos2,
        font: &FontId,
        color: Color32,
    ) -> f32 {
        let now = ctx.input(|i| i.time);
        let reduce = motion::reduced(ctx);
        let entry = self
            .entries
            .entry(key.to_owned())
            .or_insert_with(|| (value.to_owned(), value.to_owned(), -10.0));
        if entry.1 != value {
            entry.0 = std::mem::replace(&mut entry.1, value.to_owned());
            entry.2 = now;
        }
        let prev_chars: SmallVec<[char; 16]> = entry.0.chars().collect();
        let curr_chars: SmallVec<[char; 16]> = entry.1.chars().collect();
        let line_h = font.size * 1.25;
        let mut x = pos.x;
        let mut changed_idx = 0usize;
        let mut animating = false;

        for (i, &ch) in curr_chars.iter().enumerate() {
            let old_ch = prev_chars.get(i).copied();
            let moved = !reduce && old_ch.is_some() && old_ch != Some(ch);
            let order = if moved {
                let o = changed_idx;
                changed_idx += 1;
                o
            } else {
                0
            };
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let cw = painter
                .layout_no_wrap(s.to_owned(), font.clone(), color)
                .size()
                .x;
            let slot = Rect::from_min_size(pos2(x, pos.y), vec2(cw + 1.0, line_h));
            let clipped = painter.with_clip_rect(slot);
            let elapsed = (now - entry.2) as f32 - order as f32 * 0.06;

            if moved && elapsed < 0.32 {
                animating = true;
                let t = ease_out_kokonut(elapsed / 0.32);
                let in_col = color.gamma_multiply(t.clamp(0.0, 1.0));
                clipped.text(
                    pos2(x, pos.y + (t - 1.0) * line_h),
                    Align2::LEFT_TOP,
                    s,
                    font.clone(),
                    in_col,
                );
                if let Some(oc) = old_ch {
                    let mut obuf = [0u8; 4];
                    let os = oc.encode_utf8(&mut obuf);
                    let out_col = color.gamma_multiply((1.0 - t).clamp(0.0, 1.0));
                    clipped.text(
                        pos2(x, pos.y + t * line_h),
                        Align2::LEFT_TOP,
                        os,
                        font.clone(),
                        out_col,
                    );
                }
            } else {
                clipped.text(pos2(x, pos.y), Align2::LEFT_TOP, s, font.clone(), color);
            }
            x += cw;
        }
        if animating {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
        x - pos.x
    }
}

pub fn paint_kokonut_barcode(painter: &egui::Painter, rect: Rect, seed: &str, color: Color32) {
    let mut n: u64 = 7;
    for b in seed.bytes() {
        n = (n.wrapping_mul(31).wrapping_add(u64::from(b))) % 2_147_483_647;
    }
    let scale_x = rect.width() / 200.0;
    let mut x = 0.0_f32;
    while x < 200.0 {
        n = (n.wrapping_mul(16_807)) % 2_147_483_647;
        let w = (1 + (n % 3)) as f32;
        n = (n.wrapping_mul(16_807)) % 2_147_483_647;
        let gap = (1 + (n % 3)) as f32;
        let bar = Rect::from_min_max(
            pos2(rect.left() + x * scale_x, rect.top()),
            pos2(
                (rect.left() + (x + w) * scale_x).min(rect.right()),
                rect.bottom(),
            ),
        );
        painter.rect_filled(bar, 0.0, color);
        x += w + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_tab_pill_converges_and_sleeps() {
        let mut lead = Spring1D::new(0.0, 620.0, 40.0);
        let mut trail = Spring1D::new(0.0, 170.0, 19.0);
        lead.target = 120.0;
        trail.target = 120.0;
        for _ in 0..120 {
            for _ in 0..4 {
                lead.step(1.0 / 240.0);
                trail.step(1.0 / 240.0);
            }
        }
        assert!(lead.is_settled());
        assert!(trail.is_settled());
    }
}
