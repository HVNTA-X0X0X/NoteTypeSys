//! The linked-notes side of Knowledge: page tabs with history, rendered inline Markdown with
//! clickable links, `[[` completion, link previews, the right-hand page panel and the status bar.

use crate::ui::spoken::Tip as _;
use std::cell::RefCell;
use std::rc::Rc;

use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Key, Layout, Margin,
    Modifiers, Order, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};
use uuid::Uuid;

use crate::engine::knowledge_inline::{
    LinkIndex, LinkTarget, Span, Style, complete_link, has_markup, note_tags, open_link_query,
    parse,
};
use crate::engine::knowledge_rows::PageSource;
use crate::engine::knowledge_standalone::{
    KnowledgeNote, KnowledgeSection, KnowledgeSpace, NotionBlock, NotionBlockKind,
};
use crate::engine::knowledge_vault::{link_heading, link_page, rename_links};
use notesys_design_system::nsm::ButtonSize;

use super::icons::IconKind;
use super::nsm;
use super::surfaces::{self, Elevation};
use super::theme::*;

pub const TAB_H: f32 = 36.0;
pub const STATUS_H: f32 = 26.0;
/// `KnowledgeSpace::page_drawer_mode` value that shows the page panel.
pub const PANEL_MODE: u8 = 3;

// ------------------------------------------------------------------------------------------------
// Link index cache
// ------------------------------------------------------------------------------------------------

type IndexSlot = Option<(u64, Rc<LinkIndex>)>;

thread_local! {
    static INDEX: RefCell<IndexSlot> = const { RefCell::new(None) };
}

/// Changes whenever a page is edited, added, renamed or removed.
pub fn pages_signature(notes: &[KnowledgeNote]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    notes.len().hash(&mut h);
    for n in notes {
        (n.id, n.trashed, n.updated_at, n.tags.len()).hash(&mut h);
        n.title.hash(&mut h);
    }
    h.finish()
}

/// The link index, rebuilt only when the pages changed.
pub fn link_index(notes: &[KnowledgeNote]) -> Rc<LinkIndex> {
    let sig = pages_signature(notes);
    INDEX.with(|c| {
        let mut slot = c.borrow_mut();
        if let Some((s, ix)) = slot.as_ref()
            && *s == sig
        {
            return Rc::clone(ix);
        }
        let ix = Rc::new(LinkIndex::build(notes));
        *slot = Some((sig, Rc::clone(&ix)));
        ix
    })
}

fn title_of(note: &KnowledgeNote) -> &str {
    let t = note.title.trim();
    if t.is_empty() {
        crate::i18n::say("Untitled")
    } else {
        t
    }
}

fn glyph_of(note: &KnowledgeNote) -> &str {
    if note.icon.is_empty() {
        "◇"
    } else {
        note.icon.as_str()
    }
}

// ------------------------------------------------------------------------------------------------
// Navigation: tabs, back and forward
// ------------------------------------------------------------------------------------------------

pub fn open_page(ks: &mut KnowledgeSpace, id: Uuid) {
    ks.active_note_id = Some(id);
    ks.active_section = KnowledgeSection::Notes;
    ks.trash_open = false;
    ks.side_peek_note_id = None;
    ks.record_recent_note(id);
}

/// The block of a page's heading with this text.
fn heading(ks: &KnowledgeSpace, page: Uuid, text: &str) -> Option<Uuid> {
    let page = ks.notes.iter().find(|n| n.id == page)?;
    page.blocks
        .iter()
        .find(|b| heading_level(b).is_some() && b.text.trim().eq_ignore_ascii_case(text))
        .map(|b| b.id)
}

/// Follow an inline link. A `[[Page]]` that does not exist yet is queued for creation.
pub fn follow(ks: &mut KnowledgeSpace, ctx: &egui::Context, target: LinkTarget) {
    match target {
        LinkTarget::Page(title) => {
            let id = link_index(&ks.notes)
                .titles
                .get(&link_page(&title).to_lowercase())
                .copied();
            match id {
                Some(id) => {
                    open_page(ks, id);
                    if let Some(block) = link_heading(&title).and_then(|h| heading(ks, id, h)) {
                        scroll_to_block(ctx, block);
                    }
                }
                None => ks.create_titled = Some(link_page(&title).to_owned()),
            }
        }
        LinkTarget::Tag(tag) => {
            ks.tag_focus = Some(tag.to_lowercase());
            ks.panel_tab = 3;
            ks.page_drawer_mode = PANEL_MODE;
            ks.side_peek_note_id = None;
        }
        LinkTarget::Url(url) if url.starts_with("notesys://") => {
            ks.wants = Some(crate::engine::knowledge_standalone::Wants::Link(url));
        }
        LinkTarget::Url(url) => crate::ui::cloud_page::open_note_link(ctx, &url),
    }
}

/// A page whose title is being typed: the page, its title before, and the text field.
type Renaming = (Uuid, String, Id);

fn renaming_id() -> Id {
    Id::unique("kp_renaming")
}

/// Call with the title from before the edit. Links follow once the field is left, not per letter.
pub fn title_edited(ctx: &egui::Context, page: Uuid, before: &str, field: Id) {
    let open = ctx.data(|d| d.get_temp::<Renaming>(renaming_id()));
    if open.is_none_or(|r| r.0 != page) {
        ctx.data_mut(|d| d.insert_temp(renaming_id(), (page, before.to_owned(), field)));
    }
}

/// Points every link at the new title when the reader has finished typing it.
pub fn finish_rename(ctx: &egui::Context, ks: &mut KnowledgeSpace) -> Option<String> {
    let (page, before, field) = ctx.data(|d| d.get_temp::<Renaming>(renaming_id()))?;
    if ctx.memory(|m| m.has_focus(field)) && ks.active_note_id == Some(page) {
        return None;
    }
    ctx.data_mut(|d| d.remove::<Renaming>(renaming_id()));
    let title = ks.notes.iter().find(|n| n.id == page)?.title.clone();
    let count = rename_links(ks, page, &before, &title);
    (count > 0).then(|| {
        crate::i18n::fill(
            "Links updated in {count} {}",
            &[
                &count,
                &(if count == 1 {
                    crate::i18n::say("place")
                } else {
                    crate::i18n::say("places")
                }),
            ],
        )
    })
}

