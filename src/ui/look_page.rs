//! Settings > Appearance > Look & feel, and Splash screen: every option of `crate::appearance`.

use egui::{Color32, RichText, Ui};

use super::theme::*;
use super::widgets::{group, row, segmented, switch};
use crate::appearance::{self as ap, Appearance};

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn colour_edit(ui: &mut Ui, c: &mut [u8; 3]) -> bool {
    ui.color_edit_button_srgb(c).changed()
}

/// An optional colour: a switch for "use my own", then the picker.
fn optional_colour(ui: &mut Ui, value: &mut Option<[u8; 3]>, default: [u8; 3]) -> bool {
    let mut changed = false;
    let mut on = value.is_some();
    if switch(ui, &mut on).changed() {
        *value = if on {
            Some(value.unwrap_or(default))
        } else {
            None
        };
        changed = true;
    }
    if let Some(c) = value {
        changed |= colour_edit(ui, c);
    }
    changed
}

fn slider_row(
    ui: &mut Ui,
    first: bool,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    scale: f32,
) -> bool {
    row(ui, first, label, |ui| {
        ui.horizontal(|ui| {
            let mut shown = *value * scale;
            let r = ui.add(
                super::widgets::LiquidSlider::new(
                    &mut shown,
                    range.start() * scale..=range.end() * scale,
                )
                .suffix(suffix)
                .fixed_decimals(if scale == 100.0 { 0 } else { 1 }),
            );
            if r.changed() {
                *value = shown / scale;
            }
            r.changed()
        })
        .inner
    })
}

fn surface_options(ui: &mut Ui, title: &str, look: &mut ap::SurfaceLook, default_color: [u8; 3]) {
    ui.push_id(title, |ui| {
        group(ui, title, "", |ui| {
            row(ui, true, crate::i18n::say("Background"), |ui| {
                optional_colour(ui, &mut look.background, default_color);
            });
            row(ui, false, crate::i18n::say("Accent"), |ui| {
                let accent = accent_color();
                optional_colour(ui, &mut look.accent, [accent.r(), accent.g(), accent.b()]);
            });
            row(ui, false, crate::i18n::say("Corners"), |ui| {
                segmented(
                    ui,
                    &mut look.corners,
                    &[
                        (None, "App"),
                        (Some(ap::Corners::Sharp), crate::i18n::say("Sharp")),
                        (Some(ap::Corners::Soft), crate::i18n::say("Soft")),
                        (Some(ap::Corners::Pill), crate::i18n::say("Round")),
                    ],
                );
            });
            row(ui, false, crate::i18n::say("Spacing"), |ui| {
                segmented(
                    ui,
                    &mut look.density,
                    &[
                        (None, "App"),
                        (Some(ap::Density::Compact), crate::i18n::say("Compact")),
                        (Some(ap::Density::Comfortable), "Standard"),
                        (Some(ap::Density::Spacious), crate::i18n::say("Spacious")),
                    ],
                );
            });
            row(ui, false, crate::i18n::say("Use app appearance"), |ui| {
                let changed = *look != ap::SurfaceLook::default();
                let reset = ui.add_enabled_ui(changed, |ui| {
                    super::widgets::action_button(ui, None, crate::i18n::say("Reset"), false)
                });
                if reset.inner.clicked() {
                    *look = ap::SurfaceLook::default();
                }
            });
        });
    });
}

