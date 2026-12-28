//! Knowledge as a website: plain files that any web space can serve, without scripts from elsewhere.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use uuid::Uuid;

use super::knowledge_inline::{LinkTarget, parse};
use super::knowledge_standalone::{KnowledgeNote, NotionBlock, NotionBlockKind as Kind};

const STYLE: &str = include_str!("../../assets/site/site.css");
const SCRIPT: &str = include_str!("../../assets/site/site.js");

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A name for an address: small letters, digits and hyphens.
fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    let cut: String = out.chars().take(80).collect();
    if cut.is_empty() { "page".into() } else { cut }
}

/// Only addresses that a link may lead to.
fn safe(url: &str) -> bool {
    let low = url.trim().to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|s| low.starts_with(s))
}

pub struct Site<'a> {
    pages: Vec<&'a KnowledgeNote>,
    files: HashMap<Uuid, String>,
    titles: HashMap<String, Uuid>,
}

pub struct Made {
    pub pages: usize,
    pub pictures: usize,
    /// The page to open.
    pub start: std::path::PathBuf,
}

impl<'a> Site<'a> {
    pub fn new(notes: impl Iterator<Item = &'a KnowledgeNote>) -> Self {
        let pages: Vec<_> = notes.filter(|n| !n.trashed).collect();
        let (mut files, mut titles) = (HashMap::new(), HashMap::new());
        let mut taken = std::collections::HashSet::from(["index".to_owned(), "tags".to_owned()]);
        for n in &pages {
            let base = slug(&n.title);
            let mut name = base.clone();
            let mut i = 2;
            while !taken.insert(name.clone()) {
                name = format!("{base}-{i}");
                i += 1;
            }
            files.insert(n.id, format!("{name}.html"));
            titles.entry(n.title.to_lowercase()).or_insert(n.id);
        }
        Self {
            pages,
            files,
            titles,
        }
    }

    fn target(&self, title: &str) -> Option<String> {
        let (page, part) = title.split_once('#').unwrap_or((title, ""));
        let id = self.titles.get(&page.trim().to_lowercase())?;
        let part = part.trim_start_matches('^');
        let part = if part.is_empty() {
            String::new()
        } else {
            format!("#{}", slug(part))
        };
        Some(format!("{}{part}", self.files.get(id)?))
    }

    fn inline(&self, text: &str) -> String {
        let mut out = String::new();
        for s in parse(text) {
            let mut one = escape(&s.text).replace('\n', "<br>");
            let st = &s.style;
            for (on, tag) in [
                (st.code || st.math, "code"),
                (st.bold, "strong"),
                (st.italic, "em"),
                (st.strike, "s"),
                (st.mark, "mark"),
            ] {
                if on {
                    one = format!("<{tag}>{one}</{tag}>");
                }
            }
            match &st.link {
                Some(LinkTarget::Page(p)) => match self.target(p) {
                    Some(to) => one = format!("<a href=\"{}\">{one}</a>", escape(&to)),
                    // The page is not part of the site.
                    None => one = format!("<span class=\"away\">{one}</span>"),
                },
                Some(LinkTarget::Tag(t)) => {
                    one = format!("<a class=\"tag\" href=\"tags.html#{}\">{one}</a>", slug(t));
                }
                Some(LinkTarget::Url(u)) if safe(u) => {
                    one = format!("<a href=\"{}\" rel=\"noopener\">{one}</a>", escape(u));
                }
                _ => {}
            }
            out.push_str(&one);
        }
        out
    }

