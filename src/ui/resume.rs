//! Picking up where it was left: the same page, zoom and pen, and a card that leads back there.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use egui::{Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::icons::{IconKind, paint_icon};
use super::state::{ActiveTool, AppScreen, LibrarySection, NoteSysApp, OpenDocument, ToolConfig};
use super::theme::*;
use crate::engine::eraser::EraserMode;
use crate::engine::knowledge_standalone::KnowledgeSection;
use crate::i18n::{fill, say};
use crate::model::ink::{PenTool, RgbaColor, ShapeKind};

/// How a notebook lay on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub zoom: f32,
    pub across: f32,
    /// From the top of the page it was on.
    pub down: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum What {
    Notebook(Uuid),
    Page(Uuid),
}

/// Where the last work was done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub what: What,
    pub page: usize,
    pub pages: usize,
    pub at: DateTime<Utc>,
}

/// The pens as they were set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pens {
    tool: ActiveTool,
    pen: PenTool,
    pen_colors: [RgbaColor; 5],
    pen_color: usize,
    pen_widths: [f32; 3],
    pen_width: usize,
    hl_colors: [RgbaColor; 5],
    hl_color: usize,
    hl_widths: [f32; 3],
    hl_width: usize,
    hl_straight: bool,
    eraser: EraserMode,
    eraser_sizes: [f32; 3],
    eraser_size: usize,
    shape: ShapeKind,
}

impl Default for Pens {
    fn default() -> Self {
        Self::of(&ToolConfig::default())
    }
}

impl Pens {
    pub fn of(t: &ToolConfig) -> Self {
        // Only what one writes with: nobody wants to start with the laser pointer.
        let keep = matches!(
            t.active_tool,
            ActiveTool::Pen
                | ActiveTool::Highlighter
                | ActiveTool::Eraser
                | ActiveTool::Lasso
                | ActiveTool::TextBox
                | ActiveTool::PanHand
        );
        Self {
            tool: if keep { t.active_tool } else { ActiveTool::Pen },
            pen: t.pen_profile,
            pen_colors: t.pen_colors,
            pen_color: t.pen_color_idx,
            pen_widths: t.pen_widths_mm,
            pen_width: t.pen_width_idx,
            hl_colors: t.hl_colors,
            hl_color: t.hl_color_idx,
            hl_widths: t.hl_widths_mm,
            hl_width: t.hl_width_idx,
            hl_straight: t.hl_straight_line,
            eraser: t.eraser_mode,
            eraser_sizes: t.eraser_sizes_mm,
            eraser_size: t.eraser_size_idx,
            shape: t.shape_kind,
        }
    }

    pub fn give(&self, t: &mut ToolConfig) {
        let wide = |now: &mut [f32; 3], kept: [f32; 3]| {
            if kept
                .iter()
                .all(|w| w.is_finite() && (0.01..=60.0).contains(w))
            {
                *now = kept;
            }
        };
        t.active_tool = self.tool;
        t.tool_seen = self.tool;
        t.pen_profile = self.pen;
        t.pen_colors = self.pen_colors;
        t.pen_color_idx = self.pen_color.min(4);
        wide(&mut t.pen_widths_mm, self.pen_widths);
        t.pen_width_idx = self.pen_width.min(2);
        t.hl_colors = self.hl_colors;
        t.hl_color_idx = self.hl_color.min(4);
        wide(&mut t.hl_widths_mm, self.hl_widths);
        t.hl_width_idx = self.hl_width.min(2);
        t.hl_straight_line = self.hl_straight;
        t.eraser_mode = self.eraser;
        wide(&mut t.eraser_sizes_mm, self.eraser_sizes);
        t.eraser_size_idx = self.eraser_size.min(2);
        t.shape_kind = self.shape;
    }
}

/// What the preferences keep of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Resume {
    pub views: BTreeMap<Uuid, View>,
    pub left: Option<Left>,
    pub pens: Option<Pens>,
    /// What was on the screen, for "Last opened page".
    pub last_view: Option<super::last_view::LastView>,
    /// The card in Documents was closed, or something was opened.
    #[serde(skip)]
    pub done: bool,
}

