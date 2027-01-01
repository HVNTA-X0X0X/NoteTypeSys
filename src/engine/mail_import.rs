//! Mails (`.eml`) and Evernote exports (`.enex`) as text with their files.

use chrono::{DateTime, NaiveDateTime, Utc};

use super::web_clipper::{decode_page, whole};

/// One mail or note, as Markdown.
#[derive(Debug, Default)]
pub struct Brought {
    pub title: String,
    pub markdown: String,
    /// Name and content.
    pub files: Vec<(String, Vec<u8>)>,
    pub created: Option<DateTime<Utc>>,
    pub tags: Vec<String>,
    pub properties: Vec<(String, String)>,
}

/// Where a file belongs in the text: this and its number, then a closing `)`.
pub const FILE: &str = "notesys-file:";

/// Mails break their lines anywhere and leave out what they like, so nothing here is an error.
fn from_base64(text: &[u8]) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

fn from_quoted(text: &[u8], header: bool) -> Vec<u8> {
    let hex = |c: Option<&u8>| c.and_then(|c| (*c as char).to_digit(16));
    let (mut out, mut i) = (Vec::with_capacity(text.len()), 0);
    while i < text.len() {
        match text[i] {
            b'=' => {
                if let (Some(a), Some(b)) = (hex(text.get(i + 1)), hex(text.get(i + 2))) {
                    out.push((a * 16 + b) as u8);
                    i += 2;
                } else if text.get(i + 1) == Some(&b'\r') && text.get(i + 2) == Some(&b'\n') {
                    i += 2;
                } else if text.get(i + 1) == Some(&b'\n') {
                    i += 1;
                } else {
                    out.push(b'=');
                }
            }
            b'_' if header => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn letters(bytes: &[u8], charset: &str) -> String {
    match encoding_rs::Encoding::for_label(charset.trim().as_bytes()) {
        Some(e) => e.decode(bytes).0.into_owned(),
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// `=?utf-8?B?...?=` in a header as letters.
fn words(raw: &str) -> String {
    let (mut out, mut rest, mut after_word) = (String::new(), raw, false);
    while let Some((before, coded)) = rest.split_once("=?") {
        let mut parts = coded.splitn(4, '?');
        let (Some(set), Some(how), Some(text), Some(end)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            break;
        };
        let Some(end) = end.strip_prefix('=') else {
            break;
        };
        // The space between two coded words is not part of the text.
        if !(after_word && before.trim().is_empty()) {
            out.push_str(before);
        }
        let bytes = if how.eq_ignore_ascii_case("b") {
            from_base64(text.as_bytes())
        } else {
            from_quoted(text.as_bytes(), true)
        };
        out.push_str(&letters(&bytes, set));
        (rest, after_word) = (end, true);
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Part<'a> {
    headers: Vec<(String, String)>,
    body: &'a [u8],
}

fn part(raw: &[u8]) -> Part<'_> {
    let end = |mark: &[u8]| {
        let at = raw.windows(mark.len()).position(|w| w == mark)?;
        Some((at, at + mark.len()))
    };
    let (head, body) = match (end(b"\r\n\r\n"), end(b"\n\n")) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) | (None, Some(a)) => a,
        // Only a body, when it begins with an empty line.
        _ if raw.first().is_some_and(|c| b"\r\n".contains(c)) => (0, 0),
        _ => (raw.len(), raw.len()),
    };
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in String::from_utf8_lossy(&raw[..head]).lines() {
        if line.starts_with([' ', '\t']) {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
        }
    }
    Part {
        headers,
        body: &raw[body..],
    }
}

impl Part<'_> {
    fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|h| h.0 == name);
        found.map_or("", |h| &h.1)
    }

    /// `boundary` in `multipart/mixed; boundary="x"`.
    fn detail(&self, header: &str, key: &str) -> Option<String> {
        self.header(header).split(';').skip(1).find_map(|p| {
            let (k, v) = p.split_once('=')?;
            let k = k.trim().trim_end_matches('*');
            let v = v.trim().trim_matches('"');
            // RFC 2231: the name in UTF-8 with percent signs.
            let v = v.rsplit_once("''").map_or(v.to_owned(), |(_, v)| {
                let quoted = v.replace('%', "=");
                String::from_utf8_lossy(&from_quoted(quoted.as_bytes(), false)).into_owned()
            });
            k.eq_ignore_ascii_case(key).then_some(v)
        })
    }

    fn content(&self) -> Vec<u8> {
        match self
            .header("content-transfer-encoding")
            .to_lowercase()
            .trim()
        {
            "base64" => from_base64(self.body),
            "quoted-printable" => from_quoted(self.body, false),
            _ => self.body.to_vec(),
        }
    }
}

#[derive(Default)]
struct Found {
    plain: String,
    html: String,
    /// Content id, name, bytes.
    files: Vec<(String, String, Vec<u8>)>,
}