    fn blocks(&self, blocks: &[NotionBlock], depth: u8, pictures: &mut Vec<String>) -> String {
        let mut out = String::new();
        // The list that is open, and its element.
        let mut list: Option<&str> = None;
        for b in blocks {
            let wanted = match b.kind {
                Kind::BulletList | Kind::Todo => Some("ul"),
                Kind::NumberedList => Some("ol"),
                _ => None,
            };
            if list != wanted {
                if let Some(l) = list {
                    let _ = write!(out, "</{l}>");
                }
                if let Some(l) = wanted {
                    let _ = write!(out, "<{l}>");
                }
                list = wanted;
            }
            let text = self.inline(&b.text);
            let inset = if b.indent > 0 {
                format!(" style=\"margin-left:{}em\"", 1.6 * f32::from(b.indent))
            } else {
                String::new()
            };
            let anchor = || {
                slug(
                    &parse(&b.text)
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<String>(),
                )
            };
            let _ = match b.kind {
                Kind::Heading1 => write!(out, "<h2 id=\"{}\">{text}</h2>", anchor()),
                Kind::Heading2 => write!(out, "<h3 id=\"{}\">{text}</h3>", anchor()),
                Kind::Heading3 => write!(out, "<h4 id=\"{}\">{text}</h4>", anchor()),
                Kind::BulletList | Kind::NumberedList => write!(out, "<li{inset}>{text}</li>"),
                Kind::Todo => {
                    let mark = if b.checked { " checked" } else { "" };
                    write!(
                        out,
                        "<li class=\"todo\"{inset}><input type=\"checkbox\" disabled{mark}> {text}</li>"
                    )
                }
                Kind::Toggle | Kind::ToggleHeading => write!(
                    out,
                    "<details{inset}><summary>{text}</summary><p>{}</p></details>",
                    self.inline(&b.details)
                ),
                Kind::Callout => write!(
                    out,
                    "<aside{inset}><span>{}</span><div>{text}</div></aside>",
                    escape(&b.details)
                ),
                Kind::Quote => write!(out, "<blockquote{inset}>{text}</blockquote>"),
                Kind::Code => write!(out, "<pre><code>{}</code></pre>", escape(&b.text)),
                Kind::Divider => write!(out, "<hr>"),
                Kind::Equation => write!(out, "<pre class=\"math\">{}</pre>", escape(&b.text)),
                Kind::Bookmark if safe(&b.details) => write!(
                    out,
                    "<p><a href=\"{0}\" rel=\"noopener\">{1}</a></p>",
                    escape(&b.details),
                    if b.text.is_empty() {
                        escape(&b.details)
                    } else {
                        text
                    }
                ),
                Kind::Columns2 => write!(
                    out,
                    "<div class=\"two\"><p>{text}</p><p>{}</p></div>",
                    self.inline(&b.details)
                ),
                Kind::SimpleTable => {
                    out.push_str("<div class=\"wide\"><table>");
                    for (i, row) in b.table_rows.iter().enumerate() {
                        let cell = if i == 0 { "th" } else { "td" };
                        out.push_str("<tr>");
                        for c in row {
                            let _ = write!(out, "<{cell}>{}</{cell}>", self.inline(c));
                        }
                        out.push_str("</tr>");
                    }
                    write!(out, "</table></div>")
                }
                Kind::Image | Kind::File if !b.details.is_empty() => {
                    let name = b.details.rsplit(['/', '\\']).next().unwrap_or_default();
                    pictures.push(name.to_owned());
                    let at = format!("files/{}", escape(name));
                    if b.kind == Kind::File {
                        write!(out, "<p><a href=\"{at}\" download>{text}</a></p>")
                    } else {
                        let width = match b.width_pct {
                            0 => String::new(),
                            w => format!(" style=\"width:{w}%\""),
                        };
                        write!(
                            out,
                            "<figure><img src=\"{at}\" alt=\"{0}\" loading=\"lazy\"{width}><figcaption>{0}</figcaption></figure>",
                            escape(&b.text)
                        )
                    }
                }
                Kind::PageLink => {
                    let page = b
                        .target_id
                        .and_then(|id| self.pages.iter().find(|n| n.id == id));
                    match page {
                        Some(n) => write!(
                            out,
                            "<p><a class=\"page\" href=\"{}\">{}</a></p>",
                            escape(&self.files[&n.id]),
                            escape(&n.title)
                        ),
                        None => Ok(()),
                    }
                }
                Kind::Embed => {
                    let title = b
                        .text
                        .trim()
                        .trim_start_matches("[[")
                        .trim_end_matches("]]");
                    let page = title.split('#').next().unwrap_or_default().to_lowercase();
                    let id = self.titles.get(page.trim());
                    match id.and_then(|id| self.pages.iter().find(|n| n.id == *id)) {
                        Some(n) if depth < 2 => {
                            let inner = self.blocks(&n.blocks, depth + 1, pictures);
                            write!(out, "<section class=\"embed\">{inner}</section>")
                        }
                        _ => Ok(()),
                    }
                }
                // Made by the app while it runs; the site has the pages themselves.
                Kind::TableOfContents | Kind::Button | Kind::Query | Kind::InlineDatabase => Ok(()),
                _ if text.is_empty() => Ok(()),
                _ => write!(out, "<p{inset}>{text}</p>"),
            };
        }
        if let Some(l) = list {
            let _ = write!(out, "</{l}>");
        }
        out
    }

