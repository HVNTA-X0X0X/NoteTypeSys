//! Calendar logic without any drawing: repeating events, week and day layout, quick entry,
//! changes to one or all occurrences, and `.ics` files.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
use uuid::Uuid;

use super::knowledge_standalone::{EventRecurrence, KnowledgeEvent};

pub const DAY_MIN: u16 = 24 * 60;
/// A repeating event is never expanded past this many steps for one screen.
const MAX_STEPS: usize = 20_000;

pub fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim().get(..10)?, "%Y-%m-%d").ok()
}

pub fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)
        .and_then(|d| d.pred_opt())
        .map_or(30, |d| d.day())
}

/// The same day `delta` months away, or the last day of that month when it is shorter.
pub fn shift_months(date: NaiveDate, delta: i32) -> NaiveDate {
    let total = date.year() * 12 + date.month0() as i32 + delta;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    NaiveDate::from_ymd_opt(y, m, date.day().min(days_in_month(y, m))).unwrap_or(date)
}

/// First day of the week that holds `d`.
pub fn week_start(d: NaiveDate, first: Weekday) -> NaiveDate {
    let back = (7 + d.weekday().num_days_from_monday() - first.num_days_from_monday()) % 7;
    d - Duration::days(i64::from(back))
}

/// What Windows is set to: weeks that start on Sunday, and a twelve hour clock.
pub fn system_habits() -> (bool, bool) {
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_ITIME,
    };
    let read = |what: u32| -> Option<u16> {
        let mut text = [0u16; 8];
        // SAFETY: a null name means the user's own settings; the length passed is the buffer's.
        let n = unsafe {
            GetLocaleInfoEx(std::ptr::null(), what, text.as_mut_ptr(), text.len() as i32)
        };
        (n > 1).then_some(text[0])
    };
    (
        read(LOCALE_IFIRSTDAYOFWEEK) == Some(u16::from(b'6')),
        read(LOCALE_ITIME) == Some(u16::from(b'0')),
    )
}

/// `9:05` or `9:05 AM`; midnight at the end of a day reads as the start of the next.
pub fn fmt_time(min: u16, h12: bool) -> String {
    let min = min % DAY_MIN;
    let (h, m) = (min / 60, min % 60);
    if h12 {
        let half = if h < 12 { "AM" } else { "PM" };
        format!("{}:{m:02} {half}", (h + 11) % 12 + 1)
    } else {
        format!("{h}:{m:02}")
    }
}

/// A typed time: `9`, `9:30`, `930`, `9.30pm`, `noon`.
pub fn parse_time(s: &str) -> Option<u16> {
    let mut s = s.trim().to_lowercase().replace('.', ":").replace(' ', "");
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if (3..=4).contains(&digits) {
        s.insert(digits - 2, ':');
    }
    read_clock(&s).map(|t| t.0)
}

/// Put an event's end after its start, and an end at midnight on the day before.
pub fn normalise(ev: &mut KnowledgeEvent) {
    if ev.all_day {
        return;
    }
    ev.start_min = ev.start_min.min(DAY_MIN - 5);
    ev.end_min = ev.end_min.min(DAY_MIN);
    if ev.extra_days > 0 && ev.end_min == 0 {
        ev.extra_days -= 1;
        ev.end_min = DAY_MIN;
    }
    if ev.extra_days == 0 && ev.end_min <= ev.start_min {
        if ev.end_min == ev.start_min {
            ev.end_min = (ev.start_min + 15).min(DAY_MIN);
        } else {
            ev.extra_days = 1; // "22:00 to 2:00" ends on the next day
            normalise(ev);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Repeats
// ------------------------------------------------------------------------------------------------

/// Bit of a weekday in `KnowledgeEvent::repeat_days`, Monday first.
pub const fn day_bit(d: Weekday) -> u8 {
    1 << d.num_days_from_monday()
}

/// The `nth` weekday of a month: 1 to 5 from the start, -1 for the last one.
fn nth_weekday(year: i32, month: u32, day: Weekday, nth: i8) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let lead = (7 + day.num_days_from_monday() - first.weekday().num_days_from_monday()) % 7;
    let len = days_in_month(year, month);
    let dom = if nth < 0 {
        let mut d = 1 + lead;
        while d + 7 <= len {
            d += 7;
        }
        d
    } else {
        1 + lead + 7 * (u32::from(nth.unsigned_abs()).max(1) - 1)
    };
    NaiveDate::from_ymd_opt(year, month, dom)
}

/// Start days of every occurrence that touches `from..=to`, in order.
pub fn occurrences(ev: &KnowledgeEvent, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let Some(base) = parse_day(&ev.date) else {
        return Vec::new();
    };
    let reach = from - Duration::days(i64::from(ev.extra_days));
    if ev.recurrence == EventRecurrence::None {
        return if base >= reach && base <= to {
            vec![base]
        } else {
            Vec::new()
        };
    }
    let last = ev
        .repeat_until
        .as_deref()
        .and_then(parse_day)
        .map_or(to, |u| u.min(to));
    let every = i64::from(ev.repeat_every.max(1));
    let mut left = ev.repeat_count.unwrap_or(u32::MAX);
    let skipped: Vec<NaiveDate> = ev.skip_dates.iter().filter_map(|s| parse_day(s)).collect();
    let mut out = Vec::new();
    // Counted repeats have to be walked from the start; the others jump to the window.
    let jump = ev.repeat_count.is_none() && reach > base;
    let mut push = |d: NaiveDate| -> bool {
        if d < base {
            return true;
        }
        if d > last || left == 0 {
            return false;
        }
        left -= 1;
        if d >= reach && !skipped.contains(&d) {
            out.push(d);
        }
        true
    };
    match ev.recurrence {
        EventRecurrence::None => {}
        EventRecurrence::Daily => {
            let mut k = if jump {
                (reach - base).num_days() / every
            } else {
                0
            };
            for _ in 0..MAX_STEPS {
                if !push(base + Duration::days(k * every)) {
                    break;
                }
                k += 1;
            }
        }
        EventRecurrence::Weekly => {
            let mask = if ev.repeat_days & 0x7f == 0 {
                day_bit(base.weekday())
            } else {
                ev.repeat_days
            };
            let monday = week_start(base, Weekday::Mon);
            let mut k = if jump {
                (reach - monday).num_days() / (7 * every)
            } else {
                0
            };
            'weeks: for _ in 0..MAX_STEPS {
                let week = monday + Duration::days(k * every * 7);
                for i in 0..7 {
                    if mask & (1 << i) != 0 && !push(week + Duration::days(i)) {
                        break 'weeks;
                    }
                }
                if week > last {
                    break;
                }
                k += 1;
            }
        }
        EventRecurrence::Monthly | EventRecurrence::Yearly => {
            let step = if ev.recurrence == EventRecurrence::Yearly {
                12 * every
            } else {
                every
            };
            let start = i64::from(base.year()) * 12 + i64::from(base.month0());
            let mut k = if jump {
                let r = i64::from(reach.year()) * 12 + i64::from(reach.month0());
                (r - start) / step
            } else {
                0
            };
            for _ in 0..MAX_STEPS {
                let total = start + k * step;
                let (y, m) = (total.div_euclid(12) as i32, total.rem_euclid(12) as u32 + 1);
                let Some(first) = NaiveDate::from_ymd_opt(y, m, 1) else {
                    break;
                };
                if first > last {
                    break;
                }
                // A month without that day (the 31st, 29 February) has no occurrence.
                let day = if ev.repeat_nth == 0 {
                    NaiveDate::from_ymd_opt(y, m, base.day())
                } else {
                    nth_weekday(y, m, base.weekday(), ev.repeat_nth)
                };
                if day.is_some_and(|d| !push(d)) {
                    break;
                }
                k += 1;
            }
        }
    }
    out
}

/// "Every 2 weeks on Mon, Wed until 3 Mar 2027".
pub fn repeat_summary(ev: &KnowledgeEvent) -> String {
    let n = ev.repeat_every.max(1);
    let unit = match ev.recurrence {
        EventRecurrence::None => return "Never".to_owned(),
        EventRecurrence::Daily => "day",
        EventRecurrence::Weekly => "week",
        EventRecurrence::Monthly => "month",
        EventRecurrence::Yearly => "year",
    };
    let mut s = if n == 1 {
        format!("Every {unit}")
    } else {
        format!("Every {n} {unit}s")
    };
    if ev.recurrence == EventRecurrence::Weekly && ev.repeat_days & 0x7f != 0 {
        let days: Vec<&str> = WEEKDAYS
            .iter()
            .enumerate()
            .filter(|(i, _)| ev.repeat_days & (1 << i) != 0)
            .map(|(_, d)| d.0)
            .collect();
        s.push_str(" on ");
        s.push_str(&days.join(", "));
    }
    if let Some(u) = ev.repeat_until.as_deref().and_then(parse_day) {
        s.push_str(&u.format(" until %-d %b %Y").to_string());
    } else if let Some(c) = ev.repeat_count {
        s.push_str(&format!(", {c} {}", if c == 1 { "time" } else { "times" }));
    }
    s
}

const WEEKDAYS: [(&str, &str, Weekday); 7] = [
    ("Mon", "MO", Weekday::Mon),
    ("Tue", "TU", Weekday::Tue),
    ("Wed", "WE", Weekday::Wed),
    ("Thu", "TH", Weekday::Thu),
    ("Fri", "FR", Weekday::Fri),
    ("Sat", "SA", Weekday::Sat),
    ("Sun", "SU", Weekday::Sun),
];

// ------------------------------------------------------------------------------------------------
// Changing one occurrence, the ones after it, or all of them
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Only,
    Future,
    All,
}

