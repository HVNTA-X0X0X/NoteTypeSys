//! The study sheet: a summary, what is missing from the notes, things to do, cards, a quiz and
//! questions about a notebook or a Knowledge page. All of it is worked out on this computer.

use crate::i18n::Said as _;
use egui::{Align, Layout, Pos2, Rect, RichText, Sense, Ui, Vec2};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::{
    ACCENT_DANGER, accent_color, accent_ink, border_subtle, fill_soft, semibold_family, text_muted,
    text_primary, text_secondary,
};
use super::widgets::{
    action_button, group, row, section_label, segmented, settings_sheet, tool_chip,
};
use crate::engine::knowledge_standalone::KnowledgeTask;
use crate::engine::study::{
    ActionItem, Difficulty, Passage, Place, Question, SmartNotes, ask, missing_points, passages,
    passages_of_text, quiz, smart_notes,
};
use crate::engine::transcript::Cue;
use crate::model::library::{Flashcard, FlashcardDeck};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Notebook(Uuid),
    Page(Uuid),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Summary,
    Missing,
    Tasks,
    Cards,
    Quiz,
    Ask,
}

/// One round of questions.
struct Round {
    questions: Vec<Question>,
    at: usize,
    /// What was answered to each question, and whether that was right.
    given: Vec<(String, bool)>,
    typed: String,
}

#[derive(Default)]
pub struct StudyTools {
    open: bool,
    source: Option<Source>,
    title: String,
    tab: Tab,
    items: Vec<Passage>,
    has_recordings: bool,
    /// Recordings that have not been written down yet.
    silent: Vec<Uuid>,
    notes: SmartNotes,
    missing: Vec<Passage>,
    /// Which things to do and which cards are taken over.
    tasks_on: Vec<bool>,
    cards: Vec<(Question, bool)>,
    level: Difficulty,
    count: usize,
    round: Option<Round>,
    seed: u64,
    question: String,
    found: Vec<Passage>,
}

enum Act {
    Go(Place),
    Copy(String),
    SavePage(String, String),
    AppendHere(String),
    AddTasks,
    MakeDeck,
    WriteDown,
}

/// Open the sheet for the notebook or the page that is on the screen.
pub fn open(app: &mut NoteSysApp) {
    let source = if app.screen == AppScreen::Workspace {
        app.active_doc().map(|d| Source::Notebook(d.notebook.id))
    } else if app.library_ui.section == LibrarySection::Knowledge {
        app.knowledge_space.active_note_id.map(Source::Page)
    } else {
        None
    };
    let Some(source) = source else {
        app.notify("Open a notebook or a page first");
        return;
    };
    app.study_tools = StudyTools {
        open: true,
        source: Some(source),
        tab: app.study_tools.tab,
        level: app.study_tools.level,
        count: app.study_tools.count.max(10),
        seed: chrono::Utc::now().timestamp_millis() as u64,
        ..StudyTools::default()
    };
    read(app, source);
}

/// Every recording's captions, and the recordings that have none.
fn transcripts(doc: &mut super::state::OpenDocument) -> (Vec<(Uuid, Vec<Cue>)>, Vec<Uuid>) {
    let mut spoken = Vec::new();
    let mut silent = Vec::new();
    for clip in &doc.notebook.audio_clips {
        let name = crate::engine::transcript::asset_name(clip.id);
        let cues = doc
            .assets
            .files
            .materialize_lazy(&name)
            .and_then(|b| serde_json::from_slice::<Vec<Cue>>(&b).ok());
        match cues {
            Some(c) => spoken.push((clip.id, c)),
            None => silent.push(clip.id),
        }
    }
    (spoken, silent)
}

