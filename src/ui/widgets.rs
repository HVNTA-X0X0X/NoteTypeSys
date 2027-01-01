//! Apple-style controls: iOS switch, segmented control with a springing selection pill, and
//! bouncy (underdamped spring) text entrances.

use crate::ui::spoken::Tip as _;
use egui::{Color32, FontId, Pos2, Rect, Response, RichText, Sense, Ui, Vec2};

use super::motion;
use super::theme::*;

/// Apple animated toggle switch with label (powered by `glass_controls`).
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        let resp = super::glass_controls::liquid_switch(ui, on);
        ui.add_space(6.0);
        let wrap = if label.len() > 28 {
            egui::TextWrapMode::Wrap
        } else {
            egui::TextWrapMode::Extend
        };
        ui.add(
            egui::Label::new(RichText::new(label).size(FONT_ROW).color(text_primary()))
                .wrap_mode(wrap)
                .selectable(false),
        );
        resp
    })
    .inner
}

/// Borderless Apple segmented control with spring-gliding neutral pill and crisp readable contrast.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    super::nsm::button_group(ui, "segmented", value, items)
}

/// Underdamped spring step response (0 -> 1, overshooting): Apple-style bounce.
/// `response` ~ seconds to first reach the target, `zeta` < 1 bounces.
pub fn spring_curve(t: f32, response: f32, zeta: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let w = std::f32::consts::TAU / response.max(0.05);
    let wd = w * (1.0 - zeta * zeta).sqrt();
    1.0 - (-zeta * w * t).exp() * ((wd * t).cos() + zeta * w / wd * (wd * t).sin())
}

/// Clean static display/heading label (no distracting word-by-word bounce).
pub fn bouncy_label(
    ui: &mut Ui,
    _id_src: &str,
    text: &str,
    size: f32,
    color: Color32,
    family: egui::FontFamily,
) -> Response {
    let font = FontId::new(size, family);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: tracking_for(size),
            ..Default::default()
        },
    );
    ui.label(job)
}

/// Bare Apple animated Liquid Glass switch (no label) for grouped-list rows.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    super::glass_controls::liquid_switch(ui, on)
}

/// Inset-grouped list section: compact header, rounded GoodNotes card, hairline-separated rows, optional footnote.
pub fn group(ui: &mut Ui, header: &str, footer: &str, rows: impl FnOnce(&mut Ui)) {
    let shown = crate::i18n::say(header);
    if header.is_empty() {
        ui.add_space(4.0);
    }
    if !header.is_empty() {
        ui.add_space(16.0);
        inset_text(
            ui,
            RichText::new(shown)
                .size(FONT_ROW)
                .family(semibold_family())
                .color(text_secondary()),
        );
        ui.add_space(6.0);
    }
    super::settings::begin_group(header, footer);
    // On a sheet the fill alone tells the group apart, as on a Mac.
    let grp_stroke = if is_floating() {
        Color32::TRANSPARENT
    } else if is_dark() {
        Color32::from_white_alpha(15)
    } else {
        border_subtle().gamma_multiply(0.85)
    };
    egui::Frame::new()
        .fill(card_fill())
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(16, 0))
        .stroke(egui::Stroke::new(1.0_f32, grp_stroke))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            super::dir::mirror(ui);
            ui.spacing_mut().item_spacing.y = 0.0;
            rows(ui);
        });
    super::settings::end_group();
    if !footer.is_empty() {
        ui.add_space(6.0);
        inset_text(
            ui,
            RichText::new(crate::i18n::say(footer))
                .size(FONT_SUBTITLE)
                .color(text_muted()),
        );
    }
}

/// Text above or below a group, in line with the labels in it.
fn inset_text(ui: &mut Ui, text: RichText) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 0))
        .show(ui, |ui| {
            super::dir::mirror(ui);
            ui.label(text)
        });
}

/// What a row has to say on its right side.
pub fn value(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).size(FONT_ROW).color(text_secondary());
    ui.add(egui::Label::new(text).truncate());
}

/// A row with a second line that explains it, and a size next to its name.
pub fn detail_row<R>(
    ui: &mut Ui,
    first: bool,
    label: &str,
    size: &str,
    about: &str,
    right: impl FnOnce(&mut Ui) -> R,
) -> R {
    const PAD: f32 = 10.0;
    const RIGHT: f32 = 190.0;
    let full = ui.available_width();
    let about = ui.painter().layout(
        about.to_owned(),
        FontId::proportional(FONT_SUBTITLE),
        text_secondary(),
        (full - RIGHT).max(120.0),
    );
    let name = FontId::proportional(FONT_ROW);
    let name = ui
        .painter()
        .layout_no_wrap(label.to_owned(), name, text_primary());
    let tall = PAD * 2.0 + name.size().y + 2.0 + about.size().y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(full, tall), Sense::hover());
    if !first {
        let line = egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6));
        ui.painter().hline(rect.x_range(), rect.top(), line);
    }
    super::settings::found_row(ui, label, rect);
    let at = rect.min + Vec2::new(0.0, PAD);
    let below = at + Vec2::new(0.0, name.size().y + 2.0);
    let beside = at + Vec2::new(name.size().x + 8.0, name.size().y * 0.5);
    let row = super::dir::row(rect);
    row.galley(ui.painter(), at, name, text_primary());
    row.galley(ui.painter(), below, about, text_secondary());
    let font = FontId::proportional(FONT_SUBTITLE);
    let left = egui::Align2::LEFT_CENTER;
    row.text(ui.painter(), beside, left, size, font, text_muted());
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut side = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(label)
            .max_rect(rect)
            .layout(layout),
    );
    right(&mut side)
}

/// Standard NoteTypeSys content card.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_selected(ui, false, add);
}

/// Selectable NoteTypeSys card: highlights border and fill when `selected` is true.
pub fn card_selected(ui: &mut Ui, selected: bool, add: impl FnOnce(&mut Ui)) {
    let resp = egui::Frame::new()
        .fill(if selected {
            sidebar_active()
        } else {
            card_fill()
        })
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .stroke(egui::Stroke::new(
            1.0_f32,
            if selected {
                accent_color()
            } else {
                border_subtle()
            },
        ))
        .show(ui, add);
    if selected {
        ui.painter().rect_stroke(
            resp.response.rect.expand(1.0),
            13.0,
            egui::Stroke::new(2.0_f32, accent_color().gamma_multiply(0.22)),
            egui::StrokeKind::Outside,
        );
    }
}

/// One list row: label on the left, `right` content on the right; hairline above unless first.
pub fn row<R>(ui: &mut Ui, first: bool, label: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
    row_icon(ui, first, None, label, right)
}

/// List row with optional leading icon, consistent `FONT_ROW` typography and `ROW_HEIGHT`.
pub fn row_icon<R>(
    ui: &mut Ui,
    first: bool,
    icon: Option<super::icons::IconKind>,
    label: &str,
    right: impl FnOnce(&mut Ui) -> R,
) -> R {
    if !first {
        let y = ui.cursor().top();
        let x0 = ui.min_rect().left() + if icon.is_some() { 30.0 } else { 0.0 };
        ui.painter().hline(
            line_from(ui, x0),
            y,
            egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
        );
    }
    let h = ROW_HEIGHT * surface_density();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    super::settings::found_row(ui, label, rect);
    let label = crate::i18n::say(label);
    super::spoken::row(rect, label);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if let Some(ic) = icon {
        let (ir, _) = child.allocate_exact_size(Vec2::splat(ICON_SIZE), Sense::hover());
        super::icons::paint_icon(child.painter(), ir, ic, text_secondary());
        child.add_space(6.0);
    }
    child.label(RichText::new(label).size(FONT_ROW).color(text_primary()));
    child.add_space(8.0);
    child
        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.push_id(label, right).inner
        })
        .inner
}

