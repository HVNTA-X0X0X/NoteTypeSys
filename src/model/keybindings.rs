//! The app's keyboard shortcuts and the ones the reader chose instead.
//!
//! The rest of the app only knows the shortcuts it came with. A key the reader chose is turned into
//! the original one before anything else sees it, so a change holds everywhere at once.

use std::collections::BTreeMap;

use egui::{Event, Key, Modifiers, RawInput};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum KeyAction {
    CommandPalette,
    QuickCapture,
    Dictation,
    Translate,
    Settings,
    Save,
    Undo,
    Redo,
    PageLocalUndo,
    Find,
    GoToPage,
    NextPage,
    PreviousPage,
    LookUpWord,
    CloseTab,
    NextTab,
    PenTool,
    EraserTool,
    HighlighterTool,
    LassoTool,
    SnipTool,
    TextBoxTool,
    ShapesTool,
    ToggleExamMode,
    Calculator,
}

use KeyAction as A;

impl KeyAction {
    /// Every action under its heading, in reading order.
    pub const GROUPS: [(&'static str, &'static [Self]); 3] = [
        (
            "App",
            &[
                A::CommandPalette,
                A::QuickCapture,
                A::Dictation,
                A::Translate,
                A::LookUpWord,
                A::Calculator,
                A::ToggleExamMode,
                A::Settings,
            ],
        ),
        (
            "Document",
            &[
                A::Save,
                A::Undo,
                A::Redo,
                A::PageLocalUndo,
                A::Find,
                A::GoToPage,
                A::NextPage,
                A::PreviousPage,
                A::CloseTab,
                A::NextTab,
            ],
        ),
        (
            "Tools",
            &[
                A::PenTool,
                A::HighlighterTool,
                A::EraserTool,
                A::LassoTool,
                A::SnipTool,
                A::TextBoxTool,
                A::ShapesTool,
            ],
        ),
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::GROUPS.iter().flat_map(|g| g.1.iter().copied())
    }

