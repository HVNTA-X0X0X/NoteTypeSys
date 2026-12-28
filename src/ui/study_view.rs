//! The Study screen: what is due today from all sets, the sets themselves, the review and the quiz.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use crate::ui::surfaces::OrGlass as _;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Pos2, Rect, RichText, Sense, Ui,
    Vec2,
};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;
use super::widgets::{
    self, action_button, cmd_row, group, menu_divider, progress_ring, row, section_label,
    status_pill,
};
use crate::engine::anki_fsrs::{self, FsrsRating, review_card_fsrs_v5};
use crate::engine::anki_package;
use crate::engine::knowledge_standalone::{HomeFeed, KnowledgeSection};
use crate::engine::page_cards;
use crate::model::library::{Flashcard, FlashcardDeck};

/// How well a card should still be known when it comes back.
const RETENTION: f64 = 0.9;
/// New cards in one session, so that a large set does not bury the reviews.
const NEW_A_DAY: usize = 20;

/// The cards of a review, as set and card.
#[derive(Clone, Debug, Default)]
pub struct Review {
    queue: VecDeque<(Uuid, Uuid)>,
    total: usize,
    done: usize,
    right: usize,
    /// The set it was started from, or all of them.
    from: Option<Uuid>,
    open: bool,
    before: Option<(Uuid, Box<Flashcard>, bool)>,
    swipe: Swipe,
}

/// The card under the finger, and the last one on its way out.
#[derive(Clone, Debug, Default)]
struct Swipe {
    x: f32,
    leaving: Option<Leaving>,
}

#[derive(Clone, Debug)]
struct Leaving {
    card: Box<Flashcard>,
    set: String,
    from: f32,
    to: f32,
    since: f64,
}

/// How far a card has to go before it counts, in points, and how fast is fast enough.
const SWIPE: f32 = 90.0;
const FLICK: f32 = 900.0;
const LEAVING: f32 = 0.24;

/// Right means known, left means again.
fn swiped(x: f32, speed: f32) -> Option<FsrsRating> {
    let far = x.abs() > SWIPE || (x.abs() > 24.0 && speed.abs() > FLICK && speed * x > 0.0);
    match far {
        true if x > 0.0 => Some(FsrsRating::Good),
        true => Some(FsrsRating::Again),
        false => None,
    }
}

fn is_new(c: &Flashcard) -> bool {
    c.last_reviewed_at.is_none() && c.interval_days <= 0.0
}

/// Cards to review now: the ones that wait longest first, then up to `NEW_A_DAY` new ones.
fn due(decks: &[FlashcardDeck], only: Option<Uuid>, now: DateTime<Utc>) -> Vec<(Uuid, Uuid)> {
    let mut old: Vec<(DateTime<Utc>, (Uuid, Uuid))> = Vec::new();
    let mut new = Vec::new();
    // New cards of today count towards the limit.
    let today = now.with_timezone(&Local).date_naive();
    let mut started = 0;
    for d in decks {
        for c in &d.cards {
            let first_today = c.repetitions <= 1
                && c.last_reviewed_at
                    .is_some_and(|t| t.with_timezone(&Local).date_naive() == today);
            started += usize::from(first_today);
            if c.suspended || c.next_review > now || only.is_some_and(|o| o != d.id) {
                continue;
            }
            if is_new(c) {
                new.push((d.id, c.id));
            } else {
                old.push((c.next_review, (d.id, c.id)));
            }
        }
    }
    old.sort_by_key(|c| c.0);
    let new = new.into_iter().take(NEW_A_DAY.saturating_sub(started));
    old.into_iter().map(|c| c.1).chain(new).collect()
}

/// How long the typing has to rest before the cards of a page are read.
pub const QUIET: Duration = Duration::from_millis(1500);

/// Read the cards out of the pages when these have changed, and count what waits.
pub fn poll(app: &mut NoteSysApp) {
    let now = Instant::now();
    if app.study.due.is_none() || app.study.read_pages_at.is_some_and(|t| t <= now) {
        read_pages(app);
    }
    let old = |t: Instant| now.duration_since(t) > Duration::from_secs(5);
    if app.study.due.is_none_or(|(_, t)| old(t)) {
        count(app);
    }
}

fn read_pages(app: &mut NoteSysApp) {
    app.study.read_pages_at = None;
    if page_cards::sync(&app.knowledge_space.notes, &mut app.library.flashcard_decks) {
        app.persist_library();
    }
    count(app);
}

fn count(app: &mut NoteSysApp) {
    let n = due(&app.library.flashcard_decks, None, Utc::now()).len();
    app.study.due = Some((n, Instant::now()));
    app.knowledge_space.cards_due = n;
    app.knowledge_space.home_feed = home_feed(app);
}

fn home_feed(app: &NoteSysApp) -> HomeFeed {
    let live = |n: &&crate::model::library::NotebookMeta| {
        !n.trashed && n.workspace == app.library.active_workspace
    };
    let mut last: Vec<_> = app.library.notebooks.iter().filter(live).collect();
    last.sort_unstable_by_key(|n| std::cmp::Reverse(n.modified_at));
    last.truncate(12);
    let notebooks = last.into_iter().map(|n| {
        let c = n.cover.colors().0;
        (n.id, n.title.clone(), n.modified_at, [c.r, c.g, c.b])
    });
    let today = Local::now().date_naive();
    let mut ahead = [0; 7];
    let cards = app.library.flashcard_decks.iter().flat_map(|d| &d.cards);
    for c in cards.filter(|c| !c.suspended && !is_new(c)) {
        let day = (c.next_review.with_timezone(&Local).date_naive() - today).num_days();
        if let Some(n) = ahead.get_mut(day.max(0) as usize) {
            *n += 1;
        }
    }
    // Today that is what waits, new cards included.
    ahead[0] = app.knowledge_space.cards_due as u32;
    HomeFeed {
        notebooks: notebooks.collect(),
        streak: app.library.exam_stats.streak(today),
        ahead,
        left: app.knowledge_space.home_feed.left.clone(),
    }
}

/// How many cards wait, for the badge next to "Study".
pub fn due_count(app: &NoteSysApp) -> usize {
    app.study.due.map_or(0, |d| d.0)
}

fn sets(app: &NoteSysApp) -> impl Iterator<Item = &FlashcardDeck> {
    // The set of a page in the Trash has no cards; it only keeps their history.
    let decks = app.library.flashcard_decks.iter();
    decks.filter(|d| d.source_note_id.is_none() || !d.cards.is_empty())
}

fn start(app: &mut NoteSysApp, from: Option<Uuid>, all: bool) {
    if app.study.read_pages_at.is_some() {
        read_pages(app);
    }
    let queue: VecDeque<(Uuid, Uuid)> = if all {
        let decks = app.library.flashcard_decks.iter();
        decks
            .filter(|d| from.is_none_or(|f| f == d.id))
            .flat_map(|d| d.cards.iter().map(|c| (d.id, c)))
            .filter(|(_, c)| !c.suspended)
            .map(|(d, c)| (d, c.id))
            .collect()
    } else {
        due(&app.library.flashcard_decks, from, Utc::now()).into()
    };
    app.study.show_answer = false;
    app.study.review = Review {
        total: queue.len(),
        queue,
        from,
        open: true,
        ..Review::default()
    };
}

/// Open the Study screen and start with what is due.
pub fn review_due(app: &mut NoteSysApp) {
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::StudyDecks;
    app.study.quiz_mode = false;
    app.school.tab = super::school::Tab::Cards;
    start(app, None, false);
}