/// The line between two rows, from `x` to where the rows end.
fn line_from(ui: &Ui, x: f32) -> egui::Rangef {
    let line = Rect::from_x_y_ranges(x..=ui.max_rect().right(), 0.0..=0.0);
    if ui.is_mirrored() {
        super::dir::row(ui.max_rect()).rect(line).x_range()
    } else {
        line.x_range()
    }
}

/// Where the next row comes to lie.
fn next_row(ui: &Ui) -> Rect {
    Rect::from_min_size(
        Pos2::new(ui.available_rect_before_wrap().left(), ui.cursor().top()),
        Vec2::new(ui.available_width(), ROW_HEIGHT * surface_density()),
    )
}

/// Navigation row (label, value, chevron) -> clicked.
pub fn nav_row(ui: &mut Ui, first: bool, label: &str, value: &str) -> bool {
    nav_row_icon(ui, first, None, label, value)
}

/// Navigation row with optional leading icon, consistent `FONT_ROW` typography and hover tween.
pub fn nav_row_icon(
    ui: &mut Ui,
    first: bool,
    icon: Option<super::icons::IconKind>,
    label: &str,
    value: &str,
) -> bool {
    let hit = next_row(ui);
    row_icon(ui, first, icon, label, |ui| {
        let (cr, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        super::svg_icons::paint(ui.painter(), cr, super::dir::onward(), text_muted());
        if !value.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(value).size(FONT_ROW).color(text_muted()));
        }
    });
    let resp = ui.interact(hit, ui.scope_id().with(("navhit", label)), Sense::click());
    let hov = motion::tween(
        ui.ctx(),
        resp.id.with("nhov"),
        (resp.hovered() && !motion::touch(ui.ctx())) as u8 as f32,
        0.12,
        motion::EASE,
    );
    if hov > 0.01 {
        ui.painter().rect_filled(
            hit.shrink2(Vec2::new(-6.0, 2.0)),
            8.0,
            toolbar_hover().gamma_multiply(hov),
        );
    }
    resp.clicked()
}

/// Checkmark row (single-choice lists like Sensitivity: Low / Medium / High).
pub fn check_row(ui: &mut Ui, first: bool, label: &str, checked: bool) -> bool {
    check_row_value(ui, first, label, "", checked)
}

/// A [`check_row`] that says more on its right side.
pub fn check_row_value(ui: &mut Ui, first: bool, label: &str, about: &str, checked: bool) -> bool {
    let hit = next_row(ui);
    row(ui, first, label, |ui| {
        if checked {
            let (cr, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            super::svg_icons::paint(ui.painter(), cr, "check", accent_color());
        }
        if !about.is_empty() {
            value(ui, about);
        }
    });
    let resp = ui.interact(hit, ui.scope_id().with(("chk", label)), Sense::click());
    let hov = motion::tween(
        ui.ctx(),
        resp.id.with("chov"),
        (resp.hovered() && !motion::touch(ui.ctx())) as u8 as f32,
        0.12,
        motion::EASE,
    );
    if hov > 0.01 {
        ui.painter().rect_filled(
            hit.shrink2(Vec2::new(-6.0, 2.0)),
            8.0,
            toolbar_hover().gamma_multiply(hov),
        );
    }
    resp.clicked()
}

/// Trailing mark of a [`menu_item`].
#[derive(Clone, Copy, PartialEq)]
pub enum Trail {
    None,
    Chevron,
    Check(bool),
}

/// One popover row: optional leading icon, a title with an optional grey subtitle, and a
/// trailing check or chevron. Rows share a group card and are separated by hairlines.
pub fn menu_item(
    ui: &mut Ui,
    first: bool,
    icon: Option<super::icons::IconKind>,
    title: &str,
    subtitle: Option<&str>,
    trail: Trail,
) -> Response {
    let title = crate::i18n::say(title);
    const LEAD: f32 = 30.0;
    if !first {
        let y = ui.cursor().top();
        let x0 = ui.min_rect().left() + if icon.is_some() { LEAD } else { 0.0 };
        ui.painter().hline(
            line_from(ui, x0),
            y,
            egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
        );
    }
    let h = (if subtitle.is_some() {
        46.0
    } else {
        MENU_ROW_HEIGHT
    }) * surface_density();
    let words =
        text_width(ui, title, FontId::proportional(FONT_ROW)).max(subtitle.map_or(0.0, |s| {
            text_width(ui, s, FontId::proportional(FONT_SUBTITLE))
        }));
    let lead = if icon.is_some() { LEAD } else { 0.0 };
    let end = if trail == Trail::None { 8.0 } else { 24.0 };
    let wide = menu_row_width(ui, (2.0 + lead + words + end + 4.0).min(320.0));
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(wide.min(ui.available_width()), h), Sense::click());
    let hov = motion::tween(
        ui.ctx(),
        resp.id.with("menu_hover"),
        (resp.hovered() && !motion::touch(ui.ctx())) as u8 as f32,
        0.12,
        motion::EASE,
    );
    let prs = motion::press_scale(ui.ctx(), resp.id, resp.is_pointer_button_down_on(), false);
    if hov > 0.01 {
        ui.painter()
            .rect_filled(rect, 8.0, toolbar_hover().gamma_multiply(hov));
    }
    let row = super::dir::row(rect);
    let mut x = rect.left() + 2.0;
    if let Some(ic) = icon {
        let r = Rect::from_center_size(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Vec2::splat(ICON_SIZE * prs),
        );
        super::icons::paint_icon(ui.painter(), row.rect(r), ic, text_primary());
        x += LEAD;
    }
    let trail_space = if matches!(trail, Trail::None) {
        8.0
    } else {
        24.0
    };
    let max_w = (rect.right() - trail_space - x).max(20.0);
    let title_font = egui::FontId::proportional(FONT_ROW);
    let shown = fit_text(ui, title, &title_font, max_w);
    match subtitle {
        Some(sub) => {
            let sub_font = egui::FontId::proportional(FONT_SUBTITLE);
            let sub_shown = fit_text(ui, sub, &sub_font, max_w);
            row.text(
                ui.painter(),
                Pos2::new(x, rect.center().y - 8.0),
                egui::Align2::LEFT_CENTER,
                shown,
                title_font,
                text_primary(),
            );
            row.text(
                ui.painter(),
                Pos2::new(x, rect.center().y + 9.0),
                egui::Align2::LEFT_CENTER,
                sub_shown,
                sub_font,
                text_muted(),
            );
        }
        None => {
            row.text(
                ui.painter(),
                Pos2::new(x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                shown,
                title_font,
                text_primary(),
            );
        }
    }
    let tr = Rect::from_center_size(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Vec2::splat(15.0),
    );
    let tr = row.rect(tr);
    match trail {
        Trail::Chevron => {
            super::icons::paint_icon(ui.painter(), tr, super::dir::onward_icon(), text_muted())
        }
        Trail::Check(true) => super::icons::paint_icon(
            ui.painter(),
            tr,
            super::icons::IconKind::Check,
            accent_ink(),
        ),
        _ => {}
    }
    resp
}

/// `text` cut to fit `max_w` with an ellipsis (never mid-glyph, never silently clipped).
pub fn fit_text(ui: &Ui, text: &str, font: &egui::FontId, max_w: f32) -> String {
    let width = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid]
            .iter()
            .collect::<String>()
            .trim_end()
            .to_string()
            + "\u{2026}";
        if width(&cand) <= max_w {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    chars[..lo]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
        + "\u{2026}"
}

/// Uppercase text layout job applying 5%..12% optical tracking.
pub fn all_caps_job(
    text: &str,
    size: f32,
    tracking_ratio: f32,
    color: Color32,
    semibold: bool,
) -> egui::text::LayoutJob {
    let clamped = tracking_ratio.clamp(
        notesys_design_system::tokens::typography::TRACKING_CAPS_MIN,
        notesys_design_system::tokens::typography::TRACKING_CAPS_MAX,
    );
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0_f32,
        egui::TextFormat {
            font_id: FontId::new(
                size,
                if semibold {
                    semibold_family()
                } else {
                    egui::FontFamily::Proportional
                },
            ),
            color,
            extra_letter_spacing: caps_tracking_for(size, clamped),
            ..Default::default()
        },
    );
    job
}

