//! Import and Export sheets (iPad-style modals shared by the library and the editor).
use crate::ui::spoken::Tip as _;
use egui::{CornerRadius, RichText, Sense, Stroke, Vec2};

use super::icons::IconKind;
use super::state::{ExportRangeMode, ImportSheet, InsertPosition, NoteSysApp};
use super::theme::*;
use super::widgets::{Trail, group, menu_item, section_label, segmented, sheet};

/// Open the import sheet; `into_current` pre-selects the "Current document" tab.
pub fn open_import(app: &mut NoteSysApp, into_current: bool) {
    app.overlays_ui.import_sheet = Some(ImportSheet {
        path: None,
        into_current: into_current && !app.open_docs.is_empty(),
        position: 0,
    });
}

pub fn show_import_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = app.overlays_ui.import_sheet.clone() else {
        return;
    };
    let has_doc = !app.open_docs.is_empty() && app.active_doc().is_some();
    let ready = st.path.is_some();
    let mut chosen: Option<std::path::PathBuf> = None;
    let out = sheet(
        ctx,
        "import_sheet",
        "Import to NoteTypeSys",
        if ready {
            crate::i18n::say("Import")
        } else {
            ""
        },
        440.0,
        520.0,
        |ui| {
            if has_doc {
                if segmented(
                    ui,
                    &mut st.into_current,
                    &[
                        (false, crate::i18n::say("New Document")),
                        (true, crate::i18n::say("Current Document")),
                    ],
                ) && st.into_current
                    && st.path.as_ref().is_some_and(|p| {
                        !p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                            e.eq_ignore_ascii_case("pdf")
                                || e.eq_ignore_ascii_case("notes")
                                || e.eq_ignore_ascii_case("notesysnote")
                        })
                    })
                {
                    st.path = None;
                }
                ui.add_space(8.0);
            }
            section_label(ui, "File");
            group(ui, "", "", |ui| {
                let (title, sub) = match &st.path {
                    Some(p) => (
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        crate::i18n::fill("{} MB", &[&format_args!("{:.1}", size_once(ui, p) as f64 / 1_048_576.0)]),
                    ),
                    None => (
                        crate::i18n::say("Choose a file\u{2026}").to_owned(),
                        crate::i18n::say("PDF (GoodNotes Windows: Export Editable), .goodnotes, .notes, .xopp, Word or image").to_owned(),
                    ),
                };
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Page),
                    &title,
                    Some(&sub),
                    Trail::Chevron,
                )
                .clicked()
                {
                    let dlg = rfd::FileDialog::new();
                    let dlg = if st.into_current {
                        dlg.add_filter(
                            "PDF, NoteTypeSys note or picture",
                            &[
                                "pdf",
                                "notes",
                                "notesysnote",
                                "png",
                                "jpg",
                                "jpeg",
                                "tif",
                                "tiff",
                                "bmp",
                                "gif",
                            ],
                        )
                    } else {
                        dlg.add_filter(
                            "Documents & Images",
                            &[
                                "pdf",
                                "notes",
                                "notesysnote",
                                "xopp",
                                "xoj",
                                "inkside",
                                "goodnotes",
                                "note",
                                "ntb",
                                "zip",
                                "docx",
                                "pptx",
                                "doc",
                                "txt",
                                "md",
                                "html",
                                "htm",
                                "rtf",
                                "png",
                                "jpg",
                                "jpeg",
                                "tif",
                                "tiff",
                            ],
                        )
                    };
                    chosen = dlg.pick_file();
                }
            });
            if st.into_current {
                section_label(ui, "Import location");
                group(ui, "", "", |ui| {
                    for (i, l) in [
                        crate::i18n::say("After Current Page"),
                        crate::i18n::say("Before Current Page"),
                        crate::i18n::say("End of Document"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        if menu_item(
                            ui,
                            i == 0,
                            None,
                            l,
                            None,
                            Trail::Check(st.position as usize == i),
                        )
                        .clicked()
                        {
                            st.position = i as u8;
                        }
                    }
                });
            } else {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(crate::i18n::say(
                        "The file becomes a new document in the current folder.",
                    ))
                    .size(11.5)
                    .color(text_muted()),
                );
            }
        },
    );
    if let Some(p) = chosen {
        st.path = Some(p);
    }
    if out.done
        && let Some(path) = st.path.clone()
    {
        app.overlays_ui.import_sheet = None;
        if st.into_current {
            let at = match st.position {
                1 => InsertPosition::Before,
                2 => InsertPosition::LastPage,
                _ => InsertPosition::After,
            };
            app.import_pages_from_path(path, at);
        } else {
            app.import_file_from_path(path);
        }
    } else if out.cancel {
        app.overlays_ui.import_sheet = None;
    } else {
        app.overlays_ui.import_sheet = Some(st);
    }
}

