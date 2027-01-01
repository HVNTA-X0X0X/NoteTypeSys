//! Any common file as Markdown: Word, PowerPoint, Excel, PDF, EPUB, Outlook mail, web pages, feeds,
//! Jupyter notebooks, tables and ZIPs of them. What MarkItDown does in Python, done here on this
//! computer without starting another program.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rayon::prelude::*;
use roxmltree::Node;

use crate::model::import_safety::{FAR_LARGER, parse_xml};

mod mail;
mod slides;
#[cfg(test)]
mod tests;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Converted {
    pub title: String,
    pub markdown: String,
}

/// Endings that [`convert`] reads.
pub const TYPES: &[&str] = &[
    "docx", "pptx", "xlsx", "xlsm", "xls", "pdf", "epub", "msg", "ipynb", "html", "htm", "xhtml",
    "rss", "atom", "xml", "csv", "tsv", "json", "txt", "md", "markdown", "zip",
];

/// The largest part that is read out of an archive, and how much of a ZIP is read altogether.
const MAX_PART: u64 = 64 << 20;
const MAX_ZIP: u64 = 512 << 20;
const MAX_ZIP_FILES: u64 = 5000;
/// Cells that only fill up short rows.
const MAX_EMPTY_CELLS: usize = 200_000;
const TOO_LARGE: &str = "The ZIP is too large";
/// ZIPs inside ZIPs.
const MAX_DEPTH: usize = 2;

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// What a ZIP and all the ZIPs in it may still have.
struct Left {
    /// Bytes read, bytes of Markdown made of them, and files.
    read: AtomicU64,
    made: AtomicU64,
    files: AtomicU64,
    /// Too many bytes, which is an error, or too many files, of which the first ones are read.
    over: AtomicBool,
    more: AtomicBool,
}

impl Left {
    fn new() -> Self {
        Self {
            read: MAX_ZIP.into(),
            made: MAX_ZIP.into(),
            files: MAX_ZIP_FILES.into(),
            over: false.into(),
            more: false.into(),
        }
    }
}

/// Takes `n` away, or sets `gone` if there is not so much left.
#[allow(deprecated)] // AtomicU64::try_update is newer than MSRV 1.95
fn take(left: &AtomicU64, n: usize, gone: &AtomicBool) -> Option<()> {
    let less = |left: u64| left.checked_sub(n as u64);
    let taken = left.fetch_update(Ordering::Relaxed, Ordering::Relaxed, less);
    if taken.is_err() {
        gone.store(true, Ordering::Relaxed);
    }
    taken.ok().map(|_| ())
}

pub fn accepts(name: &str) -> bool {
    TYPES.contains(&ending(name).as_str())
}

/// `name` tells the kind of file and the title, if the file itself has none.
pub fn convert(name: &str, bytes: &[u8]) -> Result<Converted, String> {
    convert_at(name, bytes, 0, &Left::new())
}