/// Keep the open tabs in step with the page on screen. Opening a page reuses the current tab.
pub fn sync_tabs(ks: &mut KnowledgeSpace) {
    let live: rustc_hash::FxHashSet<Uuid> = ks
        .notes
        .iter()
        .filter(|n| !n.trashed)
        .map(|n| n.id)
        .collect();
    ks.open_tabs.retain(|t| live.contains(t));
    ks.nav_back.retain(|t| live.contains(t));
    ks.nav_forward.retain(|t| live.contains(t));
    let Some(now) = ks.active_note_id.filter(|id| live.contains(id)) else {
        return;
    };
    let before = ks.last_page;
    if before == Some(now) && ks.open_tabs.contains(&now) {
        return;
    }
    if !ks.open_tabs.contains(&now) {
        let current = before.and_then(|b| ks.open_tabs.iter().position(|t| *t == b));
        match current {
            Some(i) if !ks.next_in_new_tab => ks.open_tabs[i] = now,
            Some(i) => ks.open_tabs.insert(i + 1, now),
            None => ks.open_tabs.push(now),
        }
    }
    ks.next_in_new_tab = false;
    let moving = std::mem::take(&mut ks.nav_moving);
    if let Some(b) = before.filter(|b| *b != now && !moving && live.contains(b)) {
        ks.nav_back.push(b);
        if ks.nav_back.len() > 50 {
            ks.nav_back.remove(0);
        }
        ks.nav_forward.clear();
    }
    ks.last_page = Some(now);
}

fn go(ks: &mut KnowledgeSpace, back: bool) {
    let (from, to) = if back {
        (&mut ks.nav_back, &mut ks.nav_forward)
    } else {
        (&mut ks.nav_forward, &mut ks.nav_back)
    };
    if let Some(id) = from.pop() {
        if let Some(cur) = ks.last_page {
            to.push(cur);
        }
        ks.nav_moving = true;
        open_page(ks, id);
    }
}

fn close_tab(ks: &mut KnowledgeSpace, i: usize) {
    if ks.open_tabs.len() < 2 || i >= ks.open_tabs.len() {
        return;
    }
    let id = ks.open_tabs.remove(i);
    if ks.active_note_id == Some(id) {
        let next = ks.open_tabs[i.min(ks.open_tabs.len() - 1)];
        ks.last_page = Some(next);
        open_page(ks, next);
    }
}

pub fn shortcuts(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    if ks.active_section != KnowledgeSection::Notes || ks.trash_open {
        return;
    }
    let pressed = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Modifiers::ALT, Key::ArrowLeft) {
        go(ks, true);
    }
    if pressed(Modifiers::ALT, Key::ArrowRight) {
        go(ks, false);
    }
    let at = ks
        .active_note_id
        .and_then(|id| ks.open_tabs.iter().position(|t| *t == id));
    if let Some(i) = at {
        if pressed(Modifiers::COMMAND, Key::W) {
            close_tab(ks, i);
        } else if pressed(Modifiers::CTRL, Key::Tab) {
            let next = ks.open_tabs[(i + 1) % ks.open_tabs.len()];
            open_page(ks, next);
        }
    }
}

pub fn show_tab_strip(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let glass = super::floating::on();
    let height = if glass { super::floating::TOP } else { TAB_H };
    let (bar, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let line = Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6));
    if !glass {
        ui.painter().rect_filled(bar, 0, bg_library_sidebar());
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, line);
    }
    let (above, end) = if glass {
        (0.0, super::floating::window_buttons(ui, bar.top()))
    } else {
        (5.0, 0.0)
    };
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            // The tabs start 5 px below the top edge; the buttons line up with them.
            .max_rect(Rect::from_min_max(
                bar.min + vec2(8.0, above),
                bar.max - vec2(8.0 + end, 0.0),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut bar_ui;
    ui.spacing_mut().item_spacing.x = 2.0;
    super::floating::capsule(ui, super::floating::TOP_CAPSULE, 4.0, |ui| {
        for (back, icon, tip) in [
            (
                true,
                IconKind::ChevronLeft,
                crate::i18n::say("Back (Alt+Left)"),
            ),
            (
                false,
                IconKind::ChevronRight,
                crate::i18n::say("Forward (Alt+Right)"),
            ),
        ] {
            let on = !if back { &ks.nav_back } else { &ks.nav_forward }.is_empty();
            ui.add_enabled_ui(on, |ui| {
                if nsm::icon_button(ui, ("kp_nav", back), icon, false, ButtonSize::Sm, tip)
                    .clicked()
                {
                    go(ks, back);
                }
            });
        }
    });
    ui.add_space(if glass { 12.0 } else { 6.0 });

    let count = ks.open_tabs.len().max(1) as f32;
    // On glass they share the capsule edge to edge.
    let gap = if glass { 0.0 } else { 2.0 };
    let tab_w = ((ui.available_width() - 48.0) / count - gap)
        .clamp(48.0, 188.0)
        .floor();
    ui.spacing_mut().item_spacing.x = gap;
    let (mut open, mut close, mut swap) = (None, None, None);
    let left = ui.cursor().left();
    let last = ks.open_tabs.len().saturating_sub(1);
    if glass {
        let all = vec2(count * tab_w, super::floating::TOP_CAPSULE);
        let all = Rect::from_min_size(
            pos2(left, bar.center().y - 0.5 * super::floating::TOP_CAPSULE),
            all,
        );
        ui.painter().add(super::floating::shape(ui, all));
    }
    for (i, &id) in ks.open_tabs.iter().enumerate() {
        let Some(note) = ks.notes.iter().find(|n| n.id == id) else {
            continue;
        };
        let active = ks.active_note_id == Some(id);
        let (rect, resp) = ui.allocate_exact_size(
            vec2(
                tab_w,
                if glass {
                    super::floating::TOP_CAPSULE
                } else {
                    TAB_H - 5.0
                },
            ),
            Sense::click_and_drag(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, true, active, title_of(note))
        });
        let shape = rect;
        let round = CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        };
        let p = ui.painter();
        if glass {
            // A single one needs no mark: the capsule around it is the tab.
            if active && last > 0 {
                p.rect_filled(
                    shape.shrink(4.0),
                    super::floating::TOP_RADIUS,
                    selected_on_glass(),
                );
            } else if resp.hovered() {
                p.rect_filled(
                    shape.shrink(4.0),
                    super::floating::TOP_RADIUS,
                    toolbar_hover(),
                );
            }
        } else if active {
            p.rect_filled(shape, round, bg_library_main());
            for x in [shape.left() + 0.5, shape.right() - 0.5] {
                p.vline(x, shape.top() + 8.0..=shape.bottom(), line);
            }
        } else if resp.hovered() {
            p.rect_filled(shape.shrink2(vec2(2.0, 3.0)), 8, toolbar_hover());
        }
        let under_pointer = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.contains(p));
        let can_close = last > 0 && tab_w > 60.0 && (active || under_pointer);
        let text = Rect::from_min_max(
            pos2(shape.left() + 12.0, shape.top()),
            pos2(
                shape.right() - if can_close { 28.0 } else { 10.0 },
                shape.bottom(),
            ),
        );
        let fg = if active {
            text_primary()
        } else {
            text_secondary()
        };
        elided(
            ui,
            text,
            &format!("{}  {}", glyph_of(note), title_of(note)),
            FontId::proportional(12.5),
            fg,
        );
        if can_close {
            let x = Rect::from_center_size(
                pos2(shape.right() - 16.0, shape.center().y),
                vec2(18.0, 18.0),
            );
            let xr = ui.interact(x, resp.id.with("close"), Sense::click());
            if xr.hovered() {
                ui.painter().rect_filled(x, 4, toolbar_hover());
            }
            ui.painter().text(
                x.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(13.0),
                text_muted(),
            );
            if xr.tip("Close tab (Ctrl+W)").clicked() {
                close = Some(i);
            }
        }
        if resp.clicked() {
            open = Some(id);
        }
        if resp.middle_clicked() {
            close = Some(i);
        }
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let to = (((p.x - left) / (tab_w + gap)).max(0.0) as usize).min(last);
            if to != i {
                swap = Some((i, to));
            }
        }
    }
    ui.add_space(if glass { 8.0 } else { 4.0 });
    let new = super::floating::capsule(ui, super::floating::TOP_CAPSULE, 4.0, |ui| {
        nsm::icon_button(
            ui,
            "kp_new_tab",
            IconKind::Plus,
            false,
            ButtonSize::Sm,
            crate::i18n::say("Open a page in a new tab"),
        )
    });
    if new.clicked() {
        ks.next_in_new_tab = true;
        ks.quick_find_open = true;
    }
    if let Some((a, b)) = swap {
        ks.open_tabs.swap(a, b);
        ks.dirty = true;
    }
    if let Some(i) = close {
        close_tab(ks, i);
    } else if let Some(id) = open {
        open_page(ks, id);
    }
}

