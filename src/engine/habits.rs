//! Habits: what is to be done again and again, how often it was, and for how long without a gap.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const COLORS: [[u8; 3]; 10] = super::school::COLORS;
/// Monday to Sunday.
pub const EVERY_DAY: u8 = 0b111_1111;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rhythm {
    /// On these days of the week, one bit for each from Monday on.
    Days(u8),
    /// So often in a week, whenever it fits.
    PerWeek(u8),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habit {
    pub id: Uuid,
    pub name: String,
    pub color: [u8; 3],
    pub rhythm: Rhythm,
    /// So many times a day, such as eight glasses of water.
    pub times: u16,
    /// Minutes after midnight.
    pub remind: Option<u16>,
    /// How often it was done, by day.
    pub done: BTreeMap<NaiveDate, u16>,
    /// Days off, such as when ill. They do not end a streak.
    pub off: BTreeSet<NaiveDate>,
    /// As the first versions saved it.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub completed_dates: BTreeSet<NaiveDate>,
}

impl Default for Habit {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            color: COLORS[2],
            rhythm: Rhythm::Days(EVERY_DAY),
            times: 1,
            remind: None,
            done: BTreeMap::new(),
            off: BTreeSet::new(),
            completed_dates: BTreeSet::new(),
        }
    }
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

/// How a day stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Done,
    /// Begun: so many of the times.
    Part(u16),
    Off,
    Open,
    /// Nothing to do on this day.
    Free,
}

impl Habit {
    /// After reading a file.
    pub fn tidy(&mut self) {
        for day in std::mem::take(&mut self.completed_dates) {
            self.done.entry(day).or_insert(1);
        }
        self.times = self.times.clamp(1, 99);
        self.rhythm = match self.rhythm {
            Rhythm::Days(d) if d & EVERY_DAY == 0 => Rhythm::Days(EVERY_DAY),
            Rhythm::Days(d) => Rhythm::Days(d & EVERY_DAY),
            Rhythm::PerWeek(n) => Rhythm::PerWeek(n.clamp(1, 7)),
        };
    }

    pub fn on(&self, day: NaiveDate) -> Day {
        match self.done.get(&day).copied().unwrap_or(0) {
            n if n >= self.times => Day::Done,
            _ if self.off.contains(&day) => Day::Off,
            n if n > 0 => Day::Part(n),
            _ if self.is_due(day) => Day::Open,
            _ => Day::Free,
        }
    }

    pub fn is_done(&self, day: NaiveDate) -> bool {
        self.on(day) == Day::Done
    }

    pub fn is_due(&self, day: NaiveDate) -> bool {
        match self.rhythm {
            Rhythm::Days(days) => days >> day.weekday().num_days_from_monday() & 1 == 1,
            // Not any more this week, once it was done often enough on other days.
            Rhythm::PerWeek(n) => {
                let others = self.in_week(day) - u8::from(self.is_full(day));
                others < n
            }
        }
    }

    fn is_full(&self, day: NaiveDate) -> bool {
        self.done.get(&day).is_some_and(|n| *n >= self.times)
    }

    /// Days on which it was done in the week of `day`.
    pub fn in_week(&self, day: NaiveDate) -> u8 {
        let first = monday(day);
        let week = self.done.range(first..first + Duration::days(7));
        week.filter(|(_, n)| **n >= self.times).count() as u8
    }

    /// A click: once more, or back to nothing if it was done.
    pub fn tap(&mut self, day: NaiveDate) {
        self.off.remove(&day);
        let n = self.done.get(&day).copied().unwrap_or(0);
        match n >= self.times {
            true => self.done.remove(&day),
            false => self.done.insert(day, n + 1),
        };
    }

    pub fn take_off(&mut self, day: NaiveDate) {
        if !self.off.remove(&day) {
            self.off.insert(day);
            self.done.remove(&day);
        }
    }

    fn first(&self) -> Option<NaiveDate> {
        let (a, b) = (self.done.keys().next(), self.off.first());
        a.into_iter().chain(b).min().copied()
    }

    /// Every streak as its length, from the oldest to the one that still goes on.
    fn streaks(&self, today: NaiveDate) -> Vec<u32> {
        let mut out = vec![0];
        let Some(first) = self.first() else {
            return out;
        };
        let mut step = |state: Option<bool>| match state {
            Some(true) => *out.last_mut().expect("never empty") += 1,
            Some(false) => out.push(0),
            None => {}
        };
        match self.rhythm {
            Rhythm::Days(_) => {
                for day in first.iter_days().take_while(|d| *d <= today) {
                    step(match self.on(day) {
                        Day::Done => Some(true),
                        Day::Off | Day::Free => None,
                        // Extra days count, but beginning one is not owed.
                        Day::Part(_) if !self.is_due(day) => None,
                        // There is still time today.
                        Day::Open | Day::Part(_) if day == today => None,
                        Day::Open | Day::Part(_) => Some(false),
                    });
                }
            }
            Rhythm::PerWeek(n) => {
                let mut week = monday(first);
                while week <= today {
                    let days = week.iter_days().take(7);
                    let off = days.filter(|d| self.off.contains(d)).count() as u8;
                    // A week with days off asks for less, and one without days for nothing.
                    let least = n.min(7 - off);
                    step(match self.in_week(week) >= least {
                        true if least == 0 => None,
                        true => Some(true),
                        false if today < week + Duration::days(7) => None,
                        false => Some(false),
                    });
                    week += Duration::days(7);
                }
            }
        }
        out
    }

