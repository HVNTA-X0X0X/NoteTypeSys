//! The pages of Settings that belong to no other part of the app.

use crate::ui::spoken::Tip as _;
use egui::{Color32, Pos2, Sense, Stroke, Ui, Vec2};

use super::SettingsPage;
use crate::appearance;
use crate::engine::autocorrect::{self, CheckLevel, EnglishVariant};
use crate::engine::smoothing::SmoothLevel;
use crate::engine::smoothing_core::WritingFeel;
use crate::engine::windows_hello;
use crate::i18n::{self, Key, t};
use crate::ui::icons::IconKind;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use crate::ui::widgets::{
    LiquidSlider, action_button, action_button_colored, check_row, check_row_value, dropdown_sized,
    group, nav_row, row, switch, value,
};
use crate::ui::{magic_ui, nsm};

// ---- Appearance ----

const ACCENTS: [([u8; 3], &str); 8] = [
    ([0, 122, 255], "Blue"),
    ([88, 86, 214], "Indigo"),
    ([175, 82, 222], "Purple"),
    ([255, 45, 85], "Pink"),
    ([255, 94, 58], "Coral"),
    ([255, 149, 0], "Amber"),
    ([52, 199, 89], "Green"),
    ([0, 180, 216], "Teal"),
];

pub(super) fn appearance(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "Theme",
        "Automatic follows Windows. Your pages keep their own paper colour in every mode.",
        |ui| {
            row(ui, true, crate::i18n::say("Interface"), |ui| {
                theme_mode(ui, app)
            });
            row(ui, false, crate::i18n::say("Interface size"), |ui| {
                interface_size(ui, app)
            });
            if nav_row(
                ui,
                false,
                SettingsPage::Look.title(),
                crate::i18n::say("Liquid Glass, colours, motion"),
            ) {
                app.overlays_ui.settings_page = SettingsPage::Look;
            }
            if nav_row(ui, false, SettingsPage::SplashScreen.title(), "") {
                app.overlays_ui.settings_page = SettingsPage::SplashScreen;
            }
        },
    );
    group(
        ui,
        "Accent",
        "Buttons, switches and what is selected. The colours of your ink never change.",
        |ui| {
            row(ui, true, crate::i18n::say("Accent colour"), |ui| {
                ui.color_edit_button_srgb(&mut app.tools.accent_color)
                    .tip("Choose any colour");
                // The row runs from right to left.
                for (rgb, name) in ACCENTS.into_iter().rev() {
                    let name = crate::i18n::say(name);
                    swatch(ui, app, rgb, name);
                }
                if let Some(windows) = app.os_accent_cached {
                    swatch(ui, app, windows, crate::i18n::say("Same as Windows"));
                }
            });
            row(ui, false, crate::i18n::say("Vibrancy"), |ui| {
                reset(ui, &mut app.tools.vibrancy, 1.0);
                ui.add(LiquidSlider::new(&mut app.tools.vibrancy, 0.4..=2.0).fixed_decimals(1));
            });
        },
    );
    group(ui, "Text", "", |ui| {
        font_axis(
            ui,
            app,
            true,
            crate::i18n::say("Text weight"),
            300.0..=600.0,
            |look| &mut look.text_weight,
        );
        font_axis(
            ui,
            app,
            false,
            crate::i18n::say("Letter roundness"),
            0.0..=100.0,
            |look| &mut look.letter_roundness,
        );
        easy_reading(ui, app);
    });
    group(
        ui,
        "Power",
        "No glass, no blur and only short fades. The battery lasts longer.",
        |ui| {
            row(ui, true, crate::i18n::say("Low power"), |ui| {
                if switch(ui, &mut app.tools.low_power).changed() {
                    crate::perf::set_low_power(app.tools.low_power);
                    app.ink_cache.clear();
                }
            });
        },
    );
}

fn theme_mode(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut mode = app.tools.theme_mode;
    let modes = [
        (0, t(Key::Automatic)),
        (1, t(Key::Light)),
        (2, t(Key::Dark)),
    ];
    if !nsm::button_group(ui, "settings_theme_group", &mut mode, &modes) {
        return;
    }
    let dark = match mode {
        1 => false,
        2 => true,
        _ => app.os_dark,
    };
    if dark == is_dark() {
        app.tools.theme_mode = mode;
    } else {
        let at = ui.ctx().pointer_interact_pos();
        let at = at.unwrap_or_else(|| ui.min_rect().center());
        magic_ui::request_animated_theme_toggle(ui.ctx(), at, mode);
    }
}

