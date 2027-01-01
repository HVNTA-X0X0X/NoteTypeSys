//! School: subjects, the timetable, exams with a plan for every day, grades and study time.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The plan is made of pieces of this many minutes.
pub const PIECE: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    /// 6 is best, 4 is a pass.
    #[default]
    SixUp,
    /// 1 is best, 4 is a pass.
    OneUp,
    Percent,
    /// Four points, as in the United States.
    Points4,
    /// 15 points, as in the last years of a German school.
    Points15,
    Points20,
}

impl Scale {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::SixUp, "1 to 6, 6 is best"),
        (Self::OneUp, "1 to 6, 1 is best"),
        (Self::Percent, "0 to 100 %"),
        (Self::Points4, "0 to 4.0 (GPA)"),
        (Self::Points15, "0 to 15 points"),
        (Self::Points20, "0 to 20 points"),
    ];

    /// The worst, the best and the last one that passes.
    pub const fn marks(self) -> (f64, f64, f64) {
        match self {
            Self::SixUp => (1.0, 6.0, 4.0),
            Self::OneUp => (6.0, 1.0, 4.0),
            Self::Percent => (0.0, 100.0, 50.0),
            Self::Points4 => (0.0, 4.0, 1.0),
            Self::Points15 => (0.0, 15.0, 5.0),
            Self::Points20 => (0.0, 20.0, 10.0),
        }
    }

    pub fn holds(self, v: f64) -> bool {
        let (a, b, _) = self.marks();
        v.is_finite() && v >= a.min(b) && v <= a.max(b)
    }

    pub fn passes(self, v: f64) -> bool {
        let (worst, best, pass) = self.marks();
        if best > worst { v >= pass } else { v <= pass }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub name: String,
    pub value: f64,
    pub weight: f64,
}

impl Default for Mark {
    fn default() -> Self {
        Self {
            name: String::new(),
            value: 0.0,
            weight: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Subject {
    pub id: Uuid,
    pub name: String,
    pub color: [u8; 3],
    pub teacher: String,
    /// The notebook or folder that belongs to it. The first one is opened from the timetable.
    pub notebooks: Vec<Uuid>,
    pub marks: Vec<Mark>,
    pub goal: Option<f64>,
    /// How much it counts in the average over all subjects.
    pub weight: f64,
}

pub const COLORS: [[u8; 3]; 10] = [
    [10, 122, 255],
    [255, 69, 58],
    [48, 176, 85],
    [255, 149, 0],
    [175, 82, 222],
    [0, 165, 175],
    [255, 55, 95],
    [94, 92, 230],
    [162, 132, 94],
    [120, 144, 30],
];

impl Default for Subject {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            color: COLORS[0],
            teacher: String::new(),
            notebooks: Vec::new(),
            marks: Vec::new(),
            goal: None,
            weight: 1.0,
        }
    }
}

impl Subject {
    fn sums(&self) -> (f64, f64) {
        self.marks
            .iter()
            .filter(|m| m.weight > 0.0 && m.value.is_finite())
            .fold((0.0, 0.0), |(s, w), m| {
                (s + m.value * m.weight, w + m.weight)
            })
    }

    pub fn average(&self) -> Option<f64> {
        let (sum, weight) = self.sums();
        (weight > 0.0).then(|| sum / weight)
    }