/// Settings > Appearance > Look & feel.
pub fn page(ui: &mut Ui, app: &mut crate::ui::state::NoteSysApp) {
    let mut a = ap::get();
    let before = a.clone();

    group(
        ui,
        "Material",
        "Liquid Glass bends and blurs what is behind bars, menus and sheets, live. Low power mode \
         keeps them solid.",
        |ui| {
            row(ui, true, crate::i18n::say("Bars, menus and sheets"), |ui| {
                segmented(
                    ui,
                    &mut a.material,
                    &[
                        (ap::Material::Standard, "Standard"),
                        (ap::Material::Glass, crate::i18n::say("Liquid Glass")),
                        (ap::Material::Clear, crate::i18n::say("Clear Glass")),
                    ],
                )
            });
            if a.material != ap::Material::Standard {
                slider_row(
                    ui,
                    false,
                    crate::i18n::say("Tint"),
                    &mut a.glass_tint,
                    0.0..=1.0,
                    "%",
                    100.0,
                );
            }
        },
    );

    group(
        ui,
        "Colour",
        "The accent colour and light / dark are under Appearance. These change the bars and surfaces.",
        |ui| {
            row(ui, true, crate::i18n::say("Toolbar"), |ui| {
                segmented(
                    ui,
                    &mut a.toolbar,
                    &[
                        (ap::BarStyle::Navy, crate::i18n::say("Navy")),
                        (ap::BarStyle::Accent, crate::i18n::say("Accent")),
                        (ap::BarStyle::White, crate::i18n::say("White")),
                        (ap::BarStyle::Black, crate::i18n::say("Black")),
                    ],
                )
            });
            row(ui, false, crate::i18n::say("Tab bar"), |ui| {
                segmented(
                    ui,
                    &mut a.tab_bar,
                    &[
                        (ap::BarStyle::Navy, crate::i18n::say("Navy")),
                        (ap::BarStyle::Accent, crate::i18n::say("Accent")),
                        (ap::BarStyle::White, crate::i18n::say("White")),
                        (ap::BarStyle::Black, crate::i18n::say("Black")),
                    ],
                )
            });
            row(ui, false, crate::i18n::say("Dark mode"), |ui| {
                segmented(
                    ui,
                    &mut a.dark_flavour,
                    &[
                        (ap::DarkFlavour::Amoled, "AMOLED"),
                        (ap::DarkFlavour::Soft, crate::i18n::say("Graphite")),
                        (ap::DarkFlavour::Midnight, "Midnight"),
                        (
                            ap::DarkFlavour::HighContrast,
                            crate::i18n::say("High contrast"),
                        ),
                    ],
                )
            });
            row(ui, false, crate::i18n::say("Behind the page"), |ui| {
                optional_colour(ui, &mut a.canvas_backdrop, [236, 236, 240]);
            });
            row(ui, false, crate::i18n::say("Dark at night"), |ui| {
                switch(ui, &mut a.schedule);
            });
            if a.schedule {
                row(ui, false, crate::i18n::say("From / until"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut a.dark_to_hour)
                            .range(0..=23)
                            .suffix(":00"),
                    );
                    ui.label("until");
                    ui.add(
                        egui::DragValue::new(&mut a.dark_from_hour)
                            .range(0..=23)
                            .suffix(":00"),
                    );
                    ui.label(crate::i18n::say("dark from"));
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(60));
            }
        },
    );

    let menu = super::surfaces::default_surface_fill(super::theme::app_is_dark());
    let default_surface = [menu.r(), menu.g(), menu.b()];
    surface_options(ui, crate::i18n::say("Menus"), &mut a.menus, default_surface);
    surface_options(
        ui,
        crate::i18n::say("Sheets"),
        &mut a.settings,
        default_surface,
    );

    group(
        ui,
        "Layout",
        "Density changes spacing and control height together.",
        |ui| {
            row(ui, true, crate::i18n::say("Density"), |ui| {
                segmented(
                    ui,
                    &mut a.density,
                    &[
                        (ap::Density::Compact, crate::i18n::say("Compact")),
                        (ap::Density::Comfortable, crate::i18n::say("Comfortable")),
                        (ap::Density::Spacious, crate::i18n::say("Spacious")),
                    ],
                )
            });
            row(ui, false, crate::i18n::say("Left-handed"), |ui| {
                switch(ui, &mut a.left_handed);
            });
        },
    );

    group(
        ui,
        "Library",
        "Notebro is the small companion in the corner.",
        |ui| {
            row(ui, true, crate::i18n::say("Library background"), |ui| {
                optional_colour(
                    ui,
                    &mut a.home_bg,
                    if is_dark() {
                        [18, 18, 22]
                    } else {
                        [248, 248, 252]
                    },
                );
            });
            row(ui, false, crate::i18n::say("Sidebar background"), |ui| {
                optional_colour(
                    ui,
                    &mut a.sidebar_bg,
                    if is_dark() {
                        [14, 14, 18]
                    } else {
                        [242, 242, 247]
                    },
                );
            });
            row(ui, false, crate::i18n::say("Cards"), |ui| {
                optional_colour(
                    ui,
                    &mut a.card_bg,
                    if is_dark() {
                        [28, 28, 32]
                    } else {
                        [255, 255, 255]
                    },
                );
            });
            row(ui, false, crate::i18n::say("Card size"), |ui| {
                segmented(
                    ui,
                    &mut a.home_grid,
                    &[
                        (ap::HomeGridDensity::Compact, crate::i18n::say("Compact")),
                        (ap::HomeGridDensity::Standard, "Standard"),
                        (ap::HomeGridDensity::Large, crate::i18n::say("Large")),
                    ],
                )
            });
            row(ui, false, crate::i18n::say("Grid columns"), |ui| {
                segmented(
                    ui,
                    &mut a.home_columns,
                    &[(0, "Auto"), (3, "3"), (4, "4"), (5, "5"), (6, "6")],
                )
            });
            row(ui, false, crate::i18n::say("Show Notebro"), |ui| {
                switch(ui, &mut a.show_notesy_mascot);
            });
            if a.show_notesy_mascot {
                row(
                    ui,
                    false,
                    crate::i18n::say("Notebro as a small icon"),
                    |ui| {
                        switch(ui, &mut a.notesy_small);
                    },
                );
                row(ui, false, crate::i18n::say("Notebro stays silent"), |ui| {
                    switch(ui, &mut a.notesy_quiet);
                });
            }
            row(
                ui,
                false,
                crate::i18n::say("Matrix trail in documents"),
                |ui| {
                    switch(ui, &mut a.show_matrix_bg);
                },
            );
        },
    );

    group(ui, "Shape", "", |ui| {
        row(ui, true, crate::i18n::say("Corners"), |ui| {
            segmented(
                ui,
                &mut a.corners,
                &[
                    (ap::Corners::Sharp, crate::i18n::say("Sharp")),
                    (ap::Corners::Soft, crate::i18n::say("Soft")),
                    (ap::Corners::Pill, crate::i18n::say("Round")),
                ],
            )
        });
    });

    group(
        ui,
        "Motion and feedback",
        "Reduced: no slides or bounces, only short fades. Off: everything snaps. The Windows animation setting is always respected.",
        |ui| {
            row(ui, true, crate::i18n::say("Animations"), |ui| {
                // Windows, or an older version, may have asked for less.
                let mut shown = a.motion;
                if app.tools.reduce_motion && shown == ap::MotionLevel::Full {
                    shown = ap::MotionLevel::Reduced;
                }
                let chosen = segmented(
                    ui,
                    &mut shown,
                    &[
                        (ap::MotionLevel::Full, crate::i18n::say("Full")),
                        (ap::MotionLevel::Reduced, crate::i18n::say("Reduced")),
                        (ap::MotionLevel::Off, crate::i18n::say("Off")),
                    ],
                );
                if chosen {
                    a.motion = shown;
                    app.tools.reduce_motion = shown != ap::MotionLevel::Full;
                }
            });
            slider_row(
                ui,
                false,
                crate::i18n::say("Speed"),
                &mut a.motion_time_scale,
                0.5..=1.5,
                "\u{d7}",
                1.0,
            );
            row(
                ui,
                false,
                crate::i18n::say("Deleted letters turn to dust"),
                |ui| {
                    super::widgets::switch(ui, &mut app.tools.typing_dust);
                },
            );
            row(
                ui,
                false,
                crate::i18n::say("Switching light and dark"),
                |ui| {
                    let shapes = &ap::ThemeReveal::ALL;
                    let name = shapes
                        .iter()
                        .find(|s| s.0 == a.theme_reveal)
                        .map_or("", |s| s.1);
                    super::widgets::dropdown(ui, "look_reveal", name, &mut a.theme_reveal, shapes);
                },
            );
            row(
                ui,
                false,
                crate::i18n::say("Save indicator on tabs"),
                |ui| {
                    switch(ui, &mut a.save_orb);
                },
            );
            if a.save_orb {
                slider_row(
                    ui,
                    false,
                    crate::i18n::say("Keep the green check for"),
                    &mut a.check_seconds,
                    0.5..=6.0,
                    " s",
                    1.0,
                );
            }
        },
    );

    saved_looks(ui, app, &mut a);

    if a != before {
        ap::set(a);
    }
}