fn swatch(ui: &mut Ui, app: &mut NoteSysApp, rgb: [u8; 3], name: &str) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let [r, g, b] = rgb;
    ui.painter()
        .circle_filled(rect.center(), 8.0, Color32::from_rgb(r, g, b));
    if app.tools.accent_color == rgb {
        let ring = Stroke::new(1.5_f32, text_primary());
        ui.painter().circle_stroke(rect.center(), 10.0, ring);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if response.tip(name).clicked() {
        app.tools.accent_color = rgb;
    }
}

/// A way back to `to`, only while there is one to go.
fn reset(ui: &mut Ui, current: &mut f32, to: f32) {
    if (*current - to).abs() > 0.01
        && nsm::icon_button(
            ui,
            "reset",
            IconKind::Undo,
            false,
            nsm::ButtonSize::Sm,
            crate::i18n::say("Back to the original"),
        )
        .clicked()
    {
        *current = to;
    }
}

/// A slider that takes effect when it is let go. Where everything changes, it would move under the
/// pointer, or have to draw every letter again and again.
fn late_slider(
    ui: &mut Ui,
    now: f32,
    slider: impl Fn(&mut f32) -> LiquidSlider<'_, f32>,
) -> Option<f32> {
    let draft = ui.scope_id().with("draft");
    let mut value = ui.data(|d| d.get_temp(draft)).unwrap_or(now);
    let response = ui.add(slider(&mut value));
    if response.dragged() {
        ui.data_mut(|d| d.insert_temp(draft, value));
        return None;
    }
    if response.drag_stopped() || response.changed() {
        ui.data_mut(|d| d.remove::<f32>(draft));
        return Some(value);
    }
    None
}

fn interface_size(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut percent = app.tools.ui_scale * 100.0;
    reset(ui, &mut percent, 100.0);
    let chosen = late_slider(ui, percent, |v| {
        LiquidSlider::new(v, 85.0..=200.0)
            .step_by(5.0)
            .fixed_decimals(0)
            .suffix(" %")
    });
    let scale = chosen.unwrap_or(percent) / 100.0;
    if (scale - app.tools.ui_scale).abs() > 0.001 {
        app.tools.ui_scale = scale;
        appearance::update(|look| look.ui_scale = scale);
    }
}

/// A slider along one of the axes of the interface font.
fn font_axis(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    first: bool,
    label: &str,
    range: std::ops::RangeInclusive<f32>,
    axis: fn(&mut appearance::Appearance) -> &mut f32,
) {
    row(ui, first, label, |ui| {
        let mut look = appearance::get();
        let now = *axis(&mut look);
        let chosen = late_slider(ui, now, |v| {
            LiquidSlider::new(v, range.clone()).fixed_decimals(0)
        });
        if let Some(value) = chosen {
            *axis(&mut look) = value;
            appearance::set(look);
            ui.ctx().set_fonts(base_font_definitions());
            app.font_book.reset();
            crate::ui::canvas::clear_canvas_caches();
        }
    });
}

fn easy_reading(ui: &mut Ui, app: &mut NoteSysApp) {
    row(
        ui,
        false,
        crate::i18n::say("Easier to read (dyslexia)"),
        |ui| {
            let mut look = appearance::get();
            if switch(ui, &mut look.easy_reading).changed() {
                appearance::set(look);
                ui.ctx().set_fonts(base_font_definitions());
                app.font_book.reset();
                crate::ui::canvas::clear_canvas_caches();
            }
        },
    );
}

// ---- Pen & touch ----