    /// The mark that a test of this weight needs for the goal.
    pub fn needed(&self, goal: f64, weight: f64) -> Option<f64> {
        let (sum, has) = self.sums();
        (weight > 0.0).then(|| (goal * (has + weight) - sum) / weight)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Lesson {
    pub id: Uuid,
    pub subject: Uuid,
    /// 0 is Monday.
    pub day: u8,
    /// Minutes since midnight.
    pub from: u16,
    pub to: u16,
    pub room: String,
    /// 0 every week, 1 in week A, 2 in week B.
    pub week: u8,
}

impl Default for Lesson {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            subject: Uuid::nil(),
            day: 0,
            from: 8 * 60,
            to: 8 * 60 + 45,
            room: String::new(),
            week: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Exam {
    pub id: Uuid,
    pub subject: Uuid,
    pub title: String,
    pub date: NaiveDate,
    /// How many minutes it takes to be ready for it.
    pub needs: u32,
    pub done: u32,
    /// What it is about, and whether it is learnt.
    pub topics: Vec<(String, bool)>,
}

impl Default for Exam {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            subject: Uuid::nil(),
            title: String::new(),
            date: NaiveDate::default(),
            needs: 300,
            done: 0,
            topics: Vec::new(),
        }
    }
}

impl Exam {
    pub fn part(&self) -> f32 {
        (self.done as f32 / self.needs.max(1) as f32).min(1.0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct School {
    pub subjects: Vec<Subject>,
    pub lessons: Vec<Lesson>,
    pub exams: Vec<Exam>,
    pub scale: Scale,
    /// Minutes for studying from Monday to Sunday.
    pub free: [u16; 7],
    /// The Monday of a week A.
    pub week_a: Option<NaiveDate>,
    /// Seconds spent in a notebook on a day.
    pub time: BTreeMap<NaiveDate, BTreeMap<Uuid, u32>>,
}

impl Default for School {
    fn default() -> Self {
        Self {
            subjects: Vec::new(),
            lessons: Vec::new(),
            exams: Vec::new(),
            scale: Scale::default(),
            free: [60, 60, 60, 60, 60, 120, 120],
            week_a: None,
            time: BTreeMap::new(),
        }
    }
}

/// A part of the plan: what to study on one day for one exam.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub day: NaiveDate,
    pub exam: Uuid,
    pub minutes: u32,
    pub topic: String,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub sessions: Vec<Session>,
    /// Exams for which the time is too short, and how many minutes are missing.
    pub short: Vec<(Uuid, u32)>,
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

impl School {
    pub fn path() -> PathBuf {
        crate::model::archive::app_data_dir().join("school.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // Kept for a rescue: the next save would overwrite it.
            let _ = std::fs::rename(&path, path.with_extension("damaged.json"));
            Self::default()
        })
    }

    pub fn save(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        crate::model::archive::write_file_atomically(&Self::path(), &bytes)
    }

    pub fn subject(&self, id: Uuid) -> Option<&Subject> {
        self.subjects.iter().find(|s| s.id == id)
    }

    /// The subject a notebook belongs to, by itself or through one of the folders it is in.
    pub fn subject_of(&self, notebook: Uuid, folders: &[Uuid]) -> Option<&Subject> {
        let has = |id: &Uuid| self.subjects.iter().find(|s| s.notebooks.contains(id));
        has(&notebook).or_else(|| folders.iter().find_map(has))
    }

    #[cfg(test)]
    pub fn add_subject(&mut self, name: &str) -> Uuid {
        let subject = Subject {
            name: name.trim().to_owned(),
            color: COLORS[self.subjects.len() % COLORS.len()],
            ..Subject::default()
        };
        let id = subject.id;
        self.subjects.push(subject);
        id
    }

    pub fn remove_subject(&mut self, id: Uuid) {
        self.subjects.retain(|s| s.id != id);
        self.lessons.retain(|l| l.subject != id);
        self.exams.retain(|e| e.subject != id);
    }

    /// 1 for a week A, 2 for a week B, 0 if all weeks are the same.
    pub fn week_of(&self, day: NaiveDate) -> u8 {
        self.week_a.map_or(0, |a| {
            let weeks = (monday(day) - monday(a)).num_weeks();
            if weeks.rem_euclid(2) == 0 { 1 } else { 2 }
        })
    }

    pub fn lessons_on(&self, day: NaiveDate) -> Vec<&Lesson> {
        let (weekday, week) = (
            day.weekday().num_days_from_monday() as u8,
            self.week_of(day),
        );
        let mut list: Vec<_> = self
            .lessons
            .iter()
            .filter(|l| l.day == weekday && (l.week == 0 || week == 0 || l.week == week))
            .collect();
        list.sort_by_key(|l| (l.from, l.to));
        list
    }

    /// The lesson that is on, or begins within ten minutes, or else the next one within a week.
    /// The number says in how many minutes it begins; it is negative once it has begun.
    pub fn lesson_at(&self, now: NaiveDateTime) -> Option<(&Lesson, i64)> {
        let minute = i64::from(now.hour() * 60 + now.minute());
        let today = self.lessons_on(now.date());
        let begins_soon = |l: &&&Lesson| (0..=10).contains(&(i64::from(l.from) - minute));
        let is_on = |l: &&&Lesson| i64::from(l.from) <= minute && minute < i64::from(l.to);
        let here = today.iter().find(begins_soon).or(today.iter().find(is_on));
        if let Some(l) = here {
            return Some((l, i64::from(l.from) - minute));
        }
        (0..14).find_map(|n| {
            let list = self.lessons_on(now.date() + Duration::days(n));
            let away = |l: &Lesson| i64::from(l.from) - minute + n * 24 * 60;
            list.into_iter().find(|l| away(l) > 0).map(|l| (l, away(l)))
        })
    }

    /// The average over the subjects that have marks.
    pub fn average(&self) -> Option<f64> {
        let (sum, weight) = self
            .subjects
            .iter()
            .filter(|s| s.weight > 0.0)
            .filter_map(|s| s.average().map(|a| (a, s.weight)))
            .fold((0.0, 0.0), |(s, w), (a, k)| (s + a * k, w + k));
        (weight > 0.0).then(|| sum / weight)
    }

    pub fn spent(&mut self, day: NaiveDate, notebook: Uuid, seconds: u32) {
        *self
            .time
            .entry(day)
            .or_default()
            .entry(notebook)
            .or_default() += seconds;
    }

    /// Spreads the work that is left over the days before each exam. It is made anew each time, so
    /// a day without studying moves its work to the days after it.
    pub fn plan(&self, today: NaiveDate) -> Plan {
        let mut plan = Plan::default();
        let mut exams: Vec<_> = self.exams.iter().filter(|e| e.date > today).collect();
        exams.sort_by_key(|e| e.date);
        let Some(last) = exams.last().map(|e| e.date) else {
            return plan;
        };
        let days = (last - today).num_days().min(400) as usize;
        let room: Vec<u32> = (0..days)
            .map(|n| {
                let day = today + Duration::days(n as i64);
                u32::from(self.free[day.weekday().num_days_from_monday() as usize])
            })
            .collect();
        let mut used = vec![0u32; days];
        // The next exam is served first, so its days are not taken by one that has more time.
        for exam in exams {
            let window = ((exam.date - today).num_days() as usize).min(days);
            let mut left = exam.needs.saturating_sub(exam.done);
            let mut here = vec![0u32; window];
            while left > 0 {
                let piece = left.min(PIECE);
                let free = (0..window)
                    .filter(|&d| used[d] + piece <= room[d])
                    // The emptiest day, and of two like that the earlier one.
                    .min_by_key(|&d| (used[d] * 1000 / room[d].max(1), d));
                let Some(d) = free else { break };
                used[d] += piece;
                here[d] += piece;
                left -= piece;
            }
            if left > 0 {
                plan.short.push((exam.id, left));
            }
            let open: Vec<&str> = exam
                .topics
                .iter()
                .filter(|t| !t.1)
                .map(|t| t.0.as_str())
                .collect();
            let busy: Vec<usize> = (0..window).filter(|&d| here[d] > 0).collect();
            for (i, &d) in busy.iter().enumerate() {
                // The last day is for everything once more, if there are days enough.
                let again = i + 1 == busy.len() && busy.len() > 1;
                let learning = busy.len() - usize::from(busy.len() > 1);
                let topic = if again || open.is_empty() {
                    String::new()
                } else {
                    let from = i * open.len() / learning;
                    let to = ((i + 1) * open.len()).div_ceil(learning);
                    open[from..to.max(from + 1)].join(", ")
                };
                plan.sessions.push(Session {
                    day: today + Duration::days(d as i64),
                    exam: exam.id,
                    minutes: here[d],
                    topic,
                });
            }
        }
        plan.sessions.sort_by_key(|s| s.day);
        plan
    }

    /// Minutes per subject from `from` to `to`; `None` for notebooks that belong to no subject.
    pub fn time_by_subject(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        folders: impl Fn(Uuid) -> Vec<Uuid>,
    ) -> Vec<(Option<Uuid>, u32)> {
        let mut sums: BTreeMap<Option<Uuid>, u32> = BTreeMap::new();
        for (notebook, secs) in self.time.range(from..=to).flat_map(|(_, d)| d) {
            let subject = self
                .subject_of(*notebook, &folders(*notebook))
                .map(|s| s.id);
            *sums.entry(subject).or_default() += secs;
        }
        let mut list: Vec<_> = sums.into_iter().map(|(s, t)| (s, t / 60)).collect();
        list.retain(|l| l.1 > 0);
        list.sort_by_key(|l| std::cmp::Reverse(l.1));
        list
    }
}

pub const DAYS: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

/// Reads "8:15" and "815" and "8".
pub fn minutes(text: &str) -> Option<u16> {
    let t = text.trim().replace(['.', 'h'], ":");
    let (h, m) = match t.split_once(':') {
        Some((h, "")) => (h.parse::<u16>().ok()?, 0),
        Some((h, m)) => (h.parse().ok()?, m.parse().ok()?),
        None if t.len() >= 3 && t.is_ascii() => {
            let (h, m) = t.split_at(t.len() - 2);
            (h.parse().ok()?, m.parse().ok()?)
        }
        None => (t.parse().ok()?, 0),
    };
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn clock(minutes: u16) -> String {
    crate::i18n::when::chosen_time(minutes)
        .unwrap_or_else(|| format!("{}:{:02}", minutes / 60, minutes % 60))
}

pub fn length(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn exam(date: &str, needs: u32, topics: &[&str]) -> Exam {
        Exam {
            date: day(date),
            needs,
            topics: topics.iter().map(|t| ((*t).to_owned(), false)).collect(),
            ..Exam::default()
        }
    }

    #[test]
    fn the_plan_fits_the_days_and_leaves_nothing_out() {
        let mut s = School::default();
        s.free = [60, 60, 60, 60, 60, 120, 0];
        s.exams = vec![
            exam("2026-10-19", 600, &["Kinetics", "Heat", "Waves"]),
            exam("2026-10-09", 240, &[]),
        ];
        let today = day("2026-10-05");
        let plan = s.plan(today);
        assert!(plan.short.is_empty());
        for e in &s.exams {
            let mine: Vec<_> = plan.sessions.iter().filter(|p| p.exam == e.id).collect();
            assert_eq!(mine.iter().map(|p| p.minutes).sum::<u32>(), e.needs);
            assert!(mine.iter().all(|p| p.day >= today && p.day < e.date));
        }
        let mut per_day: BTreeMap<NaiveDate, u32> = BTreeMap::new();
        for p in &plan.sessions {
            *per_day.entry(p.day).or_default() += p.minutes;
        }
        for (d, m) in per_day {
            assert!(m <= u32::from(s.free[d.weekday().num_days_from_monday() as usize]));
        }
        let text: String = plan.sessions.iter().map(|p| p.topic.as_str()).collect();
        assert!(
            ["Kinetics", "Heat", "Waves"]
                .iter()
                .all(|t| text.contains(t))
        );
        // Nothing was done today: the same work is spread over the days that are left.
        let later = s.plan(day("2026-10-06"));
        assert_eq!(later.short, vec![(s.exams[1].id, 60)]);
    }

    #[test]
    fn a_goal_says_what_the_next_test_needs() {
        let mut s = Subject::default();
        assert_eq!(s.average(), None);
        for (value, weight) in [(4.5, 1.0), (5.0, 2.0)] {
            s.marks.push(Mark {
                value,
                weight,
                ..Mark::default()
            });
        }
        assert!((s.average().unwrap() - 14.5 / 3.0).abs() < 1e-9);
        let need = s.needed(5.0, 1.0).unwrap();
        s.marks.push(Mark {
            value: need,
            ..Mark::default()
        });
        assert!((s.average().unwrap() - 5.0).abs() < 1e-9);
        assert!(Scale::OneUp.passes(3.0) && !Scale::OneUp.passes(5.0));
        assert!(Scale::SixUp.passes(4.0) && !Scale::SixUp.holds(6.5));
    }

    #[test]
    fn the_timetable_knows_weeks_and_the_next_lesson() {
        let mut s = School::default();
        let physics = s.add_subject("Physics");
        let lesson = |day, from, week| Lesson {
            subject: physics,
            day,
            from,
            to: from + 45,
            week,
            ..Lesson::default()
        };
        s.lessons = vec![lesson(0, 480, 1), lesson(0, 600, 0), lesson(2, 480, 2)];
        s.week_a = Some(day("2026-10-05"));
        assert_eq!(s.lessons_on(day("2026-10-05")).len(), 2);
        assert_eq!(s.lessons_on(day("2026-10-12")).len(), 1);
        let at = |d: &str, m: u32| day(d).and_hms_opt(m / 60, m % 60, 0).unwrap();
        assert_eq!(s.lesson_at(at("2026-10-05", 500)).unwrap().1, -20);
        assert_eq!(s.lesson_at(at("2026-10-05", 595)).unwrap().1, 5);
        // Wednesday is only in week B: from Monday afternoon it is a week and more away.
        let (next, away) = s.lesson_at(at("2026-10-05", 700)).unwrap();
        assert_eq!((next.day, away), (0, 7 * 24 * 60 - 100));
        s.remove_subject(physics);
        assert!(s.lessons.is_empty() && s.lesson_at(at("2026-10-05", 0)).is_none());
    }

    #[test]
    fn times_are_read_the_way_people_write_them() {
        for (text, m) in [
            ("8:15", 495),
            ("815", 495),
            ("8", 480),
            ("14.05", 845),
            ("9h", 540),
        ] {
            assert_eq!(minutes(text), Some(m), "{text}");
        }
        for text in ["", "25", "8:75", "x", "1é5"] {
            assert_eq!(minutes(text), None, "{text}");
        }
    }

    #[test]
    fn time_is_counted_for_the_subject_of_the_folder() {
        let mut s = School::default();
        let (folder, notebook, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let id = s.add_subject("Biology");
        s.subjects[0].notebooks.push(folder);
        let d = day("2026-10-05");
        s.spent(d, notebook, 1800);
        s.spent(d, notebook, 1800);
        s.spent(d, other, 600);
        s.spent(d - Duration::days(9), notebook, 9999);
        let sums = s.time_by_subject(d, d, |n| if n == notebook { vec![folder] } else { vec![] });
        assert_eq!(sums, vec![(Some(id), 60), (None, 10)]);
    }
}

#[cfg(test)]
#[test]
fn chosen_time_formats_are_accepted() {
    for text in ["9.31", "09.31", "9:31", "09:31"] {
        assert_eq!(minutes(text), Some(571), "{text}");
    }
}
