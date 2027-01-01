//! Calendars that are kept on a server (CalDAV): iCloud, Nextcloud, Fastmail and others.
//!
//! Changes go both ways. What the server knows and this app does not, such as guests, stays as it
//! was written. If an event was changed on both sides, the one of the server stays in its place
//! and the own one is kept beside it.

use std::collections::BTreeMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::http::{HttpClient, HttpRequest, HttpResponse, resolve_location, split_url};
use super::{CloudError, Result};
use crate::engine::calendar::{export_ics, parse_day, parse_ics};
use crate::engine::knowledge_standalone::{KnowledgeEvent, KnowledgeSpace};

/// One file of the server: a single event, or a series with its changed occurrences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub etag: String,
    pub raw: String,
    /// The own event for each one in the file; none for one that is cancelled.
    pub events: Vec<Option<Uuid>>,
    /// What the events were when they were last the same on both sides.
    pub prints: Vec<u64>,
}

/// Where a calendar is kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub url: String,
    pub user: String,
    /// By its address.
    pub items: BTreeMap<String, Item>,
    pub error: Option<String>,
}

pub struct Login {
    pub user: String,
    pub password: zeroize::Zeroizing<String>,
}

/// The name under which the password of a calendar is kept in the vault.
pub fn secret_name(url: &str, user: &str) -> String {
    let host = split_url(url).map_or(String::new(), |u| u.1);
    format!("caldav/{host}/{user}")
}

fn call(http: &dyn HttpClient, login: &Login, req: HttpRequest) -> Result<HttpResponse> {
    let (https, host, ..) = split_url(&req.url)?;
    if !https && !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(CloudError::Data(
            "The address has to begin with https://".into(),
        ));
    }
    let plain = zeroize::Zeroizing::new(format!("{}:{}", login.user, *login.password));
    let basic = crate::engine::base64::encode(plain.as_bytes());
    http.send(&req.header("Authorization", format!("Basic {basic}")))
}

fn xml(method: &str, url: &str, depth: &str, body: &str) -> HttpRequest {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><{}",
        body.trim_start_matches('<')
    );
    HttpRequest::new(method, url)
        .header("Depth", depth)
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body.into_bytes())
}

const NAMES: &str = "xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"";

/// The parts of a multi-status answer: an address, and its properties by name.
fn answers<T>(
    resp: &HttpResponse,
    mut read: impl FnMut(&str, roxmltree::Node<'_, '_>) -> Option<T>,
) -> Result<Vec<T>> {
    let text = resp.text();
    let doc = crate::model::import_safety::parse_xml(&text)
        .map_err(|_| CloudError::Data("The server did not answer as a calendar does".into()))?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name(("DAV:", "response")))
        .filter_map(|r| {
            let href = r.children().find(|c| c.has_tag_name(("DAV:", "href")))?;
            read(href.text()?.trim(), r)
        })
        .collect())
}

fn text_of(n: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    let found = n.descendants().find(|c| c.tag_name().name() == name)?;
    found.text().map(|t| t.trim().to_owned())
}

/// The name and password only go to the site that was typed in, or to a part of it.
fn same_site(a: &str, b: &str) -> bool {
    let end = |u: &str| {
        let host = split_url(u).map_or(String::new(), |u| u.1.to_lowercase());
        let parts: Vec<_> = host.split('.').collect();
        parts[parts.len().saturating_sub(2)..].join(".")
    };
    let host = |u: &str| split_url(u).map(|u| (u.1, u.2)).ok();
    // iCloud answers from a computer of its own: p12-caldav.icloud.com.
    host(a) == host(b)
        || a.starts_with("https://") && b.starts_with("https://") && {
            let known = [
                "icloud.com",
                "fastmail.com",
                "yahoo.com",
                "zoho.com",
                "gmx.net",
                "web.de",
            ];
            end(a) == end(b) && known.contains(&end(a).as_str())
        }
}