pub(super) fn pen(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::engine::input::PressureCurve as Curve;
    use crate::engine::pen_types::WritingHand as Hand;

    group(
        ui,
        "Pen",
        "When only the pen writes, fingers scroll and zoom and never leave a mark.",
        |ui| {
            row(ui, true, crate::i18n::say("Only the pen writes"), |ui| {
                switch(ui, &mut app.tools.strict_palm_rejection);
            });
            row(ui, false, crate::i18n::say("Pressure sensitivity"), |ui| {
                switch(ui, &mut app.tools.pressure_enabled);
            });
            row(ui, false, crate::i18n::say("Pressure curve"), |ui| {
                let curves = [
                    (Curve::Linear, "Linear"),
                    (Curve::Soft, crate::i18n::say("Soft")),
                    (Curve::Firm, crate::i18n::say("Firm")),
                    (Curve::Exponential, crate::i18n::say("Wide")),
                    (Curve::Custom, crate::i18n::say("Custom")),
                ];
                nsm::button_group(
                    ui,
                    "set_pressure_curve",
                    &mut app.tools.pressure_curve,
                    &curves,
                );
            });
            let found = if app.pen_input.session.native_seen {
                crate::i18n::say("Pen found")
            } else {
                ""
            };
            if nav_row(ui, false, SettingsPage::Calibration.title(), found) {
                app.overlays_ui.settings_page = SettingsPage::Calibration;
            }
        },
    );
    group(
        ui,
        "Writing feel",
        "How a shaky hand is steadied while you write. Grey is the hand, and the colour is what lands on the page.",
        |ui| {
            row(ui, true, crate::i18n::say("Feel"), |ui| {
                let feels = [
                    (WritingFeel::Balanced, crate::i18n::say("Balanced")),
                    (WritingFeel::ArithmeticMean, crate::i18n::say("Mean")),
                    (WritingFeel::SpringMass, crate::i18n::say("Spring")),
                    (WritingFeel::CubicSpline, "Spline"),
                    (WritingFeel::MidpointBezier, crate::i18n::say("Midpoint")),
                    (WritingFeel::Direct, crate::i18n::say("Direct")),
                ];
                if nsm::button_group(ui, "set_writing_feel", &mut app.tools.writing_feel, &feels) {
                    let midpoint = app.tools.writing_feel == WritingFeel::MidpointBezier;
                    crate::engine::smoothing_core::set_midpoint_bezier_mode(midpoint);
                    crate::engine::smoothing::stroke_cache_clear();
                }
            });
            feel_preview(ui, app.tools.writing_feel, app.tools.pen_stabilization);
        },
    );
    group(
        ui,
        "Palm",
        "A resting hand is told from a finger by its size, its place next to the pen and its timing.",
        |ui| {
            row(ui, true, crate::i18n::say("Sensitivity"), |ui| {
                let levels = [
                    (0u8, crate::i18n::say("Low")),
                    (1, crate::i18n::say("Medium")),
                    (2, crate::i18n::say("High")),
                ];
                app.tools.palm_sensitivity = app.tools.palm_sensitivity.min(2);
                nsm::button_group(ui, "set_palm", &mut app.tools.palm_sensitivity, &levels);
            });
            row(ui, false, crate::i18n::say("Writing hand"), |ui| {
                let hands = [
                    (Hand::Right, crate::i18n::say("Right")),
                    (Hand::Left, crate::i18n::say("Left")),
                    (Hand::RightHook, crate::i18n::say("Right, hooked")),
                    (Hand::LeftHook, crate::i18n::say("Left, hooked")),
                ];
                nsm::button_group(ui, "set_writing_hand", &mut app.tools.writing_hand, &hands);
            });
            row(
                ui,
                false,
                crate::i18n::say("Ignore touch after writing for"),
                |ui| {
                    let slider = LiquidSlider::new(&mut app.tools.palm_window_s, 0.0..=1.5);
                    ui.add(slider.fixed_decimals(1).suffix(" s"));
                },
            );
        },
    );
    group(ui, "Fingers", "", |ui| {
        row(ui, true, crate::i18n::say("Scroll with one finger"), |ui| {
            switch(ui, &mut app.tools.finger_pans);
        });
        row(
            ui,
            false,
            crate::i18n::say("Tap with two fingers to undo, three to redo"),
            |ui| {
                switch(ui, &mut app.tools.tap_gestures);
            },
        );
    });
}

/// The same shaky line, as the hand draws it and as the chosen feel does.
fn feel_preview(ui: &mut Ui, feel: WritingFeel, steady: f32) {
    use crate::engine::smoothing_core::{FeelState, feel_step};
    use crate::model::ink::StrokeSample;

    const POINTS: u64 = 90;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::hover());
    ui.painter()
        .rect_filled(rect.shrink2(Vec2::new(0.0, 8.0)), 8.0, fill_soft());
    let hand = (0..POINTS).map(|i| {
        let along = i as f32 / (POINTS - 1) as f32;
        let slow = ((i * 7919) % 13) as f32 - 6.0;
        let fast = ((i * 104_729) % 7) as f32 - 3.0;
        StrokeSample {
            x: along * 100.0,
            y: 18.0 + (along * std::f32::consts::TAU * 1.5).sin() * 8.0 + slow * 0.55 + fast * 0.4,
            pressure: 0.7,
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_ms: i * 8,
            twist: 0.0,
        }
    });
    let hand: Vec<StrokeSample> = hand.collect();
    let mut page = vec![hand[0]];
    let mut state = FeelState::default();
    for sample in &hand[1..] {
        let last = *page.last().unwrap_or(sample);
        page.push(feel_step(feel, &mut state, &last, sample, steady));
    }
    let place = |s: &StrokeSample| {
        let x = rect.left() + 16.0 + s.x / 100.0 * (rect.width() - 32.0);
        Pos2::new(x, rect.top() + 14.0 + s.y * 1.6)
    };
    let line = |samples: &[StrokeSample], stroke: Stroke| {
        ui.painter().add(egui::Shape::line(
            samples.iter().map(place).collect(),
            stroke,
        ));
    };
    line(
        &hand,
        Stroke::new(1.0_f32, text_muted().gamma_multiply(0.7)),
    );
    line(&page, Stroke::new(2.2_f32, accent_color()));
}

