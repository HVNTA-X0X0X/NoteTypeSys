//! Read a course outline and find its classes, deadlines and exams for the calendar.

use chrono::{Datelike, Duration, NaiveDate};
use uuid::Uuid;

use crate::engine::calendar::{day_key, parse_quick_event, read_day};
use crate::engine::knowledge_standalone::{EventRecurrence, KnowledgeEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Class,
    Exam,
    Quiz,
    Project,
    Assignment,
    Reading,
    Other,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Class => "Class",
            Self::Exam => "Exam",
            Self::Quiz => "Quiz",
            Self::Project => "Project",
            Self::Assignment => "Assignment",
            Self::Reading => "Reading",
            Self::Other => "Date",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: Kind,
    pub event: KnowledgeEvent,
    /// The line of the outline it was read from.
    pub line: String,
}

#[derive(Clone, Debug, Default)]
pub struct Syllabus {
    pub course: String,
    pub entries: Vec<Entry>,
}

fn kind_of(low: &str) -> Kind {
    let has = |words: &[&str]| {
        low.split(|c: char| !c.is_alphanumeric())
            .any(|w| words.contains(&w))
    };
    if has(&["exam", "exams", "midterm", "midterms", "final", "test"]) {
        Kind::Exam
    } else if has(&["quiz", "quizzes"]) {
        Kind::Quiz
    } else if has(&["project", "paper", "essay", "presentation", "report"]) {
        Kind::Project
    } else if has(&[
        "due",
        "homework",
        "hw",
        "assignment",
        "problem",
        "lab",
        "submit",
        "pset",
    ]) {
        Kind::Assignment
    } else if has(&["read", "reading", "chapter", "chapters", "ch"]) {
        Kind::Reading
    } else {
        Kind::Other
    }
}

/// "1/15", "1/15/2027" or "15.1.2027" as a date. Slashes put the month first, unless that is not
/// possible; dots put the day first.
fn numeric_date(word: &str, today: NaiveDate) -> Option<NaiveDate> {
    let sep = if word.contains('/') { '/' } else { '.' };
    let parts: Vec<&str> = word.trim_end_matches('.').split(sep).collect();
    if !(2..=3).contains(&parts.len()) || (sep == '.' && parts.len() == 2 && !word.ends_with('.')) {
        return None;
    }
    let n: Vec<u32> = parts
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let (mut m, mut d) = if sep == '/' {
        (n[0], n[1])
    } else {
        (n[1], n[0])
    };
    if m > 12 {
        (m, d) = (d, m);
    }
    match n.get(2) {
        Some(&y) => NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y } as i32, m, d),
        None => soonest(m, d, today),
    }
}

/// The day this year, or next year when it is long past. Outlines are often read some weeks late.
fn soonest(m: u32, d: u32, today: NaiveDate) -> Option<NaiveDate> {
    let this = NaiveDate::from_ymd_opt(today.year(), m, d)?;
    if this < today - Duration::days(120) {
        NaiveDate::from_ymd_opt(today.year() + 1, m, d)
    } else {
        Some(this)
    }
}

/// The first date in a line and the words that spell it.
fn date_in(words: &[&str], today: NaiveDate) -> Option<(NaiveDate, usize, usize)> {
    let low: Vec<String> = words
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| ",;:()[]–—".contains(c))
                .to_lowercase()
        })
        .collect();
    for i in 0..low.len() {
        if let Some(d) = numeric_date(&low[i], today) {
            return Some((d, i, 1));
        }
        let plain: Vec<String> = low[i..]
            .iter()
            .take(3)
            .map(|w| w.trim_end_matches('.').to_owned())
            .collect();
        // Relative words such as "Monday" are not dates in an outline.
        if plain[0].chars().next().is_some_and(char::is_numeric) || plain.len() > 1 {
            let relative = matches!(plain[0].as_str(), "today" | "tomorrow" | "tonight" | "in");
            if let Some((day, n)) = read_day(&plain, today)
                && !relative
                && (n > 1 || plain[0].contains('-'))
            {
                let day = if n == 2 {
                    soonest(day.month(), day.day(), today).unwrap_or(day)
                } else {
                    day
                };
                return Some((day, i, n));
            }
        }
    }
    None
}

