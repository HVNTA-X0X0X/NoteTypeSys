//! The calculator: keys, maths notes and conversions in one small window over whatever is open.

use crate::ui::spoken::Tip as _;
use std::sync::mpsc;

use egui::{
    Align, Align2, Color32, FontId, Id, Key, Margin, Rect, RichText, Sense, Ui, pos2, vec2,
};
use serde::{Deserialize, Serialize};

use super::icons::{IconKind, dark_icon_button};
use super::state::NoteSysApp;
use super::theme::*;
use super::{motion, surfaces, widgets};
use crate::engine::calculator::{self, Answer, Names, Setting};
use crate::engine::math::{MathAngleUnit, format_grouped};
use crate::engine::units::{self, Kind, Rates};

const KEEP: usize = 200;
const GAP: f32 = 8.0;
const KEY: f32 = 52.0;
const SIDE: f32 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum Mode {
    #[default]
    Basic,
    Scientific,
    Notes,
    Convert,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Done {
    line: String,
    answer: String,
    value: f64,
}

/// What stays when the app is closed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    mode: Mode,
    history: Vec<Done>,
    notes: String,
    memory: f64,
    rates: Rates,
    from: String,
    to: String,
    amount: String,
}

#[derive(Default)]
pub struct Calculator {
    open: bool,
    loaded: bool,
    kept: Kept,
    /// What is being typed. "ans" stands for the last answer.
    entry: String,
    /// The answer has just come: the next number starts anew.
    fresh: bool,
    problem: String,
    second: bool,
    show_history: bool,
    names: Names,
    ans: f64,
    /// The window was used last, so typing goes into it.
    active: bool,
    typed: Vec<char>,
    answers: u64,
    problems: u64,
    download: Option<mpsc::Receiver<Result<Rates, String>>>,
    rates_note: String,
    /// Where it was opened, so that it grows out of there.
    from: Option<egui::Pos2>,
    corner: Option<egui::Pos2>,
}

impl Calculator {
    pub fn toggle(&mut self, ctx: &egui::Context) {
        self.open = !self.open;
        self.active = self.open;
        if self.open {
            self.load();
            self.from = ctx.input(|i| i.pointer.interact_pos());
        } else {
            self.save();
        }
    }

