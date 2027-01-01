//! Extracted Apple macOS Finder UI (Miller Columns, Preview Inspector, Path Bar)
//! & Folder Management (Edit Name/Color, Move with Cycle Prevention, Off-Thread ZIP Export).

use crate::ui::spoken::Tip as _;
use std::sync::{Arc, Mutex, mpsc};

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};
use uuid::Uuid;

use super::library_pick::{self as pick, Item, Target};
use super::library_view::cards::{folder_menu, gpui_item_menu};
use crate::model::archive::notebook_archive_path;
use crate::model::document::{CoverStyle, DocumentKind};
use crate::model::library::{Folder, NotebookMeta};

use super::icons::{IconKind, paint_folder_art, paint_icon};
use super::library_view::friendly_date_on;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets;

type ZipExportRx = Arc<Mutex<mpsc::Receiver<String>>>;

fn zip_export_rx_id() -> egui::Id {
    egui::Id::unique("notesys_folder_zip_export_rx")
}

/// Poll off-thread recursive folder ZIP export and show completion notification without blocking UI.
pub(super) fn poll_background_zip_export(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(rx) = ctx.data(|d| d.get_temp::<ZipExportRx>(zip_export_rx_id())) else {
        return;
    };
    let status = rx.lock().map(|g| g.try_recv());
    match status {
        Ok(Ok(msg)) => {
            ctx.data_mut(|d| d.remove::<ZipExportRx>(zip_export_rx_id()));
            app.notify(msg);
        }
        Ok(Err(mpsc::TryRecvError::Empty)) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        Ok(Err(mpsc::TryRecvError::Disconnected)) | Err(_) => {
            ctx.data_mut(|d| d.remove::<ZipExportRx>(zip_export_rx_id()));
            app.notify("Folder ZIP export worker stopped unexpectedly");
        }
    }
}

// =================================================================================================
// Folder Management (Edit Name & Color, Move Out / Move Folder, Recursive ZIP Export)
// + Faithful Apple macOS Finder UI (Miller Columns, Live Preview Inspector, Path Bar)
// =================================================================================================

const EDIT_FOLDER_PALETTE: [[u8; 3]; 15] = [
    [56, 182, 230],
    [22, 125, 197],
    [52, 120, 246],
    [88, 86, 214],
    [175, 82, 222],
    [255, 45, 146],
    [235, 87, 87],
    [255, 149, 0],
    [255, 204, 0],
    [140, 198, 63],
    [52, 199, 89],
    [0, 199, 190],
    [142, 142, 147],
    [99, 99, 102],
    [28, 28, 30],
];

#[derive(Clone, Debug)]
struct EditFolderState {
    id: Uuid,
    name: String,
    color: [u8; 3],
}

#[derive(Clone, Copy, Debug)]
struct MoveFolderState {
    folder_id: Uuid,
    dest_parent: Option<Uuid>,
}

/// Whether a folder is being renamed or moved.
pub(super) fn sheet_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<EditFolderState>(edit_folder_modal_id())
            .is_some()
            || d.get_temp::<MoveFolderState>(move_folder_modal_id())
                .is_some()
    })
}

fn edit_folder_modal_id() -> egui::Id {
    egui::Id::unique("notesys_edit_folder_modal")
}

fn move_folder_modal_id() -> egui::Id {
    egui::Id::unique("notesys_move_folder_modal")
}

pub(super) fn open_edit_folder_modal(ctx: &egui::Context, folder: &Folder) {
    ctx.data_mut(|d| {
        d.insert_temp(
            edit_folder_modal_id(),
            EditFolderState {
                id: folder.id,
                name: folder.name.clone(),
                color: folder.color,
            },
        );
    });
}

pub(super) fn open_move_folder_modal(ctx: &egui::Context, folder: &Folder) {
    ctx.data_mut(|d| {
        d.insert_temp(
            move_folder_modal_id(),
            MoveFolderState {
                folder_id: folder.id,
                dest_parent: folder.parent_id,
            },
        );
    });
}

/// Returns `true` if `candidate` is `ancestor` itself or nested inside `ancestor` (prevents cycles).
fn is_folder_descendant(folders: &[Folder], ancestor: Uuid, candidate: Uuid) -> bool {
    let mut cur = Some(candidate);
    let mut depth = 0usize;
    while let Some(id) = cur {
        if id == ancestor {
            return true;
        }
        depth += 1;
        if depth > 64 {
            return true;
        }
        cur = folders
            .iter()
            .find(|f| f.id == id)
            .and_then(|f| f.parent_id);
    }
    false
}