// ---- Editing ----

fn date_and_time(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::i18n::when;
    let automatic = crate::i18n::say("Automatic");
    let dates = when::DateStyle::ALL.map(|s| {
        let example = match s {
            when::DateStyle::Automatic => automatic.to_owned(),
            s => when::date_example(s),
        };
        (s, example)
    });
    let times = when::TimeStyle::ALL.map(|s| {
        let example = match s {
            when::TimeStyle::Automatic => automatic.to_owned(),
            s => when::time_example(s),
        };
        (s, example)
    });
    fn pick<T: PartialEq + Copy>(
        ui: &mut Ui,
        id: &str,
        value: &mut T,
        items: &[(T, String)],
    ) -> bool {
        let items: Vec<(T, &str)> = items.iter().map(|(v, l)| (*v, l.as_str())).collect();
        let now = items.iter().find(|i| i.0 == *value).map_or("", |i| i.1);
        dropdown_sized(ui, id, now, value, &items, 230.0)
    }
    group(ui, "Date and time", "", |ui| {
        let mut changed = false;
        row(ui, true, crate::i18n::say("Date format"), |ui| {
            changed |= pick(ui, "set_date_style", &mut app.tools.date_style, &dates);
        });
        row(ui, false, crate::i18n::say("Time format"), |ui| {
            changed |= pick(ui, "set_time_style", &mut app.tools.time_style, &times);
        });
        if changed {
            when::choose(app.tools.date_style, app.tools.time_style);
        }
    });
}

