//! Vim keys in every place where text is written.
//!
//! The commands are turned into the keys that text fields know, before those see them. So they
//! work the same in Knowledge, in documents and in every box.

use std::collections::VecDeque;

use eframe::egui::{self, Event, Key, Modifiers};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    Press(Key, Modifiers),
    Cut,
    Copy,
    Paste,
    Write(String),
    /// The following waits for the next frame, when a line was joined or split.
    Next,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Select,
}

#[derive(Default)]
pub struct Vim {
    pub on: bool,
    pub mode: Mode,
    count: usize,
    /// `d`, `c`, `y`, `g`, `r`, `>` and `<` wait for the next key.
    wait: String,
    /// What was taken last is a whole line.
    lines: bool,
    queue: VecDeque<Act>,
    /// The last change as it was typed, for `.`.
    last: String,
    now: String,
    typing: bool,
    held: Option<egui::Id>,
}

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;

/// The keys that move the caret.
fn motion(c: char) -> Option<(Key, Modifiers)> {
    Some(match c {
        'h' => (Key::ArrowLeft, NONE),
        'l' | ' ' => (Key::ArrowRight, NONE),
        'j' => (Key::ArrowDown, NONE),
        'k' => (Key::ArrowUp, NONE),
        'w' | 'W' | 'e' | 'E' => (Key::ArrowRight, CTRL),
        'b' | 'B' => (Key::ArrowLeft, CTRL),
        '0' | '^' | '_' => (Key::Home, NONE),
        '$' => (Key::End, NONE),
        'G' => (Key::End, CTRL),
        _ => return None,
    })
}