fn card_of(decks: &mut [FlashcardDeck], at: (Uuid, Uuid)) -> Option<&mut Flashcard> {
    let deck = decks.iter_mut().find(|d| d.id == at.0)?;
    deck.cards.iter_mut().find(|c| c.id == at.1)
}

pub fn show_study_decks_view(ui: &mut Ui, app: &mut NoteSysApp) {
    if app.study.quiz_mode {
        show_quiz(ui, app);
        return;
    }
    if app.study.review.open {
        show_review(ui, app);
        return;
    }
    let area = egui::ScrollArea::vertical()
        .id_salt("study_page")
        .auto_shrink([false, false]);
    super::floating::scroll(ui, area, |ui| {
        let selected = app.study.selected_deck_id;
        let there = selected.is_some_and(|id| sets(app).any(|d| d.id == id));
        match selected {
            Some(id) if there => show_set(ui, app, id),
            _ => overview(ui, app),
        }
        ui.add_space(24.0);
    });
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(38.0)
            .strong()
            .family(display_family())
            .color(text_primary()),
    );
}

fn overview(ui: &mut Ui, app: &mut NoteSysApp) {
    ui.horizontal(|ui| {
        title(ui, crate::i18n::say("Study"));
        if app.school.tab != super::school::Tab::Cards {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action_button(
                ui,
                Some(IconKind::Import),
                crate::i18n::say("From Anki\u{2026}"),
                false,
            )
            .tip("A package (.apkg) or a text file that was exported from Anki")
            .clicked()
            {
                import_anki(app);
            }
            let new = action_button(ui, Some(IconKind::Plus), crate::i18n::say("New set"), true);
            egui::Popup::menu(&new)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    let field = ui.add(
                        line_edit(&mut app.study.new_deck_title)
                            .hint_text(crate::i18n::say("Name"))
                            .desired_width(220.0),
                    );
                    if new.clicked() {
                        field.request_focus();
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let name = app.study.new_deck_title.trim().to_owned();
                    let ok = action_button(ui, None, crate::i18n::say("Create"), true).clicked()
                        || enter;
                    if ok && !name.is_empty() {
                        let deck = FlashcardDeck::new(name);
                        app.study.selected_deck_id = Some(deck.id);
                        app.library.flashcard_decks.push(deck);
                        app.study.new_deck_title.clear();
                        app.persist_library();
                        ui.close();
                    }
                });
        });
    });
    ui.add_space(12.0);
    super::school::tabs(ui, app);
    ui.add_space(16.0);
    if app.school.tab != super::school::Tab::Cards {
        super::school::page(ui, app);
        return;
    }
    super::school::now_line(ui, app);
    ui.add_space(12.0);
    let list: Vec<SetCard> = sets(app).map(|d| SetCard::of(d, app)).collect();
    if !list.is_empty() {
        today(ui, app);
        ui.add_space(16.0);
    }
    if list.is_empty() {
        if super::empty::show(
            ui,
            IconKind::Flashcards,
            crate::i18n::say("No cards yet"),
            "Write “Question :: Answer” in any page and it becomes a card here. \
             “Study this notebook” makes cards from a notebook.",
            Some(crate::i18n::say("Make a set")),
        ) {
            let deck = FlashcardDeck::new(crate::i18n::say("New set"));
            app.study.selected_deck_id = Some(deck.id);
            app.library.flashcard_decks.push(deck);
            app.persist_library();
        }
    } else {
        section_label(ui, "Sets");
        ui.add_space(6.0);
        if let Some(id) = set_grid(ui, &list) {
            app.study.selected_deck_id = Some(id);
        }
    }
    ui.add_space(18.0);
    app.study.flight.show(ui);
    if !list.is_empty() {
        ui.add_space(8.0);
        egui::CollapsingHeader::new(crate::i18n::say("Statistics"))
            .id_salt("study_analytics_charts")
            .default_open(false)
            .show(ui, |ui| statistics(ui, app));
    }
}

/// What waits today, the last days and the days to come.
fn today(ui: &mut Ui, app: &mut NoteSysApp) {
    let waiting = due(&app.library.flashcard_decks, None, Utc::now()).len();
    let day = Local::now().date_naive();
    let streak = app.library.exam_stats.streak(day);
    let (_, ahead) = anki_fsrs::build_review_heatmap_and_forecast(&app.library.flashcard_decks);
    let any = sets(app).any(|d| !d.cards.is_empty());
    let mut go = false;
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(match waiting {
                        0 if any => crate::i18n::say("All done for today").to_owned(),
                        0 => crate::i18n::say("Nothing to review yet").to_owned(),
                        1 => crate::i18n::say("1 card is due").to_owned(),
                        n => crate::i18n::fill("{n} cards are due", &[&n]),
                    })
                    .size(22.0)
                    .family(semibold_family())
                    .color(text_primary()),
                );
                // A card takes about 8 seconds.
                let mins = (waiting * 8).div_ceil(60);
                let mut parts = Vec::new();
                if waiting > 0 {
                    parts.push(crate::i18n::fill("About {mins} min", &[&mins]));
                }
                if streak > 1 {
                    parts.push(crate::i18n::fill("{streak} days in a row", &[&streak]));
                }
                let next: u32 = ahead[1..7].iter().sum();
                if next > 0 {
                    parts.push(crate::i18n::fill("{next} more in the next days", &[&next]));
                }
                ui.label(RichText::new(parts.join("  \u{b7}  ")).color(text_secondary()));
                ui.add_space(8.0);
                if waiting > 0 {
                    go = action_button(ui, Some(IconKind::Play), crate::i18n::say("Review"), true)
                        .clicked();
                }
            });
            if any {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    forecast(ui, day, &ahead);
                });
            }
        });
    });
    if go {
        start(app, None, false);
    }
}

fn forecast(ui: &mut Ui, day: chrono::NaiveDate, ahead: &[u32; 14]) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(14.0 * 18.0, 84.0), Sense::hover());
    let top = ahead.iter().copied().max().unwrap_or(0).max(5) as f32;
    let hover = resp
        .hover_pos()
        .map(|p| ((p.x - rect.left()) / 18.0) as usize);
    for (i, n) in ahead.iter().enumerate() {
        let x = rect.left() + i as f32 * 18.0;
        let h = (*n as f32 / top * 58.0).max(if *n > 0 { 4.0 } else { 2.0 });
        let bar = Rect::from_min_max(
            Pos2::new(x + 3.0, rect.bottom() - 18.0 - h),
            Pos2::new(x + 15.0, rect.bottom() - 18.0),
        );
        let color = if *n == 0 {
            fill_soft()
        } else if i == 0 {
            accent_color()
        } else {
            accent_color().gamma_multiply(if hover == Some(i) { 0.75 } else { 0.4 })
        };
        ui.painter().rect_filled(bar, 3.0, color);
        let date = day + chrono::Days::new(i as u64);
        let name = crate::i18n::day_letter(date);
        ui.painter().text(
            Pos2::new(x + 9.0, rect.bottom() - 6.0),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(10.5),
            if i == 0 { accent_ink() } else { text_muted() },
        );
    }
    if let Some(i) = hover.filter(|i| *i < 14) {
        let date = day + chrono::Days::new(i as u64);
        resp.tip(format!("{}: {}", date.said("%A, %-d %B"), ahead[i]));
    }
}

/// What the card of a set shows.
struct SetCard {
    id: Uuid,
    title: String,
    sub: String,
    due: usize,
    icon: IconKind,
    known: f32,
}