/// Compact uppercase section/eyebrow label with optical all-caps tracking (5%..12%).
pub fn all_caps_label(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let job = all_caps_job(
        text,
        size,
        notesys_design_system::tokens::typography::TRACKING_CAPS_DEFAULT,
        color,
        true,
    );
    ui.add(egui::Label::new(job).selectable(false))
}

/// Small tracked uppercase section label above a group.
pub fn section_label(ui: &mut Ui, text: &str) {
    let text = crate::i18n::say(text);
    ui.add_space(10.0);
    all_caps_label(ui, text, FONT_SUBTITLE, text_secondary());
    ui.add_space(4.0);
}

/// Result of a modal [`sheet`].
#[derive(Default, Clone, Copy)]
pub struct SheetOut {
    pub cancel: bool,
    pub done: bool,
}

/// An iPad-style modal sheet: dimmed scrim, a rounded surface and a `Cancel | title | Done`
/// header. Clicking the scrim cancels.
pub fn sheet(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    done_label: &str,
    width: f32,
    max_h: f32,
    add: impl FnOnce(&mut Ui),
) -> SheetOut {
    let title = crate::i18n::say(title);
    let done_label = crate::i18n::say(done_label);
    let mut out = SheetOut::default();
    let screen = ctx.content_rect();
    let width = width.min(screen.width() - 32.0);
    let max_h = max_h.min(screen.height() - 32.0);
    let modal = super::surfaces::nsm_modal_raw(ctx, egui::Id::unique(id), 80, 32, |ui| {
        super::surfaces::frame(
            ui,
            16,
            super::surfaces::Elevation::Sheet,
            egui::Margin::symmetric(20, 16),
            |ui| {
                ui.set_width(width - 40.0);
                super::dir::mirror(ui);
                // An Area offers only 400pt of height by default, which clipped tall sheets.
                ui.set_max_height(max_h - 16.0);
                ui.horizontal(|ui| {
                    ui.set_height(32.0);
                    let header = ui.max_rect();
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(crate::i18n::say("Cancel"))
                                    .size(FONT_ROW)
                                    .color(accent_ink()),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        out.cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !done_label.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(done_label)
                                            .size(FONT_ROW)
                                            .color(accent_ink())
                                            .strong(),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                        {
                            out.done = true;
                        }
                        ui.painter().text(
                            header.center(),
                            egui::Align2::CENTER_CENTER,
                            title,
                            FontId::new(FONT_SHEET_TITLE, semibold_family()),
                            text_primary(),
                        );
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(max_h - 68.0)
                    .auto_shrink([false, true])
                    .show(ui, add);
            },
        );
    });
    if modal.should_close() && !egui::Popup::is_any_open(ctx) && !ctx.egui_wants_keyboard_input() {
        out.cancel = true;
    }
    out
}

/// Settings-format modal sheet matching `settings::show_settings_sheet`:
/// centered title, accent `Done` action on the top-right, rounded `mica::frame(24)`,
/// scrollable inset-grouped body, zero OS/blue titlebar.
pub fn settings_sheet(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    done_label: &str,
    width: f32,
    max_h: f32,
    add: impl FnOnce(&mut Ui),
) -> SheetOut {
    let title = crate::i18n::say(title);
    let done_label = crate::i18n::say(done_label);
    let mut out = SheetOut::default();
    let screen = ctx.content_rect();
    let width = width.min(screen.width() - 32.0);
    let max_h = max_h.min(screen.height() - 40.0);
    let modal = super::surfaces::nsm_modal_raw(ctx, egui::Id::unique(id), 80, 32, |ui| {
        super::surfaces::frame(
            ui,
            24,
            super::surfaces::Elevation::Sheet,
            egui::Margin {
                left: 20,
                right: 20 - SCROLL_ROOM as i8,
                top: 16,
                bottom: 16,
            },
            |ui| {
                ui.set_width(width - 40.0 + SCROLL_ROOM);
                super::dir::mirror(ui);
                ui.set_max_height(max_h - 16.0);
                ui.horizontal(|ui| {
                    ui.set_height(34.0);
                    ui.set_max_width(width - 40.0);
                    let header = ui.max_rect();
                    ui.painter().text(
                        header.center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        FontId::new(FONT_SHEET_TITLE, semibold_family()),
                        text_primary(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = if done_label.is_empty() {
                            crate::i18n::say("Done")
                        } else {
                            done_label
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lbl)
                                        .size(FONT_SHEET_TITLE)
                                        .strong()
                                        .color(accent_ink()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            out.done = true;
                        }
                    });
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height((max_h - 68.0).max(200.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(width - 40.0);
                        add(ui);
                        ui.add_space(12.0);
                    });
            },
        );
    });
    if modal.should_close() && !egui::Popup::is_any_open(ctx) && !ctx.egui_wants_keyboard_input() {
        out.cancel = true;
    }
    out
}

/// The scroll bar of a sheet runs in its margin, next to the content and not over it.
const SCROLL_ROOM: f32 = 14.0;

/// The button of rows and sheets, 28 points tall as on a Mac.
pub fn action_button(
    ui: &mut Ui,
    icon: Option<super::icons::IconKind>,
    label: &str,
    primary: bool,
) -> Response {
    action_button_colored(ui, icon, label, primary, false)
}

/// Full-width consistent action button (`BTN_HEIGHT` tall, `FONT_BUTTON`, optional leading icon).
pub fn full_width_button(
    ui: &mut Ui,
    icon: Option<super::icons::IconKind>,
    label: &str,
    primary: bool,
    danger: bool,
) -> Response {
    let w = ui.available_width().max(120.0);
    super::nsm::button_wide(
        ui,
        label,
        icon,
        label,
        variant(primary, danger),
        BTN_HEIGHT,
        w,
    )
}

pub fn action_button_colored(
    ui: &mut Ui,
    icon: Option<super::icons::IconKind>,
    label: &str,
    primary: bool,
    danger: bool,
) -> Response {
    super::nsm::button(ui, label, icon, label, variant(primary, danger), 28.0)
}

fn variant(primary: bool, danger: bool) -> super::nsm::ButtonVariant {
    match (danger, primary) {
        (true, _) => super::nsm::ButtonVariant::Danger,
        (_, true) => super::nsm::ButtonVariant::Primary,
        _ => super::nsm::ButtonVariant::Secondary,
    }
}

/// Unified Apple-style rounded pill dropdown picker with elevated `surfaces::frame` popover,
/// checkmark selection rows, `Esc`/click-away dismissal, and screen-reader `ComboBox` metadata.
pub fn dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected_label: &str,
    value: &mut T,
    items: &[(T, &str)],
) -> bool {
    dropdown_sized(ui, id_salt, selected_label, value, items, 132.0)
}

pub fn dropdown_sized<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected_label: &str,
    value: &mut T,
    items: &[(T, &str)],
    width: f32,
) -> bool {
    dropdown_with_tooltip(ui, id_salt, selected_label, value, items, width, None)
}

pub fn dropdown_with_tooltip<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    selected_label: &str,
    value: &mut T,
    items: &[(T, &str)],
    width: f32,
    tooltip: Option<&str>,
) -> bool {
    let selected_label = crate::i18n::say(selected_label);
    let own: Vec<(&T, &str)> = items
        .iter()
        .map(|(v, l)| (v, crate::i18n::say(l)))
        .collect();
    let items = &own[..];
    let dd_id = ui.make_persistent_id(id_salt);
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(dd_id))
        .unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(72.0), 30.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if open {
        toolbar_active_pill()
    } else if resp.hovered() {
        fill_soft()
    } else {
        fill_control()
    };
    ui.painter().rect_filled(rect, control_radius(8), fill);
    if open {
        ui.painter().rect_stroke(
            rect,
            control_radius(8),
            egui::Stroke::new(1.0_f32, accent_color().gamma_multiply(0.55)),
            egui::StrokeKind::Inside,
        );
    }
    let label_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top()),
        Pos2::new((rect.right() - 22.0).max(rect.left() + 10.0), rect.bottom()),
    );
    let row = super::dir::row(rect);
    row.text(
        &ui.painter().with_clip_rect(row.rect(label_clip)),
        Pos2::new(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        selected_label,
        egui::FontId::new(FONT_BUTTON, semibold_family()),
        text_primary(),
    );
    super::icons::paint_icon(
        ui.painter(),
        row.rect(Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::splat(11.0),
        )),
        if open {
            super::icons::IconKind::ChevronUp
        } else {
            super::icons::IconKind::ChevronDown
        },
        text_secondary(),
    );
    let a11y = match tooltip {
        Some(tip) => format!("{tip}: {selected_label}"),
        None => selected_label.to_owned(),
    };
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), a11y.clone())
    });
    let clicked = match tooltip {
        Some(tip) => resp.tip(tip).clicked(),
        None => resp.clicked(),
    };
    if clicked {
        ui.ctx().data_mut(|d| d.insert_temp(dd_id, !open));
    }
    let mut changed = false;
    if open {
        let mut picked = false;
        let area = egui::Area::new(dd_id.with("popover")).order(egui::Order::Foreground);
        let pop = super::dir::below(area, rect, 5.0)
            .constrain_to(ui.ctx().content_rect().shrink(8.0))
            .show(ui.ctx(), |ui| {
                super::surfaces::frame(
                    ui,
                    14,
                    super::surfaces::Elevation::Popover,
                    egui::Margin::same(4),
                    |ui| {
                        // The frame has a margin of 4 on both sides.
                        fit_menu_from(ui, width.max(104.0) - 8.0);
                        let below = ui.ctx().content_rect().bottom() - rect.bottom() - 32.0;
                        menu_body(ui, below.max(260.0), |ui| {
                            for (idx, (v, lbl)) in items.iter().enumerate() {
                                let on = *v == &*value;
                                if menu_item(ui, idx == 0, None, lbl, None, Trail::Check(on))
                                    .clicked()
                                {
                                    if !on {
                                        *value = (**v).clone();
                                        changed = true;
                                    }
                                    picked = true;
                                }
                            }
                        });
                    },
                );
            });
        if picked
            || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            || (pop.response.clicked_elsewhere() && !clicked)
        {
            ui.ctx().data_mut(|d| d.insert_temp(dd_id, false));
        }
    }
    changed
}