/// Named looks, export / import, reset.
fn saved_looks(ui: &mut Ui, app: &mut crate::ui::state::NoteSysApp, a: &mut Appearance) {
    let dir = ap::dir();
    let id = egui::Id::unique("looks_state");
    let mut looks: ap::Looks = ui
        .data(|d| d.get_temp(id))
        .unwrap_or_else(|| ap::Looks::load(&dir));
    let mut name: String = ui.data(|d| d.get_temp(id.with("name"))).unwrap_or_default();
    let mut dirty = false;
    group(
        ui,
        "Saved looks",
        "Keep a look for studying, meetings or drawing, and switch with one click. A look is everything on this page and the splash screen.",
        |ui| {
            row(ui, true, crate::i18n::say("Save this look as"), |ui| {
                let ready = !name.trim().is_empty();
                let save = ui.add_enabled_ui(ready, |ui| {
                    super::widgets::action_button(ui, None, crate::i18n::say("Save"), false)
                });
                if save.inner.clicked() {
                    looks.put(&name, a.clone());
                    name.clear();
                    dirty = true;
                }
                ui.add(
                    crate::ui::theme::line_edit(&mut name)
                        .desired_width(204.0)
                        .hint_text(crate::i18n::say("Study, Meeting, Drawing\u{2026}")),
                );
            });
            let items: Vec<String> = looks.items.iter().map(|(n, _)| n.clone()).collect();
            for n in items {
                row(ui, false, &n, |ui| {
                    if super::widgets::action_button(ui, None, crate::i18n::say("Delete"), false)
                        .clicked()
                    {
                        looks.remove(&n);
                        dirty = true;
                    }
                    if super::widgets::action_button(ui, None, crate::i18n::say("Apply"), false)
                        .clicked()
                        && let Some(l) = looks.get(&n)
                    {
                        *a = l;
                        app.notify(crate::i18n::fill("Look “{n}” applied ✓", &[&n]));
                    }
                });
            }
            row(ui, false, crate::i18n::say("Share"), |ui| {
                if super::widgets::action_button(ui, None, crate::i18n::say("Import"), false)
                    .clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter(crate::i18n::say("NoteTypeSys look"), &["json"])
                        .pick_file()
                {
                    match std::fs::read_to_string(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|t| Appearance::from_json(&t))
                    {
                        Ok(l) => {
                            *a = l;
                            app.notify("Look imported \u{2713}");
                        }
                        Err(e) => app.notify(crate::i18n::fill("Could not import: {e}", &[&e])),
                    }
                }
                if super::widgets::action_button(ui, None, crate::i18n::say("Export"), false)
                    .clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_file_name("my-look.json")
                        .save_file()
                {
                    let json = a.to_json();
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        if let Err(e) = std::fs::write(&p, json) {
                            log_warn!("export", "Look export failed for {}: {e}", p.display());
                        } else {
                            log_info!("export", "Exported appearance look to {}", p.display());
                        }
                    });
                    app.notify("Exporting look\u{2026}");
                }
            });
            row(ui, false, crate::i18n::say("Original look"), |ui| {
                if super::nsm::hold_button(
                    ui,
                    egui::Id::unique("look_hold_reset"),
                    crate::i18n::say("Hold to reset look"),
                    super::theme::token_color(super::theme::design_palette().danger),
                ) {
                    *a = Appearance::default();
                    app.notify("Reset to default NoteTypeSys look");
                }
            });
        },
    );
    if dirty {
        let _ = looks.save(&dir);
    }
    ui.data_mut(|d| {
        d.insert_temp(id, looks);
        d.insert_temp(id.with("name"), name);
    });
}

