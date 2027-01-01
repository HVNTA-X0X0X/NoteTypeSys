//! Settings: a sheet with a list of pages and a search field on the left, and groups of rows on the
//! right. Every option is a row of `widgets`, which is also how the search finds it (`finder`).

mod finder;
mod pages;
mod profile;
mod recognition;

use egui::{Margin, Rect, RichText, ScrollArea, Sense, Ui, Vec2, pos2};

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::*;
use super::{dir, motion, nsm, surfaces};
use finder::Found;
pub(super) use finder::{begin_group, end_group, row as found_row};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsPage {
    /// The profile and what this app is.
    Main,
    Account,
    #[default]
    Appearance,
    Look,
    SplashScreen,
    Stylus,
    Calibration,
    Editing,
    AppLanguage,
    Handwriting,
    Language,
    Dictation,
    Cloud,
    CloudAdvanced,
    Backup,
    Privacy,
    Gallery,
    Plugins,
    Troubleshooting,
}

impl SettingsPage {
    const ALL: [Self; 19] = [
        Self::Appearance,
        Self::Look,
        Self::SplashScreen,
        Self::Stylus,
        Self::Calibration,
        Self::Editing,
        Self::AppLanguage,
        Self::Handwriting,
        Self::Language,
        Self::Dictation,
        Self::Cloud,
        Self::CloudAdvanced,
        Self::Backup,
        Self::Privacy,
        Self::Gallery,
        Self::Plugins,
        Self::Troubleshooting,
        Self::Main,
        Self::Account,
    ];

    pub(super) fn title(self) -> &'static str {
        use crate::i18n::{Key, t};
        match self {
            Self::Main => crate::i18n::say("Profile & about"),
            Self::Account => t(Key::Account),
            Self::Appearance => t(Key::Appearance),
            Self::Look => crate::i18n::say("Look & feel"),
            Self::SplashScreen => crate::i18n::say("Splash screen"),
            Self::Stylus => t(Key::StylusPalm),
            Self::Calibration => crate::i18n::say("Pen buttons & pressure"),
            Self::Editing => t(Key::DocumentEditing),
            Self::AppLanguage => t(Key::AppLanguage),
            Self::Handwriting => t(Key::HandwritingRecognition),
            Self::Language => t(Key::DocumentLanguage),
            Self::Dictation => crate::i18n::say("Dictation"),
            Self::Cloud => t(Key::CloudSync),
            Self::CloudAdvanced => crate::i18n::say("Own keys, folders & tags"),
            Self::Backup => t(Key::BackupWorkspaces),
            Self::Privacy => t(Key::DocumentPrivacy),
            Self::Gallery => crate::i18n::say("Gallery"),
            Self::Plugins => crate::i18n::say("Plugins"),
            Self::Troubleshooting => t(Key::Troubleshooting),
        }
    }

    /// The page that leads here. Pages without one are in the list on the left.
    fn parent(self) -> Option<Self> {
        match self {
            Self::Calibration => Some(Self::Stylus),
            Self::Look | Self::SplashScreen => Some(Self::Appearance),
            Self::Account => Some(Self::Main),
            Self::Backup | Self::CloudAdvanced => Some(Self::Cloud),
            Self::AppLanguage | Self::Handwriting => Some(Self::Editing),
            Self::Language => Some(Self::Handwriting),
            _ => None,
        }
    }

    /// Its page in the list on the left.
    fn root(self) -> Self {
        self.parent().map_or(self, Self::root)
    }

    fn icon(self) -> IconKind {
        match self {
            Self::Appearance => IconKind::Sparkles,
            Self::Stylus => IconKind::Pen,
            Self::Editing => IconKind::TextBox,
            Self::Dictation => IconKind::Mic,
            Self::Cloud => IconKind::Cloud,
            Self::Privacy => IconKind::ReadOnly,
            Self::Gallery => IconKind::Star,
            Self::Plugins => IconKind::Elements,
            Self::Troubleshooting => IconKind::Lightbulb,
            _ => IconKind::Gear,
        }
    }
}