/// One line of text, vertically centred in `rect` and cut with an ellipsis.
pub fn elided(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(8.0));
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(at, galley, color);
}

// ------------------------------------------------------------------------------------------------
// Rendered inline text
// ------------------------------------------------------------------------------------------------

/// What the reader did with the rendered text of a page this frame.
#[derive(Default)]
pub struct InlineNav {
    follow: Option<LinkTarget>,
    /// Start editing at this character.
    pub edit_at: Option<usize>,
    hover: Option<(String, Rect)>,
}

#[derive(Clone)]
pub struct InlineLook {
    pub size: f32,
    pub family: FontFamily,
    pub color: Color32,
    pub width: f32,
}

/// Styled text ready to lay out.
fn span_format(st: &Style, look: &InlineLook) -> TextFormat {
    let mut f = TextFormat::simple(FontId::new(look.size, look.family.clone()), look.color);
    if st.bold {
        f.font_id.family = semibold_family();
    }
    f.italics = st.italic;
    if st.code {
        f.font_id = FontId::new(look.size * 0.92, mono_family());
        f.background = fill_soft();
    }
    if st.strike {
        f.strikethrough = Stroke::new(1.0_f32, look.color);
    }
    if st.mark {
        f.background = Color32::from_rgba_unmultiplied(255, 212, 0, 70);
    }
    if st.card {
        f.color = accent_color();
    }
    match &st.link {
        Some(LinkTarget::Tag(_)) => {
            f.color = accent_color();
            f.background = accent_color().gamma_multiply(0.14);
        }
        Some(_) => {
            f.color = accent_color();
            f.underline = Stroke::new(1.0_f32, accent_color().gamma_multiply(0.45));
        }
        None => {}
    }
    f
}

pub fn inline_job(spans: &[Span], look: &InlineLook) -> LayoutJob {
    let mut job = LayoutJob::default();
    // What is written must not move about while one types.
    job.even_rows = false;
    job.wrap.max_width = look.width;
    for s in spans {
        job.append(&s.text, 0.0, span_format(&s.style, look));
    }
    job
}

/// The text of a line that is being written: styled like the finished line, with the marks shown
/// but faint.
pub fn edit_job(text: &str, look: &InlineLook) -> LayoutJob {
    let mut job = LayoutJob::default();
    // What is written must not move about while one types.
    job.even_rows = false;
    job.wrap.max_width = look.width;
    let plain = TextFormat::simple(FontId::new(look.size, look.family.clone()), look.color);
    if !has_markup(text) {
        job.append(text, 0.0, plain);
        return job;
    }
    let mut mark = plain;
    mark.color = look.color.gamma_multiply(0.4);
    let mut rest = text;
    let mut at = 0;
    let mut take = |n: usize| {
        let end = rest.char_indices().nth(n).map_or(rest.len(), |c| c.0);
        let (now, later) = rest.split_at(end);
        rest = later;
        now
    };
    for s in parse(text) {
        if s.src > at {
            job.append(take(s.src - at), 0.0, mark.clone());
            at = s.src;
        }
        let n = s.text.chars().count();
        let shown = take(n);
        at += n;
        job.append(shown, 0.0, span_format(&s.style, look));
    }
    job.append(take(usize::MAX), 0.0, mark);
    job
}