/// Live miniature preview of the launch splash card inside Settings > Splash screen.
fn splash_mini_preview(ui: &mut Ui, s: &ap::SplashLook) {
    let w = ui.available_width().min(420.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 168.0), egui::Sense::hover());
    let card = egui::Rect::from_center_size(rect.center(), egui::vec2(w.min(280.0), 152.0));
    let rad = (s.corner * 0.35).min(30.0);
    let top = rgb(s.background);
    let bottom = rgb(s.background_foot.unwrap_or(s.background));
    let accent = s.accent.map(rgb).unwrap_or_else(accent_color);
    let title_col = rgb(s.title_color);
    let p = ui.painter();
    p.rect_filled(card, rad, top);
    if bottom != top {
        let mut mesh = egui::Mesh::default();
        let r = card;
        mesh.colored_vertex(r.left_top(), top);
        mesh.colored_vertex(r.right_top(), top);
        mesh.colored_vertex(r.right_bottom(), bottom);
        mesh.colored_vertex(r.left_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.with_clip_rect(card).add(mesh);
    }
    p.rect_stroke(
        card,
        rad,
        egui::Stroke::new(1.2_f32, accent.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    if s.show_glow {
        p.circle_filled(
            egui::Pos2::new(card.center().x, card.center().y - 26.0),
            32.0,
            accent.gamma_multiply(0.28),
        );
    }
    crate::brand::paint_emblem(
        p,
        egui::Rect::from_center_size(
            egui::Pos2::new(card.center().x, card.center().y - 26.0),
            egui::vec2(46.0, 46.0),
        ),
        crate::ui::theme::accent_color(),
    );
    if !s.title.is_empty() {
        p.text(
            egui::Pos2::new(card.center().x, card.center().y + 16.0),
            egui::Align2::CENTER_CENTER,
            &s.title,
            egui::FontId::new(17.0, super::theme::semibold_family()),
            title_col,
        );
    }
    if !s.tagline.is_empty() {
        p.text(
            egui::Pos2::new(card.center().x, card.center().y + 34.0),
            egui::Align2::CENTER_CENTER,
            &s.tagline,
            egui::FontId::proportional(10.0),
            title_col.gamma_multiply(0.7),
        );
    }
    if s.show_progress {
        let bar = egui::Rect::from_center_size(
            egui::Pos2::new(card.center().x, card.center().y + 50.0),
            egui::vec2(72.0, 3.0),
        );
        p.rect_filled(bar, 2.0, title_col.gamma_multiply(0.22));
        p.rect_filled(
            egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * 0.65, 3.0)),
            2.0,
            accent,
        );
    }
    if s.show_version {
        p.text(
            egui::Pos2::new(card.center().x, card.bottom() - 10.0),
            egui::Align2::CENTER_CENTER,
            crate::brand::APP_VERSION,
            egui::FontId::proportional(9.0),
            title_col.gamma_multiply(0.55),
        );
    }
}