/// What the rows of a page show.
fn body(ui: &mut Ui, app: &mut NoteSysApp, page: SettingsPage) {
    match page {
        SettingsPage::Main => profile::page(ui, app),
        SettingsPage::Account => profile::account(ui, app),
        SettingsPage::Appearance => pages::appearance(ui, app),
        SettingsPage::Look => super::look_page::page(ui, app),
        SettingsPage::SplashScreen => super::look_page::splash_page(ui, app),
        SettingsPage::Stylus => pages::pen(ui, app),
        SettingsPage::Calibration => super::calibration::page(ui, app),
        SettingsPage::Editing => pages::editing(ui, app),
        SettingsPage::AppLanguage => pages::app_language(ui, app),
        SettingsPage::Handwriting => recognition::page(ui, app),
        SettingsPage::Language => recognition::language(ui, app),
        SettingsPage::Dictation => super::dictation::settings_page(ui, app),
        SettingsPage::Cloud => super::cloud_page::page(ui, app),
        SettingsPage::CloudAdvanced => super::cloud_page::advanced(ui, app),
        SettingsPage::Backup => pages::backup(ui, app),
        SettingsPage::Privacy => pages::privacy(ui, app),
        SettingsPage::Gallery => super::gallery::page(ui, app),
        SettingsPage::Plugins => super::plugins::page(ui, app),
        SettingsPage::Troubleshooting => pages::storage(ui, app),
    }
}

/// The search. It lives as long as the sheet is open.
#[derive(Clone, Default)]
struct Search {
    text: String,
    /// All rows, collected when the first letter is typed.
    rows: std::sync::Arc<Vec<Found>>,
    chosen: usize,
}

const WIDTH: f32 = 820.0;
const LIST_W: f32 = 208.0;
const HEAD_H: f32 = 52.0;

pub fn show_settings_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let is_open = app.overlays_ui.settings_open;
    let time = if is_open { 0.16 } else { 0.11 };
    let id = egui::Id::unique("settings_sheet");
    let vis = motion::tween(
        ctx,
        id.with("vis"),
        f32::from(is_open),
        time,
        motion::EASE_OUT,
    );
    let search_id = id.with("search");
    let was_open = id.with("was_open");
    if !is_open {
        profile::rest(ctx);
        ctx.data_mut(|d| {
            d.remove::<Search>(search_id);
            d.remove::<bool>(was_open);
        });
        if vis <= 0.02 {
            return;
        }
    } else if !ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(was_open, false), true)) {
        profile::sign_again(ctx);
    }
    let screen = ctx.content_rect();
    // Big enough that most pages fit without scrolling: nearly the whole window height.
    let w = WIDTH.min(screen.width() - 32.0).max(320.0);
    let h = (screen.height() - 40.0).clamp(160.0, 824.0);
    let (dark, sharp) = ((92.0 * vis) as u8, (36.0 * vis) as u8);
    let sheet = surfaces::nsm_modal_raw(ctx, id, dark, sharp, |ui| {
        ui.set_opacity(vis.clamp(0.0, 1.0));
        if !is_open {
            ui.disable();
        }
        surfaces::frame(ui, 24, surfaces::Elevation::Sheet, Margin::ZERO, |ui| {
            let (all, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            let list = all.with_max_x(all.left() + LIST_W);
            let content = all.with_min_x(list.right());
            let sides = dir::row(all);
            let edge = sides.x(list.right());
            let (list, content) = (sides.rect(list), sides.rect(content));
            let mut search: Search = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
            left(&mut part(ui, "list", list.shrink(12.0)), app, &mut search);
            let line = egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.7));
            ui.painter().vline(edge, all.y_range(), line);
            if search.text.trim().is_empty() {
                right(&mut part(ui, "page", content), app);
            } else {
                results(&mut part(ui, "results", content), app, &mut search);
            }
            ui.data_mut(|d| d.insert_temp(search_id, search));
        });
    });
    let layer = sheet.response.layer_id;
    motion::pop_layer(ctx, layer, id.with("enter"), screen.center(), 0.95);
    if is_open && sheet.should_close() && !egui::Popup::is_any_open(ctx) {
        app.overlays_ui.settings_open = false;
        app.overlays_ui.settings_page = SettingsPage::default();
    }
}