/// Weekdays such as "MWF", "TuTh", "Mon/Wed" or "Tuesdays and Thursdays" as calendar bits.
fn class_days(words: &[&str]) -> Option<(u8, usize)> {
    let one = |w: &str| -> u8 {
        let low = w.to_lowercase();
        let names = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let known = [
            "mon",
            "monday",
            "mondays",
            "tue",
            "tues",
            "tuesday",
            "tuesdays",
            "wed",
            "weds",
            "wednesday",
            "wednesdays",
            "thu",
            "thur",
            "thurs",
            "thursday",
            "thursdays",
            "fri",
            "friday",
            "fridays",
            "sat",
            "saturday",
            "saturdays",
            "sun",
            "sunday",
            "sundays",
        ];
        if known.contains(&low.as_str()) {
            let i = names.iter().position(|n| low.starts_with(n));
            return i.map_or(0, |i| 1 << i);
        }
        let mut rest = w;
        let mut bits = 0;
        while !rest.is_empty() {
            let (n, bit) = if rest.starts_with("Tu") || rest.starts_with("Th") {
                (2, if rest.starts_with("Tu") { 1 } else { 3 })
            } else {
                match rest.as_bytes()[0] {
                    b'M' => (1, 0),
                    b'T' => (1, 1),
                    b'W' => (1, 2),
                    b'R' => (1, 3),
                    b'F' => (1, 4),
                    _ => return 0,
                }
            };
            bits |= 1 << bit;
            rest = &rest[n..];
        }
        // A single capital letter is more likely an initial or a room.
        if w.len() >= 2 { bits } else { 0 }
    };
    let mut bits = 0;
    let mut end = 0;
    for (i, w) in words.iter().enumerate() {
        let w = w.trim_matches(|c: char| ",;:().".contains(c));
        let day = w
            .split(['/', '&', ','])
            .map(one)
            .try_fold(0, |a, b| (b != 0).then_some(a | b));
        match day {
            Some(b) if b != 0 => {
                bits |= b;
                end = i + 1;
            }
            _ if bits != 0 && matches!(w.to_lowercase().as_str(), "and" | "&" | "") => {}
            _ if bits != 0 => break,
            _ => {}
        }
    }
    (bits != 0).then_some((bits, end))
}

/// Whether the line gives a clock time, and the event that `parse_quick_event` makes of it.
fn timed(text: &str, today: NaiveDate) -> Option<KnowledgeEvent> {
    // "10:00 - 11:15 am" and "10:00–11:15" are both common.
    let text = text.replace(['–', '—'], "-").replace(" - ", "-");
    let ev = parse_quick_event(&text, today);
    (!ev.all_day).then_some(ev)
}

/// Read the outline. Classes repeat until the last date found, or for 15 weeks.
pub fn read(text: &str, today: NaiveDate) -> Syllabus {
    let mut out = Syllabus::default();
    let mut classes = Vec::new();
    for raw in text.lines() {
        let line = raw
            .trim()
            .trim_start_matches(['-', '*', '•', '#', '|', ' '])
            .trim();
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let low = line.to_lowercase();
        for tag in ["course:", "course title:", "course name:", "class:"] {
            if low.starts_with(tag) {
                out.course = line[tag.len()..].trim().to_owned();
            }
        }
        let date = date_in(&words, today);
        if date.is_none() {
            let office = low.contains("office hour");
            if let Some((bits, end)) = class_days(&words)
                && let Some(ev) = timed(&words[end..].join(" "), today)
            {
                classes.push((bits, ev, office, line.to_owned()));
            } else if out.course.is_empty() && words.len() <= 10 && !low.contains("syllabus") {
                out.course = line.trim_end_matches(':').to_owned();
            }
            continue;
        }
        let Some((day, at, n)) = date else { continue };
        let kind = kind_of(&low);
        let mut rest: Vec<&str> = words.clone();
        rest.drain(at..at + n);
        // Drop the weekday and the small words that led to the date.
        let mut end = at;
        while end > 0 {
            let w = rest[end - 1]
                .trim_matches(|c: char| ",;:().-–—|".contains(c))
                .to_lowercase();
            let small = matches!(w.as_str(), "" | "on" | "by" | "due" | "date" | "is");
            if !small && class_days(&[rest[end - 1]]).is_none() {
                break;
            }
            end -= 1;
            rest.remove(end);
        }
        let rest = rest.join(" ");
        let mut ev = timed(&rest, today).unwrap_or_else(|| KnowledgeEvent {
            title: rest.clone(),
            all_day: true,
            ..KnowledgeEvent::default()
        });
        ev.date = day_key(day);
        ev.title = tidy_title(&ev.title);
        if ev.title.is_empty() {
            ev.title = kind.label().to_owned();
        }
        ev.alert_min = match kind {
            Kind::Exam | Kind::Project => Some(24 * 60),
            Kind::Quiz | Kind::Assignment => Some(12 * 60),
            _ => None,
        };
        out.entries.push(Entry {
            kind,
            event: ev,
            line: line.to_owned(),
        });
    }

    let days = out
        .entries
        .iter()
        .filter_map(|e| crate::engine::calendar::parse_day(&e.event.date));
    let (first, last) = days.fold((None::<NaiveDate>, None::<NaiveDate>), |(a, b), d| {
        (
            Some(a.map_or(d, |a| a.min(d))),
            Some(b.map_or(d, |b| b.max(d))),
        )
    });
    // Classes begin before the first deadline: now, or shortly before it when that is far off.
    let from = first.map_or(today, |f| today.max(f - Duration::days(28)));
    let until = last
        .filter(|l| *l > from + Duration::days(21))
        .unwrap_or(from + Duration::days(7 * 15));
    for (bits, mut ev, office, line) in classes {
        let ahead = (0..7)
            .map(|k| from + Duration::days(k))
            .find(|d| bits & (1 << d.weekday().num_days_from_monday()) != 0)
            .unwrap_or(from);
        ev.id = Uuid::new_v4();
        ev.title = if office {
            "Office hours".to_owned()
        } else if out.course.is_empty() {
            "Class".to_owned()
        } else {
            out.course.clone()
        };
        ev.date = day_key(ahead);
        ev.recurrence = EventRecurrence::Weekly;
        ev.repeat_every = 1;
        ev.repeat_days = bits;
        ev.repeat_until = Some(day_key(until));
        ev.alert_min = Some(10);
        out.entries.insert(
            0,
            Entry {
                kind: Kind::Class,
                event: ev,
                line,
            },
        );
    }
    out
}

