//! Zero-idle-RAM floating sheets for P0–P4 NoteTypeSys v0.7 capabilities:
//! * C005: Page Reformat (A4 ↔ A5 / Letter) with Live Overflow Preview
//! * C013: Multi-Document Collapse-to-Compare Reading Workspace

use egui::{Align2, Key, Margin, RichText, Vec2};
use std::sync::atomic::{AtomicU8, Ordering};

use super::state::NoteSysApp;
use super::theme::*;

/// 0 = Closed, 2 = PageReformat, 4 = PdfCompare
static ACTIVE_SHEET: AtomicU8 = AtomicU8::new(0);

pub fn open_page_reformat() {
    ACTIVE_SHEET.store(2, Ordering::Relaxed);
}
pub fn open_pdf_compare() {
    ACTIVE_SHEET.store(4, Ordering::Relaxed);
}
pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let mode = ACTIVE_SHEET.load(Ordering::Relaxed);
    if mode == 0 {
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        ACTIVE_SHEET.store(0, Ordering::Relaxed);
        return;
    }

    let mut close = false;
    egui::Area::new(egui::Id::unique("notesys_v386_advanced_sheet"))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(640.0);
                    match mode {
                        2 => show_page_reformat(ui, app, &mut close),
                        4 => show_multi_doc_compare(ui, app, &mut close),
                        _ => close = true,
                    }
                },
            );
        });

    if close {
        ACTIVE_SHEET.store(0, Ordering::Relaxed);
    }
}

fn header_bar(ui: &mut egui::Ui, title: &str, close: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(15.0)
                .family(semibold_family())
                .color(text_primary()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if super::nsm::close_button(ui, ("adv_close", title), "Close").clicked() {
                *close = true;
            }
        });
    });
    super::nsm::divider(ui, None);
    ui.add_space(4.0);
}

fn show_page_reformat(ui: &mut egui::Ui, app: &mut NoteSysApp, close: &mut bool) {
    use crate::model::pageops::{PageReformatPolicy, apply_page_reformat, preview_page_reformat};
    header_bar(
        ui,
        crate::i18n::say("Page Reformat & Overflow Preview"),
        close,
    );
    let size_id = egui::Id::unique("reformat_target_size");
    let pol_id = egui::Id::unique("reformat_policy");
    let mut target: (f32, f32) = ui.data(|d| d.get_temp(size_id)).unwrap_or((148.0, 210.0)); // A5 default
    let mut pol: u8 = ui.data(|d| d.get_temp(pol_id)).unwrap_or(1);

    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::say("Target size:"));
        if ui
            .selectable_label((target.0 - 148.0).abs() < 1.0, "A5 (148×210 mm)")
            .clicked()
        {
            target = (148.0, 210.0);
        }
        if ui
            .selectable_label((target.0 - 210.0).abs() < 1.0, "A4 (210×297 mm)")
            .clicked()
        {
            target = (210.0, 297.0);
        }
        if ui
            .selectable_label(
                (target.0 - 215.9).abs() < 1.0,
                crate::i18n::say("US Letter (216×279 mm)"),
            )
            .clicked()
        {
            target = (215.9, 279.4);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::say("Policy:"));
        if ui
            .selectable_label(pol == 0, crate::i18n::say("Preserve Coordinates"))
            .clicked()
        {
            pol = 0;
        }
        if ui
            .selectable_label(pol == 1, crate::i18n::say("Scale to Fit"))
            .clicked()
        {
            pol = 1;
        }
        if ui
            .selectable_label(pol == 2, crate::i18n::say("Reflow Handwriting"))
            .clicked()
        {
            pol = 2;
        }
    });
    ui.add_space(6.0);

    if let Some(doc) = app.active_doc()
        && let Some(pg) = doc.notebook.pages.get(doc.active_page)
    {
        let prev = preview_page_reformat(pg, target.0, target.1);
        ui.label(crate::i18n::fill(
            "Current: {}×{} mm → Target: {}×{} mm (recommended scale {}%)",
            &[
                &format_args!("{:.0}", prev.old_size_mm.0),
                &format_args!("{:.0}", prev.old_size_mm.1),
                &format_args!("{:.0}", prev.new_size_mm.0),
                &format_args!("{:.0}", prev.new_size_mm.1),
                &format_args!("{:.0}", prev.recommended_scale * 100.0),
            ],
        ));
        if prev.total_overflow() > 0 {
            ui.colored_label(
                ACCENT_DANGER,
                crate::i18n::fill("Overflow warning if unscaled: {} strokes, {} boxes, {} images, {} shapes extend past new bounds.", &[&prev.overflowing_strokes, &prev.overflowing_boxes, &prev.overflowing_images, &prev.overflowing_shapes]),
            );
        } else {
            super::widgets::status_pill(
                ui,
                crate::i18n::say("Zero overflow detected"),
                status_success_text(),
            );
        }
        ui.add_space(8.0);
        if ui
            .button(crate::i18n::say("Apply Reformat to Active Page"))
            .clicked()
            && let Some(doc_mut) = app.active_doc_mut()
            && doc_mut.active_page < doc_mut.notebook.pages.len()
        {
            let p = doc_mut.active_page;
            doc_mut.push_undo_snapshot(p);
            let policy = match pol {
                0 => PageReformatPolicy::PreserveCoords,
                2 => PageReformatPolicy::ReflowInk,
                _ => PageReformatPolicy::ScaleToFit,
            };
            apply_page_reformat(&mut doc_mut.notebook.pages[p], target.0, target.1, policy);
            doc_mut.invalidate_quadtree(p);
            doc_mut.notebook.touch();
            doc_mut.dirty = true;
            app.notify("Reformatted page (undoable via Ctrl+Z)");
            *close = true;
        }
    } else {
        ui.weak(crate::i18n::say(
            "Open a notebook page to preview reformatting.",
        ));
    }
    ui.data_mut(|d| {
        d.insert_temp(size_id, target);
        d.insert_temp(pol_id, pol);
    });
}

