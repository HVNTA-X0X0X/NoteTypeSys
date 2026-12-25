//! Macros: a few steps on the open page that run with one click, and text plugins: small JSON files
//! that change the words in text boxes. Neither can reach files or the internet.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::ink::TextBox;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroStep {
    CropMargins10mm,
    ResetCrop,
    CaptureRevisionSnapshot,
    RevealAllTape,
    HideAllTape,
    PromoteTapeToFlashcards,
    StraightenPageHandwriting,
    BulletText,
    ChecklistText,
    ToggleFocusMode,
    #[serde(alias = "export_searchable_pdf_prompt")]
    OpenExport,
}

impl MacroStep {
    pub const ALL: [Self; 11] = [
        Self::CropMargins10mm,
        Self::ResetCrop,
        Self::CaptureRevisionSnapshot,
        Self::RevealAllTape,
        Self::HideAllTape,
        Self::PromoteTapeToFlashcards,
        Self::StraightenPageHandwriting,
        Self::BulletText,
        Self::ChecklistText,
        Self::ToggleFocusMode,
        Self::OpenExport,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::CropMargins10mm => "Crop the page by 10 mm",
            Self::ResetCrop => "Show the whole page again",
            Self::CaptureRevisionSnapshot => "Save a version",
            Self::RevealAllTape => "Uncover all tape",
            Self::HideAllTape => "Cover all tape",
            Self::PromoteTapeToFlashcards => "Make cards from the tape",
            Self::StraightenPageHandwriting => "Straighten the handwriting",
            Self::BulletText => "Turn text into a list",
            Self::ChecklistText => "Turn text into a checklist",
            Self::ToggleFocusMode => "Turn focus mode on or off",
            Self::OpenExport => "Open the export sheet",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub id: Uuid,
    pub name: String,
    pub steps: Vec<MacroStep>,
}

impl Macro {
    pub fn new(name: &str, steps: Vec<MacroStep>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            steps,
        }
    }

    /// The two that are there before the reader makes any.
    pub fn first_ones() -> Vec<Self> {
        vec![
            Self::new(
                "Get ready for the exam",
                vec![
                    MacroStep::StraightenPageHandwriting,
                    MacroStep::PromoteTapeToFlashcards,
                    MacroStep::CaptureRevisionSnapshot,
                ],
            ),
            Self::new(
                "Crop a textbook page",
                vec![
                    MacroStep::CaptureRevisionSnapshot,
                    MacroStep::CropMargins10mm,
                ],
            ),
        ]
    }

