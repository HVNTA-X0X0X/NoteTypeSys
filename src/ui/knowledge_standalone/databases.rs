//! Databases, on a page of their own or inside another.

use super::*;
use crate::engine::knowledge_standalone::Page;
use crate::ui::spoken::Tip as _;

pub(super) fn show_notion_database_fullpage(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    _dark: bool,
    width: f32,
) {
    if ks.active_base_id.is_none() {
        ks.active_base_id = ks.bases.first().map(|b| b.id);
    }
    let found = ks
        .active_base_id
        .and_then(|id| Some((id, ks.bases.iter().position(|b| b.id == id)?)));
    let Some((bid, bi)) = found else {
        ui.add_space(48.0);
        if super::super::empty::show(
            ui,
            IconKind::DatabaseGrid,
            crate::i18n::say("No databases yet"),
            "A database keeps things of one kind together: readings, projects, expenses. \
             The + next to Databases also makes one from the pages with a tag.",
            Some(crate::i18n::say("New database")),
        ) {
            ks.active_base_id = Some(new_database(ks, db::NewBase::Empty));
        }
        return;
    };

    let mut dirty = false;
    let mut open_row_peek: Option<usize> = None;
    let mut choice: Option<DbChoice> = None;

    let area = ScrollArea::vertical()
        .id_salt(("notion_db_full_scroll", bid))
        .auto_shrink([false, false]);
    super::super::floating::scroll(ui, area, |ui| {
        Frame::new()
            .fill(Color32::TRANSPARENT)
            .inner_margin(SCREEN_MARGIN)
            .show(ui, |ui| {
                ui.set_width((width - 48.0).max(320.0));
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut ks.bases[bi].name)
                                .font(FontId::new(SCREEN_TITLE, display_family()))
                                .frame(egui::Frame::NONE)
                                .desired_width(520.0),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let more = bare_button(ui, "⋯").tip("Database options");
                        egui::Popup::menu(&more).show(|ui| {
                            ui.set_min_width(180.0);
                            if ui.button(crate::i18n::say("Duplicate database")).clicked() {
                                choice = Some(DbChoice::Duplicate);
                            }
                            if ui
                                .button(crate::i18n::say("Export as CSV\u{2026}"))
                                .clicked()
                            {
                                choice = Some(DbChoice::Export);
                            }
                            ui.separator();
                            let label = RichText::new(crate::i18n::say("Delete database"))
                                .color(status_danger());
                            let delete = ui.button(label);
                            let delete = if ks.bases[bi].pages.is_some() {
                                delete.tip("The pages stay where they are")
                            } else {
                                delete
                            };
                            if delete.clicked() {
                                choice = Some(DbChoice::Delete);
                            }
                        });
                    });
                });
                let tags = if ks.bases[bi].pages.is_some() {
                    tags_in_use(ks)
                } else {
                    Vec::new()
                };
                dirty |= db::source_line(ui, &mut ks.bases[bi], &ks.notes, &tags);
                ui.add_space(12.0);
                let (before, rest) = ks.bases.split_at_mut(bi);
                let Some((base, after)) = rest.split_first_mut() else {
                    return;
                };
                let (d_dirty, row_open) = show_notion_database_widget(
                    ui,
                    base,
                    &DbReader::new(before, after, today),
                    &mut ks.db_filter,
                    &ks.notes,
                    &ks.events,
                    super::super::calendar::weekday_first_of(ks.calendar_sunday_first),
                    today,
                    false,
                );
                if d_dirty {
                    dirty = true;
                }
                if row_open.is_some() {
                    open_row_peek = row_open;
                }
            });
    });

    if open_row_peek.is_some() {
        // A row that was added this moment gets its page first.
        ks.sync_rows();
    }
    if let Some(ridx) = open_row_peek
        && let Some(row_pid) = ks.open_or_create_row_page(bid, ridx)
    {
        ks.side_peek_note_id = Some(row_pid);
    }
    match choice {
        Some(DbChoice::Delete) => ks.delete_database(bid),
        Some(DbChoice::Duplicate) => {
            let mut copy = ks.bases[bi].clone();
            copy.id = Uuid::new_v4();
            copy.name = crate::i18n::fill("{} copy", &[&copy.name]);
            if copy.pages.is_none() {
                // The copy's rows are rows of their own.
                for row in &mut copy.rows {
                    row.retain(|k, _| !k.starts_with('_'));
                }
                copy.seen.clear();
            }
            ks.active_base_id = Some(copy.id);
            ks.bases.insert(bi + 1, copy);
            dirty = true;
        }
        Some(DbChoice::Export) => {
            let name = crate::engine::knowledge_inline::safe_name(&ks.bases[bi].name);
            let csv = crate::engine::knowledge_vault::database_csv(&ks.bases[bi]);
            let dialog = rfd::FileDialog::new().add_filter("CSV", &["csv"]);
            if let Some(path) = dialog.set_file_name(format!("{name}.csv")).save_file() {
                let msg = match std::fs::write(&path, csv) {
                    Ok(()) => crate::i18n::say("Database exported").to_owned(),
                    Err(e) => crate::i18n::fill("Could not write the file: {e}", &[&e]),
                };
                ui.data_mut(|d| d.insert_temp(notice_id(), msg));
            }
        }
        None => {}
    }
    if dirty {
        ks.dirty = true;
    }
}