impl SetCard {
    fn of(d: &FlashcardDeck, app: &NoteSysApp) -> Self {
        let n = d.cards.len();
        let known = d.cards.iter().filter(|c| c.stability >= 21.0).count();
        let from_notebook = d.cards.iter().any(|c| c.source_notebook_id.is_some());
        Self {
            id: d.id,
            title: if d.title.trim().is_empty() {
                crate::i18n::say("Untitled").into()
            } else {
                d.title.clone()
            },
            sub: crate::ui::count_of(n, "card"),
            due: due(&app.library.flashcard_decks, Some(d.id), Utc::now()).len(),
            icon: if d.source_note_id.is_some() {
                IconKind::Page
            } else if from_notebook {
                IconKind::Pen
            } else {
                IconKind::Flashcards
            },
            known: known as f32 / n.max(1) as f32,
        }
    }
}

fn set_grid(ui: &mut Ui, list: &[SetCard]) -> Option<Uuid> {
    let gap = 12.0;
    let full = ui.available_width() - 8.0;
    let cols = ((full + gap) / (240.0 + gap)).floor().clamp(1.0, 5.0);
    let w = (full - gap * (cols - 1.0)) / cols;
    let mut picked = None;
    for line in list.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for set in line {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::click());
                let hover = super::motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
                let edge = border_subtle().lerp_to_gamma(accent_color(), hover * 0.6);
                let edge = egui::Stroke::new(1.0_f32, edge);
                ui.painter().rect(
                    rect,
                    CornerRadius::same(16),
                    card_fill(),
                    edge,
                    egui::StrokeKind::Inside,
                );
                let icon = Rect::from_min_size(rect.min + Vec2::new(16.0, 16.0), Vec2::splat(18.0));
                super::icons::paint_icon(ui.painter(), icon, set.icon, accent_ink());
                let name = ui.painter().layout(
                    set.title.clone(),
                    FontId::new(15.0, semibold_family()),
                    text_primary(),
                    f32::INFINITY,
                );
                let clip = rect.shrink2(Vec2::new(16.0, 0.0));
                let at = Pos2::new(icon.right() + 10.0, icon.center().y - name.size().y * 0.5);
                ui.painter_at(clip).galley(at, name, text_primary());
                ui.painter().text(
                    rect.left_top() + Vec2::new(16.0, 54.0),
                    Align2::LEFT_CENTER,
                    &set.sub,
                    FontId::proportional(12.5),
                    text_secondary(),
                );
                if set.due > 0 {
                    ui.painter().text(
                        rect.right_top() + Vec2::new(-16.0, 54.0),
                        Align2::RIGHT_CENTER,
                        crate::i18n::fill("{} due", &[&set.due]),
                        FontId::new(12.5, semibold_family()),
                        accent_ink(),
                    );
                }
                let bar = Rect::from_min_size(
                    rect.left_bottom() + Vec2::new(16.0, -20.0),
                    Vec2::new(rect.width() - 32.0, 4.0),
                );
                ui.painter().rect_filled(bar, 2.0, fill_soft());
                let mut part = bar;
                part.set_width(bar.width() * set.known);
                ui.painter().rect_filled(part, 2.0, status_success());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &set.title)
                });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    picked = Some(set.id);
                }
                let known = (set.known * 100.0).round();
                resp.tip(crate::i18n::fill(
                    "{known} % known for three weeks or longer",
                    &[&known],
                ));
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
    picked
}

enum SetAct {
    Back,
    Review(bool),
    Quiz,
    Export,
    Delete,
    Page(Option<Uuid>),
    Notebook(Uuid, usize),
    Remove(usize),
    Suspend(usize),
    Edit(Uuid),
}

fn show_set(ui: &mut Ui, app: &mut NoteSysApp, id: Uuid) {
    let waiting = due(&app.library.flashcard_decks, Some(id), Utc::now()).len();
    let Some(i) = app.library.flashcard_decks.iter().position(|d| d.id == id) else {
        return;
    };
    let mut act = None;
    let mut save = false;
    let page = app.library.flashcard_decks[i].source_note_id;
    if action_button(
        ui,
        Some(IconKind::ChevronLeft),
        crate::i18n::say("Study"),
        false,
    )
    .clicked()
    {
        act = Some(SetAct::Back);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let deck = &mut app.library.flashcard_decks[i];
        if page.is_some() {
            title(ui, &deck.title);
        } else {
            let field = egui::TextEdit::singleline(&mut deck.title)
                .font(FontId::new(38.0, display_family()))
                .frame(egui::Frame::NONE)
                .hint_text(crate::i18n::say("Name"))
                .desired_width(ui.available_width() - 420.0);
            save |= ui.add(field).lost_focus();
        }
        let n = deck.cards.len();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = action_button(ui, Some(IconKind::MoreDots), "", false);
            egui::Popup::menu(&more).show(|ui| {
                crate::ui::widgets::fit_menu(ui);
                if n > 0 && cmd_row(ui, IconKind::Play, "Go through all cards", false).clicked() {
                    act = Some(SetAct::Review(true));
                    ui.close();
                }
                if cmd_row(ui, IconKind::Export, "Export for Anki\u{2026}", false).clicked() {
                    act = Some(SetAct::Export);
                    ui.close();
                }
                if page.is_none() {
                    menu_divider(ui);
                    if cmd_row(ui, IconKind::Trash, "Delete set", true).clicked() {
                        act = Some(SetAct::Delete);
                        ui.close();
                    }
                }
            });
            if page.is_some()
                && action_button(
                    ui,
                    Some(IconKind::Page),
                    crate::i18n::say("Open page"),
                    false,
                )
                .clicked()
            {
                act = Some(SetAct::Page(None));
            }
            if n > 1 && action_button(ui, None, crate::i18n::say("Quiz"), false).clicked() {
                act = Some(SetAct::Quiz);
            }
            let label = if waiting > 0 {
                crate::i18n::fill("Review {waiting}", &[&waiting])
            } else {
                crate::i18n::say("Nothing due").to_owned()
            };
            ui.add_enabled_ui(waiting > 0, |ui| {
                if action_button(ui, Some(IconKind::Play), &label, true).clicked() {
                    act = Some(SetAct::Review(false));
                }
            });
        });
    });
    if page.is_some() {
        ui.label(
            RichText::new(crate::i18n::say(
                "These cards are written in a page. Change them there.",
            ))
            .color(text_secondary()),
        );
    } else {
        let picture = action_button(
            ui,
            Some(IconKind::Image),
            crate::i18n::say("Cards from a picture\u{2026}"),
            false,
        );
        if picture.clicked() {
            super::picture_cards::open(app);
        }
        group(ui, "New card", "", |ui| {
            row(ui, true, crate::i18n::say("Question"), |ui| {
                ui.add(line_edit(&mut app.study.new_card_q).desired_width(420.0));
            });
            row(ui, false, crate::i18n::say("Answer"), |ui| {
                ui.add(line_edit(&mut app.study.new_card_a).desired_width(420.0));
            });
            row(ui, false, "", |ui| {
                let q = app.study.new_card_q.trim().to_owned();
                let a = app.study.new_card_a.trim().to_owned();
                ui.add_enabled_ui(!q.is_empty() && !a.is_empty(), |ui| {
                    let one =
                        action_button(ui, Some(IconKind::Plus), crate::i18n::say("Add"), true)
                            .clicked();
                    let two =
                        action_button(ui, None, crate::i18n::say("Add in both directions"), false)
                            .clicked();
                    if one || two {
                        let cards = &mut app.library.flashcard_decks[i].cards;
                        if two {
                            cards.extend(Flashcard::bidirectional_pair(&q, &a, None, None));
                        } else {
                            cards.push(Flashcard::new(q, a));
                        }
                        app.study.new_card_q.clear();
                        app.study.new_card_a.clear();
                        save = true;
                    }
                });
            });
        });
    }
    let deck = &mut app.library.flashcard_decks[i];
    if !deck.cards.is_empty() {
        group(ui, "Cards", "", |ui| {
            for (n, c) in deck.cards.iter_mut().enumerate() {
                if app.study.editing == Some(c.id) {
                    save |= edit_row(ui, n, c, &mut app.study.editing);
                } else {
                    card_row(ui, n, c, page.is_some(), &mut act);
                }
            }
        });
    }
    if save {
        app.persist_library();
    }
    match act {
        None => {}
        Some(SetAct::Back) => app.study.selected_deck_id = None,
        Some(SetAct::Review(all)) => start(app, Some(id), all),
        Some(SetAct::Quiz) => start_quiz(app, i),
        Some(SetAct::Export) => export_anki(app, i),
        Some(SetAct::Delete) => {
            // The whole library is saved in one file, which the daily backup also holds.
            let gone = app.library.flashcard_decks.remove(i);
            app.study.selected_deck_id = None;
            app.persist_library();
            app.study.deleted = Some(gone.clone());
            app.notify_undoable(
                crate::i18n::fill("“{}” deleted", &[&gone.title]),
                super::state::Undo::Deck,
            );
        }
        Some(SetAct::Page(block)) => {
            if let Some(page) = page {
                open_page(ui.ctx(), app, page, block);
            }
        }
        Some(SetAct::Notebook(nb, p)) => app.open_notebook_by_id(nb, Some(p)),
        Some(SetAct::Remove(n)) => {
            app.library.flashcard_decks[i].cards.remove(n);
            app.persist_library();
        }
        Some(SetAct::Edit(card)) => app.study.editing = Some(card),
        Some(SetAct::Suspend(n)) => {
            let c = &mut app.library.flashcard_decks[i].cards[n];
            c.suspended = !c.suspended;
            app.persist_library();
        }
    }
}