/// Whether a menu is open or was a moment ago. What closes it does nothing else.
pub fn menu_is_open(ctx: &egui::Context) -> bool {
    let seen = ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("menu_seen")));
    seen.is_some_and(|pass| ctx.cumulative_pass_nr() <= pass + 1)
}

pub fn note_open_menu(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("menu_seen"), pass));
}

/// How wide the rows of a menu want to be.
#[derive(Clone, Copy, Default)]
struct MenuFit {
    pass: u64,
    last: f32,
    now: f32,
}

fn menu_fit_id(ui: &Ui) -> egui::Id {
    egui::Id::unique("menu_fit").with(ui.layer_id())
}

/// Makes a menu as wide as its longest row. Call it first in the menu; its rows report how wide
/// they are, and a menu that is new or has other rows is right in the next pass.
pub fn fit_menu(ui: &mut Ui) {
    fit_menu_from(ui, 96.0);
}

/// Like [`fit_menu`], and at least as wide as the control it belongs to.
fn fit_menu_from(ui: &mut Ui, least: f32) {
    let most = least.max(320.0);
    let id = menu_fit_id(ui);
    let pass = ui.ctx().cumulative_pass_nr();
    let old: Option<MenuFit> = ui.data(|d| d.get_temp(id));
    let last = match old {
        Some(f) if f.pass == pass => f.last,
        Some(f) if f.now > 0.0 => f.now,
        // Nothing in it is a row.
        Some(_) => 200.0,
        None => {
            ui.ctx().request_discard("a new menu finds its width");
            least
        }
    };
    let fit = MenuFit {
        pass,
        last,
        now: 0.0,
    };
    ui.data_mut(|d| d.insert_temp(id, fit));
    ui.set_width(last.clamp(least, most));
}

/// The width for a row whose contents need `wanted`: all there is, and in a menu that fits its rows
/// ([`fit_menu`]) this row counts.
pub fn menu_row_width(ui: &Ui, wanted: f32) -> f32 {
    let id = menu_fit_id(ui);
    let pass = ui.ctx().cumulative_pass_nr();
    let fits = ui.data_mut(|d| {
        let Some(mut fit) = d.get_temp::<MenuFit>(id).filter(|f| f.pass == pass) else {
            return false;
        };
        fit.now = fit.now.max(wanted.ceil());
        d.insert_temp(id, fit);
        true
    });
    let room = ui.available_width();
    if fits { room } else { room.max(wanted) }
}

/// What a menu holds. It is only scrolled if it does not fit into the window, and then it looks the
/// same: just as wide, and without a bar.
pub fn menu_body<R>(ui: &mut Ui, room: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = menu_fit_id(ui).with("height");
    let tall = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let measured = |ui: &mut Ui| {
        let out = ui.scope(add);
        ui.data_mut(|d| d.insert_temp(id, out.response.rect.height()));
        out.inner
    };
    if tall <= room {
        return measured(ui);
    }
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(room)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, measured)
        .inner
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, Color32::WHITE));
    galley.size().x
}