pub fn show_export_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = app.overlays_ui.export_sheet.clone() else {
        return;
    };
    let pages = app
        .active_doc()
        .map(|d| d.notebook.pages.len())
        .unwrap_or(0);
    let title = if st.range == 1 {
        crate::i18n::say("Export This Page")
    } else if st.range == 0 {
        crate::i18n::say("Export All Pages")
    } else {
        crate::i18n::say("Export Selected Pages")
    };
    let out = sheet(ctx, "export_sheet", title, "Export", 460.0, 720.0, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let cw = (ui.available_width() - 24.0) / 4.0;
            for (i, (label, sub, icon)) in [
                ("PDF", crate::i18n::say("Vector"), IconKind::Page),
                (crate::i18n::say("Image"), "PNG", IconKind::Image),
                ("NoteTypeSys", ".notesysnote", IconKind::Folder),
                ("SVG", crate::i18n::say("Editable"), IconKind::Shapes),
            ]
            .into_iter()
            .enumerate()
            {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, 60.0), Sense::click());
                let on = st.format as usize == i;
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(12),
                    if on {
                        accent_color().gamma_multiply(0.14)
                    } else {
                        fill_soft()
                    },
                );
                if on {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(12),
                        Stroke::new(1.5_f32, accent_color()),
                        egui::StrokeKind::Inside,
                    );
                }
                let fg = if on { accent_ink() } else { text_primary() };
                let glyph = egui::Rect::from_center_size(
                    r.right_bottom() - Vec2::splat(15.0),
                    Vec2::splat(18.0),
                );
                super::icons::paint_icon(ui.painter(), glyph, icon, fg);
                ui.painter().text(
                    r.left_top() + Vec2::splat(8.0),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::new(13.0, semibold_family()),
                    fg,
                );
                ui.painter().text(
                    r.left_bottom() + Vec2::new(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    sub,
                    egui::FontId::proportional(10.0),
                    text_secondary(),
                );
                if resp.clicked() {
                    st.format = i as u8;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let cw = (ui.available_width() - 24.0) / 4.0;
            for (fmt_id, label, sub, icon) in [
                (4u8, "JPEG", crate::i18n::say("Compressed"), IconKind::Image),
                (5u8, "TIFF", crate::i18n::say("Archival"), IconKind::Image),
                (
                    6u8,
                    crate::i18n::say("Reviews"),
                    "Markdown",
                    IconKind::TextBox,
                ),
                (7u8, "Inkside", ".inkside", IconKind::Pen),
            ] {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, 48.0), Sense::click());
                let on = st.format == fmt_id;
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(12),
                    if on {
                        accent_color().gamma_multiply(0.14)
                    } else {
                        fill_soft()
                    },
                );
                if on {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(12),
                        Stroke::new(1.5_f32, accent_color()),
                        egui::StrokeKind::Inside,
                    );
                }
                let fg = if on { accent_ink() } else { text_primary() };
                let glyph = egui::Rect::from_center_size(
                    r.right_bottom() - Vec2::splat(12.0),
                    Vec2::splat(16.0),
                );
                super::icons::paint_icon(ui.painter(), glyph, icon, fg);
                ui.painter().text(
                    r.left_top() + Vec2::splat(8.0),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::new(12.5, semibold_family()),
                    fg,
                );
                ui.painter().text(
                    r.left_bottom() + Vec2::new(8.0, -6.0),
                    egui::Align2::LEFT_BOTTOM,
                    sub,
                    egui::FontId::proportional(10.0),
                    text_secondary(),
                );
                if resp.clicked() {
                    st.format = fmt_id;
                }
            }
        });
        ui.add_space(8.0);
        for (id, label, sub, icon) in [
            (
                8u8,
                "Xournal++",
                crate::i18n::say(".xopp (Editable Ink & Pages)"),
                IconKind::Page,
            ),
            (
                9u8,
                crate::i18n::say("Plain files"),
                crate::i18n::say("Markdown, a drawing of every page (SVG), and all attachments"),
                IconKind::Folder,
            ),
        ] {
            let (r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
            let on = st.format == id;
            ui.painter().rect_filled(
                r,
                CornerRadius::same(12),
                if on {
                    accent_color().gamma_multiply(0.14)
                } else {
                    fill_soft()
                },
            );
            if on {
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(12),
                    Stroke::new(1.5_f32, accent_color()),
                    egui::StrokeKind::Inside,
                );
            }
            let fg = if on { accent_ink() } else { text_primary() };
            let glyph = egui::Rect::from_center_size(
                egui::Pos2::new(r.left() + 20.0, r.center().y),
                Vec2::splat(18.0),
            );
            super::icons::paint_icon(ui.painter(), glyph, icon, fg);
            ui.painter().text(
                egui::Pos2::new(r.left() + 38.0, r.center().y - 7.0),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::new(12.5, semibold_family()),
                fg,
            );
            ui.painter().text(
                egui::Pos2::new(r.left() + 38.0, r.center().y + 8.0),
                egui::Align2::LEFT_CENTER,
                sub,
                egui::FontId::proportional(10.0),
                text_secondary(),
            );
            if resp.clicked() {
                st.format = id;
            }
            ui.add_space(8.0);
        }
        if !matches!(st.format, 2 | 6 | 7 | 8 | 9) {
            section_label(ui, "Pages");
            group(ui, "", "", |ui| {
                for (i, l) in [
                    crate::i18n::fill("All pages ({pages})", &[&pages]),
                    crate::i18n::say("Current page").to_owned(),
                    crate::i18n::say("Custom range").to_owned(),
                ]
                .iter()
                .enumerate()
                {
                    if menu_item(
                        ui,
                        i == 0,
                        None,
                        l,
                        None,
                        Trail::Check(st.range as usize == i),
                    )
                    .clicked()
                    {
                        st.range = i as u8;
                    }
                }
            });
            if matches!(st.format, 0 | 1 | 4 | 5) {
                section_label(ui, "Options");
                group(ui, "", "", |ui| {
                    super::widgets::row(
                        ui,
                        true,
                        crate::i18n::say("Include page background"),
                        |ui| super::widgets::switch(ui, &mut st.layers.background),
                    );
                    super::widgets::row(ui, false, crate::i18n::say("Include annotations"), |ui| {
                        super::widgets::switch(ui, &mut st.layers.annotations)
                    });
                    if st.format == 0 && st.layers.annotations {
                        super::widgets::row(ui, false, crate::i18n::say("Compression"), |ui| {
                            let mut q = st.layers.quality;
                            use crate::engine::pdf_io::PdfQuality as Q;
                            if super::widgets::segmented(
                                ui,
                                &mut q,
                                &[
                                    (Q::Original, "Original"),
                                    (Q::Balanced, crate::i18n::say("Balanced")),
                                    (Q::Small, crate::i18n::say("Smallest")),
                                ],
                            ) {
                                st.layers.quality = q;
                            }
                        });
                        super::widgets::row(
                            ui,
                            false,
                            crate::i18n::say("One page per layer"),
                            |ui| {
                                super::widgets::switch(ui, &mut st.layers.reveal_layers).tip("For presenting: each page repeats, adding one more visible layer every time.")
                            },
                        );
                        super::widgets::row(
                            ui,
                            false,
                            crate::i18n::say("Searchable recognized ink"),
                            |ui| {
                                super::widgets::switch(ui, &mut st.layers.searchable_ink).tip("Includes existing recognition results in the PDF text layer (WinAnsi / Latin-1).")
                            },
                        );
                    }
                });
            }
            if st.range == 2 {
                ui.add_space(6.0);
                ui.add(
                    crate::ui::theme::line_edit(&mut app.drawer_tools.export_range_text)
                        .hint_text("e.g. 1-3, 5")
                        .desired_width(ui.available_width()),
                );
            }
        } else {
            ui.add_space(8.0);
            ui.label(
                RichText::new(crate::i18n::say(
                    "A self-contained archive of the whole notebook, including audio and images.",
                ))
                .size(11.5)
                .color(text_muted()),
            );
        }
    });
    if out.done {
        app.overlays_ui.export_sheet = None;
        app.drawer_tools.export_range_mode = match st.range {
            1 => ExportRangeMode::CurrentPage,
            2 => ExportRangeMode::CustomRange,
            _ => ExportRangeMode::AllPages,
        };
        match st.format {
            0 | 1 => app.export_rendered_pages(st.format == 1, st.layers),
            3 => app.export_active_svg(),
            4 => {
                app.export_image_format(crate::engine::formats::ImageExportFormat::Jpeg, st.layers)
            }
            5 => {
                app.export_image_format(crate::engine::formats::ImageExportFormat::Tiff, st.layers)
            }
            6 => app.export_text_reviews_file(true),
            7 => {
                if let Some(doc) = app.active_doc() {
                    let content = crate::engine::inkside::export_notebook_to_inkside(&doc.notebook);
                    let default_name = format!(
                        "{}.inkside",
                        doc.notebook.title.replace(['/', '\\', ':'], "_")
                    );
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_file_name(&default_name)
                        .add_filter(crate::i18n::say("Inkside document"), &["inkside"])
                        .save_file()
                    {
                        match crate::model::archive::write_file_atomically(
                            &dest,
                            content.as_bytes(),
                        ) {
                            Ok(()) => {
                                app.notify(crate::i18n::fill("Exported {}", &[&dest.display()]))
                            }
                            Err(e) => {
                                app.notify(crate::i18n::fill("Inkside export failed: {e}", &[&e]))
                            }
                        }
                    }
                }
            }
            8 => app.export_active_xopp(),
            9 => app.export_plain_files(),
            _ => app.export_active_notes_archive(),
        }
    } else if out.cancel {
        app.overlays_ui.export_sheet = None;
    } else {
        app.overlays_ui.export_sheet = Some(st);
    }
}

