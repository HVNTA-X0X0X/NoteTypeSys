//! Anki packages (`.apkg`): cards with their pictures and their schedule, in and out.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, Write as _};
use std::sync::LazyLock;

use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use serde_json::{Value as Json, json};

use super::html::{Dom, is_block};
use super::sqlite::{Database, Table, Value, write};
use crate::model::library::{Flashcard, FlashcardDeck};

/// Larger ones are more likely an attack than a collection.
const MOST: u64 = 1 << 30;
const PICTURE: u64 = 64 << 20;

/// What a package held. Pictures are given to `keep`, which stores them and says their name.
#[derive(Default)]
pub struct Imported {
    pub decks: Vec<FlashcardDeck>,
    /// Sounds and films in the cards, which are left out.
    pub sounds: usize,
}

fn unpack(raw: Vec<u8>, most: u64) -> Result<Vec<u8>, String> {
    if raw.get(..4) != Some(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Ok(raw);
    }
    let broken = |e: &dyn std::fmt::Display| format!("The package is damaged: {e}");
    let decoder = ruzstd::decoding::StreamingDecoder::new(&raw[..]).map_err(|e| broken(&e))?;
    let mut out = Vec::new();
    decoder
        .take(most + 1)
        .read_to_end(&mut out)
        .map_err(|e| broken(&e))?;
    if out.len() as u64 > most {
        return Err("The package is too large".into());
    }
    Ok(out)
}

fn entry<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    most: u64,
) -> Result<Vec<u8>, String> {
    let file = zip.by_name(name).map_err(|e| e.to_string())?;
    let raw = crate::model::import_safety::read_bounded(file, most, "The package")?;
    unpack(raw, most)
}

/// The fields of a message in Google's format: their number and content.
fn fields(b: &[u8]) -> Vec<(u64, &[u8])> {
    fn number(b: &[u8], at: &mut usize) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let c = *b.get(*at)?;
            *at += 1;
            v |= u64::from(c & 0x7f) << shift;
            if c < 0x80 {
                return Some(v);
            }
        }
        None
    }
    let (mut at, mut out) = (0, Vec::new());
    while let Some(key) = number(b, &mut at) {
        let len = match key & 7 {
            0 if number(b, &mut at).is_some() => continue,
            1 => 8,
            2 => match number(b, &mut at) {
                Some(n) => n as usize,
                None => break,
            },
            5 => 4,
            _ => break,
        };
        let Some(part) = at.checked_add(len).and_then(|end| b.get(at..end)) else {
            break;
        };
        at += len;
        if key & 7 == 2 {
            out.push((key >> 3, part));
        }
    }
    out
}

fn string(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A kind of note: its fields and what its cards ask and answer.
#[derive(Default)]
struct Kind {
    fields: Vec<String>,
    cards: Vec<(String, String)>,
}

fn kinds(db: &Database<'_>, col: &[Value]) -> Result<HashMap<i64, Kind>, String> {
    let mut out: HashMap<i64, Kind> = HashMap::new();
    if db.has("notetypes") {
        for (_, row) in db.rows("fields")? {
            if let [kind, _, name, ..] = &row[..] {
                let kind = out.entry(kind.int()).or_default();
                kind.fields.push(name.text().to_owned());
            }
        }
        for (_, row) in db.rows("templates")? {
            let (Some(kind), Some(config)) = (row.first(), row.get(5)) else {
                continue;
            };
            let mut card = (String::new(), String::new());
            for (n, part) in fields(config.blob()) {
                match n {
                    1 => card.0 = string(part),
                    2 => card.1 = string(part),
                    _ => {}
                }
            }
            out.entry(kind.int()).or_default().cards.push(card);
        }
        return Ok(out);
    }
    let models: Json = serde_json::from_str(col.get(9).map_or("", Value::text)).unwrap_or_default();
    for (id, model) in models.as_object().into_iter().flatten() {
        let list = |key: &str| {
            let mut list = model[key].as_array().cloned().unwrap_or_default();
            list.sort_by_key(|v| v["ord"].as_i64());
            list
        };
        let text = |v: &Json, key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let kind = Kind {
            fields: list("flds").iter().map(|f| text(f, "name")).collect(),
            cards: list("tmpls")
                .iter()
                .map(|t| (text(t, "qfmt"), text(t, "afmt")))
                .collect(),
        };
        out.insert(id.parse().unwrap_or(0), kind);
    }
    Ok(out)
}

fn deck_names(db: &Database<'_>, col: &[Value]) -> Result<HashMap<i64, String>, String> {
    let nice = |name: &str| name.replace("::", ": ").replace('\u{1f}', ": ");
    if db.has("decks") {
        let rows = db.rows("decks")?.into_iter();
        return Ok(rows
            .filter_map(|(id, row)| Some((id, nice(row.get(1)?.text()))))
            .collect());
    }
    let decks: Json = serde_json::from_str(col.get(10).map_or("", Value::text)).unwrap_or_default();
    let decks = decks.as_object().into_iter().flatten();
    Ok(decks
        .filter_map(|(id, d)| Some((id.parse().ok()?, nice(d["name"].as_str()?))))
        .collect())
}

static GAP: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?s)\{\{c(\d+)::(.*?)(?:::(.*?))?\}\}").ok());