    pub const fn label(self) -> &'static str {
        match self {
            A::CommandPalette => "Search and commands",
            A::QuickCapture => "Quick capture",
            A::Dictation => "Start or stop dictation",
            A::Translate => "Translate",
            A::Settings => "Settings",
            A::Save => "Save",
            A::Undo => "Undo",
            A::Redo => "Redo",
            A::PageLocalUndo => "Undo on this page only",
            A::Find => "Find in document",
            A::GoToPage => "Go to page",
            A::NextPage => "Next page",
            A::PreviousPage => "Previous page",
            A::LookUpWord => "Look up a word",
            A::CloseTab => "Close tab",
            A::NextTab => "Next tab",
            A::PenTool => "Pen",
            A::EraserTool => "Eraser",
            A::HighlighterTool => "Highlighter",
            A::LassoTool => "Lasso",
            A::SnipTool => "Snip text or picture",
            A::TextBoxTool => "Text box",
            A::ShapesTool => "Shapes",
            A::ToggleExamMode => "Exam mode",
            A::Calculator => "Calculator",
        }
    }

    /// The keys the app came with, which its code listens for.
    pub fn original(self) -> KeyCombo {
        let (ctrl, shift, alt, key) = match self {
            A::CommandPalette => (true, false, false, Key::K),
            A::QuickCapture => (true, true, false, Key::N),
            A::Dictation => (true, true, false, Key::M),
            A::Translate => (true, true, false, Key::T),
            A::Settings => (true, false, false, Key::Comma),
            A::Save => (true, false, false, Key::S),
            A::Undo => (true, false, false, Key::Z),
            A::Redo => (true, false, false, Key::Y),
            A::PageLocalUndo => (true, false, true, Key::Z),
            A::Find => (true, false, false, Key::F),
            A::GoToPage => (true, false, false, Key::G),
            A::NextPage => (false, false, false, Key::PageDown),
            A::PreviousPage => (false, false, false, Key::PageUp),
            A::LookUpWord => (true, true, false, Key::D),
            A::CloseTab => (true, false, false, Key::W),
            A::NextTab => (true, false, false, Key::Tab),
            A::PenTool => (false, false, false, Key::P),
            A::EraserTool => (false, false, false, Key::E),
            A::HighlighterTool => (false, false, false, Key::H),
            A::LassoTool => (false, false, false, Key::L),
            A::SnipTool => (false, false, false, Key::X),
            A::TextBoxTool => (false, false, false, Key::T),
            A::ShapesTool => (false, false, false, Key::S),
            A::ToggleExamMode => (true, true, false, Key::E),
            A::Calculator => (true, true, false, Key::U),
        };
        KeyCombo {
            ctrl,
            shift,
            alt,
            key: key.name().to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The name of the key; empty for an action without a shortcut.
    pub key: String,
}

impl KeyCombo {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
        key: String::new(),
    };

    fn of(key: Key, m: Modifiers) -> Self {
        Self {
            ctrl: m.ctrl || m.command,
            shift: m.shift,
            alt: m.alt,
            key: key.name().to_owned(),
        }
    }

    fn modifiers(&self) -> Modifiers {
        Modifiers {
            ctrl: self.ctrl,
            command: self.ctrl,
            shift: self.shift,
            alt: self.alt,
            mac_cmd: false,
        }
    }

    /// The key caps to show, one for each key.
    pub fn caps(&self) -> Vec<&str> {
        let held = [
            (self.ctrl, "Ctrl"),
            (self.shift, "Shift"),
            (self.alt, "Alt"),
        ];
        let key = Key::from_name(&self.key).map_or("", Key::symbol_or_name);
        let held = held.into_iter().filter(|h| h.0).map(|h| h.1);
        held.chain(Some(key).filter(|k| !k.is_empty())).collect()
    }

    /// Without Ctrl or Alt a key also writes a letter, so it only works outside text.
    fn types_text(&self) -> bool {
        !self.ctrl && !self.alt && self.key.chars().count() == 1
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KeybindingMap {
    pub bindings: BTreeMap<KeyAction, KeyCombo>,
    /// Keys that are down and the ones they were turned into.
    #[serde(skip)]
    held: Vec<(Key, Key)>,
    /// The modifier keys that are really down, and whether the app was told others.
    #[serde(skip)]
    real: Modifiers,
    #[serde(skip)]
    swapped: bool,
}

impl Default for KeybindingMap {
    fn default() -> Self {
        Self {
            bindings: A::all().map(|a| (a, a.original())).collect(),
            held: Vec::new(),
            real: Modifiers::NONE,
            swapped: false,
        }
    }
}

/// The file as it is on disk, where an action can have a name this version does not know.
#[derive(Deserialize)]
struct Saved {
    bindings: BTreeMap<String, KeyCombo>,
}

fn path() -> std::path::PathBuf {
    super::archive::app_data_dir().join("keybindings.json")
}

/// The keys that open the search, for the hint in the search fields.
static SEARCH: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

pub fn search_hint() -> String {
    SEARCH.read().map(|s| s.clone()).unwrap_or_default()
}

/// The keys of each action, for the menus.
static HINTS: std::sync::RwLock<Vec<(&'static str, String)>> = std::sync::RwLock::new(Vec::new());

/// The keys that do what a menu row says, or nothing if there are none.
pub fn menu_hint(row: &str) -> String {
    let row = row.trim_end_matches('\u{2026}');
    let label = match row {
        "Go to Page" => "Go to page",
        "Snip: copy text or picture" => "Snip text or picture",
        "Word Dictionary" => "Look up a word",
        "New quick note" | "QuickNote" => "Quick capture",
        "Command palette" => "Search and commands",
        "Save now" => "Save",
        "Reopen closed tab" => return "Ctrl+Shift+R".to_owned(),
        other => other,
    };
    let hints = HINTS.read();
    let hint = hints
        .as_ref()
        .ok()
        .and_then(|h| h.iter().find(|h| h.0 == label));
    hint.map(|h| h.1.clone()).unwrap_or_default()
}

impl KeybindingMap {
    fn note_search(&self) {
        if let Ok(mut hints) = HINTS.write() {
            let keys = |(a, c): (&KeyAction, &KeyCombo)| (a.label(), c.caps().join("+"));
            *hints = self.bindings.iter().map(keys).collect();
        }
        if let Ok(mut hint) = SEARCH.write() {
            *hint = self.bindings[&A::CommandPalette].caps().join("+");
        }
    }

    pub fn load() -> Self {
        let mut map = Self::default();
        let saved = std::fs::read_to_string(path()).ok();
        let saved = saved.and_then(|s| serde_json::from_str::<Saved>(&s).ok());
        for (action, mut combo) in saved.map(|s| s.bindings).unwrap_or_default() {
            // An action that is gone since, and a key without a name, are left out.
            let action = serde_json::from_value(serde_json::Value::String(action));
            let Ok(action) = action else { continue };
            combo.key = Key::from_name(&combo.key).map_or("", Key::name).to_owned();
            map.bindings.insert(action, combo);
        }
        map.note_search();
        map
    }

    pub fn save(&self) -> Result<(), String> {
        self.note_search();
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        super::archive::write_file_atomically(&path(), json.as_bytes())
    }

    pub fn is_changed(&self, action: KeyAction) -> bool {
        self.bindings.get(&action) != Some(&action.original())
    }

    /// Gives `action` the keys. Another action that had them is returned and has none any more.
    pub fn assign(&mut self, action: KeyAction, combo: KeyCombo) -> Option<KeyAction> {
        let same = |(a, c): (&KeyAction, &KeyCombo)| {
            (*a != action && *c == combo && !c.key.is_empty()).then_some(*a)
        };
        let before = self.bindings.iter().find_map(same);
        if let Some(other) = before {
            self.bindings.insert(other, KeyCombo::NONE);
        }
        self.bindings.insert(action, combo);
        before
    }

    /// Turns chosen keys into the original ones. `typing`: a text field has the keyboard.
    pub fn translate(&mut self, raw: &mut RawInput, typing: bool) {
        let before = std::mem::take(&mut self.swapped).then_some(self.real);
        for e in &raw.events {
            match e {
                Event::ModifiersChanged(m) => self.real = *m,
                Event::WindowFocused(false) => self.real = Modifiers::NONE,
                _ => {}
            }
        }
        if let Some(m) = before {
            raw.events.insert(0, Event::ModifiersChanged(m));
        }
        if self.held.is_empty() && !A::all().any(|a| self.is_changed(a)) {
            return;
        }
        let mut held_as = None;
        raw.events.retain_mut(|e| {
            let Event::Key {
                key,
                physical_key,
                pressed,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if !*pressed {
                if let Some(i) = self.held.iter().position(|h| h.0 == *key) {
                    *key = self.held.swap_remove(i).1;
                }
                return true;
            }
            let combo = KeyCombo::of(*key, *modifiers);
            if typing && combo.types_text() {
                return true;
            }
            let wanted = self.bindings.iter().find(|b| *b.1 == combo).map(|b| *b.0);
            let Some(action) = wanted else {
                // Shift with an undo or tab key goes the other way; it is never a shortcut of its own.
                return !A::all().any(|a| a.original() == combo && self.is_changed(a));
            };
            if self.is_changed(action) {
                let to = action.original();
                if let Some(k) = Key::from_name(&to.key) {
                    self.held.retain(|h| h.0 != *key);
                    self.held.push((*key, k));
                    *key = k;
                    *physical_key = None;
                    *modifiers = to.modifiers();
                    held_as = Some(*modifiers);
                }
            }
            true
        });
        if let Some(m) = held_as {
            raw.events.push(Event::ModifiersChanged(m));
            self.swapped = true;
        }
    }
}

/// The keys pressed while the reader chooses a shortcut, taken before the app sees them.
/// `Some(None)`: Escape, the choice was called off.
pub fn capture(raw: &mut RawInput) -> Option<Option<KeyCombo>> {
    let mut found = None;
    raw.events.retain(|e| match e {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            found = Some((*key != Key::Escape).then(|| KeyCombo::of(*key, *modifiers)));
            false
        }
        // Copying and pasting keep their keys.
        Event::Copy | Event::Cut | Event::Paste(_) | Event::Text(_) => false,
        _ => true,
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, m: Modifiers) -> RawInput {
        RawInput {
            events: vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: m,
            }],
            ..RawInput::default()
        }
    }

    fn keys(raw: &RawInput) -> Vec<(Key, bool)> {
        let key = |e: &Event| match e {
            Event::Key { key, pressed, .. } => Some((*key, *pressed)),
            _ => None,
        };
        raw.events.iter().filter_map(key).collect()
    }

    #[test]
    fn no_two_original_shortcuts_are_the_same() {
        let all: Vec<_> = A::all().map(A::original).collect();
        for (i, c) in all.iter().enumerate() {
            assert!(!all[..i].contains(c), "{c:?}");
            assert_eq!(Key::from_name(&c.key).map(Key::name), Some(c.key.as_str()));
        }
        assert_eq!(all.len(), KeybindingMap::default().bindings.len());
    }

    #[test]
    fn a_chosen_key_does_what_the_original_did_and_the_original_stops() {
        let mut map = KeybindingMap::default();
        let undo = KeyCombo::of(Key::F5, Modifiers::NONE);
        assert_eq!(map.assign(A::Undo, undo), None);
        let mut raw = press(Key::F5, Modifiers::NONE);
        map.translate(&mut raw, true);
        assert_eq!(keys(&raw), [(Key::Z, true)]);
        let told = |raw: &RawInput, at: usize| match raw.events[at] {
            Event::ModifiersChanged(m) => m,
            _ => panic!("no modifiers"),
        };
        assert!(told(&raw, 1).ctrl && told(&raw, 1).command);
        // The key that comes up is the one that went down.
        let mut up = press(Key::F5, Modifiers::NONE);
        if let Event::Key { pressed, .. } = &mut up.events[0] {
            *pressed = false;
        }
        map.translate(&mut up, true);
        assert_eq!(told(&up, 0), Modifiers::NONE);
        assert_eq!(keys(&up), [(Key::Z, false)]);
        let mut old = press(Key::Z, Modifiers::COMMAND | Modifiers::CTRL);
        map.translate(&mut old, false);
        assert!(keys(&old).is_empty());
    }

    #[test]
    fn letters_still_type_and_a_taken_key_changes_hands() {
        let mut map = KeybindingMap::default();
        let b = KeyCombo::of(Key::B, Modifiers::NONE);
        map.assign(A::PenTool, b);
        let mut raw = press(Key::B, Modifiers::NONE);
        map.translate(&mut raw, true);
        assert_eq!(keys(&raw), [(Key::B, true)]);
        map.translate(&mut raw, false);
        assert_eq!(keys(&raw), [(Key::P, true)]);

        let e = KeyCombo::of(Key::E, Modifiers::NONE);
        assert_eq!(map.assign(A::LassoTool, e), Some(A::EraserTool));
        let mut raw = press(Key::E, Modifiers::NONE);
        map.translate(&mut raw, false);
        assert_eq!(keys(&raw), [(Key::L, true)]);
        assert!(map.bindings[&A::EraserTool].caps().is_empty());
    }

    #[test]
    fn a_shortcut_is_chosen_by_pressing_it() {
        let mut raw = press(Key::F9, Modifiers::SHIFT);
        assert_eq!(
            capture(&mut raw),
            Some(Some(KeyCombo::of(Key::F9, Modifiers::SHIFT)))
        );
        assert!(raw.events.is_empty());
        assert_eq!(
            capture(&mut press(Key::Escape, Modifiers::NONE)),
            Some(None)
        );
        assert_eq!(capture(&mut RawInput::default()), None);
        assert_eq!(
            KeyCombo::of(Key::F9, Modifiers::SHIFT).caps(),
            ["Shift", "F9"]
        );
    }
}