/// Draw `text` with its Markdown applied. Returns `false`, drawing nothing, when there is no markup
/// or the block is being edited, so the caller shows the editor instead.
pub fn inline_text(
    ui: &mut Ui,
    text: &str,
    editing: bool,
    look: &InlineLook,
    nav: &mut InlineNav,
) -> bool {
    if editing || !has_markup(text) {
        return false;
    }
    let mut spans = parse(text);
    for s in spans.iter_mut().filter(|s| s.style.math) {
        s.text = crate::engine::tex_text::plain(&s.text);
    }
    if spans.iter().all(|s| s.style == Style::default()) {
        return false;
    }
    let job = inline_job(&spans, look);
    let galley = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(look.width, galley.size().y.max(look.size * 1.35)),
        Sense::click(),
    );
    ui.painter()
        .galley(rect.min, std::sync::Arc::clone(&galley), look.color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let Some(p) = resp.hover_pos() else {
        return true;
    };

    // The span at a character of the drawn text, with the span's first character and length.
    let locate = |index: usize| {
        let mut at = 0;
        for s in &spans {
            let n = s.text.chars().count();
            if index < at + n {
                return Some((s, at, n));
            }
            at += n;
        }
        None
    };
    let place = |i: usize| galley.pos_from_cursor(CCursor::new(i));
    let local = p - rect.min;
    let gap: usize = galley.cursor_from_pos(local).index.into();
    // The cursor snaps to the nearest gap between characters; the pointer may be on the character
    // before that gap.
    let gap_x = place(gap).center().x;
    let under = if local.x < gap_x {
        gap.saturating_sub(1)
    } else {
        gap
    };
    let on_text = (local.x - gap_x).abs() < look.size;
    let link = locate(under)
        .filter(|_| on_text)
        .and_then(|(s, at, n)| s.style.link.clone().map(|l| (l, at, n)));
    if let Some((l, at, n)) = link {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if let LinkTarget::Page(t) = &l {
            let (a, b) = (place(at), place(at + n));
            let r = if a.top() == b.top() {
                a.union(b)
            } else {
                Rect::from_center_size(local.to_pos2(), vec2(1.0, look.size))
            };
            nav.hover = Some((t.clone(), r.translate(rect.min.to_vec2())));
        }
        if resp.clicked() {
            nav.follow = Some(l);
        }
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
        if resp.clicked() {
            nav.edit_at = Some(match locate(gap) {
                Some((s, at, _)) if s.style.math => s.src + (gap - at).min(1),
                Some((s, at, _)) => s.src + gap - at,
                None => text.chars().count(),
            });
        }
    }
    true
}

/// Put the caret of the text field `id` at character `at`.
pub fn set_caret(ctx: &egui::Context, id: Id, at: usize) {
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor
        .set_char_range(Some(egui::text::CCursorRange::one(CCursor::new(at))));
    st.store(ctx, id);
}

/// Act on links clicked or hovered in a page.
pub fn finish_inline(ui: &Ui, ks: &mut KnowledgeSpace, nav: InlineNav) {
    if let Some((title, at)) = nav.hover {
        link_preview(ui, ks, &title, at);
    }
    if let Some(l) = nav.follow {
        // Ctrl-click opens in a new tab.
        ks.next_in_new_tab = ui.input(|i| i.modifiers.command);
        follow(ks, ui.ctx(), l);
    }
}

fn link_preview(ui: &Ui, ks: &KnowledgeSpace, title: &str, at: Rect) {
    let found = link_index(&ks.notes)
        .titles
        .get(&link_page(title).to_lowercase())
        .and_then(|id| ks.notes.iter().find(|n| n.id == *id));
    let screen = ui.ctx().content_rect();
    let (pivot, y) = if at.bottom() + 220.0 < screen.bottom() {
        (Align2::LEFT_TOP, at.bottom() + 6.0)
    } else {
        (Align2::LEFT_BOTTOM, at.top() - 6.0)
    };
    egui::Area::new(Id::unique("kp_link_preview"))
        .order(Order::Tooltip)
        .interactable(false)
        .pivot(pivot)
        .fixed_pos(pos2(at.left().min(screen.right() - 330.0), y))
        .show(ui.ctx(), |ui| {
            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(12), |ui| {
                ui.set_width(296.0);
                let heading = found.map_or_else(
                    || title.to_owned(),
                    |n| format!("{}  {}", glyph_of(n), title_of(n)),
                );
                ui.label(
                    RichText::new(heading)
                        .size(14.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.add_space(4.0);
                let text = match found {
                    None => crate::i18n::say("This page does not exist yet. Click to create it.")
                        .to_owned(),
                    Some(n) => {
                        let t = excerpt(n, 220);
                        if t.is_empty() {
                            crate::i18n::say("Empty page").into()
                        } else {
                            t
                        }
                    }
                };
                ui.label(RichText::new(text).size(12.0).color(text_secondary()));
            });
        });
}

/// Blocks of a page drawn for reading: links work, nothing can be edited.
pub fn read_blocks(ui: &mut Ui, blocks: &[NotionBlock], width: f32, nav: &mut InlineNav) {
    let mut numbers = [0usize; crate::engine::knowledge_blocks::MAX_INDENT as usize + 1];
    ui.spacing_mut().item_spacing.y = 4.0;
    for b in blocks {
        let level = usize::from(b.indent).min(numbers.len() - 1);
        let number = crate::engine::knowledge_standalone::next_number(&mut numbers, level, b.kind);
        let (size, bold) = match b.kind {
            NotionBlockKind::Heading1 => (20.0, true),
            NotionBlockKind::Heading2 | NotionBlockKind::ToggleHeading => (17.0, true),
            NotionBlockKind::Heading3 => (15.0, true),
            _ => (14.0, false),
        };
        let lead = match b.kind {
            NotionBlockKind::BulletList => "•".to_owned(),
            NotionBlockKind::NumberedList => format!("{number}."),
            NotionBlockKind::Toggle | NotionBlockKind::ToggleHeading => "▸".to_owned(),
            NotionBlockKind::Callout => b.details.clone(),
            _ => String::new(),
        };
        let todo = b.kind == NotionBlockKind::Todo;
        let inset = level as f32 * 20.0 + if lead.is_empty() && !todo { 0.0 } else { 24.0 };
        let look = InlineLook {
            size,
            family: if b.kind == NotionBlockKind::Code {
                mono_family()
            } else if bold {
                semibold_family()
            } else {
                FontFamily::Proportional
            },
            color: if todo && b.checked {
                text_muted()
            } else {
                text_primary()
            },
            width: (width - inset).max(80.0),
        };
        match b.kind {
            NotionBlockKind::Divider => nsm::divider(ui, None),
            NotionBlockKind::Image | NotionBlockKind::File => {
                super::knowledge_blocks::attachment(ui, b, look.width);
            }
            NotionBlockKind::SimpleTable => read_table(ui, b),
            NotionBlockKind::TableOfContents | NotionBlockKind::Button => {}
            NotionBlockKind::InlineDatabase | NotionBlockKind::Query | NotionBlockKind::Embed => {
                quiet(ui, &format!("{} {}", b.kind.badge(), b.text));
            }
            _ if b.text.trim().is_empty() => ui.add_space(4.0),
            _ => {
                let text = if b.kind == NotionBlockKind::PageLink {
                    format!("[[{}]]", b.text)
                } else {
                    b.text.clone()
                };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if inset > 0.0 {
                        let (r, _) = ui.allocate_exact_size(vec2(inset, 20.0), Sense::hover());
                        let at = pos2(r.right() - 14.0, r.center().y);
                        if todo {
                            let mark = Rect::from_center_size(at, vec2(16.0, 16.0));
                            todo_mark(ui, mark, b.checked);
                        } else if !lead.is_empty() {
                            ui.painter().text(
                                at,
                                Align2::CENTER_CENTER,
                                &lead,
                                FontId::proportional(size),
                                text_secondary(),
                            );
                        }
                    }
                    let mut own = InlineNav::default();
                    if b.kind == NotionBlockKind::Code
                        || !inline_text(ui, &text, false, &look, &mut own)
                    {
                        let font = FontId::new(look.size, look.family.clone());
                        let galley = ui.painter().layout(text, font, look.color, look.width);
                        let (r, _) = ui
                            .allocate_exact_size(vec2(look.width, galley.size().y), Sense::hover());
                        ui.painter().galley(r.min, galley, look.color);
                    }
                    nav.follow = nav.follow.take().or(own.follow);
                    nav.hover = nav.hover.take().or(own.hover);
                });
            }
        }
    }
}

