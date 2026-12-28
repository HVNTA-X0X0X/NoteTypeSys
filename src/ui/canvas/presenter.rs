//! A second native surface for the audience, independent of editor controls.
use super::*;

pub(super) fn audience_window(ctx: &egui::Context, app: &mut NoteSysApp) {
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("notesys-audience"),
        egui::ViewportBuilder::default()
            .with_title(crate::i18n::say("NoteTypeSys • Presentation"))
            .with_fullscreen(true)
            .with_decorations(false),
        |ui, _class| {
            let ctx = ui.ctx().clone();
            let ctx = &ctx;
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                app.split_ui.presentation_mode = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                return;
            }
            egui::CentralPanel::default()
                .frame(Frame::new().fill(Color32::from_gray(30)))
                .show(ui, |ui| {
                    let Some(doc) = app.open_docs.get_mut(app.active_tab) else {
                        app.split_ui.presentation_mode = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                        return;
                    };
                    if doc.notebook.pages.is_empty() {
                        return;
                    }
                    let i = doc.active_page.min(doc.notebook.pages.len() - 1);
                    let (w, h) = doc.notebook.pages[i].effective_dimensions_mm();
                    let (w, h) = (w.max(1.0), h.max(1.0));
                    let area = ui.max_rect();
                    let base_scale = (area.width() / w).min(area.height() / h).max(0.01);
                    let mirror_mode = app.split_ui.presentation_style % 3;
                    let (scale, rect) = if mirror_mode == 1 {
                        // Mirror Presenter Page: tracks presenter's live zoom & pan cleanly without chrome.
                        let z = doc.zoom.clamp(0.4, 4.0);
                        let s = base_scale * z;
                        let center = area.center() + Vec2::new(doc.pan_x * 0.5, doc.pan_y * 0.5);
                        (s, Rect::from_center_size(center, Vec2::new(w * s, h * s)))
                    } else {
                        // Mirror Full Page (0) or Mirror Entire Screen (2): full crisp page fit.
                        (
                            base_scale,
                            Rect::from_center_size(
                                area.center(),
                                Vec2::new(w * base_scale, h * base_scale),
                            ),
                        )
                    };
                    let painter = ui.painter_at(rect);
                    let images: Vec<_> = doc.notebook.pages[i]
                        .images
                        .iter()
                        .map(|im| im.asset_name.clone())
                        .collect();
                    for key in images {
                        doc.resolve_image_texture(ctx, &key);
                    }
                    let paper_texture = doc.notebook.pages[i]
                        .background_asset
                        .clone()
                        .and_then(|key| doc.resolve_image_texture(ctx, &key));
                    let page = &doc.notebook.pages[i];
                    let origin = rect.min;
                    let xy = |x: f32, y: f32| origin + Vec2::new(x * scale, y * scale);
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
                    painter.rect_filled(rect, 0., page.theme.bg_color().to_egui());
                    paint_page_template(&painter, page, rect, scale);
                    if let Some(tex) = doc.pdf_view.texture(
                        ctx,
                        doc.notebook.id,
                        page,
                        &doc.assets,
                        rect.width().max(rect.height()) * ctx.pixels_per_point(),
                    ) {
                        painter.image(tex.id(), rect, uv, Color32::WHITE);
                    }
                    if let Some(tex) = paper_texture {
                        painter.image(tex.id(), rect, uv, Color32::WHITE);
                    }
                    for im in &page.images {
                        if let Some(tex) = doc.textures.get(&im.asset_name) {
                            painter.image(
                                tex.id(),
                                Rect::from_min_size(
                                    xy(im.x, im.y),
                                    Vec2::new(im.width, im.height) * scale,
                                ),
                                uv,
                                Color32::WHITE,
                            );
                        }
                    }
                    for pass in [true, false] {
                        for s in page
                            .strokes
                            .iter()
                            .filter(|s| s.tool.is_highlighter() == pass)
                        {
                            paint_stroke(&painter, s, origin, scale, false);
                        }
                    }
                    for s in &page.shapes {
                        paint_vector_shape(&painter, s, origin, scale, false);
                    }
                    for t in &page.text_boxes {
                        let r =
                            Rect::from_min_size(xy(t.x, t.y), Vec2::new(t.width, t.height) * scale);
                        if let Some(bg) = t.background {
                            painter.rect_filled(r, 2., bg.to_egui());
                        }
                        let g = ui
                            .fonts_mut(|f| f.layout_job(textbox_job(t, scale, r.width().max(1.))));
                        painter.galley(r.min, g, t.color.to_egui());
                    }
                    for n in &page.sticky_notes {
                        let r =
                            Rect::from_min_size(xy(n.x, n.y), Vec2::new(n.width, n.height) * scale);
                        painter.rect_filled(r, 2., n.color.to_egui());
                        painter.with_clip_rect(r).text(
                            r.min,
                            Align2::LEFT_TOP,
                            &n.text,
                            FontId::proportional(3.5 * scale),
                            Color32::BLACK,
                        );
                    }
                    for t in page.tape_strips.iter().filter(|t| !t.revealed) {
                        let pts = t.points.iter().map(|&(x, y)| xy(x, y)).collect();
                        painter.add(EguiShape::line(
                            pts,
                            EguiStroke::new(t.width_mm * scale, t.color.to_egui()),
                        ));
                    }
                    paint_laser_trail(
                        &painter,
                        &app.laser_trail,
                        i,
                        origin,
                        scale,
                        app.tools.laser_mode,
                        app.tools.laser_color.to_egui(),
                    );
                });
        },
    );
}