    fn file() -> std::path::PathBuf {
        crate::model::archive::app_data_dir().join("calculator.json")
    }

    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(text) = std::fs::read_to_string(Self::file())
            && let Ok(kept) = serde_json::from_str::<Kept>(&text)
        {
            self.kept = kept;
        }
        if self.kept.from.is_empty() {
            self.kept.from = "km".into();
            self.kept.to = "mi".into();
            self.kept.amount = "1".into();
        }
        if let Some(last) = self.kept.history.last() {
            self.ans = last.value;
        }
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_vec(&self.kept) {
            let _ = crate::engine::atomic_save::write_atomic_checked(&Self::file(), &text, None);
        }
    }

    /// Takes what is typed before the page and its tools get to see it.
    pub fn take_keys(&mut self, raw: &mut egui::RawInput, writing: bool) {
        if !self.open || !self.active || writing || self.kept.mode == Mode::Notes {
            return;
        }
        if self.kept.mode == Mode::Convert {
            return;
        }
        raw.events.retain(|e| match e {
            egui::Event::Text(t) => {
                self.typed.extend(t.chars());
                false
            }
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.alt => {
                if *pressed {
                    match key {
                        Key::Enter => self.typed.push('='),
                        Key::Backspace => self.typed.push('\u{8}'),
                        Key::Delete => self.typed.push('\u{7f}'),
                        Key::Escape => self.typed.push('\u{1b}'),
                        _ => {}
                    }
                }
                matches!(key, Key::Tab)
            }
            _ => true,
        });
    }

    fn setting<'a>(rates: &'a Rates) -> Setting<'a> {
        Setting {
            angle: crate::engine::math::angle_unit(),
            rates: (!rates.per_euro.is_empty()).then_some(rates),
        }
    }

    /// The entry with every bracket closed.
    fn whole(&self) -> String {
        let open = self.entry.matches('(').count();
        let shut = self.entry.matches(')').count();
        format!("{}{}", self.entry, ")".repeat(open.saturating_sub(shut)))
    }

    fn work_out(&self) -> Result<Answer, String> {
        let mut names = self.names.clone();
        names.set("ans", self.ans);
        calculator::work_out(&self.whole(), &names, &Self::setting(&self.kept.rates))
    }

    fn press(&mut self, what: &str) {
        self.problem.clear();
        match what {
            "clear" => {
                self.entry.clear();
                self.fresh = false;
            }
            "back" => {
                if self.fresh {
                    self.entry.clear();
                } else {
                    // A name such as "sin(" goes in one piece.
                    let word = self.entry.ends_with('(') || self.entry.ends_with("ans");
                    self.entry.pop();
                    while word && self.entry.ends_with(|c: char| c.is_alphabetic()) {
                        self.entry.pop();
                    }
                }
                self.fresh = false;
            }
            "=" => self.finish(),
            "sign" => {
                let inner = self
                    .entry
                    .strip_prefix("-(")
                    .and_then(|e| e.strip_suffix(')'));
                self.entry = match (inner, self.entry.strip_prefix('-')) {
                    (Some(inner), _) => inner.to_owned(),
                    (None, Some(plain))
                        if plain.bytes().all(|b| b.is_ascii_digit() || b == b'.') =>
                    {
                        plain.to_owned()
                    }
                    _ if self.entry.bytes().all(|b| b.is_ascii_digit() || b == b'.') => {
                        format!("-{}", self.entry)
                    }
                    _ => format!("-({})", self.whole()),
                };
                self.fresh = false;
            }
            _ => {
                let first = what.chars().next().unwrap_or(' ');
                let goes_on = matches!(first, '+' | '-' | '*' | '/' | '^' | '%' | '!');
                if self.fresh && !goes_on {
                    self.entry.clear();
                }
                self.fresh = false;
                if goes_on && self.entry.is_empty() && first != '-' {
                    self.entry.push('0');
                }
                // A second sign replaces the first.
                let sign = |c: char| matches!(c, '+' | '-' | '*' | '/');
                if what.len() == 1 && sign(first) {
                    while self.entry.ends_with(sign) {
                        self.entry.pop();
                    }
                }
                if what == "." {
                    let number = self
                        .entry
                        .rsplit(|c: char| !c.is_ascii_digit() && c != '.')
                        .next();
                    let number = number.unwrap_or("");
                    if number.contains('.') {
                        return;
                    }
                    if number.is_empty() {
                        self.entry.push('0');
                    }
                }
                if self.entry.len() < 400 {
                    self.entry.push_str(what);
                }
            }
        }
    }

    fn finish(&mut self) {
        if self.entry.trim().is_empty() || self.fresh {
            return;
        }
        match self.work_out() {
            Ok(answer) => {
                self.kept.history.push(Done {
                    line: self.pretty(&self.whole()),
                    answer: answer.shown(),
                    value: answer.value,
                });
                let extra = self.kept.history.len().saturating_sub(KEEP);
                self.kept.history.drain(..extra);
                self.ans = answer.value;
                self.entry = "ans".into();
                self.fresh = true;
                self.answers += 1;
                self.save();
            }
            Err(why) => {
                self.problem = if why.is_empty() {
                    crate::i18n::say("Not complete").into()
                } else {
                    why
                };
                self.problems += 1;
            }
        }
    }

    /// As people write it: × and ÷, thousands apart, the last answer as a number.
    fn pretty(&self, entry: &str) -> String {
        let ans = format_grouped(self.ans);
        let text = entry
            .replace("ans", &ans)
            .replace("*10^", "e")
            .replace("sqrt(", "√(")
            .replace("cbrt(", "∛(")
            .replace("pi", "π");
        let mut out = String::new();
        let mut digits = String::new();
        let mut after_point = false;
        let flush = |digits: &mut String, out: &mut String, decimals: bool| {
            let n = digits.len();
            for (i, c) in digits.chars().enumerate() {
                if !decimals && i > 0 && (n - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(c);
            }
            digits.clear();
        };
        for c in text.chars() {
            if c.is_ascii_digit() {
                digits.push(c);
                continue;
            }
            flush(&mut digits, &mut out, after_point);
            after_point = c == '.';
            match c {
                '*' => out.push_str(" × "),
                '/' => out.push_str(" ÷ "),
                '+' => out.push_str(" + "),
                '-' if out.is_empty() || out.ends_with(['(', 'e']) => out.push('−'),
                '-' => out.push_str(" − "),
                c => out.push(c),
            }
        }
        flush(&mut digits, &mut out, after_point);
        out
    }

    fn fetch_rates(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.download = Some(rx);
        self.rates_note.clear();
        let ctx = ctx.clone();
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            let _ = tx.send(download_rates());
            ctx.request_repaint();
        });
    }
}

fn download_rates() -> Result<Rates, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .https_only(true)
        .build()
        .into();
    let mut answer = agent.get(units::RATES_ADDRESS).call().map_err(|_| {
        crate::i18n::say("The European Central Bank could not be reached").to_owned()
    })?;
    let text = answer
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_string()
        .map_err(|_| crate::i18n::say("The download stopped").to_owned())?;
    Rates::read(&text).ok_or_else(|| crate::i18n::say("The rates could not be read").to_owned())
}