/// One row of a menu: an icon, a label and the keys that do the same, in `tint` if there is one.
pub fn menu_row(
    ui: &mut Ui,
    icon: impl FnOnce(&egui::Painter, Rect, Color32),
    label: &str,
    keys: &str,
    tint: Option<Color32>,
) -> Response {
    let row_h = (30.0 * surface_density()).clamp(26.0, 36.0);
    let font = FontId::proportional(FONT_ROW);
    let small = FontId::proportional(FONT_ROW - 1.5);
    let keys_w = if keys.is_empty() {
        0.0
    } else {
        text_width(ui, keys, small.clone()) + 22.0
    };
    let wanted = text_width(ui, label, font.clone()) + 36.0 + 14.0 + keys_w;
    let size = Vec2::new(menu_row_width(ui, wanted), row_h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let over = resp.hovered() && !motion::touch(&ctx);
        let hov = motion::tween(
            &ctx,
            resp.id.with("hov"),
            f32::from(u8::from(over)),
            0.10,
            motion::EASE,
        );
        let prs = motion::press_scale(&ctx, resp.id, resp.is_pointer_button_down_on(), false);
        let p = ui.painter();
        if hov > 0.01 {
            p.rect_filled(rect, 8.0, toolbar_hover().gamma_multiply(hov));
        }
        let row = super::dir::row(rect);
        let at = Rect::from_center_size(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Vec2::splat(ICON_SIZE * prs),
        );
        icon(p, row.rect(at), tint.unwrap_or_else(super::theme::icon_fg));
        row.text(
            p,
            Pos2::new(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            tint.unwrap_or_else(text_primary),
        );
        if !keys.is_empty() && !motion::touch(&ctx) {
            row.text(
                p,
                Pos2::new(rect.right() - 12.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                keys,
                small,
                text_muted(),
            );
        }
    }
    resp
}

/// A row for something that lies in Documents, Knowledge or the calendar, with the keys that do it
/// there.
pub fn cmd_row_do(
    ui: &mut Ui,
    svg: &'static str,
    what: super::gestures::Do,
    label: &str,
) -> Response {
    let danger = what == super::gestures::Do::Trash;
    let draw = |p: &egui::Painter, r, c| super::svg_icons::paint(p, r, svg, c);
    let label = crate::i18n::say(label);
    menu_row(
        ui,
        draw,
        label,
        what.hint(),
        danger.then_some(ACCENT_DANGER),
    )
}

pub fn cmd_row_svg(ui: &mut Ui, svg: &'static str, label: &str, danger: bool) -> Response {
    let keys = crate::model::keybindings::menu_hint(label);
    let label = crate::i18n::say(label);
    let draw = |p: &egui::Painter, r, c| super::svg_icons::paint(p, r, svg, c);
    menu_row(ui, draw, label, &keys, danger.then_some(ACCENT_DANGER))
}

pub fn cmd_row(ui: &mut Ui, icon: super::icons::IconKind, label: &str, danger: bool) -> Response {
    let keys = crate::model::keybindings::menu_hint(label);
    cmd_row_shortcut(ui, icon, label, &keys, danger)
}

/// A menu below a button that lies on the white paper of a text document. It has the colours of
/// the paper, so it needs a ground of its own.
pub fn paper_menu(button: &Response, add: impl FnOnce(&mut Ui)) {
    use super::surfaces::{Elevation, frame};
    egui::Popup::menu(button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(egui::Frame::NONE)
        .show(|ui| frame(ui, 12, Elevation::Popover, egui::Margin::same(8), add));
}

/// The name of the thing a menu is for. A long one is cut and does not make the menu wider.
pub fn menu_title(ui: &mut Ui, title: &str) {
    let row_h = (32.0 * surface_density()).clamp(28.0, 38.0);
    let font = FontId::new(FONT_ROW, super::theme::semibold_family());
    let wanted = text_width(ui, title, font.clone()).min(190.0) + 20.0;
    let size = Vec2::new(menu_row_width(ui, wanted), row_h);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().hline(
        (rect.left() + 8.0)..=(rect.right() - 8.0),
        rect.bottom(),
        egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.7)),
    );
    let shown = fit_text(ui, title, &font, rect.width() - 20.0);
    super::dir::row(rect).text(
        ui.painter(),
        Pos2::new(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        shown,
        font,
        text_primary(),
    );
}

/// Apple iOS 26/27 animated slider ported from `liquid-glass-demo`:
///  * Clean vector track capsule (gray base + accent fill with semicircular end cap) & optional 5 tick dots.
///  * At rest: crisp white pill (`28x18` pt) with soft drop shadow.
///  * Dragged or clicked: lifts into a clear 4x-supersampled refractive glass lens (`1.40x` scale)
///    that stretches horizontally with velocity and refracts the active/inactive track + ticks underneath.
pub struct LiquidSlider<'a, T: egui::emath::Numeric> {
    value: &'a mut T,
    range: std::ops::RangeInclusive<T>,
    suffix: &'a str,
    fixed_decimals: Option<usize>,
    step: Option<f64>,
    logarithmic: bool,
    show_value: bool,
    text: Option<String>,
    show_ticks: bool,
    width: Option<f32>,
}

impl<'a, T: egui::emath::Numeric> LiquidSlider<'a, T> {
    pub fn new(value: &'a mut T, range: std::ops::RangeInclusive<T>) -> Self {
        Self {
            value,
            range,
            suffix: "",
            fixed_decimals: None,
            step: None,
            logarithmic: false,
            show_value: true,
            text: None,
            show_ticks: true,
            width: None,
        }
    }

    pub fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    pub fn fixed_decimals(mut self, decimals: usize) -> Self {
        self.fixed_decimals = Some(decimals);
        self
    }

    pub fn step_by(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    pub fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    pub fn show_value(mut self, show_value: bool) -> Self {
        self.show_value = show_value;
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    fn to_norm(&self, v: f64) -> f32 {
        let min = self.range.start().to_f64();
        let max = self.range.end().to_f64();
        if (max - min).abs() < 1e-12 {
            return 0.0;
        }
        if self.logarithmic && min > 0.0 && max > min {
            ((v.clamp(min, max).ln() - min.ln()) / (max.ln() - min.ln())).clamp(0.0, 1.0) as f32
        } else {
            ((v - min) / (max - min)).clamp(0.0, 1.0) as f32
        }
    }

    fn denormalize(&self, t: f32) -> f64 {
        let min = self.range.start().to_f64();
        let max = self.range.end().to_f64();
        let t = (t as f64).clamp(0.0, 1.0);
        let mut v = if self.logarithmic && min > 0.0 && max > min {
            (min.ln() + t * (max.ln() - min.ln())).exp()
        } else {
            min + t * (max - min)
        };
        if let Some(step) = self.step
            && step > 0.0
        {
            v = ((v / step).round() * step).clamp(min, max);
        }
        v.clamp(min, max)
    }

    fn format_value(&self) -> String {
        let v = self.value.to_f64();
        let dec = self
            .fixed_decimals
            .unwrap_or(if T::INTEGRAL { 0 } else { 2 });
        if dec == 0 {
            format!("{:.0}{}", v.round(), self.suffix)
        } else {
            format!("{v:.dec$}{}", self.suffix)
        }
    }
}

impl<T: egui::emath::Numeric> egui::Widget for LiquidSlider<'_, T> {
    fn ui(self, ui: &mut Ui) -> Response {
        let formatted = if self.show_value {
            self.format_value()
        } else {
            String::new()
        };

        let track_w = self.width.unwrap_or_else(|| {
            let widest = if ui.layout().is_horizontal() {
                240.0
            } else {
                ui.available_width().clamp(108.0, 320.0)
            };
            ui.spacing().slider_width.clamp(108.0, widest)
        });
        let outer = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (rect, mut resp) =
                ui.allocate_exact_size(Vec2::new(track_w, 24.0), Sense::click_and_drag());
            let mut target = self.to_norm(self.value.to_f64());

            if resp.clicked() {
                resp.request_focus();
            }
            if (resp.dragged() || resp.clicked())
                && let Some(pos) = resp
                    .interact_pointer_pos()
                    .or_else(|| ui.ctx().pointer_latest_pos())
            {
                let usable_left = rect.left() + 14.0;
                let usable_span = (rect.width() - 28.0).max(1.0);
                let next_t = ((pos.x - usable_left) / usable_span).clamp(0.0, 1.0);
                let next_v = T::from_f64(self.denormalize(next_t));
                if next_v != *self.value {
                    *self.value = next_v;
                    target = self.to_norm(next_v.to_f64());
                    resp.mark_changed();
                }
            }
            if resp.has_focus() {
                let min = self.range.start().to_f64();
                let max = self.range.end().to_f64();
                let inc = self
                    .step
                    .unwrap_or_else(|| {
                        if T::INTEGRAL {
                            1.0
                        } else {
                            (max - min).abs() * 0.05
                        }
                    })
                    .max(1e-6);
                let mut cur = self.value.to_f64();
                let mut kb_changed = false;
                ui.ctx().input(|i| {
                    if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp) {
                        cur = (cur + inc).clamp(min, max);
                        kb_changed = true;
                    } else if i.key_pressed(egui::Key::ArrowLeft)
                        || i.key_pressed(egui::Key::ArrowDown)
                    {
                        cur = (cur - inc).clamp(min, max);
                        kb_changed = true;
                    } else if i.key_pressed(egui::Key::Home) {
                        cur = min;
                        kb_changed = true;
                    } else if i.key_pressed(egui::Key::End) {
                        cur = max;
                        kb_changed = true;
                    }
                });
                if kb_changed {
                    let next_v = T::from_f64(cur);
                    if next_v != *self.value {
                        *self.value = next_v;
                        target = self.to_norm(next_v.to_f64());
                        resp.mark_changed();
                    }
                }
            }

            if ui.is_rect_visible(rect) {
                super::glass_controls::liquid_slider_core(
                    ui,
                    rect,
                    &resp,
                    target,
                    self.show_ticks,
                    accent_color(),
                    is_dark(),
                );
            }

            if !formatted.is_empty() {
                ui.label(
                    RichText::new(&formatted)
                        .size(FONT_SUBTITLE)
                        .color(text_secondary()),
                );
            }
            if let Some(ref lbl) = self.text {
                ui.label(
                    RichText::new(lbl)
                        .size(FONT_SECTION)
                        .color(text_secondary()),
                );
            }
            resp
        });
        outer.inner
    }
}