/// The gaps of a cloze text. The one with this number is asked, or open with the answer.
fn cloze(text: &str, asked: usize, open: bool) -> String {
    let Some(gap) = GAP.as_ref() else {
        return text.to_owned();
    };
    let shown = gap.replace_all(text, |c: &regex::Captures<'_>| {
        if open || c[1].parse() != Ok(asked) {
            return c[2].to_owned();
        }
        format!("[{}]", c.get(3).map_or("\u{2026}", |h| h.as_str()))
    });
    shown.into_owned()
}

/// Longer than any card that somebody reads. A small package can repeat a large field without end.
const MOST_CARD: usize = 4 * 1024 * 1024;

/// Puts the fields of a note into the text of a card.
fn fill(card: &str, note: &HashMap<&str, &str>, ord: usize, open: bool) -> String {
    let mut out = String::new();
    let mut rest = card;
    // For each open section whether it is shown.
    let mut inside: Vec<bool> = Vec::new();
    while let Some((before, after)) = rest.split_once("{{").filter(|_| out.len() < MOST_CARD) {
        let Some((tag, next)) = after.split_once("}}") else {
            break;
        };
        rest = next;
        let shown = inside.iter().all(|s| *s);
        if shown {
            out.push_str(before);
        }
        let tag = tag.trim();
        let filled = |name: &str| note.get(name.trim()).is_some_and(|t| !t.trim().is_empty());
        match tag.chars().next() {
            Some('#') => inside.push(filled(&tag[1..])),
            Some('^') => inside.push(!filled(&tag[1..])),
            Some('/') => drop(inside.pop()),
            _ if !shown || tag == "FrontSide" => {}
            _ => {
                let mut parts = tag.split(':').rev();
                let text = parts.next().and_then(|n| note.get(n.trim())).unwrap_or(&"");
                if parts.any(|p| p.trim() == "cloze") {
                    out.push_str(&cloze(text, ord + 1, open));
                } else if !tag.starts_with("type:") {
                    out.push_str(text);
                }
            }
        }
    }
    if inside.iter().all(|s| *s) {
        out.push_str(rest);
    }
    out
}

/// The text of a card, and the names of its pictures.
fn plain(html: &str) -> (String, Vec<String>) {
    let dom = Dom::parse(html);
    let (mut text, mut pictures) = (String::new(), Vec::new());
    let skip = |i: usize| {
        let mut at = i;
        while at != 0 {
            if matches!(dom.nodes[at].tag.as_str(), "style" | "script") {
                return true;
            }
            at = dom.nodes[at].parent;
        }
        false
    };
    for i in dom.walk(0) {
        let n = &dom.nodes[i];
        if skip(i) {
            continue;
        }
        if n.is_text() {
            text.push_str(&n.text.replace(['\n', '\r', '\t', '\u{a0}'], " "));
        } else if n.tag == "img" {
            pictures.extend(n.attr("src").map(percent));
        } else if n.tag == "br" || is_block(&n.tag) {
            text.push('\n');
        }
    }
    let text = text
        .replace("\\(", "$")
        .replace("\\)", "$")
        .replace("\\[", "$$")
        .replace("\\]", "$$");
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(line);
        }
    }
    (lines.join("\n").trim().to_owned(), pictures)
}

