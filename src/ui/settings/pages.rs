//! The pages of Settings that belong to no other part of the app.

use egui::{Color32, Pos2, Sense, Stroke, Ui, Vec2};

use super::SettingsPage;
use crate::appearance;
use crate::engine::autocorrect::{self, CheckLevel, EnglishVariant};
use crate::engine::smoothing::SmoothLevel;
use crate::engine::smoothing_core::WritingFeel;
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
            row(ui, true, "Interface", |ui| theme_mode(ui, app));
            row(ui, false, "Interface size", |ui| interface_size(ui, app));
            if nav_row(
                ui,
                false,
                SettingsPage::Look.title(),
                "Liquid Glass, colours, motion",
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
            row(ui, true, "Accent colour", |ui| {
                ui.color_edit_button_srgb(&mut app.tools.accent_color)
                    .on_hover_text("Choose any colour");
                // The row runs from right to left.
                for (rgb, name) in ACCENTS.into_iter().rev() {
                    swatch(ui, app, rgb, name);
                }
                if let Some(windows) = app.os_accent_cached {
                    swatch(ui, app, windows, "Same as Windows");
                }
            });
            row(ui, false, "Vibrancy", |ui| {
                reset(ui, &mut app.tools.vibrancy, 1.0);
                ui.add(LiquidSlider::new(&mut app.tools.vibrancy, 0.4..=2.0).fixed_decimals(1));
            });
        },
    );
    group(ui, "Text", "", |ui| {
        font_axis(ui, app, true, "Text weight", 300.0..=600.0, |look| {
            &mut look.text_weight
        });
        font_axis(ui, app, false, "Letter roundness", 0.0..=100.0, |look| {
            &mut look.letter_roundness
        });
    });
    group(
        ui,
        "Power",
        "No glass, no blur and only short fades. The battery lasts longer.",
        |ui| {
            row(ui, true, "Low power", |ui| {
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
    if response.on_hover_text(name).clicked() {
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
            "Back to the original",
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

// ---- Pen & touch ----

pub(super) fn pen(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::engine::input::PressureCurve as Curve;
    use crate::engine::pen_types::WritingHand as Hand;

    group(
        ui,
        "Pen",
        "When only the pen writes, fingers scroll and zoom and never leave a mark.",
        |ui| {
            row(ui, true, "Only the pen writes", |ui| {
                switch(ui, &mut app.tools.strict_palm_rejection);
            });
            row(ui, false, "Pressure sensitivity", |ui| {
                switch(ui, &mut app.tools.pressure_enabled);
            });
            row(ui, false, "Pressure curve", |ui| {
                let curves = [
                    (Curve::Linear, "Linear"),
                    (Curve::Soft, "Soft"),
                    (Curve::Firm, "Firm"),
                    (Curve::Exponential, "Wide"),
                    (Curve::Custom, "Custom"),
                ];
                nsm::button_group(
                    ui,
                    "set_pressure_curve",
                    &mut app.tools.pressure_curve,
                    &curves,
                );
            });
            let found = if app.pen_input.session.native_seen {
                "Pen found"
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
            row(ui, true, "Feel", |ui| {
                let feels = [
                    (WritingFeel::Balanced, "Balanced"),
                    (WritingFeel::ArithmeticMean, "Mean"),
                    (WritingFeel::SpringMass, "Spring"),
                    (WritingFeel::CubicSpline, "Spline"),
                    (WritingFeel::MidpointBezier, "Midpoint"),
                    (WritingFeel::Direct, "Direct"),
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
            row(ui, true, "Sensitivity", |ui| {
                let levels = [(0u8, "Low"), (1, "Medium"), (2, "High")];
                app.tools.palm_sensitivity = app.tools.palm_sensitivity.min(2);
                nsm::button_group(ui, "set_palm", &mut app.tools.palm_sensitivity, &levels);
            });
            row(ui, false, "Writing hand", |ui| {
                let hands = [
                    (Hand::Right, "Right"),
                    (Hand::Left, "Left"),
                    (Hand::RightHook, "Right, hooked"),
                    (Hand::LeftHook, "Left, hooked"),
                ];
                nsm::button_group(ui, "set_writing_hand", &mut app.tools.writing_hand, &hands);
            });
            row(ui, false, "Ignore touch after writing for", |ui| {
                let slider = LiquidSlider::new(&mut app.tools.palm_window_s, 0.0..=1.5);
                ui.add(slider.fixed_decimals(1).suffix(" s"));
            });
        },
    );
    group(ui, "Fingers", "", |ui| {
        row(ui, true, "Scroll with one finger", |ui| {
            switch(ui, &mut app.tools.finger_pans);
        });
        row(
            ui,
            false,
            "Tap with two fingers to undo, three to redo",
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

pub(super) fn editing(ui: &mut Ui, app: &mut NoteSysApp) {
    group(ui, "Opening", "", |ui| {
        row(ui, true, "Start with", |ui| {
            let choice = &mut app.tools.start_with;
            let label = choice.label();
            dropdown_sized(
                ui,
                "set_start_with",
                label,
                choice,
                &crate::prefs::StartWith::ALL,
                230.0,
            );
        });
        row(ui, false, "Open documents in new tabs", |ui| {
            switch(ui, &mut app.tools.open_docs_as_tabs);
        });
        row(ui, false, "Open what was just imported", |ui| {
            switch(ui, &mut app.tools.auto_open_imported);
        });
    });
    group(ui, "Pages", "", |ui| {
        row(ui, true, "Scroll", |ui| {
            let ways = [(false, "Up and down"), (true, "Sideways")];
            nsm::button_group(
                ui,
                "set_scroll_dir",
                &mut app.tools.default_scroll_horizontal,
                &ways,
            );
        });
        row(ui, false, "Pull at the end to add a page", |ui| {
            switch(ui, &mut app.tools.pull_to_add_page);
        });
        row(ui, false, "Page numbers", |ui| {
            switch(ui, &mut app.tools.show_page_number);
        });
        row(ui, false, "Move the zoom window along as you write", |ui| {
            switch(ui, &mut app.tools.zoom_auto_advance);
        });
        row(ui, false, "Time in front of new journal lines", |ui| {
            if switch(ui, &mut app.knowledge_space.journal_times).changed() {
                app.knowledge_space.dirty = true;
            }
        });
    });
    group(ui, "Ink", "", |ui| {
        row(ui, true, "Ink smoothing", |ui| {
            let levels = [
                (SmoothLevel::None, "Off"),
                (SmoothLevel::Subtle, "Low"),
                (SmoothLevel::Medium, "Medium"),
                (SmoothLevel::High, "High"),
            ];
            nsm::button_group(ui, "set_ink_smooth", &mut app.tools.ink_smoothing, &levels);
        });
        row(ui, false, "Hold still to straighten a shape", |ui| {
            switch(ui, &mut app.tools.draw_and_hold);
        });
        if app.tools.draw_and_hold {
            row(ui, false, "Hold for", |ui| {
                let slider = LiquidSlider::new(&mut app.tools.hold_snap_ms, 250..=900);
                ui.add(slider.suffix(" ms"));
            });
        }
        row(ui, false, "Circle something to select it", |ui| {
            switch(ui, &mut app.tools.circle_to_lasso);
        });
        row(ui, false, "Show the tip before the pen touches", |ui| {
            switch(ui, &mut app.tools.show_hover_preview);
        });
        row(ui, false, "Answer sums after an equals sign", |ui| {
            switch(ui, &mut app.tools.math_inline);
        });
    });
    group(ui, "Toolbar", "", |ui| {
        let sides = [(false, "Left"), (true, "Right")];
        row(ui, true, "Undo and redo", |ui| {
            nsm::button_group(ui, "set_undo_pos", &mut app.tools.undo_redo_right, &sides);
        });
        row(ui, false, "Sidebar", |ui| {
            nsm::button_group(
                ui,
                "set_sidebar_pos",
                &mut app.split_ui.sidebar_right,
                &sides,
            );
        });
        if nav_row(ui, false, "Keyboard shortcuts", "") {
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
            row(ui, true, "Worst library", |ui| {
                switch(ui, &mut app.library_ui.stress);
            });
        },
    );
}

fn spelling(ui: &mut Ui) {
    let before = autocorrect::global_options();
    let mut now = before;
    row(ui, true, "Correct while typing", |ui| {
        switch(ui, &mut now.enabled);
    });
    row(ui, false, "English", |ui| {
        let kinds = [
            (EnglishVariant::Us, "American"),
            (EnglishVariant::Uk, "British"),
        ];
        nsm::button_group(ui, "set_ac_variant", &mut now.variant, &kinds);
    });
    row(ui, false, "Corrects", |ui| {
        let levels = [
            (CheckLevel::Light, "Little"),
            (CheckLevel::Standard, "Standard"),
            (CheckLevel::Thorough, "A lot"),
        ];
        nsm::button_group(ui, "set_ac_level", &mut now.level, &levels);
    });
    row(ui, false, "Keep lines that start in lowercase", |ui| {
        switch(ui, &mut now.casual);
    });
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
        i18n::set_preference(code);
        app.wide_glyphs_dirty |= i18n::active().needs_wide_fonts();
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
            row(ui, true, "Back up now", |ui| {
                if action_button(ui, None, "Save\u{2026}", false).clicked() {
                    app.backup_library_dialog();
                }
            });
            row(ui, false, "Restore from a backup", |ui| {
                if action_button(ui, None, "Choose\u{2026}", false).clicked() {
                    app.restore_library_dialog();
                }
            });
        },
    );
    let folder = app.export_backup.backup_folder.clone();
    let about = "Once a day, if something has changed. In a folder that is synced, the backup is on your other devices too.";
    group(ui, "Automatic backup", about, |ui| {
        row(ui, true, "Folder for backups", |ui| {
            let label = if folder.is_some() {
                "Change\u{2026}"
            } else {
                "Choose\u{2026}"
            };
            if folder.is_some() && action_button(ui, None, "Turn off", false).clicked() {
                app.set_backup_folder(None);
            }
            if action_button(ui, None, label, false).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                app.set_backup_folder(Some(path));
            }
            value(
                ui,
                &folder.map_or("Off".into(), |f| f.display().to_string()),
            );
        });
    });
    group(ui, "Workspaces", "", |ui| {
        let names = app.library.workspaces.clone();
        for (i, name) in names.iter().enumerate() {
            check_row(ui, i == 0, name, *name == app.library.active_workspace);
        }
        row(ui, names.is_empty(), "New workspace", |ui| {
            let name = app.library_ui.new_workspace_name.trim().to_owned();
            let ready = !name.is_empty() && !names.contains(&name);
            let add = ui.add_enabled_ui(ready, |ui| action_button(ui, None, "Add", false));
            if add.inner.clicked() {
                app.library.workspaces.push(name);
                app.library_ui.new_workspace_name.clear();
                app.persist_library();
            }
            let field = line_edit(&mut app.library_ui.new_workspace_name);
            ui.add(field.hint_text("Name").desired_width(160.0));
        });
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
    old: String,
    new: String,
    again: String,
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
            row(ui, true, "Lock after", |ui| {
                let times = [
                    (0, "At once"),
                    (1, "1 min"),
                    (2, "2 min"),
                    (5, "5 min"),
                    (15, "15 min"),
                    (60, "1 h"),
                ];
                nsm::button_group(ui, "set_autolock", &mut now.auto_lock_minutes, &times);
            });
            row(ui, false, "Leave them out of the search", |ui| {
                switch(ui, &mut now.hide_locked_in_search);
            });
            row(ui, false, "Blur their covers", |ui| {
                switch(ui, &mut now.blur_locked_in_library);
            });
        },
    );
    let parts = |p: &crate::model::masterlock::PrivacySettings| {
        (
            p.auto_lock_minutes,
            p.hide_locked_in_search,
            p.blur_locked_in_library,
        )
    };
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
                row(ui, true, "Password for notebooks", |ui| {
                    value(ui, "None yet")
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
        Asks::Delete => "This takes the lock off every notebook.".into(),
        _ => "Nobody can recover a password that you forget.".into(),
    };
    let (mut go, mut cancel) = (false, false);
    group(ui, "Password", &about, |ui| {
        if typed.asks == Asks::Nothing {
            row(ui, true, "Password for notebooks", |ui| {
                if action_button(ui, None, "Delete\u{2026}", false).clicked() {
                    typed.asks = Asks::Delete;
                }
                if action_button(ui, None, "Change\u{2026}", false).clicked() {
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
        field(ui, true, "Current password", &mut typed.old, true);
        let changes = typed.asks == Asks::Change;
        if changes {
            field(ui, false, "New password", &mut typed.new, true);
            field(ui, false, "Once more", &mut typed.again, true);
            field(ui, false, "Hint", &mut typed.hint, false);
        }
        row(ui, false, "", |ui| {
            let label = if changes {
                "Change password"
            } else {
                "Delete password"
            };
            go = action_button_colored(ui, None, label, changes, !changes).clicked();
            cancel = action_button(ui, None, "Cancel", false).clicked();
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
            0 => Ok("Password changed"),
            n => Err(format!("{n} notebooks still have the old password.")),
        };
    }
    let failed = delete_password_everywhere(&mut app.master, &paths, old)?;
    if !failed.is_empty() {
        return Err(format!(
            "{} notebooks could not be unlocked, so the password stays.",
            failed.len()
        ));
    }
    let ids: Vec<_> = app.library.notebooks.iter().map(|n| n.id).collect();
    for id in ids {
        app.refresh_lock_meta(id);
    }
    Ok("Password deleted")
}

// ---- Storage & speed ----

pub(super) fn storage(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "Storage",
        "Compacting packs notebooks as small as they get, and checks each one before it replaces the old file.",
        |ui| {
            row(ui, true, "Notebooks on this computer", |ui| {
                let bytes: u64 = app
                    .library
                    .notebooks
                    .iter()
                    .map(|n| n.file_size_bytes)
                    .sum();
                let count = app.library.notebooks.len();
                let word = if count == 1 { "notebook" } else { "notebooks" };
                value(
                    ui,
                    &format!("{:.1} MB in {count} {word}", bytes as f64 / 1_048_576.0),
                );
            });
            row(ui, false, "Make them smaller", |ui| {
                if action_button(ui, None, "Compact", false).clicked() {
                    compact(app);
                }
            });
            row(ui, false, "Previews and pictures of pages", |ui| {
                if action_button(ui, None, "Clear", false).clicked() {
                    app.lib_thumbs.clear();
                    app.ink_cache.clear();
                    app.trim_memory_caches(ui.ctx(), true);
                    app.notify("Cleared. They are made again when you need them.");
                }
            });
        },
    );
    group(
        ui,
        "Speed",
        "Pages with hundreds of strokes are kept as pictures, so that writing and scrolling stay smooth.",
        |ui| {
            row(ui, true, "Fast ink on full pages", |ui| {
                if switch(ui, &mut app.ink_cache.enabled).changed() && !app.ink_cache.enabled {
                    app.ink_cache.clear();
                }
            });
            row(ui, false, "Saving takes", |ui| {
                let times = app.save_log.iter().map(|d| d.as_secs_f32() * 1000.0);
                let (count, sum) = times.fold((0, 0.0), |(n, sum), ms| (n + 1, sum + ms));
                let text = match count {
                    0 => "Nothing saved since the start".to_owned(),
                    n => format!("{:.0} ms on average", sum / n as f32),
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
        app.notify(format!(
            "{} notebooks are {saved:.0} KB smaller",
            done.files_compacted
        ));
    }
}