impl View {
    pub fn of(doc: &OpenDocument) -> Self {
        Self {
            zoom: doc.zoom,
            across: doc.pan_x,
            down: doc.pan_y - doc.top_of(doc.active_page),
        }
    }

    /// Call this after going to the page.
    pub fn give(self, doc: &mut OpenDocument) {
        let sound = [self.zoom, self.across, self.down]
            .iter()
            .all(|v| v.is_finite());
        if !sound || !(0.1..=8.0).contains(&self.zoom) {
            return;
        }
        doc.zoom = self.zoom;
        let page = doc.active_page;
        doc.go_to_page(page);
        doc.pan_x = self.across;
        doc.pan_y = doc.top_of(page) + self.down;
    }
}

/// Remembers where things are. Call this every frame.
pub fn tick(app: &mut NoteSysApp) {
    let now = Utc::now();
    let left = if app.screen == AppScreen::Workspace {
        app.open_docs.get(app.active_tab).map(|d| {
            let (id, view) = (d.notebook.id, View::of(d));
            (
                What::Notebook(id),
                d.active_page,
                d.notebook.pages.len(),
                Some((id, view)),
            )
        })
    } else {
        let ks = &app.knowledge_space;
        let there = app.library_ui.section == LibrarySection::Knowledge
            && ks.active_section == KnowledgeSection::Notes;
        ks.active_note_id
            .filter(|_| there)
            .map(|id| (What::Page(id), 0, 0, None))
    };
    if let Some((what, page, pages, view)) = left {
        let r = &mut app.resume;
        if let Some((id, view)) = view {
            r.views.insert(id, view);
            r.done = true;
            while r.views.len() > 256 {
                let Some(old) = r.views.keys().copied().find(|k| *k != id) else {
                    break;
                };
                r.views.remove(&old);
            }
        }
        r.left = Some(Left {
            what,
            page,
            pages,
            at: now,
        });
    }
    let name = app.resume.left.as_ref().and_then(|l| name(app, l.what));
    let shown = name.zip(app.resume.left.clone());
    let feed = &mut app.knowledge_space.home_feed.left;
    if *feed != shown {
        *feed = shown;
    }
}

/// Its name now, unless it is gone or cannot be shown.
fn name(app: &NoteSysApp, what: What) -> Option<String> {
    let name = match what {
        What::Notebook(id) => {
            let n = app.library.notebooks.iter().find(|n| n.id == id)?;
            if n.trashed || n.workspace != app.library.active_workspace {
                return None;
            }
            &n.title
        }
        What::Page(id) => {
            let n = app.knowledge_space.notes.iter().find(|n| n.id == id)?;
            if n.trashed {
                return None;
            }
            &n.title
        }
    };
    let name = if name.trim().is_empty() {
        say("Untitled")
    } else {
        name
    };
    Some(name.to_owned())
}

pub fn open(app: &mut NoteSysApp, what: What) {
    app.resume.done = true;
    match what {
        What::Notebook(id) => app.open_notebook_by_id(id, None),
        What::Page(id) => {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.knowledge_space.active_note_id = Some(id);
            app.knowledge_space.active_section = KnowledgeSection::Notes;
        }
    }
}

/// What a click on the card asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Open,
    Close,
}