/// Names in cards can be written like in a link.
fn percent(name: &str) -> String {
    let b = name.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = |k: usize| b.get(i + k).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(1), hex(2)) {
            (b'%', Some(a), Some(c)) => {
                out.push((a * 16 + c) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| name.to_owned())
}

static SOUND: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\[(?:sound:[^\]]*|anki:[^\]]*)\]").ok());

/// Reads a package. `keep` stores a picture and returns the name it has from then on.
pub fn read<R: Read + Seek>(
    file: R,
    mut keep: impl FnMut(&str, &[u8]) -> Option<String>,
) -> Result<Imported, String> {
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "This is not an Anki package")?;
    // The newest one is the real one; the others only say that Anki has to be updated.
    let names = [
        "collection.anki21b",
        "collection.anki21",
        "collection.anki2",
    ];
    let name = names
        .into_iter()
        .find(|n| zip.index_for_name(n).is_some())
        .ok_or("There are no cards in this package")?;
    let data = entry(&mut zip, name, MOST)?;
    let db = Database::open(&data)?;
    let col = db
        .rows("col")?
        .into_iter()
        .next()
        .map_or(Vec::new(), |r| r.1);
    let begun = col.get(1).map_or(0, Value::int);
    let begun = DateTime::<Utc>::from_timestamp(begun, 0).unwrap_or_default();
    let (kinds, decks) = (kinds(&db, &col)?, deck_names(&db, &col)?);

    // In which entry of the zip a picture is.
    let mut media: HashMap<String, String> = HashMap::new();
    if let Ok(list) = entry(&mut zip, "media", PICTURE) {
        if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(&list) {
            media.extend(map.into_iter().map(|(entry, name)| (name, entry)));
        } else {
            for (i, (_, one)) in fields(&list).iter().filter(|f| f.0 == 1).enumerate() {
                if let Some((_, name)) = fields(one).iter().find(|f| f.0 == 1) {
                    media.insert(string(name), i.to_string());
                }
            }
        }
    }

    let notes: HashMap<i64, (i64, String)> = db
        .rows("notes")?
        .into_iter()
        .filter_map(|(id, row)| Some((id, (row.get(2)?.int(), row.get(6)?.text().to_owned()))))
        .collect();
    let mut out = Imported::default();
    let mut sets: BTreeMap<String, FlashcardDeck> = BTreeMap::new();
    let mut stored: HashMap<String, Option<String>> = HashMap::new();
    for (_, row) in db.rows("cards")? {
        let at = |i: usize| row.get(i).map_or(0, Value::int);
        let Some((kind, text)) = notes.get(&at(1)) else {
            continue;
        };
        let Some(kind) = kinds.get(kind) else {
            continue;
        };
        let ord = usize::try_from(at(3)).unwrap_or(0);
        // All gaps of a cloze note share one card.
        let Some((ask, answer)) = kind.cards.get(ord).or(kind.cards.first()) else {
            continue;
        };
        let own = kind.fields.iter().map(String::as_str);
        let note: HashMap<&str, &str> = own.zip(text.split('\u{1f}')).collect();
        let quiet = |html: String| match SOUND.as_ref() {
            Some(s) => (
                s.find_iter(&html).count(),
                s.replace_all(&html, "").into_owned(),
            ),
            None => (0, html),
        };
        let (n, ask) = quiet(fill(ask, &note, ord, false));
        out.sounds += n;
        // What is above the line is the question once more.
        let answer = ["id=answer>", "id=\"answer\">", "id='answer'>"]
            .iter()
            .find_map(|m| answer.split_once(m))
            .map_or(answer.as_str(), |a| a.1);
        let (n, answer) = quiet(fill(answer, &note, ord, true));
        out.sounds += n;
        let ((ask, front), (answer, back)) = (plain(&ask), plain(&answer));

        let mut card = Flashcard::new(ask, answer);
        for (name, after) in front
            .iter()
            .map(|n| (n, false))
            .chain(back.iter().map(|n| (n, true)))
        {
            let known = stored.entry(name.clone()).or_insert_with(|| {
                let bytes = entry(&mut zip, media.get(name)?, PICTURE).ok()?;
                keep(name, &bytes)
            });
            if let Some(known) = known {
                card.image = Some(known.clone());
                card.image_after = after;
                break;
            }
        }
        if card.question_text.is_empty() && card.answer_text.is_empty() && card.image.is_none() {
            continue;
        }
        schedule(&mut card, &row, begun);
        let name = decks.get(&at(2)).map_or("Anki", String::as_str);
        sets.entry(name.to_owned())
            .or_insert_with(|| FlashcardDeck::new(name))
            .cards
            .push(card);
    }
    out.decks = sets.into_values().collect();
    if out.decks.is_empty() {
        return Err("There are no cards in this package".into());
    }
    Ok(out)
}