enum Out {
    Page(String),
    Copy(String),
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    let mut me = std::mem::take(&mut app.calculator);
    let shown = motion::popover_progress(ctx, Id::unique("calculator_open"), me.open);
    let mut out = None;
    if me.open || shown > 0.01 {
        out = window(ctx, &mut me, shown);
    }
    app.calculator = me;
    match out {
        Some(Out::Copy(text)) => {
            ctx.copy_text(text);
            app.notify("Copied");
        }
        Some(Out::Page(text)) => to_page(app, text),
        None => {}
    }
}

fn to_page(app: &mut NoteSysApp, text: String) {
    let tab = app.active_tab;
    let open = app.screen == super::state::AppScreen::Workspace;
    let Some(doc) = app.open_docs.get_mut(tab).filter(|_| open) else {
        app.notify("Open a notebook first");
        return;
    };
    let at = doc.active_page;
    if doc.notebook.pages.get(at).is_none() {
        return;
    }
    doc.push_undo_snapshot(at);
    let id = uuid::Uuid::new_v4();
    let rows = text.lines().count() as f32;
    // Under the last one, so that several answers make a list.
    let page = &mut doc.notebook.pages[at];
    let y = page
        .text_boxes
        .iter()
        .map(|b| b.y + b.height + 2.0)
        .fold(24.0, f32::max);
    let (_, high) = page.effective_dimensions_mm();
    let y = y.min((high - 12.0 - rows * 7.0).max(0.0));
    page.text_boxes.push(crate::model::ink::TextBox {
        id,
        x: 20.0,
        y,
        width: 120.0,
        height: 5.0 + rows * 7.0,
        text,
        ..Default::default()
    });
    doc.active_text_box_id = Some(id);
    app.notify("Added to the page");
}

fn window(ctx: &egui::Context, me: &mut Calculator, shown: f32) -> Option<Out> {
    let mut out = None;
    let columns = if me.kept.mode == Mode::Scientific {
        10.0
    } else {
        4.0
    };
    let body = match me.kept.mode {
        Mode::Notes | Mode::Convert => 340.0,
        _ => columns * KEY + (columns - 1.0) * GAP,
    };
    let body = motion::spring_to(ctx, Id::unique("calculator_wide"), body, 0.32, 0.9);
    let side = motion::tween(
        ctx,
        Id::unique("calculator_history"),
        if me.show_history && matches!(me.kept.mode, Mode::Basic | Mode::Scientific) {
            SIDE
        } else {
            0.0
        },
        0.22,
        motion::EASE_OUT,
    );
    let id = Id::unique("calculator");
    let screen = ctx.content_rect().shrink(12.0);
    let start = me
        .corner
        .unwrap_or_else(|| pos2(screen.right() - 320.0, screen.top() + 96.0));
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .default_pos(start)
        .default_size(vec2(body, 470.0))
        .movable(true)
        .constrain_to(screen)
        .show(ctx, |ui| {
            ui.set_opacity(shown);
            surfaces::frame(ui, 26, surfaces::Elevation::Sheet, Margin::same(16), |ui| {
                ui.set_width(body + side);
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                head(ui, me);
                ui.add_space(2.0);
                let left = ui.next_widget_position();
                let inner = ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(left, vec2(body, 10.0)))
                        .layout(egui::Layout::top_down(Align::Min)),
                    |ui| match me.kept.mode {
                        Mode::Basic | Mode::Scientific => keys(ui, me, &mut out),
                        Mode::Notes => notes(ui, me, &mut out),
                        Mode::Convert => conversions(ui, me, &mut out),
                    },
                );
                if side > 4.0 {
                    let r = inner.response.rect;
                    let at = Rect::from_min_max(
                        pos2(left.x + body + 16.0, r.top()),
                        pos2(left.x + body + side, r.bottom()),
                    );
                    history(ui, at, me, side / SIDE);
                }
            });
        });
    let rect = area.response.rect;
    me.corner = Some(rect.min);
    let anchor = me.from.unwrap_or(rect.center_top());
    let anchor = anchor.clamp(rect.min, rect.max);
    motion::pop_layer(ctx, area.response.layer_id, id, anchor, 0.9);
    if let Some(at) = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) {
        me.active = rect.contains(at);
    }
    for c in std::mem::take(&mut me.typed) {
        match c {
            '=' => me.press("="),
            '\u{8}' => me.press("back"),
            '\u{7f}' => me.press("clear"),
            '\u{1b}' if me.entry.is_empty() => {
                me.open = false;
                me.active = false;
                me.save();
            }
            '\u{1b}' => me.press("clear"),
            ',' => me.press("."),
            '×' => me.press("*"),
            '÷' | ':' => me.press("/"),
            '−' => me.press("-"),
            c if c.is_ascii_alphanumeric() || "+-*/^%!(). ".contains(c) => {
                me.press(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
        ctx.request_repaint();
    }
    out
}

/// The accent, dark or light enough to be read on the window.
fn accent_ink() -> Color32 {
    readable_on(
        accent_color(),
        if is_dark() {
            Color32::from_gray(38)
        } else {
            Color32::WHITE
        },
    )
}

fn head(ui: &mut Ui, me: &mut Calculator) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let title = RichText::new(crate::i18n::say("Calculator"))
            .size(15.0)
            .family(semibold_family());
        ui.add(egui::Label::new(title.color(text_primary())).selectable(false));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if dark_icon_button(ui, IconKind::Close, false, crate::i18n::say("Close"), 26.0)
                .clicked()
            {
                me.open = false;
                me.active = false;
                me.save();
            }
            let sums = matches!(me.kept.mode, Mode::Basic | Mode::Scientific);
            if sums
                && dark_icon_button(
                    ui,
                    IconKind::Clock,
                    me.show_history,
                    crate::i18n::say("History"),
                    26.0,
                )
                .clicked()
            {
                me.show_history = !me.show_history;
            }
        });
    });
    let names = [
        (Mode::Basic, crate::i18n::say("Basic")),
        (Mode::Scientific, crate::i18n::say("Sci")),
        (Mode::Notes, crate::i18n::say("Notes")),
        (Mode::Convert, crate::i18n::say("Units")),
    ];
    if widgets::segmented(ui, &mut me.kept.mode, &names) && me.kept.mode != Mode::Scientific {
        me.second = false;
    }
}