fn gather(raw: &[u8], depth: usize, found: &mut Found) {
    let p = part(raw);
    let kind = p.header("content-type").to_lowercase();
    if let Some(edge) = p
        .detail("content-type", "boundary")
        .filter(|_| kind.starts_with("multipart/"))
    {
        if depth > 12 {
            return;
        }
        let edge = format!("--{edge}");
        let mut start = None;
        let mut at = 0;
        for line in p.body.split_inclusive(|c| *c == b'\n') {
            let text = line.trim_ascii_end();
            if text.starts_with(edge.as_bytes()) && matches!(&text[edge.len()..], b"" | b"--") {
                if let Some(s) = start {
                    gather(&p.body[s..at], depth + 1, found);
                }
                start = Some(at + line.len());
            }
            at += line.len();
        }
        return;
    }
    let name = p
        .detail("content-disposition", "filename")
        .or_else(|| p.detail("content-type", "name"))
        .map(|n| words(&n));
    let apart = p
        .header("content-disposition")
        .to_lowercase()
        .starts_with("attachment");
    let set = p.detail("content-type", "charset").unwrap_or_default();
    if !apart && name.is_none() && (kind.is_empty() || kind.starts_with("text/plain")) {
        found.plain.push_str(&letters(&p.content(), &set));
    } else if !apart && name.is_none() && kind.starts_with("text/html") {
        let bytes = p.content();
        let html = if set.is_empty() {
            decode_page(&bytes, None)
        } else {
            letters(&bytes, &set)
        };
        found.html.push_str(&html);
    } else {
        let id = p.header("content-id").trim_matches(['<', '>']).to_owned();
        let ending = kind
            .split([';', '/'])
            .nth(1)
            .unwrap_or("bin")
            .trim()
            .to_owned();
        let name = name.unwrap_or_else(|| format!("file.{ending}"));
        found.files.push((id, bare(&name), p.content()));
    }
}

/// The name alone: a mail may not say where its files go.
fn bare(name: &str) -> String {
    let name = name.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    match name.trim_matches([' ', '.']) {
        "" => "file".into(),
        n => n.into(),
    }
}

fn is_picture(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp"].contains(&end.as_str())
}

fn list_files(markdown: &mut String, files: &[(String, Vec<u8>)], from: impl Fn(usize) -> bool) {
    for (i, (name, _)) in files.iter().enumerate().filter(|(i, _)| from(*i)) {
        let mark = if is_picture(name) { "!" } else { "" };
        let name = name.replace(['[', ']', '\n'], " ");
        markdown.push_str(&format!("\n\n{mark}[{name}]({FILE}{i})"));
    }
}

/// Reads a mail.
pub fn mail(raw: &[u8]) -> Brought {
    let head = part(raw);
    let mut found = Found::default();
    gather(raw, 0, &mut found);
    let mut markdown = if found.html.is_empty() {
        // A signature is set off by this line.
        let text = found.plain.replace("\r\n", "\n");
        text.split("\n-- \n").next().unwrap_or_default().to_owned()
    } else {
        // Pictures in the text are named by the id of their part.
        let mut html = found.html;
        for (i, (id, ..)) in found.files.iter().enumerate().filter(|f| !f.1.0.is_empty()) {
            html = html.replace(&format!("cid:{id}"), &format!("https://{FILE}{i}"));
        }
        whole(&html).1.replace(&format!("https://{FILE}"), FILE)
    };
    let files: Vec<_> = found.files.into_iter().map(|f| (f.1, f.2)).collect();
    let text = markdown.clone();
    list_files(&mut markdown, &files, |i| {
        !text.contains(&format!("{FILE}{i})"))
    });
    let title = words(head.header("subject"));
    let date = DateTime::parse_from_rfc2822(head.header("date").trim()).ok();
    let mut properties = Vec::new();
    for (key, name) in [("from", "From"), ("to", "To")] {
        let v = words(head.header(key));
        if !v.is_empty() {
            properties.push((name.to_owned(), v));
        }
    }
    if let Some(d) = date {
        properties.push(("Date".into(), d.format("%Y-%m-%d %H:%M").to_string()));
    }
    Brought {
        title: if title.is_empty() {
            "Mail".into()
        } else {
            title
        },
        markdown,
        files,
        created: date.map(|d| d.with_timezone(&Utc)),
        tags: vec!["mail".into()],
        properties,
    }
}