/// The calendars of an account, as name and address.
pub fn calendars(http: &dyn HttpClient, login: &Login, url: &str) -> Result<Vec<(String, String)>> {
    let mut at = url.trim().trim_end_matches('/').to_owned();
    if !at.contains("://") {
        at = format!("https://{at}");
    }
    at.push('/');
    let ask = |url: &str, what: &str| {
        let body = format!("<d:propfind {NAMES}><d:prop><{what}/></d:prop></d:propfind>");
        call(http, login, xml("PROPFIND", url, "0", &body))
    };
    let within = |r: &HttpResponse, name: &str| -> Option<String> {
        let text = r.text();
        let doc = crate::model::import_safety::parse_xml(&text).ok()?;
        let n = doc.descendants().find(|n| n.tag_name().name() == name)?;
        text_of(n, "href")
    };
    let follow = |base: &str, href: &str| -> Result<String> {
        let next = resolve_location(base, href)?;
        if same_site(base, &next) {
            Ok(next)
        } else {
            Err(CloudError::Data("The server points to another site".into()))
        }
    };
    // The address itself, or else the place where servers say where their calendars are.
    let mut first = ask(&at, "d:current-user-principal")?;
    let mut base = at.clone();
    if first.status != 401 && within(&first, "current-user-principal").is_none() {
        let known = resolve_location(&at, "/.well-known/caldav")?;
        let r = ask(&known, "d:current-user-principal")?;
        if r.ok() {
            (first, base) = (r, known);
        }
    }
    let first = first.checked()?;
    let mut home = base.clone();
    if let Some(person) = within(&first, "current-user-principal") {
        let person = follow(&base, &person)?;
        let r = ask(&person, "c:calendar-home-set")?.checked()?;
        home = match within(&r, "calendar-home-set") {
            Some(h) => follow(&person, &h)?,
            None => person,
        };
    }
    let body = format!(
        "<d:propfind {NAMES}><d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/></d:prop></d:propfind>"
    );
    let r = call(http, login, xml("PROPFIND", &home, "1", &body))?.checked()?;
    let found = answers(&r, |href, n| {
        let kind = n
            .descendants()
            .find(|c| c.has_tag_name(("DAV:", "resourcetype")))?;
        kind.children()
            .find(|c| c.tag_name().name() == "calendar")?;
        let mut parts = n
            .descendants()
            .filter(|c| c.tag_name().name() == "comp")
            .peekable();
        // A list of reminders is no calendar.
        if parts.peek().is_some() && !parts.any(|c| c.attribute("name") == Some("VEVENT")) {
            return None;
        }
        let url = follow(&home, href).ok()?;
        let name = text_of(n, "displayname").filter(|n| !n.is_empty());
        let last = || {
            href.trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("Calendar")
                .to_owned()
        };
        Some((name.unwrap_or_else(last), url))
    })?;
    if found.is_empty() {
        return Err(CloudError::Data("No calendar was found there".into()));
    }
    Ok(found)
}

// ---- files --------------------------------------------------------------------------------------

fn unfolded(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "")
}

/// The lines of each event in a file.
fn blocks(raw: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut inside = false;
    for line in unfolded(raw).lines() {
        let line = line.trim_end();
        if line == "BEGIN:VEVENT" {
            inside = true;
            out.push(Vec::new());
        }
        if inside && let Some(b) = out.last_mut() {
            b.push(line.to_owned());
        }
        if line == "END:VEVENT" {
            inside = false;
        }
    }
    out
}

fn name_of(line: &str) -> &str {
    line.split([';', ':']).next().unwrap_or(line)
}

/// The events of a file, each in its place.
fn read(raw: &str, calendar: Uuid) -> Vec<Option<KnowledgeEvent>> {
    let blocks = blocks(raw);
    let mut out: Vec<Option<KnowledgeEvent>> = blocks
        .iter()
        .map(|b| parse_ics(&b.join("\n"), calendar).pop())
        .collect();
    // A changed occurrence is an event of its own, and the series leaves its day out.
    let days: Vec<String> = blocks
        .iter()
        .flatten()
        .filter(|l| name_of(l) == "RECURRENCE-ID")
        .filter_map(|l| {
            let d = l.rsplit(':').next()?.get(..8)?;
            let day = format!("{}-{}-{}", d.get(..4)?, d.get(4..6)?, d.get(6..8)?);
            parse_day(&day).map(|_| day)
        })
        .collect();
    for (b, ev) in blocks.iter().zip(&mut out) {
        if let Some(ev) = ev
            && !b.iter().any(|l| name_of(l) == "RECURRENCE-ID")
        {
            for d in &days {
                if !ev.skip_dates.contains(d) {
                    ev.skip_dates.push(d.clone());
                }
            }
        }
    }
    out
}