#[derive(Clone, Copy)]
pub(super) enum DbChoice {
    Duplicate,
    Export,
    Delete,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_notion_database_widget(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    reader: &DbReader,
    filter: &mut String,
    notes: &[Page],
    events: &[KnowledgeEvent],
    week_from: chrono::Weekday,
    today: NaiveDate,
    compact: bool,
) -> (bool, Option<usize>) {
    let mut dirty = false;
    base.prepare();
    dirty |= db::view_bar(ui, base, filter, today, compact);
    base.view = base.views[base.active_view_index()].mode;
    dirty |= db::show_panel(ui, base, reader, compact);

    // Collapsible Offidia-style Database Automations Panel
    if db::panel(ui, base.id, compact) == db::Panel::Automations {
        ui.add_space(6.0);
        nsm::card(ui, None, None, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::i18n::say("⚡ Database Automations"))
                        .size(13.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if nsm::button(
                        ui,
                        ("ndb_add_auto", base.id),
                        Some(IconKind::Plus),
                        crate::i18n::say("+ Stamp Due on Done"),
                        ButtonVariant::Secondary,
                        24.0,
                    )
                    .clicked()
                    {
                        base.automations.push(DbAutomation {
                            id: Uuid::new_v4(),
                            name: crate::i18n::say("When Status → Done, stamp Today on Due").into(),
                            enabled: true,
                            trigger: DbAutoTrigger::StatusChangedTo(
                                crate::i18n::say("Done").into(),
                            ),
                            action: DbAutoAction::SetToday { col: "Due".into() },
                        });
                        dirty = true;
                    }
                    if nsm::button(
                        ui,
                        ("ndb_add_auto2", base.id),
                        Some(IconKind::Plus),
                        crate::i18n::say("+ High Priority on Add"),
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .clicked()
                    {
                        base.automations.push(DbAutomation {
                            id: Uuid::new_v4(),
                            name: crate::i18n::say("When Row Added, set Priority = High").into(),
                            enabled: true,
                            trigger: DbAutoTrigger::RowAdded,
                            action: DbAutoAction::SetValue {
                                col: crate::i18n::say("Priority").into(),
                                value: crate::i18n::say("High").into(),
                            },
                        });
                        dirty = true;
                    }
                });
            });
            ui.add_space(6.0);
            let mut rm_auto = None;
            for (ai, rule) in base.automations.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if nsm::checkbox(ui, ("ndb_auto_en", rule.id), &mut rule.enabled, &rule.name)
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if bare_button(ui, "×").clicked() {
                            rm_auto = Some(ai);
                        }
                    });
                });
            }
            if let Some(ai) = rm_auto {
                base.automations.remove(ai);
                dirty = true;
            }
        });
    }
    ui.add_space(10.0);

    let visible_indices = reader.visible_rows(base, &base.views[base.active_view_index()], filter);

    let scene = views::Scene {
        reader,
        rows: &visible_indices,
        notes,
        events,
        today,
        week_from,
        compact,
    };
    let hidden = !base.rows.is_empty();
    // A calendar shows its days, a table its first line and a form its fields without any rows.
    let blank = visible_indices.is_empty()
        && match base.view {
            BaseViewMode::Table | BaseViewMode::Board | BaseViewMode::Timeline => hidden,
            BaseViewMode::Calendar | BaseViewMode::Form => false,
            _ => true,
        };
    let out = match base.view {
        _ if blank => {
            let filtered = !base.views[base.active_view_index()].filters.is_empty();
            let (title, text, button) = match (hidden, filtered) {
                (false, _) => (
                    crate::i18n::say("Nothing in here yet"),
                    crate::i18n::say("Every row is a page of its own."),
                    Some(crate::i18n::say("New row")),
                ),
                (true, true) => (
                    crate::i18n::say("No row fits the filters"),
                    "",
                    Some(crate::i18n::say("Remove the filters")),
                ),
                (true, false) => (
                    crate::i18n::say("No row fits the search"),
                    crate::i18n::say("Try fewer or other words."),
                    None,
                ),
            };
            let icon = if hidden {
                IconKind::Filter
            } else {
                IconKind::DatabaseGrid
            };
            let mut out = db::Outcome::default();
            if super::super::empty::show(ui, icon, title, text, button) {
                if hidden {
                    let at = base.active_view_index();
                    base.views[at].filters.clear();
                } else {
                    db::add_row(base, today, None);
                }
                out.dirty = true;
            }
            out
        }
        BaseViewMode::Table => db::table(ui, base, reader, &visible_indices, today, compact),
        BaseViewMode::Board => db::board(ui, base, reader, &visible_indices, today, compact),
        BaseViewMode::Calendar => views::calendar(ui, base, &scene),
        BaseViewMode::Timeline => views::timeline(ui, base, &scene),
        BaseViewMode::Gallery => views::gallery(ui, base, &scene),
        BaseViewMode::List => views::list(ui, base, &scene),
        BaseViewMode::Chart => views::chart(ui, base, &scene),
        BaseViewMode::Form => views::form(ui, base, &scene),
        BaseViewMode::Feed => views::feed(ui, base, &scene),
    };
    dirty |= out.dirty;
    let open_row_idx = out.open_row;

    if dirty {
        base.stamp_changes();
    }
    (dirty, open_row_idx)
}