fn schedule(card: &mut Flashcard, row: &[Value], begun: DateTime<Utc>) {
    let at = |i: usize| row.get(i).map_or(0, Value::int);
    let (queue, due) = (at(7), at(8));
    card.suspended = queue == -1;
    card.repetitions = u32::try_from(at(11)).unwrap_or(0);
    card.lapses = u32::try_from(at(12)).unwrap_or(0);
    // Below zero it is in seconds.
    let days = match at(9) {
        n if n < 0 => -(n as f32) / 86400.0,
        n => n as f32,
    };
    card.interval_days = days.clamp(0.0, 36500.0);
    if at(10) >= 1300 {
        card.ease_factor = at(10) as f32 / 1000.0;
    }
    // 2 is a card that comes back on a day, 1 and 3 one that is being learnt.
    let next = match at(6) {
        2 if (-200_000..200_000).contains(&due) => begun.checked_add_signed(Duration::days(due)),
        1 | 3 if due > 1_000_000_000 => DateTime::from_timestamp(due, 0),
        _ => None,
    };
    if let Some(next) = next {
        card.next_review = next;
        let before = Duration::seconds((f64::from(card.interval_days) * 86400.0) as i64);
        card.last_reviewed_at = next.checked_sub_signed(before);
    }
    if let Ok(memory) = serde_json::from_str::<Json>(row.get(17).map_or("", Value::text))
        && let (Some(s), Some(d)) = (memory["s"].as_f64(), memory["d"].as_f64())
        && s > 0.0
    {
        card.stability = s as f32;
        card.difficulty = (d as f32).clamp(1.0, 10.0);
    }
}

// ------------------------------------------------------------------------------------------------

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace("\r\n", "<br>")
        .replace('\n', "<br>")
}

/// Pictures of a card for its question and its answer, as PNG or as they are.
pub type Pictures = [Option<(String, Vec<u8>)>; 2];

