//! Ctrl+K in Knowledge: go to any page, database, section or line of text by typing part of it,
//! or make the page if it does not exist. Works entirely from the keyboard.

use std::rc::Rc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Id, Key, Margin, Modifiers, Rect, ScrollArea,
    Sense, Ui, pos2, vec2,
};
use uuid::Uuid;

use super::icons::{IconKind, paint_icon};
use super::knowledge_panes as panes;
use super::nsm;
use super::surfaces::{self, Elevation};
use super::theme::*;
use crate::engine::fuzzy::{MatchSpan, ParsedQuery};
use crate::engine::knowledge_inline::parse;
use crate::engine::knowledge_query::Query;
use crate::engine::knowledge_standalone::{
    KnowledgeSection, KnowledgeSpace, NotionBlockKind, Wants,
};
use crate::engine::knowledge_vault::aliases;

const WIDTH: f32 = 608.0;
const ROW_H: f32 = 44.0;
const MAX_PAGES: usize = 12;
const MAX_LINES: usize = 12;

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    Page(Uuid),
    Line(Uuid, Uuid),
    Database(Uuid),
    Section(KnowledgeSection),
    /// A command of the app, by its number.
    Command(usize),
    Create(String),
}

#[derive(Clone, Debug)]
struct Item {
    goal: Goal,
    glyph: String,
    title: String,
    /// Matched characters of `title`.
    marks: Vec<MatchSpan>,
    /// Where the page is, or which page a line is on.
    place: String,
}

const SECTIONS: [(KnowledgeSection, IconKind, &str); 7] = [
    (KnowledgeSection::Today, IconKind::Home, "Home"),
    (KnowledgeSection::Calendar, IconKind::Calendar, "Calendar"),
    (KnowledgeSection::Journal, IconKind::Page, "Journal"),
    (KnowledgeSection::Bases, IconKind::DatabaseGrid, "Databases"),
    (KnowledgeSection::Tiles, IconKind::Grid, "Boards"),
    (KnowledgeSection::Canvas, IconKind::InfiniteCanvas, "Canvas"),
    (KnowledgeSection::Graph, IconKind::Connector, "Graph"),
];

fn place_of(ks: &KnowledgeSpace, id: Uuid) -> String {
    let chain = ks.note_breadcrumbs(id);
    let above = chain.len().saturating_sub(1);
    let names: Vec<&str> = chain[..above].iter().map(|(_, t)| t.as_str()).collect();
    names.join(" / ")
}

/// Around the first match, so that a long line shows the part that was searched for.
fn around(text: &str, marks: Vec<MatchSpan>) -> (String, Vec<MatchSpan>) {
    const BEFORE: usize = 24;
    let first = marks.first().map_or(0, |m| m.start);
    let skip = if first > BEFORE + 8 {
        first - BEFORE
    } else {
        0
    };
    let lead = usize::from(skip > 0);
    let mut out = String::new();
    if skip > 0 {
        out.push('…');
    }
    out.extend(
        text.chars()
            .skip(skip)
            .take(160)
            .map(|c| if c == '\n' { ' ' } else { c }),
    );
    let marks = marks
        .into_iter()
        .filter(|m| m.start >= skip && m.end - skip <= 160)
        .map(|m| MatchSpan {
            start: m.start - skip + lead,
            end: m.end - skip + lead,
        })
        .collect();
    (out, marks)
}

fn recent(ks: &KnowledgeSpace) -> Vec<Item> {
    let mut ids: Vec<Uuid> = ks.recent_note_ids.clone();
    let mut rest: Vec<_> = ks.notes.iter().filter(|n| !n.trashed).collect();
    rest.sort_by_key(|n| std::cmp::Reverse(n.updated_at));
    for n in rest {
        if !ids.contains(&n.id) {
            ids.push(n.id);
        }
    }
    // The page on screen is the one place there is no need to go to.
    let here = (ks.active_section == KnowledgeSection::Notes)
        .then_some(ks.active_note_id)
        .flatten();
    ids.into_iter()
        .filter(|id| Some(*id) != here)
        .filter_map(|id| ks.notes.iter().find(|n| n.id == id && !n.trashed))
        .take(8)
        .map(|n| Item {
            goal: Goal::Page(n.id),
            glyph: n.icon.clone(),
            title: n.title.clone(),
            marks: Vec::new(),
            place: place_of(ks, n.id),
        })
        .collect()
}

