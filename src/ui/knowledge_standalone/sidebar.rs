//! The sidebar of Knowledge: its rows, the pages as a tree, and dragging them.

use super::*;
use crate::ui::gestures::{self, Do};
use crate::ui::spoken::Tip as _;

pub(super) fn sidebar_row(
    ui: &mut Ui,
    width: f32,
    icon_glyph: Option<&str>,
    icon_kind: Option<IconKind>,
    label: &str,
    active: bool,
    indent: f32,
    badge: Option<&str>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov = super::super::motion::hover_fade(
            ctx,
            resp.id.with("sbr_hov"),
            resp.hovered() && !active,
        );
        let sc = super::super::motion::press_scale(
            ctx,
            resp.id.with("sbr_prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        let p = ui.painter();

        nsm::paint_row(p, body, active, hov);

        let fg = if active {
            text_primary()
        } else {
            text_secondary().lerp_to_gamma(text_primary(), hov.max(0.35))
        };
        let row = crate::ui::dir::row(body);
        let mut x = body.left() + 13.0 + indent;
        if let Some(ik) = icon_kind {
            super::super::icons::paint_icon(
                p,
                row.rect(Rect::from_center_size(
                    pos2(x + 7.0, body.center().y),
                    vec2(15.0, 15.0),
                )),
                ik,
                if active { accent_ink() } else { fg },
            );
            x += 27.0;
        } else if let Some(g) = icon_glyph {
            row.text(
                p,
                pos2(x + 7.0, body.center().y),
                Align2::CENTER_CENTER,
                g,
                FontId::proportional(13.0),
                if active { accent_ink() } else { fg },
            );
            x += 27.0;
        }
        let right_reserve = if badge.is_some() { 38.0 } else { 10.0 };
        let text_rect = Rect::from_min_max(
            pos2(x, body.top()),
            pos2((body.right() - right_reserve).max(x + 12.0), body.bottom()),
        );
        let font = FontId::new(
            13.0,
            if active {
                semibold_family()
            } else {
                FontFamily::Proportional
            },
        );
        one_line(p, row.rect(text_rect), label, font, fg);
        if let Some(b) = badge {
            row.text(
                p,
                pos2(body.right() - 10.0, body.center().y),
                Align2::RIGHT_CENTER,
                b,
                FontId::new(10.5, mono_family()),
                text_muted(),
            );
        }
    }
    resp
}

/// A page on its way to another place in the tree.
#[derive(Clone, Copy)]
struct PageDrag(Uuid);

/// What the rows of the page tree ask for.
#[derive(Default)]
pub(super) struct TreeWish {
    act: Option<(Uuid, Do)>,
    /// A page and the one it shall lie in.
    put: Option<(Uuid, Option<Uuid>)>,
    name: Option<(Uuid, String)>,
}

fn renaming_id() -> Id {
    Id::unique("ks_tree_rename")
}

/// Whether `page` can lie in `parent` without lying in itself.
fn can_hold(ks: &KnowledgeSpace, parent: Uuid, page: Uuid) -> bool {
    let mut at = Some(parent);
    for _ in 0..64 {
        match at {
            Some(id) if id == page => return false,
            Some(id) => {
                let found = ks.notes.iter().find(|n| n.id == id);
                at = found.and_then(|n| n.parent_id);
            }
            None => return true,
        }
    }
    false
}

impl TreeWish {
    fn carry_out(self, ctx: &egui::Context, ks: &mut KnowledgeSpace, open: &mut Option<Uuid>) {
        if let Some((id, name)) = self.name
            && let Some(n) = ks.notes.iter_mut().find(|n| n.id == id)
            && n.title != name
        {
            n.title = name;
            n.updated_at = Utc::now();
            ks.dirty = true;
        }
        if let Some((id, parent)) = self.put
            && parent.is_none_or(|p| can_hold(ks, p, id))
            && let Some(n) = ks.notes.iter_mut().find(|n| n.id == id)
            && n.parent_id != parent
        {
            n.parent_id = parent;
            n.updated_at = Utc::now();
            ks.dirty = true;
        }
        match self.act {
            Some((id, Do::Open)) => *open = Some(id),
            Some((id, Do::Look)) => {
                ks.peek_mode = PeekMode::Center;
                ks.side_peek_note_id = Some(id);
            }
            Some((id, Do::Rename)) => {
                let title = ks.notes.iter().find(|n| n.id == id);
                let title = title.map(|n| n.title.clone()).unwrap_or_default();
                ctx.data_mut(|d| d.insert_temp(renaming_id(), (id, title)));
            }
            Some((id, Do::Duplicate)) => *open = duplicate_page(ks, id),
            Some((id, Do::Trash)) => ks.trash_page(id),
            None => {}
        }
    }
}

/// A copy of a page beside it.
pub(super) fn duplicate_page(ks: &mut KnowledgeSpace, id: Uuid) -> Option<Uuid> {
    let mut copy = ks.notes.iter().find(|n| n.id == id)?.clone();
    copy.id = Uuid::new_v4();
    copy.title = crate::i18n::fill("{} (Copy)", &[&copy.title]);
    for b in &mut copy.blocks {
        b.id = Uuid::new_v4();
    }
    copy.updated_at = Utc::now();
    let id = copy.id;
    ks.notes.push(copy);
    ks.dirty = true;
    Some(id)
}

/// Where a click in the sidebar leads outside Knowledge.
pub(super) enum KnowledgeNav {
    Library,
    Footer(SidebarAction),
}

/// A small secondary button with the app's 8 px corners.
pub(in crate::ui) fn soft_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 26.0)),
    )
}

