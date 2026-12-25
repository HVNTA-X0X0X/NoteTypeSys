//! The ribbon's tab bodies, laid out like Word: named groups, one large button per main command and
//! up to three rows of small ones. Every control acts on the document; nothing here is decorative.

use super::super::ribbon_art as art;
use super::*;
use crate::engine::wordcraft::{
    CitationStyle, DocBlock, DocStyleSet, DocTheme, DocViewMode, EditingMode, ImageWrap,
    ListScheme, MarkupMode, ParaProps, QUICK_SYMBOLS, WordDocumentData, WordDrawer,
    format_bibliography,
};
use egui::Response;

/// What the tabs read and change.
pub(super) struct Cx<'a> {
    pub doc_id: uuid::Uuid,
    pub s: &'a mut EditorSession,
    pub fb: &'a FontBook,
    pub meta: &'a FlowMeta,
    pub setup: &'a mut crate::engine::pagesetup::PageSetup,
    pub wd: &'a mut WordDocumentData,
    pub cur: CharStyle,
    pub dictating: bool,
    pub acts: &'a mut Vec<Act>,
    pub dirty: bool,
    /// Anchor of the Font & Style panel, when its launcher is on screen.
    pub text_btn: Option<Response>,
    pub width: f32,
}

impl Cx<'_> {
    fn act(&mut self, a: Act) {
        self.acts.push(a);
    }

    /// Runs one of the editor's named insert commands (see `apply_actions`).
    fn command(&mut self, name: &str) {
        self.acts.push(Act::Insert(format!("\u{1}{name}")));
    }

    fn toggle_drawer(&mut self, d: WordDrawer) {
        self.s.wc.drawer = if self.s.wc.drawer == d {
            WordDrawer::None
        } else {
            d
        };
    }

    fn insert_block(&mut self, make: impl FnOnce(u32) -> DocBlock) {
        self.s.wc.push_block_undo(&self.wd.blocks);
        let id = self.wd.alloc_id();
        self.s.wc.active_block_idx = self
            .wd
            .insert_block_after(self.s.wc.active_block_idx, make(id));
        self.dirty = true;
    }

    fn props(&self) -> Option<&ParaProps> {
        match self.wd.blocks.get(self.s.wc.active_block_idx) {
            Some(DocBlock::Paragraph { props, .. }) => Some(props),
            _ => None,
        }
    }

    fn edit_props(&mut self, edit: impl FnOnce(&mut ParaProps)) {
        self.s.wc.push_block_undo(&self.wd.blocks);
        if let Some(DocBlock::Paragraph { props, .. }) =
            self.wd.blocks.get_mut(self.s.wc.active_block_idx)
        {
            edit(props);
            self.dirty = true;
        }
    }

    /// Moves the caret to the next paragraph after the active one that matches, wrapping round.
    fn go_to_next(&mut self, matches: impl Fn(&str) -> bool) {
        let n = self.wd.blocks.len();
        let from = self.s.wc.active_block_idx;
        let hit = (1..=n).map(|d| (from + d) % n).find(
            |&i| matches!(&self.wd.blocks[i], DocBlock::Paragraph { text, .. } if matches(text)),
        );
        if let Some(i) = hit {
            self.s.wc.focus_block_req = Some((i, 0));
        }
    }

    fn step_comment(&mut self, forward: bool) {
        let n = self.wd.comments.len();
        if n == 0 {
            return;
        }
        let at = self.s.wc.active_comment_nav.min(n - 1);
        let at = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        self.s.wc.active_comment_nav = at;
        self.s.wc.drawer = WordDrawer::Comments;
        let block_id = self.wd.comments[at].block_id;
        if let Some(bi) = self.wd.blocks.iter().position(|b| b.id() == block_id) {
            self.s.wc.focus_block_req = Some((bi, 0));
        }
    }

    fn set_view(&mut self, ui: &Ui, mode: DocViewMode) {
        self.s.wc.view_mode = mode;
        let id = egui::Id::unique(("text_editor_read_mode", self.doc_id));
        ui.ctx()
            .data_mut(|d| d.insert_temp(id, mode == DocViewMode::ReadMode));
    }
}

// ---- controls ------------------------------------------------------------------------------

const ROW: f32 = BTN_H;
const LABEL: f32 = 11.5;

fn accent(selected: bool, fg: Color32) -> Color32 {
    if selected { fg } else { word_blue() }
}

fn caret(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let s = Stroke::new(1.2_f32, col);
    p.line_segment([c + Vec2::new(-3.0, -1.5), c + Vec2::new(0.0, 1.5)], s);
    p.line_segment([c + Vec2::new(0.0, 1.5), c + Vec2::new(3.0, -1.5)], s);
}

fn describe(resp: Response, label: &str, selected: bool, tip: &str) -> Response {
    let enabled = resp.enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    with_tip(resp, tip)
}

/// Large button: icon over a one- or two-line label (`\n` splits it).
fn big_btn(ui: &mut Ui, a: art::Art, label: &str, menu: bool, on: bool, tip: &str) -> Response {
    let font = FontId::proportional(LABEL);
    let lines: Vec<_> = label
        .split('\n')
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.to_owned(), font.clone(), text_primary())
        })
        .collect();
    let caret_w = if menu { 11.0 } else { 0.0 };
    let last = lines.len() - 1;
    let text_w = lines
        .iter()
        .enumerate()
        .map(|(i, g)| g.size().x + if i == last { caret_w } else { 0.0 });
    let w = (text_w.fold(0.0_f32, f32::max) + 10.0).max(46.0).ceil();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, GROUP_BODY_H), Sense::click());
    if ui.is_rect_visible(rect) {
        let fg = paint_chrome(ui, rect, &resp, on);
        let icon = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 21.0),
            Vec2::splat(28.0),
        );
        art::paint(ui.painter(), icon, a, fg, accent(on, fg));
        for (i, g) in lines.into_iter().enumerate() {
            let size = g.size();
            let extra = if i == last { caret_w } else { 0.0 };
            let left = rect.center().x - (size.x + extra) * 0.5;
            let mid = rect.top() + 47.0 + i as f32 * 14.0;
            ui.painter().galley_with_override_text_color(
                egui::pos2(left, mid - size.y * 0.5),
                g,
                fg,
            );
            if menu && i == last {
                caret(ui.painter(), egui::pos2(left + size.x + 7.0, mid + 0.5), fg);
            }
        }
    }
    describe(resp, &label.replace('\n', " "), on, tip)
}

/// One-row button: icon, label, or both.
fn row_btn(
    ui: &mut Ui,
    a: Option<art::Art>,
    label: &str,
    menu: bool,
    on: bool,
    tip: &str,
) -> Response {
    let g = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(LABEL),
        text_primary(),
    );
    let text_w = if label.is_empty() {
        0.0
    } else {
        g.size().x + 5.0
    };
    let icon_w = if a.is_some() { 17.0 } else { 0.0 };
    let w = (10.0 + icon_w + text_w + if menu { 9.0 } else { 0.0 })
        .max(27.0)
        .ceil();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, ROW), Sense::click());
    if ui.is_rect_visible(rect) {
        let fg = paint_chrome(ui, rect.shrink2(Vec2::new(0.0, 0.5)), &resp, on);
        let mut x = rect.left() + 5.0;
        if let Some(a) = a {
            let icon = egui::Rect::from_center_size(
                egui::pos2(x + 8.5, rect.center().y),
                Vec2::splat(16.0),
            );
            art::paint(ui.painter(), icon, a, fg, accent(on, fg));
            x += icon_w + 3.0;
        }
        let gy = rect.center().y - g.size().y * 0.5;
        ui.painter()
            .galley_with_override_text_color(egui::pos2(x, gy), g, fg);
        if menu {
            let cx = egui::pos2(rect.right() - 7.0, rect.center().y);
            caret(ui.painter(), cx, text_secondary());
        }
    }
    describe(resp, if label.is_empty() { tip } else { label }, on, tip)
}

fn big(ui: &mut Ui, a: art::Art, label: &str, on: bool, tip: &str) -> bool {
    big_btn(ui, a, label, false, on, tip).clicked()
}

fn small(ui: &mut Ui, a: art::Art, label: &str, on: bool, tip: &str) -> bool {
    row_btn(ui, Some(a), label, false, on, tip).clicked()
}

pub(super) fn icon(ui: &mut Ui, a: art::Art, on: bool, tip: &str) -> bool {
    row_btn(ui, Some(a), "", false, on, tip).clicked()
}

/// Opens `body` under the button. Menus close on a pick; `sticky` ones (pickers, fields) stay open.
fn drop(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    sticky: bool,
    button: impl FnOnce(&mut Ui, bool) -> Response,
    body: impl FnOnce(&mut Ui),
) {
    let pid = ui.make_persistent_id(id);
    let open = ui.data(|d| d.get_temp::<bool>(pid)).unwrap_or(false);
    let r = button(ui, open);
    word_popover(ui, pid, r.rect, r.clicked(), !sticky, 0.0, |ui, _| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 1.0);
        ui.set_width(width);
        body(ui);
    });
}

fn big_menu(ui: &mut Ui, a: art::Art, label: &str, tip: &str, body: impl FnOnce(&mut Ui)) {
    drop(
        ui,
        label,
        200.0,
        false,
        |ui, open| big_btn(ui, a, label, true, open, tip),
        body,
    );
}

fn small_menu(ui: &mut Ui, a: art::Art, label: &str, tip: &str, body: impl FnOnce(&mut Ui)) {
    drop(
        ui,
        label,
        200.0,
        false,
        |ui, open| row_btn(ui, Some(a), label, true, open, tip),
        body,
    );
}

fn icon_menu(ui: &mut Ui, a: art::Art, tip: &str, body: impl FnOnce(&mut Ui)) {
    drop(
        ui,
        tip,
        200.0,
        false,
        |ui, open| row_btn(ui, Some(a), "", true, open, tip),
        body,
    );
}

