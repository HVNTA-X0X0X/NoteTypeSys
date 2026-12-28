//! The search field of Settings: finds a single row on any page, goes there and shows which one.
//!
//! There is no list of settings to keep up to date. When the search starts, every page is laid out
//! once without being seen, and the rows note themselves down.

use std::cell::RefCell;

use egui::{Rect, Ui, vec2};

use super::SettingsPage;
use crate::ui::theme::accent_color;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub page: SettingsPage,
    /// The heading above the row.
    pub group: String,
    pub label: String,
    /// The small print of the group.
    about: String,
}

struct Goal {
    group: String,
    label: String,
    since: f64,
    reached: bool,
}

#[derive(Default)]
struct State {
    page: Option<SettingsPage>,
    group: (String, String),
    rows: Vec<Found>,
    goal: Option<Goal>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// How long a row that was looked for stays marked.
const MARKED: f64 = 1.8;

/// Everything that pages, laid out by `draw`, have to offer.
pub fn collect(ui: &Ui, mut draw: impl FnMut(&mut Ui, SettingsPage)) -> Vec<Found> {
    let far = Rect::from_min_size(egui::pos2(-20_000.0, -20_000.0), vec2(560.0, 4000.0));
    for page in SettingsPage::ALL {
        STATE.with_borrow_mut(|s| s.page = Some(page));
        let hidden = egui::UiBuilder::new().max_rect(far).invisible();
        // Not `disabled`: a page can ask whether it is.
        let mut child = egui::Ui::new(ui.ctx().clone(), egui::Id::unique(("finder", page)), hidden);
        child.set_clip_rect(Rect::NOTHING);
        draw(&mut child, page);
    }
    STATE.with_borrow_mut(|s| {
        s.page = None;
        std::mem::take(&mut s.rows)
    })
}

/// A group of rows starts. [`end_group`] ends it.
pub fn begin_group(heading: &str, about: &str) {
    STATE.with_borrow_mut(|s| {
        if s.page.is_some() || s.goal.is_some() {
            s.group = (heading.to_owned(), about.to_owned());
        }
    });
}

pub fn end_group() {
    STATE.with_borrow_mut(|s| s.group = Default::default());
}

/// A row takes `rect`. If it is the one that was looked for, it comes into view and lights up.
pub fn row(ui: &Ui, label: &str, rect: Rect) {
    if label.is_empty() {
        return;
    }
    let light = STATE.with_borrow_mut(|s| {
        if let Some(page) = s.page {
            let (group, about) = s.group.clone();
            s.rows.push(Found {
                page,
                group,
                label: label.to_owned(),
                about,
            });
            return None;
        }
        let goal = s.goal.as_mut()?;
        if goal.label != label || goal.group != s.group.0 {
            return None;
        }
        let now = ui.input(|i| i.time);
        if !std::mem::replace(&mut goal.reached, true) {
            goal.since = now;
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        let age = now - goal.since;
        if age > MARKED {
            s.goal = None;
            return None;
        }
        Some((age / 0.18).min((MARKED - age) / 0.5).clamp(0.0, 1.0) as f32)
    });
    if let Some(light) = light {
        let color = accent_color().gamma_multiply(0.18 * light);
        ui.painter()
            .rect_filled(rect.expand2(vec2(8.0, -3.0)), 8.0, color);
        ui.ctx().request_repaint();
    }
}

/// The next time this row is laid out, it is the one that was looked for.
pub fn go_to(found: &Found) {
    let goal = Goal {
        group: found.group.clone(),
        label: found.label.clone(),
        since: 0.0,
        reached: false,
    };
    STATE.with_borrow_mut(|s| s.goal = Some(goal));
}

/// Words that people type for a row that is called something else.
const ALSO: &[(&str, &str)] = &[
    ("theme dark mode light night", "Interface"),
    ("zoom scale font size bigger text", "Interface size"),
    ("reduce motion speed bounce", "Animations"),
    ("battery laptop", "Low power"),
    ("liquid glass blur transparent", "Bars, menus and sheets"),
    ("mascot companion", "Show Notebro"),
    ("palm hand wrist", "Sensitivity"),
    ("finger touch draw", "Only the pen writes"),
    ("ocr scan", "Text recognition"),
    ("maths calculate", "Answer sums after an equals sign"),
    ("spell spelling typo", "Correct while typing"),
    ("hotkeys keybindings", "Keyboard shortcuts"),
    ("speech voice transcribe", "Dictate (Ctrl+Shift+M)"),
    ("encrypt e2ee lock", "Encrypt cloud copies"),
    ("obsidian vault md", "Folder"),
    (
        "storage location save path data library documents drive vault move",
        "Folder for everything",
    ),
    ("crash broken plugin", "Start again in safe mode"),
    ("update new version upgrade", env!("CARGO_PKG_VERSION")),
    ("pin password", "Lock after"),
    ("startup launch journal", "Start with"),
    ("space disk size", "Notebooks on this computer"),
    ("locale translation deutsch", "App language"),
];

/// The best rows for `query`, best first.
pub fn search<'a>(rows: &'a [Found], query: &str) -> Vec<&'a Found> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, usize, &Found)> = Vec::new();
    for (i, found) in rows.iter().enumerate() {
        let label = found.label.to_lowercase();
        let near = format!("{} {}", found.group, found.page.title()).to_lowercase();
        let also = ALSO
            .iter()
            .filter(|a| crate::i18n::say(a.1) == found.label)
            .map(|a| a.0);
        let also = also.collect::<Vec<_>>().join(" ");
        let about = found.about.to_lowercase();
        let rate = |word: &str| {
            let starts = |text: &str| {
                text.split(|c: char| !c.is_alphanumeric())
                    .any(|w| w.starts_with(word))
            };
            if label.starts_with(word) {
                Some(0)
            } else if starts(&label) {
                Some(1)
            } else if starts(&also) {
                Some(2)
            } else if starts(&near) {
                Some(4)
            } else if word.len() > 2 && label.contains(word) {
                Some(5)
            } else if word.len() > 2 && starts(&about) {
                Some(8)
            } else {
                None
            }
        };
        if let Some(rates) = words.iter().map(|w| rate(w)).collect::<Option<Vec<u32>>>() {
            hits.push((rates.iter().sum(), i, found));
        }
    }
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits.dedup_by(|a, b| a.2 == b.2);
    hits.into_iter().map(|h| h.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All rows, as they are for somebody who has just installed the app.
    fn all() -> Vec<Found> {
        let _ = crate::bench::test_data_dir();
        let ctx = egui::Context::default();
        let mut app = crate::ui::state::NoteSysApp::with_context(&ctx, None);
        let mut rows = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            rows = collect(ui, |ui, page| super::super::body(ui, &mut app, page));
        });
        out.textures_delta.clear();
        rows
    }

    #[test]
    fn every_page_is_found_and_so_is_every_other_name() {
        let rows = all();
        for page in SettingsPage::ALL {
            // Without a profile the account page only offers to make one.
            if page != SettingsPage::Account {
                assert!(rows.iter().any(|r| r.page == page), "nothing on {page:?}");
            }
        }
        for (words, label) in ALSO {
            assert!(
                rows.iter().any(|r| r.label == *label),
                "no row is called {label}"
            );
            let word = words.split(' ').next().unwrap_or_default();
            assert!(
                search(&rows, word)
                    .iter()
                    .take(8)
                    .any(|r| r.label == *label),
                "{word}"
            );
        }
    }

    #[test]
    fn rows_have_one_style_of_name() {
        // "Lock After Use" would be a title. Only names keep their capitals.
        const NAMES: &str = "Notebro Google Drive Proton Dropbox Windows English WebDAV Markdown Whisper \
                             Small Base PDF Word";
        let wrong = |r: &Found| {
            let languages = [
                SettingsPage::Language,
                SettingsPage::AppLanguage,
                SettingsPage::Handwriting,
            ];
            let title = |w: &str| {
                w.starts_with(char::is_uppercase)
                    && w.contains(char::is_lowercase)
                    && !NAMES.contains(w)
            };
            !languages.contains(&r.page)
                && (r.label.split(' ').skip(1).any(title) || r.label.ends_with(':'))
        };
        let wrong: Vec<String> = all().into_iter().filter(wrong).map(|r| r.label).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Two rows of the same name in the same group could not be told apart.
        let rows = all();
        for (i, r) in rows.iter().enumerate() {
            assert!(!rows[..i].contains(r), "{r:?} twice");
        }
    }

    #[test]
    fn names_come_before_small_print() {
        let row = |label: &str, about: &str| Found {
            page: SettingsPage::Cloud,
            group: String::new(),
            label: label.into(),
            about: about.into(),
        };
        let rows = [
            row("Folder", "Files that you delete go to the trash"),
            row("Deleted notebooks", ""),
        ];
        assert_eq!(search(&rows, "delete")[0].label, "Deleted notebooks");
        assert_eq!(search(&rows, "delete").len(), 2);
        assert!(search(&rows, "delete xyz").is_empty() && search(&rows, " ").is_empty());
    }
}