fn read(app: &mut NoteSysApp, source: Source) {
    let (title, items, has_recordings, silent) = match source {
        Source::Notebook(id) => {
            let Some(doc) = app.open_docs.iter_mut().find(|d| d.notebook.id == id) else {
                return;
            };
            let (spoken, silent) = transcripts(doc);
            (
                doc.notebook.title.clone(),
                passages(&doc.notebook, &spoken),
                !spoken.is_empty(),
                silent,
            )
        }
        Source::Page(id) => {
            let Some(note) = app.knowledge_space.notes.iter().find(|n| n.id == id) else {
                return;
            };
            let text = note.to_plain_markdown();
            (
                note.title.clone(),
                passages_of_text(&text),
                false,
                Vec::new(),
            )
        }
    };
    let me = &mut app.study_tools;
    let today = chrono::Local::now().date_naive();
    me.notes = smart_notes(&items, today);
    me.missing = if has_recordings {
        missing_points(&items)
    } else {
        Vec::new()
    };
    me.tasks_on = vec![true; me.notes.tasks.len()];
    me.cards = quiz(&items, Difficulty::Hard, 40, me.seed)
        .into_iter()
        .map(|q| (q, true))
        .collect();
    me.title = title;
    me.items = items;
    me.has_recordings = has_recordings;
    me.silent = silent;
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.study_tools.open {
        return;
    }
    let mut me = std::mem::take(&mut app.study_tools);
    let mut acts = Vec::new();
    // Written down in the meantime: read it all again.
    let waiting = me.silent.iter().any(|c| app.reading_share(*c).is_some());
    let out = settings_sheet(ctx, "study_tools", "Study", "Done", 640.0, 720.0, |ui| {
        // One height for all tabs, so that the sheet stays where it is.
        ui.set_min_height((ctx.content_rect().height() - 120.0).clamp(200.0, 630.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(&me.title).size(13.0).color(text_secondary()));
        });
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            segmented(
                ui,
                &mut me.tab,
                &[
                    (Tab::Summary, crate::i18n::say("Summary")),
                    (Tab::Missing, crate::i18n::say("Not in my notes")),
                    (Tab::Tasks, crate::i18n::say("To do")),
                    (Tab::Cards, crate::i18n::say("Cards")),
                    (Tab::Quiz, "Quiz"),
                    (Tab::Ask, crate::i18n::say("Ask")),
                ],
            );
        });
        ui.add_space(8.0);
        if me.items.is_empty() {
            nothing(
                ui,
                IconKind::Page,
                crate::i18n::say("There is no readable text here yet"),
                crate::i18n::say(
                    "Typed text, PDF text, recognised handwriting and transcribed recordings count.",
                ),
            );
        } else {
            match me.tab {
                Tab::Summary => summary(ui, &me, &mut acts),
                Tab::Missing => missing(ui, &me, waiting, &mut acts),
                Tab::Tasks => tasks(ui, &mut me, &mut acts),
                Tab::Cards => cards(ui, &mut me, &mut acts),
                Tab::Quiz => quiz_tab(ui, &mut me, &mut acts),
                Tab::Ask => ask_tab(ui, &mut me, &mut acts),
            }
        }
    });
    me.open = !(out.done || out.cancel);
    let source = me.source;
    app.study_tools = me;
    for act in acts {
        run(ctx, app, act);
    }
    if !waiting
        && let Some(source @ Source::Notebook(id)) = source
        && let Some(doc) = app.open_docs.iter().find(|d| d.notebook.id == id)
        && app.study_tools.silent.iter().any(|c| {
            let name = crate::engine::transcript::asset_name(*c);
            doc.assets.files.contains_key(&name)
        })
    {
        read(app, source);
    }
}