/// Build a readable breadcrumb path (`School / Physik / 1. Kinematik`) for a folder.
pub(super) fn folder_display_path(folders: &[Folder], id: Uuid) -> String {
    let mut parts = Vec::new();
    let mut cur = Some(id);
    let mut guard = 0usize;
    while let Some(cid) = cur {
        if guard > 32 {
            break;
        }
        guard += 1;
        if let Some(f) = folders.iter().find(|x| x.id == cid) {
            parts.push(f.name.clone());
            cur = f.parent_id;
        } else {
            break;
        }
    }
    parts.reverse();
    parts.join(" / ")
}

/// Return the breadcrumb chain `[root_child, ..., cur_id]` from Documents root down to `cur_id`.
fn folder_chain(folders: &[Folder], cur_id: Option<Uuid>) -> Vec<Uuid> {
    let mut chain = Vec::new();
    let mut cur = cur_id;
    let mut guard = 0usize;
    while let Some(cid) = cur {
        if guard > 32 {
            break;
        }
        guard += 1;
        let Some(f) = folders.iter().find(|f| f.id == cid && !f.trashed) else {
            break;
        };
        chain.push(cid);
        cur = f.parent_id;
    }
    chain.reverse();
    chain
}

pub(super) fn show_edit_folder_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = ctx.data(|d| d.get_temp::<EditFolderState>(edit_folder_modal_id())) else {
        return;
    };
    let mut submit_enter = false;
    let out = super::widgets::sheet(
        ctx,
        "edit_folder_sheet",
        "Edit Folder",
        "Save",
        420.0,
        480.0,
        |ui| {
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(116.0, 96.0), Sense::hover());
                super::folder_3d_peek::paint_static_folder(ui.painter(), rect, st.color, 0.25);
                ui.add_space(8.0);
                let te = ui.add(
                    crate::ui::theme::line_edit(&mut st.name)
                        .hint_text(crate::i18n::say("Folder name"))
                        .desired_width(260.0)
                        .align(egui::Align2::CENTER_CENTER),
                );
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_enter = true;
                }
            });
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(14.0, 12.0);
                ui.add_space(24.0);
                for c in EDIT_FOLDER_PALETTE {
                    let (r, sw) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    ui.painter().circle_filled(
                        r.center(),
                        10.0,
                        super::folder_3d_peek::srgb_opaque(c),
                    );
                    if st.color == c {
                        ui.painter().circle_stroke(
                            r.center(),
                            13.0,
                            Stroke::new(2.0_f32, accent_color()),
                        );
                    }
                    if sw.clicked() {
                        st.color = c;
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(
                RichText::new(crate::i18n::say("Quick Presets"))
                    .size(11.5)
                    .color(text_muted()),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for &(label, col, _badge) in &crate::model::folder_presets::FOLDER_THEME_PRESETS {
                    let active = st.color == col;
                    if super::widgets::tool_chip(ui, label, active).clicked() {
                        st.color = col;
                    }
                }
            });
        },
    );

    if out.done || submit_enter {
        let trimmed = st.name.trim().to_owned();
        if let Some(f) = app.library.folders.iter_mut().find(|x| x.id == st.id) {
            if !trimmed.is_empty() {
                f.name = trimmed;
            }
            f.color = st.color;
            f.modified_at = chrono::Utc::now();
        }
        app.persist_library();
        ctx.data_mut(|d| d.remove::<EditFolderState>(edit_folder_modal_id()));
    } else if out.cancel {
        ctx.data_mut(|d| d.remove::<EditFolderState>(edit_folder_modal_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(edit_folder_modal_id(), st));
    }
}

pub(super) fn show_move_folder_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = ctx.data(|d| d.get_temp::<MoveFolderState>(move_folder_modal_id())) else {
        return;
    };
    let ws = app.library.active_workspace.clone();
    let mut destinations: Vec<(Uuid, String)> = app
        .library
        .folders
        .iter()
        .filter(|f| {
            f.workspace == ws
                && !f.trashed
                && !is_folder_descendant(&app.library.folders, st.folder_id, f.id)
        })
        .map(|f| (f.id, folder_display_path(&app.library.folders, f.id)))
        .collect();
    destinations.sort_by_cached_key(|a| a.1.to_lowercase());

    let out = super::widgets::sheet(
        ctx,
        "move_folder_sheet",
        "Move Folder To",
        "Move Here",
        360.0,
        420.0,
        |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.selectable_value(
                        &mut st.dest_parent,
                        None,
                        crate::i18n::say("Documents (Root)"),
                    );
                    for (fid, label) in &destinations {
                        ui.selectable_value(&mut st.dest_parent, Some(*fid), label);
                    }
                });
        },
    );

    if out.done {
        if let Some(f) = app
            .library
            .folders
            .iter_mut()
            .find(|x| x.id == st.folder_id)
        {
            f.parent_id = st.dest_parent;
            f.modified_at = chrono::Utc::now();
        }
        app.persist_library();
        ctx.data_mut(|d| d.remove::<MoveFolderState>(move_folder_modal_id()));
        app.notify("Folder moved");
    } else if out.cancel {
        ctx.data_mut(|d| d.remove::<MoveFolderState>(move_folder_modal_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(move_folder_modal_id(), st));
    }
}

