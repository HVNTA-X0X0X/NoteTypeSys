//! Keys in the order they were typed. A page of paragraphs takes Enter, Backspace and the arrows
//! for itself, before the paragraph takes its letters. When a letter and Enter arrive within one
//! frame, the letter would end up in the wrong line, so the rest waits for the next frame.

use std::collections::VecDeque;

use eframe::egui::{self, Event, Key, Modifiers};

#[derive(Default)]
pub struct Order {
    waiting: VecDeque<Event>,
}

/// What an event does to the text.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Nothing,
    Letters,
    Moves(Key),
}

fn does(event: &Event) -> Does {
    match event {
        Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_) => Does::Letters,
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if !modifiers.matches_exact(Modifiers::ALT) => match key {
            Key::Enter
            | Key::Backspace
            | Key::Delete
            | Key::Tab
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::Home
            | Key::End => Does::Moves(*key),
            _ => Does::Nothing,
        },
        _ => Does::Nothing,
    }
}

/// Whether the second may come in the same frame as the first.
fn together(first: Does, then: Does) -> bool {
    match (first, then) {
        (Does::Nothing, _) | (_, Does::Nothing) => true,
        // Every Enter makes a line of its own.
        (Does::Moves(Key::Enter), _) => false,
        (a, b) => a == b,
    }
}

impl Order {
    /// Leaves in `events` what belongs in this frame.
    pub fn keep(&mut self, ctx: &egui::Context, events: &mut Vec<Event>, writing: bool) {
        if self.waiting.is_empty() && (!writing || events.len() < 2) {
            return;
        }
        self.waiting.extend(events.drain(..));
        let mut last = Does::Nothing;
        while let Some(event) = self.waiting.front() {
            let now = does(event);
            if writing && !together(last, now) {
                break;
            }
            if now != Does::Nothing {
                last = now;
            }
            events.extend(self.waiting.pop_front());
        }
        if !self.waiting.is_empty() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn frames(typed: Vec<Event>, writing: bool) -> Vec<Vec<Event>> {
        let ctx = egui::Context::default();
        let mut order = Order::default();
        let mut events = typed;
        let mut all = Vec::new();
        loop {
            order.keep(&ctx, &mut events, writing);
            all.push(std::mem::take(&mut events));
            if order.waiting.is_empty() {
                return all;
            }
        }
    }

    #[test]
    fn letters_and_enter_never_share_a_frame() {
        let t = |s: &str| Event::Text(s.into());
        let typed = vec![t("a"), t("t"), key(Key::Enter), key(Key::Enter), t("I")];
        let got = frames(typed.clone(), true);
        assert_eq!(
            got.iter().map(Vec::len).collect::<Vec<_>>(),
            [2, 1, 1, 1],
            "{got:?}"
        );
        // Nothing is lost and nothing changes places.
        assert_eq!(got.concat(), typed);
        assert_eq!(frames(typed, false).len(), 1);
        // A key held down does not fall behind.
        assert_eq!(frames(vec![key(Key::Backspace); 9], true).len(), 1);
    }
}
