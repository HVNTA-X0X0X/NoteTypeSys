//! The same gestures for a thing wherever it lies: in Documents, among the pages of Knowledge or in
//! the calendar. A right click opens its menu, and with the pointer over it Space shows it, Enter
//! opens it, F2 renames it, Ctrl+D copies it and Del throws it away. Esc leads back.

use egui::{Context, Id, Key, Modifiers, Response, Ui};

use super::icons::IconKind;
use super::widgets;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Open,
    Look,
    Rename,
    Duplicate,
    Trash,
}

impl Do {
    const fn key(self) -> (Modifiers, Key) {
        match self {
            Self::Open => (Modifiers::NONE, Key::Enter),
            Self::Look => (Modifiers::NONE, Key::Space),
            Self::Rename => (Modifiers::NONE, Key::F2),
            Self::Duplicate => (Modifiers::COMMAND, Key::D),
            Self::Trash => (Modifiers::NONE, Key::Delete),
        }
    }

    /// The keys as they stand in a menu.
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Open => "Enter",
            Self::Look => "Space",
            Self::Rename => "F2",
            Self::Duplicate => "Ctrl+D",
            Self::Trash => "Del",
        }
    }

    const fn row(self) -> (IconKind, &'static str) {
        match self {
            Self::Open => (IconKind::Page, "Open"),
            Self::Look => (IconKind::Search, "Quick Look"),
            Self::Rename => (IconKind::Pen, "Rename"),
            Self::Duplicate => (IconKind::Duplicate, "Duplicate"),
            Self::Trash => (IconKind::Trash, "Move to Trash"),
        }
    }
}

/// Whether keys belong to something else: a text field, a menu or a window in front.
fn busy(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some())
        || egui::Popup::is_any_open(ctx)
        || widgets::menu_is_open(ctx)
}

/// What the keyboard asks of the thing under the pointer.
pub fn keys(over: &Response, can: &[Do]) -> Option<Do> {
    let ctx = &over.ctx;
    if !over.hovered() || busy(ctx) {
        return None;
    }
    can.iter().copied().find(|d| {
        let (held, key) = d.key();
        ctx.input_mut(|i| i.consume_key(held, key))
    })
}

/// The rows of its menu, with their keys.
pub fn rows(ui: &mut Ui, can: &[Do]) -> Option<Do> {
    let mut chosen = None;
    for &d in can {
        let last = d == Do::Trash;
        if last && can.len() > 1 {
            widgets::menu_divider(ui);
        }
        let (icon, label) = d.row();
        if widgets::cmd_row_shortcut(ui, icon, label, d.hint(), last).clicked() {
            chosen = Some(d);
        }
    }
    chosen
}

/// Whether Esc asks to go back. Esc first closes what is open and leaves a text field; only when
/// there was nothing of the kind in the frame before either does it lead back.
pub fn back(ctx: &Context) -> bool {
    let id = Id::unique("gestures_back");
    let now = busy(ctx);
    let frame = ctx.cumulative_frame_nr();
    let before = ctx.data_mut(|d| {
        let last = d.get_temp::<(u64, bool)>(id);
        d.insert_temp(id, (frame, now));
        // Unknown when another screen was shown until now.
        last.is_none_or(|(at, was)| was || at + 1 < frame)
    });
    !now && !before && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn esc_leaves_a_text_field_before_it_leads_back() {
        let ctx = Context::default();
        let field = Id::unique("field");
        let mut text = String::new();
        let mut frame = |input: egui::RawInput, focus: bool| {
            let mut went = false;
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut text).id(field));
                if focus {
                    r.request_focus();
                }
                went = back(ui.ctx());
            });
            out.textures_delta.clear();
            went
        };
        frame(Default::default(), true);
        frame(Default::default(), false);
        assert!(!frame(press(Key::Escape), false), "leaves the field");
        frame(Default::default(), false);
        assert!(frame(press(Key::Escape), false), "leads back");
        assert!(!frame(Default::default(), false));
    }
}