/// The box in front of a to-do.
pub fn todo_mark(ui: &Ui, rect: Rect, done: bool) {
    let p = ui.painter();
    if done {
        p.rect_filled(rect, 4, accent_color());
        super::icons::paint_icon(
            p,
            rect.shrink(3.0),
            IconKind::Check,
            crate::ui::theme::on_accent(),
        );
    } else {
        let line = Stroke::new(1.5_f32, text_muted());
        p.rect_stroke(rect, 4, line, egui::StrokeKind::Inside);
    }
}

fn read_table(ui: &mut Ui, b: &NotionBlock) {
    egui::Grid::new(("read_table", b.id))
        .striped(true)
        .spacing(vec2(16.0, 6.0))
        .show(ui, |ui| {
            for (i, row) in b.table_rows.iter().enumerate() {
                for cell in row {
                    let text: String = parse(cell).into_iter().map(|s| s.text).collect();
                    let mut text = RichText::new(text).size(13.0).color(text_primary());
                    if i == 0 {
                        text = text.family(semibold_family());
                    }
                    ui.label(text);
                }
                ui.end_row();
            }
        });
}

/// The first `max` characters of a page as plain words.
pub fn excerpt(n: &KnowledgeNote, max: usize) -> String {
    let mut out = String::new();
    for b in &n.blocks {
        if b.kind == NotionBlockKind::Divider || b.text.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.extend(parse(&b.text).into_iter().map(|s| s.text));
        if out.chars().count() > max {
            return out.chars().take(max).chain(['…']).collect();
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------
// `[[` completion
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum MenuKey {
    Up,
    Down,
    Pick,
}

#[derive(Clone)]
struct LinkMenu {
    field: Id,
    selected: usize,
    key: Option<MenuKey>,
    /// The start of a link whose menu was dismissed with Escape.
    dismissed: Option<usize>,
}

fn menu_id() -> Id {
    Id::unique("kp_link_menu")
}

/// Take the keys that drive the open completion menu before the text field sees them.
pub fn link_menu_keys(ctx: &egui::Context) {
    let Some(mut m) = ctx.data(|d| d.get_temp::<LinkMenu>(menu_id())) else {
        return;
    };
    if !ctx.memory(|mem| mem.has_focus(m.field)) {
        ctx.data_mut(|d| d.remove::<LinkMenu>(menu_id()));
        return;
    }
    if m.dismissed.is_some() || m.key.is_some() {
        return;
    }
    let take = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    m.key = if take(Key::ArrowDown) {
        Some(MenuKey::Down)
    } else if take(Key::ArrowUp) {
        Some(MenuKey::Up)
    } else if take(Key::Enter) || take(Key::Tab) {
        Some(MenuKey::Pick)
    } else {
        None
    };
    ctx.data_mut(|d| d.insert_temp(menu_id(), m));
}

/// Offer pages (`(icon, title)`) for an unclosed `[[` at the caret of the focused field `field`.
/// Returns `true` when a page was picked and `text` changed.
pub fn link_menu(
    ui: &Ui,
    field: Id,
    text: &mut String,
    pages: &[(String, String)],
    under: Rect,
) -> bool {
    let ctx = ui.ctx();
    let clear = || ctx.data_mut(|d| d.remove::<LinkMenu>(menu_id()));
    let caret: Option<usize> = egui::TextEdit::load_state(ctx, field)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index.into());
    let Some((caret, (start, query))) =
        caret.and_then(|c| open_link_query(text, c).map(|q| (c, q)))
    else {
        clear();
        return false;
    };
    let mut m = ctx
        .data(|d| d.get_temp::<LinkMenu>(menu_id()))
        .filter(|m| m.field == field)
        .unwrap_or(LinkMenu {
            field,
            selected: 0,
            key: None,
            dismissed: None,
        });
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        m.dismissed = Some(start);
    }
    if m.dismissed == Some(start) {
        ctx.data_mut(|d| d.insert_temp(menu_id(), m));
        return false;
    }
    m.dismissed = None;
    let new = query.trim();
    let q = new.to_lowercase();
    let mut hits: Vec<(&str, &str)> = pages
        .iter()
        .filter(|(_, t)| !t.trim().is_empty() && t.to_lowercase().contains(&q))
        .map(|(g, t)| (g.as_str(), t.as_str()))
        .collect();
    hits.sort_by_key(|(_, t)| (!t.to_lowercase().starts_with(&q), t.len()));
    hits.truncate(7);
    if !new.is_empty() && !hits.iter().any(|(_, t)| t.to_lowercase() == q) {
        hits.push(("+", new));
    }
    if hits.is_empty() {
        clear();
        return false;
    }
    let n = hits.len();
    m.selected = m.selected.min(n - 1);
    let mut picked = None;
    match m.key.take() {
        Some(MenuKey::Down) => m.selected = (m.selected + 1) % n,
        Some(MenuKey::Up) => m.selected = (m.selected + n - 1) % n,
        Some(MenuKey::Pick) => picked = Some(m.selected),
        None => {}
    }
    egui::Area::new(menu_id().with("area"))
        .order(Order::Foreground)
        .fixed_pos(under.left_bottom() + vec2(0.0, 4.0))
        .constrain(true)
        .show(ctx, |ui| {
            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(8), |ui| {
                ui.set_width(288.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                quiet(ui, crate::i18n::say("Link to page"));
                for (i, (g, t)) in hits.iter().enumerate() {
                    let label = if *g == "+" {
                        crate::i18n::fill("Link to new page “{t}”", &[&t])
                    } else {
                        (*t).to_owned()
                    };
                    if row(ui, g, &label, i == m.selected, 0.0).clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
    if let Some(i) = picked {
        let title = hits[i].1.to_owned();
        let caret = complete_link(text, start, caret, &title);
        set_caret(ctx, field, caret);
        ctx.memory_mut(|mem| mem.request_focus(field));
        clear();
        return true;
    }
    ctx.data_mut(|d| d.insert_temp(menu_id(), m));
    false
}

/// A quiet 28 px list row used by the side panel and menus.
pub fn row(ui: &mut Ui, glyph: &str, label: &str, active: bool, indent: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if active {
        ui.painter().rect_filled(rect, 8, sidebar_active());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 8, toolbar_hover());
    }
    let mut x = rect.left() + 8.0 + indent;
    if !glyph.is_empty() {
        ui.painter().text(
            pos2(x + 8.0, rect.center().y),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(13.0),
            text_muted(),
        );
        x += 24.0;
    }
    let text = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
    elided(ui, text, label, FontId::proportional(13.0), text_primary());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// ------------------------------------------------------------------------------------------------
// Page panel: outline, links, local graph, tags
// ------------------------------------------------------------------------------------------------

fn scroll_id() -> Id {
    Id::unique("kp_scroll_to_block")
}

/// Ask the page to bring a block into view.
pub fn scroll_to_block(ctx: &egui::Context, block: Uuid) {
    ctx.data_mut(|d| d.insert_temp(scroll_id(), block));
    ctx.request_repaint();
}

fn flash_id() -> Id {
    Id::unique("kp_flash")
}

/// Mark a paragraph for a moment, so that the eye finds it.
pub fn flash_block(ctx: &egui::Context, block: Uuid) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(flash_id(), (block, now)));
}

/// How strongly `block` is marked, from 1 down to 0.
pub fn flash(ctx: &egui::Context, block: Uuid) -> f32 {
    const LASTS: f64 = 1.8;
    let Some((b, at)) = ctx.data(|d| d.get_temp::<(Uuid, f64)>(flash_id())) else {
        return 0.0;
    };
    if b != block {
        return 0.0;
    }
    let past = (ctx.input(|i| i.time) - at) / LASTS;
    if past >= 1.0 {
        ctx.data_mut(|d| d.remove::<(Uuid, f64)>(flash_id()));
        return 0.0;
    }
    ctx.request_repaint();
    (1.0 - past * past) as f32
}

/// Whether `block` is the one to bring into view; asking clears the request.
pub fn take_scroll(ctx: &egui::Context, block: Uuid) -> bool {
    let hit = ctx.data(|d| d.get_temp::<Uuid>(scroll_id())) == Some(block);
    if hit {
        ctx.data_mut(|d| d.remove::<Uuid>(scroll_id()));
    }
    hit
}

fn heading_level(b: &NotionBlock) -> Option<u8> {
    match b.kind {
        NotionBlockKind::Heading1 => Some(1),
        NotionBlockKind::Heading2 | NotionBlockKind::ToggleHeading => Some(2),
        NotionBlockKind::Heading3 => Some(3),
        _ => None,
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(text)
            .size(11.5)
            .family(semibold_family())
            .color(text_muted()),
    );
    ui.add_space(2.0);
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(text_muted()));
}

pub fn show_page_panel(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let Some(aid) = ks.active_note_id else { return };
    let ix = link_index(&ks.notes);
    egui::Frame::new()
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(180.0));
            ui.horizontal(|ui| {
                let w = ui.available_width() - 36.0;
                ui.allocate_ui(vec2(w, 32.0), |ui| {
                    let _ = nsm::button_group(
                        ui,
                        "kp_panel_tabs",
                        &mut ks.panel_tab,
                        &[
                            (0, crate::i18n::say("Outline")),
                            (1, "Links"),
                            (2, crate::i18n::say("Graph")),
                            (3, crate::i18n::say("Tags")),
                        ],
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if nsm::close_button(ui, "kp_panel_close", crate::i18n::say("Close panel"))
                        .clicked()
                    {
                        ks.page_drawer_mode = 0;
                    }
                });
            });
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt(("kp_panel", ks.panel_tab))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    match ks.panel_tab {
                        0 => outline(ui, ks, aid),
                        1 => links(ui, ks, &ix, aid),
                        2 => local_graph(ui, ks, &ix, aid),
                        _ => tags(ui, ks, &ix, aid),
                    }
                });
        });
}