fn display(ui: &mut Ui, me: &Calculator, out: &mut Option<Out>) {
    let (rect, press) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::click());
    let ctx = ui.ctx().clone();
    let shake = motion::shake_offset(&ctx, Id::unique("calculator_no"), me.problems);
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let main = if me.entry.is_empty() {
        "0".to_owned()
    } else {
        me.pretty(&me.entry)
    };
    // As large as fits. Longer than that, and the end of it stays in sight.
    let measure = |size: f32| {
        painter.layout_no_wrap(
            main.clone(),
            FontId::new(size, display_family()),
            text_primary(),
        )
    };
    let mut line = measure(46.0);
    if line.size().x > rect.width() {
        line = measure((46.0 * rect.width() / line.size().x).max(20.0));
    }
    let right = rect.right() + shake;
    // A new answer comes up from below, where the sum was.
    let come = motion::enter_progress(&ctx, Id::unique(("calculator_answer", me.answers)));
    let lift = if me.fresh { (1.0 - come) * 14.0 } else { 0.0 };
    let color = text_primary().gamma_multiply(if me.fresh { come.clamp(0.0, 1.0) } else { 1.0 });
    let at = pos2(right - line.size().x, rect.bottom() - line.size().y + lift);
    painter.galley_with_override_text_color(at, line, color);
    let small = if !me.problem.is_empty() {
        me.problem.clone()
    } else if me.fresh {
        me.kept
            .history
            .last()
            .map(|d| d.line.clone())
            .unwrap_or_default()
    } else if me
        .entry
        .contains(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
    {
        me.work_out()
            .map(|a| format!("= {}", a.shown()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let font = FontId::proportional(14.0);
    let mut small = painter.layout_no_wrap(small, font, text_muted());
    if small.size().x > rect.width() {
        let size = (14.0 * rect.width() / small.size().x).max(9.0);
        let text = small.text().to_owned();
        small = painter.layout_no_wrap(text, FontId::proportional(size), text_muted());
    }
    // Whoever types sin(30) wants to know which 30 that was.
    let angles = me.kept.mode == Mode::Scientific
        || ["sin", "cos", "tan"]
            .iter()
            .any(|f| small.text().contains(f));
    let at = pos2((right - small.size().x).max(rect.left()), rect.top() + 4.0);
    painter.galley(at, small, text_muted());
    if angles {
        let degrees = crate::engine::math::angle_unit() == MathAngleUnit::Degrees;
        let unit = if degrees {
            crate::i18n::say("Degrees")
        } else {
            crate::i18n::say("Radians")
        };
        let font = FontId::proportional(12.0);
        let at = rect.left_top() + vec2(4.0, 5.0);
        painter.text(at, Align2::LEFT_TOP, unit, font, text_muted());
    }
    press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &main));
    if press.tip("Click to copy").clicked() {
        *out = Some(Out::Copy(match me.fresh {
            true => format_grouped(me.ans).replace(',', ""),
            false => main,
        }));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Digit,
    Quiet,
    Sign,
}

fn key(ui: &mut Ui, label: &str, look: Look, wide: f32, hint: &str) -> bool {
    let (rect, press) = ui.allocate_exact_size(vec2(wide, KEY), Sense::click());
    let ctx = ui.ctx().clone();
    let down = press.is_pointer_button_down_on();
    // It gives under the finger and springs back.
    let give = motion::spring_to(
        &ctx,
        press.id.with("give"),
        if down { 1.0 } else { 0.0 },
        0.22,
        0.62,
    );
    let over = motion::hover_fade(&ctx, press.id.with("over"), press.hovered());
    let accent = accent_color();
    let ink = text_primary();
    let (fill, text) = match look {
        Look::Digit => (ink.gamma_multiply(0.075 + 0.04 * over), ink),
        Look::Quiet => (ink.gamma_multiply(0.15 + 0.05 * over), ink),
        Look::Sign => (accent, ink_on(accent)),
    };
    let light = if is_dark() { 60.0 } else { 110.0 };
    let r = rect.shrink(1.6 * give);
    let painter = ui.painter();
    painter.rect_filled(r, r.height() * 0.5, fill);
    if give > 0.01 {
        let glow = Color32::from_white_alpha((light * give.clamp(0.0, 1.0)) as u8);
        painter.rect_filled(r, r.height() * 0.5, glow);
    }
    let size = match label.chars().count() {
        1 if look != Look::Quiet => 23.0,
        1 | 2 => 18.0,
        3 | 4 => 14.5,
        _ => 13.0,
    };
    let font = FontId::new(size * (1.0 - 0.05 * give), semibold_family());
    painter.text(r.center(), Align2::CENTER_CENTER, label, font, text);
    let spoken = if hint.is_empty() { label } else { hint };
    press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, spoken));
    let press = if hint.is_empty() {
        press
    } else {
        press.tip(hint)
    };
    press.clicked()
}