fn when(c: &Flashcard) -> String {
    if c.suspended {
        return crate::i18n::say("Paused").into();
    }
    if is_new(c) {
        return "New".into();
    }
    let days =
        (c.next_review.with_timezone(&Local).date_naive() - Local::now().date_naive()).num_days();
    match days {
        ..=0 => "Due".into(),
        1 => crate::i18n::say("Tomorrow").into(),
        2..=45 => crate::i18n::fill("In {days} days", &[&days]),
        46..=700 => crate::i18n::fill("In {} months", &[&((days as f32 / 30.4).round())]),
        _ => crate::i18n::fill("In {} years", &[&((days as f32 / 365.0).round())]),
    }
}

fn edit_row(ui: &mut Ui, n: usize, c: &mut Flashcard, open: &mut Option<Uuid>) -> bool {
    if n > 0 {
        menu_divider(ui);
    }
    let w = ui.available_width();
    for (text, hint) in [
        (&mut c.question_text, crate::i18n::say("Question")),
        (&mut c.answer_text, crate::i18n::say("Answer")),
    ] {
        ui.add(
            egui::TextEdit::multiline(text)
                .hint_text(hint)
                .desired_rows(1)
                .desired_width(w),
        );
    }
    let done = action_button(ui, None, crate::i18n::say("Done"), true).clicked();
    if done {
        *open = None;
    }
    done
}

fn card_row(ui: &mut Ui, n: usize, c: &Flashcard, fixed: bool, act: &mut Option<SetAct>) {
    if n > 0 {
        menu_divider(ui);
    }
    ui.push_id(c.id, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let w = ui.available_width() - 190.0;
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.label(
                    RichText::new(&c.question_text)
                        .size(14.5)
                        .color(text_primary()),
                );
                let answer = match (c.answer_text.is_empty(), c.answer_strokes.is_empty()) {
                    (false, _) => c.answer_text.as_str(),
                    (true, false) => crate::i18n::say("Handwriting"),
                    (true, true) if c.image.is_some() => crate::i18n::say("Part of a picture"),
                    _ => crate::i18n::say("No answer yet"),
                };
                ui.label(RichText::new(answer).size(13.0).color(text_secondary()));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let more = widgets_icon(ui, IconKind::MoreDots, crate::i18n::say("Options"));
                egui::Popup::menu(&more).show(|ui| {
                    crate::ui::widgets::fit_menu(ui);
                    if fixed && cmd_row(ui, IconKind::Page, "Show in the page", false).clicked() {
                        *act = Some(SetAct::Page(c.source_block_id));
                        ui.close();
                    }
                    if let (Some(nb), Some(p)) = (c.source_notebook_id, c.source_page)
                        && cmd_row(
                            ui,
                            IconKind::Page,
                            &crate::i18n::fill("Open page {}", &[&(p + 1)]),
                            false,
                        )
                        .clicked()
                    {
                        *act = Some(SetAct::Notebook(nb, p));
                        ui.close();
                    }
                    if !fixed && cmd_row(ui, IconKind::Pen, "Edit", false).clicked() {
                        *act = Some(SetAct::Edit(c.id));
                        ui.close();
                    }
                    let label = if c.suspended {
                        crate::i18n::say("Resume")
                    } else {
                        crate::i18n::say("Pause")
                    };
                    if cmd_row(ui, IconKind::Pause, label, false).clicked() {
                        *act = Some(SetAct::Suspend(n));
                        ui.close();
                    }
                    if !fixed && cmd_row(ui, IconKind::Trash, "Delete card", true).clicked() {
                        *act = Some(SetAct::Remove(n));
                        ui.close();
                    }
                });
                let text = when(c);
                let color = if text == "Due" || text == "New" {
                    accent_ink()
                } else {
                    text_muted()
                };
                ui.label(RichText::new(text).size(12.5).color(color));
            });
        });
        ui.add_space(6.0);
    });
}

fn widgets_icon(ui: &mut Ui, icon: IconKind, tip: &str) -> egui::Response {
    super::icons::dark_icon_button(ui, icon, false, tip, super::grid::COMPACT)
}

pub fn open_page(ctx: &egui::Context, app: &mut NoteSysApp, page: Uuid, block: Option<Uuid>) {
    app.library_ui.section = LibrarySection::Knowledge;
    app.knowledge_space.active_section = KnowledgeSection::Notes;
    super::knowledge_panes::open_page(&mut app.knowledge_space, page);
    if let Some(b) = block {
        super::knowledge_panes::scroll_to_block(ctx, b);
    }
}

fn import_anki(app: &mut NoteSysApp) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(crate::i18n::say("Anki"), &["apkg", "colpkg", "tsv", "txt"])
        .pick_file()
    else {
        return;
    };
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let read = if matches!(ext.as_deref(), Some("apkg" | "colpkg")) {
        std::fs::File::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|f| {
                anki_package::read(std::io::BufReader::new(f), |name, bytes| {
                    crate::engine::knowledge_blocks::store_bytes(name, bytes).ok()
                })
            })
    } else {
        std::fs::read(&path).map_err(|e| e.to_string()).map(|raw| {
            let name = path
                .file_stem()
                .map_or_else(|| "Anki".into(), |s| s.to_string_lossy().into_owned());
            let deck = anki_fsrs::import_deck_anki_tsv(&name, &String::from_utf8_lossy(&raw));
            anki_package::Imported {
                decks: vec![deck],
                sounds: 0,
            }
        })
    };
    let got = match read {
        Ok(got) => got,
        Err(e) => {
            app.notify(crate::i18n::fill("Could not read the file: {e}", &[&e]));
            return;
        }
    };
    let cards = got.decks.iter().map(|d| d.cards.len()).sum();
    if cards == 0 {
        app.notify("There are no cards in this file");
        return;
    }
    let mut said = crate::i18n::fill("{} added", &[&(crate::ui::count_of(cards, "card"))]);
    if got.sounds > 0 {
        said.push_str(&crate::i18n::fill(
            ". {} in them stayed behind",
            &[&(crate::ui::count_of(got.sounds, "sound"))],
        ));
    }
    app.notify(said);
    app.study.selected_deck_id = match &got.decks[..] {
        [one] => Some(one.id),
        _ => None,
    };
    app.library.flashcard_decks.extend(got.decks);
    app.persist_library();
}