fn search(ks: &KnowledgeSpace, text: &str) -> Vec<Item> {
    let text = text.trim();
    if text.is_empty() {
        return recent(ks);
    }
    // `tag:`, `task:` and the other filters use the same language as live search blocks.
    if text.contains(':') || text.starts_with('#') {
        let hits = Query::parse(text).run(ks, None);
        if !hits.is_empty() {
            return hits
                .into_iter()
                .take(50)
                .map(|h| {
                    let page = ks.notes.iter().find(|n| n.id == h.page);
                    let glyph = match h.task {
                        Some(_) if h.done => "☑".to_owned(),
                        Some(_) => "☐".to_owned(),
                        None => page.map_or_else(String::new, |n| n.icon.clone()),
                    };
                    Item {
                        place: match h.task {
                            Some(_) => page.map_or_else(String::new, |n| n.title.clone()),
                            None => place_of(ks, h.page),
                        },
                        goal: h.task.map_or(Goal::Page(h.page), |t| Goal::Line(h.page, t)),
                        glyph,
                        title: h.text,
                        marks: Vec::new(),
                    }
                })
                .collect();
        }
    }
    let q = ParsedQuery::new(text);
    let mut pages: Vec<(i32, Item)> = Vec::new();
    let mut exact = false;
    for n in ks.notes.iter().filter(|n| !n.trashed) {
        exact |= n.title.trim().to_lowercase() == text.to_lowercase();
        let own = q.match_text(&n.title);
        let other = aliases(n)
            .filter_map(|a| q.match_text(a).map(|m| (a, m)))
            .max_by_key(|(_, m)| m.score);
        let (score, marks, also) = match (own, other) {
            (Some(m), o) if o.as_ref().is_none_or(|(_, x)| x.score <= m.score) => {
                (m.score, m.spans, None)
            }
            (_, Some((a, m))) => (m.score, Vec::new(), Some(a.to_owned())),
            _ => continue,
        };
        // A page used a moment ago beats an equally good match that was not.
        let used = ks.recent_note_ids.iter().position(|r| *r == n.id);
        let bonus = used.map_or(0, |i| 8 - i as i32);
        pages.push((
            score + bonus,
            Item {
                goal: Goal::Page(n.id),
                glyph: n.icon.clone(),
                title: n.title.clone(),
                marks,
                place: also.map_or_else(
                    || place_of(ks, n.id),
                    |a| crate::i18n::fill("also “{a}”", &[&a]),
                ),
            },
        ));
    }
    for db in &ks.bases {
        if let Some(m) = q.match_text(&db.name) {
            pages.push((
                m.score,
                Item {
                    goal: Goal::Database(db.id),
                    glyph: String::new(),
                    title: db.name.clone(),
                    marks: m.spans,
                    place: crate::i18n::say("Database").into(),
                },
            ));
        }
    }
    for (section, _, name) in SECTIONS {
        let name = crate::i18n::say(name);
        if name.to_lowercase().starts_with(&text.to_lowercase())
            && let Some(m) = q.match_text(name)
        {
            pages.push((
                m.score - 5,
                Item {
                    goal: Goal::Section(section),
                    glyph: String::new(),
                    title: name.into(),
                    marks: m.spans,
                    place: crate::i18n::say("Go to").into(),
                },
            ));
        }
    }
    pages.sort_by_key(|(s, i)| (std::cmp::Reverse(*s), i.title.len()));
    let mut out: Vec<Item> = pages.into_iter().take(MAX_PAGES).map(|(_, i)| i).collect();
    // Lines of text need the words themselves: a loose match there would find nearly everything.
    if text.chars().count() >= 2 {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        out.extend(
            super::command_palette::commands(&words)
                .take(5)
                .map(|(i, name)| Item {
                    goal: Goal::Command(i),
                    glyph: String::new(),
                    title: name.into(),
                    marks: Vec::new(),
                    place: crate::i18n::say("Command").into(),
                }),
        );
        let mut lines = 0;
        'pages: for n in ks.notes.iter().filter(|n| !n.trashed) {
            for b in &n.blocks {
                if b.text.is_empty() || b.kind == NotionBlockKind::PageLink {
                    continue;
                }
                let low = b.text.to_lowercase();
                if !words.iter().all(|w| low.contains(w)) {
                    continue;
                }
                // As the reader sees it, without the marks around bold words and links.
                let plain: String = parse(&b.text).into_iter().map(|s| s.text).collect();
                let marks = q.match_text(&plain).map(|m| m.spans).unwrap_or_default();
                let (title, marks) = around(&plain, marks);
                out.push(Item {
                    goal: Goal::Line(n.id, b.id),
                    glyph: "¶".into(),
                    title,
                    marks,
                    place: n.title.clone(),
                });
                lines += 1;
                if lines >= MAX_LINES {
                    break 'pages;
                }
            }
        }
    }
    if !exact {
        out.push(Item {
            goal: Goal::Create(text.to_owned()),
            glyph: "+".into(),
            title: crate::i18n::fill("New page “{text}”", &[&text]),
            marks: Vec::new(),
            place: String::new(),
        });
    }
    out
}