fn sanitize_zip_segment(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    if cleaned.is_empty() {
        crate::i18n::say("Untitled").to_owned()
    } else {
        cleaned
    }
}

/// Recursively export a folder and all its nested subfolders & notebooks into a `.zip`
/// containing either native `.notesysnote` archives (`as_pdf = false`) or rendered `.pdf` files (`as_pdf = true`).
pub(super) fn export_folder_to_zip(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    root_folder_id: Uuid,
    as_pdf: bool,
) {
    use std::io::Write as _;

    if ctx
        .data(|d| d.get_temp::<ZipExportRx>(zip_export_rx_id()))
        .is_some()
    {
        app.notify("A folder ZIP export is already running in the background…");
        return;
    }
    let Some(root_folder) = app
        .library
        .folders
        .iter()
        .find(|f| f.id == root_folder_id)
        .cloned()
    else {
        return;
    };
    let ext_tag = if as_pdf { "PDF" } else { "notesysnote" };
    let default_name = format!("{}-{ext_tag}.zip", sanitize_zip_segment(&root_folder.name));
    let Some(save_path) = rfd::FileDialog::new()
        .add_filter("ZIP Archive", &["zip"])
        .set_file_name(&default_name)
        .save_file()
    else {
        return;
    };

    let folders_snap = app.library.folders.clone();
    let nbs_snap = app.library.notebooks.clone();
    let open_snaps: std::collections::HashMap<
        Uuid,
        (
            crate::model::document::Notebook,
            crate::model::archive::NotebookAssets,
        ),
    > = app
        .open_docs
        .iter()
        .map(|d| (d.notebook.id, (d.notebook.clone(), d.assets.clone())))
        .collect();
    let root_name = root_folder.name.clone();
    let root_name_worker = root_name.clone();
    let root_id = root_folder.id;
    let ctx_wake = ctx.clone();

    let (tx, rx) = mpsc::channel::<String>();
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let msg = (|| -> Result<String, String> {
            let file = std::fs::File::create(&save_path)
                .map_err(|e| crate::i18n::fill("Could not create ZIP: {e}", &[&e]))?;
            let mut zip_w = zip::ZipWriter::new(std::io::BufWriter::with_capacity(64 * 1024, file));
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            let mut stack: Vec<(Uuid, String)> =
                vec![(root_id, sanitize_zip_segment(&root_name_worker))];
            let mut visited: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
            let mut exported = 0usize;
            let mut skipped = 0usize;
            let mut used_paths: std::collections::HashSet<String> =
                std::collections::HashSet::new();

            while let Some((fid, rel_dir)) = stack.pop() {
                if !visited.insert(fid) {
                    continue;
                }
                let dir_entry = format!("{rel_dir}/");
                if used_paths.insert(dir_entry.clone()) {
                    let _ = zip_w.add_directory(&dir_entry, opts);
                }
                for nb in nbs_snap
                    .iter()
                    .filter(|n| !n.trashed && n.folder_id == Some(fid))
                {
                    let (notebook, assets) = if let Some((n, a)) = open_snaps.get(&nb.id) {
                        (n.clone(), a.clone())
                    } else {
                        let archive_path = notebook_archive_path(nb.id);
                        let Ok(loaded) = crate::model::archive::load_notes_archive(&archive_path)
                        else {
                            skipped += 1;
                            continue;
                        };
                        loaded
                    };
                    let payload = if as_pdf {
                        let idxs: Vec<usize> = (0..notebook.pages.len()).collect();
                        crate::engine::pdf_io::export_pdf_layers_to_bytes(
                            &notebook,
                            &assets,
                            &idxs,
                            crate::engine::pdf_io::ExportLayers::default(),
                        )
                    } else {
                        crate::model::archive::encode_notesysnote(&notebook, &assets)
                    };
                    let Ok(bytes) = payload else {
                        skipped += 1;
                        continue;
                    };
                    let ext = if as_pdf {
                        "pdf"
                    } else {
                        crate::model::archive::NATIVE_EXT
                    };
                    let stem = sanitize_zip_segment(&nb.title);
                    let mut entry_path = format!("{rel_dir}/{stem}.{ext}");
                    let mut n = 2usize;
                    while !used_paths.insert(entry_path.clone()) {
                        entry_path = format!("{rel_dir}/{stem} ({n}).{ext}");
                        n += 1;
                    }
                    if zip_w.start_file(&entry_path, opts).is_ok()
                        && zip_w.write_all(&bytes).is_ok()
                    {
                        exported += 1;
                    } else {
                        skipped += 1;
                    }
                }
                for child in folders_snap
                    .iter()
                    .filter(|f| !f.trashed && f.parent_id == Some(fid))
                {
                    stack.push((
                        child.id,
                        format!("{rel_dir}/{}", sanitize_zip_segment(&child.name)),
                    ));
                }
            }
            let mut buf_w = zip_w
                .finish()
                .map_err(|e| crate::i18n::fill("ZIP export failed: {e}", &[&e]))?;
            buf_w
                .flush()
                .map_err(|e| crate::i18n::fill("ZIP flush failed: {e}", &[&e]))?;
            if skipped > 0 {
                Ok(crate::i18n::fill(
                    "Exported {exported} {ext_tag} file(s) to ZIP ({skipped} skipped)",
                    &[&exported, &ext_tag, &skipped],
                ))
            } else {
                Ok(crate::i18n::fill(
                    "Exported {exported} {ext_tag} file(s) from \"{root_name_worker}\" to ZIP",
                    &[&exported, &ext_tag, &root_name_worker],
                ))
            }
        })()
        .unwrap_or_else(|e| e);
        let _ = tx.send(msg);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(zip_export_rx_id(), Arc::new(Mutex::new(rx))));
    app.notify(crate::i18n::fill(
        "Exporting \"{root_name}\" to {ext_tag} ZIP in background…",
        &[&root_name, &ext_tag],
    ));
}