pub(super) fn editing(ui: &mut Ui, app: &mut NoteSysApp) {
    group(ui, "When opening", "", |ui| {
        row(ui, true, crate::i18n::say("Start with"), |ui| {
            let choice = &mut app.tools.start_with;
            let label = crate::i18n::say(choice.label());
            dropdown_sized(
                ui,
                "set_start_with",
                label,
                choice,
                &crate::prefs::StartWith::ALL,
                230.0,
            );
        });
        row(
            ui,
            false,
            crate::i18n::say("Open documents in new tabs"),
            |ui| {
                switch(ui, &mut app.tools.open_docs_as_tabs);
            },
        );
        row(
            ui,
            false,
            crate::i18n::say("Open what was just imported"),
            |ui| {
                switch(ui, &mut app.tools.auto_open_imported);
            },
        );
    });
    crate::ui::storage_page::with_windows(ui, app);
    date_and_time(ui, app);
    group(ui, "Pages", "", |ui| {
        row(ui, true, crate::i18n::say("Scroll"), |ui| {
            let ways = [
                (false, crate::i18n::say("Up and down")),
                (true, crate::i18n::say("Sideways")),
            ];
            nsm::button_group(
                ui,
                "set_scroll_dir",
                &mut app.tools.default_scroll_horizontal,
                &ways,
            );
        });
        row(
            ui,
            false,
            crate::i18n::say("Pull at the end to add a page"),
            |ui| {
                switch(ui, &mut app.tools.pull_to_add_page);
            },
        );
        row(ui, false, crate::i18n::say("Page numbers"), |ui| {
            switch(ui, &mut app.tools.show_page_number);
        });
        row(
            ui,
            false,
            crate::i18n::say("Move the zoom window along as you write"),
            |ui| {
                switch(ui, &mut app.tools.zoom_auto_advance);
            },
        );
        row(ui, false, crate::i18n::say("Vim keys"), |ui| {
            switch(ui, &mut app.tools.vim_keys);
        });
        row(
            ui,
            false,
            crate::i18n::say("Time in front of new journal lines"),
            |ui| {
                if switch(ui, &mut app.knowledge_space.journal_times).changed() {
                    app.knowledge_space.dirty = true;
                }
            },
        );
    });
    group(ui, "Ink", "", |ui| {
        row(ui, true, crate::i18n::say("Ink smoothing"), |ui| {
            let levels = [
                (SmoothLevel::None, crate::i18n::say("Off")),
                (SmoothLevel::Subtle, crate::i18n::say("Low")),
                (SmoothLevel::Medium, crate::i18n::say("Medium")),
                (SmoothLevel::High, crate::i18n::say("High")),
            ];
            nsm::button_group(ui, "set_ink_smooth", &mut app.tools.ink_smoothing, &levels);
        });
        row(
            ui,
            false,
            crate::i18n::say("Hold still to straighten a shape"),
            |ui| {
                switch(ui, &mut app.tools.draw_and_hold);
            },
        );
        if app.tools.draw_and_hold {
            row(ui, false, crate::i18n::say("Hold for"), |ui| {
                let slider = LiquidSlider::new(&mut app.tools.hold_snap_ms, 250..=900);
                ui.add(slider.suffix(" ms"));
            });
        }
        row(
            ui,
            false,
            crate::i18n::say("Circle something to select it"),
            |ui| {
                switch(ui, &mut app.tools.circle_to_lasso);
            },
        );
        row(
            ui,
            false,
            crate::i18n::say("Show the tip before the pen touches"),
            |ui| {
                switch(ui, &mut app.tools.show_hover_preview);
            },
        );
        row(
            ui,
            false,
            crate::i18n::say("Answer sums after an equals sign"),
            |ui| {
                switch(ui, &mut app.tools.math_inline);
            },
        );
    });
    group(ui, "Toolbar", "", |ui| {
        let sides = [
            (false, crate::i18n::say("Left")),
            (true, crate::i18n::say("Right")),
        ];
        row(ui, true, crate::i18n::say("Undo and redo"), |ui| {
            nsm::button_group(ui, "set_undo_pos", &mut app.tools.undo_redo_right, &sides);
        });
        row(ui, false, crate::i18n::say("Sidebar"), |ui| {
            nsm::button_group(
                ui,
                "set_sidebar_pos",
                &mut app.split_ui.sidebar_right,
                &sides,
            );
        });
        if nav_row(ui, false, crate::i18n::say("Keyboard shortcuts"), "") {
            app.overlays_ui.settings_open = false;
            crate::ui::shortcuts::open(ui.ctx());
        }
    });
    group(
        ui,
        "Spelling",
        "Checked on this computer, in English.",
        spelling,
    );
    group(ui, "Language", "", |ui| {
        let now = i18n::active().native_name();
        if nav_row(ui, true, SettingsPage::AppLanguage.title(), now) {
            app.overlays_ui.settings_page = SettingsPage::AppLanguage;
        }
        let reads = app.tools.recognition_language.clone();
        if nav_row(ui, false, SettingsPage::Handwriting.title(), &reads) {
            app.overlays_ui.settings_page = SettingsPage::Handwriting;
        }
    });
    #[cfg(debug_assertions)]
    group(
        ui,
        "Developer",
        "Only in debug builds: fills the library with extreme data.",
        |ui| {
            row(ui, true, crate::i18n::say("Worst library"), |ui| {
                switch(ui, &mut app.library_ui.stress);
            });
        },
    );
}

fn spelling(ui: &mut Ui) {
    let before = autocorrect::global_options();
    let mut now = before;
    row(ui, true, crate::i18n::say("Correct while typing"), |ui| {
        switch(ui, &mut now.enabled);
    });
    row(ui, false, crate::i18n::say("English"), |ui| {
        let kinds = [
            (EnglishVariant::Us, crate::i18n::say("American")),
            (EnglishVariant::Uk, crate::i18n::say("British")),
        ];
        nsm::button_group(ui, "set_ac_variant", &mut now.variant, &kinds);
    });
    row(ui, false, crate::i18n::say("Corrects"), |ui| {
        let levels = [
            (CheckLevel::Light, crate::i18n::say("Little")),
            (CheckLevel::Standard, "Standard"),
            (CheckLevel::Thorough, crate::i18n::say("A lot")),
        ];
        nsm::button_group(ui, "set_ac_level", &mut now.level, &levels);
    });
    row(
        ui,
        false,
        crate::i18n::say("Keep lines that start in lowercase"),
        |ui| {
            switch(ui, &mut now.casual);
        },
    );
    if now != before {
        autocorrect::set_global_options(now);
    }
}