impl Vim {
    /// What one letter does outside of writing.
    fn letter(&mut self, c: char) -> Vec<Act> {
        use Act::{Copy, Cut, Next, Paste, Press};
        let line = [Press(Key::Home, NONE), Press(Key::End, SHIFT)];
        let select = self.mode == Mode::Select;
        if c.is_ascii_digit() && (c != '0' || self.count > 0) && self.wait != "r" {
            self.count = (self.count * 10 + c as usize - '0' as usize).min(999);
            return Vec::new();
        }
        let n = self.count.max(1);
        let wait = std::mem::take(&mut self.wait);
        let mut out = Vec::new();
        let all =
            |out: &mut Vec<Act>, acts: &[Act]| (0..n).for_each(|_| out.extend_from_slice(acts));
        // The rest of a command.
        if !wait.is_empty() {
            let op = wait.chars().next().unwrap_or(' ');
            match (wait.as_str(), c) {
                ("g", 'g') => {
                    let m = if select { CTRL | SHIFT } else { CTRL };
                    out.push(Press(Key::Home, m));
                }
                ("r", c) => {
                    // The letter itself is put in by the caller.
                    self.now.push(c);
                    out.push(Press(Key::Delete, NONE));
                }
                (">", '>') => all(&mut out, &[Press(Key::Tab, NONE)]),
                ("<", '<') => all(&mut out, &[Press(Key::Tab, SHIFT)]),
                ("dg" | "cg" | "yg", 'g') => {
                    out.push(Press(Key::Home, CTRL | SHIFT));
                    self.finish(op, &mut out);
                }
                ("d" | "c" | "y", 'g' | 'i' | 'a') => {
                    self.wait = format!("{op}{c}");
                    return out;
                }
                ("di" | "ci" | "yi" | "da" | "ca" | "ya", 'w') => {
                    out.push(Press(Key::ArrowRight, CTRL));
                    out.push(Press(Key::ArrowLeft, CTRL));
                    out.push(Press(Key::ArrowRight, CTRL | SHIFT));
                    self.finish(op, &mut out);
                }
                ("d" | "c" | "y", c) if c == op => {
                    self.lines = true;
                    for _ in 0..n {
                        out.extend(line.clone());
                        match op {
                            'y' => {
                                out.extend([Copy, Press(Key::ArrowLeft, NONE)]);
                                break;
                            }
                            'c' => {
                                out.push(Cut);
                                self.write();
                                break;
                            }
                            _ => out.extend([Cut, Next, Press(Key::Delete, NONE), Next]),
                        }
                    }
                }
                ("d", 'j') => {
                    (self.wait, self.count) = (wait, n + 1);
                    return self.letter('d');
                }
                ("d" | "c" | "y", c) => {
                    if let Some((k, m)) = motion(c) {
                        all(&mut out, &[Press(k, m | SHIFT)]);
                        self.finish(op, &mut out);
                    }
                }
                _ => {}
            }
            self.count = 0;
            return out;
        }
        if let Some((k, m)) = motion(c) {
            let m = if select { m | SHIFT } else { m };
            all(&mut out, &[Press(k, m)]);
            self.count = 0;
            return out;
        }
        match c {
            'g' | '>' | '<' | 'r' => {
                self.wait = c.into();
                // The count belongs to the whole command.
                return out;
            }
            'd' | 'x' | 'c' | 's' | 'y' if select => {
                let op = if c == 'x' {
                    'd'
                } else if c == 's' {
                    'c'
                } else {
                    c
                };
                self.mode = Mode::Normal;
                self.finish(op, &mut out);
            }
            'd' | 'c' | 'y' => {
                self.wait = c.into();
                return out;
            }
            'v' => {
                // The letter under the caret is always part of the selection.
                out.push(if select {
                    Press(Key::ArrowLeft, NONE)
                } else {
                    Press(Key::ArrowRight, SHIFT)
                });
                self.mode = if select { Mode::Normal } else { Mode::Select };
            }
            'V' => {
                self.mode = Mode::Select;
                out.extend(line);
            }
            'x' => {
                all(&mut out, &[Press(Key::ArrowRight, SHIFT)]);
                self.finish('d', &mut out);
            }
            'X' => all(&mut out, &[Press(Key::Backspace, NONE)]),
            'D' | 'C' | 'Y' => {
                out.push(Press(Key::End, SHIFT));
                self.finish(c.to_ascii_lowercase(), &mut out);
            }
            's' => {
                all(&mut out, &[Press(Key::ArrowRight, SHIFT)]);
                self.finish('c', &mut out);
            }
            'S' => {
                out.extend(line);
                self.finish('c', &mut out);
            }
            'p' | 'P' => {
                if self.lines {
                    let key = if c == 'p' { Key::End } else { Key::Home };
                    out.extend([Press(key, NONE), Press(Key::Enter, NONE), Next]);
                    if c == 'P' {
                        out.extend([Press(Key::ArrowUp, NONE), Next]);
                    }
                } else if c == 'p' {
                    out.push(Press(Key::ArrowRight, NONE));
                }
                all(&mut out, &[Paste]);
            }
            'u' => all(&mut out, &[Press(Key::Z, CTRL)]),
            'J' => all(
                &mut out,
                &[Press(Key::End, NONE), Press(Key::Delete, NONE), Next],
            ),
            '/' => out.push(Press(Key::F, CTRL)),
            'i' => self.write(),
            'a' => {
                out.push(Press(Key::ArrowRight, NONE));
                self.write();
            }
            'I' => {
                out.push(Press(Key::Home, NONE));
                self.write();
            }
            'A' => {
                out.push(Press(Key::End, NONE));
                self.write();
            }
            'o' => {
                out.extend([Press(Key::End, NONE), Press(Key::Enter, NONE), Next]);
                self.write();
            }
            'O' => {
                out.extend([Press(Key::Home, NONE), Press(Key::Enter, NONE), Next]);
                out.extend([Press(Key::ArrowUp, NONE), Next]);
                self.write();
            }
            _ => {}
        }
        self.count = 0;
        out
    }

    fn write(&mut self) {
        self.mode = Mode::Insert;
    }

    /// Takes, copies or replaces what is selected.
    fn finish(&mut self, op: char, out: &mut Vec<Act>) {
        self.lines = false;
        match op {
            'y' => out.extend([Act::Copy, Act::Press(Key::ArrowLeft, NONE)]),
            'c' => {
                out.push(Act::Cut);
                self.write();
            }
            _ => out.push(Act::Cut),
        }
    }