/// Menu row with a check mark when `on`.
fn item(ui: &mut Ui, label: &str, on: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fg = paint_chrome(ui, rect, &resp, false);
        if on {
            let c = egui::pos2(rect.left() + 13.0, rect.center().y);
            let s = Stroke::new(1.6_f32, word_blue());
            let pts = [
                Vec2::new(-4.0, 0.0),
                Vec2::new(-1.0, 3.0),
                Vec2::new(4.0, -3.5),
            ];
            ui.painter().line(pts.map(|v| c + v).to_vec(), s);
        }
        ui.painter().text(
            egui::pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            fg,
        );
    }
    describe(resp, label, on, "").clicked()
}

/// Up to three rows of small controls.
fn column(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(1.0, 0.0);
        body(ui);
    });
}

fn row(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        body(ui);
    });
}

fn checkbox(ui: &mut Ui, label: &str, on: &mut bool, tip: &str) {
    let g = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(LABEL),
        text_primary(),
    );
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 30.0, ROW), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    if ui.is_rect_visible(rect) {
        let fg = paint_chrome(ui, rect.shrink2(Vec2::new(0.0, 0.5)), &resp, false);
        let b = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            Vec2::splat(13.0),
        );
        let (fill, line) = if *on {
            (word_blue(), word_blue())
        } else {
            (Color32::TRANSPARENT, text_secondary())
        };
        ui.painter().rect(
            b,
            CornerRadius::same(2),
            fill,
            Stroke::new(1.0_f32, line),
            egui::StrokeKind::Inside,
        );
        if *on {
            let pts = [
                Vec2::new(-3.2, 0.2),
                Vec2::new(-0.8, 2.6),
                Vec2::new(3.4, -2.6),
            ];
            let tick = pts.map(|v| b.center() + v).to_vec();
            ui.painter()
                .line(tick, Stroke::new(1.5_f32, Color32::WHITE));
        }
        let gy = rect.center().y - g.size().y * 0.5;
        ui.painter()
            .galley_with_override_text_color(egui::pos2(rect.left() + 23.0, gy), g, fg);
    }
    let checked = *on;
    let enabled = resp.enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, checked, label));
    with_tip(resp, tip);
}

/// Labelled number box with up and down arrows. Returns the new value when it changes.
fn spinner(
    ui: &mut Ui,
    a: art::Art,
    label: &str,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    unit: &str,
) -> Option<f32> {
    let mut v = value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(68.0, ROW), Sense::hover());
        let ic = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 9.0, rect.center().y),
            Vec2::splat(15.0),
        );
        art::paint(ui.painter(), ic, a, text_primary(), word_blue());
        ui.painter().text(
            egui::pos2(rect.left() + 22.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(LABEL),
            text_primary(),
        );
        ui.spacing_mut().interact_size = Vec2::new(56.0, 20.0);
        ui.spacing_mut().button_padding = Vec2::new(6.0, 0.0);
        let style = ui.style_mut();
        style.drag_value_text_style = egui::TextStyle::Small;
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(LABEL));
        let states = &mut style.visuals.widgets;
        for w in [
            &mut states.inactive,
            &mut states.hovered,
            &mut states.active,
            &mut states.noninteractive,
        ] {
            w.corner_radius = CornerRadius::same(4);
        }
        ui.add(
            egui::DragValue::new(&mut v)
                .range(range.clone())
                .speed(step * 0.2)
                .max_decimals(1)
                .suffix(unit),
        );
        let (arrows, resp) = ui.allocate_exact_size(Vec2::new(16.0, 20.0), Sense::click());
        paint_chrome(ui, arrows, &resp, false);
        let up = arrows.center() - Vec2::new(0.0, 4.5);
        let s = Stroke::new(1.2_f32, text_secondary());
        ui.painter()
            .line_segment([up + Vec2::new(-3.0, 1.5), up + Vec2::new(0.0, -1.5)], s);
        ui.painter()
            .line_segment([up + Vec2::new(0.0, -1.5), up + Vec2::new(3.0, 1.5)], s);
        caret(
            ui.painter(),
            arrows.center() + Vec2::new(0.0, 4.5),
            text_secondary(),
        );
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            v += if p.y < arrows.center().y { step } else { -step };
        }
    });
    let v = v.clamp(*range.start(), *range.end());
    ((v - value).abs() > 0.001).then_some(v)
}

/// Letter over a bar of the current colour, opening a colour picker.
fn color_menu(
    ui: &mut Ui,
    letter: &'static str,
    bar: Color32,
    now: [u8; 3],
    none: &str,
    tip: &str,
) -> Option<u32> {
    let mut picked = None;
    drop(
        ui,
        tip,
        230.0,
        true,
        |ui, open| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(34.0, ROW), Sense::click());
            let fg = paint_chrome(ui, r.shrink2(Vec2::new(0.0, 0.5)), &resp, open);
            let c = egui::pos2(r.left() + 13.0, r.center().y);
            ui.painter().text(
                c - Vec2::new(0.0, 2.0),
                egui::Align2::CENTER_CENTER,
                letter,
                FontId::new(12.0, semibold_family()),
                fg,
            );
            let bar_r = egui::Rect::from_center_size(c + Vec2::new(0.0, 8.0), Vec2::new(16.0, 3.0));
            ui.painter().rect_filled(bar_r, 1.0, bar);
            caret(
                ui.painter(),
                egui::pos2(r.right() - 7.0, r.center().y),
                text_secondary(),
            );
            describe(resp, tip, open, tip)
        },
        |ui| {
            let mut hsva = crate::ui::kit_widgets::Hsva::from_rgb(now[0], now[1], now[2], 255);
            if crate::ui::kit_widgets::color_picker(ui, &mut hsva) {
                let c = hsva.to_color32();
                picked = Some(rgb_u32([c.r(), c.g(), c.b()]));
            }
            ui.add_space(6.0);
            swatches(ui, rgb_u32(now), none, &mut picked);
        },
    );
    picked
}

fn page_sheet(ui: &Ui, r: egui::Rect, on: bool) {
    let line = if on { word_blue() } else { border_subtle() };
    ui.painter().rect(
        r,
        CornerRadius::same(2),
        Color32::from_gray(252),
        Stroke::new(if on { 2.0_f32 } else { 1.0 }, line),
        egui::StrokeKind::Outside,
    );
}

// ---- header --------------------------------------------------------------------------------

/// Outlined button on the right of the tab strip; `solid` is Word's blue Share button.
pub(super) fn header_btn(
    ui: &mut Ui,
    a: art::Art,
    label: &str,
    menu: bool,
    on: bool,
    solid: bool,
    tip: &str,
) -> Response {
    let g = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(12.0, semibold_family()),
        text_primary(),
    );
    let text_w = if label.is_empty() {
        0.0
    } else {
        g.size().x + 6.0
    };
    let w = 34.0 + text_w + if menu { 12.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w.ceil(), 28.0), Sense::click());
    if ui.is_rect_visible(r) {
        let fg = if solid {
            let hov = crate::ui::motion::hover_fade(ui.ctx(), resp.id.with("hb"), resp.hovered());
            // The dark theme's blue is too light for a white label.
            let fill = if is_dark() {
                Color32::from_rgb(24, 90, 189)
            } else {
                word_blue()
            };
            ui.painter().rect_filled(
                r,
                CornerRadius::same(4),
                fill.lerp_to_gamma(Color32::WHITE, 0.10 * hov),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            Color32::WHITE
        } else {
            let fg = paint_chrome(ui, r, &resp, on);
            if !on {
                let line = Stroke::new(1.0_f32, text_muted().gamma_multiply(0.7));
                ui.painter()
                    .rect_stroke(r, CornerRadius::same(4), line, egui::StrokeKind::Inside);
            }
            fg
        };
        let ic = egui::Rect::from_center_size(
            egui::pos2(r.left() + 17.0, r.center().y),
            Vec2::splat(16.0),
        );
        art::paint(
            ui.painter(),
            ic,
            a,
            fg,
            if solid { fg } else { accent(on, fg) },
        );
        let gy = r.center().y - g.size().y * 0.5;
        ui.painter()
            .galley_with_override_text_color(egui::pos2(r.left() + 30.0, gy), g, fg);
        if menu {
            caret(ui.painter(), egui::pos2(r.right() - 11.0, r.center().y), fg);
        }
    }
    describe(resp, if label.is_empty() { tip } else { label }, on, tip)
}

pub(super) fn share_menu(ui: &mut Ui, compact: bool, acts: &mut Vec<Act>) {
    let label = if compact { "" } else { "Share" };
    drop(
        ui,
        "share",
        220.0,
        false,
        |ui, open| {
            header_btn(
                ui,
                art::SHARE,
                label,
                true,
                open,
                true,
                "Save a copy to share",
            )
        },
        |ui| {
            for (kind, label) in EXPORTS {
                if item(ui, label, false) {
                    acts.push(Act::Export(kind));
                }
            }
        },
    );
}

/// Editing / Reviewing / Viewing. Returns whether the document changed.
pub(super) fn mode_menu(
    ui: &mut Ui,
    compact: bool,
    s: &mut EditorSession,
    wd: &mut WordDocumentData,
) -> bool {
    let now = s.wc.editing_mode;
    let label = if compact { "" } else { now.label() };
    let mut changed = false;
    drop(
        ui,
        "mode",
        200.0,
        false,
        |ui, open| {
            header_btn(
                ui,
                art::PENCIL,
                label,
                true,
                open,
                false,
                "How edits are made",
            )
        },
        |ui| {
            for m in EditingMode::ALL {
                if item(ui, m.label(), now == m) && now != m {
                    s.wc.editing_mode = m;
                    wd.read_only = m == EditingMode::Viewing;
                    wd.track_changes = m == EditingMode::Reviewing;
                    changed = true;
                }
            }
        },
    );
    changed
}