/// A number for all of an event that the server is told.
pub fn print(ev: &KnowledgeEvent) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut ev = ev.clone();
    ev.id = Uuid::nil();
    ev.category_id = Uuid::nil();
    ev.linked_note_id = None;
    let mut h = rustc_hash::FxHasher::default();
    serde_json::to_string(&ev).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// The file with the own events in it. Lines this app does not know stay.
fn patched(raw: &str, was: &[Option<KnowledgeEvent>], now: &[Option<KnowledgeEvent>]) -> String {
    const OWN: [&str; 6] = [
        "SUMMARY",
        "LOCATION",
        "DESCRIPTION",
        "URL",
        "RRULE",
        "EXDATE",
    ];
    const TIMES: [&str; 3] = ["DTSTART", "DTEND", "DURATION"];
    let text = unfolded(raw);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let moved: Vec<String> = blocks(raw)
        .iter()
        .flatten()
        .filter(|l| name_of(l) == "RECURRENCE-ID")
        .filter_map(|l| l.rsplit(':').next()?.get(..8).map(str::to_owned))
        .collect();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim_end() != "BEGIN:VEVENT" {
            out.push(line.trim_end().to_owned());
            continue;
        }
        let mut block = vec![line.trim_end().to_owned()];
        for l in lines.by_ref() {
            block.push(l.trim_end().to_owned());
            if l.trim_end() == "END:VEVENT" {
                break;
            }
        }
        let (was, now) = (was.get(i).and_then(Option::as_ref), now.get(i));
        i += 1;
        match (was, now) {
            // It was cancelled there, and stays so.
            (None, _) => {
                out.extend(block);
                continue;
            }
            (_, Some(None) | None) => continue,
            (Some(a), Some(Some(b))) if print(a) == print(b) => {
                out.extend(block);
                continue;
            }
            _ => {}
        }
        let (Some(was), Some(Some(now))) = (was, now) else {
            continue;
        };
        let fresh = blocks(&export_ics(std::slice::from_ref(now), Utc::now()))
            .pop()
            .unwrap_or_default();
        let time = |e: &KnowledgeEvent| {
            (
                e.date.clone(),
                e.all_day,
                e.start_min,
                e.end_min,
                e.extra_days,
            )
        };
        let same_time = time(was) == time(now);
        let repeats = |e: &KnowledgeEvent| {
            (
                e.recurrence,
                e.repeat_every,
                e.repeat_days,
                e.repeat_nth,
                e.repeat_until.clone(),
                e.repeat_count,
            )
        };
        let same_rule = same_time && repeats(was) == repeats(now);
        let same_skips = same_time && was.skip_dates == now.skip_dates;
        let same_alarm = was.alert_min == now.alert_min;
        let keep = |name: &str| match name {
            n if TIMES.contains(&n) => same_time,
            "RRULE" => same_rule,
            "EXDATE" => same_skips,
            n => !OWN.contains(&n) && n != "DTSTAMP" && n != "LAST-MODIFIED" && n != "SEQUENCE",
        };
        // The time zone in which the times were written.
        let zone = block
            .iter()
            .find(|l| name_of(l) == "DTSTART")
            .and_then(|l| {
                l.split(':')
                    .next()?
                    .split(';')
                    .find(|p| p.starts_with("TZID="))
            })
            .map(str::to_owned);
        let utc = block
            .iter()
            .any(|l| name_of(l) == "DTSTART" && l.ends_with('Z'));
        let mut alarm = false;
        let count = block
            .iter()
            .find_map(|l| l.strip_prefix("SEQUENCE:")?.trim().parse::<u32>().ok())
            .unwrap_or(0);
        for l in &block[..block.len() - 1] {
            alarm |= l == "BEGIN:VALARM";
            if if alarm { same_alarm } else { keep(name_of(l)) } {
                out.push(l.clone());
            }
            alarm &= l != "END:VALARM";
        }
        out.push(format!("SEQUENCE:{}", count.saturating_add(1)));
        for l in &fresh[1..fresh.len().max(2) - 1] {
            alarm |= l == "BEGIN:VALARM";
            let name = name_of(l);
            let wanted = if alarm {
                !same_alarm
            } else {
                !matches!(name, "UID" | "SEQUENCE" | "RECURRENCE-ID") && !keep(name)
                    || name == "DTSTAMP"
            };
            if wanted {
                let days = matches!(name, "EXDATE")
                    && l.rsplit(':')
                        .next()
                        .is_some_and(|d| moved.iter().any(|m| d.starts_with(m)));
                if !days {
                    out.push(in_zone(l, zone.as_deref(), utc));
                }
            }
            alarm &= l != "END:VALARM";
        }
        out.push("END:VEVENT".into());
    }
    let mut text = String::new();
    for l in &out {
        fold(&mut text, l);
    }
    text
}

