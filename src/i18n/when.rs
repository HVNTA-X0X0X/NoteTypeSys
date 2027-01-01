//! How dates and times are written. Everything the app shows goes through here (mostly by
//! [`super::Said`]), so that the two choices in Settings count everywhere.
//!
//! A pattern is an English one of `chrono`, such as `%A, %-d %B`. With both choices on
//! "Automatic" it is written the way the language of the app does it.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{Locale, date_pattern};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle {
    #[default]
    Automatic,
    /// Wednesday 30 December 2026
    Full,
    /// Wed 30 Dec 2026
    Short,
    /// 30 December 2026
    Long,
    /// 03.02.2026
    Dotted,
    /// 3.2.2026
    Bare,
}

impl DateStyle {
    pub const ALL: [Self; 6] = [
        Self::Automatic,
        Self::Full,
        Self::Short,
        Self::Long,
        Self::Dotted,
        Self::Bare,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeStyle {
    #[default]
    Automatic,
    /// 9.31
    Dot,
    /// 09.31
    DotPadded,
    /// 9:31
    Colon,
    /// 09:31
    ColonPadded,
}

impl TimeStyle {
    pub const ALL: [Self; 5] = [
        Self::Automatic,
        Self::Dot,
        Self::DotPadded,
        Self::Colon,
        Self::ColonPadded,
    ];

    fn form(self) -> Option<&'static str> {
        match self {
            Self::Automatic => None,
            Self::Dot => Some("%-H.%M"),
            Self::DotPadded => Some("%H.%M"),
            Self::Colon => Some("%-H:%M"),
            Self::ColonPadded => Some("%H:%M"),
        }
    }
}

static DATE: AtomicU8 = AtomicU8::new(0);
static TIME: AtomicU8 = AtomicU8::new(0);

/// Called when the preferences are read, and when the choice changes in Settings.
pub fn choose(date: DateStyle, time: TimeStyle) {
    DATE.store(date as u8, Relaxed);
    TIME.store(time as u8, Relaxed);
}

pub(super) fn chosen() -> (DateStyle, TimeStyle) {
    (
        DateStyle::ALL[usize::from(DATE.load(Relaxed)) % DateStyle::ALL.len()],
        TimeStyle::ALL[usize::from(TIME.load(Relaxed)) % TimeStyle::ALL.len()],
    )
}

/// Whether either choice is other than "Automatic".
pub fn is_chosen() -> bool {
    chosen() != (DateStyle::Automatic, TimeStyle::Automatic)
}

/// The directives of a pattern: where each starts and ends, and its letter.
fn directives(pattern: &str) -> Vec<(usize, usize, char)> {
    let mut out = Vec::new();
    let mut letters = pattern.char_indices();
    while let Some((at, c)) = letters.next() {
        if c != '%' {
            continue;
        }
        for (i, c) in letters.by_ref() {
            if c != '-' && c != '#' {
                if c != '%' {
                    out.push((at, i + c.len_utf8(), c));
                }
                break;
            }
        }
    }
    out
}

/// The pattern to hand to `chrono` for one day, in the chosen styles.
///
/// A full date (with its year) is written exactly as chosen. Where a place only has room for the
/// day and the month, it stays without the year, and keeps its weekday if it had one.
pub(super) fn pattern(
    locale: Locale,
    (date, time): (DateStyle, TimeStyle),
    english: &str,
    month: u32,
    weekday: u32,
) -> String {
    let mut english = english.to_owned();
    if let Some(form) = time.form() {
        for from in ["%-H:%M", "%H:%M", "%H.%M", "%-H.%M"] {
            if english.contains(from) {
                english = english.replace(from, form);
                break;
            }
        }
    }
    let natural = || date_pattern(locale, &english, month, weekday);
    if date == DateStyle::Automatic {
        return natural();
    }
    let parts: Vec<_> = directives(&english)
        .into_iter()
        .filter(|d| "aAdbBmyY".contains(d.2))
        .collect();
    let has = |of: &str| parts.iter().any(|d| of.contains(d.2));
    // A month alone, a weekday alone and so on have no form to choose.
    if !has("d") || !has("bBm") {
        return natural();
    }
    let year = has("yY");
    let numbers = matches!(date, DateStyle::Dotted | DateStyle::Bare);
    // The short numbers under a chart stay numbers.
    if !numbers && !year && !has("bB") {
        return natural();
    }
    let start = parts[0].0;
    let mut end = parts[parts.len() - 1].1;
    if english[end..].starts_with('.') {
        end += 1;
    }
    let worded = |canon: &str| {
        date_pattern(locale, canon, month, weekday)
            .replace(", ", " ")
            .replace("، ", " ")
    };
    let middle = match date {
        DateStyle::Full if year => worded("%A, %-d %B %Y"),
        DateStyle::Full if has("aA") => worded("%A, %-d %B"),
        DateStyle::Short if year => worded("%a %-d %b %Y"),
        DateStyle::Short if has("aA") => worded("%a, %-d %b"),
        DateStyle::Short => worded("%-d %b"),
        DateStyle::Long if year => worded("%-d %B %Y"),
        DateStyle::Long if has("aA") => worded("%A, %-d %B"),
        DateStyle::Full | DateStyle::Long => worded("%-d %B"),
        _ => {
            let form = match (date == DateStyle::Dotted, year) {
                (true, true) => "%d.%m.%Y",
                (true, false) => "%d.%m.",
                (false, true) => "%-d.%-m.%Y",
                (false, false) => "%-d.%-m.",
            };
            match parts.iter().find(|d| "aA".contains(d.2)) {
                Some(d) if !year => {
                    let name = if d.2 == 'A' { "%A" } else { "%a" };
                    let name = date_pattern(locale, name, month, weekday);
                    format!("{name} {form}")
                }
                _ => form.to_owned(),
            }
        }
    };
    format!("{}{middle}{}", &english[..start], &english[end..])
}

/// A date and time that must not follow the choices: it becomes part of a name that is kept.
pub fn kept(at: chrono::NaiveDateTime, english: &str) -> String {
    let day = at.weekday().num_days_from_monday();
    at.format(&date_pattern(super::active(), english, at.month(), day))
        .to_string()
}

pub(crate) fn minutes_in(style: TimeStyle, minutes: u16) -> Option<String> {
    let at =
        chrono::NaiveTime::from_hms_opt(u32::from(minutes / 60 % 24), u32::from(minutes % 60), 0)?;
    Some(at.format(style.form()?).to_string())
}

/// A time of day, given in minutes from midnight. `None` leaves it to the caller's own form.
pub fn chosen_time(minutes: u16) -> Option<String> {
    minutes_in(chosen().1, minutes)
}

/// A date for a page that is printed or exported: in English as before, unless a style is chosen.
pub fn on_paper(day: NaiveDate) -> String {
    if chosen().0 == DateStyle::Automatic {
        day.format("%-d %B %Y").to_string()
    } else {
        super::Said::said(&day, "%-d %B %Y")
    }
}

fn shown_with(locale: Locale, choice: (DateStyle, TimeStyle), kept: &str) -> String {
    let trimmed = kept.trim();
    if let Ok(at) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M") {
        let day = at.weekday().num_days_from_monday();
        return at
            .format(&pattern(locale, choice, "%Y-%m-%d %H:%M", at.month(), day))
            .to_string();
    }
    if let Ok(day) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let weekday = day.weekday().num_days_from_monday();
        return day
            .format(&pattern(locale, choice, "%Y-%m-%d", day.month(), weekday))
            .to_string();
    }
    match chrono::NaiveTime::parse_from_str(trimmed, "%H:%M") {
        Ok(t) => minutes_in(
            choice.1,
            (chrono::Timelike::hour(&t) * 60 + chrono::Timelike::minute(&t)) as u16,
        )
        .unwrap_or_else(|| kept.to_owned()),
        Err(_) => kept.to_owned(),
    }
}