fn export_anki(app: &mut NoteSysApp, i: usize) {
    let deck = &app.library.flashcard_decks[i];
    let name: String = deck
        .title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let Some(dest) = rfd::FileDialog::new()
        .add_filter(crate::i18n::say("Anki package"), &["apkg"])
        .add_filter(crate::i18n::say("Text"), &["tsv"])
        .set_file_name(format!("{name}.apkg"))
        .save_file()
    else {
        return;
    };
    let text = dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
    let bytes = if text {
        Ok(anki_fsrs::export_deck_anki_tsv(deck).into_bytes())
    } else {
        anki_package::make(&[deck], Utc::now(), super::picture_cards::for_export)
    };
    let done = bytes.and_then(|b| {
        crate::engine::atomic_save::write_atomic_checked(&dest, &b, None).map(|_| ())
    });
    app.notify(match done {
        Ok(()) => crate::i18n::fill("Saved to {}", &[&dest.display()]),
        Err(e) => crate::i18n::fill("Could not export: {e}", &[&e]),
    });
}

// ---- review -----------------------------------------------------------------------------------

fn next_text(c: &Flashcard, r: FsrsRating) -> String {
    let mut c = c.clone();
    let days = review_card_fsrs_v5(&mut c, r, RETENTION);
    match days.round() as i64 {
        0 => "10 min".into(),
        1 => "1 day".into(),
        d @ 2..=30 => crate::i18n::fill("{d} days", &[&d]),
        d @ 31..=364 => crate::i18n::fill("{} months", &[&((d as f32 / 30.4).round().max(1.0))]),
        d => crate::i18n::fill("{} years", &[&format_args!("{:.1}", d as f32 / 365.0)]),
    }
}

fn show_review(ui: &mut Ui, app: &mut NoteSysApp) {
    // Cards may have been changed or deleted since the review was started.
    while let Some(at) = app.study.review.queue.front().copied() {
        if card_of(&mut app.library.flashcard_decks, at).is_some() {
            break;
        }
        app.study.review.queue.pop_front();
        app.study.review.total = app.study.review.total.saturating_sub(1);
    }
    let mut close = ui.input(|i| i.key_pressed(Key::Escape));
    let me = &app.study.review;
    let share = me.done as f32 / me.total.max(1) as f32;
    ui.horizontal(|ui| {
        close |= action_button(
            ui,
            Some(IconKind::ChevronLeft),
            crate::i18n::say("Done"),
            false,
        )
        .clicked();
        let bar_w = (ui.available_width() - 220.0).clamp(80.0, 520.0);
        let (bar, _) = ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
        ui.painter().rect_filled(bar, 3.0, fill_soft());
        let shown = super::motion::tween(
            ui.ctx(),
            egui::Id::unique("study_review_bar"),
            share,
            0.25,
            super::motion::EASE_OUT,
        );
        let mut part = bar;
        part.set_width(bar.width() * shown.clamp(0.0, 1.0));
        ui.painter().rect_filled(part, 3.0, accent_color());
        ui.label(
            RichText::new(crate::i18n::fill("{} of {}", &[&me.done, &me.total]))
                .color(text_secondary()),
        );
        if me.before.is_some()
            && action_button(ui, Some(IconKind::Undo), crate::i18n::say("Undo"), false).clicked()
        {
            app.study.undo_wanted = true;
        }
    });
    if std::mem::take(&mut app.study.undo_wanted)
        && let Some((deck, card, right)) = app.study.review.before.take()
    {
        let at = (deck, card.id);
        if let Some(c) = card_of(&mut app.library.flashcard_decks, at) {
            *c = *card;
        }
        let me = &mut app.study.review;
        me.queue.retain(|q| *q != at);
        me.queue.push_front(at);
        me.done = me.done.saturating_sub(usize::from(right));
        me.right = me.right.saturating_sub(usize::from(right));
        app.study.show_answer = true;
        app.persist_library();
    }
    ui.add_space(24.0);
    let Some(at) = app.study.review.queue.front().copied() else {
        finished(ui, app, &mut close);
        if close {
            app.study.review = Review::default();
        }
        return;
    };
    let deck = app
        .library
        .flashcard_decks
        .iter()
        .find(|d| d.id == at.0)
        .map(|d| (d.title.clone(), d.source_note_id));
    let Some(card) = card_of(&mut app.library.flashcard_decks, at).cloned() else {
        return;
    };
    let (name, page) = deck.unwrap_or_default();
    let mut rating = None;
    let mut source = false;
    let scroll = egui::ScrollArea::vertical()
        .id_salt("study_review")
        .auto_shrink([false, false]);
    scroll.show(ui, |ui| {
        ui.vertical_centered(|ui| {
            let w = ui.available_width().min(620.0);
            ui.set_max_width(w);
            let open = &mut app.study.show_answer;
            rating = swipe_face(ui, &mut app.study.review, &card, &name, open);
            ui.add_space(16.0);
            if app.study.show_answer {
                ui.horizontal(|ui| {
                    let gap = 10.0;
                    ui.spacing_mut().item_spacing.x = gap;
                    let bw = (w - gap * 3.0) / 4.0;
                    let colors = [
                        ACCENT_DANGER,
                        status_warning(),
                        status_success(),
                        // Not the accent, which can look like any of the others.
                        status_easy(),
                    ];
                    for (n, r) in FsrsRating::ALL.into_iter().enumerate() {
                        if rate_button(ui, bw, n, r, &next_text(&card, r), colors[n]) {
                            rating = Some(r);
                        }
                    }
                });
                ui.add_space(10.0);
                let from = page.is_some() || card.source_notebook_id.is_some();
                if from
                    && action_button(
                        ui,
                        Some(IconKind::Page),
                        crate::i18n::say("Show where it is from"),
                        false,
                    )
                    .clicked()
                {
                    source = true;
                }
            } else {
                let space = ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter));
                if action_button(ui, None, crate::i18n::say("Show the answer"), true)
                    .tip("Space")
                    .clicked()
                    || space
                {
                    app.study.show_answer = true;
                }
            }
            ui.add_space(24.0);
        })
    });
    if source {
        if let Some(page) = page {
            open_page(ui.ctx(), app, page, card.source_block_id);
        } else if let Some(nb) = card.source_notebook_id {
            app.open_notebook_by_id(nb, card.source_page);
        }
        return;
    }
    if let Some(r) = rating {
        let right = r != FsrsRating::Again;
        if let Some(c) = card_of(&mut app.library.flashcard_decks, at) {
            review_card_fsrs_v5(c, r, RETENTION);
        }
        let today = Local::now().date_naive();
        app.library.exam_stats.answered(right, today);
        let me = &mut app.study.review;
        let from = std::mem::take(&mut me.swipe.x);
        me.swipe.leaving = Some(Leaving {
            card: Box::new(card.clone()),
            set: name,
            from,
            to: if right { 760.0 } else { -760.0 },
            since: ui.input(|i| i.time),
        });
        me.before = Some((at.0, Box::new(card), right));
        me.queue.pop_front();
        if right {
            me.done += 1;
            me.right += 1;
        } else {
            // It comes again after a few others.
            let to = me.queue.len().min(4);
            me.queue.insert(to, at);
        }
        app.study.show_answer = false;
        app.study.due = Some((
            due_count(app).saturating_sub(usize::from(right)),
            Instant::now(),
        ));
        app.persist_library();
    }
    if close {
        app.study.review = Review::default();
    }
}