#[cfg(test)]
mod tests;

// -----------------------------------------------------------------------------------------------
// Beautiful UI-inspired native primitives (cool neutral surfaces, 1px hairlines, tight radii)
// -----------------------------------------------------------------------------------------------

/// Compact rounded chip (6 px radius) for tools, tags, and filter states.
pub fn tool_chip(ui: &mut Ui, label: &str, active: bool) -> Response {
    let label = crate::i18n::say(label);
    let fill = if active {
        Color32::from_rgba_unmultiplied(
            accent_color().r(),
            accent_color().g(),
            accent_color().b(),
            if is_dark() { 48 } else { 26 },
        )
    } else {
        card_fill()
    };

    let text_col = if active { accent_ink() } else { text_primary() };
    let border = if active {
        accent_color().gamma_multiply(0.45)
    } else {
        border_subtle()
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(FONT_SUBTITLE).color(text_col))
            .selected(active)
            .fill(fill)
            .stroke(egui::Stroke::new(1.0_f32, border))
            .corner_radius(egui::CornerRadius::same(8)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Restrained semantic status pill (neutral / accent / success / warning / danger) with all-caps tracking.
pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) {
    let bg = color.gamma_multiply(if is_dark() { 0.16 } else { 0.10 });
    let pill_r = super::grid::nested_radius(12.0_f32, 4.0_f32, 1.0_f32).round() as u8;
    let upper = text.to_uppercase();
    let font = FontId::new(10.5_f32, semibold_family());
    let tw = ui
        .painter()
        .layout_no_wrap(upper.clone(), font.clone(), color)
        .size()
        .x;
    let (rect, _) = ui.allocate_exact_size(Vec2::new((tw + 16.0).max(40.0), 22.0), Sense::hover());
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(pill_r),
        bg,
        egui::Stroke::new(1.0_f32, color.gamma_multiply(0.36)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        upper,
        font,
        color,
    );
}

/// A softly tinted inset for related controls with nested corner geometry.
pub fn context_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let inner_r = super::grid::nested_radius(16.0_f32, 4.0_f32, 1.0_f32).round() as u8;
    egui::Frame::new()
        .fill(card_fill())
        .stroke(egui::Stroke::new(1.0_f32, border_subtle()))
        .corner_radius(egui::CornerRadius::same(inner_r))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| ui.vertical(add).inner)
}

pub fn tab(ui: &mut Ui, title: &str, active: bool) -> egui::Response {
    let ctx = ui.ctx();
    let id = ui.make_persistent_id(("workspace_tab", title));
    let accent = accent_color();
    let active_t = super::motion::tween(
        ctx,
        id.with("act"),
        active as u8 as f32,
        0.16,
        super::motion::EASE_OUT,
    );
    let hover_prev = ctx
        .data(|d| d.get_temp::<bool>(id.with("hov")))
        .unwrap_or(false);
    let press_prev = ctx
        .data(|d| d.get_temp::<bool>(id.with("prs")))
        .unwrap_or(false);
    let hover_t = super::motion::hover_fade(ctx, id.with("hf"), hover_prev);
    let _scale = super::motion::tactile_scale(ctx, id, hover_prev, press_prev);

    let color = text_secondary().lerp_to_gamma(text_primary(), active_t.max(hover_t * 0.6));
    let base_bg = card_fill().to_opaque().lerp_to_gamma(accent, 0.24);
    let alpha = ((active_t * 255.0).max(hover_t * 72.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    let background = Color32::from_rgba_unmultiplied(base_bg.r(), base_bg.g(), base_bg.b(), alpha);

    let tab_stroke = if active {
        egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.40))
    } else {
        egui::Stroke::NONE
    };
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(title).color(color))
            .fill(background)
            .corner_radius(egui::CornerRadius::same(8))
            .stroke(tab_stroke)
            .min_size(Vec2::new(0.0, 28.0)),
    );
    ui.ctx().data_mut(|d| {
        d.insert_temp(id.with("hov"), resp.hovered());
        d.insert_temp(id.with("prs"), resp.is_pointer_button_down_on());
    });
    resp
}