/// Remove the occurrence that starts on `day`, that one and all later ones, or the whole event.
pub fn delete_occurrence(events: &mut Vec<KnowledgeEvent>, id: Uuid, day: NaiveDate, scope: Scope) {
    let Some(i) = events.iter().position(|e| e.id == id) else {
        return;
    };
    let first = parse_day(&events[i].date).is_none_or(|b| day <= b);
    if events[i].recurrence == EventRecurrence::None
        || scope == Scope::All
        || (scope == Scope::Future && first)
    {
        events.remove(i);
    } else if scope == Scope::Only {
        events[i].skip_dates.push(day_key(day));
    } else {
        events[i].repeat_until = Some(day_key(day - Duration::days(1)));
        events[i].repeat_count = None;
    }
}

/// Store `edited` in place of the occurrence that starts on `day`. `edited.date` is the new start day
/// of that occurrence. Returns the id of the event that now holds it.
pub fn apply_edit(
    events: &mut Vec<KnowledgeEvent>,
    mut edited: KnowledgeEvent,
    day: NaiveDate,
    scope: Scope,
) -> Uuid {
    let Some(i) = events.iter().position(|e| e.id == edited.id) else {
        let id = edited.id;
        events.push(edited);
        return id;
    };
    let Some(base) = parse_day(&events[i].date) else {
        events[i] = edited;
        return events[i].id;
    };
    let single = events[i].recurrence == EventRecurrence::None;
    if single || scope == Scope::All || (scope == Scope::Future && day <= base) {
        let old = &events[i];
        if !single && let Some(to) = parse_day(&edited.date) {
            // The change was made on a later occurrence: move the whole series by the same amount.
            let by = to - day;
            edited.date = day_key(base + by);
            if by != Duration::zero() {
                if edited.repeat_days == old.repeat_days {
                    edited.repeat_days = rotate_days(old.repeat_days, by.num_days());
                }
                edited.skip_dates = old
                    .skip_dates
                    .iter()
                    .filter_map(|s| parse_day(s))
                    .map(|d| day_key(d + by))
                    .collect();
            }
        }
        let id = edited.id;
        events[i] = edited;
        return id;
    }
    edited.id = Uuid::new_v4();
    edited.uid.clear();
    if scope == Scope::Only {
        events[i].skip_dates.push(day_key(day));
        edited.recurrence = EventRecurrence::None;
        edited.repeat_until = None;
        edited.repeat_count = None;
        edited.skip_dates.clear();
    } else {
        if let Some(total) = events[i].repeat_count {
            let done = occurrences_before(&events[i], day);
            edited.repeat_count = Some(total.saturating_sub(done).max(1));
            events[i].repeat_count = None;
        }
        if let Some(to) = parse_day(&edited.date)
            && edited.repeat_days == events[i].repeat_days
        {
            edited.repeat_days = rotate_days(edited.repeat_days, (to - day).num_days());
        }
        edited
            .skip_dates
            .retain(|s| parse_day(s).is_some_and(|d| d > day));
        events[i].repeat_until = Some(day_key(day - Duration::days(1)));
    }
    let id = edited.id;
    events.push(edited);
    id
}

/// Occurrences that count towards `repeat_count` before `day`, skipped ones included.
fn occurrences_before(ev: &KnowledgeEvent, day: NaiveDate) -> u32 {
    let mut whole = ev.clone();
    whole.skip_dates.clear();
    whole.extra_days = 0;
    parse_day(&ev.date).map_or(0, |b| {
        occurrences(&whole, b, day - Duration::days(1)).len() as u32
    })
}

fn rotate_days(mask: u8, by: i64) -> u8 {
    let by = by.rem_euclid(7) as u32;
    let m = u32::from(mask & 0x7f);
    (((m << by) | (m >> (7 - by))) & 0x7f) as u8
}

// ------------------------------------------------------------------------------------------------
// Layout
// ------------------------------------------------------------------------------------------------