fn part(ui: &mut Ui, salt: &str, rect: Rect) -> Ui {
    let mut part = ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(rect));
    dir::mirror(&mut part);
    part
}

/// The search field and the list of pages.
fn left(ui: &mut Ui, app: &mut NoteSysApp, search: &mut Search) {
    // The magnifying glass takes the side where the text starts.
    let (left, right) = if crate::i18n::is_rtl() {
        (8, 28)
    } else {
        (28, 8)
    };
    let field = ui.add(
        line_edit(&mut search.text)
            .id(egui::Id::unique("settings_search"))
            .margin(Margin {
                left,
                right,
                top: 8,
                bottom: 8,
            })
            .desired_width(f32::INFINITY)
            .hint_text(crate::i18n::say("Search")),
    );
    let glass = Rect::from_center_size(
        pos2(field.rect.left() + 16.0, field.rect.center().y),
        Vec2::splat(14.0),
    );
    let glass = dir::row(field.rect).rect(glass);
    super::icons::paint_icon(ui.painter(), glass, IconKind::Search, text_muted());
    if !field.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
    {
        field.request_focus();
    }
    if field.changed() {
        search.chosen = 0;
        if search.rows.is_empty() {
            search.rows = finder::collect(ui, |ui, page| body(ui, app, page)).into();
        }
    }
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    let now = app.overlays_ui.settings_page.root();
    for page in SettingsPage::ALL
        .into_iter()
        .filter(|p| p.parent().is_none())
    {
        let active = now == page && search.text.trim().is_empty();
        if nsm::nav_item(
            ui,
            ("settings", page),
            page.icon(),
            page.title(),
            active,
            None,
        )
        .clicked()
        {
            go(ui, app, page);
            search.text.clear();
        }
    }
}

fn go(ui: &Ui, app: &mut NoteSysApp, page: SettingsPage) {
    match page {
        SettingsPage::Main if app.overlays_ui.settings_page != page => {
            profile::sign_again(ui.ctx())
        }
        SettingsPage::Main => {}
        _ => profile::rest(ui.ctx()),
    }
    app.overlays_ui.settings_page = page;
}

/// The title, the way back and Done.
fn header(ui: &mut Ui, app: &mut NoteSysApp, title: &str, back: Option<SettingsPage>) {
    let head = ui.max_rect().with_max_y(ui.max_rect().top() + HEAD_H);
    ui.advance_cursor_after_rect(head);
    let title = crate::i18n::say(title);
    let font = egui::FontId::new(FONT_SHEET_TITLE, semibold_family());
    let center = egui::Align2::CENTER_CENTER;
    ui.painter()
        .text(head.center(), center, title, font, text_primary());
    let mut bar = part(ui, "head", head.shrink2(Vec2::new(20.0, 0.0)));
    let word = |text: &str| {
        let text = RichText::new(text)
            .size(FONT_SHEET_TITLE)
            .color(accent_ink());
        egui::Button::new(text).frame(false)
    };
    bar.horizontal_centered(|ui| {
        if let Some(back) = back
            && ui.add(word(&crate::i18n::back_label())).clicked()
        {
            app.overlays_ui.settings_page = back;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(word(crate::i18n::t(crate::i18n::Key::Done)))
                .clicked()
            {
                app.overlays_ui.settings_open = false;
                app.overlays_ui.settings_page = SettingsPage::default();
            }
        });
    });
}

fn right(ui: &mut Ui, app: &mut NoteSysApp) {
    let page = app.overlays_ui.settings_page;
    header(ui, app, page.title(), page.parent());
    scroll(ui, page, |ui| body(ui, app, page));
}