/// Reads an export of Evernote.
pub fn evernote(text: &str) -> Result<Vec<Brought>, String> {
    // The document type is named by an address, which is not needed.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 20_000_000,
    };
    let doc = crate::model::import_safety::parse_xml_with(text, options)
        .map_err(|e| format!("This Evernote file is damaged: {e}"))?;
    let time = |t: &str| NaiveDateTime::parse_from_str(t.trim(), "%Y%m%dT%H%M%SZ").ok();
    let mut out = Vec::new();
    for note in doc.descendants().filter(|n| n.has_tag_name("note")) {
        let child = |name: &str| {
            let found = note.children().find(|c| c.has_tag_name(name));
            found.and_then(|c| c.text()).unwrap_or_default()
        };
        let mut files = Vec::new();
        let mut html = child("content").to_owned();
        for r in note.children().filter(|c| c.has_tag_name("resource")) {
            let inner = |name: &str| {
                let found = r.descendants().find(|c| c.has_tag_name(name));
                found.and_then(|c| c.text()).unwrap_or_default()
            };
            let bytes = from_base64(inner("data").as_bytes());
            let mime = inner("mime");
            let ending = mime
                .rsplit('/')
                .next()
                .unwrap_or("bin")
                .replace("jpeg", "jpg");
            let name = match inner("file-name") {
                "" => format!("file.{ending}"),
                n => n.to_owned(),
            };
            let i = files.len();
            // In the text a file is named by the MD5 of its content.
            let hash = md5(&bytes);
            if let Some(at) = html.find(&hash)
                && let Some(from) = html[..at].rfind("<en-media")
                && let Some(to) = html[at..].find('>')
            {
                let tag = if is_picture(&name) {
                    format!("<img src=\"https://{FILE}{i}\" alt=\"\">")
                } else {
                    let name = super::site::escape(&name);
                    format!("<a href=\"https://{FILE}{i}\">{name}</a>")
                };
                html.replace_range(from..at + to + 1, &tag);
            }
            files.push((bare(&name), bytes));
        }
        html = html
            .replace("<en-todo checked=\"true\"/>", "[x] ")
            .replace("<en-todo checked=\"false\"/>", "[ ] ")
            .replace("<en-todo/>", "[ ] ");
        let mut markdown = whole(&html).1.replace(&format!("https://{FILE}"), FILE);
        for (from, to) in [("\\[ \\] ", "- [ ] "), ("\\[x\\] ", "- [x] ")] {
            markdown = markdown.replace(from, to);
        }
        let markdown: Vec<String> = markdown
            .lines()
            .map(
                |l| match l.strip_prefix("[ ] ").or(l.strip_prefix("[x] ")) {
                    Some(_) => format!("- {l}"),
                    None => l.to_owned(),
                },
            )
            .collect();
        let mut markdown = markdown.join("\n");
        let shown = markdown.clone();
        list_files(&mut markdown, &files, |i| {
            !shown.contains(&format!("{FILE}{i})"))
        });
        let title = child("title").trim();
        out.push(Brought {
            title: if title.is_empty() {
                "Untitled".into()
            } else {
                title.to_owned()
            },
            markdown,
            files,
            created: time(child("created")).map(|t| t.and_utc()),
            tags: note
                .children()
                .filter(|c| c.has_tag_name("tag"))
                .filter_map(|c| Some(super::organize::tag_name(c.text()?)))
                .collect(),
            properties: Vec::new(),
        });
    }
    if out.is_empty() {
        return Err("There are no notes in this file".into());
    }
    Ok(out)
}