/// A frameless glyph button, used for removing one item.
pub(in crate::ui) fn bare_button(ui: &mut Ui, glyph: &str) -> egui::Response {
    let glyph = RichText::new(glyph).size(13.0).color(text_muted());
    ui.add(
        egui::Button::new(glyph)
            .frame(false)
            .min_size(vec2(24.0, 24.0)),
    )
}

/// Caption of a sidebar group, with an optional add button. Returns `true` when it was clicked.
pub(super) fn sidebar_caption(
    ui: &mut Ui,
    label: &str,
    add: Option<&str>,
) -> Option<egui::Response> {
    ui.add_space(4.0);
    let size = vec2(ui.available_width(), 26.0);
    let row = ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        // In line with the icons below.
        ui.add_space(4.0);
        ui.label(
            RichText::new(label)
                .size(12.0)
                .family(semibold_family())
                .color(text_muted()),
        );
        let tip = add?;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = nsm::button(
                ui,
                ("ks_add", label),
                Some(IconKind::Plus),
                "",
                ButtonVariant::Ghost,
                24.0,
            );
            Some(button.tip(tip))
        })
        .inner
    });
    row.inner
}

pub(super) fn show_notion_sidebar(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    w: f32,
    footer: library_view::SidebarFooter,
) -> Option<KnowledgeNav> {
    let mut nav = None;
    ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
    if library_view::sidebar_header(ui) {
        ks.sidebar_open = false;
    }
    ui.add_space(12.0);
    if nsm::search_trigger(
        ui,
        "notion_qf_trigger",
        "Find a page…",
        &crate::model::keybindings::search_hint(),
    )
    .clicked()
    {
        ks.quick_find_open = true;
    }
    ui.add_space(12.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    use crate::i18n::{Key as Text, t};
    if nsm::nav_item(
        ui,
        "ks_docs",
        IconKind::Folder,
        t(Text::Documents),
        false,
        None,
    )
    .clicked()
    {
        nav = Some(KnowledgeNav::Library);
    }
    ui.add_space(4.0);
    if nsm::nav_item_with(
        ui,
        "ks_self",
        (IconKind::Connector, t(Text::Knowledge)),
        (true, false),
        None,
    )
    .clicked()
    {
        ks.active_section = KnowledgeSection::Today;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    library_view::sidebar_rule(ui);

    let footer_h = footer.height();
    let scroll_h = (ui.available_height() - footer_h).max(100.0);

    let mut open_page_id: Option<Uuid> = None;
    let mut create_child_of: Option<Uuid> = None;
    let mut create_root_page = false;
    let mut open_db_id: Option<Uuid> = None;
    let mut wish = TreeWish::default();
    let mut create_new_db = None;
    let mut jump_section: Option<KnowledgeSection> = None;

    ScrollArea::vertical()
        .id_salt("notion_sidebar_tree_scroll")
        .max_height(scroll_h)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let on = |s: KnowledgeSection| !ks.trash_open && ks.active_section == s;
            let events = (!ks.events.is_empty()).then(|| ks.events.len().to_string());
            for (section, icon, label, badge) in [
                (
                    KnowledgeSection::Today,
                    IconKind::Home,
                    crate::i18n::say("Home"),
                    None,
                ),
                (
                    KnowledgeSection::Calendar,
                    IconKind::Calendar,
                    crate::i18n::say("Calendar"),
                    events,
                ),
                (
                    KnowledgeSection::Journal,
                    IconKind::StickyNote,
                    crate::i18n::say("Journal"),
                    None,
                ),
            ] {
                let active = on(section)
                    || (section == KnowledgeSection::Today && on(KnowledgeSection::Tasks));
                if sidebar_row(
                    ui,
                    w,
                    None,
                    Some(icon),
                    label,
                    active,
                    0.0,
                    badge.as_deref(),
                )
                .clicked()
                {
                    jump_section = Some(section);
                }
            }
            if ks.cards_due > 0 {
                let n = ks.cards_due.to_string();
                let icon = Some(IconKind::Flashcards);
                if sidebar_row(
                    ui,
                    w,
                    None,
                    icon,
                    crate::i18n::say("Review"),
                    false,
                    0.0,
                    Some(&n),
                )
                .clicked()
                {
                    ks.wants = Some(crate::engine::knowledge_standalone::Wants::Review);
                }
            }

            // FAVORITES
            let favs: Vec<(Uuid, String, String)> = ks
                .notes
                .iter()
                .filter(|n| !n.trashed && n.pinned)
                .map(|n| (n.id, n.icon.clone(), n.title.clone()))
                .collect();
            if !favs.is_empty() {
                sidebar_caption(ui, crate::i18n::say("Favorites"), None);
                for (fid, ficon, ftitle) in favs {
                    let lbl = if ftitle.trim().is_empty() {
                        crate::i18n::say("Untitled")
                    } else {
                        ftitle.as_str()
                    };
                    let g = if ficon.is_empty() {
                        "◇"
                    } else {
                        ficon.as_str()
                    };
                    if sidebar_row(ui, w, Some(g), None, lbl, false, 0.0, None).clicked() {
                        open_page_id = Some(fid);
                    }
                }
            }

            // PRIVATE PAGE TREE
            let caption = ui.cursor().top();
            if sidebar_caption(
                ui,
                crate::i18n::say("Pages"),
                Some(crate::i18n::say("Add a page")),
            )
            .is_some_and(|b| b.clicked())
            {
                create_root_page = true;
            }
            let caption =
                Rect::from_x_y_ranges(ui.max_rect().x_range(), caption..=ui.cursor().top());
            let mut node_map: rustc_hash::FxHashMap<Uuid, (&str, &str)> =
                rustc_hash::FxHashMap::with_capacity_and_hasher(ks.notes.len(), Default::default());
            let mut children_map: rustc_hash::FxHashMap<Option<Uuid>, Vec<Uuid>> =
                rustc_hash::FxHashMap::default();
            for n in ks.notes.iter().filter(|n| !n.trashed) {
                node_map.insert(n.id, (n.icon.as_str(), n.title.as_str()));
            }
            for n in ks
                .notes
                .iter()
                .filter(|n| !n.trashed && n.journal_day().is_none())
            {
                let key = n.parent_id.filter(|p| node_map.contains_key(p));
                children_map.entry(key).or_default().push(n.id);
            }
            let roots = children_map.get(&None).map(Vec::as_slice).unwrap_or(&[]);

            // A page dropped on the heading lies in no other page any more.
            if let Some(held) = egui::DragAndDrop::payload::<PageDrag>(ui.ctx())
                && ui.rect_contains_pointer(caption)
            {
                ui.painter()
                    .rect_filled(caption, 8.0, accent_color().gamma_multiply(0.16));
                if ui.input(|i| i.pointer.any_released()) {
                    wish.put = Some((held.0, None));
                }
            }
            let mut visited = HashSet::new();
            for &rid in roots {
                render_sidebar_tree_node(
                    ui,
                    &node_map,
                    &children_map,
                    rid,
                    0,
                    w,
                    !ks.trash_open && ks.active_section == KnowledgeSection::Notes,
                    ks.active_note_id,
                    &mut visited,
                    &mut open_page_id,
                    &mut create_child_of,
                    &mut wish,
                );
            }
            // DATABASES
            if let Some(b) = sidebar_caption(
                ui,
                crate::i18n::say("Databases"),
                Some(crate::i18n::say("New database")),
            ) {
                create_new_db = new_database_menu(ks, &b);
            }
            for db in &ks.bases {
                let active = !ks.trash_open
                    && ks.active_section == KnowledgeSection::Bases
                    && ks.active_base_id == Some(db.id);
                let count = format!("{}", db.rows.len());
                if sidebar_row(
                    ui,
                    w,
                    None,
                    Some(IconKind::DatabaseGrid),
                    &db.name,
                    active,
                    0.0,
                    Some(&count),
                )
                .clicked()
                {
                    open_db_id = Some(db.id);
                }
            }

            sidebar_caption(ui, crate::i18n::say("Views"), None);
            for (sec, icon, label) in [
                (
                    KnowledgeSection::Tiles,
                    IconKind::Grid,
                    crate::i18n::say("Boards"),
                ),
                (
                    KnowledgeSection::Canvas,
                    IconKind::InfiniteCanvas,
                    crate::i18n::say("Canvas"),
                ),
                (KnowledgeSection::Graph, IconKind::Connector, "Graph"),
            ] {
                if sidebar_row(ui, w, None, Some(icon), label, on(sec), 0.0, None).clicked() {
                    jump_section = Some(sec);
                }
            }

            ui.add_space(4.0);
            let import = sidebar_row(
                ui,
                w,
                None,
                Some(IconKind::Import),
                crate::i18n::say("Import"),
                false,
                0.0,
                None,
            )
            .tip("Notion export, Obsidian vault, documents, e-mails or tables");
            egui::Popup::menu(&import).show(|ui| {
                for (label, folder, types) in [
                    (
                        crate::i18n::say("Folder of notes or documents…"),
                        true,
                        &[][..],
                    ),
                    (
                        crate::i18n::say("Notion export (.zip)…"),
                        false,
                        &["zip"][..],
                    ),
                    (
                        crate::i18n::say("Word, PowerPoint, Excel, PDF, EPUB or e-mail…"),
                        false,
                        crate::engine::to_markdown::TYPES,
                    ),
                    (
                        crate::i18n::say("Markdown, CSV or canvas file…"),
                        false,
                        &["md", "markdown", "csv", "canvas"][..],
                    ),
                ] {
                    if ui.button(label).clicked() {
                        ui.close();
                        let ask = rfd::FileDialog::new();
                        let picked = if folder {
                            ask.pick_folder()
                        } else {
                            ask.add_filter(crate::i18n::say("Notes"), types).pick_file()
                        };
                        if let Some(path) = picked {
                            begin_import(ui.ctx(), ks, path);
                        }
                    }
                }
            });
            if let Some(ref msg) = ks.import_status.clone() {
                ui.horizontal(|ui| {
                    ui.set_min_height(40.0);
                    ui.add(
                        egui::Label::new(RichText::new(msg).size(10.5).color(accent_ink()))
                            .truncate(),
                    );
                    if bare_button(ui, "×").clicked() {
                        ks.import_status = None;
                    }
                });
            }
            if sidebar_row(
                ui,
                w,
                None,
                Some(IconKind::Sparkles),
                crate::i18n::say("Templates"),
                ks.templates_open,
                0.0,
                None,
            )
            .clicked()
            {
                ks.templates_open = true;
            }
            let trashed_cnt = ks.notes.iter().filter(|n| n.trashed).count();
            let trash_badge = if trashed_cnt > 0 {
                Some(format!("{trashed_cnt}"))
            } else {
                None
            };
            if sidebar_row(
                ui,
                w,
                None,
                Some(IconKind::Trash),
                crate::i18n::say("Trash"),
                ks.trash_open,
                0.0,
                trash_badge.as_deref(),
            )
            .clicked()
            {
                ks.trash_open = !ks.trash_open;
            }
        });

    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        if let Some(a) = footer.show(ui) {
            nav = Some(KnowledgeNav::Footer(a));
        }
    });

    wish.carry_out(ui.ctx(), ks, &mut open_page_id);
    if let Some(pid) = open_page_id {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
        ks.record_recent_note(pid);
    }
    if let Some(parent_id) = create_child_of {
        let id = create_notion_page(ks, Some(parent_id));
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    if create_root_page {
        let id = create_notion_page(ks, None);
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    if let Some(did) = open_db_id {
        ks.active_base_id = Some(did);
        ks.active_section = KnowledgeSection::Bases;
        ks.trash_open = false;
    }
    if let Some(kind) = create_new_db {
        ks.active_base_id = Some(new_database(ks, kind));
        ks.active_section = KnowledgeSection::Bases;
        ks.trash_open = false;
        ks.dirty = true;
    }
    if let Some(sec) = jump_section {
        ks.active_section = sec;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    nav
}

/// Every tag in use with the number of its pages, most used first.
pub(super) fn tags_in_use(ks: &KnowledgeSpace) -> Vec<(String, usize)> {
    let ix = panes::link_index(&ks.notes);
    let mut all: Vec<_> = ix.tags.iter().map(|(t, v)| (t.clone(), v.len())).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}

pub(super) fn new_database_menu(
    ks: &KnowledgeSpace,
    button: &egui::Response,
) -> Option<db::NewBase> {
    if !button.clicked()
        && !egui::Popup::is_id_open(&button.ctx, egui::Popup::default_response_id(button))
    {
        return None;
    }
    let page = ks.active_note_id.filter(|id| {
        let mut live = ks.notes.iter().filter(|n| !n.trashed);
        live.any(|n| n.parent_id == Some(*id))
    });
    let page = page.and_then(|id| {
        let n = ks.notes.iter().find(|n| n.id == id)?;
        Some((id, n.title.clone()))
    });
    db::new_menu(button, &tags_in_use(ks), page)
}

pub(super) fn new_database(ks: &mut KnowledgeSpace, kind: db::NewBase) -> Uuid {
    let base = match kind {
        db::NewBase::Of(source) => return ks.database_of(source),
        db::NewBase::Empty => {
            let mut names = (1..).map(|n| match n {
                1 => crate::i18n::say("New database").to_owned(),
                n => crate::i18n::fill("New database {n}", &[&n]),
            });
            let free = names.find(|n| ks.bases.iter().all(|b| b.name != *n));
            KnowledgeBase::empty(&free.unwrap_or_default())
        }
    };
    let id = base.id;
    ks.bases.push(base);
    ks.dirty = true;
    id
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_sidebar_tree_node(
    ui: &mut Ui,
    node_map: &rustc_hash::FxHashMap<Uuid, (&str, &str)>,
    children_map: &rustc_hash::FxHashMap<Option<Uuid>, Vec<Uuid>>,
    id: Uuid,
    depth: usize,
    width: f32,
    in_notes_view: bool,
    active_note_id: Option<Uuid>,
    visited: &mut HashSet<Uuid>,
    open_page_id: &mut Option<Uuid>,
    create_child_of: &mut Option<Uuid>,
    wish: &mut TreeWish,
) {
    if depth >= 32 || !visited.insert(id) {
        return;
    }
    let Some(&(icon, title)) = node_map.get(&id) else {
        return;
    };
    let children = children_map
        .get(&Some(id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let has_children = !children.is_empty();
    let exp_id = Id::unique(("notion_tree_exp", id));
    let mut expanded = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(exp_id))
        .unwrap_or(true);

    let indent = (depth as f32) * 16.0;
    let active = in_notes_view && active_note_id == Some(id);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click_and_drag());
    if let Some((of, mut name)) = ui.data(|d| d.get_temp::<(Uuid, String)>(renaming_id()))
        && of == id
    {
        let at = rect
            .with_min_x(rect.left() + indent + 34.0)
            .shrink2(vec2(4.0, 2.0));
        let at = crate::ui::dir::row(rect).rect(at);
        let field = Id::unique(("ks_tree_name", id));
        let fresh = !ui.memory(|m| m.has_focus(field)) && ui.ctx().read_response(field).is_none();
        let r = ui.put(at, egui::TextEdit::singleline(&mut name).id(field));
        if fresh {
            r.request_focus();
        }
        if r.lost_focus() {
            ui.data_mut(|d| d.remove_temp::<(Uuid, String)>(renaming_id()));
            if !ui.input(|i| i.key_pressed(Key::Escape)) {
                wish.name = Some((id, name.trim().to_owned()));
            }
        } else {
            ui.data_mut(|d| d.insert_temp(renaming_id(), (id, name)));
        }
        return;
    }
    let row_hovered = resp.hovered()
        || ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.contains(p));

    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        if row_hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov =
            super::super::motion::hover_fade(ctx, resp.id.with("tr_hov"), row_hovered && !active);
        let sc = super::super::motion::press_scale(
            ctx,
            resp.id.with("tr_prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        nsm::paint_row(ui.painter(), body, active, hov);

        let x0 = rect.left() - 2.0 + indent;
        let tri_rect = Rect::from_center_size(pos2(x0 + 7.0, rect.center().y), vec2(16.0, 18.0));
        let row = crate::ui::dir::row(rect);
        let tri_rect = row.rect(tri_rect);
        if has_children {
            let tri_resp = ui.interact(tri_rect, Id::unique(("nt_tri", id)), Sense::click());
            ui.painter().text(
                tri_rect.center(),
                Align2::CENTER_CENTER,
                match (expanded, crate::i18n::is_rtl()) {
                    (true, _) => "▾",
                    (_, true) => "◂",
                    _ => "▸",
                },
                FontId::proportional(10.5),
                text_muted(),
            );
            if tri_resp.clicked() {
                expanded = !expanded;
                ui.ctx().data_mut(|d| d.insert_temp(exp_id, expanded));
            }
        }

        let fg = if active {
            text_primary()
        } else {
            text_secondary()
        };
        let g = if icon.is_empty() { "◇" } else { icon };
        ui.painter().text(
            row.pos(pos2(x0 + 22.0, rect.center().y)),
            Align2::CENTER_CENTER,
            g,
            FontId::proportional(12.5),
            if active { accent_ink() } else { fg },
        );

        let plus_reserve = if row_hovered { 26.0 } else { 6.0 };
        let tx = x0 + 42.0;
        let text_rect = Rect::from_min_max(
            pos2(tx, rect.top()),
            pos2((rect.right() - plus_reserve).max(tx + 12.0), rect.bottom()),
        );
        let lbl = if title.trim().is_empty() {
            crate::i18n::say("Untitled")
        } else {
            title
        };
        one_line(
            ui.painter(),
            row.rect(text_rect),
            lbl,
            FontId::new(
                13.0,
                if active {
                    semibold_family()
                } else {
                    FontFamily::Proportional
                },
            ),
            fg,
        );

        if row_hovered {
            let plus_r = Rect::from_center_size(
                pos2(rect.right() - 14.0, rect.center().y),
                vec2(20.0, 20.0),
            );
            let plus_r = row.rect(plus_r);
            let plus_resp = ui.interact(plus_r, Id::unique(("nt_add_sub", id)), Sense::click());
            if plus_resp.hovered() {
                ui.painter()
                    .rect_filled(plus_r, CornerRadius::same(4), fill_control());
            }
            ui.painter().text(
                plus_r.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(13.0),
                text_secondary(),
            );
            if plus_resp.tip("Add a page inside").clicked() {
                *create_child_of = Some(id);
                ui.ctx().data_mut(|d| d.insert_temp(exp_id, true));
                return;
            }
        }
    }

    if resp.clicked() {
        *open_page_id = Some(id);
    }
    const CAN: &[Do] = &[Do::Open, Do::Look, Do::Rename, Do::Duplicate, Do::Trash];
    if let Some(what) = gestures::keys(&resp, CAN) {
        wish.act = Some((id, what));
    }
    crate::ui::widgets::clean_context_menu(&resp, "ks_tree_menu", |ui| {
        if let Some(what) = gestures::rows(ui, CAN) {
            wish.act = Some((id, what));
            ui.close();
        }
    });
    resp.dnd_set_drag_payload(PageDrag(id));
    if resp.dragged()
        && let Some(at) = ui.ctx().pointer_latest_pos()
    {
        // The name travels with the pointer.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("ks_tree_drag"));
        let name = if title.trim().is_empty() {
            crate::i18n::say("Untitled")
        } else {
            title
        };
        let p = ui.ctx().layer_painter(layer);
        let font = FontId::proportional(13.0);
        let text = p.layout_no_wrap(name.to_owned(), font, text_primary());
        let chip = Rect::from_min_size(at + vec2(12.0, 8.0), text.size() + vec2(20.0, 10.0));
        p.rect_filled(chip, 8.0, crate::ui::theme::bg_popover());
        p.galley(chip.min + vec2(10.0, 5.0), text, text_primary());
    }
    if resp
        .dnd_hover_payload::<PageDrag>()
        .is_some_and(|d| d.0 != id)
    {
        ui.painter()
            .rect_filled(rect, 8.0, accent_color().gamma_multiply(0.16));
    }
    if let Some(held) = resp.dnd_release_payload::<PageDrag>()
        && held.0 != id
    {
        wish.put = Some((held.0, Some(id)));
    }

    if has_children && expanded {
        for &cid in children {
            render_sidebar_tree_node(
                ui,
                node_map,
                children_map,
                cid,
                depth + 1,
                width,
                in_notes_view,
                active_note_id,
                visited,
                open_page_id,
                create_child_of,
                wish,
            );
        }
    }
}

/// What a running import hands back: the new pages on their own, and what to say about them.
pub(super) type ImportSlot = std::sync::Mutex<Option<Result<(KnowledgeSpace, Imported), String>>>;
pub(super) static IMPORTED: ImportSlot = std::sync::Mutex::new(None);

/// Reads notes from a folder or file on another thread, so a large vault does not hold up the app.
pub(super) fn begin_import(ctx: &egui::Context, ks: &mut KnowledgeSpace, path: std::path::PathBuf) {
    ks.import_status = Some(crate::i18n::say("Importing…").into());
    let ctx = ctx.clone();
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let mut fresh = KnowledgeSpace::empty();
        let done = crate::engine::knowledge_vault::import(&mut fresh, &path);
        if let Ok(mut slot) = IMPORTED.lock() {
            *slot = Some(done.map(|d| (fresh, d)));
        }
        ctx.request_repaint();
    });
}

/// Adds what an import has brought in. Returns the message to show.
pub(super) fn finish_import(ks: &mut KnowledgeSpace) -> Option<String> {
    let done = IMPORTED.lock().ok()?.take()?;
    ks.import_status = None;
    Some(match done {
        Ok((fresh, what)) => {
            let first = fresh.notes.first().map(|n| n.id);
            ks.absorb(fresh);
            crate::engine::knowledge_journal::adopt(ks);
            if let Some(id) = first {
                panes::open_page(ks, id);
            }
            what.summary()
        }
        Err(e) => crate::i18n::fill("Could not import: {e}", &[&e]),
    })
}

pub(super) fn create_notion_page(ks: &mut KnowledgeSpace, parent_id: Option<Uuid>) -> Uuid {
    let mut n = KnowledgeNote::default();
    n.title = crate::i18n::say("Untitled").to_owned();
    n.folder = crate::i18n::say("Workspace").to_owned();
    n.icon = "◇".to_owned();
    n.parent_id = parent_id;
    n.blocks = vec![NotionBlock::new(NotionBlockKind::Paragraph, "")];
    n.sync_body_from_blocks();
    let id = n.id;
    ks.notes.push(n.into());
    if let Some(pid) = parent_id
        && let Some(parent) = ks.notes.iter_mut().find(|x| x.id == pid)
    {
        parent.ensure_blocks();
        let mut link = NotionBlock::new(NotionBlockKind::PageLink, crate::i18n::say("Untitled"));
        link.target_id = Some(id);
        parent.blocks.push(link);
        parent.sync_body_from_blocks();
        parent.updated_at = Utc::now();
    }
    ks.record_recent_note(id);
    ks.dirty = true;
    id
}

// =================================================================================================
// 3. NOTION TOP HEADER BAR (42 px Breadcrumbs + Verified + Comments + History + Star + `···`)
// =================================================================================================

pub(super) fn page_verified(ui: &mut Ui) {
    ui.label(
        RichText::new(crate::i18n::say("Verified"))
            .size(11.5)
            .color(text_muted()),
    );
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    super::super::icons::paint_icon(ui.painter(), r, IconKind::Check, status_success());
}

/// "Comments", or "Comments 3" once there are some.
pub(super) fn counted(what: &str, n: usize) -> String {
    if n == 0 {
        what.to_owned()
    } else {
        format!("{what} {n}")
    }
}