/// Makes a package that Anki 2.1 and later open. `pictures` gives what a card shows.
pub fn make(
    decks: &[&FlashcardDeck],
    now: DateTime<Utc>,
    mut pictures: impl FnMut(&Flashcard) -> Pictures,
) -> Result<Vec<u8>, String> {
    const MODEL: i64 = 1_700_000_000_071;
    // Days are counted from here, so everything that is due comes after it.
    let begun = now - Duration::days(20_000.min(now.timestamp() / 86400 - 1));
    let (secs, millis) = (now.timestamp(), now.timestamp_millis());
    let mut notes = Vec::new();
    let mut cards = Vec::new();
    let mut names = serde_json::Map::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let deck_json = |id: i64, name: &str| {
        json!({"id": id, "name": name, "mod": secs, "usn": -1, "desc": "", "dyn": 0, "conf": 1,
            "collapsed": false, "browserCollapsed": false, "extendNew": 0, "extendRev": 0,
            "newToday": [0, 0], "revToday": [0, 0], "lrnToday": [0, 0], "timeToday": [0, 0]})
    };
    names.insert("1".into(), deck_json(1, "Default"));
    let mut id = millis;
    for (n, deck) in decks.iter().enumerate() {
        let own = millis + n as i64;
        let title = deck.title.trim();
        let title = if title.is_empty() {
            "NoteTypeSys"
        } else {
            title
        };
        names.insert(own.to_string(), deck_json(own, title));
        for card in &deck.cards {
            id += 1;
            let mut sides = [html(&card.question_text), html(&card.answer_text)];
            for (side, picture) in sides.iter_mut().zip(pictures(card)) {
                if let Some((name, bytes)) = picture {
                    if !side.is_empty() {
                        side.push_str("<br>");
                    }
                    side.push_str(&format!("<img src=\"{name}\">"));
                    if files.iter().all(|f| f.0 != name) {
                        files.push((name, bytes));
                    }
                }
            }
            let [front, back] = sides;
            let guid = card.id.simple().to_string();
            notes.push((
                id,
                vec![
                    Value::Null,
                    guid.as_str().into(),
                    MODEL.into(),
                    secs.into(),
                    Value::Int(-1),
                    "".into(),
                    format!("{front}\u{1f}{back}").into(),
                    front.as_str().into(),
                    // Anki counts it anew when it reads the note.
                    0.into(),
                    0.into(),
                    "".into(),
                ],
            ));
            let seen = card.last_reviewed_at.is_some() || card.repetitions > 0;
            let (kind, due) = if seen {
                (2, (card.next_review - begun).num_days().max(0))
            } else {
                (0, cards.len() as i64 + 1)
            };
            let memory = if card.stability > 0.0 {
                let (s, d) = (f64::from(card.stability), f64::from(card.difficulty));
                json!({"s": (s * 1e4).round() / 1e4, "d": (d * 1e3).round() / 1e3, "dr": 0.9})
                    .to_string()
            } else {
                String::new()
            };
            let every = if seen {
                (card.interval_days.round() as i64).clamp(1, 36500)
            } else {
                0
            };
            let ease = if seen {
                (card.ease_factor * 1000.0).round() as i64
            } else {
                0
            };
            cards.push((
                id,
                vec![
                    Value::Null,
                    id.into(),
                    own.into(),
                    0.into(),
                    secs.into(),
                    Value::Int(-1),
                    kind.into(),
                    Value::Int(if card.suspended { -1 } else { kind }),
                    due.into(),
                    every.into(),
                    ease.into(),
                    i64::from(card.repetitions.max(u32::from(seen))).into(),
                    i64::from(card.lapses).into(),
                    0.into(),
                    0.into(),
                    0.into(),
                    0.into(),
                    memory.into(),
                ],
            ));
        }
    }
    let field = |ord: i64, name: &str| json!({"name": name, "ord": ord, "sticky": false, "rtl": false, "font": "Arial", "size": 20, "media": []});
    let models = json!({MODEL.to_string(): {
        "id": MODEL, "name": "NoteTypeSys", "type": 0, "mod": secs, "usn": -1, "sortf": 0, "did": 1,
        "tmpls": [{"name": "Card 1", "ord": 0, "qfmt": "{{Front}}", "did": null, "bqfmt": "", "bafmt": "",
            "afmt": "{{FrontSide}}\n\n<hr id=answer>\n\n{{Back}}"}],
        "flds": [field(0, "Front"), field(1, "Back")],
        "css": ".card { font-family: arial; font-size: 20px; text-align: center; color: black; background-color: white; }",
        "latexPre": "\\documentclass[12pt]{article}\n\\begin{document}\n", "latexPost": "\\end{document}",
        "req": [[0, "any", [0]]], "tags": [], "vers": []
    }});
    let conf = json!({"nextPos": cards.len() + 1, "estTimes": true, "activeDecks": [1], "sortType": "noteFld",
        "timeLim": 0, "sortBackwards": false, "addToCur": true, "curDeck": 1, "newSpread": 0,
        "dueCounts": true, "curModel": MODEL, "collapseTime": 1200});
    let options = json!({"1": {"id": 1, "name": "Default", "mod": 0, "usn": 0, "maxTaken": 60, "autoplay": true,
        "timer": 0, "replayq": true, "dyn": false,
        "new": {"delays": [1, 10], "ints": [1, 4, 7], "initialFactor": 2500, "order": 1, "perDay": 20, "bury": false, "separate": true},
        "rev": {"perDay": 200, "ease4": 1.3, "fuzz": 0.05, "minSpace": 1, "ivlFct": 1, "maxIvl": 36500, "bury": false, "hardFactor": 1.2},
        "lapse": {"delays": [10], "mult": 0, "minInt": 1, "leechFails": 8, "leechAction": 0}}});
    let col = vec![
        Value::Null,
        begun.timestamp().into(),
        millis.into(),
        millis.into(),
        11.into(),
        0.into(),
        0.into(),
        0.into(),
        conf.to_string().into(),
        models.to_string().into(),
        Json::Object(names).to_string().into(),
        options.to_string().into(),
        "{}".into(),
    ];
    let table = |name, sql, rows| Table { name, sql, rows };
    let file = write(&[
        table(
            "col",
            "CREATE TABLE col (id integer primary key, crt integer not null, mod integer not null, scm integer not null, ver integer not null, dty integer not null, usn integer not null, ls integer not null, conf text not null, models text not null, decks text not null, dconf text not null, tags text not null)",
            vec![(1, col)],
        ),
        table(
            "notes",
            "CREATE TABLE notes (id integer primary key, guid text not null, mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null)",
            notes,
        ),
        table(
            "cards",
            "CREATE TABLE cards (id integer primary key, nid integer not null, did integer not null, ord integer not null, mod integer not null, usn integer not null, type integer not null, queue integer not null, due integer not null, ivl integer not null, factor integer not null, reps integer not null, lapses integer not null, left integer not null, odue integer not null, odid integer not null, flags integer not null, data text not null)",
            cards,
        ),
        table(
            "revlog",
            "CREATE TABLE revlog (id integer primary key, cid integer not null, usn integer not null, ease integer not null, ivl integer not null, lastIvl integer not null, factor integer not null, time integer not null, type integer not null)",
            Vec::new(),
        ),
        table(
            "graves",
            "CREATE TABLE graves (usn integer not null, oid integer not null, type integer not null)",
            Vec::new(),
        ),
    ])?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let wrong = |e: &dyn std::fmt::Display| format!("The package could not be made: {e}");
    let mut put = |name: &str, bytes: &[u8]| {
        zip.start_file(name, options).map_err(|e| wrong(&e))?;
        zip.write_all(bytes).map_err(|e| wrong(&e))
    };
    put("collection.anki2", &file)?;
    let list: BTreeMap<String, &str> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (i.to_string(), f.0.as_str()))
        .collect();
    put("media", json!(list).to_string().as_bytes())?;
    for (i, (_, bytes)) in files.iter().enumerate() {
        put(&i.to_string(), bytes)?;
    }
    zip.finish()
        .map(std::io::Cursor::into_inner)
        .map_err(|e| wrong(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Made by Anki 26.11 itself: in its old format and in the new one.
    const REAL: [&[u8]; 2] = [
        include_bytes!("../../tests/data/anki/old.apkg"),
        include_bytes!("../../tests/data/anki/new.apkg"),
    ];

    #[test]
    fn absurd_numbers_and_sizes_do_no_harm() {
        let mut row = vec![Value::Int(i64::MIN); 18];
        for kind in [1, 2, 3] {
            row[6] = Value::Int(kind);
            for due in [i64::MIN, i64::MAX, 0] {
                row[8] = Value::Int(due);
                schedule(&mut Flashcard::new("", ""), &row, Utc::now());
            }
        }
        let long = "x".repeat(1 << 20);
        let note = HashMap::from([("A", long.as_str())]);
        assert!(fill(&"{{A}}".repeat(1000), &note, 0, false).len() < 2 * MOST_CARD);
    }

    #[test]
    fn packages_from_anki_are_read_in_both_formats() {
        for file in REAL {
            let mut kept = Vec::new();
            let got = read(Cursor::new(file), |name, bytes| {
                kept.push((name.to_owned(), bytes.len()));
                Some("stored.png".into())
            })
            .unwrap();
            assert_eq!(kept, [("cell.png".to_owned(), 70)]);
            assert_eq!(got.decks.len(), 1);
            let deck = &got.decks[0];
            assert_eq!(deck.title, "Biology: Cells");
            let find = |q: &str| {
                let c = deck.cards.iter().find(|c| c.question_text == q);
                c.unwrap_or_else(|| panic!("{q}"))
            };
            let first = find("What is a cell?");
            assert_eq!(
                first.answer_text,
                "The smallest unit of life & more\nsecond line"
            );
            assert!(first.last_reviewed_at.is_some() && first.interval_days >= 1.0);
            assert!(first.next_review > first.last_reviewed_at.unwrap());
            let picture = find("Picture");
            assert_eq!(picture.image.as_deref(), Some("stored.png"));
            assert!(!picture.image_after);
            assert_eq!(find("mitochondrion").answer_text, "makes ATP");
            assert_eq!(find("makes ATP").answer_text, "mitochondrion");
            let gap = find("DNA is in the [place] and mitochondria");
            assert_eq!(
                gap.answer_text,
                "DNA is in the nucleus and mitochondria\nExtra"
            );
            find("DNA is in the nucleus and [\u{2026}]");
            assert_eq!(find("Huge").answer_text.len(), 30_000);
        }
    }

    #[test]
    fn a_package_keeps_cards_pictures_and_schedule() {
        let now = Utc::now();
        let mut deck = FlashcardDeck::new("Heat & <work>");
        deck.cards
            .push(Flashcard::new("What is 1 < 2?\nline", "yes & no"));
        let mut old = Flashcard::new("old", "card");
        (old.stability, old.difficulty, old.interval_days) = (12.5, 6.5, 12.0);
        (old.repetitions, old.lapses, old.suspended) = (7, 2, true);
        old.next_review = now + Duration::days(5);
        old.last_reviewed_at = Some(now - Duration::days(7));
        deck.cards.push(old);
        let bytes = make(&[&deck], now, |c| {
            let pic = (c.question_text == "old").then(|| ("a b.png".to_owned(), vec![1, 2, 3]));
            [None, pic]
        })
        .unwrap();
        if let Some(dir) = std::env::var_os("NOTESYS_LOOK") {
            std::fs::write(std::path::Path::new(&dir).join("made.apkg"), &bytes).unwrap();
        }
        let back = read(Cursor::new(&bytes), |n, b| {
            assert_eq!((n, b), ("a b.png", &[1u8, 2, 3][..]));
            Some("x.png".into())
        })
        .unwrap();
        let got = &back.decks[0];
        assert_eq!(got.title, "Heat & <work>");
        assert_eq!(got.cards[0].question_text, "What is 1 < 2?\nline");
        assert_eq!(got.cards[0].answer_text, "yes & no");
        assert!(got.cards[0].last_reviewed_at.is_none());
        let old = &got.cards[1];
        assert_eq!((old.repetitions, old.lapses, old.suspended), (7, 2, true));
        assert!((old.stability - 12.5).abs() < 1e-3 && (old.difficulty - 6.5).abs() < 1e-3);
        assert!(
            (old.next_review - now - Duration::days(5))
                .num_hours()
                .abs()
                <= 24
        );
        assert!(old.image_after && old.image.is_some());
    }

    #[test]
    fn a_damaged_package_is_an_error() {
        let file = REAL[1];
        for i in (0..file.len()).step_by(file.len() / 120) {
            let mut bad = file.to_vec();
            bad[i] ^= 0x55;
            let _ = read(Cursor::new(bad), |_, _| None);
        }
        assert!(read(Cursor::new(b"PK nothing"), |_, _| None).is_err());
        let tpl = "{{#A}}a {{A}}{{/A}}{{^B}}none{{/B}} {{hint:A}}{{type:A}}{{broken";
        let note = HashMap::from([("A", "1"), ("B", "")]);
        assert_eq!(fill(tpl, &note, 0, false), "a 1none 1{{broken");
    }
}