/// The title bar's search field; opens the command palette.
pub(super) fn search_box(ui: &mut Ui, r: egui::Rect) -> bool {
    let resp = ui.allocate_rect(r, Sense::click());
    let hov = crate::ui::motion::hover_fade(ui.ctx(), resp.id.with("sb"), resp.hovered());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    let line = if resp.has_focus() {
        word_blue()
    } else {
        border_subtle()
    };
    ui.painter().rect(
        r,
        CornerRadius::same(4),
        fill_soft().gamma_multiply(0.7 + 0.3 * hov),
        Stroke::new(1.0_f32, line),
        egui::StrokeKind::Inside,
    );
    let ic =
        egui::Rect::from_center_size(egui::pos2(r.left() + 16.0, r.center().y), Vec2::splat(14.0));
    art::paint(
        ui.painter(),
        ic,
        art::FIND,
        text_secondary(),
        text_secondary(),
    );
    for (x, align, text) in [
        (r.left() + 30.0, egui::Align2::LEFT_CENTER, "Search"),
        (r.right() - 10.0, egui::Align2::RIGHT_CENTER, "Ctrl+K"),
    ] {
        ui.painter().text(
            egui::pos2(x, r.center().y),
            align,
            text,
            FontId::proportional(12.0),
            text_secondary(),
        );
    }
    describe(resp, "Search commands", false, "").clicked()
}

// ---- tabs ----------------------------------------------------------------------------------

pub(super) fn show(ui: &mut Ui, tab: usize, cx: &mut Cx<'_>) {
    match tab {
        0 => file(ui, cx),
        1 => home(ui, cx),
        2 => insert(ui, cx),
        3 => design(ui, cx),
        4 => layout(ui, cx),
        5 => references(ui, cx),
        6 => mailings(ui, cx),
        7 => review(ui, cx),
        _ => view(ui, cx),
    }
}

pub(super) const EXPORTS: [(&str, &str); 9] = [
    ("docx", "Word document (.docx)"),
    ("pdf", "PDF (.pdf)"),
    ("odt", "OpenDocument (.odt)"),
    ("epub", "EPUB book (.epub)"),
    ("html", "Web page (.html)"),
    ("md", "Markdown (.md)"),
    ("rtf", "Rich text (.rtf)"),
    ("txt", "Plain text (.txt)"),
    ("wordml", "Word 2003 XML (.xml)"),
];

fn file(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Document", |ui| {
        if big(ui, art::SAVE, "Save", false, "Save (Ctrl+S)") {
            cx.act(Act::Save);
        }
        if big(ui, art::PRINT, "Print", false, "Print (Ctrl+P)") {
            cx.act(Act::PrintDoc);
        }
        if big(
            ui,
            art::PAGE_SETUP,
            "Page\nSetup",
            false,
            "Page size, margins, headers and footers",
        ) {
            cx.command("pagesetup");
        }
        protect(ui, cx);
    });
    word_ribbon_group(ui, "Save a Copy As", |ui| {
        for col in EXPORTS.chunks(3) {
            column(ui, |ui| {
                for &(kind, label) in col {
                    if small(ui, art::BLANK, label, false, "Save a copy in this format") {
                        cx.act(Act::Export(kind));
                    }
                }
            });
        }
    });
    word_ribbon_group(ui, "Window", |ui| {
        if big(
            ui,
            art::NEW_WINDOW,
            "New\nWindow",
            false,
            "Open this document in a second window",
        ) {
            cx.act(Act::NewWindow);
        }
    });
    word_ribbon_group(ui, "Help", |ui| {
        if big(ui, art::HELP, "Help", false, "Help and frequent questions") {
            crate::ui::help_faqs::open();
        }
    });
}

fn protect(ui: &mut Ui, cx: &mut Cx<'_>) {
    let label = if cx.wd.read_only {
        "Stop\nProtection"
    } else {
        "Protect"
    };
    if big(
        ui,
        art::PROTECT,
        label,
        cx.wd.read_only,
        "Make the document read-only",
    ) {
        cx.wd.read_only = !cx.wd.read_only;
        cx.s.wc.editing_mode = if cx.wd.read_only {
            EditingMode::Viewing
        } else {
            EditingMode::Editing
        };
        cx.dirty = true;
    }
}

fn home(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Clipboard", |ui| {
        if big(
            ui,
            art::PASTE,
            "Paste",
            false,
            "Paste as plain text (Ctrl+Shift+V)",
        ) {
            cx.act(Act::PastePlain);
        }
        column(ui, |ui| {
            if icon(ui, art::CUT, false, "Cut (Ctrl+X)") {
                cx.act(Act::Cut);
            }
            if icon(ui, art::COPY, false, "Copy (Ctrl+C)") {
                cx.act(Act::Copy);
            }
            let armed = cx.s.wc.format_painter.is_some();
            if icon(ui, art::BRUSH, armed, "Format Painter") {
                cx.act(Act::FormatPainter);
            }
        });
    });
    font_group(ui, cx);
    paragraph_group(ui, cx);
    styles_group(ui, cx);
    word_ribbon_group(ui, "Editing", |ui| {
        column(ui, |ui| {
            let (find, replace) = (cx.s.find_open, cx.s.replace_open);
            if small(ui, art::FIND, "Find", find && !replace, "Find (Ctrl+F)") {
                cx.act(Act::Find);
            }
            if small(ui, art::REPLACE, "Replace", replace, "Replace (Ctrl+H)") {
                cx.act(Act::Replace);
            }
            let nav = cx.s.wc.show_nav_pane;
            if small(
                ui,
                art::REVIEW_PANE,
                "Navigate",
                nav,
                "Show the Navigation pane",
            ) {
                cx.s.wc.show_nav_pane = !nav;
            }
        });
    });
    word_ribbon_group(ui, "Voice", |ui| {
        let on = cx.dictating;
        let (a, label) = if on {
            (art::STOP, "Stop")
        } else {
            (art::MIC, "Dictate")
        };
        if big(ui, a, label, on, "Dictate (Ctrl+Shift+M)") {
            cx.act(Act::Dictate);
        }
    });
    word_ribbon_group(ui, "Editor", |ui| autocorrect(ui, "Editor"));
}

fn autocorrect(ui: &mut Ui, label: &str) {
    let mut opts = crate::engine::autocorrect::global_options();
    if big(
        ui,
        art::EDITOR,
        label,
        opts.enabled,
        "Correct spelling and grammar as you type",
    ) {
        opts.enabled = !opts.enabled;
        crate::engine::autocorrect::set_global_options(opts);
    }
}

fn font_group(ui: &mut Ui, cx: &mut Cx<'_>) {
    const SIZES: [(u8, &str); 14] = [
        (8, "8"),
        (9, "9"),
        (10, "10"),
        (11, "11"),
        (12, "12"),
        (14, "14"),
        (16, "16"),
        (18, "18"),
        (20, "20"),
        (24, "24"),
        (28, "28"),
        (36, "36"),
        (48, "48"),
        (72, "72"),
    ];
    let cur = cx.cur;
    let launched = word_ribbon_group_with(ui, "Font", Some("Font & Style panel"), |ui| {
        column(ui, |ui| {
            row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut font = if cur.font == 0 {
                    cx.meta.default_font
                } else {
                    cur.font
                };
                let name = FontBook::name_of(font);
                if word_ribbon_dropdown(
                    ui,
                    ("rb_font", cx.doc_id),
                    name,
                    &mut font,
                    &fonts(cx.fb),
                    134.0,
                    "Font",
                ) {
                    cx.act(Act::Font(font));
                }
                let mut size = if cur.size_pt == 0 {
                    cx.meta.default_size_pt
                } else {
                    cur.size_pt
                };
                let label = size.to_string();
                if word_ribbon_dropdown(
                    ui,
                    ("rb_size", cx.doc_id),
                    &label,
                    &mut size,
                    &SIZES,
                    54.0,
                    "Font size",
                ) {
                    cx.act(Act::Size(size));
                }
            });
            row(ui, |ui| {
                for (kind, flag, tip) in [
                    (0, BOLD, "Bold (Ctrl+B)"),
                    (1, ITALIC, "Italic (Ctrl+I)"),
                    (2, UNDERLINE, "Underline (Ctrl+U)"),
                    (3, STRIKE, "Strikethrough"),
                    (4, SUB, "Subscript"),
                    (5, SUPER, "Superscript"),
                ] {
                    if glyph_btn(ui, kind, cur.has(flag), tip).clicked() {
                        cx.act(Act::Toggle(flag));
                    }
                }
                if icon(ui, art::CLEAR_FMT, false, "Clear all formatting") {
                    cx.act(Act::ClearFormat);
                }
            });
            row(ui, |ui| {
                let (bar, now) = if cur.bg == 0 {
                    (Color32::YELLOW, [255, 235, 59])
                } else {
                    (rgb_c32(u32_rgb(cur.bg)), u32_rgb(cur.bg))
                };
                if let Some(c) = color_menu(ui, "ab", bar, now, "No color", "Text highlight color")
                {
                    cx.act(Act::Highlight(c));
                }
                let (bar, now) = if cur.color == 0 {
                    (text_primary(), [24, 24, 28])
                } else {
                    (rgb_c32(u32_rgb(cur.color)), u32_rgb(cur.color))
                };
                if let Some(c) = color_menu(ui, "A", bar, now, "Automatic", "Font color") {
                    cx.act(Act::Color(c));
                }
                icon_menu(ui, art::CASE, "Change case", |ui| {
                    for (m, label) in [
                        (3u8, "Sentence case"),
                        (1, "lowercase"),
                        (0, "UPPERCASE"),
                        (2, "Capitalize Each Word"),
                        (4, "tOGGLE cASE"),
                    ] {
                        if item(ui, label, false) {
                            cx.act(Act::ChangeCase(m));
                        }
                    }
                });
                if icon(ui, art::GROW, false, "Grow font") {
                    cx.act(Act::SizeDelta(1));
                }
                if icon(ui, art::SHRINK, false, "Shrink font") {
                    cx.act(Act::SizeDelta(-1));
                }
            });
        });
    });
    if let Some(r) = launched {
        if r.clicked() {
            cx.s.panel_open = !cx.s.panel_open;
        }
        cx.text_btn = Some(r);
    }
}

fn fonts(fb: &FontBook) -> Vec<(u8, &'static str)> {
    CATALOG
        .iter()
        .filter(|(id, _, _)| fb.available(*id) || *id == 1)
        .map(|&(id, name, _)| (id, name))
        .collect()
}