/// Side-by-side columns for events that overlap in time. `items` is `(key, start, end)` sorted by
/// start; the result is `(key, column, columns in that group)` in the same order.
pub fn pack_columns<K: Copy>(items: &[(K, u16, u16)]) -> Vec<(K, usize, usize)> {
    let mut out: Vec<(K, usize, usize)> = Vec::with_capacity(items.len());
    let mut ends: Vec<u16> = Vec::new();
    let (mut group, mut group_end) = (0usize, 0u16);
    for (i, &(key, start, end)) in items.iter().enumerate() {
        // A very short event still takes a readable height, so it must not be overlapped.
        let end = end.max(start.saturating_add(25));
        if i > 0 && start >= group_end {
            let n = ends.len();
            for o in &mut out[group..] {
                o.2 = n;
            }
            ends.clear();
            group = i;
        }
        group_end = if ends.is_empty() {
            end
        } else {
            group_end.max(end)
        };
        let col = ends.iter().position(|&e| e <= start).unwrap_or(ends.len());
        if col == ends.len() {
            ends.push(end);
        } else {
            ends[col] = end;
        }
        out.push((key, col, 1));
    }
    let n = ends.len();
    for o in &mut out[group..] {
        o.2 = n;
    }
    out
}

/// A bar across one week, for events that last all day or several days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar<K> {
    pub key: K,
    /// First and last column, 0 to 6.
    pub from: usize,
    pub to: usize,
    pub lane: usize,
    /// The event really starts (ends) here and is not cut by the edge of the week.
    pub starts: bool,
    pub ends: bool,
}