fn tidy_title(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c: char| " ,;:-–—|.".contains(c));
    let t = ["due", "due on", "due by", "on", "by"]
        .iter()
        .find_map(|e| {
            let cut = t.len().checked_sub(e.len() + 1)?;
            (t.is_char_boundary(cut) && t[cut..].eq_ignore_ascii_case(&format!(" {e}")))
                .then(|| &t[..cut])
        })
        .unwrap_or(t);
    let t = t.trim_matches(|c: char| " ,;:-–—|.()".contains(c));
    let mut c = t.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTLINE: &str = "Course: Biology 201\n\
        Lectures: MWF 10:00 - 11:15 am in Hall 4\n\
        Office hours: Tuesdays and Thursdays 2pm-3pm\n\
        Midterm exam: March 9, 2027 at 10am\n\
        Problem set 1 due Friday 1/29\n\
        - 2027-02-12: Lab report 1 due\n\
        Reading: chapters 4-6 by Feb 3\n\
        Final exam 12 May 2027 9:00-12:00\n\
        Grades are based on 3 exams and 5 problem sets.\n\
        Dr. Maria T. Lee, Room 214\n";

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 1, 10).unwrap()
    }

    #[test]
    fn an_outline_becomes_classes_exams_and_deadlines() {
        let s = read(OUTLINE, day());
        assert_eq!(s.course, "Biology 201");
        let got: Vec<(Kind, &str, &str)> = s
            .entries
            .iter()
            .map(|e| (e.kind, e.event.title.as_str(), e.event.date.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (Kind::Class, "Office hours", "2027-01-12"),
                (Kind::Class, "Biology 201", "2027-01-11"),
                (Kind::Exam, "Midterm exam", "2027-03-09"),
                (Kind::Assignment, "Problem set 1", "2027-01-29"),
                (Kind::Project, "Lab report 1", "2027-02-12"),
                (Kind::Reading, "Reading: chapters 4-6", "2027-02-03"),
                (Kind::Exam, "Final exam", "2027-05-12"),
            ]
        );
        let class = &s.entries[1].event;
        assert_eq!((class.start_min, class.end_min), (600, 675));
        assert_eq!(class.repeat_days, 0b1_0101);
        assert_eq!(class.repeat_until.as_deref(), Some("2027-05-12"));
        assert_eq!(s.entries[0].event.repeat_days, 0b1010);
        let last = &s.entries[6].event;
        assert_eq!((last.start_min, last.end_min), (540, 720));
    }

    #[test]
    fn day_codes_are_read_and_ordinary_words_are_not() {
        assert_eq!(class_days(&["TuTh"]), Some((0b1010, 1)));
        assert_eq!(class_days(&["Mon/Wed"]), Some((0b101, 1)));
        assert_eq!(class_days(&["Room", "T", "is", "small"]), None);
        assert!(read("", day()).entries.is_empty());
        assert!(
            read("The value is 3.14 and 1.5 of it", day())
                .entries
                .is_empty()
        );
    }
}