fn paragraph_group(ui: &mut Ui, cx: &mut Cx<'_>) {
    let launched =
        word_ribbon_group_with(ui, "Paragraph", Some("Paragraph and tab settings"), |ui| {
            column(ui, |ui| {
                row(ui, |ui| {
                    if icon(ui, art::BULLETS, false, "Bullets") {
                        cx.act(Act::Bullet);
                    }
                    if icon(ui, art::NUMBERS, false, "Numbering") {
                        cx.act(Act::Number);
                    }
                    icon_menu(ui, art::OUTLINE, "Number format", |ui| {
                        for sc in ListScheme::ALL {
                            if item(ui, sc.label(), cx.s.wc.list_scheme == sc) {
                                cx.s.wc.list_scheme = sc;
                                cx.act(Act::Number);
                            }
                        }
                    });
                    if icon(ui, art::CHECKS, false, "Checklist") {
                        cx.act(Act::Check);
                    }
                    if icon(ui, art::OUTDENT, false, "Decrease indent") {
                        cx.act(Act::Outdent);
                    }
                    if icon(ui, art::INDENT, false, "Increase indent") {
                        cx.act(Act::Indent);
                    }
                });
                row(ui, |ui| {
                    use crate::ui::icons::IconKind as I;
                    let now = cx.props().and_then(|p| p.align).unwrap_or(cx.meta.align);
                    for (v, ic, tip) in [
                        (0u8, I::AlignLeft, "Align left (Ctrl+L)"),
                        (1, I::AlignCenter, "Center (Ctrl+E)"),
                        (2, I::AlignRight, "Align right (Ctrl+R)"),
                        (3, I::AlignJustify, "Justify"),
                    ] {
                        if ribbon_icon(ui, ic, now == v, tip).clicked() {
                            cx.act(Act::Align(v));
                        }
                    }
                    icon_menu(ui, art::LINE_SPACING, "Line and paragraph spacing", |ui| {
                        line_spacing(ui, cx)
                    });
                });
                row(ui, |ui| {
                    let shade = cx.props().map_or(0, |p| p.shade);
                    let (bar, now) = if shade == 0 {
                        (border_subtle(), [255, 242, 204])
                    } else {
                        (rgb_c32(u32_rgb(shade)), u32_rgb(shade))
                    };
                    if let Some(c) = color_menu(ui, "¶", bar, now, "No color", "Shading") {
                        cx.edit_props(|p| p.shade = c);
                    }
                    let borders = cx.props().map_or(0, |p| p.borders);
                    icon_menu(ui, art::BORDERS, "Borders", |ui| {
                        for (bits, label) in [
                            (2u8, "Bottom border"),
                            (1, "Top border"),
                            (4, "Left border"),
                            (8, "Right border"),
                        ] {
                            if item(ui, label, borders & bits != 0) {
                                cx.edit_props(|p| p.borders ^= bits);
                            }
                        }
                        if item(ui, "Outside borders", borders == 15) {
                            cx.edit_props(|p| p.borders = 15);
                        }
                        if item(ui, "No border", borders == 0) {
                            cx.edit_props(|p| p.borders = 0);
                        }
                    });
                    icon_menu(ui, art::SORT, "Sort lines", |ui| {
                        if item(ui, "A to Z", false) {
                            cx.act(Act::SortAlpha(true));
                        }
                        if item(ui, "Z to A", false) {
                            cx.act(Act::SortAlpha(false));
                        }
                    });
                    let marks = cx.s.wc.show_invisibles;
                    if icon(ui, art::MARKS, marks, "Show formatting marks") {
                        cx.s.wc.show_invisibles = !marks;
                    }
                });
            });
        });
    if launched.is_some_and(|r| r.clicked()) {
        cx.toggle_drawer(WordDrawer::Paragraph);
    }
}

fn line_spacing(ui: &mut Ui, cx: &mut Cx<'_>) {
    for (label, v) in [
        ("1.0", 1.0f32),
        ("1.15", 1.15),
        ("1.5", 1.5),
        ("2.0", 2.0),
        ("2.5", 2.5),
        ("3.0", 3.0),
    ] {
        if item(ui, label, (cx.meta.line_spacing - v).abs() < 0.04) {
            cx.act(Act::Spacing(v));
        }
    }
    let before = cx.props().map_or(0.0, |p| p.space_before_pt);
    let after = cx
        .props()
        .and_then(|p| p.space_after_pt)
        .unwrap_or(cx.setup.para_after_pt);
    let label = if before > 0.0 {
        "Remove space before paragraph"
    } else {
        "Add space before paragraph"
    };
    if item(ui, label, false) {
        cx.edit_props(|p| p.space_before_pt = if before > 0.0 { 0.0 } else { 12.0 });
    }
    let label = if after > 0.0 {
        "Remove space after paragraph"
    } else {
        "Add space after paragraph"
    };
    if item(ui, label, false) {
        cx.edit_props(|p| p.space_after_pt = Some(if after > 0.0 { 0.0 } else { 8.0 }));
    }
}

const STYLES: [(&str, ParaStyle, f32); 7] = [
    ("Normal", ParaStyle::Normal, 12.0),
    ("Heading 1", ParaStyle::Heading(1), 15.0),
    ("Heading 2", ParaStyle::Heading(2), 13.5),
    ("Heading 3", ParaStyle::Heading(3), 12.5),
    ("Title", ParaStyle::Title, 17.0),
    ("Quote", ParaStyle::Quote, 12.0),
    ("Code", ParaStyle::Code, 11.0),
];

fn styles_group(ui: &mut Ui, cx: &mut Cx<'_>) {
    const CARD_W: f32 = 74.0;
    // Everything else on the tab, with its separators.
    const OTHER_GROUPS: f32 = 800.0;
    let fit = ((cx.width - OTHER_GROUPS) / (CARD_W + 5.0))
        .floor()
        .max(0.0) as usize;
    let fit = fit.min(STYLES.len());
    let ink = theme_ink(cx.wd.theme);
    let level = match cx.wd.blocks.get(cx.s.wc.active_block_idx) {
        Some(b @ DocBlock::Paragraph { .. }) => b.heading_level(),
        _ => 0,
    };
    let is_on = |p: ParaStyle| match p {
        ParaStyle::Heading(n) => level == n,
        ParaStyle::Title => level == 4,
        _ => false,
    };
    word_ribbon_group(ui, "Styles", |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if fit >= 2 {
            for (label, style, size) in &STYLES[..fit] {
                if style_card(
                    ui,
                    Vec2::new(CARD_W, 62.0),
                    label,
                    *style,
                    *size,
                    ink,
                    is_on(*style),
                ) {
                    cx.act(Act::Preset(*style));
                }
            }
        }
        if fit < STYLES.len() {
            drop(
                ui,
                "all_styles",
                244.0,
                false,
                |ui, open| {
                    if fit >= 2 {
                        let (r, resp) =
                            ui.allocate_exact_size(Vec2::new(18.0, 62.0), Sense::click());
                        let fg = paint_chrome(ui, r, &resp, open);
                        caret(ui.painter(), r.center(), fg);
                        describe(resp, "More styles", open, "More styles")
                    } else {
                        big_btn(
                            ui,
                            art::QUICK_PARTS,
                            "Styles",
                            true,
                            open,
                            "Paragraph styles",
                        )
                    }
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                        for (label, style, size) in &STYLES {
                            if style_card(
                                ui,
                                Vec2::new(76.0, 62.0),
                                label,
                                *style,
                                *size,
                                ink,
                                is_on(*style),
                            ) {
                                cx.act(Act::Preset(*style));
                            }
                        }
                    });
                },
            );
        }
    });
}

/// Theme heading colour, dark enough to read on the white cards.
fn theme_ink(theme: DocTheme) -> Color32 {
    let (h, _) = theme.colors();
    rgb_c32([h[0], h[1], h[2]])
}

fn style_card(
    ui: &mut Ui,
    size: Vec2,
    label: &str,
    style: ParaStyle,
    pt: f32,
    ink: Color32,
    on: bool,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    page_sheet(ui, r.shrink(2.0), on || resp.hovered() || resp.has_focus());
    let heading = matches!(style, ParaStyle::Heading(_) | ParaStyle::Title);
    let family = match style {
        ParaStyle::Code => mono_family(),
        _ if heading => semibold_family(),
        _ => egui::FontFamily::Proportional,
    };
    let col = match style {
        ParaStyle::Quote => Color32::from_gray(110),
        _ if heading => ink,
        _ => Color32::from_gray(30),
    };
    let p = ui.painter().with_clip_rect(r.shrink(3.0));
    p.text(
        egui::pos2(r.center().x, r.top() + 24.0),
        egui::Align2::CENTER_CENTER,
        "AaBbCc",
        FontId::new(pt, family),
        col,
    );
    p.text(
        egui::pos2(r.center().x, r.bottom() - 13.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.5),
        Color32::from_gray(70),
    );
    describe(resp, label, on, "").clicked()
}

fn page_break(cx: &mut Cx<'_>) {
    cx.insert_block(|id| DocBlock::PageBreak { id });
}