/// The card on top of the others. It follows the finger, and flies off once it is rated.
fn swipe_face(
    ui: &mut Ui,
    me: &mut Review,
    card: &Flashcard,
    set: &str,
    open: &mut bool,
) -> Option<FsrsRating> {
    use egui::emath::TSTransform;
    let still = super::motion::reduced(ui.ctx());
    let now = ui.input(|i| i.time);
    if let Some(l) = &me.swipe.leaving
        && (still || (now - l.since) as f32 > LEAVING)
    {
        me.swipe.leaving = None;
    }
    let gone = me.swipe.leaving.as_ref();
    let gone = gone
        .map_or(1.0, |l| (now - l.since) as f32 / LEAVING)
        .clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - gone) * (1.0 - gone);
    let top = ui.cursor().min;
    let wide = ui.available_width();

    // The edges of the next cards. They come up as the top one leaves.
    let last = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(egui::Id::unique("study_face")));
    let height = last.unwrap_or(240.0);
    let behind = me.queue.len().saturating_sub(1).min(2);
    for i in (1..=behind).rev() {
        let depth = i as f32 + 1.0 - eased;
        let inset = 14.0 * depth;
        let edge = Rect::from_min_size(
            top + Vec2::new(inset, height - 40.0 + 8.0 * depth),
            Vec2::new(wide - 2.0 * inset, 40.0),
        );
        let alpha = (1.0 - 0.3 * depth).clamp(0.0, 1.0);
        let fill = card_fill().lerp_to_gamma(text_primary(), 0.05 * depth);
        ui.painter()
            .rect_filled(edge, 20.0, fill.gamma_multiply(alpha));
    }

    let x = me.swipe.x;
    let grow = 0.96 + 0.04 * eased;
    let center = Vec2::new(top.x + wide * 0.5, top.y + height * 0.5);
    let place = TSTransform::new(center * (1.0 - grow) + Vec2::new(x, x.abs() * 0.04), grow);
    let drawn = ui.with_visual_transform(place, |ui| {
        face(ui, card, set, *open);
    });
    let rect = drawn.response.rect;
    let height = rect.height();
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("study_face"), height));

    let id = egui::Id::unique(("study_swipe", card.id));
    let touch = ui.interact(rect, id, Sense::click_and_drag());
    let mut rating = None;
    if touch.dragged() {
        let by = touch.drag_delta().x;
        // Without an answer in sight it only gives a little.
        me.swipe.x += if *open { by } else { by * 0.25 };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if touch.drag_stopped() {
        let speed = ui.input(|i| i.pointer.velocity().x);
        if *open {
            rating = swiped(x, speed);
        } else if x.abs() > 12.0 {
            *open = true;
        }
    } else if x != 0.0 {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        me.swipe.x = if x.abs() < 0.5 {
            0.0
        } else {
            x * (-16.0 * dt).exp()
        };
        ui.ctx().request_repaint();
    }
    if touch.clicked() && !*open {
        *open = true;
    }

    // What letting go will do.
    if *open && x.abs() > 8.0 {
        let share = (x.abs() / SWIPE).min(1.0);
        let (color, word) = match x > 0.0 {
            true => (status_success(), crate::i18n::say(FsrsRating::Good.label())),
            false => (ACCENT_DANGER, FsrsRating::Again.label()),
        };
        let moved = rect.translate(Vec2::new(x, x.abs() * 0.04));
        let p = ui.painter();
        let line = egui::Stroke::new(2.0, color.gamma_multiply(share));
        p.rect_stroke(moved, 20.0, line, egui::StrokeKind::Inside);
        let at = egui::pos2(moved.center().x, moved.bottom() - 28.0);
        let font = FontId::new(15.0, semibold_family());
        let galley = p.layout_no_wrap(word.to_owned(), font, ink_on(color));
        let pill = Rect::from_center_size(at, galley.size() + Vec2::new(28.0, 12.0));
        p.rect_filled(pill, pill.height() * 0.5, color.gamma_multiply(share));
        let ink = ink_on(color).gamma_multiply(share);
        p.galley_with_override_text_color(pill.center() - galley.size() * 0.5, galley, ink);
    }

    if let Some(l) = &me.swipe.leaving {
        let by = Vec2::new(l.from + (l.to - l.from) * eased, 0.0);
        let mut over = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("study_leaving")
                .max_rect(Rect::from_min_size(top, Vec2::new(wide, height))),
        );
        over.disable();
        over.set_opacity(1.0 - eased);
        over.with_visual_transform(TSTransform::from_translation(by), |ui| {
            face(ui, &l.card, &l.set, true);
        });
        ui.ctx().request_repaint();
    }
    rating
}

/// Question and answer on one card. The answer slides in below, so that both stay in sight.
fn face(ui: &mut Ui, card: &Flashcard, set: &str, open: bool) {
    let look = egui::Frame::new()
        .fill(card_fill())
        .corner_radius(20)
        .inner_margin(egui::Margin::symmetric(28, 24));
    look.show_or_glass(ui, crate::ui::surfaces::Elevation::Popover, |ui| {
        let w = ui.available_width();
        ui.set_width(w);
        ui.set_min_height(240.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(set).size(12.5).color(text_muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if is_new(card) {
                    status_pill(ui, "New", accent_color());
                }
            });
        });
        ui.add_space(20.0);
        let big = if card.question_text.chars().count() > 160 {
            17.0
        } else {
            22.0
        };
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(&card.question_text)
                    .size(big)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ink(ui, &card.question_strokes, w);
            super::picture_cards::face(ui, card, open);
        });
        let show = super::motion::tween(
            ui.ctx(),
            egui::Id::unique(("study_answer", card.id)),
            if open { 1.0 } else { 0.0 },
            0.22,
            super::motion::EASE_OUT,
        );
        if show > 0.01 && open {
            ui.scope(|ui| {
                ui.set_opacity(show.clamp(0.0, 1.0));
                ui.add_space(18.0 + 8.0 * (1.0 - show));
                ui.separator();
                ui.add_space(14.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(&card.answer_text)
                            .size(17.0)
                            .color(text_primary()),
                    );
                    ink(ui, &card.answer_strokes, w);
                });
            });
        }
    });
}

/// Handwriting on a card.
fn ink(ui: &mut Ui, strokes: &[crate::model::ink::Stroke], width: f32) {
    if strokes.is_empty() {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.min(420.0), 160.0), Sense::hover());
    super::preview::paint_ink_fitted(ui.painter(), rect, strokes);
}

fn rate_button(ui: &mut Ui, w: f32, n: usize, r: FsrsRating, next: &str, color: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::click());
    let hover = super::motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
    let fill = color.gamma_multiply(0.12 + 0.10 * hover);
    ui.painter().rect_filled(rect, 12.0, fill);
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 9.0),
        Align2::CENTER_CENTER,
        crate::i18n::say(r.label()),
        FontId::new(14.5, semibold_family()),
        text_primary(),
    );
    ui.painter().text(
        rect.center() + Vec2::new(0.0, 10.0),
        Align2::CENTER_CENTER,
        next,
        FontId::proportional(11.5),
        text_secondary(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, crate::i18n::say(r.label()))
    });
    let key = [Key::Num1, Key::Num2, Key::Num3, Key::Num4][n];
    let good = r == FsrsRating::Good;
    let pressed = ui.input(|i| {
        i.key_pressed(key) || (good && (i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)))
    });
    resp.tip(crate::i18n::fill("Key {}", &[&(n + 1)])).clicked() || pressed
}