fn run(ctx: &egui::Context, app: &mut NoteSysApp, act: Act) {
    let source = app.study_tools.source;
    match act {
        Act::Go(place) => {
            go(app, source, place);
            if !matches!(place, Place::Recording { .. }) {
                app.study_tools.open = false;
            }
        }
        Act::Copy(text) => {
            ctx.copy_text(text);
            app.notify("Copied");
        }
        Act::SavePage(title, md) => {
            let id = crate::engine::knowledge_vault::add_markdown_page(
                &mut app.knowledge_space,
                &title,
                &md,
                None,
            );
            super::knowledge_panes::open_page(&mut app.knowledge_space, id);
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Knowledge;
            app.study_tools.open = false;
            app.notify("Saved as a page in Knowledge");
        }
        Act::AppendHere(md) => {
            if let Some(Source::Page(id)) = source
                && let Some(note) = app.knowledge_space.notes.iter_mut().find(|n| n.id == id)
            {
                let new = crate::engine::knowledge_vault::blocks_from_markdown(&md);
                note.blocks.extend(new);
                note.sync_body_from_blocks();
                note.updated_at = chrono::Utc::now();
                app.knowledge_space.dirty = true;
                app.study_tools.open = false;
                app.notify("Added at the end of the page");
            }
        }
        Act::AddTasks => {
            let page = match source {
                Some(Source::Page(id)) => Some(id),
                _ => None,
            };
            let me = &app.study_tools;
            let new: Vec<&ActionItem> = me
                .notes
                .tasks
                .iter()
                .zip(&me.tasks_on)
                .filter(|(t, on)| {
                    **on && !app
                        .knowledge_space
                        .tasks
                        .iter()
                        .any(|have| have.title == t.title && !have.done)
                })
                .map(|(t, _)| t)
                .collect();
            let n = new.len();
            let new: Vec<KnowledgeTask> = new
                .into_iter()
                .map(|t| KnowledgeTask {
                    title: t.title.clone(),
                    due_date: t.date.map(|d| d.format("%Y-%m-%d").to_string()),
                    linked_note_id: page,
                    ..KnowledgeTask::default()
                })
                .collect();
            app.knowledge_space.tasks.extend(new);
            app.knowledge_space.dirty = true;
            app.notify(match n {
                0 => crate::i18n::say("They are in your tasks already").to_owned(),
                1 => crate::i18n::say("1 task added").to_owned(),
                n => crate::i18n::fill("{n} tasks added", &[&n]),
            });
        }
        Act::MakeDeck => {
            let me = &app.study_tools;
            let mut deck = FlashcardDeck::new(me.title.clone());
            for (q, _) in me.cards.iter().filter(|c| c.1) {
                let mut card = Flashcard::new(q.prompt.clone(), q.answer.clone());
                if let Some(Source::Notebook(id)) = source {
                    card.source_notebook_id = Some(id);
                }
                if let Place::Page(p) = q.place {
                    card.source_page = Some(p);
                }
                deck.cards.push(card);
            }
            let (id, n) = (deck.id, deck.cards.len());
            app.library.flashcard_decks.push(deck);
            app.persist_library();
            app.study.selected_deck_id = Some(id);
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::StudyDecks;
            app.study_tools.open = false;
            app.notify(crate::i18n::fill(
                "Study set with {}",
                &[&(crate::ui::count_of(n, "card"))],
            ));
        }
        Act::WriteDown => {
            for clip in app.study_tools.silent.clone() {
                app.write_down_clip(clip, ctx);
            }
            if app.overlays_ui.settings_open {
                // There is no speech model yet; the settings offer one.
                app.study_tools.open = false;
            }
        }
    }
}

fn go(app: &mut NoteSysApp, source: Option<Source>, place: Place) {
    let Some(Source::Notebook(id)) = source else {
        return;
    };
    let Some(tab) = app.open_docs.iter().position(|d| d.notebook.id == id) else {
        return;
    };
    app.active_tab = tab;
    app.screen = AppScreen::Workspace;
    match place {
        Place::Body => {}
        Place::Page(p) => app.open_docs[tab].jump_to_page_with_history(p),
        Place::Recording { clip, ms } => {
            let sound = app.open_docs[tab].sound_of(clip);
            if let Some(sound) = sound
                && let Err(e) = app.audio.play_wav_bytes(clip, &sound, ms)
            {
                app.notify(e);
            }
        }
    }
}

// ---- parts ----------------------------------------------------------------------------------

fn nothing(ui: &mut Ui, icon: IconKind, title: &str, why: &str) {
    super::empty::show(ui, icon, title, why, None);
}

fn where_to(place: Place) -> Option<String> {
    match place {
        Place::Body => None,
        Place::Page(p) => Some(crate::i18n::fill("Page {}", &[&(p + 1)])),
        Place::Recording { ms, .. } => {
            let s = ms / 1000;
            Some(format!("\u{25b6} {}:{:02}", s / 60, s % 60))
        }
    }
}

