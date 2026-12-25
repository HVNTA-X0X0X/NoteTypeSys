//! Design memory for an egui app: checks that keep the written design (DESIGN.md) and the drawn icon
//! family true to the code, so a drift fails a test instead of reaching a screenshot.

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The icon family: one 24 grid, one colour that a mask can replace, round caps and joins.
#[test]
fn every_icon_is_drawn_to_the_family_rules() {
    let mut problems = Vec::new();
    for file in std::fs::read_dir(root().join("assets/icons"))
        .unwrap()
        .flatten()
    {
        let name = file.file_name().to_string_lossy().into_owned();
        let svg = std::fs::read_to_string(file.path()).unwrap();
        for part in [
            "viewBox=\"0 0 24 24\"",
            "stroke-linecap=\"round\"",
            "stroke-linejoin=\"round\"",
        ] {
            if !svg.contains(part) {
                problems.push(format!("{name} has no {part}"));
            }
        }
        for part in ["<image", "Gradient", "style=", "<text", "opacity="] {
            if svg.contains(part) {
                problems.push(format!("{name} has {part}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The token table, measured from the live theme (light and dark) rather than typed.
fn token_table() -> String {
    use crate::ui::theme::*;
    type TokenRow = (&'static str, fn() -> egui::Color32);
    let rows: [TokenRow; 17] = [
        ("text", text_primary),
        ("text, secondary", text_secondary),
        ("text, muted", text_muted),
        ("icon", icon_fg),
        ("card", card_fill),
        ("soft fill", fill_soft),
        ("control fill", fill_control),
        ("border", border_subtle),
        ("panel", bg_panel),
        ("popover", bg_popover),
        ("sidebar", bg_library_sidebar),
        ("canvas backdrop", bg_canvas_backdrop),
        ("tab bar", tab_bar_bg),
        ("toolbar", toolbar_bg),
        ("active tab", tab_active_bg),
        ("segmented track", seg_track),
        ("segmented pill", seg_pill),
    ];
    let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _look = crate::appearance::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::appearance::set(crate::appearance::Appearance::default());
    set_accent_rgb([0, 122, 255]);
    set_vibrancy(1.0);
    let mut out = String::from("| token | light | dark |\n|---|---|---|\n");
    let mut cols: Vec<[String; 2]> = Vec::new();
    for dark in [false, true] {
        set_dark(dark);
        for (i, (_, f)) in rows.iter().enumerate() {
            if cols.len() <= i {
                cols.push([String::new(), String::new()]);
            }
            cols[i][dark as usize] = hex(f());
        }
    }
    for (i, (name, _)) in rows.iter().enumerate() {
        out.push_str(&format!(
            "| {name} | `{}` | `{}` |\n",
            cols[i][0], cols[i][1]
        ));
    }
    set_dark(false);
    out.push_str(&format!("\nDefault accent `{}` (with vibrancy 1.0). Grid unit {} pt; control {} pt; compact {} pt.\n", hex(accent_color()), crate::ui::grid::U, crate::ui::grid::CONTROL, crate::ui::grid::COMPACT));
    out
}

const BEGIN: &str = "<!-- tokens:begin (generated: UPDATE_DESIGN=1 cargo test design_md) -->";
const END: &str = "<!-- tokens:end -->";

/// DESIGN.md carries a table generated from the theme; it must match the code (measure, don't describe).
#[test]
fn design_md_token_table_matches_the_theme() {
    let path = root().join("DESIGN.md");
    let doc = std::fs::read_to_string(&path).expect("DESIGN.md");
    let (a, b) = (
        doc.find(BEGIN).expect("begin marker"),
        doc.find(END).expect("end marker"),
    );
    let fresh = format!("{BEGIN}\n{}\n{END}", token_table());
    let current = &doc[a..b + END.len()];
    if current != fresh {
        if std::env::var_os("UPDATE_DESIGN").is_some() {
            std::fs::write(
                &path,
                format!("{}{}{}", &doc[..a], fresh, &doc[b + END.len()..]),
            )
            .unwrap();
        } else {
            panic!(
                "DESIGN.md's token table is out of date: run `UPDATE_DESIGN=1 cargo test design_md` and commit it"
            );
        }
    }
}

/// The UI uses opaque surfaces without desktop capture dependencies.
#[test]
fn material_modes_and_safety_checks() {
    let r = root();
    for file in [
        "blur.rs",
        "liquid_glass.rs",
        "charles_glass.rs",
        "glass_thumb.rs",
        "mica.rs",
    ] {
        assert!(
            !r.join("src/ui").join(file).exists(),
            "legacy material module: {file}"
        );
    }
    fn walk_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_rs(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk_rs(&r.join("src"), &mut files);
    for f in files {
        if f.ends_with("design_check.rs") {
            continue;
        }
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(
            !s.contains("GraphicsCaptureSession"),
            "no heavy WinRT capture in {}",
            f.display()
        );
        assert!(
            !s.contains("mod blur"),
            "unexpected `mod blur` in {}",
            f.display()
        );
    }
}

/// Notebook AI must remain completely excised across source and documentation.
#[test]
fn notebook_ai_completely_excised() {
    let r = root();
    for removed in [
        "src/engine/ai.rs",
        "src/ui/ai_ui.rs",
        "src/cloud/ai_provider.rs",
        "docs/GET_API_KEYS.md",
    ] {
        assert!(!r.join(removed).exists(), "{removed} must remain deleted");
    }
    fn walk_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_rs(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk_rs(&r.join("src"), &mut files);
    for f in files {
        if f.ends_with("design_check.rs") {
            continue;
        }
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(
            !s.contains("Notebook AI"),
            "stale Notebook AI reference in {}",
            f.display()
        );
        assert!(
            !s.contains("SettingsPage::Ai"),
            "stale SettingsPage::Ai in {}",
            f.display()
        );
        assert!(!s.contains("ai_ui"), "stale ai_ui in {}", f.display());
        assert!(
            !s.contains("ai_provider"),
            "stale ai_provider in {}",
            f.display()
        );
    }
}

/// Guard against generic AI-UI regressions: no placeholder copy, no unimplemented stubs in UI,
/// and no defaulting unknown commands to `IconKind::Sparkles`.
#[test]
fn anti_slop_and_icon_semantics_guard() {
    let r = root();
    let icons_rs = std::fs::read_to_string(r.join("src/ui/icons.rs")).unwrap();
    assert!(
        !icons_rs.contains("unwrap_or(IconKind::Sparkles)"),
        "Unknown actions must not fall back to IconKind::Sparkles"
    );
    let mut stack = vec![r.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("design_check.rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                assert!(
                    !s.to_ascii_lowercase().contains("lorem ipsum"),
                    "Lorem ipsum in {}",
                    p.display()
                );
                assert!(
                    !s.contains("unimplemented!("),
                    "unimplemented!() in {}",
                    p.display()
                );
                assert!(!s.contains("todo!("), "todo!() in {}", p.display());
            }
        }
    }
}

/// Local Impeccable/Unslop audit: prevent new hard-coded `Color32::from_rgb*` leaks in `src/ui/`
/// outside the centralized design system, and verify every semantic palette meets WCAG AA.
#[test]
fn impeccable_design_system_contrast_and_color_budget() {
    use notesys_design_system::tokens::{SemanticPalette, ThemeMode};

    for mode in [
        ThemeMode::Light,
        ThemeMode::Graphite,
        ThemeMode::DarkAmoled,
        ThemeMode::Midnight,
        ThemeMode::HighContrast,
    ] {
        let p = SemanticPalette::for_theme(mode);
        assert!(p.text_primary.meets_wcag_aa_text(p.surface_primary));
        assert!(p.text_secondary.meets_wcag_aa_text(p.surface_primary));
        assert!(p.accent.meets_wcag_aa_ui(p.surface_primary));
    }

    // Track hard-coded RGB literals across `src/ui/` so debt only goes down from the tightened v0.6.5 ceiling (210).
    let mut stack = vec![root().join("src/ui")];
    let mut rgb_literals = 0usize;
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("design_check.rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                rgb_literals += s.matches("Color32::from_rgb").count();
            }
        }
    }
    assert!(
        rgb_literals <= 210,
        "Hard-coded Color32::from_rgb* count in src/ui/ regressed to {rgb_literals} (v0.6.5 ceiling: 210)"
    );
}

/// Zero UI-Thread Archive & Export I/O guard: hot library, toolbar, and export UI modules must
/// never call blocking `load_notes_archive` / `save_notes_archive` directly on the UI thread.
#[test]
fn zero_blocking_archive_io_in_hot_ui_views() {
    let r = root();
    for rel in [
        "src/ui/library_view/cards.rs",
        "src/ui/library_view/modals.rs",
        "src/ui/library_view/ops.rs",
        "src/ui/toolbar_view/mod.rs",
        "src/ui/nsm/mod.rs",
        "src/ui/nsm/forms.rs",
        "src/ui/nsm/widgets.rs",
    ] {
        let s = std::fs::read_to_string(r.join(rel)).unwrap();
        let prod = s.split("#[cfg(test)]").next().unwrap_or(&s);
        assert!(
            !prod.contains("load_notes_archive(") && !prod.contains("save_notes_archive("),
            "Blocking archive I/O leaked back into hot UI module {rel}"
        );
    }
}

/// Every centered modal in NoteTypeSys must go through `surfaces::nsm_modal_raw` / `nsm_modal_dialog`
/// / `nsm_modal_shell` so Gaussian backdrop blur, elevation framing, and 4 px padding stay unified.
#[test]
fn all_modals_use_canonical_nsm_modal_host() {
    let mut stack = vec![root().join("src/ui")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && !p.ends_with("surfaces.rs")
                && !p.ends_with("design_check.rs")
            {
                let s = std::fs::read_to_string(&p).unwrap();
                let prod = s.split("#[cfg(test)]").next().unwrap_or(&s);
                assert!(
                    !prod.contains("Modal::new("),
                    "Raw Modal::new( found outside surfaces.rs in {}",
                    p.display()
                );
            }
        }
    }
}

/// Standalone Knowledge must stay 100% severed from NoteTypeSys Documents & archive I/O.
#[test]
fn standalone_knowledge_severed_from_documents() {
    let r = root();
    for rel in [
        "src/engine/knowledge_standalone.rs",
        "src/ui/knowledge_standalone.rs",
    ] {
        let s = std::fs::read_to_string(r.join(rel)).unwrap();
        let code: String = s
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&s)
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in [
            "library.notebooks",
            "open_docs",
            "load_notes_archive(",
            "save_notes_archive(",
            "sync_knowledge_index(",
        ] {
            assert!(
                !code.contains(forbidden),
                "Standalone Knowledge module {rel} must not couple to `{forbidden}`"
            );
        }
    }
}

/// The outline egui draws for a rounded rectangle.
#[cfg(test)]
fn outline(size: egui::Vec2, radius: f32) -> Vec<egui::Pos2> {
    let mut path = Vec::new();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let shape = egui::epaint::RoundedRect::new(rect, radius);
    egui::epaint::tessellator::path::rounded_rectangle(&mut path, shape);
    path
}

#[test]
fn corners_ease_into_the_sides() {
    let radius = 40.0;
    let path = outline(egui::vec2(400.0, 300.0), radius);
    // Curvature in units of 1 / radius: by how much the outline turns at a point, over its length there.
    let bend = |i: usize| {
        let at = |k: usize| path[(i + k) % path.len()];
        let (a, b) = (at(1) - at(0), at(2) - at(1));
        let turn = (a.x * b.y - a.y * b.x).atan2(a.dot(b));
        turn / ((a.length() + b.length()) * 0.5) * radius
    };
    let bends: Vec<f32> = (0..path.len()).map(bend).collect();
    for (i, now) in bends.iter().enumerate() {
        let next = bends[(i + 1) % bends.len()];
        assert!(*now > -0.01, "dent at {i}: {now}");
        assert!((next - now).abs() < 0.45, "jump at {i}: {now} to {next}");
    }
    let most = bends.iter().copied().fold(0.0, f32::max);
    assert!((1.0..1.5).contains(&most), "tightest place {most}");
}

#[test]
fn corners_keep_to_their_box_and_meet() {
    for (w, h, radius) in [
        (400.0, 300.0, 40.0),
        (120.0, 28.0, 14.0),
        (120.0, 28.0, 8.0),
        (28.0, 28.0, 14.0),
        (30.0, 28.0, 14.0),
        (60.0, 200.0, 26.0),
        (18.0, 18.0, 6.0),
    ] {
        let path = outline(egui::vec2(w, h), radius);
        for (i, p) in path.iter().enumerate() {
            let inside = p.x >= -0.001 && p.y >= -0.001 && p.x <= w + 0.001 && p.y <= h + 0.001;
            assert!(inside, "{w}x{h} r{radius}: {p:?}");
            let next = path[(i + 1) % path.len()];
            assert!(
                (next - *p).length() > 1e-4,
                "{w}x{h} r{radius}: twice {p:?}"
            );
            // The same in the mirror.
            let mirrored = egui::pos2(w - p.x, p.y);
            let near = path
                .iter()
                .map(|q| (*q - mirrored).length())
                .fold(f32::MAX, f32::min);
            assert!(near < 0.01, "{w}x{h} r{radius}: no mirror of {p:?}");
        }
        // Where the circle would pass the middle of the corner, this does too.
        let middle = radius - radius * std::f32::consts::FRAC_1_SQRT_2;
        let near = path
            .iter()
            .map(|q| (*q - egui::pos2(middle, middle)).length());
        assert!(
            near.fold(f32::MAX, f32::min) < 0.02 * radius,
            "{w}x{h} r{radius}"
        );
    }
    // A circle stays one.
    for p in outline(egui::vec2(28.0, 28.0), 14.0) {
        assert!(((p - egui::pos2(14.0, 14.0)).length() - 14.0).abs() < 0.01);
    }
}