fn keys(ui: &mut Ui, me: &mut Calculator, out: &mut Option<Out>) {
    use Look::{Digit, Quiet, Sign};
    display(ui, me, out);
    let clear = if me.entry.is_empty() || me.fresh {
        ("AC", "clear")
    } else {
        ("⌫", "back")
    };
    let digits: [&[(&str, &str, Look)]; 5] = [
        &[
            (clear.0, clear.1, Quiet),
            ("±", "sign", Quiet),
            ("%", "%", Quiet),
            ("÷", "/", Sign),
        ],
        &[
            ("7", "7", Digit),
            ("8", "8", Digit),
            ("9", "9", Digit),
            ("×", "*", Sign),
        ],
        &[
            ("4", "4", Digit),
            ("5", "5", Digit),
            ("6", "6", Digit),
            ("−", "-", Sign),
        ],
        &[
            ("1", "1", Digit),
            ("2", "2", Digit),
            ("3", "3", Digit),
            ("+", "+", Sign),
        ],
        &[("0", "0", Digit), (".", ".", Digit), ("=", "=", Sign)],
    ];
    let degrees = crate::engine::math::angle_unit() == MathAngleUnit::Degrees;
    let turn = if degrees {
        (crate::i18n::say("Rad"), "@rad")
    } else {
        (crate::i18n::say("Deg"), "@deg")
    };
    let first: [[(&str, &str, &str); 6]; 5] = [
        [
            ("(", "(", ""),
            (")", ")", ""),
            ("mc", "@mc", crate::i18n::say("Clear memory")),
            ("m+", "@m+", crate::i18n::say("Add to memory")),
            ("m−", "@m-", crate::i18n::say("Subtract from memory")),
            ("mr", "@mr", crate::i18n::say("Memory")),
        ],
        [
            ("2nd", "@2nd", crate::i18n::say("Other functions")),
            ("x²", "^2", ""),
            ("x³", "^3", ""),
            ("xʸ", "^", crate::i18n::say("Power")),
            ("eˣ", "e^", ""),
            ("10ˣ", "10^", ""),
        ],
        [
            ("1/x", "^(-1)", ""),
            ("√", "sqrt(", crate::i18n::say("Square root")),
            ("∛", "cbrt(", crate::i18n::say("Cube root")),
            ("ʸ√x", "^(1/", crate::i18n::say("Any root")),
            ("ln", "ln(", ""),
            ("log", "log10(", ""),
        ],
        [
            ("x!", "!", crate::i18n::say("Factorial")),
            ("sin", "sin(", ""),
            ("cos", "cos(", ""),
            ("tan", "tan(", ""),
            ("e", "e", ""),
            ("EE", "*10^", crate::i18n::say("Times ten to the power")),
        ],
        [
            (
                crate::i18n::say("Rand"),
                "@rand",
                crate::i18n::say("Random number"),
            ),
            ("sinh", "sinh(", ""),
            ("cosh", "cosh(", ""),
            ("tanh", "tanh(", ""),
            ("π", "pi", ""),
            (turn.0, turn.1, crate::i18n::say("Angles")),
        ],
    ];
    let other = |label: &str| {
        Some(match label {
            "eˣ" => ("2ˣ", "2^"),
            "ln" => ("log₂", "log2("),
            "sin" => ("sin⁻¹", "asin("),
            "cos" => ("cos⁻¹", "acos("),
            "tan" => ("tan⁻¹", "atan("),
            "sinh" => ("sinh⁻¹", "asinh("),
            "cosh" => ("cosh⁻¹", "acosh("),
            "tanh" => ("tanh⁻¹", "atanh("),
            _ => return None,
        })
    };
    let mut hit: Option<&str> = None;
    let science = me.kept.mode == Mode::Scientific;
    for (row, basic) in digits.iter().enumerate() {
        ui.horizontal(|ui| {
            if science {
                for (label, what, hint) in first[row] {
                    let (label, what) = other(label).filter(|_| me.second).unwrap_or((label, what));
                    let look = if what == "@2nd" && me.second {
                        Sign
                    } else {
                        Quiet
                    };
                    if key(ui, label, look, KEY, hint) {
                        hit = Some(what);
                    }
                }
            }
            for &(label, what, look) in *basic {
                let wide = if what == "0" { KEY * 2.0 + GAP } else { KEY };
                if key(ui, label, look, wide, "") {
                    hit = Some(what);
                }
            }
        });
    }
    if let Some(what) = hit {
        match what {
            "@2nd" => me.second = !me.second,
            "@rad" => crate::engine::math::set_angle_unit(MathAngleUnit::Radians),
            "@deg" => crate::engine::math::set_angle_unit(MathAngleUnit::Degrees),
            "@mc" => me.kept.memory = 0.0,
            "@m+" | "@m-" => {
                if let Ok(a) = me.work_out() {
                    me.kept.memory += if what == "@m+" { a.value } else { -a.value };
                }
            }
            "@mr" => me.press(&format!("{}", me.kept.memory)),
            "@rand" => {
                let bits = (uuid::Uuid::new_v4().as_u128() >> 64) as u32;
                me.press(&format!("{:.6}", f64::from(bits) / 4_294_967_296.0));
            }
            what => me.press(what),
        }
    }
    let ready = me.fresh && !me.kept.history.is_empty();
    let there = motion::tween(
        ui.ctx(),
        Id::unique("calculator_use"),
        if ready { 1.0 } else { 0.0 },
        0.18,
        motion::EASE_OUT,
    );
    if there > 0.01 {
        let last = me.kept.history.last().cloned();
        ui.scope(|ui| {
            ui.multiply_opacity(there);
            ui.set_max_height(32.0 * there);
            if widgets::full_width_button(
                ui,
                Some(IconKind::AddPage),
                crate::i18n::say("Put on page"),
                false,
                false,
            )
            .clicked()
                && let Some(d) = last
            {
                *out = Some(Out::Page(format!("{} = {}", d.line, d.answer)));
            }
        });
    }
}

