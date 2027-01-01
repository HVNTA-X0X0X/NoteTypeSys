//! Outlook's `.msg`: who wrote to whom, when, the text and the names of what was attached.

use super::*;

type Msg<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;

const TIME: u32 = 0x0040;
const LONG: u32 = 0x0003;
/// The head of the property list of a message.
const HEAD: usize = 32;

fn stream(msg: &mut Msg, path: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let s = msg.open_stream(path).ok()?;
    s.take(MAX_PART).read_to_end(&mut out).ok()?;
    Some(out)
}

fn encoding(page: u32) -> Option<&'static encoding_rs::Encoding> {
    let label = match page {
        65001 => "utf-8".to_owned(),
        874 | 1250..=1258 => format!("windows-{page}"),
        932 => "shift_jis".to_owned(),
        936 | 51936 => "gbk".to_owned(),
        54936 => "gb18030".to_owned(),
        949 | 51949 => "euc-kr".to_owned(),
        950 => "big5".to_owned(),
        51932 => "euc-jp".to_owned(),
        50220..=50222 => "iso-2022-jp".to_owned(),
        20866 => "koi8-r".to_owned(),
        21866 => "koi8-u".to_owned(),
        28591..=28605 => format!("iso-8859-{}", page - 28590),
        _ => return None,
    };
    encoding_rs::Encoding::for_label(label.as_bytes())
}

/// Seconds since 1970 of a Windows time, as a date in UTC.
fn date(ticks: u64) -> Option<String> {
    let seconds = (ticks / 10_000_000) as i64 - 11_644_473_600;
    let t = chrono::DateTime::from_timestamp(seconds, 0)?;
    Some(t.format("%Y-%m-%d %H:%M UTC").to_string())
}

pub(super) fn read(bytes: &[u8]) -> Result<Converted, String> {
    let mut msg = Msg::open(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let list = stream(&mut msg, "/__properties_version1.0").ok_or("This is not a message")?;
    let fixed: HashMap<u32, u64> = list
        .get(HEAD..)
        .unwrap_or_default()
        .as_chunks::<16>()
        .0
        .iter()
        .map(|e| {
            let tag = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let value = [e[8], e[9], e[10], e[11], e[12], e[13], e[14], e[15]];
            (tag, u64::from_le_bytes(value))
        })
        .collect();
    let page = |id: u32| {
        let v = fixed.get(&(id << 16 | LONG))?;
        encoding(*v as u32)
    };
    let (for_text, for_body) = (page(0x3FFD), page(0x3FDE));
    let mut get = |dir: &str, id: &str, enc: Option<&'static encoding_rs::Encoding>| {
        if let Some(b) = stream(&mut msg, &format!("{dir}/__substg1.0_{id}001F")) {
            return encoding_rs::UTF_16LE.decode(&b).0.replace('\0', "");
        }
        let b = stream(&mut msg, &format!("{dir}/__substg1.0_{id}001E")).unwrap_or_default();
        let s = match enc {
            Some(e) => e.decode(&b).0,
            None => text(&b),
        };
        s.replace('\0', "")
    };
    let head = for_text.or(for_body);
    let (name, address) = (get("", "0C1A", head), get("", "0C1F", head));
    let from = match (name.trim(), address.trim()) {
        (n, a) if n.is_empty() || n == a => a.to_owned(),
        // Inside a company the address is a long path that says nothing.
        (n, a) if !a.contains('@') => n.to_owned(),
        (n, a) => format!("{n} <{a}>"),
    };
    let title = get("", "0037", head);
    let when = [0x0039, 0x0E06]
        .iter()
        .find_map(|id| date(*fixed.get(&(id << 16 | TIME))?));
    let fields = [
        ("From", from),
        ("To", get("", "0E04", head)),
        ("Cc", get("", "0E03", head)),
        ("Date", when.unwrap_or_default()),
        ("Subject", title.clone()),
    ];
    let mut body = get("", "1000", for_body.or(for_text));
    let mut attached = Vec::new();
    for i in 0..500 {
        let dir = format!("/__attach_version1.0_#{i:08X}");
        let long = get(&dir, "3707", head);
        let name = if long.trim().is_empty() {
            get(&dir, "3704", head)
        } else {
            long
        };
        if name.trim().is_empty() {
            break;
        }
        attached.push(one_line(&name));
    }
    if body.trim().is_empty()
        && let Some(html) = stream(&mut msg, "/__substg1.0_10130102")
    {
        let html = match for_body {
            Some(e) => e.decode(&html).0.into_owned(),
            None => super::super::web_clipper::decode_page(&html, None),
        };
        body = super::page(&html).markdown;
    }
    let mut out = "# Email Message\n\n".to_owned();
    for (name, value) in fields {
        let value = one_line(&value);
        if !value.is_empty() {
            out.push_str(&format!("**{name}:** {value}\n"));
        }
    }
    if !attached.is_empty() {
        out.push_str(&format!("**Attached:** {}\n", attached.join(", ")));
    }
    out.push_str("\n## Content\n\n");
    out.push_str(&body);
    Ok(Converted {
        title,
        markdown: out,
    })
}