    fn sheet(&self, name: &str, title: &str, here: Option<Uuid>, content: &str) -> String {
        let mut nav = String::new();
        let mut folders: std::collections::BTreeMap<&str, Vec<&KnowledgeNote>> = Default::default();
        for n in &self.pages {
            folders.entry(n.folder.trim()).or_default().push(n);
        }
        for (folder, mut pages) in folders {
            pages.sort_by_key(|n| n.title.to_lowercase());
            if !folder.is_empty() {
                let _ = write!(nav, "<h6>{}</h6>", escape(folder));
            }
            for n in pages {
                let now = if here == Some(n.id) {
                    " aria-current=\"page\""
                } else {
                    ""
                };
                let _ = write!(
                    nav,
                    "<a href=\"{}\"{now}>{}</a>",
                    escape(&self.files[&n.id]),
                    escape(&n.title)
                );
            }
        }
        format!(
            "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <title>{0} \u{b7} {1}</title><link rel=\"stylesheet\" href=\"site.css\">\
             <script src=\"site.js\" defer></script></head><body>\
             <nav><a class=\"home\" href=\"index.html\">{1}</a>\
             <input id=\"find\" type=\"search\" placeholder=\"Search\" aria-label=\"Search\">\
             <div id=\"pages\">{nav}</div><a href=\"tags.html\">Tags</a></nav>\
             <main>{content}</main></body></html>",
            escape(title),
            escape(name)
        )
    }