/// Faithful Apple macOS Finder Miller-Columns browser + right-hand Preview/Inspector pane.
pub(super) fn show_library_finder_columns(ui: &mut Ui, app: &mut NoteSysApp, height: f32) {
    let ws = app.library.active_workspace.clone();
    let mut selection = app.library_ui.pick.selected.last().copied();
    pick::begin(app, ui.available_rect_before_wrap(), None, 1);
    if selection.is_none()
        && let Some(fid) = app.library_ui.current_folder_id
    {
        selection = Some(Item::Folder(fid));
    }

    let chain = folder_chain(&app.library.folders, app.library_ui.current_folder_id);
    let mut col_parents: Vec<Option<Uuid>> = Vec::with_capacity(chain.len() + 1);
    col_parents.push(None);
    for &fid in &chain {
        col_parents.push(Some(fid));
    }

    let avail_w = ui.available_width();
    let inspector_w = if avail_w >= 720.0 { 252.0 } else { 0.0 };
    let cols_w = (avail_w - inspector_w - if inspector_w > 0.0 { 8.0 } else { 0.0 }).max(240.0);
    let col_w = 228.0_f32;
    let rtl = crate::i18n::is_rtl();
    let today = chrono::Local::now().date_naive();

    let mut open_nb: Option<Uuid> = None;
    let mut nav_folder: Option<Option<Uuid>> = None;
    let mut export_req: Option<(Uuid, bool)> = None;
    let mut move_out_folder: Option<Uuid> = None;
    let mut move_out_nb: Option<Uuid> = None;

    // Clean transparent Finder canvas (no heavy gray rectangle background)
    Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(0))
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(avail_w, height));
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                // Horizontal scrollable Miller columns
                ui.allocate_ui_with_layout(
                    Vec2::new(cols_w, height),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        ScrollArea::horizontal()
                            .id_salt("finder_miller_hscroll")
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                            // Read from the right, the first column is the last one there.
                            .stick_to_right(rtl)
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    let mut order: Vec<_> = col_parents.iter().enumerate().collect();
                                    if rtl {
                                        order.reverse();
                                        let used = (col_w + 1.0) * order.len() as f32;
                                        ui.add_space((ui.available_width() - used).max(0.0));
                                    }
                                    for (col_idx, parent_opt) in order {
                                        let active_child = col_parents.get(col_idx + 1).copied().flatten();
                                        let col_folders: Vec<Folder> = {
                                            let mut v: Vec<Folder> = app
                                                .library
                                                .folders
                                                .iter()
                                                .filter(|f| f.workspace == ws && !f.trashed && f.parent_id == *parent_opt)
                                                .cloned()
                                                .collect();
                                            v.sort_by_cached_key(|a| a.name.to_lowercase());
                                            v
                                        };
                                        let col_nbs: Vec<NotebookMeta> = {
                                            let mut v: Vec<NotebookMeta> = app
                                                .library
                                                .notebooks
                                                .iter()
                                                .filter(|n| n.workspace == ws && !n.trashed && n.folder_id == *parent_opt)
                                                .cloned()
                                                .collect();
                                            v.sort_by_cached_key(|a| a.title.to_lowercase());
                                            v
                                        };

                                        ui.allocate_ui_with_layout(
                                            Vec2::new(col_w, height),
                                            egui::Layout::top_down(egui::Align::LEFT),
                                            |ui| {
                                                super::dir::mirror(ui);
                                                let col_hdr = match parent_opt {
                                                    None => crate::i18n::say("Documents").to_owned(),
                                                    Some(fid) => app
                                                        .library
                                                        .folders
                                                        .iter()
                                                        .find(|f| f.id == *fid)
                                                        .map(|f| f.name.clone())
                                                        .unwrap_or_else(|| crate::i18n::say("Folder").to_owned()),
                                                };
                                                Frame::new()
                                                    .inner_margin(Margin::symmetric(12, 8))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(col_hdr)
                                                                .size(11.5)
                                                                .family(super::theme::semibold_family())
                                                                .color(text_muted()),
                                                        );
                                                    });
                                                ui.separator();

                                                ScrollArea::vertical()
                                                    .id_salt(("finder_col", col_idx, parent_opt))
                                                    .max_height((height - 34.0).max(120.0))
                                                    .auto_shrink([false, false])
                                                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                                                    .show(ui, |ui| {
                                                        ui.spacing_mut().item_spacing.y = 2.0;
                                                        pick::background(ui, app);
                                                        pick::target(app, ui.clip_rect(), Target::Folder(*parent_opt));
                                                        if col_folders.is_empty() && col_nbs.is_empty() {
                                                            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                                                                ui.label(RichText::new(crate::i18n::say("Empty folder")).size(12.0).color(text_muted()));
                                                            });
                                                        }
                                                        for f in &col_folders {
                                                            let is_in_path = active_child == Some(f.id);
                                                            let is_sel = app.library_ui.pick.has(Item::Folder(f.id));
                                                            let (r, resp) = ui.allocate_exact_size(Vec2::new(col_w - 12.0, 30.0), pick::sense(ui));
                                                            let row_r = r.translate(Vec2::new(if rtl { -6.0 } else { 6.0 }, 0.0));
                                                            let row = super::dir::row(row_r);
                                                            let h_t = crate::ui::motion::hover_fade(ui.ctx(), resp.id, resp.hovered() && !is_sel && !is_in_path);
                                                            if is_sel {
                                                                ui.painter().rect_filled(row_r, CornerRadius::same(8), accent_color());
                                                            } else if is_in_path {
                                                                ui.painter().rect_filled(row_r, CornerRadius::same(8), fill_soft());
                                                            } else if h_t > 0.01 {
                                                                ui.painter().rect_filled(row_r, CornerRadius::same(8), toolbar_hover().gamma_multiply(h_t));
                                                            }
                                                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                                            let icon_r = Rect::from_center_size(Pos2::new(row_r.left() + 16.0, row_r.center().y), Vec2::new(18.0, 15.0));
                                                            paint_folder_art(ui.painter(), row.rect(icon_r), f.color);
                                                            let fg = text_primary();
                                                            ui.painter()
                                                                .with_clip_rect(row.rect(Rect::from_min_max(Pos2::new(row_r.left() + 30.0, row_r.top()), Pos2::new(row_r.right() - 20.0, row_r.bottom()))))
                                                                .text(
                                                                    row.pos(Pos2::new(row_r.left() + 30.0, row_r.center().y)),
                                                                    super::dir::start(),
                                                                    &f.name,
                                                                    egui::FontId::proportional(13.0),
                                                                    fg,
                                                                );
                                                            let chev_r = Rect::from_center_size(Pos2::new(row_r.right() - 10.0, row_r.center().y), Vec2::splat(11.0));
                                                            paint_icon(ui.painter(), row.rect(chev_r), super::dir::onward_icon(), if is_sel { Color32::WHITE } else { text_muted() });
                                                            if pick::item(ui, app, &resp, Item::Folder(f.id), row_r) || (resp.clicked() && pick::plain_click(ui)) {
                                                                nav_folder = Some(Some(f.id));
                                                            }
                                                            widgets::clean_context_menu(&resp, ("finder_f_ctx", f.id), |ui| {
                                                                folder_menu(ui, app, f);
                                                            });
                                                        }
                                                        for nb in &col_nbs {
                                                            let is_sel = app.library_ui.pick.has(Item::Note(nb.id));
                                                            let (r, resp) = ui.allocate_exact_size(Vec2::new(col_w - 12.0, 30.0), pick::sense(ui));
                                                            let row_r = r.translate(Vec2::new(if rtl { -6.0 } else { 6.0 }, 0.0));
                                                            let row = super::dir::row(row_r);
                                                            let h_t = crate::ui::motion::hover_fade(ui.ctx(), resp.id, resp.hovered() && !is_sel);
                                                            if is_sel {
                                                                ui.painter().rect_filled(row_r, CornerRadius::same(8), accent_color());
                                                            } else if h_t > 0.01 {
                                                                ui.painter().rect_filled(row_r, CornerRadius::same(8), toolbar_hover().gamma_multiply(h_t));
                                                            }
                                                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                                            let (cov_bg, _) = nb.cover.colors();
                                                            let doc_r = Rect::from_center_size(Pos2::new(row_r.left() + 16.0, row_r.center().y), Vec2::new(13.0, 17.0));
                                                            let doc_r = row.rect(doc_r);
                                                            ui.painter().rect_filled(
                                                                doc_r,
                                                                CornerRadius::same(2),
                                                                if nb.is_pdf_document || nb.cover == CoverStyle::NoCover {
                                                                    if is_dark() { card_fill() } else { Color32::WHITE }
                                                                } else {
                                                                    cov_bg.to_egui()
                                                                },
                                                            );
                                                            ui.painter().rect_stroke(doc_r, CornerRadius::same(2), Stroke::new(0.8_f32, border_subtle()), egui::StrokeKind::Inside);
                                                            let fg = if is_sel { Color32::WHITE } else { text_primary() };
                                                            ui.painter()
                                                                .with_clip_rect(row.rect(Rect::from_min_max(Pos2::new(row_r.left() + 30.0, row_r.top()), Pos2::new(row_r.right() - 8.0, row_r.bottom()))))
                                                                .text(
                                                                    row.pos(Pos2::new(row_r.left() + 30.0, row_r.center().y)),
                                                                    super::dir::start(),
                                                                    &nb.title,
                                                                    egui::FontId::proportional(13.0),
                                                                    fg,
                                                                );
                                                            if pick::item(ui, app, &resp, Item::Note(nb.id), row_r) {
                                                                open_nb = Some(nb.id);
                                                            } else if resp.clicked() && pick::plain_click(ui) {
                                                                nav_folder = Some(*parent_opt);
                                                            }
                                                            widgets::clean_context_menu(&resp, ("finder_nb_ctx", nb.id), |ui| {
                                                                gpui_item_menu(ui, app, nb, None);
                                                            });
                                                        }
                                                    });
                                            },
                                        );
                                        let (div_r, _) = ui.allocate_exact_size(Vec2::new(1.0, height), Sense::hover());
                                        ui.painter().rect_filled(div_r, 0.0, border_subtle());
                                    }
                                });
                            });
                    },
                );

                // Right-hand Apple Finder Preview / Inspector pane
                if inspector_w > 0.0 {
                    let (div_r, _) = ui.allocate_exact_size(Vec2::new(1.0, height), Sense::hover());
                    ui.painter().rect_filled(div_r, 0.0, border_subtle());
                    ui.allocate_ui_with_layout(
                        Vec2::new(inspector_w, height),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                                ui.set_width((inspector_w - 32.0).max(160.0));
                                match selection {
                                    Some(Item::Folder(fid)) => {
                                        if let Some(f) = app.library.folders.iter().find(|x| x.id == fid && !x.trashed).cloned() {
                                            let child_folders = app.library.folders.iter().filter(|x| !x.trashed && x.parent_id == Some(fid)).count();
                                            let child_nbs = app.library.notebooks.iter().filter(|x| !x.trashed && x.folder_id == Some(fid)).count();
                                            let (art_r, _) = ui.allocate_exact_size(Vec2::new(124.0, 102.0), Sense::hover());
                                            super::folder_3d_peek::paint_static_folder(ui.painter(), art_r, f.color, 0.35);
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(&f.name).size(15.0).family(super::theme::semibold_family()).color(text_primary()));
                                            ui.label(RichText::new(crate::i18n::fill("Folder · {}, {}", &[&(crate::ui::count_of(child_folders, "folder")), &(crate::ui::count_of(child_nbs, "note"))])).size(11.5).color(text_muted()));
                                            ui.add_space(10.0);
                                            ui.separator();
                                            ui.add_space(8.0);
                                            ui.label(RichText::new(crate::i18n::fill("Modified: {}", &[&(friendly_date_on(f.modified_at, today))])).size(11.5).color(text_secondary()));
                                            ui.add_space(12.0);
                                            if super::nsm::button(ui, "finder_edit_f", Some(IconKind::Pen), crate::i18n::say("Edit Name & Color"), super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                                                open_edit_folder_modal(ui.ctx(), &f);
                                            }
                                            ui.add_space(4.0);
                                            if super::nsm::button(ui, "finder_move_f", Some(IconKind::Swap), crate::i18n::say("Move Folder…"), super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                                                open_move_folder_modal(ui.ctx(), &f);
                                            }
                                            if f.parent_id.is_some() {
                                                ui.add_space(4.0);
                                                if super::nsm::button(ui, "finder_up_f", Some(IconKind::Folder), crate::i18n::say("Move Out to Parent"), super::nsm::ButtonVariant::Ghost, 28.0).clicked() {
                                                    move_out_folder = Some(f.id);
                                                }
                                            }
                                            ui.add_space(8.0);
                                            if super::nsm::button(ui, "finder_zip_ns", Some(IconKind::Export), crate::i18n::say("Export ZIP (.notesysnote)"), super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                                                export_req = Some((f.id, false));
                                            }
                                            ui.add_space(4.0);
                                            if super::nsm::button(ui, "finder_zip_pdf", Some(IconKind::Export), crate::i18n::say("Export ZIP (PDF)"), super::nsm::ButtonVariant::Ghost, 28.0).clicked() {
                                                export_req = Some((f.id, true));
                                            }
                                        }
                                    }
                                    Some(Item::Note(nid)) => {
                                        if let Some(nb) = app.library.notebooks.iter().find(|x| x.id == nid && !x.trashed).cloned() {
                                            let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::new(124.0, 164.0), Sense::click());
                                            if cov_resp.tip("Double-click to open · Press Space for Quick Look").double_clicked() {
                                                open_nb = Some(nb.id);
                                            }
                                            paint_finder_doc_thumbnail(ui, app, &nb, cov_r);
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(&nb.title).size(15.0).family(super::theme::semibold_family()).color(text_primary()));
                                            let kind = if nb.is_pdf_document { crate::i18n::say("PDF Document") } else { crate::i18n::say(nb.kind.label()) };
                                            ui.label(RichText::new(crate::i18n::fill("{kind} · {} page(s)", &[&kind, &(nb.page_count.max(1))])).size(11.5).color(text_muted()));
                                            ui.add_space(8.0);
                                            ui.separator();
                                            ui.add_space(8.0);
                                            ui.label(RichText::new(crate::i18n::fill("Modified: {}", &[&(friendly_date_on(nb.modified_at, today))])).size(11.5).color(text_secondary()));
                                            ui.add_space(12.0);
                                            if super::nsm::button(ui, "finder_open_nb", Some(IconKind::Page), crate::i18n::say("Open Document"), super::nsm::ButtonVariant::Primary, 28.0).clicked() {
                                                open_nb = Some(nb.id);
                                            }
                                            ui.add_space(4.0);
                                            if super::nsm::button(ui, "finder_peek_nb", Some(IconKind::Search), crate::i18n::say("Quick Look (Space)"), super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                                                toggle_quick_look(ui.ctx(), app, nb.id);
                                            }
                                            ui.add_space(4.0);
                                            if super::nsm::button(ui, "finder_move_nb", Some(IconKind::Swap), crate::i18n::say("Move to Folder…"), super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                                                app.library_ui.move_target = Some((nb.id, nb.folder_id));
                                            }
                                            if nb.folder_id.is_some() {
                                                ui.add_space(4.0);
                                                if super::nsm::button(ui, "finder_out_nb", Some(IconKind::Folder), crate::i18n::say("Move Out of Folder"), super::nsm::ButtonVariant::Ghost, 28.0).clicked() {
                                                    move_out_nb = Some(nb.id);
                                                }
                                            }
                                        }
                                    }
                                    None => {
                                        ui.add_space(32.0);
                                        ui.label(RichText::new(crate::i18n::say("Select a folder or document\nto inspect details and quick actions.")).size(12.0).color(text_muted()));
                                    }
                                }
                            });
                        },
                    );
                }
            });
        });

    if let Some(target_folder) = nav_folder {
        app.library_ui.current_folder_id = target_folder;
    }
    if let Some(nb_id) = open_nb {
        app.open_notebook_by_id(nb_id, None);
    }
    if let Some(fid) = move_out_folder {
        pick::move_out(app, Item::Folder(fid));
    }
    if let Some(nid) = move_out_nb {
        pick::move_out(app, Item::Note(nid));
    }
    if let Some((fid, as_pdf)) = export_req {
        export_folder_to_zip(ui.ctx(), app, fid, as_pdf);
    }
}