/// A line of text over the full width, with where it is from. Returns whether it was clicked.
fn line(ui: &mut Ui, first: bool, text: &str, place: Place, on: Option<bool>) -> bool {
    let label = where_to(place);
    let full = ui.available_width();
    let (left, right) = (if on.is_some() { 30.0 } else { 0.0 }, 72.0);
    let galley = ui.painter().layout(
        crate::engine::study::bare(text).to_owned(),
        egui::FontId::proportional(14.0),
        text_primary(),
        full - left - right,
    );
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(full, galley.size().y + 18.0),
        if label.is_some() || on.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if !ui.is_rect_visible(rect) {
        return resp.clicked();
    }
    if !first {
        let pen = egui::Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6));
        ui.painter().hline(rect.x_range(), rect.top(), pen);
    }
    if resp.sense.senses_click() && resp.hovered() {
        ui.painter()
            .rect_filled(rect.expand2(Vec2::new(8.0, -1.0)), 6.0, fill_soft());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(on) = on {
        let c = Pos2::new(rect.left() + 10.0, rect.top() + 18.0);
        let mark = Rect::from_center_size(c, Vec2::splat(18.0));
        if on {
            ui.painter().circle_filled(c, 9.0, accent_color());
            let icon = super::icons::IconKind::Check;
            super::icons::paint_icon(
                ui.painter(),
                mark.shrink(3.5),
                icon,
                crate::ui::theme::on_accent(),
            );
        } else {
            let pen = egui::Stroke::new(1.5_f32, text_muted());
            ui.painter().circle_stroke(c, 8.0, pen);
        }
    }
    let at = Pos2::new(rect.left() + left, rect.top() + 9.0);
    ui.painter().galley(at, galley, text_primary());
    if let Some(label) = label {
        ui.painter().text(
            Pos2::new(rect.right(), rect.top() + 18.0),
            egui::Align2::RIGHT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            accent_ink(),
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.clicked()
}

fn passage_group(ui: &mut Ui, head: &str, items: &[Passage], acts: &mut Vec<Act>) {
    if items.is_empty() {
        return;
    }
    group(ui, head, "", |ui| {
        for (i, p) in items.iter().enumerate() {
            if line(ui, i == 0, &p.text, p.place, None) {
                acts.push(Act::Go(p.place));
            }
        }
    });
}

fn summary(ui: &mut Ui, me: &StudyTools, acts: &mut Vec<Act>) {
    if me.notes.is_empty() {
        nothing(
            ui,
            IconKind::Page,
            crate::i18n::say("Too little to sum up"),
            crate::i18n::say("A few full sentences are enough."),
        );
        return;
    }
    let md = || {
        me.notes
            .markdown(&crate::i18n::fill("{}: summary", &[&me.title]))
    };
    ui.horizontal(|ui| {
        if action_button(ui, None, crate::i18n::say("Save as a page"), true).clicked() {
            acts.push(Act::SavePage(
                crate::i18n::fill("{}: summary", &[&me.title]),
                md(),
            ));
        }
        if matches!(me.source, Some(Source::Page(_)))
            && action_button(ui, None, crate::i18n::say("Add to this page"), false).clicked()
        {
            acts.push(Act::AppendHere(
                me.notes.markdown(crate::i18n::say("Summary")),
            ));
        }
        if action_button(ui, None, crate::i18n::say("Copy"), false).clicked() {
            acts.push(Act::Copy(md()));
        }
    });
    passage_group(
        ui,
        crate::i18n::say("Main points"),
        &me.notes.main_points,
        acts,
    );
    for t in &me.notes.topics {
        group(ui, &t.title, "", |ui| {
            for (i, p) in t.points.iter().enumerate() {
                line(ui, i == 0, p, Place::Body, None);
            }
        });
    }
    if !me.notes.terms.is_empty() {
        group(ui, "Terms", "", |ui| {
            for (i, (term, meaning)) in me.notes.terms.iter().enumerate() {
                line(ui, i == 0, &format!("{term}: {meaning}"), Place::Body, None);
            }
        });
    }
}

fn missing(ui: &mut Ui, me: &StudyTools, waiting: bool, acts: &mut Vec<Act>) {
    if waiting {
        nothing(
            ui,
            IconKind::Mic,
            crate::i18n::say("Writing down the recording"),
            crate::i18n::say("This works in the background."),
        );
        return;
    }
    if !me.silent.is_empty() {
        ui.horizontal(|ui| {
            let n = me.silent.len();
            ui.label(if n == 1 {
                crate::i18n::say("One recording is not written down yet").to_owned()
            } else {
                crate::i18n::fill("{n} recordings are not written down yet", &[&n])
            });
            if action_button(ui, None, crate::i18n::say("Write down"), !me.has_recordings).clicked()
            {
                acts.push(Act::WriteDown);
            }
        });
    } else if !me.has_recordings {
        nothing(
            ui,
            IconKind::Mic,
            crate::i18n::say("This compares a recording with your notes"),
            crate::i18n::say(
                "Record the lesson in this notebook, and what you did not write down appears here.",
            ),
        );
        return;
    }
    if me.has_recordings && me.missing.is_empty() {
        nothing(
            ui,
            IconKind::Check,
            crate::i18n::say("Nothing is missing"),
            crate::i18n::say("Your notes cover what was said."),
        );
    } else if !me.missing.is_empty() {
        let lines: Vec<String> = me.missing.iter().map(|p| format!("- {}", p.text)).collect();
        if action_button(ui, None, crate::i18n::say("Copy"), false).clicked() {
            acts.push(Act::Copy(lines.join("\n")));
        }
        passage_group(
            ui,
            crate::i18n::say("Said, but not in your notes"),
            &me.missing,
            acts,
        );
    }
}

fn tasks(ui: &mut Ui, me: &mut StudyTools, acts: &mut Vec<Act>) {
    if me.notes.tasks.is_empty() {
        nothing(
            ui,
            IconKind::CheckList,
            crate::i18n::say("Nothing to do here"),
            crate::i18n::say("Homework, deadlines and lines that start with \"todo\" are found."),
        );
        return;
    }
    if action_button(ui, None, crate::i18n::say("Add to my tasks"), true).clicked() {
        acts.push(Act::AddTasks);
    }
    group(
        ui,
        "",
        "Tasks with a date also show in the calendar.",
        |ui| {
            for (i, t) in me.notes.tasks.iter().enumerate() {
                let text = match t.date {
                    Some(d) => format!("{}  ({})", t.title, d.said("%a %d.%m.")),
                    None => t.title.clone(),
                };
                if line(ui, i == 0, &text, t.place, Some(me.tasks_on[i])) {
                    me.tasks_on[i] = !me.tasks_on[i];
                }
            }
        },
    );
}

fn cards(ui: &mut Ui, me: &mut StudyTools, acts: &mut Vec<Act>) {
    if me.cards.is_empty() {
        nothing(
            ui,
            IconKind::Flashcards,
            crate::i18n::say("No cards could be made"),
            crate::i18n::say(
                "Lines such as \"Osmosis: water moves through a membrane\" become cards.",
            ),
        );
        return;
    }
    let n = me.cards.iter().filter(|c| c.1).count();
    ui.horizontal(|ui| {
        ui.add_enabled_ui(n > 0, |ui| {
            let label = crate::i18n::fill("Make a set of {}", &[&(crate::ui::count_of(n, "card"))]);
            if action_button(ui, None, &label, true).clicked() {
                acts.push(Act::MakeDeck);
            }
        });
        let all = n == me.cards.len();
        if action_button(
            ui,
            None,
            if all {
                crate::i18n::say("None")
            } else {
                crate::i18n::say("All")
            },
            false,
        )
        .clicked()
        {
            me.cards.iter_mut().for_each(|c| c.1 = !all);
        }
    });
    group(ui, "", "", |ui| {
        for (i, (q, on)) in me.cards.iter_mut().enumerate() {
            let text = format!("{}\n\u{2192} {}", q.prompt, q.answer);
            if line(ui, i == 0, &text, q.place, Some(*on)) {
                *on = !*on;
            }
        }
    });
}

fn quiz_tab(ui: &mut Ui, me: &mut StudyTools, acts: &mut Vec<Act>) {
    let Some(round) = &mut me.round else {
        group(
            ui,
            "",
            "Every question comes from your own lines, so nothing in it is made up.",
            |ui| {
                row(ui, true, crate::i18n::say("Difficulty"), |ui| {
                    segmented(
                        ui,
                        &mut me.level,
                        &[
                            (Difficulty::Easy, crate::i18n::say("Easy")),
                            (Difficulty::Medium, crate::i18n::say("Medium")),
                            (Difficulty::Hard, crate::i18n::say("Type the answer")),
                        ],
                    );
                });
                row(ui, false, crate::i18n::say("Questions"), |ui| {
                    segmented(ui, &mut me.count, &[(5, "5"), (10, "10"), (20, "20")]);
                });
            },
        );
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            if action_button(ui, None, crate::i18n::say("Start"), true).clicked() {
                me.seed = me.seed.wrapping_add(1);
                me.round = Some(Round {
                    questions: quiz(&me.items, me.level, me.count, me.seed),
                    at: 0,
                    given: Vec::new(),
                    typed: String::new(),
                });
            }
        });
        return;
    };
    let total = round.questions.len();
    if total == 0 {
        nothing(
            ui,
            IconKind::Lightbulb,
            crate::i18n::say("Too little for a quiz"),
            crate::i18n::say("It needs a few terms with their meaning, or some full sentences."),
        );
        me.round = None;
        return;
    }
    if round.at >= total {
        result(ui, me, acts);
        return;
    }
    let q = &round.questions[round.at];
    let answered = round.given.len() > round.at;
    ui.horizontal(|ui| {
        section_label(
            ui,
            &crate::i18n::fill("Question {} of {total}", &[&(round.at + 1), &total]),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let right = round.given.iter().filter(|g| g.1).count();
            ui.label(
                RichText::new(crate::i18n::fill("{right} right", &[&right]))
                    .color(text_secondary()),
            );
        });
    });
    ui.add_space(6.0);
    ui.label(
        RichText::new(&q.prompt)
            .size(18.0)
            .family(semibold_family())
            .color(text_primary()),
    );
    ui.add_space(12.0);
    let mut answer = None;
    if q.choices.is_empty() {
        ui.horizontal(|ui| {
            let field = ui.add_enabled(
                !answered,
                super::theme::line_edit(&mut round.typed)
                    .hint_text(crate::i18n::say("Your answer"))
                    .desired_width(320.0),
            );
            if !answered {
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if action_button(ui, None, crate::i18n::say("Check"), true).clicked() || enter {
                    answer = Some(round.typed.trim().to_owned());
                }
                if field.lost_focus() || round.typed.is_empty() {
                    field.request_focus();
                }
            }
        });
    } else {
        for (i, c) in q.choices.iter().enumerate() {
            let state = answered.then(|| {
                let picked = round.given[round.at].0 == *c;
                (picked, *c == q.answer)
            });
            let key = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
            ];
            let typed = key.get(i).is_some_and(|k| ui.input(|s| s.key_pressed(*k)));
            if choice(ui, i, c, state) || (typed && !answered) {
                answer = Some(c.clone());
            }
            ui.add_space(6.0);
        }
    }
    if let Some(a) = answer
        && !a.is_empty()
    {
        let right = q.accepts(&a);
        round.given.push((a, right));
    }
    if answered {
        let right = round.given[round.at].1;
        ui.add_space(6.0);
        let (word, color) = if right {
            (crate::i18n::say("Right"), super::theme::status_success())
        } else {
            (crate::i18n::say("Not quite"), ACCENT_DANGER)
        };
        ui.label(RichText::new(word).family(semibold_family()).color(color));
        if !right {
            ui.label(crate::i18n::fill("The answer is: {}", &[&q.answer]));
        }
        group(ui, "In your notes", "", |ui| {
            if line(ui, true, &q.source, q.place, None) {
                acts.push(Act::Go(q.place));
            }
        });
        ui.add_space(12.0);
        let next = action_button(ui, None, crate::i18n::say("Next"), true).clicked();
        if next || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            round.at += 1;
            round.typed.clear();
        }
    }
}