fn history(ui: &mut Ui, at: Rect, me: &mut Calculator, shown: f32) {
    let mut use_it = None;
    let mut clear = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
        ui.set_clip_rect(at.intersect(ui.clip_rect()));
        ui.multiply_opacity(shown);
        if me.kept.history.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(crate::i18n::say("Your sums will be here"))
                        .size(12.5)
                        .color(text_muted()),
                );
            });
            return;
        }
        let list = at.height() - 34.0;
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for d in &me.kept.history {
                    let wide = ui.available_width();
                    let (r, press) = ui.allocate_exact_size(vec2(wide, 44.0), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let over = motion::hover_fade(ui.ctx(), press.id, press.hovered());
                    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                    p.rect_filled(r, 10.0, text_primary().gamma_multiply(0.07 * over));
                    let right = r.right() - 8.0;
                    let small = FontId::proportional(11.5);
                    let big = FontId::new(16.0, semibold_family());
                    let top = pos2(right, r.top() + 5.0);
                    p.text(top, Align2::RIGHT_TOP, &d.line, small, text_muted());
                    let low = pos2(right, r.bottom() - 4.0);
                    p.text(low, Align2::RIGHT_BOTTOM, &d.answer, big, text_primary());
                    if press.tip("Go on with this").clicked() {
                        use_it = Some(d.value);
                    }
                }
            });
        clear =
            widgets::full_width_button(ui, None, crate::i18n::say("Clear history"), false, false)
                .clicked();
    });
    if let Some(value) = use_it {
        me.ans = value;
        me.entry = "ans".into();
        me.fresh = false;
        me.problem.clear();
    }
    if clear {
        me.kept.history.clear();
        me.entry.clear();
        me.fresh = false;
        me.save();
    }
}