fn show_multi_doc_compare(ui: &mut egui::Ui, app: &mut NoteSysApp, close: &mut bool) {
    header_bar(ui, crate::i18n::say("Side-by-Side Document Compare"), close);
    let q_id = egui::Id::unique("pdf_compare_filter");
    let col_id = egui::Id::unique("pdf_compare_collapse");
    let mut filter: String = ui.data(|d| d.get_temp(q_id)).unwrap_or_default();
    let mut collapse_irrelevant: bool = ui.data(|d| d.get_temp(col_id)).unwrap_or(true);

    ui.horizontal(|ui| {
        ui.label(crate::i18n::say("Passage filter:"));
        ui.add(
            crate::ui::theme::line_edit(&mut filter)
                .hint_text(crate::i18n::say(
                    "Filter passages across open PDFs & notes…",
                ))
                .desired_width(260.0),
        );
        ui.checkbox(
            &mut collapse_irrelevant,
            crate::i18n::say("Collapse irrelevant pages"),
        );
    });
    ui.add_space(6.0);
    let ba_id = egui::Id::unique("pdf_compare_split_ratio");
    let mut split_r = ui.data(|d| d.get_temp::<f32>(ba_id)).unwrap_or(0.5);
    super::nsm::before_after(
        ui,
        ba_id,
        &mut split_r,
        crate::i18n::say("Source A"),
        crate::i18n::say("Compare B"),
    );
    ui.data_mut(|d| d.insert_temp(ba_id, split_r));
    ui.add_space(6.0);
    let needle = filter.trim().to_ascii_lowercase();
    let mut jump: Option<(usize, usize)> = None;
    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        if app.open_docs.is_empty() {
            ui.weak(crate::i18n::say("Open 1 or more PDFs / notebooks to compare distant passages side-by-side."));
        }
        for (ti, doc) in app.open_docs.iter().enumerate() {
            ui.strong(&doc.notebook.title);
            let mut hidden = 0usize;
            for (pi, pg) in doc.notebook.pages.iter().enumerate() {
                let txt = pg.searchable_text();
                let matches = crate::ui::nsm::contains_ascii_ci(&txt, &needle);
                if !matches && collapse_irrelevant {
                    hidden += 1;
                    continue;
                }
                if hidden > 0 {
                    ui.weak(crate::i18n::fill("   ⋯ {hidden} non-matching page(s) collapsed (view-only, PDF untouched) ⋯", &[&hidden]));
                    hidden = 0;
                }
                let snippet: String = txt.chars().take(160).collect();
                ui.horizontal(|ui| {
                    if ui.small_button(format!("p. {}", pi + 1)).clicked() {
                        jump = Some((ti, pi));
                    }
                    ui.label(if snippet.trim().is_empty() { "(ink / diagram page)" } else { snippet.trim() });
                });
            }
            if hidden > 0 {
                ui.weak(crate::i18n::fill("   ⋯ {hidden} non-matching page(s) collapsed ⋯", &[&hidden]));
            }
            ui.separator();
        }
    });
    if let Some((ti, pi)) = jump {
        app.active_tab = ti;
        if let Some(d) = app.open_docs.get_mut(ti) {
            d.go_to_page(pi);
        }
        app.screen = super::state::AppScreen::Workspace;
        *close = true;
    }
    ui.data_mut(|d| {
        d.insert_temp(q_id, filter);
        d.insert_temp(col_id, collapse_irrelevant);
    });
}