/// Lanes for bars in the `cols` days from `first`. Longer bars go on top.
pub fn week_bars<K: Copy>(
    first: NaiveDate,
    cols: usize,
    spans: impl IntoIterator<Item = (K, NaiveDate, NaiveDate)>,
) -> Vec<Bar<K>> {
    let last = cols as i64 - 1;
    let mut bars: Vec<(Bar<K>, i64)> = spans
        .into_iter()
        .filter_map(|(key, a, b)| {
            let (x, y) = ((a - first).num_days(), (b - first).num_days());
            (y >= 0 && x <= last && y >= x).then(|| {
                let bar = Bar {
                    key,
                    from: x.max(0) as usize,
                    to: y.min(last) as usize,
                    lane: 0,
                    starts: x >= 0,
                    ends: y <= last,
                };
                (bar, y - x)
            })
        })
        .collect();
    bars.sort_by_key(|(b, len)| (b.from, std::cmp::Reverse(*len)));
    let mut lanes: Vec<usize> = Vec::new();
    bars.into_iter()
        .map(|(mut b, _)| {
            b.lane = lanes
                .iter()
                .position(|&free| free <= b.from)
                .unwrap_or(lanes.len());
            if b.lane == lanes.len() {
                lanes.push(b.to + 1);
            } else {
                lanes[b.lane] = b.to + 1;
            }
            b
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------
// Alerts
// ------------------------------------------------------------------------------------------------

/// Alerts that came due in `(after, now]`, as `(event index, minutes until it starts)`.
pub fn due_alerts(
    events: &[KnowledgeEvent],
    after: chrono::NaiveDateTime,
    now: chrono::NaiveDateTime,
) -> Vec<(usize, i64)> {
    let mut out = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        let Some(before) = ev.alert_min else { continue };
        let lead = Duration::minutes(i64::from(before));
        let start_min = if ev.all_day { 9 * 60 } else { ev.start_min };
        for day in occurrences(ev, (after + lead).date(), (now + lead).date()) {
            let start = day.and_time(NaiveTime::MIN) + Duration::minutes(i64::from(start_min));
            let at = start - lead;
            if at > after && at <= now {
                out.push((i, (start - now).num_minutes()));
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------
// Quick entry: "Lunch with Sam tomorrow 1-2pm at Cafe Rio"
// ------------------------------------------------------------------------------------------------

/// Read a typed sentence into an event. Words that are not a date, time, place or repeat stay in the
/// title. Without a time the event lasts all day.
pub fn parse_quick_event(text: &str, today: NaiveDate) -> KnowledgeEvent {
    let words: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| w.trim_matches(|c: char| ",.;!".contains(c)).to_lowercase())
        .collect();
    let at = |i: usize| low.get(i).map_or("", String::as_str);
    let mut used = vec![false; words.len()];
    let mut ev = KnowledgeEvent {
        all_day: true,
        ..KnowledgeEvent::default()
    };
    let mut date: Option<NaiveDate> = None;
    let mut time: Option<(u16, Option<u16>)> = None;
    let mut dur: Option<u16> = None;

    let mut i = 0;
    while i < words.len() {
        let mut take = 0;
        // Repeats
        if at(i) == "every" || at(i) == "each" {
            let (n, k) = match at(i + 1).parse::<u16>() {
                Ok(n) => (n.max(1), 2),
                Err(_) if at(i + 1) == "other" => (2, 2),
                Err(_) => (1, 1),
            };
            let unit = at(i + k);
            let kind = match unit.trim_end_matches('s') {
                "day" => Some(EventRecurrence::Daily),
                "week" => Some(EventRecurrence::Weekly),
                "month" => Some(EventRecurrence::Monthly),
                "year" => Some(EventRecurrence::Yearly),
                "weekday" => {
                    ev.repeat_days = 0b001_1111;
                    Some(EventRecurrence::Weekly)
                }
                _ => weekday(unit).map(|d| {
                    ev.repeat_days = day_bit(d);
                    date.get_or_insert_with(|| next_weekday(today, d, false));
                    EventRecurrence::Weekly
                }),
            };
            if let Some(kind) = kind {
                (ev.recurrence, ev.repeat_every) = (kind, n);
                take = k + 1;
            }
        } else if matches!(at(i), "daily" | "weekly" | "monthly" | "yearly") {
            ev.recurrence = match at(i) {
                "daily" => EventRecurrence::Daily,
                "weekly" => EventRecurrence::Weekly,
                "monthly" => EventRecurrence::Monthly,
                _ => EventRecurrence::Yearly,
            };
            take = 1;
        }
        // Length: "for 2 hours", "for 45 min", "for 1.5h"
        if take == 0 && at(i) == "for" {
            let joined = at(i + 1);
            let cut = joined
                .find(|c: char| c.is_alphabetic())
                .unwrap_or(joined.len());
            if let Ok(n) = joined[..cut].parse::<f32>() {
                let (unit, k) = if cut < joined.len() {
                    (&joined[cut..], 2)
                } else {
                    (at(i + 2), 3)
                };
                let min = match unit {
                    "h" | "hr" | "hrs" | "hour" | "hours" => Some(n * 60.0),
                    "m" | "min" | "mins" | "minute" | "minutes" => Some(n),
                    _ => None,
                };
                if let Some(m) = min.filter(|m| *m >= 5.0) {
                    dur = Some(m.min(f32::from(DAY_MIN)) as u16);
                    take = k;
                }
            }
        }
        // Day
        if take == 0 && date.is_none() {
            let lead = usize::from(matches!(at(i), "on" | "this" | "next"));
            if let Some((d, k)) = read_day(&low[(i + lead).min(low.len())..], today) {
                let next = at(i) == "next" && weekday(at(i + 1)).is_some();
                date = Some(if next && d - today < Duration::days(7) {
                    d + Duration::days(7)
                } else {
                    d
                });
                take = lead + k;
            }
        }
        // Time
        if take == 0 && time.is_none() {
            let lead = usize::from(matches!(at(i), "at" | "from" | "@"));
            if let Some((t, k)) = read_time(&low[(i + lead).min(low.len())..], lead == 1) {
                time = Some(t);
                take = lead + k;
            }
        }
        // Place: "at" or "in" followed by something with a capital letter
        if take == 0
            && ev.location.is_empty()
            && matches!(at(i), "at" | "in" | "@")
            && words
                .get(i + 1)
                .is_some_and(|w| w.chars().next().is_some_and(char::is_uppercase))
        {
            let mut end = i + 1;
            while end < words.len()
                && read_day(&low[end..], today).is_none()
                && read_time(&low[end..], false).is_none()
                && !matches!(
                    at(end),
                    "on" | "at" | "from" | "for" | "every" | "each" | "next"
                )
            {
                end += 1;
            }
            ev.location = words[i + 1..end]
                .join(" ")
                .trim_end_matches([',', '.'])
                .to_owned();
            take = end - i;
        }
        let end = (i + take.max(1)).min(words.len());
        if take > 0 {
            used[i..end].fill(true);
        }
        i = end;
    }

    let title: Vec<&str> = words
        .iter()
        .zip(&used)
        .filter(|(_, u)| !**u)
        .map(|(w, _)| *w)
        .collect();
    ev.title = title.join(" ").trim_matches([',', ' ', '-']).to_owned();
    ev.date = day_key(date.unwrap_or(today));
    if let Some((s, e)) = time {
        ev.all_day = false;
        ev.start_min = s;
        let end = e.unwrap_or_else(|| s + dur.unwrap_or(60));
        if end > s {
            ev.end_min = end.min(DAY_MIN);
            if end > DAY_MIN {
                (ev.end_min, ev.extra_days) = (end - DAY_MIN, 1);
            }
        } else {
            (ev.end_min, ev.extra_days) = (end, 1);
        }
        normalise(&mut ev);
    }
    ev
}

fn weekday(w: &str) -> Option<Weekday> {
    if w.len() < 3 {
        return None;
    }
    let full = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    // "mon", "tues", "thurs" and the plural "mondays", but not "month" or "sunny".
    let w = w
        .strip_suffix('s')
        .filter(|w| full.contains(w))
        .unwrap_or(w);
    full.iter()
        .position(|f| f.starts_with(w))
        .map(|i| WEEKDAYS[i].2)
}

fn next_weekday(from: NaiveDate, d: Weekday, skip_today: bool) -> NaiveDate {
    let ahead = (7 + d.num_days_from_monday() - from.weekday().num_days_from_monday()) % 7;
    let ahead = if ahead == 0 && skip_today { 7 } else { ahead };
    from + Duration::days(i64::from(ahead))
}

fn month(w: &str) -> Option<u32> {
    let full = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    if w.len() < 3 {
        return None;
    }
    full.iter()
        .position(|f| f.starts_with(w))
        .map(|i| i as u32 + 1)
}

fn day_number(w: &str) -> Option<u32> {
    let digits = w.trim_end_matches(|c: char| c.is_alphabetic());
    let rest = &w[digits.len()..];
    matches!(rest, "" | "st" | "nd" | "rd" | "th")
        .then(|| digits.parse().ok())
        .flatten()
        .filter(|d| (1..=31).contains(d))
}

/// A day at the start of `w`, with the number of words it took.
pub(crate) fn read_day(w: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let a = w.first()?.as_str();
    let b = w.get(1).map_or("", String::as_str);
    match a {
        "today" | "tonight" => return Some((today, 1)),
        "tomorrow" | "tmr" => return Some((today + Duration::days(1), 1)),
        _ => {}
    }
    if let Ok(d) = NaiveDate::parse_from_str(a, "%Y-%m-%d") {
        return Some((d, 1));
    }
    if a == "in"
        && let Ok(n) = b.parse::<i64>()
        && (1..=3650).contains(&n)
    {
        return match w.get(2)?.trim_end_matches('s') {
            "day" => Some((today + Duration::days(n), 3)),
            "week" => Some((today + Duration::days(7 * n), 3)),
            "month" => Some((shift_months(today, n as i32), 3)),
            _ => None,
        };
    }
    if let Some(d) = weekday(a) {
        return Some((next_weekday(today, d, true), 1));
    }
    let (m, d) = match (month(a), day_number(b)) {
        (Some(m), Some(d)) => (m, d),
        _ => (month(b)?, day_number(a)?),
    };
    if let Some(y) = w
        .get(2)
        .filter(|y| y.len() == 4)
        .and_then(|y| y.parse::<i32>().ok())
    {
        return NaiveDate::from_ymd_opt(y, m, d).map(|x| (x, 3));
    }
    let day = NaiveDate::from_ymd_opt(today.year(), m, d)?;
    let day = if day < today {
        NaiveDate::from_ymd_opt(today.year() + 1, m, d)?
    } else {
        day
    };
    Some((day, 2))
}

/// `(minutes, has am/pm, is unmistakably a time)`
fn read_clock(w: &str) -> Option<(u16, bool, bool)> {
    match w {
        "noon" => return Some((12 * 60, true, true)),
        "midnight" => return Some((0, true, true)),
        _ => {}
    }
    let (num, half) = if let Some(n) = w.strip_suffix("am") {
        (n, Some(false))
    } else if let Some(n) = w.strip_suffix("pm") {
        (n, Some(true))
    } else {
        (w, None)
    };
    let (h, m) = num.split_once(':').unwrap_or((num, "0"));
    if h.is_empty() || h.len() > 2 || (num.contains(':') && m.len() != 2) {
        return None;
    }
    let (mut h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    if h > 23 || m > 59 || (half.is_some() && !(1..=12).contains(&h)) {
        return None;
    }
    if let Some(pm) = half {
        h = h % 12 + if pm { 12 } else { 0 };
    }
    Some((
        h * 60 + m,
        half.is_some(),
        half.is_some() || num.contains(':'),
    ))
}

/// A time or range at the start of `w`. A bare number only counts after "at" or "from".
fn read_time(w: &[String], bare_ok: bool) -> Option<((u16, Option<u16>), usize)> {
    let first = w.first()?.replace(['–', '—'], "-");
    let (a, b, mut n) = if let Some((a, b)) = first
        .split_once('-')
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
    {
        (a.to_owned(), Some(b.to_owned()), 1)
    } else if w
        .get(1)
        .is_some_and(|x| matches!(x.as_str(), "-" | "–" | "to" | "until"))
        && w.get(2).is_some_and(|x| read_clock(x).is_some())
    {
        (first, w.get(2).cloned(), 3)
    } else {
        (first, None, 1)
    };
    // "3 pm" written apart
    let half_after = |k: usize| {
        w.get(k)
            .filter(|x| matches!(x.as_str(), "am" | "pm"))
            .cloned()
            .unwrap_or_default()
    };
    let tail = half_after(n);
    let (a, b) = match b {
        Some(b) => (a, Some(b + &tail)),
        None => (a + &tail, None),
    };
    n += usize::from(!tail.is_empty());
    let (mut s, s_half, s_sure) = read_clock(&a)?;
    let end = match &b {
        Some(b) => Some(read_clock(b)?),
        None => None,
    };
    if !(s_sure || bare_ok || end.is_some_and(|e| e.2)) {
        return None;
    }
    if let Some((e, true, _)) = end
        && !s_half
        && s < 12 * 60
        && e >= 12 * 60
        && s + 12 * 60 < e
    {
        s += 12 * 60; // "1-2pm" starts in the afternoon too
    } else if end.is_none_or(|e| !e.1) && !s_sure && (1..7).contains(&(s / 60)) {
        s += 12 * 60; // "at 3" means the afternoon
    }
    let end = end.map(|(e, half, _)| {
        if !half && e <= s && e + 12 * 60 > s && e < 12 * 60 {
            e + 12 * 60
        } else {
            e
        }
    });
    Some(((s, end), n))
}

// ------------------------------------------------------------------------------------------------
// .ics files (RFC 5545)
// ------------------------------------------------------------------------------------------------

/// Escape text and fold the line at 75 octets, never inside a character.
fn ics_line(out: &mut String, name: &str, value: &str) {
    let line = format!("{name}:{value}");
    let (mut used, mut limit) = (0, 75);
    for c in line.chars() {
        if used + c.len_utf8() > limit {
            out.push_str("\r\n ");
            (used, limit) = (0, 74);
        }
        out.push(c);
        used += c.len_utf8();
    }
    out.push_str("\r\n");
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace(['\n', '\r'], "\\n")
}

fn ics_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.trim().chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out.trim().to_owned()
}

fn rrule(ev: &KnowledgeEvent) -> Option<String> {
    let freq = match ev.recurrence {
        EventRecurrence::None => return None,
        EventRecurrence::Daily => "DAILY",
        EventRecurrence::Weekly => "WEEKLY",
        EventRecurrence::Monthly => "MONTHLY",
        EventRecurrence::Yearly => "YEARLY",
    };
    let mut r = format!("FREQ={freq}");
    if ev.repeat_every > 1 {
        r.push_str(&format!(";INTERVAL={}", ev.repeat_every));
    }
    if ev.recurrence == EventRecurrence::Weekly && ev.repeat_days & 0x7f != 0 {
        let days: Vec<&str> = (0..7)
            .filter(|i| ev.repeat_days & (1 << i) != 0)
            .map(|i| WEEKDAYS[i].1)
            .collect();
        r.push_str(&format!(";BYDAY={}", days.join(",")));
    } else if ev.repeat_nth != 0
        && let Some(d) = parse_day(&ev.date)
    {
        if ev.recurrence == EventRecurrence::Yearly {
            r.push_str(&format!(";BYMONTH={}", d.month()));
        }
        let day = WEEKDAYS[d.weekday().num_days_from_monday() as usize].1;
        r.push_str(&format!(";BYDAY={}{day}", ev.repeat_nth));
    }
    if let Some(u) = ev.repeat_until.as_deref().and_then(parse_day) {
        // UNTIL has the same type as DTSTART.
        let time = if ev.all_day { "" } else { "T235959" };
        r.push_str(&format!(";UNTIL={}{time}", u.format("%Y%m%d")));
    } else if let Some(c) = ev.repeat_count {
        r.push_str(&format!(";COUNT={c}"));
    }
    Some(r)
}

fn stamp(day: NaiveDate, min: u16) -> String {
    let (day, min) = if min >= DAY_MIN {
        (day + Duration::days(1), min - DAY_MIN)
    } else {
        (day, min)
    };
    format!("{}T{:02}{:02}00", day.format("%Y%m%d"), min / 60, min % 60)
}

pub fn export_ics(events: &[KnowledgeEvent], now: DateTime<Utc>) -> String {
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//NoteTypeSys//Calendar//EN\r\nCALSCALE:GREGORIAN\r\n",
    );
    let made = now.format("%Y%m%dT%H%M%SZ").to_string();
    for ev in events {
        let Some(day) = parse_day(&ev.date) else {
            continue;
        };
        let last = day + Duration::days(i64::from(ev.extra_days));
        out.push_str("BEGIN:VEVENT\r\n");
        let uid = if ev.uid.is_empty() {
            format!("{}@notetypesys", ev.id)
        } else {
            ev.uid.clone()
        };
        ics_line(&mut out, "UID", &uid);
        ics_line(&mut out, "DTSTAMP", &made);
        if ev.all_day {
            let end = last + Duration::days(1); // the end day itself is not included
            ics_line(
                &mut out,
                "DTSTART;VALUE=DATE",
                &day.format("%Y%m%d").to_string(),
            );
            ics_line(
                &mut out,
                "DTEND;VALUE=DATE",
                &end.format("%Y%m%d").to_string(),
            );
        } else {
            ics_line(&mut out, "DTSTART", &stamp(day, ev.start_min));
            ics_line(&mut out, "DTEND", &stamp(last, ev.end_min));
        }
        ics_line(&mut out, "SUMMARY", &ics_escape(&ev.title));
        for (name, text) in [("LOCATION", &ev.location), ("DESCRIPTION", &ev.notes)] {
            if !text.trim().is_empty() {
                ics_line(&mut out, name, &ics_escape(text.trim()));
            }
        }
        if !ev.url.trim().is_empty() {
            ics_line(&mut out, "URL", ev.url.trim());
        }
        if let Some(r) = rrule(ev) {
            ics_line(&mut out, "RRULE", &r);
        }
        for d in ev.skip_dates.iter().filter_map(|s| parse_day(s)) {
            if ev.all_day {
                ics_line(
                    &mut out,
                    "EXDATE;VALUE=DATE",
                    &d.format("%Y%m%d").to_string(),
                );
            } else {
                ics_line(&mut out, "EXDATE", &stamp(d, ev.start_min));
            }
        }
        if let Some(m) = ev.alert_min {
            out.push_str("BEGIN:VALARM\r\nACTION:DISPLAY\r\n");
            ics_line(&mut out, "DESCRIPTION", &ics_escape(&ev.title));
            ics_line(&mut out, "TRIGGER", &format!("-PT{m}M"));
            out.push_str("END:VALARM\r\n");
        }
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

/// `(day, minutes)`; no minutes for a whole day. UTC times become local, others are kept as written.
fn ics_time(v: &str) -> Option<(NaiveDate, Option<u16>)> {
    let v = v.trim();
    let (body, utc) = v.strip_suffix('Z').map_or((v, false), |b| (b, true));
    let (d, t) = body.split_once('T').map_or((body, ""), |(d, t)| (d, t));
    let day = NaiveDate::parse_from_str(d, "%Y%m%d").ok()?;
    if t.is_empty() {
        return Some((day, None));
    }
    let time = NaiveTime::parse_from_str(t, "%H%M%S")
        .or_else(|_| NaiveTime::parse_from_str(t, "%H%M"))
        .ok()?;
    let at = day.and_time(time);
    let at = if utc {
        at.and_utc().with_timezone(&Local).naive_local()
    } else {
        at
    };
    Some((at.date(), Some((at.hour() * 60 + at.minute()) as u16)))
}

/// `PT1H30M`, `P2D`, `-PT15M` in minutes.
fn ics_duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (sign, v) = v.strip_prefix('-').map_or((1, v), |r| (-1, r));
    let v = v.trim_start_matches('+').strip_prefix('P')?;
    let (mut total, mut num) = (0i64, 0i64);
    for c in v.chars() {
        match c {
            '0'..='9' => {
                num = num
                    .checked_mul(10)?
                    .checked_add(i64::from(c as u8 - b'0'))?
            }
            'T' => {}
            _ => {
                let unit = match c {
                    'W' => 7 * 1440,
                    'D' => 1440,
                    'H' => 60,
                    'M' => 1,
                    'S' => 0,
                    _ => return None,
                };
                total = total.checked_add(num.checked_mul(unit)?)?;
                num = 0;
            }
        }
    }
    Some(sign * total)
}

fn read_rrule(ev: &mut KnowledgeEvent, rule: &str) {
    for part in rule.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k {
            "FREQ" => {
                ev.recurrence = match v {
                    "DAILY" => EventRecurrence::Daily,
                    "WEEKLY" => EventRecurrence::Weekly,
                    "MONTHLY" => EventRecurrence::Monthly,
                    "YEARLY" => EventRecurrence::Yearly,
                    _ => EventRecurrence::None,
                }
            }
            "INTERVAL" => ev.repeat_every = v.parse().unwrap_or(1).max(1),
            "COUNT" => ev.repeat_count = v.parse().ok(),
            "UNTIL" => ev.repeat_until = ics_time(v).map(|(d, _)| day_key(d)),
            "BYDAY" => {
                for d in v.split(',') {
                    let Some(at) = d.len().checked_sub(2).filter(|&n| d.is_char_boundary(n)) else {
                        continue;
                    };
                    let (nth, code) = d.split_at(at);
                    if let Some(i) = WEEKDAYS.iter().position(|w| w.1 == code) {
                        ev.repeat_days |= 1 << i;
                        ev.repeat_nth = nth.parse().unwrap_or(0);
                    }
                }
            }
            _ => {}
        }
    }
    if ev.recurrence != EventRecurrence::Weekly {
        ev.repeat_days = 0;
    }
    ev.repeat_nth = match ev.recurrence {
        EventRecurrence::Monthly | EventRecurrence::Yearly => ev.repeat_nth.clamp(-1, 5),
        _ => 0,
    };
}

/// Read every event of an `.ics` file. A changed occurrence of a series becomes its own event.
pub fn parse_ics(raw: &str, calendar: Uuid) -> Vec<KnowledgeEvent> {
    let text = raw
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let mut out: Vec<KnowledgeEvent> = Vec::new();
    let mut overrides: Vec<(String, NaiveDate)> = Vec::new();
    let mut cur: Option<KnowledgeEvent> = None;
    let (mut end, mut length): (Option<(NaiveDate, Option<u16>)>, Option<i64>) = (None, None);
    let (mut in_alarm, mut cancelled) = (false, false);
    let mut replaces: Option<NaiveDate> = None;
    for line in text.lines() {
        let line = line.trim_end();
        match line {
            "BEGIN:VEVENT" => {
                cur = Some(KnowledgeEvent {
                    date: String::new(),
                    category_id: calendar,
                    ..KnowledgeEvent::default()
                });
                (end, length, replaces, cancelled) = (None, None, None, false);
                continue;
            }
            "BEGIN:VALARM" => {
                in_alarm = true;
                continue;
            }
            "END:VALARM" => {
                in_alarm = false;
                continue;
            }
            "END:VEVENT" => {
                in_alarm = false;
                let Some(mut ev) = cur.take() else { continue };
                if let Some(day) = replaces {
                    overrides.push((ev.uid.clone(), day));
                    ev.uid.clear(); // it is an event of its own from here on
                }
                let Some(start) = parse_day(&ev.date).filter(|_| !cancelled) else {
                    continue;
                };
                finish_length(&mut ev, start, end, length);
                if ev.title.is_empty() {
                    ev.title = "Untitled event".to_owned();
                }
                out.push(ev);
                continue;
            }
            _ => {}
        }
        let (Some(ev), Some((prop, val))) = (cur.as_mut(), split_property(line)) else {
            continue;
        };
        let name = prop.split(';').next().unwrap_or(prop);
        if in_alarm {
            if name == "TRIGGER"
                && ev.alert_min.is_none()
                && let Some(m) = ics_duration(val).filter(|m| *m <= 0)
            {
                ev.alert_min = u16::try_from(-m).ok();
            }
            continue;
        }
        match name {
            "SUMMARY" => ev.title = ics_unescape(val).replace('\n', " "),
            "LOCATION" => ev.location = ics_unescape(val),
            "DESCRIPTION" => ev.notes = ics_unescape(val),
            "URL" => ev.url = val.trim().to_owned(),
            "UID" => ev.uid = val.trim().to_owned(),
            "STATUS" => cancelled = val.trim() == "CANCELLED",
            "RRULE" => read_rrule(ev, val.trim()),
            "RECURRENCE-ID" => replaces = ics_time(val).map(|t| t.0),
            "EXDATE" => ev
                .skip_dates
                .extend(val.split(',').filter_map(ics_time).map(|t| day_key(t.0))),
            "DTSTART" => {
                if let Some((d, t)) = ics_time(val) {
                    ev.date = day_key(d);
                    ev.all_day = t.is_none();
                    ev.start_min = t.unwrap_or(9 * 60);
                }
            }
            "DTEND" => end = ics_time(val),
            "DURATION" => length = ics_duration(val),
            _ => {}
        }
    }
    for (uid, day) in overrides {
        if let Some(series) = out
            .iter_mut()
            .find(|e| e.uid == uid && !uid.is_empty() && e.recurrence != EventRecurrence::None)
        {
            series.skip_dates.push(day_key(day));
        }
    }
    out
}

/// Split at the first colon that is not inside a quoted parameter.
fn split_property(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = line.char_indices().find_map(|(i, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (c == ':' && !quoted).then_some(i)
    })?;
    Some((&line[..at], &line[at + 1..]))
}

fn finish_length(
    ev: &mut KnowledgeEvent,
    start: NaiveDate,
    end: Option<(NaiveDate, Option<u16>)>,
    length: Option<i64>,
) {
    let days = |d: i64| u16::try_from(d.max(0)).unwrap_or(0);
    if ev.all_day {
        let last = match (end, length) {
            (Some((d, _)), _) => (d - start).num_days() - 1,
            (None, Some(m)) => m / 1440 - 1,
            (None, None) => 0,
        };
        ev.extra_days = days(last);
        return;
    }
    let total = match (end, length) {
        (Some((d, t)), _) => (d - start).num_days() * 1440 + i64::from(t.unwrap_or(0)),
        (None, Some(m)) => i64::from(ev.start_min) + m,
        (None, None) => i64::from(ev.start_min) + 60,
    }
    .max(i64::from(ev.start_min));
    // Midnight belongs to the day before.
    let last = if total > 0 && total % 1440 == 0 {
        total / 1440 - 1
    } else {
        total / 1440
    };
    ev.extra_days = days(last);
    ev.end_min = (total - last * 1440).clamp(0, i64::from(DAY_MIN)) as u16;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        parse_day(s).unwrap()
    }

    fn event(date: &str, kind: EventRecurrence) -> KnowledgeEvent {
        KnowledgeEvent {
            title: "Standup".into(),
            date: date.into(),
            recurrence: kind,
            ..KnowledgeEvent::default()
        }
    }

    fn days(ev: &KnowledgeEvent, a: &str, b: &str) -> Vec<String> {
        occurrences(ev, d(a), d(b))
            .into_iter()
            .map(day_key)
            .collect()
    }

    #[test]
    fn repeats_do_not_run_out_years_later() {
        // The old index stopped a monthly event after two years.
        let ev = event("2020-01-15", EventRecurrence::Monthly);
        assert_eq!(days(&ev, "2026-12-01", "2026-12-31"), ["2026-12-15"]);
        let ev = event("1999-12-24", EventRecurrence::Yearly);
        assert_eq!(days(&ev, "2026-01-01", "2026-12-31"), ["2026-12-24"]);
        let ev = event("2001-01-01", EventRecurrence::Daily);
        assert_eq!(days(&ev, "2026-12-30", "2026-12-31").len(), 2);
    }

    #[test]
    fn intervals_weekdays_counts_and_gaps() {
        let mut ev = event("2026-12-01", EventRecurrence::Weekly); // a Tuesday
        ev.repeat_every = 2;
        ev.repeat_days = day_bit(Weekday::Tue) | day_bit(Weekday::Thu);
        assert_eq!(
            days(&ev, "2026-12-01", "2026-12-31"),
            [
                "2026-12-01",
                "2026-12-03",
                "2026-12-15",
                "2026-12-17",
                "2026-12-29",
                "2026-12-31"
            ]
        );
        ev.repeat_count = Some(3);
        assert_eq!(days(&ev, "2026-12-10", "2026-12-31"), ["2026-12-15"]);
        ev.repeat_count = None;
        ev.repeat_until = Some("2026-12-15".into());
        ev.skip_dates = vec!["2026-12-03".into()];
        assert_eq!(
            days(&ev, "2026-12-01", "2027-02-01"),
            ["2026-12-01", "2026-12-15"]
        );
        // The 31st exists in seven months only.
        let ev = event("2026-01-31", EventRecurrence::Monthly);
        assert_eq!(days(&ev, "2026-01-01", "2026-12-31").len(), 7);
    }

    #[test]
    fn nth_weekday_of_the_month() {
        let mut ev = event("2026-12-08", EventRecurrence::Monthly);
        ev.repeat_nth = 2; // second Tuesday
        assert_eq!(
            days(&ev, "2026-12-01", "2027-02-28"),
            ["2026-12-08", "2027-01-12", "2027-02-09"]
        );
        let mut ev = event("2026-12-25", EventRecurrence::Monthly);
        ev.repeat_nth = -1; // last Friday
        assert_eq!(days(&ev, "2027-01-01", "2027-01-31"), ["2027-01-29"]);
    }

    #[test]
    fn long_events_reach_into_the_window() {
        let mut ev = event("2026-12-28", EventRecurrence::None);
        ev.extra_days = 5;
        assert_eq!(days(&ev, "2027-01-01", "2027-01-03"), ["2026-12-28"]);
        assert!(days(&ev, "2027-01-03", "2027-01-09").is_empty());
    }

    #[test]
    fn editing_one_later_or_all_occurrences() {
        let base = event("2026-12-01", EventRecurrence::Weekly);
        let edit = |title: &str, date: &str| KnowledgeEvent {
            title: title.into(),
            date: date.into(),
            ..base.clone()
        };
        let titles = |ev: &[KnowledgeEvent]| -> Vec<(String, String)> {
            let mut v: Vec<_> = ev
                .iter()
                .flat_map(|e| {
                    days(e, "2026-12-01", "2026-12-31")
                        .into_iter()
                        .map(|x| (x, e.title.clone()))
                })
                .collect();
            v.sort();
            v
        };
        let mut evs = vec![base.clone()];
        apply_edit(
            &mut evs,
            edit("Moved", "2026-12-09"),
            d("2026-12-08"),
            Scope::Only,
        );
        let t = titles(&evs);
        assert_eq!(t.len(), 5);
        assert_eq!(t[1], ("2026-12-09".into(), "Moved".into()));

        let mut evs = vec![base.clone()];
        apply_edit(
            &mut evs,
            edit("New", "2026-12-16"),
            d("2026-12-15"),
            Scope::Future,
        );
        let t = titles(&evs);
        assert_eq!(t[1], ("2026-12-08".into(), "Standup".into()));
        assert_eq!(t[2], ("2026-12-16".into(), "New".into()));
        assert_eq!(t.len(), 5);

        let mut evs = vec![base.clone()];
        apply_edit(
            &mut evs,
            edit("All", "2026-12-16"),
            d("2026-12-15"),
            Scope::All,
        );
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].date, "2026-12-02");

        let mut evs = vec![base.clone()];
        delete_occurrence(&mut evs, base.id, d("2026-12-15"), Scope::Only);
        assert_eq!(titles(&evs).len(), 4);
        delete_occurrence(&mut evs, base.id, d("2026-12-08"), Scope::Future);
        assert_eq!(titles(&evs).len(), 1);
        delete_occurrence(&mut evs, base.id, d("2026-12-01"), Scope::All);
        assert!(evs.is_empty());
    }

    #[test]
    fn a_counted_series_keeps_its_total_when_split() {
        let mut base = event("2026-12-01", EventRecurrence::Daily);
        base.repeat_count = Some(10);
        let mut evs = vec![base.clone()];
        let later = KnowledgeEvent {
            date: "2026-12-05".into(),
            ..base
        };
        apply_edit(&mut evs, later, d("2026-12-05"), Scope::Future);
        let total: usize = evs
            .iter()
            .map(|e| occurrences(e, d("2026-12-01"), d("2027-01-31")).len())
            .sum();
        assert_eq!(total, 10);
    }

    #[test]
    fn overlapping_events_share_the_width() {
        let v = pack_columns(&[(0, 540, 600), (1, 550, 610), (2, 600, 660), (3, 700, 760)]);
        assert_eq!(v, [(0, 0, 2), (1, 1, 2), (2, 0, 2), (3, 0, 1)]);
        assert!(pack_columns::<u8>(&[]).is_empty());
    }

    #[test]
    fn bars_cross_weeks_and_stack() {
        let bars = week_bars(
            d("2026-12-21"),
            7,
            [
                ('a', d("2026-12-18"), d("2026-12-22")),
                ('b', d("2026-12-22"), d("2026-12-30")),
                ('c', d("2026-12-23"), d("2026-12-23")),
                ('x', d("2026-12-28"), d("2026-12-29")),
            ],
        );
        assert_eq!(bars.len(), 3);
        assert_eq!(
            (bars[0].from, bars[0].to, bars[0].starts, bars[0].ends),
            (0, 1, false, true)
        );
        assert_eq!(
            (bars[1].from, bars[1].to, bars[1].lane, bars[1].ends),
            (1, 6, 1, false)
        );
        assert_eq!(bars[2].lane, 0);
    }

    #[test]
    fn quick_entry_reads_plain_sentences() {
        let today = d("2026-12-24"); // Thursday
        let q = |s: &str| parse_quick_event(s, today);
        let e = q("Lunch with Sam tomorrow 1-2pm at Cafe Rio");
        assert_eq!(e.title, "Lunch with Sam");
        assert_eq!(
            (e.date.as_str(), e.start_min, e.end_min),
            ("2026-12-25", 780, 840)
        );
        assert_eq!(e.location, "Cafe Rio");
        let e = q("Dentist on Jan 5 at 9:30");
        assert_eq!(
            (e.title.as_str(), e.date.as_str()),
            ("Dentist", "2027-01-05")
        );
        assert_eq!((e.start_min, e.end_min), (570, 630));
        let e = q("Standup every weekday 9am for 15 min");
        assert_eq!((e.title.as_str(), e.repeat_days), ("Standup", 0b1_1111));
        assert_eq!((e.start_min, e.end_min), (540, 555));
        let e = q("Mum's birthday 3 march yearly");
        assert!(e.all_day);
        assert_eq!(e.recurrence, EventRecurrence::Yearly);
        assert_eq!(
            (e.title.as_str(), e.date.as_str()),
            ("Mum's birthday", "2027-03-03")
        );
        let e = q("Party friday 10pm-2am");
        assert_eq!((e.start_min, e.end_min, e.extra_days), (1320, 120, 1));
        // Numbers and small words that are not a time or place stay in the title.
        let e = q("Buy 3 apples in the month of may");
        assert_eq!(e.title, "Buy 3 apples in the month of may");
        assert!(q("").title.is_empty());
        q("every at for in on next 99:99 -5- –");
    }

    #[test]
    fn times_are_read_and_written() {
        for (s, m) in [
            ("9", 540),
            ("930", 570),
            ("9.30 pm", 1290),
            ("23:15", 1395),
            ("noon", 720),
        ] {
            assert_eq!(parse_time(s), Some(m), "{s}");
        }
        assert_eq!(parse_time("25"), None);
        assert_eq!(parse_time("é"), None);
        assert_eq!(fmt_time(0, true), "12:00 AM");
        assert_eq!(fmt_time(13 * 60 + 5, true), "1:05 PM");
        assert_eq!(fmt_time(DAY_MIN, false), "0:00");
        let mut ev = event("2026-12-24", EventRecurrence::None);
        (ev.start_min, ev.end_min) = (22 * 60, 0);
        normalise(&mut ev);
        assert_eq!((ev.end_min, ev.extra_days), (DAY_MIN, 0));
    }

    #[test]
    fn ics_round_trip_keeps_everything() {
        let mut a = event("2026-12-08", EventRecurrence::Monthly);
        a.title = "Review; plans, notes \\ more".into();
        a.location = "Room 4, second floor".into();
        a.notes = "Line one\nLine two with a long tail so that the line must be folded somewhere – ünïcödé".into();
        a.url = "https://example.com/a:b".into();
        a.repeat_nth = 2;
        a.repeat_count = Some(6);
        a.skip_dates = vec!["2027-01-12".into()];
        a.alert_min = Some(15);
        let mut b = event("2026-12-28", EventRecurrence::None);
        (b.all_day, b.extra_days) = (true, 4);
        let mut c = event("2026-12-31", EventRecurrence::None);
        (c.start_min, c.end_min, c.extra_days) = (22 * 60, 90, 1);
        let mut e = event("2026-12-30", EventRecurrence::Weekly);
        (e.start_min, e.end_min) = (23 * 60, DAY_MIN);
        e.repeat_days = 0b100;
        e.repeat_until = Some("2027-02-01".into());
        let all = [a, b, c, e];
        let text = export_ics(&all, Utc::now());
        assert!(text.lines().all(|l| l.len() <= 75), "{text}");
        let back = parse_ics(&text, Uuid::nil());
        assert_eq!(back.len(), all.len());
        for (x, y) in all.iter().zip(&back) {
            assert_eq!(x.title, y.title);
            assert_eq!(x.notes, y.notes);
            assert_eq!(x.location, y.location);
            assert_eq!(x.url, y.url);
            assert_eq!(
                (&x.date, x.all_day, x.extra_days),
                (&y.date, y.all_day, y.extra_days)
            );
            if !x.all_day {
                assert_eq!((x.start_min, x.end_min), (y.start_min, y.end_min));
            }
            assert_eq!(x.alert_min, y.alert_min);
            assert_eq!(
                occurrences(x, d("2026-12-01"), d("2028-01-01")),
                occurrences(y, d("2026-12-01"), d("2028-01-01"))
            );
        }
    }

    #[test]
    fn ics_reads_changed_and_cancelled_occurrences() {
        let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s1\r\nDTSTART;TZID=\"Europe/Berlin\":20261201T090000\r\nDURATION:PT45M\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Team\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s1\r\nRECURRENCE-ID:20261208T090000\r\nDTSTART:20261209T100000\r\nDTEND:20261209T110000\r\nSUMMARY:Team moved\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:x\r\nSTATUS:CANCELLED\r\nDTSTART:20261201T090000\r\nSUMMARY:Gone\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse_ics(raw, Uuid::nil());
        assert_eq!(evs.len(), 2);
        assert_eq!((evs[0].start_min, evs[0].end_min), (540, 585));
        assert_eq!(
            days(&evs[0], "2026-12-01", "2026-12-15"),
            ["2026-12-01", "2026-12-15"]
        );
        assert_eq!(evs[1].date, "2026-12-09");
        for junk in [
            "",
            "BEGIN:VEVENT",
            "BEGIN:VEVENT\nDTSTART:2026\nRRULE:FREQ=;BYDAY=é\nEND:VEVENT",
            "END:VEVENT\n:",
        ] {
            parse_ics(junk, Uuid::nil());
        }
    }

    #[test]
    fn alerts_fire_once() {
        let mut ev = event("2026-12-24", EventRecurrence::Daily);
        ev.alert_min = Some(10); // starts 09:00
        let t = |h, m| d("2026-12-25").and_hms_opt(h, m, 0).unwrap();
        assert_eq!(due_alerts(&[ev.clone()], t(8, 49), t(8, 50)), [(0, 10)]);
        assert!(due_alerts(&[ev], t(8, 50), t(8, 51)).is_empty());
    }
}