/// Lines are at most 75 bytes long.
fn fold(out: &mut String, line: &str) {
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 73 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out.push_str("\r\n");
}

/// Writes a time as the file had it before.
fn in_zone(line: &str, zone: Option<&str>, utc: bool) -> String {
    let Some((name, v)) = line.split_once(':') else {
        return line.to_owned();
    };
    if !matches!(name, "DTSTART" | "DTEND" | "EXDATE") || v.ends_with('Z') {
        return line.to_owned();
    }
    if let Some(z) = zone {
        return format!("{name};{z}:{v}");
    }
    if utc
        && let Ok(t) = chrono::NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S")
        && let Some(t) = t.and_local_timezone(chrono::Local).earliest()
    {
        return format!("{name}:{}", t.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ"));
    }
    line.to_owned()
}

// ---- keeping both sides the same ----------------------------------------------------------------

/// What came out for one file.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// The server's events take the place of the own ones.
    Took {
        href: String,
        etag: String,
        raw: String,
        kept: Vec<KnowledgeEvent>,
    },
    /// It is gone on the server.
    Gone { href: String },
    /// The own change is there now. The events stood in this order.
    Sent { href: String, item: Item },
    /// It was deleted on both sides.
    Dropped { href: String },
}

fn etags(http: &dyn HttpClient, login: &Login, url: &str) -> Result<BTreeMap<String, String>> {
    let body = format!(
        "<c:calendar-query {NAMES}><d:prop><d:getetag/></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\"/></c:comp-filter></c:filter></c:calendar-query>"
    );
    let r = call(http, login, xml("REPORT", url, "1", &body))?.checked()?;
    let list = answers(&r, |href, n| {
        let tag = text_of(n, "getetag")?;
        (!href.ends_with('/')).then(|| (href.to_owned(), tag))
    })?;
    Ok(list.into_iter().collect())
}

fn fetch(
    http: &dyn HttpClient,
    login: &Login,
    url: &str,
    hrefs: &[&String],
) -> Result<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    for some in hrefs.chunks(40) {
        let list: String = some
            .iter()
            .map(|h| format!("<d:href>{}</d:href>", crate::engine::site::escape(h)))
            .collect();
        let body = format!(
            "<c:calendar-multiget {NAMES}><d:prop><d:getetag/><c:calendar-data/></d:prop>{list}</c:calendar-multiget>"
        );
        let r = call(http, login, xml("REPORT", url, "1", &body))?.checked()?;
        out.extend(answers(&r, |href, n| {
            let raw = text_of(n, "calendar-data").filter(|r| r.contains("BEGIN:VEVENT"))?;
            Some((
                href.to_owned(),
                text_of(n, "getetag").unwrap_or_default(),
                raw,
            ))
        })?);
    }
    Ok(out)
}