fn ending(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

fn stem(name: &str) -> &str {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

fn convert_at(name: &str, bytes: &[u8], depth: usize, left: &Left) -> Result<Converted, String> {
    let mut out = match ending(name).as_str() {
        "docx" => word(bytes)?,
        "pptx" => slides::read(bytes)?,
        "xlsx" | "xlsm" | "xls" => workbook(bytes)?,
        "pdf" => pdf(bytes)?,
        "epub" => book(bytes)?,
        "msg" => mail::read(bytes)?,
        "ipynb" => notebook(&text(bytes))?,
        "html" | "htm" | "xhtml" => page(&super::web_clipper::decode_page(bytes, None)),
        "rss" | "atom" | "xml" => feed(&text(bytes)),
        "csv" => plain(table_of(&text(bytes), None)?),
        "tsv" => plain(table_of(&text(bytes), Some(b'\t'))?),
        "json" => plain(fenced("json", &text(bytes))),
        "txt" | "md" | "markdown" => plain(text(bytes).into_owned()),
        "zip" if depth < MAX_DEPTH => archive(bytes, depth, left)?,
        _ => return Err("This kind of file cannot be turned into Markdown".into()),
    };
    out.markdown = tidy(&out.markdown);
    out.title = one_line(&out.title);
    if out.title.is_empty() {
        out.title = stem(name).to_owned();
    }
    Ok(out)
}

fn plain(markdown: String) -> Converted {
    Converted {
        title: String::new(),
        markdown,
    }
}

/// Text in the encoding it most likely has.
fn text(bytes: &[u8]) -> Cow<'_, str> {
    if let Some((e, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return e.decode(bytes).0;
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.into();
    }
    let mut guess = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    guess.feed(bytes, true);
    guess
        .guess(None, chardetng::Utf8Detection::Deny)
        .decode(bytes)
        .0
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// No spaces at line ends and no more than one empty line, except in code.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let (mut empty, mut code) = (0, false);
    for line in s.lines() {
        code ^= line.trim_start().starts_with("```");
        let line = if code { line } else { line.trim_end() };
        empty = if line.is_empty() { empty + 1 } else { 0 };
        if empty < 2 || code {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim_matches('\n').to_owned()
}

/// A code block whose fence is longer than any in the text.
fn fenced(language: &str, code: &str) -> String {
    let mut longest = 0;
    for run in code.split(|c| c != '`') {
        longest = longest.max(run.len());
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{}\n{fence}", code.trim_end())
}

fn cell(s: &str) -> String {
    one_line(s).replace('|', "\\|")
}

/// A table whose first row is its head. Short rows are filled up with empty cells, unless nearly the
/// whole table would be such cells; it reads the same without them.
pub(super) fn table<S: AsRef<str>>(rows: &[Vec<S>]) -> String {
    let across = rows.iter().map(Vec::len).max().unwrap_or(0);
    if across == 0 {
        return String::new();
    }
    let real: usize = rows.iter().map(Vec::len).sum();
    let all = rows.len().saturating_mul(across);
    let fill = all <= MAX_EMPTY_CELLS.max(real.saturating_mul(16));
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        for c in 0..if fill || i == 0 { across } else { row.len() } {
            out.push_str("| ");
            out.push_str(&row.get(c).map(|v| cell(v.as_ref())).unwrap_or_default());
            out.push(' ');
        }
        out.push_str("|\n");
        if i == 0 {
            out.push_str(&"| --- ".repeat(across));
            out.push_str("|\n");
        }
    }
    out
}

fn table_of(text: &str, separator: Option<u8>) -> Result<String, String> {
    let head = text.lines().next().unwrap_or_default();
    let separator = separator.unwrap_or_else(|| {
        let most = |b: &u8| head.bytes().filter(|x| x == b).count();
        *b"|\t,;".iter().max_by_key(|b| most(b)).unwrap_or(&b',')
    });
    let rows = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(separator)
        .from_reader(text.as_bytes())
        .records()
        .map(|r| r.map(|r| r.iter().map(str::to_owned).collect()))
        .collect::<Result<Vec<Vec<String>>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(table(&rows))
}

fn word(bytes: &[u8]) -> Result<Converted, String> {
    let (text, attrs, _) = super::docx::from_docx(bytes)?;
    Ok(plain(spaced(&super::docx::to_markdown(&text, &attrs))))
}

/// Word's paragraphs are lines; Markdown's have an empty line between them.
fn spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + s.len() / 16);
    let mut code = false;
    let mut before = "";
    let together = |a: &str, b: &str| {
        let list = |l: &str| {
            let l = l.trim_start();
            let digits = l.trim_start_matches(|c: char| c.is_ascii_digit());
            l.starts_with("- ") || digits.len() < l.len() && digits.starts_with(". ")
        };
        a.starts_with('|') && b.starts_with('|') || list(a) && list(b)
    };
    for line in s.lines() {
        if !code && !before.is_empty() && !line.is_empty() && !together(before, line) {
            out.push('\n');
        }
        code ^= line.starts_with("```");
        out.push_str(line);
        out.push('\n');
        before = line;
    }
    out
}

fn workbook(bytes: &[u8]) -> Result<Converted, String> {
    let sheets = super::workbook::sheets(bytes)?;
    let one = |(name, rows): (String, Vec<Vec<String>>)| {
        format!("## {}\n\n{}\n", one_line(&name), table(&rows))
    };
    Ok(plain(sheets.into_iter().map(one).collect()))
}

fn pdf(bytes: &[u8]) -> Result<Converted, String> {
    let text = super::pdf_to_word::to_markdown(bytes.to_vec(), table)?;
    if text.trim().is_empty() {
        return Err(
            "The PDF has only pictures of text. Open it and recognise its text first".into(),
        );
    }
    Ok(plain(text))
}

fn page(html: &str) -> Converted {
    let (title, markdown) = super::web_clipper::whole(html);
    Converted { title, markdown }
}

fn part(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let f = zip.by_name(name).ok()?;
    f.take(MAX_PART).read_to_end(&mut out).ok()?;
    Some(out)
}

fn book(bytes: &[u8]) -> Result<Converted, String> {
    let (title, author, chapters) = super::epub_reader::chapters(bytes)?;
    let mut out = format!("**Title:** {title}\n");
    if !author.is_empty() {
        out.push_str(&format!("**Authors:** {author}\n"));
    }
    let texts: Vec<String> = chapters.par_iter().map(|c| page(c).markdown).collect();
    for t in texts {
        out.push('\n');
        out.push_str(&t);
        out.push('\n');
    }
    Ok(Converted {
        title,
        markdown: out,
    })
}

fn notebook(json: &str) -> Result<Converted, String> {
    let all: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let source = |c: &serde_json::Value| match &c["source"] {
        serde_json::Value::Array(lines) => lines.iter().filter_map(|l| l.as_str()).collect(),
        one => one.as_str().unwrap_or_default().to_owned(),
    };
    let language = all["metadata"]["language_info"]["name"]
        .as_str()
        .or(all["metadata"]["kernelspec"]["language"].as_str())
        .unwrap_or("python");
    let cells = all["cells"].as_array().ok_or("There are no cells")?;
    let mut title = String::new();
    let mut out = String::new();
    for c in cells {
        let text = source(c);
        let kind = c["cell_type"].as_str().unwrap_or_default();
        if title.is_empty() && kind == "markdown" {
            let head = text.lines().find_map(|l| l.strip_prefix("# "));
            title = head.unwrap_or_default().to_owned();
        }
        out.push_str(&match kind {
            "markdown" => text,
            "code" => fenced(language, &text),
            _ => fenced("", &text),
        });
        out.push_str("\n\n");
    }
    Ok(Converted {
        title,
        markdown: out,
    })
}

/// The first child of that name, whatever its namespace.
fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

/// RSS or Atom. Any other XML stays as it is.
fn feed(xml: &str) -> Converted {
    let as_is = || plain(fenced("xml", xml));
    let Ok(doc) = parse_xml(xml.trim_start()) else {
        return as_is();
    };
    let root = doc.root_element();
    let (top, entry) = match root.tag_name().name() {
        "rss" => (child(root, "channel").unwrap_or(root), "item"),
        "RDF" => (root, "item"),
        "feed" => (root, "entry"),
        _ => return as_is(),
    };
    let all_text = |n: Node| {
        let parts = n.descendants().filter(|d| d.is_text());
        parts.filter_map(|d| d.text()).collect::<String>()
    };
    let of = |n: Node, names: &[&str]| {
        let found = names.iter().filter_map(|name| child(n, name));
        let mut texts = found.map(all_text).filter(|t| !t.trim().is_empty());
        texts.next().unwrap_or_default()
    };
    let head = child(top, "channel").unwrap_or(top);
    let title = one_line(&of(head, &["title"]));
    let mut out = format!(
        "# {title}\n\n{}\n",
        page(&of(head, &["description", "subtitle"])).markdown
    );
    let entries: Vec<_> = top
        .children()
        .filter(|n| n.tag_name().name() == entry)
        .map(|n| {
            let address = child(n, "link").map(|l| match l.attribute("href") {
                Some(h) => h.to_owned(),
                None => all_text(l).trim().to_owned(),
            });
            (
                one_line(&of(n, &["title"])),
                one_line(&of(n, &["pubDate", "published", "updated", "date"])),
                address.unwrap_or_default(),
                of(n, &["encoded", "content", "description", "summary"]),
            )
        })
        .collect();
    let texts: Vec<String> = entries
        .par_iter()
        .map(|(title, date, address, html)| {
            let mut s = format!("\n## {title}\n\n");
            if !date.is_empty() {
                s.push_str(&format!("Published on: {date}\n"));
            }
            if address.starts_with("http") {
                s.push_str(&format!("<{address}>\n"));
            }
            s.push('\n');
            s.push_str(&page(html).markdown);
            s.push('\n');
            s
        })
        .collect();
    out.extend(texts);
    Converted {
        title,
        markdown: out,
    }
}

/// Every file of a ZIP that can be read, each under its name.
fn archive(bytes: &[u8], depth: usize, left: &Left) -> Result<Converted, String> {
    let mut zip = Zip::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = crate::model::zip_names::all(&zip)
        .filter(|n| accepts(n) && !n.starts_with("__MACOSX/"))
        .take(MAX_ZIP_FILES as usize + 1)
        .collect();
    names.sort();
    let mut files = Vec::new();
    for name in names {
        if let Some(b) = part(&mut zip, &name) {
            if take(&left.files, 1, &left.more).is_none() {
                break;
            }
            take(&left.read, b.len(), &left.over).ok_or(TOO_LARGE)?;
            files.push((name, b));
        }
    }
    let texts: Vec<Option<String>> = files
        .par_iter()
        .map(|(name, b)| {
            let c = convert_at(name, b, depth + 1, left).ok()?;
            // What an inner ZIP made is counted already.
            if ending(name) != "zip" {
                take(&left.made, c.markdown.len(), &left.over)?;
            }
            Some(format!("## File: {name}\n\n{}\n\n", c.markdown))
        })
        .collect();
    if left.over.load(Ordering::Relaxed) {
        return Err(TOO_LARGE.into());
    }
    let mut out: String = texts.into_iter().flatten().collect();
    if out.is_empty() {
        return Err("The ZIP has no file that can be read".into());
    }
    if depth == 0 && left.more.load(Ordering::Relaxed) {
        out.push_str(&format!(
            "Only the first {MAX_ZIP_FILES} files of the ZIP are here.\n"
        ));
    }
    Ok(plain(out))
}