pub(super) fn app_language(ui: &mut Ui, app: &mut NoteSysApp) {
    app.wide_glyphs_dirty = true;
    let now = i18n::active();
    let id = ui.scope_id().with("filter");
    let mut filter: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(
            line_edit(&mut filter)
                .hint_text(t(Key::Search))
                .desired_width(240.0),
        );
        let example = [
            now.format_date_short(2026, 3, 4),
            now.format_decimal(1234.5, 2),
        ];
        value(ui, &example.join("  \u{b7}  "));
    });
    let wanted = filter.trim().to_ascii_lowercase();
    let shown = |name: &str| wanted.is_empty() || nsm::contains_ascii_ci(name, &wanted);
    let mut chosen = None;
    group(ui, "", "", |ui| {
        let system = i18n::system_locale().native_name();
        let automatic = format!("{} \u{2013} {system}", t(Key::Automatic));
        if check_row(ui, true, &automatic, app.tools.app_language.is_none()) {
            chosen = Some(None);
        }
        for locale in i18n::Locale::ALL {
            let code = locale.bcp47();
            if shown(locale.native_name()) || shown(code) {
                // Apart from each other, since some of these are written from right to left.
                let (name, english) = locale
                    .native_name()
                    .split_once(" \u{b7} ")
                    .unwrap_or((locale.native_name(), code));
                let on = app.tools.app_language.as_deref() == Some(code);
                if check_row_value(ui, false, name, english, on) {
                    chosen = Some(Some(code));
                }
            }
        }
    });
    if let Some(code) = chosen {
        app.tools.app_language = code.map(str::to_owned);
        crate::starting::speak(code);
        if i18n::active().needs_wide_fonts() {
            super::super::theme::forget_wide_glyphs();
            app.wide_glyphs_dirty = true;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, filter));
}

// ---- Backup ----

pub(super) fn backup(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "Library",
        "One ZIP file with all your notebooks and folders.",
        |ui| {
            row(ui, true, crate::i18n::say("Back up now"), |ui| {
                if action_button(ui, None, crate::i18n::say("Save\u{2026}"), false).clicked() {
                    app.backup_library_dialog();
                }
            });
            row(ui, false, crate::i18n::say("Restore from a backup"), |ui| {
                if action_button(ui, None, crate::i18n::say("Choose\u{2026}"), false).clicked() {
                    app.restore_library_dialog();
                }
            });
        },
    );
    let folder = app.export_backup.backup_folder.clone();
    let about = crate::i18n::say(
        "Once a day, if something has changed. In a folder that is synced, the backup is on your other devices too.",
    );
    group(ui, "Automatic backup", about, |ui| {
        row(ui, true, crate::i18n::say("Folder for backups"), |ui| {
            let label = if folder.is_some() {
                "Change\u{2026}"
            } else {
                "Choose\u{2026}"
            };
            if folder.is_some()
                && action_button(ui, None, crate::i18n::say("Turn off"), false).clicked()
            {
                app.set_backup_folder(None);
            }
            if action_button(ui, None, label, false).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                app.set_backup_folder(Some(path));
            }
            value(
                ui,
                &folder.map_or(crate::i18n::say("Off").into(), |f| f.display().to_string()),
            );
        });
    });
    group(ui, "Workspaces", "", |ui| {
        let names = app.library.workspaces.clone();
        for (i, name) in names.iter().enumerate() {
            check_row(ui, i == 0, name, *name == app.library.active_workspace);
        }
        row(
            ui,
            names.is_empty(),
            crate::i18n::say("New workspace"),
            |ui| {
                let name = app.library_ui.new_workspace_name.trim().to_owned();
                let ready = !name.is_empty() && !names.contains(&name);
                let add = ui.add_enabled_ui(ready, |ui| {
                    action_button(ui, None, crate::i18n::say("Add"), false)
                });
                if add.inner.clicked() {
                    app.library.workspaces.push(name);
                    app.library_ui.new_workspace_name.clear();
                    app.persist_library();
                }
                let field = line_edit(&mut app.library_ui.new_workspace_name);
                ui.add(
                    field
                        .hint_text(crate::i18n::say("Name"))
                        .desired_width(160.0),
                );
            },
        );
    });
}

// ---- Privacy ----

#[derive(Clone, Copy, Default, PartialEq)]
enum Asks {
    #[default]
    Nothing,
    Change,
    Delete,
}

/// What is typed to change or delete the password. Gone when it is done or called off.
#[derive(Clone, Default)]
struct Typed {
    asks: Asks,
    old: zeroize::Zeroizing<String>,
    new: zeroize::Zeroizing<String>,
    again: zeroize::Zeroizing<String>,
    hint: String,
    problem: String,
}