/// Pages and results run on to the lower edge of the sheet, and each keeps its own place.
fn scroll(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    let inset = 20.0;
    let area = ui.available_rect_before_wrap();
    let mut ui = part(ui, "scroll", area);
    ScrollArea::vertical()
        .id_salt(("settings", salt))
        .auto_shrink([false, false])
        .show(&mut ui, |ui| {
            let rect = Rect::from_min_size(
                ui.cursor().min + Vec2::new(inset, 0.0),
                Vec2::new(area.width() - 2.0 * inset, f32::INFINITY),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                add(ui);
                ui.add_space(inset);
            });
        });
}

/// What was found, instead of the page.
fn results(ui: &mut Ui, app: &mut NoteSysApp, search: &mut Search) {
    let rows = search.rows.clone();
    let hits = finder::search(&rows, &search.text);
    header(ui, app, crate::i18n::say("Search"), None);
    if hits.is_empty() {
        let text = crate::i18n::fill("No setting is called “{}”.", &[&search.text.trim()]);
        super::empty::show(
            ui,
            IconKind::Search,
            crate::i18n::say("Nothing found"),
            &text,
            None,
        );
        return;
    }
    let last = hits.len().min(40) - 1;
    let (up, down, enter) = ui.input(|i| {
        let key = |k| i.key_pressed(k);
        (
            key(egui::Key::ArrowUp),
            key(egui::Key::ArrowDown),
            key(egui::Key::Enter),
        )
    });
    search.chosen = (search.chosen + usize::from(down))
        .saturating_sub(usize::from(up))
        .min(last);
    let mut to = hits.get(search.chosen).filter(|_| enter).copied();
    scroll(ui, "results", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, hit) in hits.iter().take(last + 1).enumerate() {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
            if i == search.chosen || resp.hovered() {
                let fill = if i == search.chosen {
                    sidebar_active()
                } else {
                    fill_soft()
                };
                ui.painter().rect_filled(rect, 12, fill);
            }
            if i == search.chosen && (up || down) {
                ui.scroll_to_rect(rect, None);
            }
            let icon = Rect::from_center_size(
                pos2(rect.left() + 24.0, rect.center().y),
                Vec2::splat(18.0),
            );
            let row = dir::row(rect);
            super::icons::paint_icon(
                ui.painter(),
                row.rect(icon),
                hit.page.root().icon(),
                accent_ink(),
            );
            let arrow = if crate::i18n::is_rtl() {
                "\u{2039}"
            } else {
                "\u{203a}"
            };
            let way = match hit.group.as_str() {
                "" => hit.page.title().to_owned(),
                group => format!("{} {arrow} {group}", hit.page.title()),
            };
            let words = rect
                .with_min_x(rect.left() + 48.0)
                .with_max_x(rect.right() - 36.0);
            let p = ui
                .painter()
                .with_clip_rect(row.rect(words).intersect(ui.clip_rect()));
            let left = egui::Align2::LEFT_CENTER;
            let font = egui::FontId::new(FONT_ROW, semibold_family());
            row.text(
                &p,
                words.left_center() - Vec2::new(0.0, 9.0),
                left,
                &hit.label,
                font,
                text_primary(),
            );
            let font = egui::FontId::proportional(FONT_SUBTITLE);
            row.text(
                &p,
                words.left_center() + Vec2::new(0.0, 9.0),
                left,
                way,
                font,
                text_secondary(),
            );
            let go = Rect::from_center_size(
                pos2(rect.right() - 20.0, rect.center().y),
                Vec2::splat(14.0),
            );
            super::svg_icons::paint(ui.painter(), row.rect(go), dir::onward(), text_muted());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hit.label));
            if resp.clicked() {
                to = Some(hit);
            }
        }
    });
    if let Some(hit) = to {
        finder::go_to(hit);
        go(ui, app, hit.page);
        search.text.clear();
    }
}

pub(super) fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    let _ = std::process::Command::new(crate::guard::explorer())
        .arg(path)
        .spawn();
}