fn finished(ui: &mut Ui, app: &mut NoteSysApp, close: &mut bool) {
    let more = due(
        &app.library.flashcard_decks,
        app.study.review.from,
        Utc::now(),
    )
    .len();
    let me = &app.study.review;
    let n = me.done;
    let mut go = false;
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        progress_ring(ui, 1.0, 72.0, status_success());
        ui.add_space(14.0);
        ui.label(
            RichText::new(crate::i18n::say("Done"))
                .size(28.0)
                .family(semibold_family())
                .color(text_primary()),
        );
        ui.label(
            RichText::new(match n {
                0 => crate::i18n::say("There was nothing to review").to_owned(),
                1 => "1 card reviewed".to_owned(),
                n => crate::i18n::fill("{n} cards reviewed", &[&n]),
            })
            .color(text_secondary()),
        );
        ui.add_space(14.0);
        if more > 0 {
            go = action_button(ui, None, &crate::i18n::fill("{more} more", &[&more]), false)
                .clicked();
        }
        *close |= action_button(ui, None, crate::i18n::say("Back to Study"), true).clicked();
    });
    if go {
        start(app, app.study.review.from, false);
        *close = false;
    }
}

// ---- statistics -------------------------------------------------------------------------------

fn statistics(ui: &mut Ui, app: &NoteSysApp) {
    let today = Local::now().date_naive();
    let stats = &app.library.exam_stats;
    ui.label(
        RichText::new(if stats.total_reviewed == 0 {
            crate::i18n::say("No reviews yet").to_owned()
        } else {
            let right = stats.total_correct as f32 / stats.total_reviewed as f32 * 100.0;
            crate::i18n::fill(
                "{} reviews, {right} % known",
                &[&stats.total_reviewed, &format_args!("{:.0}", right)],
            )
        })
        .color(text_secondary()),
    );
    ui.add_space(6.0);
    let (mut mastered, mut learning, mut unseen) = (0usize, 0usize, 0usize);
    let mut scatter_pts: Vec<(f32, f32)> = Vec::new();
    let mut radar_axes: Vec<(String, f32)> = Vec::new();
    let mut daily = [0u32; 56];
    let now_utc = chrono::Utc::now();
    for deck in &app.library.flashcard_decks {
        let mut d_mast = 0usize;
        for card in &deck.cards {
            if card.repetitions >= 3 {
                mastered += 1;
                d_mast += 1;
            } else if card.repetitions > 0 {
                learning += 1;
            } else {
                unseen += 1;
            }
            if card.stability > 0.0 || card.difficulty > 0.0 {
                scatter_pts.push((
                    (card.difficulty / 10.0).clamp(0.0, 1.0),
                    (card.stability / 30.0).clamp(0.0, 1.0),
                ));
            }
            if let Some(last) = card.last_reviewed_at {
                let age = (now_utc - last).num_days();
                if (0..56).contains(&age) {
                    daily[55 - age as usize] = daily[55 - age as usize].saturating_add(1);
                }
            }
        }
        if !deck.cards.is_empty() && radar_axes.len() < 6 {
            radar_axes.push((
                deck.title.chars().take(10).collect(),
                d_mast as f32 / deck.cards.len() as f32,
            ));
        }
    }
    ui.horizontal(|ui| {
        super::nsm::streak_badge(ui, app.library.exam_stats.streak(today));
    });
    ui.add_space(6.0);
    ui.columns(2, |cols| {
        super::nsm::contributions_heatmap_card(
            &mut cols[0],
            crate::i18n::say("Review Activity (8 Weeks)"),
            Some(crate::i18n::say("Daily reviews")),
            &daily,
        );
        cols[0].add_space(8.0);
        super::nsm::donut_chart_card(
            &mut cols[0],
            crate::i18n::say("Card Mastery Breakdown"),
            None,
            &[
                (crate::i18n::say("Mastered"), mastered as f32),
                (crate::i18n::say("Learning"), learning as f32),
                (crate::i18n::say("Unseen"), unseen as f32),
            ],
        );
        super::nsm::funnel_chart_card(
            &mut cols[1],
            crate::i18n::say("Active Recall Funnel"),
            None,
            &[
                (
                    crate::i18n::say("Total Cards"),
                    (mastered + learning + unseen) as f32,
                ),
                (crate::i18n::say("Reviewed"), (mastered + learning) as f32),
                (crate::i18n::say("Mastered"), mastered as f32),
            ],
        );
        cols[1].add_space(8.0);
        super::nsm::scatter_chart_card(
            &mut cols[1],
            crate::i18n::say("FSRS Memory Curve"),
            Some(crate::i18n::say("Difficulty vs Stability")),
            &scatter_pts,
            crate::i18n::say("Difficulty"),
            crate::i18n::say("Stability"),
        );
    });
    if radar_axes.len() >= 3 {
        ui.add_space(8.0);
        let borrowed: Vec<(&str, f32)> = radar_axes.iter().map(|(s, v)| (s.as_str(), *v)).collect();
        super::nsm::radar_chart_card(ui, crate::i18n::say("Deck Mastery Radar"), None, &borrowed);
    }
}

// ---- quiz -------------------------------------------------------------------------------------

pub fn build_quiz_options_for_card(card_idx: usize, cards: &[Flashcard]) -> (Vec<String>, usize) {
    let c = &cards[card_idx];
    let mut options = vec![c.answer_text.clone()];
    // Prefer AI-generated plausible distractors when present.
    for w in &c.wrong_options {
        let wt = w.trim();
        if !wt.is_empty()
            && options.len() < 4
            && !options.iter().any(|o| o.eq_ignore_ascii_case(wt))
        {
            options.push(wt.to_string());
        }
    }
    // Fallback to other cards' answers in the deck if fewer than 4 options.
    for (j, other) in cards.iter().enumerate() {
        if j != card_idx
            && options.len() < 4
            && !options
                .iter()
                .any(|o| o.eq_ignore_ascii_case(&other.answer_text))
        {
            options.push(other.answer_text.clone());
        }
    }
    let rot = card_idx % options.len().max(1);
    options.rotate_right(rot);
    (options, rot)
}

fn start_quiz(app: &mut NoteSysApp, deck_idx: usize) {
    let cards = &app.library.flashcard_decks[deck_idx].cards;
    app.study.quiz_questions = cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (options, correct_idx) = build_quiz_options_for_card(i, cards);
            super::state::QuizQuestion {
                card_id: c.id,
                question: c.question_text.clone(),
                options,
                correct_idx,
                source_notebook_id: c.source_notebook_id,
                source_page: c.source_page,
            }
        })
        .collect();
    app.study.quiz_idx = 0;
    app.study.quiz_score = 0;
    app.study.quiz_selected = None;
    app.study.quiz_mode = true;
}

