//! The keys of the text editor, as in Word.

use super::Act;
use crate::engine::richtext::{SUB, SUPER};
use crate::engine::styles::ParaStyle;
use crate::engine::wordcraft::WordDrawer;
use egui::{Event, InputState, Key, Modifiers};

fn act_for(key: Key, m: Modifiers) -> Option<Act> {
    let ctrl = m.command || m.ctrl;
    let named = |name: &str| Act::Insert(format!("\u{1}{name}"));
    Some(match (ctrl, m.shift, m.alt, key) {
        (true, false, false, Key::L) => Act::Align(0),
        (true, false, false, Key::E) => Act::Align(1),
        (true, false, false, Key::R) => Act::Align(2),
        (true, false, false, Key::J) => Act::Align(3),
        (true, false, false, Key::Enter) => Act::Insert("\n\x0C\n".into()),
        (true, false, false, Key::K) => Act::Link,
        (true, false, false, Key::M) => Act::Indent,
        (true, false, false, Key::T) => Act::HangingIndent,
        (true, false, false, Key::Q) => Act::ResetParagraph,
        (true, false, false, Key::Space) => Act::ResetLetters,
        (true, false, false, Key::Num1) => Act::Spacing(1.0),
        (true, false, false, Key::Num2) => Act::Spacing(2.0),
        (true, false, false, Key::Num5) => Act::Spacing(1.5),
        (true, false, false, Key::OpenBracket) => Act::SizeDelta(-1),
        (true, false, false, Key::CloseBracket) => Act::SizeDelta(1),
        (true, false, false, Key::Equals) => Act::Toggle(SUB),
        // Where the plus has a key of its own, as on a German keyboard.
        (true, false, false, Key::Plus) => Act::Toggle(SUB),
        (true, true, false, Key::Equals | Key::Plus) => Act::Toggle(SUPER),
        (true, true, false, Key::Comma) => Act::SizeDelta(-2),
        (true, true, false, Key::Period) => Act::SizeDelta(2),
        (true, true, false, Key::C) => Act::FormatPainter,
        (true, true, false, Key::D) => Act::Effect(crate::engine::richtext::LINE, 1 << 4),
        (true, true, false, Key::Num8) => Act::ShowMarks,
        (true, false, true, Key::Num1) => Act::Preset(ParaStyle::Heading(1)),
        (true, false, true, Key::Num2) => Act::Preset(ParaStyle::Heading(2)),
        (true, false, true, Key::Num3) => Act::Preset(ParaStyle::Heading(3)),
        (true, false, true, Key::Num4) => Act::Preset(ParaStyle::Heading(4)),
        (true, false, true, Key::Num5) => Act::Preset(ParaStyle::Heading(5)),
        (true, false, true, Key::Num6) => Act::Preset(ParaStyle::Heading(6)),
        (true, false, true, Key::M) => Act::Drawer(WordDrawer::Comments),
        (true, false, true, Key::F) => named("footnote"),
        (true, false, true, Key::D) => named("endnote"),
        (false, true, false, Key::F3) => Act::NextCase,
        (false, true, false, Key::F7) => Act::Drawer(WordDrawer::Thesaurus),
        (false, false, false, Key::F12) => Act::Export("docx"),
        _ => return None,
    })
}

/// Takes the keys that are for the text and says what they do.
pub(super) fn take(i: &mut InputState, acts: &mut Vec<Act>) {
    // AltGr is Ctrl+Alt, and writes something on many keyboards.
    let writes = i.events.iter().any(|e| matches!(e, Event::Text(_)));
    i.events.retain(|e| {
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = e
        else {
            return true;
        };
        if modifiers.alt && writes {
            return true;
        }
        let act = act_for(*key, *modifiers);
        let taken = act.is_some();
        acts.extend(act);
        !taken
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(key: Key, modifiers: Modifiers, text: Option<&str>) -> (Vec<Act>, usize) {
        let mut acts = Vec::new();
        let mut i = InputState::default();
        i.events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        i.events.extend(text.map(|t| Event::Text(t.into())));
        take(&mut i, &mut acts);
        (acts, i.events.len())
    }

    #[test]
    fn keys_do_what_they_do_in_word() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let (acts, left) = pressed(Key::J, ctrl, None);
        assert!(matches!(acts[..], [Act::Align(3)]) && left == 0);
        let (acts, _) = pressed(Key::Num2, ctrl | Modifiers::ALT, None);
        assert!(matches!(acts[..], [Act::Preset(ParaStyle::Heading(2))]));
        let (acts, _) = pressed(Key::Num2, ctrl, None);
        assert!(matches!(acts[..], [Act::Spacing(v)] if v == 2.0));
        // Every caret at the same word, and AltGr+2, are something else.
        let (acts, left) = pressed(Key::L, ctrl | Modifiers::SHIFT, None);
        assert!(acts.is_empty() && left == 1);
        let (acts, left) = pressed(Key::Num2, ctrl | Modifiers::ALT, Some("@"));
        assert!(acts.is_empty() && left == 2);
        assert!(pressed(Key::J, Modifiers::NONE, Some("j")).0.is_empty());
    }
}
