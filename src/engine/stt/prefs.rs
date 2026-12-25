//! What the person chose for dictation, and what was dictated lately. Kept in `dictation.json`.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::models::SpeechModel;

const KEPT: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// `None` until one has been picked.
    pub model: Option<SpeechModel>,
    /// Name of the microphone; `None` is the one Windows uses.
    pub microphone: Option<String>,
    /// Two-letter code; empty means that the model finds out.
    pub language: String,
    pub remove_fillers: bool,
    pub custom_words: Vec<String>,
    pub recent: Vec<Dictated>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dictated {
    pub at: chrono::DateTime<chrono::Local>,
    pub text: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            model: None,
            microphone: None,
            language: String::new(),
            remove_fillers: true,
            custom_words: vec!["NoteTypeSys".to_owned()],
            recent: Vec::new(),
        }
    }
}

impl Prefs {
    /// The model to use: the chosen one, or else one that is there.
    pub fn ready_model(&self) -> Option<SpeechModel> {
        self.model.filter(|m| m.installed()).or_else(|| {
            SpeechModel::ALL
                .into_iter()
                .find(|m| *m != SpeechModel::Windows && m.installed())
        })
    }

    pub fn remember(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.recent.insert(
                0,
                Dictated {
                    at: chrono::Local::now(),
                    text: text.to_owned(),
                },
            );
            self.recent.truncate(KEPT);
        }
    }
}

fn path() -> PathBuf {
    crate::model::archive::app_data_dir().join("dictation.json")
}

fn store() -> &'static Mutex<Prefs> {
    static PREFS: OnceLock<Mutex<Prefs>> = OnceLock::new();
    PREFS.get_or_init(|| {
        let read = std::fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        Mutex::new(read.unwrap_or_default())
    })
}

pub fn prefs() -> Prefs {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Change the settings and save them.
pub fn change(edit: impl FnOnce(&mut Prefs)) -> Result<(), String> {
    let mut now = store().lock().unwrap_or_else(|e| e.into_inner());
    let before = now.clone();
    edit(&mut now);
    if *now == before {
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(&*now).map_err(|e| e.to_string())?;
    crate::engine::atomic_save::write_atomic_checked(&path(), &bytes, None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_dictations_are_kept() {
        let mut p = Prefs::default();
        for i in 0..30 {
            p.remember(&format!(" text {i} "));
        }
        p.remember("  ");
        assert_eq!(p.recent.len(), KEPT);
        assert_eq!(p.recent[0].text, "text 29");
        let back: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(p, back);
        // A file from another version still opens.
        assert_eq!(
            serde_json::from_str::<Prefs>(r#"{"language":"de","other":1}"#)
                .unwrap()
                .language,
            "de"
        );
    }
}