fn notes(ui: &mut Ui, me: &mut Calculator, out: &mut Option<Out>) {
    let answers = calculator::work_out_sheet(&me.kept.notes, &Calculator::setting(&me.kept.rates));
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .min_scrolled_height(320.0)
        .show(ui, |ui| {
            let wide = ui.available_width();
            let edit = egui::TextEdit::multiline(&mut me.kept.notes)
                .font(FontId::proportional(16.0))
                .frame(egui::Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(wide - 110.0)
                .desired_rows(12)
                .hint_text("rent = 850\nPower: 60\ntotal\n\n15% of 60\n5 km in miles")
                .show(ui);
            // Each answer stands beside the last row of its line.
            let mut line = 0;
            for row in &edit.galley.rows {
                if !row.ends_with_newline
                    && !std::ptr::eq(row, edit.galley.rows.last().unwrap_or(row))
                {
                    continue;
                }
                if let Some(Some(a)) = answers.get(line) {
                    let y = edit.galley_pos.y + row.rect().center().y;
                    let at = pos2(edit.galley_pos.x + wide, y);
                    let font = FontId::new(15.0, semibold_family());
                    ui.painter()
                        .text(at, Align2::RIGHT_CENTER, a.shown(), font, accent_ink());
                }
                line += 1;
            }
        });
    let with_answers = || {
        let rows = me.kept.notes.lines().zip(&answers);
        let rows = rows.map(|(line, a)| match a {
            // "rent = 850" says it already.
            Some(a) if !line.trim_end().ends_with(&a.shown().replace(',', "")) => {
                format!("{} = {}", line.trim_end().trim_end_matches('='), a.shown())
            }
            _ => line.to_owned(),
        });
        rows.collect::<Vec<_>>().join("\n")
    };
    ui.columns(2, |sides| {
        let button = |ui: &mut Ui, icon, label| {
            widgets::full_width_button(ui, Some(icon), label, false, false).clicked()
        };
        if button(&mut sides[0], IconKind::Copy, crate::i18n::say("Copy")) {
            *out = Some(Out::Copy(with_answers()));
        }
        if button(
            &mut sides[1],
            IconKind::AddPage,
            crate::i18n::say("Put on page"),
        ) {
            *out = Some(Out::Page(with_answers()));
        }
    });
}

fn conversions(ui: &mut Ui, me: &mut Calculator, out: &mut Option<Out>) {
    if let Some(Ok(said)) = me.download.as_ref().map(mpsc::Receiver::try_recv) {
        me.download = None;
        match said {
            Ok(rates) => {
                me.kept.rates = rates;
                me.save();
            }
            Err(why) => me.rates_note = crate::i18n::heard(&why).into_owned(),
        }
    }
    let kind = units::find(&me.kept.from).map_or(Kind::Money, |u| u.kind);
    let mut chosen = kind;
    let kinds = Kind::ALL.map(|k| (k, crate::i18n::say(k.label())));
    let wide = ui.available_width();
    widgets::dropdown_sized(
        ui,
        "calculator_kind",
        crate::i18n::say(kind.label()),
        &mut chosen,
        &kinds,
        wide,
    );
    if chosen != kind {
        let mut of = units::UNITS
            .iter()
            .filter(|u| u.kind == chosen)
            .map(|u| u.sign);
        let (a, b) = (of.next().unwrap_or("EUR"), of.next().unwrap_or("USD"));
        (me.kept.from, me.kept.to) = (a.to_owned(), b.to_owned());
    }
    let money = chosen == Kind::Money;
    if money && me.kept.rates.per_euro.is_empty() {
        ui.add_space(6.0);
        ui.label(
            RichText::new(crate::i18n::say("Currencies need the daily rates of the European Central Bank. Only that one list is downloaded, and only when you ask."))
                .size(13.0)
                .color(text_muted()),
        );
        rates_button(ui, me, crate::i18n::say("Download rates"));
        return;
    }
    let choices: Vec<(String, String)> = if money {
        me.kept
            .rates
            .per_euro
            .keys()
            .map(|c| (c.clone(), c.clone()))
            .collect()
    } else {
        let of = units::UNITS.iter().filter(|u| u.kind == chosen);
        of.map(|u| {
            (
                u.sign.to_owned(),
                format!("{} ({})", crate::i18n::say(u.name), u.sign),
            )
        })
        .collect()
    };
    let items: Vec<(usize, &str)> = choices.iter().map(|c| c.1.as_str()).enumerate().collect();
    let pick = |ui: &mut Ui, id: &str, value: &mut String| {
        let mut at = choices.iter().position(|c| c.0 == *value).unwrap_or(0);
        let named = items.get(at).map_or("", |c| c.1);
        if widgets::dropdown_sized(ui, id, named, &mut at, &items, wide)
            && let Some((sign, _)) = choices.get(at)
        {
            value.clone_from(sign);
        }
    };
    pick(ui, "calculator_from", &mut me.kept.from);
    ui.add(
        egui::TextEdit::singleline(&mut me.kept.amount)
            .font(FontId::new(28.0, display_family()))
            .margin(Margin::symmetric(12, 8))
            .desired_width(f32::INFINITY),
    );
    let line = crate::i18n::fill(
        "({}) {} in {}",
        &[&me.kept.amount, &me.kept.from, &me.kept.to],
    );
    let answer = if money {
        calculator::work_out(
            &me.kept.amount,
            &Names::default(),
            &Calculator::setting(&me.kept.rates),
        )
        .ok()
        .and_then(|a| me.kept.rates.convert(a.value, &me.kept.from, &me.kept.to))
        .map(|value| Answer {
            value,
            unit: me.kept.to.clone(),
        })
    } else {
        calculator::work_out(
            &line,
            &Names::default(),
            &Calculator::setting(&me.kept.rates),
        )
        .ok()
    };
    ui.vertical_centered(|ui| {
        if dark_icon_button(ui, IconKind::Swap, false, crate::i18n::say("Swap"), 32.0).clicked() {
            std::mem::swap(&mut me.kept.from, &mut me.kept.to);
        }
    });
    pick(ui, "calculator_to", &mut me.kept.to);
    let text = answer
        .as_ref()
        .map_or_else(|| "–".to_owned(), Answer::shown);
    let (r, press) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let font = |size| FontId::new(size, display_family());
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font(28.0), accent_ink());
    let size = (28.0 * (r.width() - 24.0) / galley.size().x.max(1.0)).min(28.0);
    let at = pos2(r.left() + 12.0, r.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, &text, font(size), accent_ink());
    if press.tip("Click to copy").clicked() && answer.is_some() {
        *out = Some(Out::Copy(text));
    }
    if money {
        let day = crate::i18n::fill("European Central Bank, {}", &[&me.kept.rates.day]);
        ui.label(RichText::new(day).size(11.5).color(text_muted()));
        rates_button(ui, me, crate::i18n::say("Get today's rates"));
    }
}