fn insert(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Pages", |ui| {
        column(ui, |ui| {
            if small(ui, art::COVER, "Cover Page", false, "Insert a cover page") {
                let date = chrono::Local::now().format("%B %-d, %Y");
                cx.act(Act::Insert(format!(
                    "# Document Title\nSubtitle\n\nAuthor · {date}\n\n────────────────────────────────────────\n\n"
                )));
            }
            if small(ui, art::BLANK, "Blank Page", false, "Insert an empty page") {
                page_break(cx);
                cx.insert_block(|id| DocBlock::Paragraph {
                    id,
                    text: String::new(),
                    runs: Vec::new(),
                    props: ParaProps::default(),
                });
                page_break(cx);
            }
            if small(
                ui,
                art::PAGE_BREAK,
                "Page Break",
                false,
                "Start a new page (Ctrl+Enter)",
            ) {
                page_break(cx);
            }
        });
    });
    word_ribbon_group(ui, "Tables", |ui| {
        if let Some((rows, cols)) =
            word_table_grid_picker(ui, ("rb_tbl_grid", cx.doc_id), |ui, open| {
                big_btn(ui, art::TABLE, "Table", true, open, "Insert a table")
            })
        {
            cx.act(Act::InsertGridTable(rows, cols));
        }
    });
    word_ribbon_group(ui, "Illustrations", |ui| {
        if big(
            ui,
            art::PICTURE,
            "Pictures",
            false,
            "Insert a picture from this computer",
        ) {
            cx.act(Act::InsertImage);
        }
        column(ui, |ui| {
            if small(
                ui,
                art::SMARTART,
                "SmartArt",
                false,
                "Process, cycle, hierarchy or matrix diagram",
            ) {
                cx.act(Act::InsertSmartArt);
            }
            if small(ui, art::CHART, "Chart", false, "Bar, line or pie chart") {
                cx.act(Act::InsertChart);
            }
            small_menu(ui, art::CHECKS, "Form", "Fillable form controls", |ui| {
                for (k, label) in [
                    (0u8, "Checkbox"),
                    (1, "Drop-down list"),
                    (2, "Date picker"),
                    (3, "Text field"),
                ] {
                    if item(ui, label, false) {
                        cx.act(Act::InsertFormControl(k));
                    }
                }
            });
        });
    });
    word_ribbon_group(ui, "Links", |ui| {
        column(ui, |ui| {
            if small(ui, art::LINK, "Link", false, "Insert a link") {
                cx.act(Act::Insert("[Link text](https://)".into()));
            }
            if small(ui, art::BOOKMARK, "Bookmark", false, "Insert a bookmark") {
                cx.act(Act::Insert("[#section-anchor]".into()));
            }
            cross_reference(ui, cx);
        });
    });
    word_ribbon_group(ui, "Comments", |ui| new_comment(ui, cx, "Comment"));
    word_ribbon_group(ui, "Header & Footer", |ui| {
        column(ui, |ui| {
            let open = cx.s.wc.hf_editor_open;
            if small(ui, art::HEADER, "Header", open, "Edit the header") {
                cx.s.wc.hf_editor_open = !open;
            }
            if small(ui, art::FOOTER, "Footer", open, "Edit the footer") {
                cx.s.wc.hf_editor_open = !open;
            }
            small_menu(ui, art::PAGE_NUM, "Page Number", "Number the pages", |ui| {
                let field = "Page {page} of {pages}";
                let add = |slot: &mut String| {
                    if !slot.contains("{page}") {
                        if !slot.is_empty() {
                            slot.push_str("  ·  ");
                        }
                        slot.push_str(field);
                    }
                };
                if item(ui, "Top of page", cx.setup.header.contains("{page}")) {
                    add(&mut cx.setup.header);
                    cx.dirty = true;
                }
                if item(ui, "Bottom of page", cx.setup.footer.contains("{page}")) {
                    add(&mut cx.setup.footer);
                    cx.dirty = true;
                }
                if item(ui, "Remove page numbers", false) {
                    for slot in [&mut cx.setup.header, &mut cx.setup.footer] {
                        *slot = slot
                            .replace(field, "")
                            .trim_end_matches([' ', '·'])
                            .to_owned();
                    }
                    cx.dirty = true;
                }
            });
        });
    });
    word_ribbon_group(ui, "Text", |ui| {
        column(ui, |ui| {
            if small(ui, art::TEXT_BOX, "Callout", false, "Insert a callout") {
                cx.act(Act::Insert("\n> Note: ".into()));
            }
            if small(ui, art::WORDART, "WordArt", false, "Insert decorative text") {
                cx.act(Act::InsertWordArt);
            }
            if small(
                ui,
                art::DROP_CAP,
                "Drop Cap",
                false,
                "Enlarge the paragraph's first letter",
            ) {
                cx.act(Act::DropCap);
            }
        });
        column(ui, |ui| {
            let now = chrono::Local::now();
            if small(
                ui,
                art::SIGNATURE,
                "Signature Line",
                false,
                "Insert a signature line",
            ) {
                cx.act(Act::Insert(format!(
                    "\n\n____________________________\nSignature · {}\n",
                    now.format("%Y-%m-%d")
                )));
            }
            small_menu(
                ui,
                art::DATE,
                "Date & Time",
                "Insert the current date or time",
                |ui| {
                    for f in [
                        "%B %-d, %Y",
                        "%-d %B %Y",
                        "%Y-%m-%d",
                        "%A, %-d %B %Y",
                        "%H:%M",
                        "%B %-d, %Y · %H:%M",
                    ] {
                        let text = now.format(f).to_string();
                        if item(ui, &text, false) {
                            cx.act(Act::Insert(text));
                        }
                    }
                },
            );
        });
    });
    word_ribbon_group(ui, "Symbols", |ui| {
        if big(ui, art::EQUATION, "Equation", false, "Insert an equation") {
            cx.act(Act::InsertEquation);
        }
        big_menu(ui, art::SYMBOL, "Symbol", "Insert a symbol", |ui| {
            ui.horizontal_wrapped(|ui| {
                for &(sym, tip) in QUICK_SYMBOLS {
                    if word_chip(ui, sym, false).on_hover_text(tip).clicked() {
                        cx.act(Act::Insert(sym.to_owned()));
                    }
                }
            });
        });
    });
}

fn cross_reference(ui: &mut Ui, cx: &mut Cx<'_>) {
    let on = cx.s.wc.drawer == WordDrawer::CrossRef;
    if small(
        ui,
        art::CROSSREF,
        "Cross-reference",
        on,
        "Refer to a heading, bookmark, table or figure",
    ) {
        cx.toggle_drawer(WordDrawer::CrossRef);
    }
}

fn new_comment(ui: &mut Ui, cx: &mut Cx<'_>, label: &str) {
    if big(ui, art::COMMENT, label, false, "Comment on the selection") {
        cx.s.wc.drawer = WordDrawer::Comments;
    }
}

fn design(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Document Formatting", |ui| {
        big_menu(ui, art::THEMES, "Themes", "Document colors", |ui| {
            for th in DocTheme::ALL {
                let y = ui.cursor().top() + 14.0;
                let right = ui.max_rect().right();
                if item(ui, th.label(), cx.wd.theme == th) {
                    cx.wd.theme = th;
                    cx.dirty = true;
                }
                let (a, b) = th.colors();
                for (i, c) in [a, b].into_iter().enumerate() {
                    let at = egui::pos2(right - 34.0 + i as f32 * 17.0, y);
                    ui.painter()
                        .circle_filled(at, 6.0, rgb_c32([c[0], c[1], c[2]]));
                }
            }
        });
        let ink = theme_ink(cx.wd.theme);
        ui.spacing_mut().item_spacing.x = 7.0;
        for set in DocStyleSet::ALL {
            let (size, line, after, margins) = set.defaults();
            if style_set_card(ui, set.label(), line, after, cx.wd.style_set == set, ink) {
                cx.wd.style_set = set;
                cx.act(Act::Spacing(line));
                cx.act(Act::DefaultSize(size));
                cx.setup.para_after_pt = after;
                cx.setup.margins_mm = margins;
                cx.dirty = true;
            }
        }
        ui.spacing_mut().item_spacing.x = 4.0;
        column(ui, |ui| {
            let list = fonts(cx.fb);
            small_menu(
                ui,
                art::CASE,
                "Fonts",
                "Font for all text without its own",
                |ui| {
                    for &(id, name) in &list {
                        if item(ui, name, cx.meta.default_font == id) {
                            cx.act(Act::DefaultFont(id));
                        }
                    }
                },
            );
            small_menu(
                ui,
                art::LINE_SPACING,
                "Paragraph Spacing",
                "Spacing for the whole document",
                |ui| {
                    for (label, line, after) in [
                        ("No paragraph space", 1.0f32, 0.0f32),
                        ("Compact", 1.0, 4.0),
                        ("Tight", 1.15, 6.0),
                        ("Open", 1.15, 10.0),
                        ("Relaxed", 1.5, 6.0),
                        ("Double", 2.0, 8.0),
                    ] {
                        let on = (cx.meta.line_spacing - line).abs() < 0.04
                            && (cx.setup.para_after_pt - after).abs() < 0.1;
                        if item(ui, label, on) {
                            cx.act(Act::Spacing(line));
                            cx.setup.para_after_pt = after;
                            cx.dirty = true;
                        }
                    }
                },
            );
        });
    });
    word_ribbon_group(ui, "Page Background", |ui| {
        let mark = !cx.setup.watermark.is_empty();
        drop(
            ui,
            "watermark",
            200.0,
            true,
            |ui, open| {
                big_btn(
                    ui,
                    art::WATERMARK,
                    "Watermark",
                    true,
                    open || mark,
                    "Text behind every page",
                )
            },
            |ui| {
                for (label, val) in [
                    ("No watermark", ""),
                    ("Draft", "DRAFT"),
                    ("Confidential", "CONFIDENTIAL"),
                    ("Sample", "SAMPLE"),
                ] {
                    if item(ui, label, cx.setup.watermark == val) {
                        val.clone_into(&mut cx.setup.watermark);
                        cx.dirty = true;
                    }
                }
                ui.add_space(4.0);
                cx.dirty |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut cx.setup.watermark)
                            .hint_text("Custom text")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
            },
        );
        big_menu(ui, art::PAGE_COLOR, "Page\nColor", "Paper color", |ui| {
            for (v, label) in [(0u8, "White"), (1, "Warm cream"), (2, "Dark slate")] {
                if item(ui, label, cx.meta.paper == v) {
                    cx.act(Act::Paper(v));
                }
            }
        });
        big_menu(
            ui,
            art::PAGE_BORDER,
            "Page\nBorders",
            "Line around every page",
            |ui| {
                for (v, label) in [
                    (0u8, "No border"),
                    (1, "Hairline"),
                    (2, "Box"),
                    (3, "Double"),
                ] {
                    if item(ui, label, cx.setup.page_border == v) {
                        cx.setup.page_border = v;
                        cx.dirty = true;
                    }
                }
            },
        );
    });
}