    /// The saved macros. A step this version does not know is left out, not the whole file.
    pub fn read(json: &str) -> Option<Vec<Self>> {
        #[derive(Deserialize)]
        struct Saved {
            id: Uuid,
            name: String,
            steps: Vec<serde_json::Value>,
        }
        let saved: Vec<Saved> = serde_json::from_str(json).ok()?;
        let step = |v| serde_json::from_value(v).ok();
        let read = |m: Saved| Self {
            id: m.id,
            name: m.name,
            steps: m.steps.into_iter().filter_map(step).collect(),
        };
        Some(saved.into_iter().map(read).collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAction {
    Prepend(String),
    Append(String),
    Replace {
        from: String,
        to: String,
    },
    ToUppercase,
    WrapLines {
        prefix: String,
        suffix: String,
    },
    /// Keeps the most telling sentences.
    #[serde(alias = "smart_notes_summary")]
    Summary,
}

impl TextAction {
    pub fn bullets() -> Self {
        Self::WrapLines {
            prefix: "- ".to_owned(),
            suffix: String::new(),
        }
    }

    pub fn checklist() -> Self {
        Self::WrapLines {
            prefix: "- [ ] ".to_owned(),
            suffix: String::new(),
        }
    }

    pub fn apply(&self, text: &str) -> String {
        match self {
            Self::Prepend(s) => format!("{s}{text}"),
            Self::Append(s) => format!("{text}{s}"),
            Self::Replace { from, to } if !from.is_empty() => text.replace(from, to),
            Self::Replace { .. } => text.to_owned(),
            Self::ToUppercase => text.to_uppercase(),
            Self::WrapLines { prefix, suffix } => {
                let line = |l: &str| match l.trim() {
                    "" => l.to_owned(),
                    // Running it twice changes nothing more.
                    _ if suffix.is_empty() && l.starts_with(prefix) => l.to_owned(),
                    _ => format!("{prefix}{l}{suffix}"),
                };
                text.split('\n').map(line).collect::<Vec<_>>().join("\n")
            }
            Self::Summary => super::intelligence::local_summarize(text, 3),
        }
    }
}

/// Changes the chosen text boxes, or all of them if none is chosen. True if any is different now.
pub fn change_text(boxes: &mut [TextBox], chosen: &[Uuid], actions: &[TextAction]) -> bool {
    let mut changed = false;
    for b in boxes {
        if chosen.is_empty() || chosen.contains(&b.id) {
            let start = b.text.clone();
            let after = actions.iter().fold(start, |text, a| a.apply(&text));
            changed |= after != b.text;
            b.text = after;
        }
    }
    changed
}

/// A JSON file in the plugins folder that says how to change text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextPlugin {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub actions: Vec<TextAction>,
}

/// Every JSON file in `folder` as a plugin, or what is wrong with it. `enabled.json` is the app's own.
pub fn text_plugins(folder: &Path) -> Vec<(PathBuf, Result<TextPlugin, String>)> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = files.map(|f| f.path()).collect();
    paths.retain(|p| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && p.file_name().is_some_and(|n| n != "enabled.json")
    });
    paths.sort();
    let read = |p: &Path| {
        let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    };
    paths.into_iter().map(|p| (p.clone(), read(&p))).collect()
}

/// A text plugin to start from.
pub const EXAMPLE: (&str, &str) = (
    "Tidy quotation.json",
    r#"{
  "name": "Tidy quotation",
  "description": "Turns text into a quotation and straight dashes into long ones.",
  "actions": [
    { "replace": { "from": " - ", "to": " – " } },
    { "wrap_lines": { "prefix": "> ", "suffix": "" } }
  ]
}
"#,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_actions_change_the_words() {
        let quote = TextAction::WrapLines {
            prefix: "> ".into(),
            suffix: "!".into(),
        };
        assert_eq!(quote.apply("a\n\nb"), "> a!\n\n> b!");
        let list = TextAction::bullets().apply("milk\neggs");
        assert_eq!(list, "- milk\n- eggs");
        assert_eq!(TextAction::bullets().apply(&list), list);
        let odd = TextAction::Replace {
            from: String::new(),
            to: "x".into(),
        };
        assert_eq!(odd.apply("abc"), "abc");
        assert_eq!(TextAction::ToUppercase.apply("straße"), "STRASSE");
    }

    #[test]
    fn plugins_come_from_json_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(EXAMPLE.0), EXAMPLE.1).unwrap();
        std::fs::write(dir.path().join("broken.json"), "{").unwrap();
        std::fs::write(dir.path().join("enabled.json"), "[]").unwrap();
        let found = text_plugins(dir.path());
        assert_eq!(found.len(), 2);
        let good = found.iter().find_map(|f| f.1.as_ref().ok()).unwrap();
        let text = (good.actions.iter()).fold("To be - or not".to_owned(), |t, a| a.apply(&t));
        assert_eq!(text, "> To be – or not");
        assert!(found.iter().any(|f| f.1.is_err()));
    }

    #[test]
    fn a_step_from_another_version_does_not_lose_the_macro() {
        let id = Uuid::new_v4();
        let json = format!(
            r#"[{{"id":"{id}","name":"A","steps":["reset_crop","fly","export_searchable_pdf_prompt"]}}]"#
        );
        let read = Macro::read(&json).unwrap();
        assert_eq!(read[0].steps, [MacroStep::ResetCrop, MacroStep::OpenExport]);
        let again = serde_json::to_string(&read).unwrap();
        assert_eq!(Macro::read(&again).unwrap(), read);
        assert!(Macro::read("{").is_none());
    }
}