    /// Says which mode it is, beside the text.
    pub fn show_mode(&self, ctx: &egui::Context) {
        if !self.on || self.held.is_none() || self.mode == Mode::Insert {
            return;
        }
        let mut name = if self.mode == Mode::Select {
            "VISUAL"
        } else {
            "NORMAL"
        }
        .to_owned();
        if self.count > 0 || !self.wait.is_empty() {
            let count = if self.count > 0 {
                self.count.to_string()
            } else {
                String::new()
            };
            name += &format!("  {count}{}", self.wait);
        }
        let paint = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("vim_mode"),
        ));
        let ink = crate::ui::theme::on_accent();
        let text = paint.layout_no_wrap(name, egui::FontId::monospace(11.0), ink);
        let size = text.size() + egui::vec2(16.0, 8.0);
        let at = ctx.content_rect().right_bottom() - size - egui::vec2(16.0, 36.0);
        paint.rect_filled(
            egui::Rect::from_min_size(at, size),
            8.0,
            crate::ui::theme::accent_color(),
        );
        paint.galley(at + egui::vec2(8.0, 4.0), text, ink);
    }

    /// Changes the input before anything else sees it. `field` is the text field with the caret.
    pub fn translate(
        &mut self,
        ctx: &egui::Context,
        events: &mut Vec<Event>,
        field: Option<egui::Id>,
    ) {
        if !self.on {
            return;
        }
        let Some(field) = field else {
            self.queue.clear();
            self.held = None;
            return;
        };
        // Another line of the same page keeps the mode; a new visit begins with writing.
        if self.held.replace(field).is_none() {
            *self = Self {
                on: true,
                mode: Mode::Insert,
                last: std::mem::take(&mut self.last),
                held: self.held,
                ..Self::default()
            };
        }
        let mut out: Vec<Event> = Vec::new();
        for e in std::mem::take(events) {
            let press = |k: Key| matches!(&e, Event::Key { key, pressed: true, .. } if *key == k);
            let bracket = matches!(&e, Event::Key { key: Key::OpenBracket, pressed: true, modifiers, .. } if modifiers.ctrl);
            if self.mode == Mode::Insert {
                if press(Key::Escape) || bracket {
                    self.mode = Mode::Normal;
                    if self.typing {
                        self.typing = false;
                        self.last = std::mem::take(&mut self.now);
                    }
                    continue;
                }
                if let Event::Text(t) = &e
                    && self.typing
                {
                    self.now.push_str(t);
                }
                out.push(e);
                continue;
            }
            match &e {
                Event::Text(t) => {
                    for c in t.chars() {
                        self.typed(c);
                    }
                }
                Event::Key {
                    key: Key::Escape,
                    pressed,
                    ..
                } if *pressed => {
                    if self.mode == Mode::Select {
                        self.mode = Mode::Normal;
                        self.queue.push_back(Act::Press(Key::ArrowLeft, NONE));
                    } else if self.wait.is_empty() && self.count == 0 {
                        // A second Escape leaves the field.
                        out.push(e);
                        continue;
                    }
                    self.wait.clear();
                    self.count = 0;
                }
                Event::Key {
                    key: Key::R,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.ctrl => {
                    self.queue.push_back(Act::Press(Key::Y, CTRL));
                }
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    ..
                } => {
                    self.queue.push_back(Act::Press(Key::ArrowDown, NONE));
                }
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    ..
                } => {
                    self.queue.push_back(Act::Press(Key::ArrowLeft, NONE));
                }
                // Plain letters come as text as well.
                Event::Key { modifiers, key, .. }
                    if !modifiers.any()
                        && !matches!(
                            key,
                            Key::ArrowUp
                                | Key::ArrowDown
                                | Key::ArrowLeft
                                | Key::ArrowRight
                                | Key::Home
                                | Key::End
                                | Key::PageUp
                                | Key::PageDown
                                | Key::Delete
                                | Key::Tab
                        )
                        && key.name().len() == 1 => {}
                _ => out.push(e),
            }
        }
        while let Some(act) = self.queue.pop_front() {
            match act {
                Act::Next => {
                    ctx.request_repaint();
                    break;
                }
                Act::Write(t) => out.push(Event::Text(t)),
                Act::Cut => out.push(Event::Cut),
                Act::Copy => out.push(Event::Copy),
                Act::Paste => {
                    if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                        out.push(Event::Paste(t));
                    }
                }
                Act::Press(key, modifiers) => {
                    // `COMMAND` alone is not what a real keyboard sends.
                    let modifiers = Modifiers {
                        ctrl: modifiers.command,
                        ..modifiers
                    };
                    for pressed in [true, false] {
                        out.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
            }
        }
        *events = out;
    }

    fn typed(&mut self, c: char) {
        if c == '.' && self.wait.is_empty() {
            let again = self.last.clone();
            let mut rest = again.chars();
            for c in rest.by_ref() {
                self.typed(c);
                if self.mode == Mode::Insert {
                    break;
                }
            }
            if self.mode == Mode::Insert {
                self.put(rest.as_str().to_owned());
                self.mode = Mode::Normal;
                self.typing = false;
            }
            self.last = again;
            return;
        }
        if self.wait.is_empty() && self.count == 0 {
            self.now.clear();
        }
        let replace = self.wait == "r";
        if !replace {
            self.now.push(c);
        }
        let acts = self.letter(c);
        let changes = acts.iter().any(|a| {
            matches!(a, Act::Cut | Act::Paste)
                || matches!(a, Act::Press(Key::Delete | Key::Backspace | Key::Tab, _))
        });
        self.queue.extend(acts);
        if replace {
            self.put(c.into());
        }
        if self.mode == Mode::Insert {
            self.typing = true;
        } else if changes {
            self.last = std::mem::take(&mut self.now);
        }
    }

    /// Letters that the commands themselves write.
    fn put(&mut self, text: String) {
        self.queue.push_back(Act::Write(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types into a real text field, one frame for each key.
    fn after(text: &str, keys: &str) -> (String, Mode) {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("field");
        let mut text = text.to_owned();
        let mut vim = Vim {
            on: true,
            ..Vim::default()
        };
        // The clipboard of the computer is not touched: what was cut is lost here.
        let mut frame = |vim: &mut Vim, events: Vec<Event>| {
            let mut input = egui::RawInput {
                events,
                ..Default::default()
            };
            let field = ctx.memory(|m| m.focused());
            vim.translate(&ctx, &mut input.events, field);
            let mut out = ctx.run_ui(input, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).id(id).lock_focus(true));
                ui.memory_mut(|m| m.request_focus(id));
            });
            out.textures_delta.clear();
        };
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        };
        frame(&mut vim, vec![]);
        frame(&mut vim, vec![]);
        frame(&mut vim, vec![key(Key::Escape)]);
        frame(&mut vim, vec![Event::Text("gg".into())]);
        for c in keys.chars() {
            let e = if c == '␛' {
                key(Key::Escape)
            } else {
                Event::Text(c.into())
            };
            frame(&mut vim, vec![e]);
            (0..3).for_each(|_| frame(&mut vim, vec![]));
        }
        (text, vim.mode)
    }

    #[test]
    fn the_usual_commands_do_what_they_do_in_vim() {
        let t = |text: &str, keys: &str| after(text, keys).0;
        assert_eq!(t("one two three", "x"), "ne two three");
        assert_eq!(t("one two three", "3x"), " two three");
        assert_eq!(t("one\ntwo\nthree", "dd"), "two\nthree");
        assert_eq!(t("one\ntwo\nthree", "2dd"), "three");
        assert_eq!(t("one\ntwo", "jD"), "one\n");
        assert_eq!(t("one\ntwo", "Aend␛j0iX␛"), "oneend\nXtwo");
        assert_eq!(t("one\ntwo", "onew␛"), "one\nnew\ntwo");
        assert_eq!(t("one\ntwo", "Onew␛"), "new\none\ntwo");
        assert_eq!(t("one", "rX"), "Xne");
        assert_eq!(t("one\ntwo", "ccnew␛"), "new\ntwo");
        assert_eq!(t("one\ntwo", "J"), "onetwo");
        assert_eq!(t("abcdef", "vlld"), "def");
        assert_eq!(t("abcdef", "xlx"), "bdef");
        assert_eq!(t("abcdef", "x.."), "def");
        assert_eq!(t("a\nb", "Ix␛j."), "xa\nxb");
        assert_eq!(after("abc", "i").1, Mode::Insert);
        assert_eq!(after("abc", "i␛").1, Mode::Normal);
        // What is no command changes nothing.
        assert_eq!(t("abc", "zqdzQ&"), "abc");
    }
}