// ---------------------------------------------------------------------------------------------
// 30-micro-interaction suite (hover slide, border fill, pulse/bounce, checkbox/radio,
// accordion, stepper, progress ring, theme morph pill, favorite burst, status action, skeleton)
// ---------------------------------------------------------------------------------------------

/// Primary pill button whose right arrow slides smoothly (`+4px`) on hover (#1 Hover Slide / #19 Next Step).
pub fn hover_slide_button(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let font = FontId::new(FONT_BUTTON, semibold_family());
    let tw = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new((tw + 48.0).max(96.0), BTN_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let hov = motion::hover_fade(ctx, resp.id.with("hslide"), resp.hovered());
        let sc = motion::tactile_scale(
            ctx,
            resp.id.with("hs_sc"),
            resp.hovered(),
            resp.is_pointer_button_down_on(),
        );
        let body = rect.scale_from_center(sc);
        let fill = if primary {
            accent_color().gamma_multiply(1.0 + 0.08 * hov)
        } else {
            fill_control().lerp_to_gamma(toolbar_hover(), hov)
        };
        let fg = if primary {
            crate::ui::theme::on_accent()
        } else {
            text_primary()
        };
        let rim = if primary {
            Color32::from_white_alpha(32)
        } else {
            border_subtle()
        };
        ui.painter().rect(
            body,
            body.height() * 0.5,
            fill,
            egui::Stroke::new(1.0_f32, rim),
            egui::StrokeKind::Inside,
        );
        let text_x = body.center().x - 8.0 - hov * 2.0;
        ui.painter().text(
            Pos2::new(text_x, body.center().y),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            fg,
        );
        let arrow_x = text_x + tw * 0.5 + 11.0 + hov * 5.0;
        let cy = body.center().y;
        let stroke = egui::Stroke::new(1.6_f32, fg);
        ui.painter().line_segment(
            [Pos2::new(arrow_x - 4.0, cy), Pos2::new(arrow_x + 4.0, cy)],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(arrow_x + 1.0, cy - 3.0),
                Pos2::new(arrow_x + 4.0, cy),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(arrow_x + 1.0, cy + 3.0),
                Pos2::new(arrow_x + 4.0, cy),
            ],
            stroke,
        );
    }
    resp
}

/// Smoothly rotating chevron disclosure section with nested-corner card wrapper (Animated Accordion).
pub fn accordion<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(id_salt);
    let ctx = ui.ctx().clone();
    let state_key = id.with("acc_open");
    let mut open = ctx
        .data(|d| d.get_temp::<bool>(state_key))
        .unwrap_or(default_open);
    let header_resp = ui
        .horizontal(|ui| {
            let w = ui.available_width().max(120.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
            if resp.clicked() {
                open = !open;
                ctx.data_mut(|d| d.insert_temp(state_key, open));
            }
            let open_t = motion::tween(
                &ctx,
                id.with("acc_t"),
                open as u8 as f32,
                0.20,
                motion::EASE_OUT,
            );
            if ui.is_rect_visible(rect) {
                let hov = motion::hover_fade(&ctx, id.with("acc_h"), resp.hovered());
                let r = super::grid::nested_radius(12.0_f32, 4.0_f32, 0.0_f32);
                if hov > 0.01 {
                    ui.painter()
                        .rect_filled(rect, r, toolbar_hover().gamma_multiply(hov * 0.7));
                }
                let row = super::dir::row(rect);
                row.text(
                    ui.painter(),
                    Pos2::new(rect.left() + 8.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    title,
                    FontId::new(FONT_SECTION, semibold_family()),
                    text_primary(),
                );
                // Chevron rotates smoothly from right (0 rad) to down (pi/2)
                let ang = open_t * std::f32::consts::FRAC_PI_2;
                let cc = Pos2::new(rect.right() - 14.0, rect.center().y);
                let rot = |v: Vec2| -> Pos2 {
                    row.pos(Pos2::new(
                        cc.x + v.x * ang.cos() - v.y * ang.sin(),
                        cc.y + v.x * ang.sin() + v.y * ang.cos(),
                    ))
                };
                let st = egui::Stroke::new(1.5_f32, text_secondary());
                ui.painter()
                    .line_segment([rot(Vec2::new(-2.5, -4.0)), rot(Vec2::new(2.5, 0.0))], st);
                ui.painter()
                    .line_segment([rot(Vec2::new(2.5, 0.0)), rot(Vec2::new(-2.5, 4.0))], st);
            }
            (resp, open_t)
        })
        .inner;
    let open_t = header_resp.1;
    if open_t <= 0.02 && !open {
        return None;
    }
    let mut out = None;
    ui.indent(id.with("acc_indent"), |ui| {
        ui.set_opacity(open_t.clamp(0.0, 1.0));
        out = Some(body(ui));
    });
    out
}

/// Numeric `- value +` stepper pill with tactile button detents (#23 Stepper).
pub fn stepper(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut i32,
    min: i32,
    max: i32,
    step: i32,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let mut changed = false;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(108.0, 30.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        // Pulling at the number changes it, and the pill gives a little.
        let middle = ui.interact(rect.shrink2(Vec2::new(32.0, 0.0)), id, Sense::drag());
        let pull_id = id.with("pull");
        let mut pull = 0.0;
        if middle.dragged() {
            pull = ui.data(|d| d.get_temp::<f32>(pull_id)).unwrap_or(0.0) + middle.drag_delta().x;
            let steps = (pull / 8.0) as i32;
            pull -= steps as f32 * 8.0;
            let to = (*value + steps * step).clamp(min, max);
            changed |= to != *value;
            *value = to;
        }
        ui.data_mut(|d| d.insert_temp(pull_id, pull));
        if middle.hovered() || middle.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let way = if middle.dragged() {
            ui.input(|i| i.pointer.delta().x)
        } else {
            0.0
        };
        let lean = way.clamp(-6.0, 6.0);
        let lean = crate::ui::motion::spring_to(ui.ctx(), id.with("lean"), lean, 0.3, 0.6);
        let mut rect = rect;
        rect.min.x += lean.min(0.0);
        rect.max.x += lean.max(0.0);
        let r = rect.height() * 0.5;
        ui.painter().rect_filled(rect, r, fill_control());
        ui.painter().rect_stroke(
            rect,
            r,
            egui::Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
        let dec_r = Rect::from_min_size(rect.min, Vec2::new(32.0, rect.height()));
        let inc_r = Rect::from_min_size(
            Pos2::new(rect.right() - 32.0, rect.top()),
            Vec2::new(32.0, rect.height()),
        );
        let dec_resp = ui.interact(dec_r, id.with("dec"), Sense::click());
        let inc_resp = ui.interact(inc_r, id.with("inc"), Sense::click());
        if dec_resp.clicked() && *value > min {
            *value = (*value - step).max(min);
            changed = true;
        }
        if inc_resp.clicked() && *value < max {
            *value = (*value + step).min(max);
            changed = true;
        }
        let d_col = if *value > min {
            text_primary()
        } else {
            text_muted()
        };
        let i_col = if *value < max {
            text_primary()
        } else {
            text_muted()
        };
        ui.painter().text(
            dec_r.center(),
            egui::Align2::CENTER_CENTER,
            "−",
            FontId::new(14.0, semibold_family()),
            d_col,
        );
        ui.painter().text(
            inc_r.center(),
            egui::Align2::CENTER_CENTER,
            "+",
            FontId::new(14.0, semibold_family()),
            i_col,
        );
        crate::ui::roll::number(
            ui.ctx(),
            ui.painter(),
            id.with("roll"),
            rect.center(),
            egui::Align2::CENTER_CENTER,
            i64::from(*value),
            "",
            &FontId::new(FONT_BUTTON, semibold_family()),
            text_primary(),
        );
    }
    changed
}

/// Circular progress ring with animated arc sweep and centered percentage (#24 Progress Ring).
pub fn progress_ring(ui: &mut Ui, progress: f32, diameter: f32, color: Color32) {
    let p = progress.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let c = rect.center();
    let r = (diameter * 0.42).max(6.0);
    let stroke_w = (diameter * 0.11).clamp(2.0, 4.5);
    ui.painter()
        .circle_stroke(c, r, egui::Stroke::new(stroke_w, border_subtle()));
    if p > 0.005 {
        let steps = ((p * 28.0).ceil() as usize).max(4);
        let start = -std::f32::consts::FRAC_PI_2;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let ang = start + (i as f32 / steps as f32) * p * std::f32::consts::TAU;
                Pos2::new(c.x + ang.cos() * r, c.y + ang.sin() * r)
            })
            .collect();
        ui.painter()
            .add(egui::Shape::line(pts, egui::Stroke::new(stroke_w, color)));
    }
    if diameter >= 28.0 {
        ui.painter().text(
            c,
            egui::Align2::CENTER_CENTER,
            format!("{}%", (p * 100.0).round() as i32),
            FontId::new((diameter * 0.25).clamp(8.5, 13.0), semibold_family()),
            text_primary(),
        );
    }
}