/// "Continue", with the name and where in it.
pub fn card(ui: &mut Ui, (name, left): &(String, Left), closes: bool) -> Option<Click> {
    let size = vec2(ui.available_width().min(560.0), 62.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let over = super::motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
    let p = ui.painter();
    let round = CornerRadius::same(16);
    p.rect_filled(r, round, card_fill());
    p.rect_filled(r, round, accent_color().gamma_multiply(0.05 + 0.05 * over));
    let line = Stroke::new(1.0_f32, border_subtle());
    p.rect_stroke(r, round, line, egui::StrokeKind::Inside);
    // The text is told the places of a left-to-right language.
    let row = super::dir::row(r);
    let badge = Rect::from_center_size(pos2(r.left() + 33.0, r.center().y), Vec2::splat(38.0));
    p.circle_filled(row.pos(badge.center()), 19.0, accent_color());
    paint_icon(p, row.rect(badge).shrink(10.0), IconKind::Play, on_accent());
    let mut right = r.right() - 16.0;
    let mut out = None;
    if closes {
        let at = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), Vec2::splat(28.0));
        right = at.left() - 6.0;
        let at = row.rect(at);
        let close = ui.interact(at, resp.id.with("close"), Sense::click());
        let ink = if close.hovered() {
            text_primary()
        } else {
            text_muted()
        };
        paint_icon(ui.painter(), at.shrink(8.0), IconKind::Close, ink);
        close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, say("Close")));
        if close.clicked() {
            out = Some(Click::Close);
        }
    }
    let text = |y: f32, text: &str, font: FontId, ink: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(right - badge.right() - 12.0);
        let line = ui.painter().layout_job(job);
        let at = pos2(badge.right() + 12.0, y - line.size().y / 2.0);
        row.galley(ui.painter(), at, line, ink);
    };
    let title = fill("Continue with \u{201c}{name}\u{201d}", &[name]);
    let font = FontId::new(15.0, semibold_family());
    text(r.center().y - 10.0, &title, font, text_primary());
    let mut about = Vec::new();
    if left.pages > 1 {
        about.push(fill("Page {a} of {b}", &[&(left.page + 1), &left.pages]));
    }
    about.push(super::library_view::friendly_date(left.at));
    let about = about.join("  \u{b7}  ");
    text(
        r.center().y + 11.0,
        &about,
        FontId::proportional(12.5),
        text_secondary(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && out.is_none()
    {
        out = Some(Click::Open);
    }
    out
}

/// The card on the start screen of Documents, until something is opened.
pub fn on_documents(ui: &mut Ui, app: &mut NoteSysApp) {
    let start = app.library_ui.section == LibrarySection::Documents
        && app.library_ui.current_folder_id.is_none()
        && app.library_ui.search.trim().is_empty();
    if app.resume.done || !start {
        return;
    }
    let Some(shown) = app.knowledge_space.home_feed.left.clone() else {
        return;
    };
    match card(ui, &shown, true) {
        Some(Click::Open) => open(app, shown.1.what),
        Some(Click::Close) => app.resume.done = true,
        None => {}
    }
    ui.add_space(14.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notebook_opens_as_it_was_left() {
        let nb = crate::model::document::Notebook::new(
            "A",
            None,
            crate::model::document::CoverStyle::NoCover,
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::Blank,
            crate::model::document::PaperTheme::White,
        );
        let mut doc = OpenDocument::new(nb.clone(), Default::default());
        let second = doc.notebook.pages[0].clone();
        doc.notebook.pages.push(second);
        doc.go_to_page(1);
        doc.zoom = 1.7;
        doc.go_to_page(1);
        (doc.pan_x, doc.pan_y) = (-40.0, doc.pan_y - 120.0);
        let view = View::of(&doc);
        assert!((view.down + 120.0).abs() < 0.01);
        let mut again = OpenDocument::new(doc.notebook.clone(), Default::default());
        again.go_to_page(1);
        view.give(&mut again);
        assert_eq!((again.zoom, again.pan_x), (1.7, -40.0));
        assert!((again.pan_y - doc.pan_y).abs() < 0.01);
        // Nonsense in the file changes nothing.
        let bad = View {
            zoom: f32::NAN,
            ..view
        };
        bad.give(&mut again);
        assert_eq!(again.zoom, 1.7);
    }

    #[test]
    fn the_pen_comes_back_and_the_laser_does_not() {
        let mut t = ToolConfig {
            active_tool: ActiveTool::Highlighter,
            pen_color_idx: 3,
            pen_width_idx: 2,
            ..Default::default()
        };
        t.pen_colors[3] = RgbaColor::rgb(1, 2, 3);
        let text = serde_json::to_string(&Pens::of(&t)).unwrap();
        let mut new = ToolConfig::default();
        serde_json::from_str::<Pens>(&text).unwrap().give(&mut new);
        assert_eq!(new.active_tool, ActiveTool::Highlighter);
        assert_eq!(new.active_pen_color(), t.active_pen_color());
        assert_eq!(new.pen_width_idx, 2);
        t.active_tool = ActiveTool::LaserPointer;
        assert_eq!(Pens::of(&t).tool, ActiveTool::Pen);
    }
}