// =================================================================================================
// 8. NOTION CALENDAR (Events + Database Due Dates + `.ics` Import/Export)
// =================================================================================================

#[inline]
pub(in crate::ui) fn cal_hairline(dark: bool) -> Color32 {
    if dark {
        Color32::from_white_alpha(16)
    } else {
        Color32::from_black_alpha(18)
    }
}

// =================================================================================================
// 9. GRAPH
// =================================================================================================

#[derive(Clone)]
pub(super) struct GraphSimState {
    pub(super) pos: rustc_hash::FxHashMap<u64, Vec2>,
    pub(super) vel: rustc_hash::FxHashMap<u64, Vec2>,
    pub(super) pan: Vec2,
    pub(super) zoom: f32,
    pub(super) dragging_node: Option<u64>,
    pub(super) drag_moved: bool,
    pub(super) search: String,
    pub(super) local_only: bool,
    pub(super) show_orphans: bool,
    pub(super) show_tags: bool,
    pub(super) show_arrows: bool,
    pub(super) show_labels: bool,
    pub(super) controls_open: bool,
    pub(super) repel: f32,
    pub(super) link_dist: f32,
    pub(super) settled: bool,
    pub(super) fit_pending: bool,
}

impl Default for GraphSimState {
    fn default() -> Self {
        Self {
            pos: rustc_hash::FxHashMap::default(),
            vel: rustc_hash::FxHashMap::default(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            dragging_node: None,
            drag_moved: false,
            search: String::new(),
            local_only: false,
            show_orphans: true,
            show_tags: true,
            show_arrows: false,
            show_labels: true,
            controls_open: false,
            repel: 9500.0,
            link_dist: 118.0,
            settled: false,
            fit_pending: true,
        }
    }
}

#[inline]
pub(super) fn tag_node_key(tag: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in tag.as_bytes() {
        h ^= u64::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h | (1u64 << 63)
}

#[inline]
pub(super) fn note_node_key(id: Uuid) -> u64 {
    let raw = id.as_u128();
    ((raw as u64) ^ ((raw >> 64) as u64)) & !(1u64 << 63)
}