fn rates_button(ui: &mut Ui, me: &mut Calculator, label: &str) {
    let busy = me.download.is_some();
    let label = if busy {
        crate::i18n::say("Downloading…")
    } else {
        label
    };
    ui.add_enabled_ui(!busy, |ui| {
        if widgets::full_width_button(ui, Some(IconKind::Cloud), label, false, false).clicked() {
            me.fetch_rates(ui.ctx());
        }
    });
    if !me.rates_note.is_empty() {
        ui.label(RichText::new(&me.rates_note).size(12.0).color(text_muted()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(keys: &str) -> (String, String) {
        let mut c = Calculator {
            loaded: true,
            ..Default::default()
        };
        for k in keys.split(' ') {
            // Without the file in the user's folder.
            if k == "=" {
                let a = c.work_out().map_or_else(
                    |e| e,
                    |a| {
                        c.ans = a.value;
                        a.shown()
                    },
                );
                c.entry = "ans".into();
                c.fresh = true;
                assert_eq!(c.pretty("ans"), a);
            } else {
                c.press(k);
            }
        }
        let result = c.work_out().map_or_else(|e| e, |a| a.shown());
        (c.pretty(&c.entry), result)
    }

    #[test]
    fn keys_make_sums() {
        let is = |keys: &str, line: &str, answer: &str| {
            assert_eq!(after(keys), (line.to_owned(), answer.to_owned()), "{keys}");
        };
        is("1 2 0 0 * 3", "1,200 × 3", "3,600");
        is("5 + * 2", "5 × 2", "10");
        is(". 5", "0.5", "0.5");
        is("1 . 2 . 3", "1.23", "1.23");
        is("8 sign", "−8", "-8");
        is("8 sign sign", "8", "8");
        is("sqrt( 9", "√(9", "3");
        is("1 2 3 back", "12", "12");
        is("sin( back", "", "");
        // Nothing is lost between two sums.
        is("1 / 3 = * 3", "0.333333333 × 3", "1");
        is("2 + 3 = 7", "7", "7");
    }
}