/// The list for what is typed now, kept until the text or the pages change.
#[derive(Clone, Default)]
struct State {
    query: String,
    seen: u64,
    items: Rc<Vec<Item>>,
    selected: usize,
}

thread_local! {
    static STATE: std::cell::RefCell<State> = std::cell::RefCell::default();
}

fn paint_text(ui: &Ui, rect: Rect, text: &str, marks: &[MatchSpan]) {
    let mut job = LayoutJob::default();
    let mut run = String::new();
    let mut lit = false;
    let mut flush = |run: &mut String, lit: bool| {
        let (family, color) = if lit {
            (semibold_family(), accent_color())
        } else {
            (FontFamily::Proportional, text_primary())
        };
        let format = TextFormat::simple(FontId::new(14.0, family), color);
        job.append(&std::mem::take(run), 0.0, format);
    };
    for (i, c) in text.chars().enumerate() {
        let on = marks.iter().any(|m| (m.start..m.end).contains(&i));
        if on != lit {
            flush(&mut run, lit);
            lit = on;
        }
        run.push(c);
    }
    flush(&mut run, lit);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(16.0));
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(at, galley, text_primary());
}

fn row(ui: &mut Ui, item: &Item) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.title));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let icon = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(16.0, 16.0));
    let kind = match &item.goal {
        Goal::Database(_) => Some(IconKind::DatabaseGrid),
        Goal::Section(s) => SECTIONS.iter().find(|x| x.0 == *s).map(|x| x.1),
        Goal::Command(_) => Some(IconKind::Sparkles),
        Goal::Create(_) => Some(IconKind::Plus),
        _ => None,
    };
    let p = ui.painter();
    match kind {
        Some(kind) => paint_icon(p, icon, kind, text_secondary()),
        None => {
            let glyph = if item.glyph.is_empty() {
                "◇"
            } else {
                &item.glyph
            };
            p.text(
                icon.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(15.0),
                text_secondary(),
            );
        }
    }
    let mut right = rect.right() - 16.0;
    if !item.place.is_empty() {
        let mut job = LayoutJob::simple_singleline(
            item.place.clone(),
            FontId::proportional(12.0),
            text_muted(),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(184.0);
        let galley = p.layout_job(job);
        right -= galley.size().x;
        p.galley(
            pos2(right, rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::PLACEHOLDER,
        );
        right -= 16.0;
    }
    let text = Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top()),
        pos2(right, rect.bottom()),
    );
    paint_text(ui, text, &item.title, &item.marks);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Shows the switcher while it is open and goes where the reader picks.
pub fn show(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    let was_open = Id::unique("ks_search_open");
    if !ks.quick_find_open {
        ctx.data_mut(|d| d.remove::<bool>(was_open));
        return;
    }
    let first =
        ctx.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(was_open), true));
    if first {
        ks.search_query.clear();
        STATE.with(|s| *s.borrow_mut() = State::default());
    }
    let mut state = STATE.with(|s| s.borrow().clone());
    let seen = panes::pages_signature(&ks.notes) ^ (ks.bases.len() as u64) << 48;
    if first || state.query != ks.search_query || state.seen != seen {
        if state.query != ks.search_query {
            state.selected = 0;
        }
        state.query.clone_from(&ks.search_query);
        state.seen = seen;
        state.items = Rc::new(search(ks, &state.query));
    }
    let count = state.items.len();
    state.selected = state.selected.min(count.saturating_sub(1));

    // Taken before the text field sees them.
    let key = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
    let mut moved = first;
    if count > 0 {
        if key(Modifiers::NONE, Key::ArrowDown) {
            state.selected = (state.selected + 1) % count;
            moved = true;
        }
        if key(Modifiers::NONE, Key::ArrowUp) {
            state.selected = (state.selected + count - 1) % count;
            moved = true;
        }
    }
    let mut close = key(Modifiers::NONE, Key::Escape);
    let new_tab = key(Modifiers::COMMAND, Key::Enter);
    let mut pick = (new_tab || key(Modifiers::NONE, Key::Enter)).then_some(state.selected);

    let modal = surfaces::nsm_palette(ctx, Id::unique("ks_search"), |ui| {
        surfaces::frame(ui, 16, Elevation::Sheet, Margin::same(8), |ui| {
            ui.set_width(WIDTH);
            ui.add_space(4.0);
            let line = ui.horizontal(|ui| {
                ui.add_space(12.0);
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(18.0, 18.0)),
                    IconKind::Search,
                    text_muted(),
                );
                ui.add_space(4.0);
                ui.add(
                    line_edit(&mut ks.search_query)
                        .id(Id::unique("ks_search_field"))
                        .font(FontId::proportional(18.0))
                        .frame(egui::Frame::NONE)
                        .hint_text(crate::i18n::say(
                            "Go to a page, search every word, or do something",
                        ))
                        .desired_width(WIDTH - 72.0),
                )
            });
            line.inner.request_focus();
            ui.add_space(4.0);
            nsm::divider(ui, None);
            ui.add_space(4.0);
            let view = ScrollArea::vertical()
                .id_salt("ks_search_rows")
                .max_height(ROW_H * 8.5)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // The highlight is one shape that slides, under the text.
                    let top = ui.cursor().min;
                    let y = super::motion::tween(
                        ctx,
                        Id::unique("ks_search_mark"),
                        state.selected as f32 * ROW_H,
                        if first { 0.0 } else { 0.10 },
                        super::motion::EASE_OUT,
                    );
                    if count > 0 {
                        let r = Rect::from_min_size(
                            top + vec2(0.0, y),
                            vec2(ui.available_width(), ROW_H),
                        );
                        ui.painter().rect_filled(r, 8, sidebar_active());
                    }
                    let mouse = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
                    for (i, item) in state.items.iter().enumerate() {
                        let resp = row(ui, item);
                        if resp.hovered() && mouse {
                            state.selected = i;
                        }
                        if moved && i == state.selected {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            pick = Some(i);
                        }
                    }
                });
            let _ = view;
            if count == 0 {
                super::empty::show(
                    ui,
                    IconKind::Search,
                    crate::i18n::say("Nothing found"),
                    crate::i18n::say("Try fewer or other words."),
                    None,
                );
            }
            nsm::command_palette_footer(ui, count);
        });
    });
    close |= modal.should_close();

    if let Some(item) = pick.and_then(|i| state.items.get(i)) {
        go(ctx, ks, &item.goal, new_tab);
        close = true;
    }
    STATE.with(|s| *s.borrow_mut() = state);
    if close {
        ks.quick_find_open = false;
        ks.next_in_new_tab &= pick.is_some();
    }
}