/// A date kept as `2026-12-30`, a time kept as `14:05`, or a date and time kept as
/// `2026-12-30 14:05`, as it is shown. Other text stays as it is.
pub fn shown(kept: &str) -> String {
    shown_with(super::active(), chosen(), kept)
}

/// An example of each choice, for Settings: 3 February 2026 and 9.31.
pub fn date_example(style: DateStyle) -> String {
    let day = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap_or_default();
    let weekday = day.weekday().num_days_from_monday();
    let choice = (style, TimeStyle::Automatic);
    let form = pattern(super::active(), choice, "%-d %B %Y", 2, weekday);
    day.format(&form).to_string()
}

pub fn time_example(style: TimeStyle) -> String {
    minutes_in(style, 9 * 60 + 31).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday 30 December 2026, 09:05, or 3 February of that year.
    fn said(locale: Locale, date: DateStyle, time: TimeStyle, english: &str) -> String {
        let at = NaiveDate::from_ymd_opt(2026, 12, 30)
            .unwrap()
            .and_hms_opt(9, 5, 0)
            .unwrap();
        at.format(&pattern(locale, (date, time), english, 12, 2))
            .to_string()
    }

    #[test]
    fn each_date_style_writes_a_full_date() {
        let en = |d| said(Locale::EnGb, d, TimeStyle::Automatic, "%-d %b %Y");
        assert_eq!(en(DateStyle::Full), "Wednesday 30 December 2026");
        assert_eq!(en(DateStyle::Short), "Wed 30 Dec 2026");
        assert_eq!(en(DateStyle::Long), "30 December 2026");
        assert_eq!(en(DateStyle::Dotted), "30.12.2026");
        assert_eq!(en(DateStyle::Automatic), "30 Dec 2026");
        let day = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
        let of = |d| {
            let form = pattern(Locale::EnUs, (d, TimeStyle::Automatic), "%Y-%m-%d", 2, 1);
            day.format(&form).to_string()
        };
        assert_eq!(of(DateStyle::Bare), "3.2.2026");
        assert_eq!(of(DateStyle::Dotted), "03.02.2026");
        assert_eq!(of(DateStyle::Automatic), "2026-02-03");
    }

    #[test]
    fn names_and_order_are_those_of_the_language() {
        let full = |l| said(l, DateStyle::Full, TimeStyle::Automatic, "%A, %B %-d, %Y");
        assert_eq!(full(Locale::DeDe), "Mittwoch 30. Dezember 2026");
        assert_eq!(full(Locale::FrFr), "mercredi 30 décembre 2026");
        assert_eq!(full(Locale::Ru), "среда 30 декабря 2026");
        assert_eq!(full(Locale::Ja), "2026年12月30日 水曜日");
        for locale in Locale::ALL {
            for date in DateStyle::ALL {
                let text = said(locale, date, TimeStyle::Dot, "%a %-d %b %Y, %H:%M");
                assert!(!text.contains('%') && text.contains("9.05"), "{text}");
            }
        }
    }

    #[test]
    fn short_places_keep_their_parts_and_times_follow_their_own_choice() {
        let en = |d, english| said(Locale::EnGb, d, TimeStyle::Automatic, english);
        assert_eq!(en(DateStyle::Long, "%A, %-d %B"), "Wednesday 30 December");
        assert_eq!(en(DateStyle::Short, "%-d %b"), "30 Dec");
        assert_eq!(en(DateStyle::Dotted, "%a %d.%m."), "Wed 30.12.");
        assert_eq!(en(DateStyle::Full, "%-d.%-m."), "30.12.");
        assert_eq!(en(DateStyle::Full, "%B %Y"), "December 2026");
        assert_eq!(en(DateStyle::Bare, "%a %-d"), "Wed 30");
        assert_eq!(
            en(DateStyle::Bare, "%B %-d, %Y · %H:%M"),
            "30.12.2026 · 09:05"
        );
        let time = |t| said(Locale::EnGb, DateStyle::Automatic, t, "%H:%M");
        assert_eq!(time(TimeStyle::Automatic), "09:05");
        assert_eq!(time(TimeStyle::Dot), "9.05");
        assert_eq!(time(TimeStyle::DotPadded), "09.05");
        assert_eq!(time(TimeStyle::Colon), "9:05");
        assert_eq!(time(TimeStyle::ColonPadded), "09:05");
        assert_eq!(minutes_in(TimeStyle::Dot, 9 * 60 + 31).unwrap(), "9.31");
        assert_eq!(
            minutes_in(TimeStyle::DotPadded, 9 * 60 + 31).unwrap(),
            "09.31"
        );
        assert_eq!(minutes_in(TimeStyle::Colon, 14 * 60 + 5).unwrap(), "14:05");
        assert_eq!(minutes_in(TimeStyle::Dot, 14 * 60 + 5).unwrap(), "14.05");
        assert_eq!(minutes_in(TimeStyle::Automatic, 571), None);
    }

    #[test]
    fn date_styles_match_examples_in_both_english_locales() {
        let dec30 = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let feb3 = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
        for locale in [Locale::EnGb, Locale::EnUs] {
            let fmt = |day: NaiveDate, style: DateStyle| {
                day.format(&pattern(
                    locale,
                    (style, TimeStyle::Automatic),
                    "%Y-%m-%d",
                    day.month(),
                    day.weekday().num_days_from_monday(),
                ))
                .to_string()
            };
            assert_eq!(fmt(dec30, DateStyle::Full), "Wednesday 30 December 2026");
            assert_eq!(fmt(dec30, DateStyle::Short), "Wed 30 Dec 2026");
            assert_eq!(fmt(dec30, DateStyle::Long), "30 December 2026");
            assert_eq!(fmt(dec30, DateStyle::Dotted), "30.12.2026");
            assert_eq!(fmt(feb3, DateStyle::Bare), "3.2.2026");
            assert_eq!(fmt(feb3, DateStyle::Dotted), "03.02.2026");
        }
    }

    #[test]
    fn shown_handles_date_datetime_time_and_plain_text() {
        assert_eq!(
            shown_with(
                Locale::EnGb,
                (DateStyle::Full, TimeStyle::Dot),
                " 2026-12-30 09:05 "
            ),
            "Wednesday 30 December 2026 9.05"
        );
        assert_eq!(
            shown_with(
                Locale::EnGb,
                (DateStyle::Bare, TimeStyle::Automatic),
                " 2026-02-03 "
            ),
            "3.2.2026"
        );
        assert_eq!(
            shown_with(
                Locale::EnGb,
                (DateStyle::Automatic, TimeStyle::Dot),
                " 09:31 "
            ),
            "9.31"
        );
        assert_eq!(
            shown_with(Locale::EnGb, (DateStyle::Full, TimeStyle::Dot), "notes"),
            "notes"
        );
    }
}