/// Secondary native OS window showing any popped-out notebook tab with its own toolbar,
/// page navigation, and zoom controls (ideal for multi-monitor reference reading).
pub(super) fn popout_window(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(tab_idx) = app.split_ui.popout_tab else {
        return;
    };
    if tab_idx >= app.open_docs.len() {
        app.split_ui.popout_tab = None;
        return;
    }
    let title = crate::i18n::fill(
        "{} — NoteTypeSys",
        &[&(app.open_docs[tab_idx].notebook.title)],
    );
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("notetypesys-popout-window"),
        egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([920., 760.]),
        |ui, _class| {
            let ctx = ui.ctx().clone();
            let ctx = &ctx;
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                app.split_ui.popout_tab = None;
                return;
            }
            let Some(doc) = app.open_docs.get_mut(tab_idx) else {
                app.split_ui.popout_tab = None;
                return;
            };
            let page_count = doc.notebook.pages.len().max(1);
            if ctx
                .input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
            {
                app.split_ui.popout_page = app.split_ui.popout_page.saturating_sub(1);
            }
            if ctx.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown)
            }) {
                app.split_ui.popout_page =
                    (app.split_ui.popout_page + 1).min(page_count.saturating_sub(1));
            }
            let zoom_delta = ctx.input(|i| i.zoom_delta());
            if (zoom_delta - 1.0).abs() > 0.002 {
                app.split_ui.popout_zoom = (app.split_ui.popout_zoom * zoom_delta).clamp(0.4, 3.0);
            }
            app.split_ui.popout_page = app.split_ui.popout_page.min(page_count.saturating_sub(1));

            let mut close_popout = false;
            egui::Panel::top("notetypesys_popout_bar")
                .exact_size(40.0)
                .frame(
                    Frame::new()
                        .fill(toolbar_bg())
                        .stroke(EguiStroke::new(1.0_f32, border_subtle()))
                        .inner_margin(Margin::symmetric(12, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.strong(&doc.notebook.title);
                        ui.separator();
                        if ui
                            .add_enabled_ui(app.split_ui.popout_page > 0, |ui| {
                                dark_icon_button(
                                    ui,
                                    IconKind::ChevronLeft,
                                    false,
                                    crate::i18n::say("Previous page"),
                                    28.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            app.split_ui.popout_page = app.split_ui.popout_page.saturating_sub(1);
                        }
                        ui.label(
                            RichText::new(crate::i18n::fill(
                                "Page {} / {}",
                                &[&(app.split_ui.popout_page + 1), &page_count],
                            ))
                            .size(12.5)
                            .color(text_secondary()),
                        );
                        if ui
                            .add_enabled_ui(app.split_ui.popout_page + 1 < page_count, |ui| {
                                dark_icon_button(
                                    ui,
                                    IconKind::ChevronRight,
                                    false,
                                    crate::i18n::say("Next page"),
                                    28.0,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            app.split_ui.popout_page += 1;
                        }
                        ui.separator();
                        if dark_icon_button(
                            ui,
                            IconKind::Minus,
                            false,
                            crate::i18n::say("Zoom out"),
                            28.0,
                        )
                        .clicked()
                        {
                            app.split_ui.popout_zoom = (app.split_ui.popout_zoom - 0.15).max(0.4);
                        }
                        let zoom_btn = ui
                            .button(
                                RichText::new(format!(
                                    "{}%",
                                    (app.split_ui.popout_zoom * 100.0).round() as u32
                                ))
                                .size(12.0),
                            )
                            .tip("Reset zoom to Fit");
                        if zoom_btn.clicked() {
                            app.split_ui.popout_zoom = 1.0;
                        }
                        if dark_icon_button(
                            ui,
                            IconKind::Plus,
                            false,
                            crate::i18n::say("Zoom in"),
                            28.0,
                        )
                        .clicked()
                        {
                            app.split_ui.popout_zoom = (app.split_ui.popout_zoom + 0.15).min(3.0);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Dock back to main window (Esc)"),
                                28.0,
                            )
                            .clicked()
                            {
                                close_popout = true;
                            }
                        });
                    });
                });

            if close_popout {
                app.split_ui.popout_tab = None;
                return;
            }

            egui::CentralPanel::default()
                .frame(Frame::new().fill(bg_canvas_backdrop()))
                .show(ui, |ui| {
                    if doc.notebook.kind == crate::model::document::DocumentKind::TextDocument {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                let w = (680.0 * app.split_ui.popout_zoom.clamp(0.4, 3.0))
                                    .min((ui.available_width() - 32.0).max(240.0));
                                Frame::new()
                                    .fill(card_fill())
                                    .corner_radius(CornerRadius::same(8))
                                    .stroke(EguiStroke::new(1.0_f32, border_subtle()))
                                    .inner_margin(Margin::same(28))
                                    .show(ui, |ui| {
                                        ui.set_width(w);
                                        ui.label(
                                            RichText::new(&doc.notebook.flow_text)
                                                .size(
                                                    14.0 * app.split_ui.popout_zoom.clamp(0.6, 2.0),
                                                )
                                                .color(text_primary()),
                                        );
                                    });
                            });
                        });
                        return;
                    }
                    if doc.notebook.pages.is_empty() {
                        return;
                    }
                    let i = app.split_ui.popout_page.min(doc.notebook.pages.len() - 1);
                    let (w, h) = doc.notebook.pages[i].effective_dimensions_mm();
                    let (w, h) = (w.max(1.0), h.max(1.0));
                    let avail = ui.available_size();
                    let base_scale = ((avail.x - 32.0).max(80.0) / w)
                        .min((avail.y - 32.0).max(80.0) / h)
                        .max(0.05);
                    let scale = base_scale * app.split_ui.popout_zoom.clamp(0.4, 3.0);
                    let images: Vec<_> = doc.notebook.pages[i]
                        .images
                        .iter()
                        .map(|im| im.asset_name.clone())
                        .collect();
                    for key in images {
                        doc.resolve_image_texture(ctx, &key);
                    }
                    let paper_texture = doc.notebook.pages[i]
                        .background_asset
                        .clone()
                        .and_then(|key| doc.resolve_image_texture(ctx, &key));
                    let page_sz = Vec2::new(w * scale, h * scale);
                    egui::ScrollArea::both()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            let pad_x = ((ui.available_width() - page_sz.x) * 0.5).max(16.0);
                            let pad_y = ((ui.available_height() - page_sz.y) * 0.5).max(16.0);
                            let (outer, _) = ui.allocate_exact_size(
                                Vec2::new(page_sz.x + pad_x * 2.0, page_sz.y + pad_y * 2.0),
                                Sense::hover(),
                            );
                            let rect =
                                Rect::from_min_size(outer.min + Vec2::new(pad_x, pad_y), page_sz);
                            let painter = ui.painter_at(rect);
                            let page = &doc.notebook.pages[i];
                            let origin = rect.min;
                            let xy = |x: f32, y: f32| origin + Vec2::new(x * scale, y * scale);
                            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
                            painter.rect_filled(rect, 4.0, page.theme.bg_color().to_egui());
                            paint_page_template(&painter, page, rect, scale);
                            if let Some(tex) = doc.pdf_view.texture(
                                ctx,
                                doc.notebook.id,
                                page,
                                &doc.assets,
                                rect.width().max(rect.height()) * ctx.pixels_per_point(),
                            ) {
                                painter.image(tex.id(), rect, uv, Color32::WHITE);
                            }
                            if let Some(tex) = paper_texture {
                                painter.image(tex.id(), rect, uv, Color32::WHITE);
                            }
                            for im in &page.images {
                                if let Some(tex) = doc.textures.get(&im.asset_name) {
                                    painter.image(
                                        tex.id(),
                                        Rect::from_min_size(
                                            xy(im.x, im.y),
                                            Vec2::new(im.width, im.height) * scale,
                                        ),
                                        uv,
                                        Color32::WHITE,
                                    );
                                }
                            }
                            for pass in [true, false] {
                                for s in page
                                    .strokes
                                    .iter()
                                    .filter(|s| s.tool.is_highlighter() == pass)
                                {
                                    paint_stroke(&painter, s, origin, scale, false);
                                }
                            }
                            for s in &page.shapes {
                                paint_vector_shape(&painter, s, origin, scale, false);
                            }
                            for t in &page.text_boxes {
                                let r = Rect::from_min_size(
                                    xy(t.x, t.y),
                                    Vec2::new(t.width, t.height) * scale,
                                );
                                if let Some(bg) = t.background {
                                    painter.rect_filled(r, 2., bg.to_egui());
                                }
                                let g = ui.fonts_mut(|f| {
                                    f.layout_job(textbox_job(t, scale, r.width().max(1.)))
                                });
                                painter.galley(r.min, g, t.color.to_egui());
                            }
                            for n in &page.sticky_notes {
                                let r = Rect::from_min_size(
                                    xy(n.x, n.y),
                                    Vec2::new(n.width, n.height) * scale,
                                );
                                painter.rect_filled(r, 2., n.color.to_egui());
                                painter.with_clip_rect(r).text(
                                    r.min,
                                    Align2::LEFT_TOP,
                                    &n.text,
                                    FontId::proportional(3.5 * scale),
                                    Color32::BLACK,
                                );
                            }
                            for t in page.tape_strips.iter().filter(|t| !t.revealed) {
                                let pts = t.points.iter().map(|&(x, y)| xy(x, y)).collect();
                                painter.add(EguiShape::line(
                                    pts,
                                    EguiStroke::new(t.width_mm * scale, t.color.to_egui()),
                                ));
                            }
                        });
                });
        },
    );
}
