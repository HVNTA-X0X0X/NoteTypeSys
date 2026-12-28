//! How good a new password is, shown while it is typed.

use egui::{CornerRadius, Rect, RichText, Sense, Ui, pos2, vec2};

use super::motion;
use super::theme::*;

/// What everybody tries first.
const COMMON: &[&str] = &[
    "password",
    "passwort",
    "qwerty",
    "qwertz",
    "letmein",
    "welcome",
    "admin",
    "iloveyou",
    "monkey",
    "dragon",
    "football",
    "master",
    "login",
    "hello",
    "hallo",
    "secret",
    "sunshine",
    "princess",
    "asdf",
    "yxcv",
    "zxcv",
    "abc",
    "notetypesys",
    "notes",
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Strength {
    TooEasy,
    Weak,
    Good,
    Strong,
}

/// Roughly how many bits have to be guessed. Careful rather than generous: words, runs such as 1234
/// and repeated signs count for little.
fn bits(text: &str) -> f32 {
    let plain: String = text
        .to_lowercase()
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | '!' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            c => c,
        })
        .collect();
    let mut left = plain.as_str();
    let mut sum = 0.0;
    let mut signs = text.chars();
    let mut word: Vec<char> = Vec::new();
    let mut before: Option<char> = None;
    let close = |word: &mut Vec<char>| {
        let vowels = word
            .iter()
            .filter(|c| "aeiouyäöüAEIOUY".contains(**c))
            .count();
        let share = vowels as f32 / word.len().max(1) as f32;
        let each = 4.7 * word.len() as f32;
        let reads = word.len() >= 3 && (0.2..=0.65).contains(&share);
        word.clear();
        // One of some ten thousand words, longer ones a little more.
        if reads { each.min(13.0) } else { each }
    };
    while let Some(c) = signs.next() {
        if let Some(known) = COMMON.iter().find(|w| left.starts_with(**w)) {
            sum += close(&mut word) + 4.0;
            let len = known.chars().count();
            before = signs.clone().nth(len.saturating_sub(2)).or(Some(c));
            for _ in 1..len {
                signs.next();
            }
            left = &left[known.len()..];
            continue;
        }
        let mut rest = left.chars();
        rest.next();
        left = rest.as_str();
        let step = before.map(|b| (c as i64 - b as i64).abs());
        before = Some(c);
        if matches!(step, Some(0 | 1)) {
            sum += close(&mut word) + 1.0;
        } else if c.is_alphabetic() {
            if c.is_uppercase() && !word.is_empty() {
                sum += 1.0;
            }
            word.push(c);
        } else {
            sum += close(&mut word) + if c.is_ascii_digit() { 3.3 } else { 5.0 };
        }
    }
    sum + close(&mut word)
}

pub fn strength(text: &str) -> Strength {
    match bits(text) {
        b if b < 26.0 => Strength::TooEasy,
        b if b < 40.0 => Strength::Weak,
        b if b < 60.0 => Strength::Good,
        _ => Strength::Strong,
    }
}

/// Four lines that fill up, and one hint. Draws nothing while there is no password.
pub fn meter(ui: &mut Ui, text: &str, width: f32) {
    if text.is_empty() {
        return;
    }
    let strength = strength(text);
    let pal = design_palette();
    let (steps, color, hint) = match strength {
        Strength::TooEasy => (1.0, pal.danger, crate::i18n::say("Too easy to guess")),
        Strength::Weak => (
            2.0,
            pal.warning,
            crate::i18n::say("Weak. A few more words help most"),
        ),
        Strength::Good => (3.0, pal.success, crate::i18n::say("Good")),
        Strength::Strong => (4.0, pal.success, crate::i18n::say("Strong")),
    };
    ui.vertical(|ui| {
        ui.add_space(4.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
        let id = resp.id.with("strength");
        let full = motion::spring_to(ui.ctx(), id, steps, 0.3, 1.0);
        let gap = 4.0;
        let one = (width - 3.0 * gap) / 4.0;
        for i in 0..4 {
            let left = rect.left() + (one + gap) * i as f32;
            let part = Rect::from_min_size(pos2(left, rect.top()), vec2(one, rect.height()));
            let round = CornerRadius::same(2);
            ui.painter().rect_filled(part, round, fill_control());
            let share = (full - i as f32).clamp(0.0, 1.0);
            if share > 0.0 {
                let part = Rect::from_min_size(part.min, vec2(one * share, rect.height()));
                ui.painter().rect_filled(part, round, token_color(color));
            }
        }
        ui.label(RichText::new(hint).size(11.5).color(text_secondary()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_runs_and_repeats_do_not_count_as_strong() {
        for bad in [
            "",
            "123456789012",
            "aaaaaaaaaaaaaaa",
            "Passw0rd!",
            "qwertz123",
            "hallo2024",
        ] {
            assert_eq!(strength(bad), Strength::TooEasy, "{bad}: {}", bits(bad));
        }
        assert!(strength("elephant42") <= Strength::Weak);
        assert!(strength("correct horse battery staple") >= Strength::Strong);
        assert!(strength("x7#Kq!vR92mZp") >= Strength::Good);
        // Signs of several bytes, and a known word in the middle.
        assert!(strength("äöü€password🙂漢字") >= Strength::Weak);
    }
}