fn outline(ui: &mut Ui, ks: &KnowledgeSpace, aid: Uuid) {
    let Some(n) = ks.notes.iter().find(|n| n.id == aid) else {
        return;
    };
    let mut any = false;
    caption(ui, crate::i18n::say("On this page"));
    for b in &n.blocks {
        let Some(level) = heading_level(b).filter(|_| !b.text.trim().is_empty()) else {
            continue;
        };
        any = true;
        let text: String = parse(&b.text).into_iter().map(|s| s.text).collect();
        if row(ui, "", &text, false, f32::from(level - 1) * 14.0).clicked() {
            scroll_to_block(ui.ctx(), b.id);
        }
    }
    if !any {
        quiet(
            ui,
            crate::i18n::say("Headings you add to the page are listed here."),
        );
    }
}

fn page_rows(ui: &mut Ui, ks: &KnowledgeSpace, ids: &[Uuid]) -> Option<Uuid> {
    let mut open = None;
    for id in ids {
        if let Some(n) = ks.notes.iter().find(|n| n.id == *id)
            && row(ui, glyph_of(n), title_of(n), false, 0.0).clicked()
        {
            open = Some(*id);
        }
    }
    open
}

fn links(ui: &mut Ui, ks: &mut KnowledgeSpace, ix: &LinkIndex, aid: Uuid) {
    let of = |m: &rustc_hash::FxHashMap<Uuid, Vec<Uuid>>| m.get(&aid).cloned().unwrap_or_default();
    let (back, out) = (of(&ix.back), of(&ix.out));

    caption(ui, &crate::i18n::fill("Linked from ({})", &[&back.len()]));
    let mut open = page_rows(ui, ks, &back);
    if back.is_empty() {
        quiet(ui, crate::i18n::say("No other page links here yet."));
    }
    caption(ui, &crate::i18n::fill("Links to ({})", &[&out.len()]));
    open = page_rows(ui, ks, &out).or(open);
    if out.is_empty() {
        quiet(ui, crate::i18n::say("Type [[ in a block to link a page."));
    }
    if let Some(missing) = ix.missing.get(&aid) {
        caption(ui, crate::i18n::say("Not created yet"));
        for t in missing {
            if row(ui, "+", t, false, 0.0)
                .tip("Create this page")
                .clicked()
            {
                ks.create_titled = Some(t.clone());
            }
        }
    }

    let mentions = ks.unlinked_mentions(aid);
    if !mentions.is_empty() {
        caption(
            ui,
            &crate::i18n::fill("Mentioned without a link ({})", &[&mentions.len()]),
        );
        let title = ks
            .notes
            .iter()
            .find(|n| n.id == aid)
            .map(|n| n.title.clone())
            .unwrap_or_default();
        for (id, name, snippet) in mentions {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 56.0;
                ui.allocate_ui(vec2(w, 28.0), |ui| {
                    if row(ui, "◇", &name, false, 0.0).tip(snippet).clicked() {
                        open = Some(id);
                    }
                });
                if ui.small_button(crate::i18n::say("Link")).clicked() {
                    ks.link_mention_in_note(id, &title);
                }
            });
        }
    }
    if let Some(id) = open {
        open_page(ks, id);
    }
}