/// Miniature page showing a style set's title, heading and spacing.
fn style_set_card(ui: &mut Ui, label: &str, line: f32, after: f32, on: bool, ink: Color32) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(78.0, GROUP_BODY_H), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let page = r.shrink(2.0);
    page_sheet(ui, page, on || resp.hovered() || resp.has_focus());
    let p = ui.painter().with_clip_rect(page);
    let x = page.left() + 6.0;
    p.text(
        egui::pos2(x, page.top() + 11.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::new(12.0, semibold_family()),
        ink,
    );
    p.text(
        egui::pos2(x, page.top() + 25.0),
        egui::Align2::LEFT_CENTER,
        "Heading 1",
        FontId::new(9.0, semibold_family()),
        ink,
    );
    let grey = Stroke::new(1.0_f32, Color32::from_gray(150));
    let mut y = page.top() + 34.0;
    for i in 0..10 {
        if y > page.bottom() - 4.0 {
            break;
        }
        let short = i % 3 == 2;
        let right = page.right() - if short { 26.0 } else { 6.0 };
        p.hline(x..=right, y, grey);
        y += 4.0 * line + if short { after * 0.35 } else { 0.0 };
    }
    describe(resp, label, on, "Apply this style set to the document").clicked()
}

fn layout(ui: &mut Ui, cx: &mut Cx<'_>) {
    let launched = word_ribbon_group_with(ui, "Page Setup", Some("All page settings"), |ui| {
        big_menu(ui, art::MARGINS, "Margins", "Page margins", |ui| {
            for (label, m) in [
                ("Normal", [25.4f32; 4]),
                ("Narrow", [12.7; 4]),
                ("Moderate", [25.4, 19.1, 25.4, 19.1]),
                ("Wide", [25.4, 50.8, 25.4, 50.8]),
            ] {
                let on = cx
                    .setup
                    .margins_mm
                    .iter()
                    .zip(m)
                    .all(|(a, b)| (a - b).abs() < 0.5);
                if item(ui, label, on) {
                    cx.setup.margins_mm = m;
                    cx.dirty = true;
                }
            }
        });
        big_menu(
            ui,
            art::ORIENTATION,
            "Orientation",
            "Portrait or landscape",
            |ui| {
                for (v, label) in [(false, "Portrait"), (true, "Landscape")] {
                    if item(ui, label, cx.setup.landscape == v) {
                        cx.setup.landscape = v;
                        cx.dirty = true;
                    }
                }
            },
        );
        big_menu(ui, art::SIZE, "Size", "Paper size", |ui| {
            for (i, name) in crate::engine::pagesetup::SIZE_NAMES.iter().enumerate() {
                if item(ui, name, usize::from(cx.setup.size) == i) {
                    cx.setup.size = i as u8;
                    cx.dirty = true;
                }
            }
        });
        big_menu(ui, art::COLUMNS, "Columns", "Text columns", |ui| {
            for (n, label) in [(1u8, "One"), (2, "Two"), (3, "Three")] {
                if item(ui, label, cx.setup.columns() == n) {
                    cx.setup.columns = n;
                    cx.dirty = true;
                }
            }
        });
        column(ui, |ui| {
            small_menu(
                ui,
                art::PAGE_BREAK,
                "Breaks",
                "Page and section breaks",
                |ui| {
                    if item(ui, "Page break", false) {
                        page_break(cx);
                    }
                    for (label, next_page, landscape, columns) in [
                        ("Section: next page", true, None, None),
                        ("Section: landscape page", true, Some(true), None),
                        ("Section: two columns", false, None, Some(2)),
                    ] {
                        if item(ui, label, false) {
                            cx.insert_block(|id| DocBlock::SectionBreak {
                                id,
                                next_page,
                                landscape,
                                columns,
                            });
                        }
                    }
                },
            );
            if small(
                ui,
                art::NUMBERS,
                "Line Numbers",
                cx.setup.line_numbers,
                "Number the lines",
            ) {
                cx.setup.line_numbers = !cx.setup.line_numbers;
                cx.dirty = true;
            }
            let tip = "Applies in Word and web exports; the editor itself does not split words";
            if small(ui, art::HYPHEN, "Hyphenation", cx.setup.hyphenation, tip) {
                cx.setup.hyphenation = !cx.setup.hyphenation;
                cx.dirty = true;
            }
        });
    });
    if launched.is_some_and(|r| r.clicked()) {
        cx.command("pagesetup");
    }
    let launched =
        word_ribbon_group_with(ui, "Paragraph", Some("Paragraph and tab settings"), |ui| {
            let p = cx.props().cloned();
            ui.add_enabled_ui(p.is_some(), |ui| {
                let p = p.unwrap_or_default();
                let after = p.space_after_pt.unwrap_or(cx.setup.para_after_pt);
                ui.spacing_mut().item_spacing.x = 10.0;
                column(ui, |ui| {
                    heading(ui, "Indent");
                    if let Some(v) = spinner(
                        ui,
                        art::INDENT,
                        "Left",
                        p.indent_left_mm / 10.0,
                        0.0..=10.0,
                        0.5,
                        " cm",
                    ) {
                        cx.edit_props(|p| p.indent_left_mm = v * 10.0);
                    }
                    if let Some(v) = spinner(
                        ui,
                        art::OUTDENT,
                        "Right",
                        p.indent_right_mm / 10.0,
                        0.0..=10.0,
                        0.5,
                        " cm",
                    ) {
                        cx.edit_props(|p| p.indent_right_mm = v * 10.0);
                    }
                });
                column(ui, |ui| {
                    heading(ui, "Spacing");
                    if let Some(v) = spinner(
                        ui,
                        art::SPACE_BEFORE,
                        "Before",
                        p.space_before_pt,
                        0.0..=48.0,
                        6.0,
                        " pt",
                    ) {
                        cx.edit_props(|p| p.space_before_pt = v);
                    }
                    if let Some(v) =
                        spinner(ui, art::SPACE_AFTER, "After", after, 0.0..=48.0, 6.0, " pt")
                    {
                        cx.edit_props(|p| p.space_after_pt = Some(v));
                    }
                });
            });
        });
    if launched.is_some_and(|r| r.clicked()) {
        cx.toggle_drawer(WordDrawer::Paragraph);
    }
    word_ribbon_group(ui, "Pagination", |ui| {
        column(ui, |ui| {
            if small(
                ui,
                art::KEEP_LINES,
                "Widow Control",
                cx.setup.widow_orphan,
                "Never leave a single line on a page",
            ) {
                cx.setup.widow_orphan = !cx.setup.widow_orphan;
                cx.dirty = true;
            }
            let p = cx.props().cloned();
            ui.add_enabled_ui(p.is_some(), |ui| {
                column(ui, |ui| {
                    let p = p.unwrap_or_default();
                    if small(
                        ui,
                        art::LINK,
                        "Keep with Next",
                        p.keep_with_next,
                        "Stay on the next paragraph's page",
                    ) {
                        cx.edit_props(|p| p.keep_with_next = !p.keep_with_next);
                    }
                    if small(
                        ui,
                        art::PAGE_BREAK,
                        "Page Break Before",
                        p.page_break_before,
                        "Start this paragraph on a new page",
                    ) {
                        cx.edit_props(|p| p.page_break_before = !p.page_break_before);
                    }
                });
            });
        });
    });
    arrange(ui, cx);
}

fn heading(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(70.0, ROW), Sense::hover());
    ui.painter().text(
        r.left_center() + Vec2::new(2.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(LABEL),
        text_secondary(),
    );
}

/// Commands for the selected picture; disabled, as in Word, when none is selected.
fn arrange(ui: &mut Ui, cx: &mut Cx<'_>) {
    let bi = cx.s.wc.active_block_idx;
    let picture = match cx.wd.blocks.get(bi) {
        Some(DocBlock::Image {
            wrap,
            align,
            width_pct,
            ..
        }) => Some((*wrap, *align, *width_pct)),
        _ => None,
    };
    let (mut wrap, mut align, mut width) = picture.unwrap_or_default();
    word_ribbon_group(ui, "Arrange", |ui| {
        ui.add_enabled_ui(picture.is_some(), |ui| {
            big_menu(
                ui,
                art::WRAP,
                "Wrap\nText",
                "Select a picture, then choose how text flows round it",
                |ui| {
                    for (v, label) in [
                        (ImageWrap::Inline, "In line with text"),
                        (ImageWrap::FloatLeft, "Picture left, text right"),
                        (ImageWrap::FloatRight, "Picture right, text left"),
                    ] {
                        if item(ui, label, wrap == v) {
                            wrap = v;
                        }
                    }
                },
            );
            column(ui, |ui| {
                small_menu(ui, art::OBJ_ALIGN, "Align", "Picture alignment", |ui| {
                    for (v, label) in [(0u8, "Left"), (1, "Center"), (2, "Right")] {
                        if item(ui, label, align == v) {
                            align = v;
                        }
                    }
                });
                small_menu(ui, art::SIZE, "Size", "Picture width", |ui| {
                    for v in [0.25f32, 0.5, 0.72, 1.0] {
                        if item(
                            ui,
                            &format!("{:.0}% of text width", v * 100.0),
                            (width - v).abs() < 0.01,
                        ) {
                            width = v;
                        }
                    }
                });
            });
        });
    });
    if picture.is_some_and(|p| p != (wrap, align, width)) {
        cx.s.wc.push_block_undo(&cx.wd.blocks);
        if let Some(DocBlock::Image {
            wrap: w,
            align: a,
            width_pct: p,
            ..
        }) = cx.wd.blocks.get_mut(bi)
        {
            (*w, *a, *p) = (wrap, align, width);
            cx.dirty = true;
        }
    }
}