fn go(ctx: &egui::Context, ks: &mut KnowledgeSpace, goal: &Goal, new_tab: bool) {
    ks.next_in_new_tab |= new_tab;
    let section = |ks: &mut KnowledgeSpace, s| {
        ks.active_section = s;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    };
    match goal {
        Goal::Page(id) => panes::open_page(ks, *id),
        Goal::Line(page, block) => {
            panes::open_page(ks, *page);
            panes::scroll_to_block(ctx, *block);
        }
        Goal::Database(id) => {
            ks.active_base_id = Some(*id);
            section(ks, KnowledgeSection::Bases);
        }
        Goal::Section(s) => section(ks, *s),
        Goal::Command(i) => ks.wants = Some(Wants::Command(*i)),
        Goal::Create(title) => ks.create_titled = Some(title.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_vault::add_markdown_page;

    fn space() -> KnowledgeSpace {
        let mut ks = KnowledgeSpace::empty();
        add_markdown_page(
            &mut ks,
            "Cell biology",
            "Membranes and #bio\n- [ ] read",
            None,
        );
        add_markdown_page(&mut ks, "Celebration", "Cake for the biology class", None);
        add_markdown_page(
            &mut ks,
            "Physics",
            "---\naliases: [Mechanics]\n---\nx",
            None,
        );
        ks
    }

    fn titles(ks: &KnowledgeSpace, q: &str) -> Vec<String> {
        search(ks, q).into_iter().map(|i| i.title).collect()
    }

    #[test]
    fn a_mistyped_or_partial_title_comes_first() {
        let ks = space();
        assert_eq!(titles(&ks, "bio")[0], "Cell biology");
        assert_eq!(titles(&ks, "biolgy")[0], "Cell biology");
        assert_eq!(titles(&ks, "cell bio")[0], "Cell biology");
        assert_eq!(
            titles(&ks, "mechan")[0],
            "Physics",
            "found by its other name"
        );
    }

    #[test]
    fn text_filters_and_new_pages_are_offered() {
        let ks = space();
        let hits = search(&ks, "cake");
        assert!(matches!(hits[0].goal, Goal::Line(..)), "{hits:?}");
        assert!(matches!(&hits.last().unwrap().goal, Goal::Create(t) if t == "cake"));
        let exact = search(&ks, "physics");
        assert!(!exact.iter().any(|i| matches!(i.goal, Goal::Create(_))));
        assert_eq!(titles(&ks, "#bio"), ["Cell biology"]);
        assert_eq!(titles(&ks, "task:open"), ["read"]);
        assert_eq!(search(&ks, "").len(), 3);
    }

    #[test]
    fn a_long_line_is_shown_around_the_match() {
        let text = format!("{}needle end", "é ".repeat(50));
        let m = MatchSpan {
            start: 100,
            end: 106,
        };
        let (shown, marks) = around(&text, vec![m]);
        let hit: String = shown
            .chars()
            .skip(marks[0].start)
            .take(marks[0].end - marks[0].start)
            .collect();
        assert_eq!(hit, "needle");
    }
}