fn tag_chips(ui: &mut Ui, list: &[(String, usize)], focus: &mut Option<String>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (t, n) in list {
            let key = t.to_lowercase();
            let on = focus.as_ref() == Some(&key);
            if super::widgets::tool_chip(ui, &format!("#{t}  {n}"), on).clicked() {
                *focus = (!on).then_some(key);
            }
        }
    });
}

fn tags(ui: &mut Ui, ks: &mut KnowledgeSpace, ix: &LinkIndex, aid: Uuid) {
    if let Some(n) = ks.notes.iter().find(|n| n.id == aid) {
        let own: Vec<_> = note_tags(n)
            .into_iter()
            .map(|t| {
                let c = ix.tags.get(&t.to_lowercase()).map_or(0, Vec::len);
                (t, c)
            })
            .collect();
        caption(ui, crate::i18n::say("On this page"));
        if own.is_empty() {
            quiet(
                ui,
                crate::i18n::say("Type #tag in a block or use the Tags property."),
            );
        }
        tag_chips(ui, &own, &mut ks.tag_focus);
    }
    let mut all: Vec<(String, usize)> = ix.tags.iter().map(|(t, v)| (t.clone(), v.len())).collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    caption(ui, &crate::i18n::fill("All tags ({})", &[&all.len()]));
    tag_chips(ui, &all, &mut ks.tag_focus);
    if let Some(t) = ks.tag_focus.clone() {
        let ids = ix.tags.get(&t).cloned().unwrap_or_default();
        caption(ui, &crate::i18n::fill("Pages with #{t}", &[&t]));
        if super::knowledge_standalone::soft_button(ui, crate::i18n::say("Open as a database"))
            .clicked()
        {
            ks.active_base_id = Some(ks.database_of(PageSource::Tag(t)));
            ks.active_section = KnowledgeSection::Bases;
        }
        if let Some(id) = page_rows(ui, ks, &ids) {
            open_page(ks, id);
        }
    }
}

fn local_graph(ui: &mut Ui, ks: &mut KnowledgeSpace, ix: &LinkIndex, aid: Uuid) {
    let mut ids: Vec<Uuid> = Vec::new();
    let around = ix.out.get(&aid).into_iter().chain(ix.back.get(&aid));
    for id in around.flatten() {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    let more = ids.len().saturating_sub(14);
    ids.truncate(14);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, w.min(320.0)), Sense::hover());
    ui.painter().rect_filled(rect, 12, fill_soft());
    let mid = rect.center();
    let radius = rect.width().min(rect.height()) * 0.5 - 40.0;
    let count = ids.len().max(1) as f32;
    let place = |i: usize| {
        let a = std::f32::consts::TAU * i as f32 / count - std::f32::consts::FRAC_PI_2;
        mid + vec2(a.cos(), a.sin()) * radius
    };
    let edge = Stroke::new(1.0_f32, text_muted().gamma_multiply(0.45));
    let joined = |a: &Uuid, b: &Uuid| ix.out.get(a).is_some_and(|v| v.contains(b));
    for (i, id) in ids.iter().enumerate() {
        ui.painter().line_segment([mid, place(i)], edge);
        for (j, other) in ids.iter().enumerate().skip(i + 1) {
            if joined(id, other) || joined(other, id) {
                ui.painter().line_segment([place(i), place(j)], edge);
            }
        }
    }
    let mut open = None;
    let ring = ids.iter().enumerate().map(|(i, id)| (*id, place(i)));
    for (id, at) in std::iter::once((aid, mid)).chain(ring) {
        let Some(n) = ks.notes.iter().find(|n| n.id == id) else {
            continue;
        };
        let me = id == aid;
        let r = ui.interact(
            Rect::from_center_size(at, vec2(30.0, 30.0)),
            Id::unique(("kp_graph_node", id)),
            Sense::click(),
        );
        let size = if me { 8.0 } else { 5.5 } + if r.hovered() { 1.5 } else { 0.0 };
        let color = if me || r.hovered() {
            accent_ink()
        } else {
            text_secondary()
        };
        ui.painter().circle_filled(at, size, color);
        let mut job = LayoutJob::simple_singleline(
            title_of(n).to_owned(),
            FontId::proportional(10.5),
            text_secondary(),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(88.0);
        let g = ui.painter().layout_job(job);
        let min_x = rect.left() + 4.0;
        let max_x = (rect.right() - g.size().x - 4.0).max(min_x);
        let x = (at.x - g.size().x * 0.5).clamp(min_x, max_x);
        ui.painter()
            .galley(pos2(x, at.y + 11.0), g, text_secondary());
        if !me && r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            open = Some(id);
        }
    }
    ui.add_space(8.0);
    if ids.is_empty() {
        quiet(
            ui,
            crate::i18n::say("Pages linked to this one appear around it."),
        );
    } else if more > 0 {
        quiet(
            ui,
            &crate::i18n::fill("{more} more linked pages in the Links tab.", &[&more]),
        );
    }
    if ui.button(crate::i18n::say("Open full graph")).clicked() {
        ks.active_section = KnowledgeSection::Graph;
    }
    if let Some(id) = open {
        open_page(ks, id);
    }
}

