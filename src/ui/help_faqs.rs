//! NSM UI Searchable FAQs & Help Drawer with fuzzy filtering and Morphicons accordion rows.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align2, Color32, CornerRadius, Frame, Key, Margin, RichText, Stroke, Vec2};

use super::state::NoteSysApp;
use super::theme::*;

static HELP_OPEN: AtomicBool = AtomicBool::new(false);
static HELP_JUST_OPENED: AtomicBool = AtomicBool::new(false);

pub fn open() {
    HELP_OPEN.store(true, Ordering::Relaxed);
    HELP_JUST_OPENED.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FaqCat {
    All,
    Ink,
    Text,
    Knowledge,
    Study,
    Offline,
    Shortcuts,
}

impl FaqCat {
    const ALL: &[Self] = &[
        Self::All,
        Self::Ink,
        Self::Text,
        Self::Knowledge,
        Self::Study,
        Self::Offline,
        Self::Shortcuts,
    ];
}

struct FaqItem {
    cat: FaqCat,
    q: &'static str,
    a: &'static str,
}

const FAQS: &[FaqItem] = &[
    FaqItem {
        cat: FaqCat::Ink,
        q: "How do I set up my pen?",
        a: "Settings › Pen buttons & pressure shows what the pen sends and lets you set its pressure and side buttons. Which fingers may write, and how palms are ignored, is under Settings › Stylus.",
    },
    FaqItem {
        cat: FaqCat::Text,
        q: "Where is my work saved, and how do I get it out?",
        a: "Everything saves itself in Documents\\NoteTypeSys, or in the folder you choose under Settings › Profile. Export makes PDF, Word, pictures and more. “Plain files” writes Markdown, a drawing of every page and all attachments, which any program can open.",
    },
    FaqItem {
        cat: FaqCat::Text,
        q: "How do I turn a PDF into a Word document, or make a scan searchable?",
        a: "Press Ctrl+K and type “PDF”. There you can also combine, split, compress, number, clean and sign PDF files. The originals are never changed.",
    },
    FaqItem {
        cat: FaqCat::Knowledge,
        q: "How do I get to the graph, databases and tasks?",
        a: "Choose Knowledge at the left. Or press Ctrl+K and type what you want, such as “graph”.",
    },
    FaqItem {
        cat: FaqCat::Study,
        q: "How do I make study cards?",
        a: "Write “Question :: Answer” on a line of a Knowledge page, or let Study make cards from a notebook. Study shows the ones that are due.",
    },
    FaqItem {
        cat: FaqCat::Offline,
        q: "What works without the internet?",
        a: "Writing, search, text recognition, dictation, study tools and all PDF tools. Models for recognition and dictation are downloaded once in Settings. Translate, cloud sync, saving web pages and calendar links need the internet, and Translate sends the text to the service MyMemory.",
    },
    FaqItem {
        cat: FaqCat::Shortcuts,
        q: "Which shortcuts should I know?",
        a: "Ctrl+K finds everything. Ctrl+F: find · Ctrl+Z and Ctrl+Y: undo and redo · Ctrl+Tab: next tab · Ctrl+W: close tab · Ctrl+Shift+N: quick note · P, H, E, L: pen, highlighter, eraser, lasso. You can change them under Keys.",
    },
];

pub fn show(ctx: &egui::Context, _app: &mut NoteSysApp) {
    if !HELP_OPEN.load(Ordering::Relaxed) {
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        HELP_OPEN.store(false, Ordering::Relaxed);
        return;
    }

    let query_id = egui::Id::unique("notesys_help_faqs_query");
    let cat_id = egui::Id::unique("notesys_help_faqs_cat");
    let exp_id = egui::Id::unique("notesys_help_faqs_expanded");
    let mut query = ctx
        .data(|d| d.get_temp::<String>(query_id))
        .unwrap_or_default();
    let mut active_cat = ctx.data(|d| d.get_temp::<usize>(cat_id)).unwrap_or(0);
    let mut expanded = ctx
        .data(|d| d.get_temp::<Option<usize>>(exp_id))
        .unwrap_or(Some(0));

    let mut close = false;
    egui::Area::new(egui::Id::unique("notesys_help_faqs_modal"))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(560.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Help & FAQs")
                                .size(16.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if super::nsm::close_button(ui, "faq_close", "Close").clicked() {
                                close = true;
                            }
                            super::nsm::keycap(ui, "ESC");
                        });
                    });
                    ui.add_space(8.0);
                    let search_resp = Frame::new()
                        .fill(fill_soft())
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(12, 8))
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .show(ui, |ui| {
                            ui.add(
                                crate::ui::theme::line_edit(&mut query)
                                    .frame(egui::Frame::NONE)
                                    .hint_text(crate::i18n::say("Search the answers…"))
                                    .desired_width(ui.available_width()),
                            )
                        })
                        .inner;
                    search_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::TextInput,
                            true,
                            crate::i18n::say("Search FAQs"),
                        )
                    });
                    if HELP_JUST_OPENED.swap(false, Ordering::Relaxed) {
                        search_resp.request_focus();
                    }
                    ui.add_space(8.0);
                    let cat_labels = ["All", "Ink", "Text", "Knowledge", "Study", "Sync", "Keys"];
                    let _ = super::nsm::tabs(
                        ui,
                        egui::Id::unique("help_faqs_cat_tabs"),
                        &mut active_cat,
                        &cat_labels,
                    );
                    ui.add_space(8.0);
                    super::nsm::divider(ui, None);
                    ui.add_space(4.0);

                    let mut clear_query = false;
                    let needle = query.trim();
                    let selected_cat = FaqCat::ALL.get(active_cat).copied().unwrap_or(FaqCat::All);
                    egui::ScrollArea::vertical()
                        .max_height(340.0)
                        .show(ui, |ui| {
                            let mut shown = 0usize;
                            for (idx, item) in FAQS.iter().enumerate() {
                                if selected_cat != FaqCat::All && item.cat != selected_cat {
                                    continue;
                                }
                                if !needle.is_empty()
                                    && crate::engine::fuzzy::fuzzy_match(
                                        needle,
                                        crate::i18n::say(item.q),
                                    )
                                    .is_none()
                                    && crate::engine::fuzzy::fuzzy_match(
                                        needle,
                                        crate::i18n::say(item.a),
                                    )
                                    .is_none()
                                {
                                    continue;
                                }
                                shown += 1;
                                let is_open = expanded == Some(idx);
                                Frame::new()
                                    .fill(if is_open {
                                        fill_soft()
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(Stroke::new(1.0_f32, border_subtle()))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        let row = ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(crate::i18n::say(item.q))
                                                    .size(13.5)
                                                    .strong()
                                                    .color(text_primary()),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let (cr, _) = ui.allocate_exact_size(
                                                        Vec2::splat(16.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    super::live_icons::paint(
                                                        ui,
                                                        egui::Id::unique(("faq_chev", idx)),
                                                        cr,
                                                        if is_open {
                                                            "chevron-up"
                                                        } else {
                                                            "chevron-down"
                                                        },
                                                        text_secondary(),
                                                    );
                                                },
                                            );
                                        });
                                        if row.response.interact(egui::Sense::click()).clicked() {
                                            expanded = if is_open { None } else { Some(idx) };
                                        }
                                        if is_open {
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(crate::i18n::say(item.a))
                                                    .size(12.5)
                                                    .color(text_secondary()),
                                            );
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                            if shown == 0
                                && super::empty::show(
                                    ui,
                                    super::icons::IconKind::Search,
                                    crate::i18n::say("No matching answers"),
                                    crate::i18n::say(
                                        "Try another keyword or switch back to All topics.",
                                    ),
                                    Some(crate::i18n::say("Clear search")),
                                )
                            {
                                clear_query = true;
                                active_cat = 0;
                            }
                        });
                    if clear_query {
                        query.clear();
                    }
                },
            );
        });

    ctx.data_mut(|d| {
        d.insert_temp(query_id, query);
        d.insert_temp(cat_id, active_cat);
        d.insert_temp(exp_id, expanded);
    });
    if close {
        HELP_OPEN.store(false, Ordering::Relaxed);
    }
}