    /// Writes the site into `folder`, which has to be empty or a site made before.
    pub fn write(
        &self,
        name: &str,
        folder: &Path,
        own_style: &str,
        stored: impl Fn(&str) -> Option<std::path::PathBuf>,
    ) -> Result<Made, String> {
        let wrong = |e: std::io::Error| format!("The website could not be written: {e}");
        std::fs::create_dir_all(folder).map_err(wrong)?;
        let mark = folder.join(".notetypesys-site");
        let used = std::fs::read_dir(folder).map_err(wrong)?.next().is_some();
        if used && !mark.exists() {
            return Err("This folder already holds other files. Choose an empty one".into());
        }
        let put = |file: &str, text: &str| std::fs::write(folder.join(file), text).map_err(wrong);
        // From the last time: pages that are gone must not stay online.
        for old in std::fs::read_to_string(&mark).unwrap_or_default().lines() {
            if !old.contains(['/', '\\', ':']) && old.ends_with(".html") {
                let _ = std::fs::remove_file(folder.join(old));
            }
        }
        let mut pictures = Vec::new();
        let mut index = Vec::new();
        let mut tags: std::collections::BTreeMap<String, (String, Vec<&KnowledgeNote>)> =
            Default::default();
        for n in &self.pages {
            let own = super::knowledge_inline::note_tags(n);
            for t in &own {
                let entry = tags.entry(t.to_lowercase());
                entry.or_insert_with(|| (t.clone(), Vec::new())).1.push(n);
            }
            let mut content = format!("<h1>{}</h1>", escape(&n.title));
            content.push_str(&self.blocks(&n.blocks, 0, &mut pictures));
            put(
                &self.files[&n.id],
                &self.sheet(name, &n.title, Some(n.id), &content),
            )?;
            let text: String = n.to_plain_markdown().chars().take(4000).collect();
            index.push(serde_json::json!([self.files[&n.id], n.title, text]));
        }
        let mut content = "<h1>Tags</h1>".to_owned();
        for (tag, pages) in tags.values() {
            let _ = write!(
                content,
                "<h3 id=\"{}\">#{}</h3><ul>",
                slug(tag),
                escape(tag)
            );
            for n in pages {
                let file = escape(&self.files[&n.id]);
                let _ = write!(
                    content,
                    "<li><a href=\"{file}\">{}</a></li>",
                    escape(&n.title)
                );
            }
            content.push_str("</ul>");
        }
        put("tags.html", &self.sheet(name, "Tags", None, &content))?;
        // The start is a page named like the site or "Home", else a list of the newest.
        let home = ["home", "index", "start", "welcome"];
        let start = self
            .pages
            .iter()
            .find(|n| n.title.eq_ignore_ascii_case(name))
            .or_else(|| {
                let is = |n: &&&KnowledgeNote| home.contains(&n.title.to_lowercase().as_str());
                self.pages.iter().find(is)
            });
        let content = match start {
            Some(n) => {
                let title = format!("<h1>{}</h1>", escape(&n.title));
                title + &self.blocks(&n.blocks, 0, &mut pictures)
            }
            None => {
                let mut newest = self.pages.clone();
                newest.sort_by_key(|n| std::cmp::Reverse(n.updated_at));
                let mut list = format!("<h1>{}</h1><ul class=\"new\">", escape(name));
                for n in newest.iter().take(30) {
                    let _ = write!(
                        list,
                        "<li><a href=\"{}\">{}</a> <time>{}</time></li>",
                        escape(&self.files[&n.id]),
                        escape(&n.title),
                        n.updated_at.format("%Y-%m-%d")
                    );
                }
                list + "</ul>"
            }
        };
        put("index.html", &self.sheet(name, "Start", None, &content))?;
        put("site.css", &format!("{STYLE}\n{own_style}"))?;
        // A list in a script, because a page opened from the disk may not load other files.
        // `<` cannot end the script early this way.
        let list = serde_json::Value::Array(index)
            .to_string()
            .replace('<', "\\u003c");
        put("site.js", &format!("const PAGES={list};\n{SCRIPT}"))?;
        pictures.sort();
        pictures.dedup();
        let mut copied = 0;
        for name in &pictures {
            if let Some(from) = stored(name) {
                let to = folder.join("files");
                std::fs::create_dir_all(&to).map_err(wrong)?;
                std::fs::copy(from, to.join(name)).map_err(wrong)?;
                copied += 1;
            }
        }
        let mut made: Vec<&str> = self.files.values().map(String::as_str).collect();
        made.sort_unstable();
        put(".notetypesys-site", &made.join("\n"))?;
        // GitHub Pages leaves out some files without this.
        put(".nojekyll", "")?;
        Ok(Made {
            pages: self.pages.len(),
            pictures: copied,
            start: folder.join("index.html"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_links_its_pages_and_lets_no_script_in() {
        let page = |title: &str, blocks: Vec<NotionBlock>| KnowledgeNote {
            title: title.into(),
            blocks,
            ..Default::default()
        };
        let mut bad = NotionBlock::new(Kind::Bookmark, "x");
        bad.details = "javascript:alert(1)".into();
        let a = page(
            "A & <b>",
            vec![
                NotionBlock::new(Kind::Heading1, "One #two"),
                NotionBlock::new(Kind::BulletList, "see [[Second Page]] and [[Private]]"),
                NotionBlock::new(Kind::BulletList, "<script>alert(1)</script>"),
                NotionBlock::new(Kind::Paragraph, "[click](javascript:alert(1)) **bold**"),
                bad,
            ],
        );
        let mut embed = NotionBlock::new(Kind::Embed, "Second Page");
        embed.details.clear();
        // A page that shows itself must not go on for ever.
        let b = page(
            "Second Page",
            vec![embed, NotionBlock::new(Kind::Paragraph, "hi </script>")],
        );
        let c = page("second page", vec![]);
        let notes = [a, b, c];
        let site = Site::new(notes.iter());
        let dir = tempfile::tempdir().unwrap();
        let made = site
            .write("My Site", &dir.path().join("w"), "", |_| None)
            .unwrap();
        assert_eq!(made.pages, 3);
        let read = |f: &str| std::fs::read_to_string(dir.path().join("w").join(f)).unwrap();
        let html = read("a-b.html");
        assert!(html.contains("<a href=\"second-page.html\">"), "{html}");
        assert!(!html.contains("<script>") && !html.contains("href=\"javascript"));
        assert!(html.contains("<strong>bold</strong>") && !html.contains("Private</a>"));
        assert!(!read("site.js").contains("</script"));
        assert!(read("tags.html").contains("id=\"two\""));
        read("second-page-2.html");
        // Written again without one page: its file goes.
        Site::new(notes[..2].iter())
            .write("My Site", &dir.path().join("w"), "", |_| None)
            .unwrap();
        assert!(!dir.path().join("w/second-page-2.html").exists());
        std::fs::write(dir.path().join("own.txt"), "x").unwrap();
        assert!(site.write("x", dir.path(), "", |_| None).is_err());
    }
}