/// Toolbar customisation: drag rows to reorder, switch tools on or off.
pub fn show_toolbar_customize(ctx: &egui::Context, app: &mut NoteSysApp) {
    use super::state::{TOOLBAR_ITEMS, normalize_toolbar_order};
    if !app.overlays_ui.toolbar_customize_open {
        return;
    }
    let mut order = normalize_toolbar_order(&app.tools.toolbar_order);
    let mut hidden = app.tools.toolbar_hidden.clone();
    let mut reset = false;
    let mut moved: Option<(usize, usize)> = None;
    let out = sheet(
        ctx,
        "toolbar_sheet",
        "Toolbar Customization",
        "Done",
        400.0,
        600.0,
        |ui| {
            ui.label(RichText::new(crate::i18n::say("Drag the handle to reorder tools. Hidden tools stay available from their shortcuts.")).size(11.5).color(text_muted()));
            ui.add_space(8.0);
            let dragging = egui::DragAndDrop::has_payload_of_type::<usize>(ui.ctx());
            group(ui, "", "", |ui| {
                for (pos, &item) in order.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 40.0),
                        Sense::click_and_drag(),
                    );
                    resp.dnd_set_drag_payload(pos);
                    if dragging && resp.contains_pointer() {
                        ui.painter().hline(
                            rect.x_range(),
                            rect.top(),
                            Stroke::new(2.0_f32, accent_color()),
                        );
                    }
                    if let Some(from) = resp.dnd_release_payload::<usize>() {
                        moved = Some((*from, pos));
                    }
                    // grip
                    for dy in [-4.0_f32, 0.0, 4.0] {
                        for dx in [-2.5_f32, 2.5] {
                            ui.painter().circle_filled(
                                egui::Pos2::new(rect.left() + 14.0 + dx, rect.center().y + dy),
                                1.2,
                                text_muted(),
                            );
                        }
                    }
                    let icon = [
                        IconKind::Pen,
                        IconKind::Eraser,
                        IconKind::Highlighter,
                        IconKind::Shapes,
                        IconKind::Lasso,
                        IconKind::Elements,
                        IconKind::Image,
                        IconKind::TextBox,
                        IconKind::StickyNote,
                        IconKind::Tape,
                        IconKind::Laser,
                        IconKind::Accessories,
                    ][item as usize];
                    super::icons::paint_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            egui::Pos2::new(rect.left() + 44.0, rect.center().y),
                            Vec2::splat(18.0),
                        ),
                        icon,
                        text_primary(),
                    );
                    ui.painter().text(
                        egui::Pos2::new(rect.left() + 64.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        crate::i18n::say(TOOLBAR_ITEMS[item as usize]),
                        egui::FontId::proportional(13.5),
                        text_primary(),
                    );
                    let mut on = !hidden.contains(&item);
                    let sw_rect = egui::Rect::from_center_size(
                        egui::Pos2::new(rect.right() - 34.0, rect.center().y),
                        Vec2::new(42.0, 24.0),
                    );
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sw_rect));
                    if super::widgets::switch(&mut child, &mut on).changed() {
                        if on {
                            hidden.retain(|h| *h != item);
                        } else {
                            hidden.push(item);
                        }
                    }
                    if pos + 1 < order.len() {
                        ui.painter().hline(
                            (rect.left() + 36.0)..=rect.right(),
                            rect.bottom(),
                            Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
                        );
                    }
                }
            });
            ui.add_space(8.0);
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(crate::i18n::say("Reset to default")).color(accent_ink()),
                    )
                    .frame(false),
                )
                .clicked()
            {
                reset = true;
            }
        },
    );
    if let Some((from, to)) = moved
        && from != to
        && from < order.len()
        && to < order.len()
    {
        let item = order.remove(from);
        order.insert(to, item);
    }
    if reset {
        order = (0..TOOLBAR_ITEMS.len() as u8).collect();
        hidden.clear();
    }
    app.tools.toolbar_order = order;
    app.tools.toolbar_hidden = hidden;
    if out.done || out.cancel {
        app.overlays_ui.toolbar_customize_open = false;
    }
}