fn put(
    http: &dyn HttpClient,
    login: &Login,
    url: &str,
    raw: &str,
    etag: Option<&str>,
) -> Result<Option<String>> {
    let req = HttpRequest::new("PUT", url)
        .header("Content-Type", "text/calendar; charset=utf-8")
        .body(raw.as_bytes().to_vec());
    let req = match etag {
        Some("") => req,
        Some(e) => req.header("If-Match", e),
        None => req.header("If-None-Match", "*"),
    };
    match call(http, login, req)?.checked() {
        Ok(r) => Ok(Some(r.header("ETag").unwrap_or_default().to_owned())),
        // Somebody was faster. The next time brings their change.
        Err(CloudError::Conflict) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Talks to the server. `events` are the own ones of this calendar as they are now.
pub fn sync(
    http: &dyn HttpClient,
    login: &Login,
    account: &Account,
    calendar: Uuid,
    events: &[KnowledgeEvent],
) -> Result<Vec<Step>> {
    let there = etags(http, login, &account.url)?;
    let own = |id: &Option<Uuid>| {
        id.and_then(|id| events.iter().find(|e| e.id == id))
            .cloned()
    };
    let mut steps = Vec::new();
    let changed = |item: &Item| {
        item.events
            .iter()
            .zip(&item.prints)
            .any(|(id, p)| id.is_some() && own(id).is_none_or(|e| print(&e) != *p))
    };
    let new: Vec<&String> = there
        .iter()
        .filter(|(h, tag)| {
            account
                .items
                .get(*h)
                .is_none_or(|i| i.etag != **tag || i.etag.is_empty())
        })
        .map(|(h, _)| h)
        .collect();
    for (href, etag, raw) in fetch(http, login, &account.url, &new)? {
        let old = account.items.get(&href);
        // Own changes to an event that was changed there, too, are kept as events of their own.
        let mut kept = Vec::new();
        if let Some(item) = old.filter(|i| i.raw != raw) {
            for (id, p) in item.events.iter().zip(&item.prints) {
                if let Some(mut e) = own(id).filter(|e| print(e) != *p) {
                    e.id = Uuid::new_v4();
                    e.uid.clear();
                    e.title = format!("{} (my version)", e.title);
                    kept.push(e);
                }
            }
        } else if let Some(item) = old
            && changed(item)
        {
            // Only the tag is new: the own change can still be sent.
            send(
                http,
                login,
                account,
                calendar,
                &href,
                &Item {
                    etag,
                    ..item.clone()
                },
                events,
                &mut steps,
            )?;
            continue;
        }
        steps.push(Step::Took {
            href,
            etag,
            raw,
            kept,
        });
    }
    for (href, item) in &account.items {
        match there.get(href) {
            None => steps.push(Step::Gone { href: href.clone() }),
            Some(tag) if *tag == item.etag && changed(item) => {
                send(
                    http, login, account, calendar, href, item, events, &mut steps,
                )?;
            }
            _ => {}
        }
    }
    let known: std::collections::HashSet<Uuid> = account
        .items
        .values()
        .flat_map(|i| i.events.iter().flatten().copied())
        .collect();
    for e in events.iter().filter(|e| !known.contains(&e.id)) {
        let url = format!("{}/{}.ics", account.url.trim_end_matches('/'), e.id);
        let raw = export_ics(std::slice::from_ref(e), Utc::now());
        if let Some(etag) = put(http, login, &url, &raw, None)? {
            let (_, _, _, href) = split_url(&url)?;
            let item = Item {
                etag,
                raw,
                events: vec![Some(e.id)],
                prints: vec![print(e)],
            };
            steps.push(Step::Sent { href, item });
        }
    }
    Ok(steps)
}

#[allow(clippy::too_many_arguments)]
fn send(
    http: &dyn HttpClient,
    login: &Login,
    account: &Account,
    calendar: Uuid,
    href: &str,
    item: &Item,
    events: &[KnowledgeEvent],
    steps: &mut Vec<Step>,
) -> Result<()> {
    let url = resolve_location(&account.url, href)?;
    if !same_site(&account.url, &url) {
        return Ok(());
    }
    let now: Vec<Option<KnowledgeEvent>> = item
        .events
        .iter()
        .map(|id| {
            id.and_then(|id| events.iter().find(|e| e.id == id))
                .cloned()
        })
        .collect();
    // Without the series, its changed occurrences go, too.
    let series = blocks(&item.raw)
        .iter()
        .position(|b| !b.iter().any(|l| name_of(l) == "RECURRENCE-ID"))
        .unwrap_or(0);
    let gone = |i: usize| item.events.get(i).is_some_and(Option::is_some) && now[i].is_none();
    if gone(series) || now.iter().all(Option::is_none) {
        let req = HttpRequest::new("DELETE", &url);
        let req = if item.etag.is_empty() {
            req
        } else {
            req.header("If-Match", &item.etag)
        };
        let r = call(http, login, req)?;
        match r.status {
            404 | 410 | 200..=299 => steps.push(Step::Dropped {
                href: href.to_owned(),
            }),
            409 | 412 => {}
            _ => {
                r.checked()?;
            }
        }
        return Ok(());
    }
    let was = read(&item.raw, calendar);
    let raw = patched(&item.raw, &was, &now);
    if let Some(etag) = put(http, login, &url, &raw, Some(&item.etag))? {
        let (events, prints) = item
            .events
            .iter()
            .zip(&now)
            .filter(|(id, now)| id.is_none() || now.is_some())
            .map(|(id, now)| (*id, now.as_ref().map_or(0, print)))
            .unzip();
        steps.push(Step::Sent {
            href: href.to_owned(),
            item: Item {
                etag,
                raw,
                events,
                prints,
            },
        });
    }
    Ok(())
}

/// Puts the outcome into the calendar. `sent` are the events that [`sync`] was given: what was
/// changed since then is left alone and goes the next time.
pub fn apply(ks: &mut KnowledgeSpace, calendar: Uuid, sent: &[KnowledgeEvent], steps: Vec<Step>) {
    let touched = |ks: &KnowledgeSpace, item: &Item| {
        item.events.iter().flatten().any(|id| {
            let find = |l: &[KnowledgeEvent]| l.iter().find(|e| e.id == *id).map(print);
            find(&ks.events) != find(sent)
        })
    };
    let Some(mut account) = ks
        .categories
        .iter()
        .find(|c| c.id == calendar)
        .and_then(|c| c.account.clone())
    else {
        return;
    };
    for step in steps {
        let href = match &step {
            Step::Took { href, .. }
            | Step::Gone { href }
            | Step::Sent { href, .. }
            | Step::Dropped { href } => href.clone(),
        };
        let old = account.items.get(&href).cloned().unwrap_or_default();
        match step {
            Step::Sent { item, .. } => {
                account.items.insert(href, item);
                continue;
            }
            Step::Dropped { .. } => {
                account.items.remove(&href);
                continue;
            }
            _ if touched(ks, &old) => continue,
            Step::Gone { .. } => {
                ks.events.retain(|e| !old.events.contains(&Some(e.id)));
                account.items.remove(&href);
            }
            Step::Took {
                etag, raw, kept, ..
            } => {
                let mut item = Item {
                    etag,
                    ..Item::default()
                };
                let mut fresh = read(&raw, calendar);
                for (i, ev) in fresh.iter_mut().enumerate() {
                    if let Some(ev) = ev {
                        // The same event keeps its id, and so the page that belongs to it.
                        if let Some(Some(id)) = old.events.get(i) {
                            ev.id = *id;
                            let was = ks.events.iter().find(|e| e.id == *id);
                            ev.linked_note_id = was.and_then(|e| e.linked_note_id);
                        }
                    }
                    item.events.push(ev.as_ref().map(|e| e.id));
                    item.prints.push(ev.as_ref().map_or(0, print));
                }
                item.raw = raw;
                ks.events.retain(|e| !old.events.contains(&Some(e.id)));
                ks.events.extend(fresh.into_iter().flatten());
                ks.events.extend(kept);
                account.items.insert(href, item);
            }
        }
    }
    account.error = None;
    if let Some(c) = ks.categories.iter_mut().find(|c| c.id == calendar) {
        c.account = Some(account);
        c.refreshed_at = Some(Utc::now());
    }
    ks.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_standalone::CalendarCategory;
    use std::sync::Mutex;

    /// A server with one calendar.
    #[derive(Default)]
    struct Server {
        files: Mutex<BTreeMap<String, (u32, String)>>,
        count: Mutex<u32>,
    }

    impl Server {
        fn set(&self, href: &str, raw: &str) {
            let mut n = self.count.lock().unwrap();
            *n += 1;
            self.files
                .lock()
                .unwrap()
                .insert(href.into(), (*n, raw.into()));
        }
        fn raw(&self, href: &str) -> String {
            self.files.lock().unwrap()[href].1.clone()
        }
    }

    impl HttpClient for Server {
        fn send(&self, req: &HttpRequest) -> Result<HttpResponse> {
            let ok = |status, body: String| {
                Ok(HttpResponse {
                    status,
                    body: body.into_bytes(),
                    headers: Vec::new(),
                })
            };
            let h = |k: &str| req.headers.iter().find(|x| x.0 == k).map(|x| x.1.clone());
            assert_eq!(h("Authorization").unwrap(), "Basic bWU6cHc=");
            let path = split_url(&req.url)?.3;
            let body = String::from_utf8_lossy(&req.body).into_owned();
            let multi = |s: String| {
                format!(
                    "<d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\">{s}</d:multistatus>"
                )
            };
            let one = |href: &str, prop: &str| {
                format!(
                    "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{prop}</d:prop></d:propstat></d:response>"
                )
            };
            let mut files = self.files.lock().unwrap();
            let tag = files.get(&path).map(|f| format!("\"{}\"", f.0));
            match req.method.as_str() {
                "PROPFIND" if path == "/" => ok(404, String::new()),
                "PROPFIND" if path == "/.well-known/caldav" => ok(
                    207,
                    multi(one(
                        "/",
                        "<d:current-user-principal><d:href>/me/</d:href></d:current-user-principal>",
                    )),
                ),
                "PROPFIND" if path == "/me/" => ok(
                    207,
                    multi(one(
                        "/me/",
                        "<c:calendar-home-set><d:href>/cal/</d:href></c:calendar-home-set>",
                    )),
                ),
                "PROPFIND" => ok(
                    207,
                    multi(
                        one("/cal/", "<d:resourcetype><d:collection/></d:resourcetype>")
                            + &one(
                                "/cal/home/",
                                "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>Home</d:displayname><c:supported-calendar-component-set><c:comp name=\"VEVENT\"/></c:supported-calendar-component-set>",
                            )
                            + &one(
                                "/cal/todo/",
                                "<d:resourcetype><c:calendar/></d:resourcetype><c:supported-calendar-component-set><c:comp name=\"VTODO\"/></c:supported-calendar-component-set>",
                            ),
                    ),
                ),
                "REPORT" => {
                    let all = body.contains("calendar-query");
                    let s: String = files
                        .iter()
                        .filter(|(h, _)| all || body.contains(h.as_str()))
                        .map(|(h, (n, raw))| {
                            let data = crate::engine::site::escape(raw);
                            one(h, &format!("<d:getetag>\"{n}\"</d:getetag><c:calendar-data>{data}</c:calendar-data>"))
                        })
                        .collect();
                    ok(207, multi(s))
                }
                "PUT" | "DELETE" if h("If-Match").is_some_and(|m| Some(m) != tag) => {
                    ok(412, String::new())
                }
                "PUT" => {
                    let mut n = self.count.lock().unwrap();
                    *n += 1;
                    files.insert(path, (*n, body));
                    let headers = vec![("ETag".into(), format!("\"{n}\""))];
                    Ok(HttpResponse {
                        status: 201,
                        headers,
                        body: Vec::new(),
                    })
                }
                _ => {
                    files.remove(&path);
                    ok(204, String::new())
                }
            }
        }
    }

    fn login() -> Login {
        Login {
            user: "me".into(),
            password: "pw".to_owned().into(),
        }
    }

    fn round(s: &Server, ks: &mut KnowledgeSpace, id: Uuid) {
        let account = ks
            .categories
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .account
            .clone()
            .unwrap();
        let events: Vec<_> = ks
            .events
            .iter()
            .filter(|e| e.category_id == id)
            .cloned()
            .collect();
        let steps = sync(s, &login(), &account, id, &events).unwrap();
        apply(ks, id, &events, steps);
    }

    const SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Zurich\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:s1\r\nSUMMARY:Choir\r\nDTSTART;TZID=Europe/Zurich:20260105T190000\r\nDTEND;TZID=Europe/Zurich:20260105T200000\r\nRRULE:FREQ=WEEKLY\r\nATTENDEE;CN=Ada:mailto:ada@example.com\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s1\r\nRECURRENCE-ID;TZID=Europe/Zurich:20260112T190000\r\nSUMMARY:Choir late\r\nDTSTART;TZID=Europe/Zurich:20260112T210000\r\nDTEND;TZID=Europe/Zurich:20260112T220000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn changes_go_both_ways_and_nothing_foreign_is_lost() {
        let s = Server::default();
        let found = calendars(&s, &login(), "http://127.0.0.1").unwrap();
        assert_eq!(
            found,
            [("Home".to_owned(), "http://127.0.0.1/cal/home/".to_owned())]
        );
        s.set("/cal/home/a.ics", SERIES);
        let mut ks = KnowledgeSpace::empty();
        let cat = CalendarCategory {
            account: Some(Account {
                url: found[0].1.clone(),
                user: "me".into(),
                ..Account::default()
            }),
            ..CalendarCategory::default()
        };
        let id = cat.id;
        ks.categories.push(cat);
        round(&s, &mut ks, id);
        assert_eq!(ks.events.len(), 2);
        let choir = ks.events.iter().position(|e| e.title == "Choir").unwrap();
        assert_eq!(ks.events[choir].skip_dates, ["2026-01-12"]);

        // An own change: the guest, the zone and the moved occurrence stay.
        ks.events[choir].title = "Big choir".into();
        ks.events[choir].start_min = 18 * 60;
        ks.events.push(KnowledgeEvent {
            title: "Dentist".into(),
            category_id: id,
            ..KnowledgeEvent::default()
        });
        round(&s, &mut ks, id);
        let raw = s.raw("/cal/home/a.ics");
        assert!(
            raw.contains("SUMMARY:Big choir") && raw.contains("ATTENDEE;CN=Ada"),
            "{raw}"
        );
        assert!(
            raw.contains("DTSTART;TZID=Europe/Zurich:20260105T180000"),
            "{raw}"
        );
        assert!(
            raw.contains("Choir late") && !raw.contains("EXDATE") && raw.contains("SEQUENCE:1"),
            "{raw}"
        );
        assert_eq!(s.files.lock().unwrap().len(), 2);
        let before = s.files.lock().unwrap().clone();
        round(&s, &mut ks, id);
        assert_eq!(
            *s.files.lock().unwrap(),
            before,
            "nothing changed, so nothing is sent"
        );
        assert_eq!(ks.events.len(), 3);

        // Changed on both sides: both are there afterwards.
        s.set("/cal/home/a.ics", &raw.replace("Big choir", "Their choir"));
        let choir = ks
            .events
            .iter()
            .position(|e| e.title == "Big choir")
            .unwrap();
        ks.events[choir].title = "My choir".into();
        round(&s, &mut ks, id);
        let mut titles: Vec<_> = ks.events.iter().map(|e| e.title.clone()).collect();
        titles.sort();
        assert_eq!(
            titles,
            [
                "Choir late",
                "Dentist",
                "My choir (my version)",
                "Their choir"
            ]
        );

        // Deleted here, and deleted there.
        ks.events.retain(|e| e.title != "Dentist");
        s.files.lock().unwrap().remove("/cal/home/a.ics");
        round(&s, &mut ks, id);
        round(&s, &mut ks, id);
        let titles: Vec<_> = ks.events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["My choir (my version)"]);
        assert_eq!(s.files.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_change_made_while_the_server_answers_is_not_lost() {
        let s = Server::default();
        s.set("/cal/home/a.ics", SERIES);
        let url = "http://127.0.0.1/cal/home/".to_owned();
        let cat = CalendarCategory {
            account: Some(Account {
                url,
                ..Account::default()
            }),
            ..CalendarCategory::default()
        };
        let id = cat.id;
        let mut ks = KnowledgeSpace::empty();
        ks.categories.push(cat);
        round(&s, &mut ks, id);
        s.set("/cal/home/a.ics", &SERIES.replace("Choir\r", "Theirs\r"));
        let account = ks
            .categories
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .account
            .clone()
            .unwrap();
        let sent = ks.events.clone();
        let steps = sync(&s, &login(), &account, id, &sent).unwrap();
        ks.events[0].title = "Typed meanwhile".into();
        apply(&mut ks, id, &sent, steps);
        assert!(ks.events.iter().any(|e| e.title == "Typed meanwhile"));
        round(&s, &mut ks, id);
        assert!(
            ks.events
                .iter()
                .any(|e| e.title == "Typed meanwhile (my version)")
        );
        assert!(ks.events.iter().any(|e| e.title == "Theirs"));
    }

    #[test]
    fn the_password_stays_with_its_site() {
        assert!(same_site(
            "https://caldav.icloud.com/",
            "https://p12-caldav.icloud.com/x"
        ));
        assert!(!same_site(
            "https://dav.example.co.uk/",
            "https://evil.co.uk/"
        ));
        assert!(!same_site(
            "https://caldav.icloud.com/",
            "http://caldav.icloud.com/"
        ));
        let s = Server::default();
        assert!(calendars(&s, &login(), "http://example.com").is_err());
    }
}