pub(super) fn privacy(ui: &mut Ui, app: &mut NoteSysApp) {
    let before = app.master.privacy().clone();
    let mut now = before.clone();
    group(
        ui,
        "Locked notebooks",
        "They close and ask for the password again when you have not used them for this long.",
        |ui| {
            row(ui, true, crate::i18n::say("Lock after"), |ui| {
                let times = [
                    (0, crate::i18n::say("At once")),
                    (1, "1 min"),
                    (2, "2 min"),
                    (5, "5 min"),
                    (15, "15 min"),
                    (60, "1 h"),
                ];
                nsm::button_group(ui, "set_autolock", &mut now.auto_lock_minutes, &times);
            });
            row(
                ui,
                false,
                crate::i18n::say("Leave them out of the search"),
                |ui| {
                    switch(ui, &mut now.hide_locked_in_search);
                },
            );
            row(ui, false, crate::i18n::say("Blur their covers"), |ui| {
                switch(ui, &mut now.blur_locked_in_library);
            });
            if windows_hello::available() {
                row(
                    ui,
                    false,
                    crate::i18n::say("Open them with Windows Hello"),
                    |ui| {
                        switch(ui, &mut now.windows_hello);
                    },
                );
            }
        },
    );
    let parts = |p: &crate::model::masterlock::PrivacySettings| {
        (
            p.auto_lock_minutes,
            p.hide_locked_in_search,
            p.blur_locked_in_library,
            p.windows_hello,
        )
    };
    if now.windows_hello != before.windows_hello {
        if now.windows_hello {
            app.notify("Enter the password once more, the next time you open a locked notebook");
        } else {
            windows_hello::forget();
        }
    }
    if parts(&now) != parts(&before)
        && let Err(e) = app.master.set_privacy(now)
    {
        app.notify(e);
    }
    if app.master.is_set() {
        password(ui, app);
    } else {
        group(
            ui,
            "Password",
            "Choose Add lock in the menu of a notebook to make one.",
            |ui| {
                row(ui, true, crate::i18n::say("Password for notebooks"), |ui| {
                    value(ui, crate::i18n::say("None yet"))
                });
            },
        );
    }
}

fn password(ui: &mut Ui, app: &mut NoteSysApp) {
    let id = ui.scope_id().with("password");
    let mut typed: Typed = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let about = match typed.asks {
        _ if !typed.problem.is_empty() => typed.problem.clone(),
        Asks::Delete => crate::i18n::say("This takes the lock off every notebook.").into(),
        _ => crate::i18n::say("Nobody can recover a password that you forget.").into(),
    };
    let (mut go, mut cancel) = (false, false);
    group(ui, "Password", &about, |ui| {
        if typed.asks == Asks::Nothing {
            row(ui, true, crate::i18n::say("Password for notebooks"), |ui| {
                if action_button(ui, None, crate::i18n::say("Delete\u{2026}"), false).clicked() {
                    typed.asks = Asks::Delete;
                }
                if action_button(ui, None, crate::i18n::say("Change\u{2026}"), false).clicked() {
                    typed.asks = Asks::Change;
                }
            });
            return;
        }
        let field = |ui: &mut Ui, first: bool, label: &str, text: &mut String, secret: bool| {
            row(ui, first, label, |ui| {
                ui.add(line_edit(text).password(secret).desired_width(260.0));
            });
            if label == "New password" && !text.is_empty() {
                row(ui, false, "", |ui| {
                    crate::ui::password::meter(ui, text, 260.0)
                });
            }
        };
        field(
            ui,
            true,
            crate::i18n::say("Current password"),
            &mut typed.old,
            true,
        );
        let changes = typed.asks == Asks::Change;
        if changes {
            field(
                ui,
                false,
                crate::i18n::say("New password"),
                &mut typed.new,
                true,
            );
            field(
                ui,
                false,
                crate::i18n::say("Once more"),
                &mut typed.again,
                true,
            );
            field(ui, false, crate::i18n::say("Hint"), &mut typed.hint, false);
        }
        row(ui, false, "", |ui| {
            let label = if changes {
                crate::i18n::say("Change password")
            } else {
                crate::i18n::say("Delete password")
            };
            go = action_button_colored(ui, None, label, changes, !changes).clicked();
            cancel = action_button(ui, None, crate::i18n::say("Cancel"), false).clicked();
        });
    });
    if go {
        let done = settle(app, &typed);
        match done {
            Ok(said) => {
                app.notify(said);
                cancel = true;
            }
            Err(problem) => typed.problem = problem,
        }
    }
    if cancel {
        typed = Typed::default();
    }
    ui.data_mut(|d| d.insert_temp(id, typed));
}