/// Page Setup for text documents: paper, orientation, margins, columns, header and footer.
pub fn show_page_setup(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::engine::pagesetup::SIZE_NAMES;
    if !app.overlays_ui.page_setup_open {
        return;
    }
    let Some(doc) = app.open_docs.get(app.active_tab) else {
        app.overlays_ui.page_setup_open = false;
        return;
    };
    let mut st = doc.notebook.page_setup.clone();
    let before = st.clone();
    let out = sheet(
        ctx,
        "page_setup_sheet",
        "Page Setup",
        "Done",
        440.0,
        600.0,
        |ui| {
            section_label(ui, "Paper");
            group(ui, "", "", |ui| {
                super::widgets::row(ui, true, crate::i18n::say("Size"), |ui| {
                    let size_items: [(u8, &str); 4] = [
                        (0, SIZE_NAMES[0]),
                        (1, SIZE_NAMES[1]),
                        (2, SIZE_NAMES[2]),
                        (3, SIZE_NAMES[3]),
                    ];
                    super::widgets::dropdown_sized(
                        ui,
                        "ps_size",
                        SIZE_NAMES[st.size.min(3) as usize],
                        &mut st.size,
                        &size_items,
                        152.0,
                    );
                });
                super::widgets::row(ui, false, crate::i18n::say("Orientation"), |ui| {
                    segmented(
                        ui,
                        &mut st.landscape,
                        &[
                            (false, crate::i18n::say("Portrait")),
                            (true, crate::i18n::say("Landscape")),
                        ],
                    );
                });
                super::widgets::row(ui, false, crate::i18n::say("Columns"), |ui| {
                    let mut c = st.columns.clamp(1, 3);
                    if segmented(ui, &mut c, &[(1u8, "1"), (2u8, "2"), (3u8, "3")]) {
                        st.columns = c;
                    }
                });
            });
            ui.label(
                RichText::new(crate::i18n::say(
                    "Columns apply to exported Word files; the editor shows one flowing column.",
                ))
                .size(11.0)
                .color(text_muted()),
            );
            section_label(ui, "Margins (mm)");
            group(ui, "", "", |ui| {
                for (i, name) in [
                    crate::i18n::say("Top"),
                    crate::i18n::say("Right"),
                    crate::i18n::say("Bottom"),
                    crate::i18n::say("Left"),
                ]
                .iter()
                .enumerate()
                {
                    super::widgets::row(ui, i == 0, name, |ui| {
                        ui.add(
                            egui::DragValue::new(&mut st.margins_mm[i])
                                .range(5.0..=80.0)
                                .speed(0.5)
                                .suffix(" mm"),
                        );
                    });
                }
            });
            section_label(ui, "Header and footer");
            ui.add(
                crate::ui::theme::line_edit(&mut st.header)
                    .hint_text(crate::i18n::say("Header, e.g. {title}"))
                    .desired_width(ui.available_width()),
            );
            ui.add_space(6.0);
            ui.add(
                crate::ui::theme::line_edit(&mut st.footer)
                    .hint_text(crate::i18n::say("Footer, e.g. Page {page} of {pages}"))
                    .desired_width(ui.available_width()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::i18n::say("Fields: {page}  {pages}  {title}  {date}"))
                    .size(11.0)
                    .color(text_muted()),
            );
            ui.add_space(8.0);
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(crate::i18n::say("Reset to defaults")).color(accent_ink()),
                    )
                    .frame(false),
                )
                .clicked()
            {
                st = Default::default();
            }
        },
    );
    if st != before
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.notebook.page_setup = st;
        doc.notebook.touch();
        doc.dirty = true;
    }
    if out.done || out.cancel {
        app.overlays_ui.page_setup_open = false;
    }
}