pub fn choice(ui: &mut Ui, i: usize, text: &str, state: Option<(bool, bool)>) -> bool {
    let full = ui.available_width();
    let galley = ui.painter().layout(
        text.to_owned(),
        egui::FontId::proportional(14.5),
        text_primary(),
        full - 60.0,
    );
    let size = Vec2::new(full, galley.size().y + 20.0);
    let sense = if state.is_none() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let good = super::theme::status_success();
    let edge = match state {
        Some((_, true)) => good,
        Some((true, false)) => ACCENT_DANGER,
        _ if resp.hovered() => accent_color(),
        _ => border_subtle(),
    };
    let fill = match state {
        Some((_, true)) => good.gamma_multiply(0.12),
        Some((true, false)) => ACCENT_DANGER.gamma_multiply(0.12),
        _ => super::theme::card_fill(),
    };
    let pen = egui::Stroke::new(1.0_f32, edge);
    ui.painter()
        .rect(rect, 10.0, fill, pen, egui::StrokeKind::Inside);
    ui.painter().text(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        (i + 1).to_string(),
        egui::FontId::proportional(12.5),
        text_muted(),
    );
    let at = Pos2::new(rect.left() + 40.0, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(at, galley, text_primary());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.clicked()
}

fn result(ui: &mut Ui, me: &mut StudyTools, acts: &mut Vec<Act>) {
    let Some(round) = &mut me.round else {
        return;
    };
    let total = round.questions.len();
    let right = round.given.iter().filter(|g| g.1).count();
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        let share = right as f32 / total as f32;
        super::widgets::progress_ring(ui, share, 72.0, accent_color());
        ui.add_space(8.0);
        ui.label(
            RichText::new(crate::i18n::fill(
                "{right} of {total} right",
                &[&right, &total],
            ))
            .size(20.0)
            .family(semibold_family())
            .color(text_primary()),
        );
    });
    ui.add_space(12.0);
    let wrong: Vec<Question> = round
        .questions
        .iter()
        .zip(&round.given)
        .filter(|(_, g)| !g.1)
        .map(|(q, _)| q.clone())
        .collect();
    let (mut again, mut fresh) = (false, false);
    ui.horizontal(|ui| {
        if !wrong.is_empty() {
            again =
                action_button(ui, None, crate::i18n::say("Repeat the wrong ones"), true).clicked();
        }
        fresh = action_button(ui, None, crate::i18n::say("New quiz"), wrong.is_empty()).clicked();
    });
    if !wrong.is_empty() {
        group(ui, "Look at these again", "", |ui| {
            for (i, q) in wrong.iter().enumerate() {
                let text = format!("{}\n\u{2192} {}", q.prompt, q.answer);
                if line(ui, i == 0, &text, q.place, None) {
                    acts.push(Act::Go(q.place));
                }
            }
        });
    }
    if again {
        round.questions = wrong;
        round.at = 0;
        round.given.clear();
        round.typed.clear();
    } else if fresh {
        me.round = None;
    }
}

fn ask_tab(ui: &mut Ui, me: &mut StudyTools, acts: &mut Vec<Act>) {
    let field = ui.add(
        super::theme::line_edit(&mut me.question)
            .hint_text(crate::i18n::say("What is osmosis?"))
            .desired_width(ui.available_width() - 24.0),
    );
    if field.changed() {
        me.found = ask(&me.items, &me.question, 6);
    }
    if me.question.trim().is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (term, _) in me.notes.terms.iter().take(6) {
                if tool_chip(ui, term, false).clicked() {
                    me.question = crate::i18n::fill("What is {term}?", &[&term]);
                    me.found = ask(&me.items, &me.question, 6);
                }
            }
        });
        nothing(
            ui,
            IconKind::Search,
            crate::i18n::say("Ask your notes"),
            crate::i18n::say("You get the lines that answer the question, not a made-up text."),
        );
    } else if me.found.is_empty() {
        nothing(
            ui,
            IconKind::Search,
            crate::i18n::say("Nothing about that in here"),
            crate::i18n::say("Try another word."),
        );
    } else {
        passage_group(ui, crate::i18n::say("In your notes"), &me.found, acts);
    }
}