fn references(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Table of Contents", |ui| {
        if big(
            ui,
            art::TOC,
            "Table of\nContents",
            false,
            "Insert a table of contents from the headings",
        ) {
            cx.command("toc");
        }
        column(ui, |ui| {
            small_menu(
                ui,
                art::ADD_TEXT,
                "Add Text",
                "Level of this paragraph in the contents",
                |ui| {
                    for (label, st) in [
                        ("Do not show in contents", ParaStyle::Normal),
                        ("Level 1", ParaStyle::Heading(1)),
                        ("Level 2", ParaStyle::Heading(2)),
                        ("Level 3", ParaStyle::Heading(3)),
                    ] {
                        if item(ui, label, false) {
                            cx.act(Act::Preset(st));
                        }
                    }
                },
            );
            if small(
                ui,
                art::UPDATE,
                "Update Table",
                false,
                "Rebuild the table of contents",
            ) {
                cx.command("toc");
            }
        });
    });
    word_ribbon_group(ui, "Footnotes", |ui| {
        if big(
            ui,
            art::FOOTNOTE,
            "Insert\nFootnote",
            false,
            "Insert a footnote",
        ) {
            cx.command("footnote");
        }
        column(ui, |ui| {
            if small(
                ui,
                art::ENDNOTE,
                "Insert Endnote",
                false,
                "Insert an endnote",
            ) {
                cx.command("endnote");
            }
            let is_note = |t: &str| t.trim_start().starts_with("[^") && t.contains("]:");
            if small(
                ui,
                art::NEXT,
                "Next Footnote",
                false,
                "Go to the next note mark",
            ) {
                cx.go_to_next(|t| t.contains("[^") && !is_note(t));
            }
            if small(
                ui,
                art::LIST_DOC,
                "Show Notes",
                false,
                "Go to the note text",
            ) {
                cx.go_to_next(is_note);
            }
        });
    });
    word_ribbon_group(ui, "Citations & Bibliography", |ui| {
        let style = cx.wd.citation_style;
        big_menu(
            ui,
            art::CITATION,
            "Insert\nCitation",
            "Cite a source",
            |ui| {
                for (i, src) in cx.wd.sources.iter().enumerate() {
                    let name = format!("{} ({})", src.author, src.year);
                    if item(ui, &name, false) {
                        cx.acts
                            .push(Act::Insert(format!(" {}", src.format_inline(style, i + 1))));
                    }
                }
                if item(ui, "Add new source…", false) {
                    cx.s.wc.drawer = WordDrawer::Sources;
                }
            },
        );
        column(ui, |ui| {
            let on = cx.s.wc.drawer == WordDrawer::Sources;
            if small(
                ui,
                art::SOURCES,
                "Manage Sources",
                on,
                "Edit the source list",
            ) {
                cx.toggle_drawer(WordDrawer::Sources);
            }
            let styles = CitationStyle::ALL.map(|st| (st, st.label()));
            if word_ribbon_dropdown(
                ui,
                ("rb_cite", cx.doc_id),
                style.label(),
                &mut cx.wd.citation_style,
                &styles,
                116.0,
                "Citation style",
            ) {
                cx.dirty = true;
            }
            if small(
                ui,
                art::BIBLIO,
                "Bibliography",
                false,
                "Insert the list of sources",
            ) {
                let text = format_bibliography(&cx.wd.sources, style);
                if text.is_empty() {
                    cx.s.wc.drawer = WordDrawer::Sources;
                } else {
                    cx.act(Act::Insert(text));
                }
            }
        });
    });
    word_ribbon_group(ui, "Captions", |ui| {
        big_menu(
            ui,
            art::CAPTION,
            "Insert\nCaption",
            "Number a figure, table or equation",
            |ui| {
                for kind in ["Figure", "Table", "Equation"] {
                    if item(ui, kind, false) {
                        let n = 1 + cx.wd.blocks.iter().filter(|b| has_caption(b, kind)).count();
                        cx.act(Act::Insert(format!("\n{kind} {n}: ")));
                    }
                }
            },
        );
        column(ui, |ui| {
            if small(
                ui,
                art::LIST_DOC,
                "Table of Figures",
                false,
                "Insert or update the table of figures",
            ) {
                cx.command("tof");
            }
            cross_reference(ui, cx);
        });
    });
    word_ribbon_group(ui, "Index", |ui| {
        if big(
            ui,
            art::MARK,
            "Mark\nEntry",
            false,
            "Mark a term for the index",
        ) {
            cx.act(Act::Insert(" [index:Term]".into()));
        }
        column(ui, |ui| {
            if small(ui, art::LIST_DOC, "Insert Index", false, "Insert the index") {
                cx.command("index");
            }
            if small(ui, art::UPDATE, "Update Index", false, "Rebuild the index") {
                cx.command("index");
            }
        });
    });
    word_ribbon_group(ui, "Table of Authorities", |ui| {
        if big(
            ui,
            art::MARK,
            "Mark\nCitation",
            false,
            "Mark a legal citation",
        ) {
            cx.act(Act::Insert(" [toa:Authority]".into()));
        }
        column(ui, |ui| {
            if small(
                ui,
                art::LIST_DOC,
                "Insert Table",
                false,
                "Insert the table of authorities",
            ) {
                cx.command("toa");
            }
            if small(
                ui,
                art::UPDATE,
                "Update Table",
                false,
                "Rebuild the table of authorities",
            ) {
                cx.command("toa");
            }
        });
    });
}

fn has_caption(b: &DocBlock, kind: &str) -> bool {
    let starts = |t: &str| {
        t.trim_start()
            .strip_prefix(kind)
            .is_some_and(|r| r.trim_start().starts_with(|c: char| c.is_ascii_digit()))
    };
    match b {
        DocBlock::Paragraph { text, .. } => starts(text),
        DocBlock::Image { caption, .. } | DocBlock::Equation { caption, .. } => starts(caption),
        _ => false,
    }
}

fn mailings(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Create", |ui| {
        let on = cx.s.wc.drawer == WordDrawer::Envelopes;
        if big(ui, art::ENVELOPE, "Envelopes", on, "Create an envelope") {
            cx.toggle_drawer(WordDrawer::Envelopes);
        }
        if big(ui, art::LABELS, "Labels", on, "Create a sheet of labels") {
            cx.toggle_drawer(WordDrawer::Envelopes);
        }
    });
    word_ribbon_group(ui, "Start Mail Merge", |ui| {
        big_menu(
            ui,
            art::MERGE,
            "Start Mail\nMerge",
            "Choose what to merge",
            |ui| {
                if item(ui, "Letter", false) {
                    cx.act(Act::Insert(
                    "Dear «FirstName» «LastName»,\n\nThank you for connecting with «Company».\n\nBest regards,\n".into(),
                ));
                    cx.s.wc.drawer = WordDrawer::MailMerge;
                }
                if item(ui, "Envelopes or labels", false) {
                    cx.s.wc.drawer = WordDrawer::Envelopes;
                }
            },
        );
        let on = cx.s.wc.drawer == WordDrawer::MailMerge;
        if big(
            ui,
            art::PEOPLE,
            "Edit\nRecipients",
            on,
            "Recipient list (CSV)",
        ) {
            cx.toggle_drawer(WordDrawer::MailMerge);
        }
    });
    word_ribbon_group(ui, "Write & Insert Fields", |ui| {
        if big(
            ui,
            art::ADDRESS,
            "Address\nBlock",
            false,
            "Insert name and company fields",
        ) {
            cx.act(Act::Insert("«FirstName» «LastName»\n«Company»\n".into()));
        }
        if big(
            ui,
            art::GREETING,
            "Greeting\nLine",
            false,
            "Insert a greeting with the recipient's name",
        ) {
            cx.act(Act::Insert("Dear «FirstName» «LastName»,\n".into()));
        }
        big_menu(
            ui,
            art::FIELD,
            "Insert\nMerge Field",
            "Insert a column of the recipient list",
            |ui| {
                for h in &cx.s.wc.mail_table.headers {
                    if item(ui, h, false) {
                        cx.acts.push(Act::Insert(format!("«{h}»")));
                    }
                }
                if cx.s.wc.mail_table.headers.is_empty() && item(ui, "Add recipients first…", false)
                {
                    cx.s.wc.drawer = WordDrawer::MailMerge;
                }
            },
        );
    });
    word_ribbon_group(ui, "Preview Results", |ui| {
        let on = cx.s.wc.mail_preview;
        if big(
            ui,
            art::PREVIEW,
            "Preview\nResults",
            on,
            "Show the letter for one recipient",
        ) {
            cx.s.wc.mail_preview = !on;
            if !on {
                cx.s.wc.drawer = WordDrawer::MailMerge;
            }
        }
        let n = cx.s.wc.mail_table.rows.len();
        ui.add_enabled_ui(n > 0, |ui| {
            column(ui, |ui| {
                row(ui, |ui| {
                    let last = n.saturating_sub(1);
                    let rec = &mut cx.s.wc.mail_record;
                    if icon(ui, art::FIRST, false, "First recipient") {
                        *rec = 0;
                    }
                    if icon(ui, art::PREV, false, "Previous recipient") {
                        *rec = rec.saturating_sub(1);
                    }
                    let label = format!("{} / {n}", (*rec + 1).min(n));
                    ui.label(RichText::new(label).size(LABEL).color(text_primary()));
                    if icon(ui, art::NEXT, false, "Next recipient") {
                        *rec = (*rec + 1).min(last);
                    }
                    if icon(ui, art::LAST, false, "Last recipient") {
                        *rec = last;
                    }
                });
                if small(
                    ui,
                    art::FIND,
                    "Find Recipient",
                    false,
                    "Filter the recipient list",
                ) {
                    cx.s.wc.drawer = WordDrawer::MailMerge;
                }
            });
        });
    });
    word_ribbon_group(ui, "Finish", |ui| {
        if big(
            ui,
            art::FINISH,
            "Finish &\nMerge",
            false,
            "Check the list and create the merged document",
        ) {
            cx.s.wc.drawer = WordDrawer::MailMerge;
        }
    });
}