/// Unified NoteTypeSys modal sheet matching Settings: centered elevated card, clean header with
/// accent "Done" action, background-matched buttons, and zero floating window title bars.
pub fn show_native_sheet(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    open: &mut bool,
    max_w: f32,
    body: impl FnOnce(&mut egui::Ui),
) {
    if !*open {
        return;
    }
    let screen = ctx.content_rect();
    let w = max_w.min(screen.width() - 32.0).max(132.0);
    let h = (screen.height() - 40.0).clamp(140.0, 960.0);
    let modal = super::surfaces::nsm_modal_raw(ctx, egui::Id::unique(id), 80, 32, |ui| {
        super::surfaces::frame(
            ui,
            24,
            super::surfaces::Elevation::Sheet,
            egui::Margin::symmetric(16, 12),
            |ui| {
                ui.set_width(w - 36.0);
                // An Area offers only 400pt of height by default, which clipped tall sheets.
                ui.set_max_height(h - 24.0);
                ui.horizontal(|ui| {
                    ui.set_height(34.0);
                    ui.painter().text(
                        ui.max_rect().center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        egui::FontId::new(FONT_SHEET_TITLE, semibold_family()),
                        text_primary(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(crate::i18n::say("Done"))
                                        .size(FONT_SHEET_TITLE)
                                        .color(accent_ink()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            *open = false;
                        }
                    });
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt((id, "scroll"))
                    .max_height((h - 68.0).min(780.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(w - 40.0);
                        body(ui);
                        ui.add_space(12.0);
                    });
            },
        );
    });
    super::motion::pop_layer(
        ctx,
        modal.response.layer_id,
        egui::Id::unique(id).with("enter"),
        screen.center(),
        0.95,
    );
    if modal.should_close() && !egui::Popup::is_any_open(ctx) {
        *open = false;
    }
}

/// The size of the chosen file, read when it is chosen and not on every frame.
fn size_once(ui: &egui::Ui, path: &std::path::Path) -> u64 {
    let id = egui::Id::unique("import-size");
    let known = ui.data(|d| d.get_temp::<(std::path::PathBuf, u64)>(id));
    if let Some((_, size)) = known.filter(|(p, _)| p == path) {
        return size;
    }
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    ui.data_mut(|d| d.insert_temp(id, (path.to_owned(), size)));
    size
}