/// Subtle 1 px horizontal divider inside right-click menus (Apple HIG grouping).
pub fn menu_divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
    let col = if is_dark() {
        Color32::from_white_alpha(16)
    } else {
        Color32::from_black_alpha(16)
    };
    ui.painter().hline(
        (r.left() + 8.0)..=(r.right() - 8.0),
        r.center().y,
        egui::Stroke::new(1.0_f32, col),
    );
}

/// A menu row with the keys that do the same.
pub fn cmd_row_shortcut(
    ui: &mut Ui,
    icon: super::icons::IconKind,
    label: &str,
    shortcut: &str,
    danger: bool,
) -> Response {
    let label = crate::i18n::say(label);
    let draw = |p: &egui::Painter, r, c| super::icons::paint_icon(p, r, icon, c);
    menu_row(ui, draw, label, shortcut, danger.then_some(ACCENT_DANGER))
}

/// Crisp, scrollbar-free right-click context menu backed by `Elevation::Popover` with
/// critically-damped Apple spring enter AND smooth exit transitions (zero 0 ms snap-shut).
pub fn clean_context_menu(
    resp: &egui::Response,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut Ui),
) {
    let ctx = resp.ctx.clone();
    let menu_id = resp.id.with(id_salt);
    let pos_id = menu_id.with("pos");
    let spring_id = menu_id.with("bounce_spring");
    let vis_id = menu_id.with("vis_alpha");

    if resp.secondary_clicked() {
        let pos = ctx
            .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
            .unwrap_or(resp.rect.center());
        let mut s_scale = super::kit_widgets::Spring1D::new(0.92, 680.0, 46.0);
        s_scale.velocity = 1.2;
        let mut s_dy = super::kit_widgets::Spring1D::new(-4.0, 620.0, 44.0);
        s_dy.velocity = 18.0;
        ctx.data_mut(|d| {
            d.insert_temp(pos_id, pos);
            d.insert_temp(spring_id, (s_scale, s_dy));
            d.insert_temp(vis_id, 0.01_f32);
        });
        egui::Popup::open_id(&ctx, menu_id);
    }

    let is_open = egui::Popup::is_id_open(&ctx, menu_id);
    if is_open {
        note_open_menu(&ctx);
        // egui forgets a menu that is not opened anew in every frame.
        egui::Popup::open_id(&ctx, menu_id);
    }
    let reduced = super::motion::reduced(&ctx);
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.033);
    let mut vis = ctx.data(|d| d.get_temp::<f32>(vis_id)).unwrap_or(0.0);

    if !is_open {
        if reduced || vis <= 0.02 {
            if vis > 0.0 {
                ctx.data_mut(|d| d.remove_temp::<f32>(vis_id));
            }
            return;
        }
        vis = (vis - dt * 8.5).max(0.0);
        ctx.data_mut(|d| d.insert_temp(vis_id, vis));
        if vis > 0.02 {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        } else {
            return;
        }
    } else if reduced {
        vis = 1.0;
        ctx.data_mut(|d| d.insert_temp(vis_id, vis));
    } else if vis < 1.0 {
        vis = (vis + dt * 9.5).min(1.0);
        ctx.data_mut(|d| d.insert_temp(vis_id, vis));
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    let (mut s_scale, mut s_dy) = ctx
        .data(|d| {
            d.get_temp::<(super::kit_widgets::Spring1D, super::kit_widgets::Spring1D)>(spring_id)
        })
        .unwrap_or_else(|| {
            (
                super::kit_widgets::Spring1D::new(1.0, 680.0, 46.0),
                super::kit_widgets::Spring1D::new(0.0, 620.0, 44.0),
            )
        });
    let target_scale = if is_open { 1.0 } else { 0.94 };
    let target_dy = if is_open { 0.0 } else { -3.0 };
    if reduced {
        s_scale.value = 1.0;
        s_dy.value = 0.0;
    } else if s_scale.step(target_scale, dt) | s_dy.step(target_dy, dt) {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
    ctx.data_mut(|d| d.insert_temp(spring_id, (s_scale, s_dy)));

    let anchor = ctx
        .data(|d| d.get_temp::<Pos2>(pos_id))
        .unwrap_or(resp.rect.center());
    let bounce_pos = Pos2::new(anchor.x, anchor.y + s_dy.value);
    let alpha = vis.clamp(0.0, 1.0);

    let area = egui::Area::new(menu_id.with("area"))
        .order(egui::Order::Foreground)
        .interactable(is_open)
        .fixed_pos(bounce_pos)
        .constrain_to(ctx.content_rect().shrink(8.0))
        .show(&ctx, |ui| {
            ui.set_opacity(alpha);
            ui.style_mut().spacing.item_spacing.y = 1.0;
            super::surfaces::frame(
                ui,
                12,
                super::surfaces::Elevation::Popover,
                egui::Margin::symmetric(4, 4),
                |ui| {
                    fit_menu(ui);
                    menu_body(ui, ctx.content_rect().height() - 32.0, add);
                },
            )
            .response
        });
    if !reduced && (s_scale.value - 1.0).abs() > 0.002 {
        let sc = s_scale.value.clamp(0.90, 1.03);
        let pivot = area.response.rect.left_top();
        let trans = pivot.to_vec2() * (1.0 - sc);
        ctx.transform_layer_shapes(
            area.response.layer_id,
            egui::emath::TSTransform::new(trans, sc),
        );
    }

    if is_open {
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside =
            motion::pressed_outside(&ctx, &area.response) && !resp.secondary_clicked();
        if escape || clicked_outside || area.response.should_close() {
            egui::Popup::close_all(&ctx);
        }
    }
}

#[cfg(test)]
mod caps_and_micro_tests;

#[cfg(test)]
mod context_menu_tests;