fn review(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Proofing", |ui| {
        autocorrect(ui, "Spelling &\nGrammar");
        column(ui, |ui| {
            let on = cx.s.wc.drawer == WordDrawer::Thesaurus;
            if small(ui, art::BIBLIO, "Thesaurus", on, "Look up synonyms") {
                cx.toggle_drawer(WordDrawer::Thesaurus);
            }
            small_menu(
                ui,
                art::WORD_COUNT,
                "Word Count",
                "Words, characters and reading time",
                |ui| {
                    let (text, _) = cx.wd.flatten_blocks_with_attrs();
                    let c = crate::engine::styles::counts(&text);
                    for (label, n) in [
                        ("Words", c.words),
                        ("Characters", c.chars),
                        ("Characters, no spaces", c.chars_no_spaces),
                        ("Sentences", c.sentences),
                        ("Paragraphs", c.paragraphs),
                    ] {
                        ui.horizontal(|ui| {
                            ui.set_height(24.0);
                            ui.label(RichText::new(label).size(12.0).color(text_secondary()));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(n.to_string())
                                        .size(12.0)
                                        .color(text_primary()),
                                );
                            });
                        });
                    }
                },
            );
            let on = cx.s.wc.smart_autoformat;
            if small(
                ui,
                art::QUOTES,
                "Smart Quotes",
                on,
                "Curly quotes, dashes and symbols as you type",
            ) {
                cx.s.wc.smart_autoformat = !on;
                if !on {
                    cx.act(Act::ApplyAutoFormat);
                }
            }
        });
    });
    word_ribbon_group(ui, "Speech", |ui| {
        let on = crate::engine::audio::is_reading_aloud();
        if on {
            // Speech ends in another process; look again so the button follows it.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
        let (a, label) = if on {
            (art::STOP, "Stop\nReading")
        } else {
            (art::READ_ALOUD, "Read\nAloud")
        };
        if big(ui, a, label, on, "Read the document aloud") {
            cx.act(Act::ReadAloud);
        }
    });
    word_ribbon_group(ui, "Accessibility", |ui| {
        let on = cx.s.wc.drawer == WordDrawer::Accessibility;
        if big(
            ui,
            art::ACCESS,
            "Check\nAccessibility",
            on,
            "Find problems for readers with disabilities",
        ) {
            cx.toggle_drawer(WordDrawer::Accessibility);
        }
    });
    word_ribbon_group(ui, "Language", |ui| {
        if big(
            ui,
            art::LANGUAGE,
            "Translate",
            false,
            "Translate on this device",
        ) {
            cx.act(Act::TranslateDoc);
        }
    });
    word_ribbon_group(ui, "Comments", |ui| {
        new_comment(ui, cx, "New\nComment");
        let any = !cx.wd.comments.is_empty();
        ui.add_enabled_ui(any, |ui| {
            column(ui, |ui| {
                small_menu(ui, art::COMMENT_DEL, "Delete", "Delete comments", |ui| {
                    if item(ui, "Delete this comment", false) {
                        let at =
                            cx.s.wc
                                .active_comment_nav
                                .min(cx.wd.comments.len().saturating_sub(1));
                        if at < cx.wd.comments.len() {
                            cx.wd.comments.remove(at);
                        }
                        cx.dirty = true;
                    }
                    if item(ui, "Delete resolved comments", false) {
                        cx.wd.comments.retain(|c| !c.resolved);
                        cx.dirty = true;
                    }
                    if item(ui, "Delete all comments", false) {
                        cx.wd.comments.clear();
                        cx.dirty = true;
                    }
                });
                if small(ui, art::PREV, "Previous", false, "Previous comment") {
                    cx.step_comment(false);
                }
                if small(ui, art::NEXT, "Next", false, "Next comment") {
                    cx.step_comment(true);
                }
            });
        });
    });
    word_ribbon_group(ui, "Tracking", |ui| {
        if big(
            ui,
            art::TRACK,
            "Track\nChanges",
            cx.wd.track_changes,
            "Record every edit",
        ) {
            cx.wd.track_changes = !cx.wd.track_changes;
            if cx.wd.track_changes {
                cx.s.wc.drawer = WordDrawer::Reviewing;
            }
            cx.dirty = true;
        }
        column(ui, |ui| {
            let modes = MarkupMode::ALL.map(|m| (m, m.label()));
            let label = cx.wd.markup_mode.label();
            if word_ribbon_dropdown(
                ui,
                ("rb_markup", cx.doc_id),
                label,
                &mut cx.wd.markup_mode,
                &modes,
                124.0,
                "Markup shown",
            ) {
                cx.dirty = true;
            }
            let on = cx.s.wc.drawer == WordDrawer::Reviewing;
            if small(
                ui,
                art::REVIEW_PANE,
                "Reviewing Pane",
                on,
                "Accept or reject changes",
            ) {
                cx.toggle_drawer(WordDrawer::Reviewing);
            }
        });
    });
    word_ribbon_group(ui, "Compare", |ui| {
        let on = cx.s.wc.drawer == WordDrawer::Compare;
        if big(
            ui,
            art::COMPARE,
            "Compare",
            on,
            "Compare with another version",
        ) {
            cx.toggle_drawer(WordDrawer::Compare);
        }
    });
    word_ribbon_group(ui, "Protect", |ui| protect(ui, cx));
    word_ribbon_group(ui, "Study", |ui| {
        column(ui, |ui| {
            if small(
                ui,
                art::SUMMARY,
                "Summarize",
                false,
                "Summarize on this device",
            ) {
                cx.act(Act::Summarize(4));
            }
            if small(
                ui,
                art::CARDS,
                "Flashcards",
                false,
                "Make cards from \"Term: Definition\" lines",
            ) {
                cx.act(Act::Cards);
            }
            if small(
                ui,
                art::MIC,
                "Podcast",
                false,
                "Save a spoken study podcast of this document",
            ) {
                cx.act(Act::Podcast);
            }
        });
    });
}

fn view(ui: &mut Ui, cx: &mut Cx<'_>) {
    word_ribbon_group(ui, "Views", |ui| {
        let now = cx.s.wc.view_mode;
        for (mode, a, label, tip) in [
            (
                DocViewMode::ReadMode,
                art::READ_MODE,
                "Read\nMode",
                "Read without editing tools",
            ),
            (
                DocViewMode::PrintLayout,
                art::PRINT_LAYOUT,
                "Print\nLayout",
                "Pages as they print",
            ),
            (
                DocViewMode::WebLayout,
                art::WEB_LAYOUT,
                "Web\nLayout",
                "One page as wide as the window",
            ),
        ] {
            if big(ui, a, label, now == mode, tip) {
                cx.set_view(ui, mode);
            }
        }
        column(ui, |ui| {
            if small(
                ui,
                art::OUTLINE,
                "Outline",
                now == DocViewMode::Outline,
                "Headings as an outline",
            ) {
                cx.set_view(ui, DocViewMode::Outline);
            }
            if small(
                ui,
                art::DRAFT,
                "Draft",
                now == DocViewMode::Draft,
                "Text only",
            ) {
                cx.set_view(ui, DocViewMode::Draft);
            }
        });
    });
    word_ribbon_group(ui, "Immersive", |ui| {
        if big(
            ui,
            art::FOCUS,
            "Focus",
            cx.s.wc.focus_mode,
            "Hide everything but the page",
        ) {
            cx.s.wc.focus_mode = !cx.s.wc.focus_mode;
        }
    });
    word_ribbon_group(ui, "Dark Mode", |ui| {
        let dark = cx.meta.paper == 2;
        if big(ui, art::MOON, "Switch\nModes", dark, "Dark or white page") {
            cx.act(Act::Paper(if dark { 0 } else { 2 }));
        }
    });
    word_ribbon_group(ui, "Page Movement", |ui| {
        let side = cx.s.wc.side_by_side;
        if big(
            ui,
            art::VERTICAL,
            "Vertical",
            !side,
            "Pages one below the other",
        ) {
            cx.s.wc.side_by_side = false;
        }
        if big(
            ui,
            art::SIDE,
            "Side\nto Side",
            side,
            "Pages next to each other",
        ) {
            cx.s.wc.side_by_side = true;
        }
    });
    word_ribbon_group(ui, "Show", |ui| {
        let wc = &mut cx.s.wc;
        column(ui, |ui| {
            checkbox(ui, "Ruler", &mut wc.show_ruler, "Show the ruler");
            checkbox(
                ui,
                "Gridlines",
                &mut wc.show_gridlines,
                "Show gridlines on the page",
            );
            checkbox(
                ui,
                "Navigation Pane",
                &mut wc.show_nav_pane,
                "Show headings and bookmarks",
            );
        });
    });
    word_ribbon_group(ui, "Zoom", |ui| {
        let percent = (cx.s.zoom * 100.0).round();
        big_menu(ui, art::FIND, "Zoom", &format!("{percent}%"), |ui| {
            for v in [50.0f32, 75.0, 100.0, 125.0, 150.0, 200.0] {
                if item(ui, &format!("{v}%"), (percent - v).abs() < 0.5) {
                    cx.s.zoom = v / 100.0;
                }
            }
        });
        if big(
            ui,
            art::ZOOM_100,
            "100%",
            (cx.s.zoom - 1.0).abs() < 0.005,
            "Actual size",
        ) {
            cx.s.zoom = 1.0;
        }
        column(ui, |ui| {
            let (w_mm, h_mm) = cx.setup.paper_mm();
            let px = |mm: f32| mm * 96.0 / 25.4;
            if small(
                ui,
                art::ONE_PAGE,
                "One Page",
                false,
                "Fit a whole page in the window",
            ) {
                cx.s.wc.side_by_side = false;
                // Window minus title bar, ribbon and status bar.
                let room = ui.ctx().content_rect().height() - 290.0;
                cx.s.zoom = (room / px(h_mm)).clamp(0.5, 2.0);
            }
            if small(
                ui,
                art::PAGE_WIDTH,
                "Page Width",
                false,
                "Fit the page's width in the window",
            ) {
                let pane = |open: bool| if open { 300.0 } else { 0.0 };
                let taken = pane(cx.s.wc.show_nav_pane) + pane(cx.s.wc.drawer != WordDrawer::None);
                cx.s.zoom = ((cx.width - taken - 40.0) / px(w_mm)).clamp(0.5, 2.0);
            }
        });
    });
    word_ribbon_group(ui, "Window", |ui| {
        if big(
            ui,
            art::NEW_WINDOW,
            "New\nWindow",
            false,
            "Open this document in a second window",
        ) {
            cx.act(Act::NewWindow);
        }
        if big(
            ui,
            art::SPLIT,
            "Split",
            cx.s.wc.split_pane,
            "Keep the top of the document in view",
        ) {
            cx.s.wc.split_pane = !cx.s.wc.split_pane;
        }
    });
}
