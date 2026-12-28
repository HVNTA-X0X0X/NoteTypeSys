//! Tips at the right moment: when something was done the long way a few times, NoteBro mentions the
//! short way. Every tip comes once in a lifetime, and never while the pen is on the paper.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::state::{ActiveTool, NoteSysApp};
use crate::i18n::{fill, say};
use crate::model::ink::StrokeSample;
use crate::model::keybindings::KeyAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tip {
    /// Lines that were meant to be straight.
    Straight,
    /// The same with the highlighter.
    Highlighter,
    /// Undo with the mouse.
    Undo,
    /// To the eraser and back with the mouse.
    Eraser,
    /// The same thing pasted again and again.
    Elements,
}

impl Tip {
    const fn key(self) -> &'static str {
        match self {
            Self::Straight => "straight",
            Self::Highlighter => "highlighter",
            Self::Undo => "undo",
            Self::Eraser => "eraser",
            Self::Elements => "elements",
        }
    }

    /// How often before it is worth a word.
    const fn after(self) -> u32 {
        match self {
            Self::Straight | Self::Highlighter => 3,
            Self::Eraser => 4,
            Self::Undo => 6,
            Self::Elements => 3,
        }
    }
}

/// What the preferences keep.
pub type Told = BTreeSet<String>;

pub struct Tips {
    pub told: Told,
    seen: Vec<(Tip, u32, Instant)>,
    waiting: Option<Tip>,
    busy: Instant,
    tools: (ActiveTool, bool),
}

impl Tips {
    pub fn new(told: Told) -> Self {
        Self {
            told,
            seen: Vec::new(),
            waiting: None,
            busy: Instant::now(),
            tools: (ActiveTool::Pen, false),
        }
    }

    /// It happened once more. Only what happens within some minutes counts together.
    pub fn count(&mut self, tip: Tip) {
        if self.told.contains(tip.key()) {
            return;
        }
        let now = Instant::now();
        self.seen.retain(|s| now - s.2 < Duration::from_secs(600));
        let n = match self.seen.iter_mut().find(|s| s.0 == tip) {
            Some(s) => {
                (s.1, s.2) = (s.1 + 1, now);
                s.1
            }
            None => {
                self.seen.push((tip, 1, now));
                1
            }
        };
        if n >= tip.after() && self.waiting.is_none() {
            self.waiting = Some(tip);
        }
    }

    /// It was done the short way: nobody has to be told any more.
    pub fn knows(&mut self, tip: Tip) {
        self.told.insert(tip.key().to_owned());
        self.waiting = self.waiting.filter(|w| *w != tip);
    }
}

/// True for a line that was probably meant to be straight, but is not.
pub fn is_crooked_line(samples: &[StrokeSample]) -> bool {
    let (Some(a), Some(b)) = (samples.first(), samples.last()) else {
        return false;
    };
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let long = dx.hypot(dy);
    if long < 30.0 || samples.len() < 6 {
        return false;
    }
    let mut off = 0.0f32;
    let mut before = 0.0;
    for s in samples {
        let (x, y) = (s.x - a.x, s.y - a.y);
        let along = (x * dx + y * dy) / long;
        // Writing goes back and forth, a line does not.
        if along < before - 0.8 {
            return false;
        }
        before = along.max(before);
        off = off.max(((x * dy - y * dx) / long).abs());
    }
    (0.35..=long * 0.07).contains(&off)
}

fn text(tip: Tip, app: &NoteSysApp) -> String {
    let keys = |action| match app.keys.bindings.get(&action) {
        Some(c) => c.caps().join("+"),
        None => String::new(),
    };
    match tip {
        Tip::Straight => say("Want that line straight? Hold the pen still at its end.").to_owned(),
        Tip::Highlighter => {
            say("The highlighter can draw straight lines. The switch is under its colors.")
                .to_owned()
        }
        Tip::Undo => fill(
            "Quicker: {key} takes back the last step.",
            &[&keys(KeyAction::Undo)],
        ),
        Tip::Eraser => fill(
            "Quicker: {a} is the eraser and {b} the pen.",
            &[&keys(KeyAction::EraserTool), &keys(KeyAction::PenTool)],
        ),
        Tip::Elements => {
            say("You need that often? Save it under Elements, then it is one tap away.").to_owned()
        }
    }
}

/// Call this every frame.
pub fn tick(ctx: &egui::Context, app: &mut NoteSysApp) {
    // To the eraser and back.
    let (was, rubbed) = app.tips.tools;
    let now = app.tools.active_tool;
    if now != was {
        let back = now == ActiveTool::Pen && was == ActiveTool::Eraser && rubbed;
        let with_key = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { .. }))
        });
        app.tips.tools = (now, was == ActiveTool::Pen);
        if with_key && (back || now == ActiveTool::Eraser) {
            app.tips.knows(Tip::Eraser);
        } else if back && !ctx.input(|i| i.any_touches()) {
            app.tips.count(Tip::Eraser);
        }
    }
    let busy = app.active_capture.is_some()
        || ctx.egui_wants_keyboard_input()
        || ctx.input(|i| i.pointer.any_down() || !i.keys_down.is_empty())
        || egui::Popup::is_any_open(ctx);
    if busy {
        app.tips.busy = Instant::now();
    }
    let Some(tip) = app.tips.waiting else {
        return;
    };
    let quiet = Duration::from_millis(2500);
    let rest = app.tips.busy.elapsed();
    if rest < quiet {
        ctx.request_repaint_after(quiet - rest);
        return;
    }
    app.tips.waiting = None;
    // Who asked NoteBro to be quiet wants no tips either.
    if crate::appearance::get().notesy_quiet || app.split_ui.presentation_mode {
        return;
    }
    app.tips.knows(tip);
    let words = text(tip, app);
    if crate::appearance::show_notesy_mascot() {
        app.notesy.say(words, 7.0);
    } else {
        app.notify(words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(wave: f32, back: f32) -> Vec<StrokeSample> {
        (0..40)
            .map(|i| {
                let t = i as f32 / 39.0;
                let x = 60.0 * t + back * (t * 20.0).sin();
                StrokeSample {
                    x,
                    y: 10.0 + 0.2 * x + wave * (t * 6.0).sin(),
                    ..Default::default()
                }
            })
            .collect()
    }

    #[test]
    fn only_lines_that_were_meant_to_be_straight_count() {
        assert!(is_crooked_line(&line(1.5, 0.0)));
        assert!(!is_crooked_line(&line(0.05, 0.0)), "straight enough");
        assert!(!is_crooked_line(&line(14.0, 0.0)), "a wave on purpose");
        assert!(!is_crooked_line(&line(1.5, 9.0)), "handwriting");
        assert!(!is_crooked_line(&line(1.5, 0.0)[..8]), "too short");
    }

    #[test]
    fn a_tip_waits_until_it_is_needed_and_comes_once() {
        let mut t = Tips::new(Told::new());
        t.count(Tip::Straight);
        t.count(Tip::Straight);
        assert_eq!(t.waiting, None);
        t.count(Tip::Straight);
        assert_eq!(t.waiting, Some(Tip::Straight));
        t.knows(Tip::Straight);
        assert_eq!(t.waiting, None);
        (0..9).for_each(|_| t.count(Tip::Straight));
        assert_eq!(t.waiting, None);
    }
}