fn settle(app: &mut NoteSysApp, typed: &Typed) -> Result<&'static str, String> {
    use crate::model::masterlock::{change_password_everywhere, delete_password_everywhere};

    windows_hello::forget();
    let paths = app.all_notebook_paths();
    let Typed {
        old,
        new,
        again,
        hint,
        ..
    } = typed;
    if typed.asks == Asks::Change {
        let failed = change_password_everywhere(&mut app.master, &paths, old, new, again, hint)?;
        return match failed.len() {
            0 => Ok(crate::i18n::say("Password changed")),
            n => Err(crate::i18n::fill(
                "{n} notebooks still have the old password.",
                &[&n],
            )),
        };
    }
    let failed = delete_password_everywhere(&mut app.master, &paths, old)?;
    if !failed.is_empty() {
        return Err(crate::i18n::fill(
            "{} notebooks could not be unlocked, so the password stays.",
            &[&failed.len()],
        ));
    }
    let ids: Vec<_> = app.library.notebooks.iter().map(|n| n.id).collect();
    for id in ids {
        app.refresh_lock_meta(id);
    }
    Ok(crate::i18n::say("Password deleted"))
}

// ---- Storage & speed ----

pub(super) fn storage(ui: &mut Ui, app: &mut NoteSysApp) {
    crate::ui::storage_page::updates(ui, app);
    crate::ui::storage_page::rows(ui, app);
    group(
        ui,
        "Storage",
        "Compacting packs notebooks as small as they get, and checks each one before it replaces the old file.",
        |ui| {
            row(
                ui,
                true,
                crate::i18n::say("Notebooks on this computer"),
                |ui| {
                    let bytes: u64 = app
                        .library
                        .notebooks
                        .iter()
                        .map(|n| n.file_size_bytes)
                        .sum();
                    let count = app.library.notebooks.len();
                    let word = if count == 1 {
                        crate::i18n::say("notebook")
                    } else {
                        crate::i18n::say("notebooks")
                    };
                    value(
                        ui,
                        &crate::i18n::fill(
                            "{} MB in {count} {word}",
                            &[
                                &format_args!("{:.1}", bytes as f64 / 1_048_576.0),
                                &count,
                                &word,
                            ],
                        ),
                    );
                },
            );
            row(ui, false, crate::i18n::say("Make them smaller"), |ui| {
                if action_button(ui, None, crate::i18n::say("Compact"), false).clicked() {
                    compact(app);
                }
            });
            row(
                ui,
                false,
                crate::i18n::say("Previews and pictures of pages"),
                |ui| {
                    if action_button(ui, None, crate::i18n::say("Clear"), false).clicked() {
                        app.lib_thumbs.clear();
                        app.ink_cache.clear();
                        app.trim_memory_caches(ui.ctx(), true);
                        app.notify("Cleared. They are made again when you need them.");
                    }
                },
            );
        },
    );
    crate::ui::storage_page::safe_mode(ui, app);
    group(
        ui,
        "Speed",
        "Pages with hundreds of strokes are kept as pictures, so that writing and scrolling stay smooth.",
        |ui| {
            row(ui, true, crate::i18n::say("Fast ink on full pages"), |ui| {
                if switch(ui, &mut app.ink_cache.enabled).changed() && !app.ink_cache.enabled {
                    app.ink_cache.clear();
                }
            });
            row(ui, false, crate::i18n::say("Saving takes"), |ui| {
                let times = app.save_log.iter().map(|d| d.as_secs_f32() * 1000.0);
                let (count, sum) = times.fold((0, 0.0), |(n, sum), ms| (n + 1, sum + ms));
                let text = match count {
                    0 => crate::i18n::say("Nothing saved since the start").to_owned(),
                    n => crate::i18n::fill(
                        "{} ms on average",
                        &[&format_args!("{:.0}", sum / n as f32)],
                    ),
                };
                value(ui, &text);
            });
        },
    );
}

fn compact(app: &mut NoteSysApp) {
    if app.saver.any_busy() {
        app.notify("A notebook is being saved. Try again in a moment.");
        return;
    }
    let done = crate::model::archive::compact_all_notebooks();
    if done.files_compacted == 0 {
        app.notify("All notebooks are as small as they get");
    } else {
        let saved = done.bytes_before.saturating_sub(done.bytes_after) as f64 / 1024.0;
        app.notify(crate::i18n::fill(
            "{} notebooks are {saved} KB smaller",
            &[&done.files_compacted, &format_args!("{:.0}", saved)],
        ));
    }
}