/// Settings > Appearance > Splash screen.
pub fn splash_page(ui: &mut Ui, app: &mut crate::ui::state::NoteSysApp) {
    let mut a = ap::get();
    let before = a.clone();
    let s = &mut a.splash;

    splash_mini_preview(ui, s);

    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Preview"), |ui| {
            if super::widgets::action_button(
                ui,
                Some(super::icons::IconKind::Present),
                crate::i18n::say("Play"),
                true,
            )
            .clicked()
            {
                app.overlays_ui.settings_open = false;
                app.started = std::time::Instant::now();
            }
        });
        row(ui, false, crate::i18n::say("Style"), |ui| {
            segmented(
                ui,
                &mut s.style,
                &[
                    (ap::SplashStyle::Morph, crate::i18n::say("Grow")),
                    (ap::SplashStyle::Fade, crate::i18n::say("Fade")),
                    (ap::SplashStyle::None, "None"),
                ],
            )
        });
        row(ui, false, crate::i18n::say("Speed"), |ui| {
            segmented(
                ui,
                &mut s.timing,
                &[
                    (ap::SplashTiming::Snappy, crate::i18n::say("Snappy")),
                    (ap::SplashTiming::Default, crate::i18n::say("Default")),
                    (ap::SplashTiming::Slow, crate::i18n::say("Slow")),
                ],
            )
        });
    });

    group(
        ui,
        "Presets",
        "Start from one and change what you like.",
        |ui| {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for n in ap::SplashLook::PRESETS {
                    if super::widgets::action_button(ui, None, n, false).clicked()
                        && let Some(p) = ap::SplashLook::preset(n)
                    {
                        let (style, timing) = (s.style, s.timing);
                        *s = ap::SplashLook { style, timing, ..p };
                    }
                }
            });
            ui.add_space(8.0);
        },
    );

    group(ui, "Colours", "", |ui| {
        row(ui, true, crate::i18n::say("Background"), |ui| {
            colour_edit(ui, &mut s.background);
        });
        row(ui, false, crate::i18n::say("Gradient to"), |ui| {
            optional_colour(ui, &mut s.background_foot, [20, 24, 48]);
        });
        row(
            ui,
            false,
            crate::i18n::say("Accent (glow, edge, bar)"),
            |ui| {
                optional_colour(ui, &mut s.accent, [10, 132, 255]);
                if s.accent.is_none() {
                    ui.label(
                        RichText::new(crate::i18n::say("follows the app accent"))
                            .size(12.0)
                            .color(text_muted()),
                    );
                }
            },
        );
        row(ui, false, crate::i18n::say("Text"), |ui| {
            colour_edit(ui, &mut s.title_color);
        });
    });

    group(
        ui,
        "Text and icon",
        "A long line is shortened to fit the card.",
        |ui| {
            row(ui, true, crate::i18n::say("Title"), |ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut s.title)
                        .desired_width(220.0)
                        .char_limit(40),
                );
            });
            row(ui, false, crate::i18n::say("Tagline"), |ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut s.tagline)
                        .desired_width(220.0)
                        .char_limit(80),
                );
            });
            row(ui, false, crate::i18n::say("Show the version"), |ui| {
                switch(ui, &mut s.show_version);
            });
            row(ui, false, crate::i18n::say("Show the progress bar"), |ui| {
                switch(ui, &mut s.show_progress);
            });
            row(ui, false, crate::i18n::say("Glow behind the icon"), |ui| {
                switch(ui, &mut s.show_glow);
            });
            row(
                ui,
                false,
                crate::i18n::say("Icon lands in the title bar"),
                |ui| {
                    switch(ui, &mut s.icon_to_title_bar);
                },
            );
            slider_row(
                ui,
                false,
                crate::i18n::say("Card corners"),
                &mut s.corner,
                0.0..=90.0,
                " pt",
                1.0,
            );
        },
    );

    group(ui, "", "", |ui| {
        row(ui, true, crate::i18n::say("Original splash screen"), |ui| {
            if super::widgets::action_button(ui, None, crate::i18n::say("Reset"), false).clicked() {
                *s = ap::SplashLook::default();
            }
        });
    });
    let _ = rgb;

    if a != before {
        ap::set(a);
    }

    // Kokonut Unsaved-Changes Bar connected to real Appearance session baseline
    let base_id = egui::Id::unique("look_page_session_baseline");
    let baseline = ui.ctx().data_mut(|d| {
        if let Some(b) = d.get_temp::<Appearance>(base_id) {
            b
        } else {
            d.insert_temp(base_id, before.clone());
            before.clone()
        }
    });
    let current = ap::get();
    let changed_fields = usize::from(current != baseline);
    if let Some(save) = super::nsm::unsaved_bar(ui, "look_unsaved_bar", changed_fields) {
        if save {
            ui.ctx().data_mut(|d| d.insert_temp(base_id, current));
            app.notify("Appearance saved");
        } else {
            ap::set(baseline);
            app.notify("Reverted appearance changes");
        }
    }
}