// ------------------------------------------------------------------------------------------------
// Status bar
// ------------------------------------------------------------------------------------------------

pub fn show_status_bar(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let (bar, _) = ui.allocate_exact_size(vec2(width, STATUS_H), Sense::hover());
    ui.painter().hline(
        bar.x_range(),
        bar.top() + 0.5,
        Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
    );
    let Some((id, words, chars)) = ks
        .active_note_id
        .and_then(|id| ks.notes.iter().find(|n| n.id == id))
        .map(|n| (n.id, n.word_count(), n.body.chars().count()))
    else {
        return;
    };
    let back = link_index(&ks.notes).back.get(&id).map_or(0, Vec::len);
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(vec2(16.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    let ui = &mut bar_ui;
    ui.spacing_mut().item_spacing.x = 16.0;
    let text = |t: String| RichText::new(t).size(11.5).color(text_muted());
    let plural =
        |n: usize, one: &str, many: &str| crate::i18n::fill(if n == 1 { one } else { many }, &[&n]);
    ui.label(text(
        if ks.dirty {
            crate::i18n::say("Saving…")
        } else {
            crate::i18n::say("Saved")
        }
        .into(),
    ));
    if width > 520.0 {
        ui.label(text(plural(chars, "{} character", "{} characters")));
    }
    ui.label(text(plural(words, "{} word", "{} words")));
    let links = egui::Label::new(text(plural(back, "{} backlink", "{} backlinks")))
        .selectable(false)
        .sense(Sense::click());
    if ui
        .add(links)
        .on_hover_cursor(CursorIcon::PointingHand)
        .tip("Show links to this page")
        .clicked()
    {
        ks.panel_tab = 1;
        ks.page_drawer_mode = PANEL_MODE;
        ks.side_peek_note_id = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_its_letters_while_it_is_styled() {
        let look = InlineLook {
            size: 14.0,
            family: egui::FontFamily::Proportional,
            color: Color32::BLACK,
            width: 200.0,
        };
        for text in [
            "",
            "plain",
            "**bold** and *it*",
            "[[Page|name]] then #tag https://a.b/c",
            "a :: b {{c1::über}} ::: `x::y`",
            "**[a](http://b)** ~~x~~ ==y== \u{1f600}*z*",
            "**open *half [[no ]( {{",
            "Zeile\nzwei **drei\nvier** \\* `",
        ] {
            assert_eq!(edit_job(text, &look).text, text);
        }
    }

    fn space(n: usize) -> (KnowledgeSpace, Vec<Uuid>) {
        let mut ks = KnowledgeSpace::seeded();
        ks.notes = (0..n).map(|_| KnowledgeNote::default()).collect();
        for n in &mut ks.notes {
            n.id = Uuid::new_v4();
        }
        ks.open_tabs.clear();
        let ids: Vec<_> = ks.notes.iter().map(|n| n.id).collect();
        ks.active_note_id = Some(ids[0]);
        sync_tabs(&mut ks);
        (ks, ids)
    }

    fn visit(ks: &mut KnowledgeSpace, id: Uuid) {
        open_page(ks, id);
        sync_tabs(ks);
    }

    #[test]
    fn opening_a_page_reuses_the_tab_unless_asked() {
        let (mut ks, id) = space(3);
        visit(&mut ks, id[1]);
        assert_eq!(ks.open_tabs, [id[1]]);
        ks.next_in_new_tab = true;
        visit(&mut ks, id[2]);
        assert_eq!(ks.open_tabs, [id[1], id[2]]);
        visit(&mut ks, id[1]);
        assert_eq!(ks.open_tabs, [id[1], id[2]]);
    }

    #[test]
    fn back_and_forward_retrace_the_path() {
        let (mut ks, id) = space(3);
        visit(&mut ks, id[1]);
        visit(&mut ks, id[2]);
        for (back, want) in [(true, 1), (true, 0), (false, 1)] {
            go(&mut ks, back);
            sync_tabs(&mut ks);
            assert_eq!(ks.active_note_id, Some(id[want]));
        }
        visit(&mut ks, id[0]);
        assert!(ks.nav_forward.is_empty());
    }

    #[test]
    fn closing_or_trashing_a_tab_leaves_a_live_page() {
        let (mut ks, id) = space(2);
        ks.next_in_new_tab = true;
        visit(&mut ks, id[1]);
        close_tab(&mut ks, 1);
        sync_tabs(&mut ks);
        assert_eq!(ks.open_tabs, [id[0]]);
        assert_eq!(ks.active_note_id, Some(id[0]));
        close_tab(&mut ks, 0);
        assert_eq!(ks.open_tabs, [id[0]]);
        ks.notes[0].trashed = true;
        ks.active_note_id = Some(id[1]);
        sync_tabs(&mut ks);
        assert_eq!(ks.open_tabs, [id[1]]);
    }
}