/// Faithful Apple Finder bottom Path Bar (`Documents ▸ School ▸ Physik · 2 folders, 4 documents`).
pub(super) fn show_finder_path_bar(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    folder_count: usize,
    nb_count: usize,
) {
    let chain = folder_chain(&app.library.folders, app.library_ui.current_folder_id);
    ui.add_space(2.0);
    Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let home = ui.add(
                    egui::Button::new(
                        RichText::new(crate::i18n::say("Documents"))
                            .size(11.5)
                            .color(if chain.is_empty() {
                                text_primary()
                            } else {
                                text_secondary()
                            }),
                    )
                    .frame(false),
                );
                pick::target(app, home.rect.expand(4.0), Target::Folder(None));
                if home.clicked() {
                    app.library_ui.current_folder_id = None;
                }
                for (idx, fid) in chain.iter().enumerate() {
                    ui.label(
                        RichText::new(if crate::i18n::is_rtl() { "◂" } else { "▸" })
                            .size(10.5)
                            .color(text_muted()),
                    );
                    let fname = app
                        .library
                        .folders
                        .iter()
                        .find(|f| f.id == *fid)
                        .map(|f| f.name.as_str())
                        .unwrap_or(crate::i18n::say("Folder"));
                    let is_last = idx + 1 == chain.len();
                    let step = ui.add(
                        egui::Button::new(RichText::new(fname).size(11.5).color(if is_last {
                            text_primary()
                        } else {
                            text_secondary()
                        }))
                        .frame(false),
                    );
                    pick::target(app, step.rect.expand(4.0), Target::Folder(Some(*fid)));
                    if step.clicked() {
                        app.library_ui.current_folder_id = Some(*fid);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            crate::ui::count_of(folder_count, "folder"),
                            crate::ui::count_of(nb_count, "document")
                        ))
                        .size(11.0)
                        .color(text_muted()),
                    );
                });
            });
        });
}