/// Only to find files by the name Evernote gives them; nothing is protected by it.
fn md5(data: &[u8]) -> String {
    const S: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    let k: Vec<u32> = (1..=64)
        .map(|i| (f64::from(i).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut whole = data.to_vec();
    whole.push(0x80);
    while whole.len() % 64 != 56 {
        whole.push(0);
    }
    whole.extend_from_slice(&(data.len() as u64 * 8).to_le_bytes());
    for chunk in whole.as_chunks::<64>().0 {
        let m: Vec<u32> = chunk
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let turned = a
                .wrapping_add(f)
                .wrapping_add(k[i])
                .wrapping_add(m[g])
                .rotate_left(S[i / 16 * 4 + i % 4]);
            (a, d, c, b) = (d, c, b, b.wrapping_add(turned));
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d]) {
            *h = h.wrapping_add(v);
        }
    }
    h.iter()
        .flat_map(|v| v.to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail_keeps_its_text_pictures_and_files() {
        assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5(&[b'a'; 200]).len(), 32);
        assert_eq!(md5(b"message digest"), "f96b697d7cb7938d525a2f31aaf161d0");
        let raw = "From: =?utf-8?Q?J=C3=BCrg?= <j@school.example>\r\nTo: me@home.example\r\n\
Subject: =?utf-8?B?SGF1c2F1Zmdh?=\r\n =?utf-8?B?YmVuIPCfk5o=?=\r\n\
Date: Mon, 02 Mar 2026 09:30:00 +0100\r\nContent-Type: multipart/mixed; boundary=\"X y\"\r\n\r\n\
preamble\r\n--X y\r\nContent-Type: multipart/related; boundary=in\r\n\r\n\
--in\r\nContent-Type: text/html; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
<p>Gr=FC=DFe and <b>bold</b> te=\r\nxt</p><img src=3D\"cid:p1\"><script>x()</script>\r\n\
--in\r\nContent-Type: image/png; name=a.png\r\nContent-ID: <p1>\r\nContent-Transfer-Encoding: base64\r\n\r\n\
AQID\r\nBA==\r\n--in--\r\n--X y\r\nContent-Type: application/pdf\r\n\
Content-Disposition: attachment; filename*=UTF-8''Bl%C3%A4tter.pdf\r\n\r\nPDFDATA\r\n--X y--\r\n";
        let m = mail(raw.as_bytes());
        assert_eq!(m.title, "Hausaufgaben \u{1f4da}");
        assert!(
            m.markdown.contains("Gr\u{fc}\u{df}e and **bold** text"),
            "{}",
            m.markdown
        );
        assert!(m.markdown.contains("(notesys-file:0)") && !m.markdown.contains("x()"));
        assert!(m.markdown.contains("[Bl\u{e4}tter.pdf](notesys-file:1)"));
        assert_eq!(m.files[0], ("a.png".into(), vec![1, 2, 3, 4]));
        assert!(m.files[1].1.starts_with(b"PDFDATA"));
        assert_eq!(m.properties[0].1, "J\u{fc}rg <j@school.example>");
        assert_eq!(m.created.unwrap().to_rfc3339(), "2026-03-02T08:30:00+00:00");
        // Anything else is only text, never a crash.
        for i in 0..raw.len() {
            if raw.is_char_boundary(i) {
                mail(&raw.as_bytes()[..i]);
                mail(&raw.as_bytes()[i..]);
            }
        }
    }

    #[test]
    fn an_evernote_export_is_read() {
        let hash = md5(&[1, 2, 3, 4]);
        let text = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE en-export SYSTEM \"http://xml.evernote.com/pub/evernote-export3.dtd\">\
<en-export><note><title>Trip</title><created>20260102T030405Z</created><tag>my trip</tag>\
<content><![CDATA[<?xml version=\"1.0\"?><en-note><div>Hello <b>you</b></div>\
<div><en-todo checked=\"true\"/>pack</div><en-media hash=\"{hash}\" type=\"image/png\"/></en-note>]]></content>\
<resource><data encoding=\"base64\">AQID\nBA==</data><mime>image/png</mime></resource></note></en-export>"
        );
        let n = evernote(&text).unwrap().remove(0);
        assert_eq!(
            (n.title.as_str(), &n.tags[..]),
            ("Trip", &["my-trip".to_owned()][..])
        );
        assert!(n.markdown.contains("Hello **you**"), "{}", n.markdown);
        assert!(n.markdown.contains("- [x] pack"), "{}", n.markdown);
        assert!(n.markdown.contains("(notesys-file:0)"));
        assert_eq!(n.files[0].1, [1, 2, 3, 4]);
        assert!(n.created.is_some() && evernote("<a/>").is_err());
    }

    #[test]
    fn a_damaged_mail_or_export_does_no_harm() {
        // Parts inside parts inside parts, each with a boundary of its own.
        let mut deep = String::new();
        for i in 0..3000 {
            deep += &format!("Content-Type: multipart/mixed; boundary=b{i}\r\n\r\n--b{i}\r\n");
        }
        mail(deep.as_bytes());
        mail("Content-Type: multipart/mixed; boundary=\"\"\r\n\r\n--\r\n--\r\n".as_bytes());
        let good = b"From: a <a@b.c>\r\nSubject: =?utf-8?Q?=C3=A4?= =?iso-8859-1?B?5A==?=\r\n\
Date: Fri, 2 Jan 2026 03:04:05 +0100\r\nContent-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\n\
Content-Type: text/html; charset=windows-1252\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
<p>caf=E9</p>\r\n--x\r\nContent-Type: image/png; name=\"../a.png\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nAQIDBA==\r\n--x--\r\n";
        for (name, _) in &mail(good).files {
            assert!(!name.contains(['/', '\\']), "{name}");
        }
        let note = "<en-export><note><title>T</title><content><![CDATA[<en-note><div>a<en-media hash=\"0\"/>\
</div></en-note>]]></content><resource><data encoding=\"base64\">AQID</data></resource></note></en-export>";
        for i in 0..good.len() {
            for v in [0, 0xff, b'=', b'\n', b'"'] {
                let mut bad = good.to_vec();
                bad[i] = v;
                mail(&bad);
            }
            mail(&good[..i]);
        }
        for i in 0..note.len() {
            for v in ["<", ">", "&", "\u{e4}", ""] {
                let _ = evernote(&format!("{}{v}{}", &note[..i], &note[i + 1..]));
            }
        }
    }
}