fn show_quiz(ui: &mut Ui, app: &mut NoteSysApp) {
    let total = app.study.quiz_questions.len();
    let at = app.study.quiz_idx;
    let mut close = ui.input(|i| i.key_pressed(Key::Escape));
    ui.horizontal(|ui| {
        close |= action_button(
            ui,
            Some(IconKind::ChevronLeft),
            crate::i18n::say("Done"),
            false,
        )
        .clicked();
        if at < total {
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Question {} of {total}",
                    &[&(at + 1), &total],
                ))
                .color(text_secondary()),
            );
        }
    });
    if close {
        app.study.quiz_mode = false;
        return;
    }
    ui.add_space(24.0);
    if at >= total {
        let score = app.study.quiz_score;
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            let share = score as f32 / total.max(1) as f32;
            progress_ring(ui, share, 72.0, accent_color());
            ui.add_space(14.0);
            ui.label(
                RichText::new(crate::i18n::fill(
                    "{score} of {total} right",
                    &[&score, &total],
                ))
                .size(28.0)
                .family(semibold_family())
                .color(text_primary()),
            );
            ui.add_space(14.0);
            if action_button(ui, None, crate::i18n::say("Back to the set"), true).clicked() {
                app.study.quiz_mode = false;
            }
        });
        return;
    }
    let q = app.study.quiz_questions[at].clone();
    let mut picked = None;
    let mut next = false;
    let mut source = false;
    ui.vertical_centered(|ui| {
        ui.set_max_width(ui.available_width().min(620.0));
        ui.label(
            RichText::new(&q.question)
                .size(20.0)
                .family(semibold_family())
                .color(text_primary()),
        );
        ui.add_space(16.0);
        for (i, opt) in q.options.iter().enumerate() {
            let state = app
                .study
                .quiz_selected
                .map(|sel| (sel == i, i == q.correct_idx));
            let key = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
            let typed = key.get(i).is_some_and(|k| ui.input(|s| s.key_pressed(*k)));
            if super::study_tools::choice(ui, i, opt, state) || (typed && state.is_none()) {
                picked = Some(i);
            }
            ui.add_space(8.0);
        }
        if let Some(sel) = app.study.quiz_selected {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                next = action_button(ui, None, crate::i18n::say("Next"), true).clicked()
                    || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                source = sel != q.correct_idx
                    && q.source_page.is_some()
                    && action_button(
                        ui,
                        Some(IconKind::Page),
                        crate::i18n::say("Show where it is from"),
                        false,
                    )
                    .clicked();
            });
        }
    });
    if let Some(i) = picked {
        app.study.quiz_selected = Some(i);
        let right = i == q.correct_idx;
        let today = Local::now().date_naive();
        app.library.exam_stats.answered(right, today);
        if right {
            app.study.quiz_score += 1;
        } else if let Some(deck) = app.study.selected_deck_id
            && let Some(c) = card_of(&mut app.library.flashcard_decks, (deck, q.card_id))
        {
            // What was not known in the quiz comes up in the next review.
            review_card_fsrs_v5(c, FsrsRating::Again, RETENTION);
        }
        app.persist_library();
    } else if next {
        app.study.quiz_idx += 1;
        app.study.quiz_selected = None;
    } else if source && let Some(nb) = q.source_notebook_id {
        app.study.quiz_mode = false;
        app.open_notebook_by_id(nb, q.source_page);
    }
}

impl NoteSysApp {
    /// Runs before every frame: the flight's clock, and the tasks it shares with the rest.
    pub fn follow_flight(&mut self, ctx: &egui::Context) {
        use super::flight::FlightNews;
        match self.study.flight.tick(ctx) {
            Some(FlightNews::Landed) => self.notify("Focus flight complete. Welcome back!"),
            Some(FlightNews::Back(away)) => {
                let minutes = away.as_secs().div_ceil(60);
                let word = if minutes == 1 {
                    crate::i18n::say("minute")
                } else {
                    crate::i18n::say("minutes")
                };
                self.notify(format!(
                    "A little turbulence: {minutes} {word} away. Back on course."
                ));
            }
            None => {}
        }
        let flight = &mut self.study.flight;
        let ks = &mut self.knowledge_space;
        if let Some(id) = flight.task_done.take()
            && let Some(task) = ks.tasks.iter_mut().find(|t| t.id == id)
        {
            task.done = true;
            ks.dirty = true;
        }
        flight.open_tasks.clear();
        if flight.is_panel_open() && !flight.is_active() {
            let mut open: Vec<_> = ks.tasks.iter().filter(|t| !t.done).collect();
            // Those with the nearest date first.
            open.sort_by_key(|t| (t.due_date.is_none(), t.due_date.as_deref()));
            let next = open.iter().take(3).map(|t| (t.id, t.title.clone()));
            flight.open_tasks.extend(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_swipe_rates_a_card() {
        assert_eq!(swiped(60.0, 0.0), None);
        assert_eq!(swiped(130.0, 0.0), Some(FsrsRating::Good));
        assert_eq!(swiped(-130.0, 0.0), Some(FsrsRating::Again));
        assert_eq!(swiped(40.0, 1500.0), Some(FsrsRating::Good));
        assert_eq!(swiped(40.0, -1500.0), None, "thrown back");
    }

    #[test]
    fn quiz_prefers_ai_wrong_options_and_falls_back_to_deck_answers() {
        let mut c1 = Flashcard::new("What is F?", "m * a");
        c1.wrong_options = vec!["m / a".into(), "m + a".into(), "a / m".into()];
        let c2 = Flashcard::new("What is p?", "m * v");

        let deck = vec![c1, c2];
        let (opts0, corr0) = build_quiz_options_for_card(0, &deck);
        assert_eq!(opts0.len(), 4);
        assert_eq!(opts0[corr0], "m * a");
        assert!(opts0.contains(&"m / a".to_string()));
        assert!(
            !opts0.contains(&"m * v".to_string()),
            "AI distractors fill all 3 wrong slots"
        );

        let (opts1, corr1) = build_quiz_options_for_card(1, &deck);
        assert_eq!(opts1.len(), 2);
        assert_eq!(opts1[corr1], "m * v");
        assert!(opts1.contains(&"m * a".to_string()));
    }

    #[test]
    fn only_cards_that_wait_come_up() {
        let now = Utc::now();
        let mut a = FlashcardDeck::new("A");
        let card = |q: &str, days: i64| {
            let mut c = Flashcard::new(q, "x");
            c.last_reviewed_at = Some(now - chrono::Duration::days(9));
            c.interval_days = 3.0;
            c.repetitions = 3;
            c.next_review = now + chrono::Duration::days(days);
            c
        };
        a.cards = vec![card("later", 2), card("today", 0), card("late", -5)];
        let mut paused = card("paused", -1);
        paused.suspended = true;
        a.cards.push(paused);
        a.cards.push(Flashcard::new("new", "x"));
        let mut b = FlashcardDeck::new("B");
        for i in 0..40 {
            b.cards.push(Flashcard::new(format!("n{i}"), "x"));
        }
        let decks = [a, b];
        let names = |only| -> Vec<String> {
            due(&decks, only, now + chrono::Duration::seconds(5))
                .into_iter()
                .map(|(d, c)| {
                    let d = decks.iter().find(|x| x.id == d).unwrap();
                    d.cards
                        .iter()
                        .find(|x| x.id == c)
                        .unwrap()
                        .question_text
                        .clone()
                })
                .collect()
        };
        assert_eq!(names(Some(decks[0].id)), ["late", "today", "new"]);
        let all = names(None);
        assert_eq!(all.len(), 2 + NEW_A_DAY);
        assert_eq!(all[..2], ["late", "today"]);
    }

    #[test]
    fn a_streak_counts_days_and_ends() {
        use crate::model::library::ExamStats;
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
        let mut s = ExamStats::default();
        s.answered(true, day(1));
        s.answered(false, day(1));
        assert_eq!(
            (s.streak(day(1)), s.streak(day(2)), s.streak(day(3))),
            (1, 1, 0)
        );
        s.answered(true, day(2));
        assert_eq!(s.streak(day(2)), 2);
        s.answered(true, day(5));
        assert_eq!(s.streak(day(5)), 1);
        assert_eq!((s.total_reviewed, s.total_correct), (4, 3));
    }
}