// =================================================================================================
// Finder Real Document Thumbnails & macOS Spacebar Quick Look (Peek) — 100% Non-Blocking Off-Thread
// =================================================================================================

pub(super) fn toggle_quick_look(ctx: &egui::Context, app: &NoteSysApp, nb_id: Uuid) {
    super::quicklook_view::toggle_notebook(ctx, app, nb_id);
}

/// Fast, non-blocking real-page thumbnail for Finder Inspector (strictly off-thread via `app.lib_thumbs`).
fn paint_finder_doc_thumbnail(ui: &mut Ui, app: &mut NoteSysApp, nb: &NotebookMeta, rect: Rect) {
    let stamp = nb.modified_at.timestamp();
    let cached_tex = app
        .lib_thumbs
        .get(&nb.id)
        .and_then(|(s, tex)| (*s == stamp).then(|| tex.clone()).flatten());

    if let Some(tex) = cached_tex {
        let cr = CornerRadius::same(8);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().rect_filled(rect, cr, Color32::WHITE);
        ui.painter().add(
            egui::epaint::RectShape::filled(rect, cr, Color32::WHITE).with_texture(tex.id(), uv),
        );
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
        return;
    }

    // Trigger background async thumbnail decode (never reads disk on the UI thread).
    app.request_thumbnail(ui.ctx(), nb.id, stamp);

    // If the document is already open in RAM, paint its live first page immediately.
    if let Some(pg) = app
        .open_docs
        .iter()
        .find(|d| d.notebook.id == nb.id)
        .and_then(|d| d.notebook.pages.first())
    {
        super::preview::paint_page_preview(ui.painter(), rect, pg);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
        return;
    }

    // Lightweight instant cover/page placeholder while async thumbnail finishes.
    let (primary, edge) = nb.cover.colors();
    let has_cover =
        nb.cover != CoverStyle::NoCover && nb.kind == DocumentKind::Notebook && !nb.is_pdf_document;
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        if has_cover {
            primary.to_egui()
        } else {
            Color32::WHITE
        },
    );
    if has_cover {
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 10.0, rect.top()),
                Vec2::new(5.0, rect.height()),
            ),
            0.0,
            edge.to_egui(),
        );
    } else {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
    }
}

/// Pure-Rust QuickLook overlay backed by `engine::quicklook` + `ui::quicklook_view`.
pub(super) fn show_quick_look_peek(ctx: &egui::Context, app: &mut NoteSysApp) {
    super::quicklook_view::show(ctx, app);
}