    /// Days in a row, or weeks if it is a number of times each week.
    pub fn streak(&self, today: NaiveDate) -> u32 {
        self.streaks(today).last().copied().unwrap_or(0)
    }

    pub fn best(&self, today: NaiveDate) -> u32 {
        self.streaks(today).into_iter().max().unwrap_or(0)
    }

    /// The part of what was due in the last `days` days that was done, once there is something.
    pub fn part(&self, today: NaiveDate, days: i64) -> Option<f32> {
        let from = (today - Duration::days(days - 1)).max(self.first()?);
        let (mut due, mut done) = (0.0, 0.0);
        for day in from.iter_days().take_while(|d| *d <= today) {
            match (self.on(day), self.rhythm) {
                (Day::Off, _) => {}
                (state, Rhythm::PerWeek(n)) => {
                    due += f32::from(n) / 7.0;
                    done += f32::from(u8::from(state == Day::Done));
                }
                (Day::Done, _) => (due, done) = (due + 1.0, done + 1.0),
                (Day::Open | Day::Part(_), _) if day != today && self.is_due(day) => due += 1.0,
                _ => {}
            }
        }
        (due > 0.0).then(|| (done / due).min(1.0))
    }

    pub fn count(&self) -> usize {
        self.done.values().filter(|n| **n >= self.times).count()
    }

    /// It should be said now that this waits.
    pub fn wants_reminder(&self, day: NaiveDate) -> bool {
        self.remind.is_some()
            && matches!(self.on(day), Day::Open | Day::Part(_))
            && self.is_due(day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first is a Monday.
    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, day).unwrap()
    }

    fn with(rhythm: Rhythm, days: &[u32]) -> Habit {
        let done = days.iter().map(|n| (d(*n), 1)).collect();
        Habit {
            rhythm,
            done,
            ..Habit::default()
        }
    }

    #[test]
    fn a_streak_of_days_ends_with_a_day_that_was_missed() {
        let mut h = with(Rhythm::Days(EVERY_DAY), &[1, 2, 3, 5, 6]);
        assert_eq!((h.streak(d(6)), h.best(d(6))), (2, 3));
        // Today may still come, yesterday may not.
        assert_eq!((h.streak(d(7)), h.streak(d(8))), (2, 0));
        h.take_off(d(4));
        assert_eq!((h.streak(d(6)), h.best(d(9))), (5, 5));
        assert_eq!(h.on(d(4)), Day::Off);
        assert_eq!(Habit::default().streak(d(6)), 0);
    }

    #[test]
    fn days_without_the_habit_are_no_gap() {
        // Monday, Wednesday and Friday.
        let h = with(Rhythm::Days(0b1_0101), &[1, 3, 5, 8, 9]);
        assert_eq!(h.streak(d(9)), 5);
        assert_eq!((h.on(d(4)), h.on(d(10))), (Day::Free, Day::Open));
        assert_eq!(h.streak(d(11)), 0);
        assert_eq!(h.part(d(9), 30), Some(1.0));
    }

    #[test]
    fn times_a_week_count_in_weeks() {
        let h = with(Rhythm::PerWeek(2), &[1, 4, 9, 14, 15]);
        assert_eq!(h.streak(d(15)), 2);
        assert!(!h.is_due(d(12)) && h.is_due(d(16)) && h.is_due(d(9)));
        assert_eq!((h.streak(d(21)), h.streak(d(22))), (2, 0));
        assert_eq!(h.best(d(22)), 2);
    }

    #[test]
    fn several_times_a_day() {
        let mut h = Habit {
            times: 3,
            remind: Some(600),
            ..Habit::default()
        };
        h.tap(d(1));
        h.tap(d(1));
        assert_eq!(h.on(d(1)), Day::Part(2));
        assert!(h.wants_reminder(d(1)) && h.streak(d(1)) == 0);
        h.tap(d(1));
        assert!(h.is_done(d(1)) && !h.wants_reminder(d(1)) && h.streak(d(1)) == 1);
        h.tap(d(1));
        assert_eq!(h.on(d(1)), Day::Open);
    }

    #[test]
    fn what_the_first_versions_saved_is_kept() {
        let old = r#"{"name":"Read","tint":"Mint","completed_dates":["2026-06-01","2026-06-02"]}"#;
        let mut h: Habit = serde_json::from_str(old).unwrap();
        h.tidy();
        assert_eq!((h.name.as_str(), h.streak(d(2))), ("Read", 2));
        let again: Habit = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(again, h);
    }
}
