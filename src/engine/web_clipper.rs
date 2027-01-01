//! Keeping a web page: its article as clean Markdown with the pictures stored on this computer,
//! without menus, advertising, scripts or trackers.

pub use super::web_address::web_address;
use std::collections::HashMap;

use url::Url;

use crate::cloud::http::{is_private, is_private_address, is_private_ip};

use super::html::{Dom, is_block};

/// The article of a page. Pictures stand in `markdown` as `![text](picture:0)`, each on a line of
/// its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Article {
    pub title: String,
    pub site: String,
    pub author: String,
    pub published: String,
    pub markdown: String,
    pub pictures: Vec<String>,
    /// Letters of text, without markup.
    pub length: usize,
}

const MAX_PICTURES: usize = 60;

/// The text of a page in the encoding that it says it has.
pub fn decode_page(bytes: &[u8], content_type: Option<&str>) -> String {
    let named = |s: &str| {
        let s = s.to_ascii_lowercase();
        let at = s.find("charset=")? + 8;
        let name = s[at..].trim_start_matches(['"', '\'', ' ']);
        let end = name
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')))
            .unwrap_or(name.len());
        encoding_rs::Encoding::for_label(&name.as_bytes()[..end])
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let guess = content_type
        .and_then(named)
        .or_else(|| named(&head))
        .unwrap_or_else(|| {
            if std::str::from_utf8(bytes).is_ok() {
                encoding_rs::UTF_8
            } else {
                encoding_rs::WINDOWS_1252
            }
        });
    guess.decode(bytes).0.into_owned()
}

/// The title and the text of a whole page, or of a piece of one, as Markdown.
pub fn whole(html: &str) -> (String, String) {
    let dom = Dom::parse(html);
    let keep = Keep::new(&dom, true);
    let mut w = Writer {
        dom: &dom,
        keep: &keep,
        base: None,
        lines: Vec::new(),
        pictures: Vec::new(),
        seen: HashMap::new(),
    };
    w.blocks(&[dom.find("body").unwrap_or(0)], &Place::default());
    let title = dom.find("title").map(|t| dom.text(t)).unwrap_or_default();
    (title, w.lines.join("\n"))
}

/// Read the article in `html`, which came from `address`.
pub fn read(address: &str, html: &str) -> Article {
    let dom = Dom::parse(html);
    let page = Url::parse(address).ok();
    let base = dom
        .find("base")
        .and_then(|b| dom.nodes[b].attr("href"))
        .and_then(|h| page.as_ref()?.join(h).ok())
        .or(page.clone());
    let meta = |names: &[&str]| {
        let found = |want: &str| {
            dom.nodes.iter().find_map(|n| {
                let name = n.attr("property").or_else(|| n.attr("name"))?;
                (n.tag == "meta" && name.eq_ignore_ascii_case(want))
                    .then(|| n.attr("content").unwrap_or("").trim().to_owned())
                    .filter(|c| !c.is_empty())
            })
        };
        names.iter().find_map(|n| found(n)).unwrap_or_default()
    };
    let site = Some(meta(&["og:site_name"]))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let host = page.as_ref()?.host_str()?;
            Some(host.trim_start_matches("www.").to_owned())
        })
        .unwrap_or_default();
    let keep = Keep::new(&dom, false);
    let top = keep.article();
    let heading = dom
        .walk(0)
        .filter(|i| dom.nodes[*i].tag == "h1")
        .map(|i| dom.text(i))
        .find(|t| !t.is_empty());
    let mut title = meta(&["og:title", "twitter:title"]);
    if title.is_empty() {
        let full = dom.find("title").map(|t| dom.text(t)).unwrap_or_default();
        // "Headline | Site": the headline alone, if the page shows it so.
        title = match &heading {
            Some(h) if full.contains(h.as_str()) => h.clone(),
            _ => full,
        };
    }
    if title.is_empty() {
        title = heading.unwrap_or_else(|| site.clone());
    }
    title = without_site(&title, &site).to_owned();
    let author = Some(meta(&["author", "article:author", "parsely-author"]))
        .filter(|a| !a.contains("://"))
        .unwrap_or_default();
    let mut w = Writer {
        dom: &dom,
        keep: &keep,
        base,
        lines: Vec::new(),
        pictures: Vec::new(),
        seen: HashMap::new(),
    };
    w.blocks(&top, &Place::default());
    let mut lines = w.lines;
    // The page has its title already.
    let same = |l: &str| {
        l.trim_start_matches('#')
            .trim()
            .eq_ignore_ascii_case(&title)
    };
    if let Some(first) = lines
        .iter()
        .take(3)
        .position(|l| l.starts_with('#') && same(l))
    {
        lines.remove(first);
    }
    let length = top.iter().map(|i| keep.length(*i)).sum();
    Article {
        title,
        site,
        author,
        published: meta(&[
            "article:published_time",
            "datepublished",
            "date",
            "dc.date",
            "citation_publication_date",
        ])
        .split('T')
        .next()
        .unwrap_or_default()
        .to_owned(),
        markdown: lines.join("\n"),
        pictures: w.pictures,
        length,
    }
}

// ------------------------------------------------------------------------------------------------
// Which part of the page is the article
// ------------------------------------------------------------------------------------------------

/// "Headline | Site" without the site.
fn without_site<'a>(title: &'a str, site: &str) -> &'a str {
    let site = site.to_lowercase();
    for sign in [" | ", " \u{2014} ", " \u{2013} ", " - ", " \u{b7} ", " :: "] {
        if let Some((head, tail)) = title.rsplit_once(sign) {
            let tail = tail.trim().to_lowercase();
            let named = !tail.is_empty() && (site.contains(&tail) || tail.contains(&site));
            if named && !site.is_empty() && !head.trim().is_empty() {
                return head.trim();
            }
        }
    }
    title
}

struct Keep<'a> {
    /// Everything a reader sees, not only the article.
    whole: bool,
    dom: &'a Dom,
    /// Left out, with everything inside.
    out: Vec<bool>,
    /// Letters of text, and of these the ones in links.
    text: Vec<(usize, usize)>,
}

const NOISE: [&str; 38] = [
    "comment",
    "sidebar",
    "side-bar",
    "share",
    "sharing",
    "social",
    "promo",
    "advert",
    "banner",
    "cookie",
    "consent",
    "newsletter",
    "related",
    "recommend",
    "breadcrumb",
    "popup",
    "modal",
    "subscribe",
    "signup",
    "sponsor",
    "menu",
    "pagination",
    "pager",
    "footer",
    "masthead",
    "navbar",
    "navigation",
    "toolbar",
    "widget",
    "outbrain",
    "taboola",
    "paywall",
    "print-only",
    "screen-reader",
    "sr-only",
    "visually-hidden",
    "editsection",
    "skip-link",
];
const SIGNAL: [&str; 8] = [
    "article", "content", "main", "post", "story", "body", "entry", "text",
];

impl<'a> Keep<'a> {
    fn new(dom: &'a Dom, whole: bool) -> Self {
        let n = dom.nodes.len();
        let mut me = Self {
            dom,
            whole,
            out: vec![false; n],
            text: vec![(0, 0); n],
        };
        let page_text: usize = dom.nodes.iter().map(|n| n.text.len()).sum();
        let mut in_article = vec![false; n];
        for i in 1..n {
            let node = &dom.nodes[i];
            in_article[i] = in_article[node.parent] || node.tag == "article" || node.tag == "main";
            me.out[i] = me.out[node.parent] || me.is_noise(i, in_article[i], page_text);
        }
        for i in (1..n).rev() {
            let node = &dom.nodes[i];
            if me.out[i] {
                continue;
            }
            if node.is_text() {
                me.text[i].0 = node
                    .text
                    .split_whitespace()
                    .map(|w| w.chars().count() + 1)
                    .sum();
            } else if node.tag == "a" {
                me.text[i].1 = me.text[i].0;
            }
            let (all, links) = me.text[i];
            let p = &mut me.text[node.parent];
            p.0 += all;
            p.1 += links;
        }
        me
    }

    fn is_noise(&self, i: usize, in_article: bool, page_text: usize) -> bool {
        let n = &self.dom.nodes[i];
        if n.is_text() {
            return false;
        }
        match n.tag.as_str() {
            "script" => {
                return !n.attr("type").is_some_and(|t| t.starts_with("math/tex"));
            }
            "style" | "noscript" | "template" | "svg" | "iframe" | "object" | "embed"
            | "canvas" | "video" | "audio" | "form" | "button" | "input" | "select"
            | "textarea" | "nav" | "dialog" | "head" | "link" | "meta" | "title" => {
                return true;
            }
            "footer" | "aside" => return !self.whole,
            "header" if !in_article => return !self.whole,
            "math" | "body" | "html" | "main" | "article" | "a" => return false,
            _ => {}
        }
        if n.attr("hidden").is_some()
            || n.attr("aria-hidden") == Some("true")
            || n.attr("style").is_some_and(|s| {
                let s = s.replace(' ', "").to_ascii_lowercase();
                s.contains("display:none") || s.contains("visibility:hidden")
            })
            || n.attr("role").is_some_and(|r| {
                matches!(
                    r,
                    "navigation"
                        | "complementary"
                        | "banner"
                        | "contentinfo"
                        | "dialog"
                        | "search"
                        | "menu"
                        | "toolbar"
                )
            })
        {
            // Formulas are hidden from the eye and shown as pictures; their source is kept.
            return !self.dom.walk(i).any(|c| self.dom.nodes[c].tag == "math");
        }
        if self.whole {
            return false;
        }
        let names = format!(
            "{} {}",
            n.attr("class").unwrap_or(""),
            n.attr("id").unwrap_or("")
        )
        .to_ascii_lowercase();
        if names.len() < 3 || !NOISE.iter().any(|w| names.contains(w)) {
            return false;
        }
        // A wrapper around everything is not noise, whatever its name.
        !SIGNAL.iter().any(|w| names.contains(w))
            || self
                .dom
                .walk(i)
                .map(|c| self.dom.nodes[c].text.len())
                .sum::<usize>()
                * 4
                < page_text
                && !names.contains("article")
    }

    fn length(&self, i: usize) -> usize {
        self.text[i].0
    }

    fn links(&self, i: usize) -> f32 {
        let (all, links) = self.text[i];
        links as f32 / all.max(1) as f32
    }

    /// The elements that make up the article.
    fn article(&self) -> Vec<usize> {
        let body = self.dom.find("body").unwrap_or(0);
        let nodes = &self.dom.nodes;
        // A page that marks its article is taken at its word.
        let marked: Vec<usize> = self
            .dom
            .walk(body)
            .filter(|i| !self.out[*i])
            .filter(|i| {
                let n = &nodes[*i];
                n.tag == "article" || n.attr("itemprop") == Some("articleBody")
            })
            .collect();
        if let Some(best) = marked.iter().copied().max_by_key(|i| self.length(*i))
            && self.length(best) > 400
            && self.length(best) * 3 > self.length(body)
            && marked
                .iter()
                .filter(|i| self.length(**i) * 2 > self.length(best))
                .count()
                <= 2
        {
            return vec![best];
        }
        let mut score: HashMap<usize, f32> = HashMap::new();
        for i in self.dom.walk(body) {
            let n = &nodes[i];
            let len = self.length(i);
            if self.out[i]
                || len < 25
                || !(matches!(
                    n.tag.as_str(),
                    "p" | "pre" | "blockquote" | "td" | "li" | "dd"
                ) || n.tag == "div" && self.is_paragraph(i))
            {
                continue;
            }
            let commas = self
                .dom
                .text(i)
                .matches([',', '\u{3001}', '\u{ff0c}'])
                .count();
            let points =
                (1.0 + commas as f32 + (len as f32 / 100.0).min(4.0)) * (1.0 - self.links(i));
            let mut up = n.parent;
            for share in [1.0, 0.5, 0.33, 0.2] {
                if up == 0 {
                    break;
                }
                *score.entry(up).or_default() += points * share;
                up = nodes[up].parent;
            }
        }
        for (i, s) in &mut score {
            let n = &nodes[*i];
            let names = format!(
                "{} {}",
                n.attr("class").unwrap_or(""),
                n.attr("id").unwrap_or("")
            )
            .to_ascii_lowercase();
            if SIGNAL.iter().any(|w| names.contains(w)) || n.tag == "main" {
                *s *= 1.25;
            }
            *s *= 1.0 - self.links(*i);
        }
        let Some((top, best)) = score
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(i, s)| (*i, *s))
        else {
            return vec![body];
        };
        // Parts of an article are often in boxes beside each other.
        let parent = nodes[top].parent;
        if parent == 0 {
            return vec![top];
        }
        let around: Vec<usize> = nodes[parent]
            .children
            .iter()
            .copied()
            .filter(|i| !self.out[*i])
            .filter(|&i| {
                i == top
                    || score.get(&i).copied().unwrap_or(0.0) > (best * 0.2).max(8.0)
                    || (matches!(
                        nodes[i].tag.as_str(),
                        "p" | "h1" | "h2" | "h3" | "figure" | "pre"
                    ) && (self.length(i) > 80 && self.links(i) < 0.25
                        || nodes[i].tag == "figure"
                        || nodes[i].tag.starts_with('h')))
            })
            .collect();
        around
    }

    /// A box that is used like a paragraph: text directly in it and no blocks.
    fn is_paragraph(&self, i: usize) -> bool {
        let nodes = &self.dom.nodes;
        nodes[i]
            .children
            .iter()
            .any(|c| nodes[*c].is_text() && !nodes[*c].text.trim().is_empty())
            && !nodes[i].children.iter().any(|c| is_block(&nodes[*c].tag))
    }
}

// ------------------------------------------------------------------------------------------------
// Markdown
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Place {
    indent: usize,
    quote: bool,
    /// What the next line starts with, such as `- `.
    mark: Option<String>,
}

struct Writer<'a> {
    dom: &'a Dom,
    keep: &'a Keep<'a>,
    base: Option<Url>,
    lines: Vec<String>,
    pictures: Vec<String>,
    seen: HashMap<String, usize>,
}

impl Writer<'_> {
    fn line(&mut self, at: &Place, text: &str) {
        let text = text.trim();
        // A full stop that has lost its sentence.
        if text.chars().count() <= 2 && !text.chars().any(char::is_alphanumeric) {
            return;
        }
        // A formula alone on its line is shown large.
        let formula = text
            .strip_prefix('$')
            .and_then(|t| t.strip_suffix('$'))
            .filter(|t| !t.is_empty() && !t.contains('$') && at.mark.is_none());
        let large = formula.map(|f| format!("$${f}$$"));
        let text = large.as_deref().unwrap_or(text);
        let quote = if at.quote { "> " } else { "" };
        let mark = at.mark.as_deref().unwrap_or("");
        // One blank line between paragraphs, none within lists and quotes.
        let tight = |l: &String| at.indent > 0 || at.quote || at.mark.is_some() && is_item(l);
        if self
            .lines
            .last()
            .is_some_and(|l| !l.is_empty() && !tight(l))
        {
            self.lines.push(String::new());
        }
        let pad = "    ".repeat(at.indent);
        self.lines.push(format!("{pad}{quote}{mark}{text}"));
    }

    /// Several elements beside each other. Text between blocks becomes a paragraph.
    fn blocks(&mut self, ids: &[usize], at: &Place) {
        let mut run: Vec<usize> = Vec::new();
        for &i in ids {
            if self.keep.out[i] {
                continue;
            }
            if self.has_blocks(i) {
                self.paragraph(&std::mem::take(&mut run), at);
                self.block(i, at);
            } else {
                run.push(i);
            }
        }
        self.paragraph(&run, at);
    }

    fn has_blocks(&self, i: usize) -> bool {
        let n = &self.dom.nodes[i];
        if n.is_text() || n.tag == "math" {
            return false;
        }
        is_block(&n.tag)
            || self
                .dom
                .walk(i)
                .any(|c| is_block(&self.dom.nodes[c].tag) && !self.keep.out[c])
    }

    fn paragraph(&mut self, ids: &[usize], at: &Place) {
        let mut text = String::new();
        let mut pictures = Vec::new();
        for i in ids {
            self.inline(*i, &mut text, &mut pictures);
        }
        for line in text.split('\n') {
            self.line(at, &tidy(line));
        }
        for p in pictures {
            self.picture(p, "", at);
        }
    }

    fn picture(&mut self, id: usize, caption: &str, at: &Place) {
        let Some(address) = self.picture_address(id) else {
            return;
        };
        let known = self.seen.get(&address).copied();
        if known.is_some() || self.pictures.len() >= MAX_PICTURES {
            return;
        }
        let n = self.pictures.len();
        self.seen.insert(address.clone(), n);
        self.pictures.push(address);
        let alt = if caption.is_empty() {
            self.dom.nodes[id].attr("alt").unwrap_or("")
        } else {
            caption
        };
        let alt = tidy(&alt.replace(['[', ']', '\n', '|'], " "));
        let place = Place {
            quote: false,
            mark: None,
            ..at.clone()
        };
        self.line(&place, &format!("![{alt}](picture:{n})"));
    }

    fn picture_address(&self, id: usize) -> Option<String> {
        let n = &self.dom.nodes[id];
        let size = |name: &str| {
            n.attr(name)
                .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                .unwrap_or(1000.0)
        };
        // Icons and the invisible pictures that count visitors.
        if size("width") < 48.0 || size("height") < 48.0 {
            return None;
        }
        // Of several sizes, the largest that is not enormous.
        let from_set = |set: &str| {
            let mut best: Option<(f32, String)> = None;
            for part in set.split(", ") {
                let mut words = part.split_whitespace();
                let Some(address) = words.next() else {
                    continue;
                };
                let width = match words.next() {
                    Some(w) if w.ends_with('w') => w.trim_end_matches('w').parse().unwrap_or(0.0),
                    Some(x) => x.trim_end_matches('x').parse::<f32>().unwrap_or(1.0) * 800.0,
                    None => 800.0,
                };
                let fits = width <= 1700.0;
                if best.as_ref().is_none_or(|(b, _)| {
                    if fits {
                        width > *b || *b > 1700.0
                    } else {
                        width < *b
                    }
                }) {
                    best = Some((width, address.trim_end_matches(',').to_owned()));
                }
            }
            best.map(|b| b.1)
        };
        let real = |s: &&str| !s.is_empty() && !s.starts_with("data:") && !s.starts_with("blob:");
        let address = ["data-srcset", "srcset"]
            .iter()
            .filter_map(|a| n.attr(a).filter(real))
            .find_map(from_set)
            .or_else(|| {
                ["data-src", "data-original", "data-lazy-src", "src"]
                    .iter()
                    .find_map(|a| n.attr(a).filter(real))
                    .map(str::to_owned)
            })?;
        self.address(&address)
    }

    fn address(&self, raw: &str) -> Option<String> {
        let url = match &self.base {
            Some(b) => b.join(raw).ok()?,
            None => Url::parse(raw).ok()?,
        };
        matches!(url.scheme(), "http" | "https")
            // Brackets would end the link in Markdown too early.
            .then(|| url.to_string().replace('(', "%28").replace(')', "%29"))
    }

    fn block(&mut self, i: usize, at: &Place) {
        let dom = self.dom;
        let node = &dom.nodes[i];
        let inner = &node.children;
        match node.tag.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = match node.tag.as_bytes()[1] {
                    b'1' | b'2' => 2,
                    _ => 3,
                };
                let (mut text, mut pictures) = (String::new(), Vec::new());
                for c in inner {
                    self.inline(*c, &mut text, &mut pictures);
                }
                let text = tidy(&text.replace('\n', " ").replace("**", ""));
                // Signs to copy a link to the heading.
                let text = text.trim_matches(['#', '\u{b6}', '\u{a7}', ' ']);
                if !text.is_empty() {
                    let mark = Some(format!("{} ", "#".repeat(level)));
                    let place = Place { mark, ..at.clone() };
                    self.line(&place, text);
                }
                for p in pictures {
                    self.picture(p, "", at);
                }
            }
            "hr" => self.line(at, "---"),
            "pre" => self.code(i, at),
            "ul" | "ol" | "menu" => {
                let mut number = node
                    .attr("start")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                let inside = at.indent + usize::from(at.mark.is_some());
                for &c in inner {
                    if self.keep.out[c] || dom.nodes[c].is_text() {
                        continue;
                    }
                    let mark = if node.tag == "ol" {
                        format!("{number}. ")
                    } else {
                        "- ".to_owned()
                    };
                    number += 1;
                    self.item(
                        c,
                        &Place {
                            indent: inside,
                            quote: at.quote,
                            mark: Some(mark),
                        },
                    );
                }
            }
            "blockquote" => self.blocks(
                inner,
                &Place {
                    quote: true,
                    ..at.clone()
                },
            ),
            "dt" => {
                let (mut text, mut pictures) = (String::new(), Vec::new());
                for c in inner {
                    self.inline(*c, &mut text, &mut pictures);
                }
                let text = tidy(&text.replace(['\n', '*'], " "));
                if !text.is_empty() {
                    self.line(at, &format!("**{text}**"));
                }
            }
            "figure" => {
                let caption = dom.walk(i).find(|c| dom.nodes[*c].tag == "figcaption");
                let text = caption.map(|c| dom.text(c)).unwrap_or_default();
                let pictures: Vec<usize> = dom
                    .walk(i)
                    .filter(|c| dom.nodes[*c].tag == "img" && !self.keep.out[*c])
                    .collect();
                if pictures.is_empty() {
                    self.blocks(inner, at);
                } else {
                    for p in pictures {
                        self.picture(p, &text, at);
                    }
                }
            }
            "table" => self.table(i, at),
            _ => self.blocks(inner, at),
        }
    }

    /// A list item: its first line has the mark, the rest stands below it.
    fn item(&mut self, i: usize, at: &Place) {
        let before = self.lines.len();
        let children = &self.dom.nodes[i].children;
        let cut = children
            .iter()
            .position(|c| !self.keep.out[*c] && self.has_blocks(*c))
            .unwrap_or(children.len());
        let mut text = String::new();
        let mut pictures = Vec::new();
        for c in &children[..cut] {
            self.inline(*c, &mut text, &mut pictures);
        }
        self.line(at, &tidy(&text.replace('\n', " ")));
        let below = Place {
            indent: at.indent + 1,
            quote: at.quote,
            mark: None,
        };
        for p in pictures {
            self.picture(p, "", &below);
        }
        for c in &children[cut..] {
            let started = self.lines[before..].iter().any(|l| !l.is_empty());
            let place = if started { &below } else { at };
            if self.keep.out[*c] {
                continue;
            }
            // A list in the item goes one step to the right, a paragraph starts the item.
            if matches!(self.dom.nodes[*c].tag.as_str(), "ul" | "ol") {
                self.block(*c, &below);
            } else {
                self.blocks(&[*c], place);
            }
        }
    }

    fn code(&mut self, i: usize, at: &Place) {
        let dom = self.dom;
        let mut text = String::new();
        for c in dom.walk(i) {
            let n = &dom.nodes[c];
            text.push_str(&n.text);
            if n.tag == "br" {
                text.push('\n');
            }
        }
        let text = text.trim_matches('\n').trim_end();
        if text.is_empty() {
            return;
        }
        let language = dom
            .walk(i)
            .chain([dom.nodes[i].parent])
            .filter_map(|c| dom.nodes[c].attr("class"))
            .flat_map(str::split_whitespace)
            .find_map(|c| {
                ["language-", "lang-", "highlight-source-"]
                    .iter()
                    .find_map(|p| c.strip_prefix(p))
            })
            .unwrap_or("");
        let fence = if text.contains("```") { "~~~" } else { "```" };
        if self.lines.last().is_some_and(|l| !l.is_empty()) {
            self.lines.push(String::new());
        }
        let pad = "    ".repeat(at.indent);
        self.lines.push(format!("{pad}{fence}{language}"));
        self.lines
            .extend(text.lines().map(|l| format!("{pad}{}", l.trim_end())));
        self.lines.push(format!("{pad}{fence}"));
    }

    fn table(&mut self, i: usize, at: &Place) {
        let dom = self.dom;
        let own = |c: usize| {
            let mut up = dom.nodes[c].parent;
            while up != 0 && dom.nodes[up].tag != "table" {
                up = dom.nodes[up].parent;
            }
            up == i && !self.keep.out[c]
        };
        let rows: Vec<Vec<usize>> = dom
            .walk(i)
            .filter(|r| dom.nodes[*r].tag == "tr" && own(*r))
            .map(|r| {
                let cells = dom.nodes[r].children.iter().copied();
                cells
                    .filter(|c| matches!(dom.nodes[*c].tag.as_str(), "td" | "th"))
                    .collect()
            })
            .filter(|r: &Vec<usize>| !r.is_empty())
            .collect();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let longest = rows.iter().flatten().map(|c| self.keep.length(*c)).max();
        let holds_blocks = rows.iter().flatten().any(|c| {
            dom.walk(*c)
                .any(|n| matches!(dom.nodes[n].tag.as_str(), "table" | "pre" | "h2" | "h3"))
        });
        // Old pages use tables to place things.
        if width < 2 || rows.len() < 2 || holds_blocks || longest.unwrap_or(0) > 600 {
            for r in rows {
                for c in r {
                    self.blocks(&dom.nodes[c].children, at);
                }
            }
            return;
        }
        if let Some(c) = dom.walk(i).find(|c| dom.nodes[*c].tag == "caption") {
            let caption = dom.text(c);
            self.line(at, &format!("*{caption}*"));
        }
        if self.lines.last().is_some_and(|l| !l.is_empty()) {
            self.lines.push(String::new());
        }
        let mut pictures = Vec::new();
        for (n, r) in rows.iter().enumerate() {
            let mut cells = Vec::with_capacity(width);
            for c in r {
                let mut text = String::new();
                for k in &dom.nodes[*c].children {
                    self.inline(*k, &mut text, &mut pictures);
                }
                cells.push(tidy(&text.replace('\n', " ").replace('|', "\\|")));
                let span = dom.nodes[*c]
                    .attr("colspan")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                cells.resize(
                    (cells.len() + span.clamp(1, 20) - 1).min(width),
                    String::new(),
                );
            }
            cells.resize(width, String::new());
            self.lines.push(format!("| {} |", cells.join(" | ")));
            if n == 0 {
                self.lines.push(format!("|{}", " --- |".repeat(width)));
            }
        }
        for p in pictures {
            self.picture(p, "", at);
        }
    }

    fn inline(&self, i: usize, out: &mut String, pictures: &mut Vec<usize>) {
        if self.keep.out[i] {
            return;
        }
        let dom = self.dom;
        let n = &dom.nodes[i];
        if n.is_text() {
            // New lines in the source mean nothing.
            for c in n.text.chars() {
                match c {
                    c if c.is_whitespace() => {
                        if !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                    }
                    '\u{ad}' | '\u{200b}' | '\u{feff}' => {}
                    c => out.push(c),
                }
            }
            return;
        }
        let mut inner = |me: &Self| {
            let mut s = String::new();
            for c in &n.children {
                if is_block(&dom.nodes[*c].tag) && !s.is_empty() {
                    s.push(' ');
                }
                me.inline(*c, &mut s, pictures);
            }
            s
        };
        let around = |out: &mut String, s: String, sign: &str| {
            let t = s.trim();
            // Marks around nothing, or across lines, would show as they are.
            if t.is_empty() || t.contains('\n') || t.contains(sign) {
                out.push_str(&s);
                return;
            }
            let lead = s.starts_with(' ') && !out.ends_with([' ', '\n']);
            out.push_str(if lead { " " } else { "" });
            out.push_str(&format!("{sign}{t}{sign}"));
            out.push_str(if s.ends_with(' ') { " " } else { "" });
        };
        match n.tag.as_str() {
            "br" => out.push('\n'),
            "img" => pictures.push(i),
            "strong" | "b" => around(out, inner(self), "**"),
            "em" | "i" | "cite" | "var" | "dfn" => around(out, inner(self), "*"),
            "del" | "s" | "strike" => around(out, inner(self), "~~"),
            "mark" => around(out, inner(self), "=="),
            "code" | "kbd" | "samp" | "tt" => {
                let s = dom.text(i);
                around(out, s, "`");
            }
            "math" | "script" => {
                let tex = if n.tag == "script" {
                    dom.nodes[i].children.first().map(|c| &dom.nodes[*c].text)
                } else {
                    dom.walk(i)
                        .find(|c| {
                            let e = dom.nodes[*c].attr("encoding").unwrap_or("");
                            e.eq_ignore_ascii_case("application/x-tex")
                        })
                        .and_then(|a| dom.nodes[a].children.first())
                        .map(|c| &dom.nodes[*c].text)
                };
                // Some pages lose the wrapping around the TeX, which then stands bare in the formula.
                let bare = || {
                    let mut all = n.children.iter().map(|c| &dom.nodes[*c]);
                    let markup = all.clone().any(|c| !c.is_text());
                    all.find(|c| markup && c.is_text() && !c.text.trim().is_empty())
                        .map(|c| &c.text)
                };
                match tex.or_else(|| bare().filter(|_| n.tag == "math")) {
                    Some(t) => {
                        let t = t.trim();
                        let t = t
                            .strip_prefix("{\\displaystyle")
                            .map_or(t, |t| t.strip_suffix('}').unwrap_or(t).trim());
                        let own_line = n.attr("display") == Some("block")
                            || n.attr("type").is_some_and(|t| t.contains("display"));
                        if own_line {
                            out.push_str(&format!("\n$${}$$\n", t.replace('\n', " ")));
                        } else {
                            out.push_str(&format!("${}$", t.replace('\n', " ")));
                        }
                    }
                    None => out.push_str(&dom.text(i)),
                }
            }
            "a" => {
                let s = inner(self);
                let href = n.attr("href").unwrap_or("");
                let label = s.trim().replace('[', "(").replace(']', ")");
                match self.address(href).filter(|_| {
                    !href.starts_with('#') && !label.is_empty() && !label.contains('\n')
                }) {
                    Some(url) => {
                        if s.starts_with(' ') && !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                        out.push_str(&format!("[{label}]({url})"));
                        if s.ends_with(' ') {
                            out.push(' ');
                        }
                    }
                    // Marks of footnotes lead nowhere in a copy.
                    None if n.attr("href").is_some() && label.starts_with('(') => {}
                    None => out.push_str(&s),
                }
            }
            _ => {
                let s = inner(self);
                out.push_str(&s);
            }
        }
    }
}

fn is_item(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("- ")
        || t.split_once(". ")
            .is_some_and(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty())
}

/// Single spaces, and none before a sign that ends a sentence.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for w in s.split_whitespace() {
        if !out.is_empty() && !matches!(w, "," | "." | ";" | ")") {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

// ------------------------------------------------------------------------------------------------
// Archives and links into a page
// ------------------------------------------------------------------------------------------------

fn encoded(text: &str) -> String {
    crate::cloud::url_encode(text)
}

/// Archives of web pages. They are only ever opened in the browser, by a click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archive {
    FindToday,
    SaveToday,
    SaveWayback,
}

impl Archive {
    pub fn address(self, page: &str) -> String {
        match self {
            Self::FindToday => format!("https://archive.is/{page}"),
            Self::SaveToday => format!("https://archive.is/?run=1&url={}", encoded(page)),
            Self::SaveWayback => format!("https://web.archive.org/save/{page}"),
        }
    }
}

/// The address of `page` that makes a browser go to `words` and mark them.
pub fn to_words(page: &str, words: &str) -> String {
    let start: Vec<&str> = words.split_whitespace().take(8).collect();
    let page = page.split('#').next().unwrap_or(page);
    // In this form a minus sign has a meaning of its own.
    let text = encoded(&start.join(" ")).replace('-', "%2D");
    format!("{page}#:~:text={text}")
}

/// Browsers write the address of a page into the file they save.
pub fn saved_from(html: &str) -> Option<String> {
    let rest = &html[html.find("saved from url=(")?..];
    let rest = &rest[rest.find(')')? + 1..];
    web_address(&rest[..rest.find("-->")?])
}

// ------------------------------------------------------------------------------------------------
// Fetching
// ------------------------------------------------------------------------------------------------

const MAX_PAGE: usize = 24 * 1024 * 1024;
const MAX_PICTURE: usize = 16 * 1024 * 1024;

/// A page as it is put into Knowledge.
#[derive(Debug, Clone)]
pub struct Clip {
    pub title: String,
    /// Properties and text.
    pub markdown: String,
    /// Pictures that could not be fetched.
    pub missing: usize,
}

/// Whether the name or the number behind it is in the user's own network.
fn leads_home(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return true;
    };
    is_private(&url)
        || (url.socket_addrs(|| None)).is_ok_and(|all| all.iter().any(|a| is_private_ip(a.ip())))
}

fn get(url: &str, accept: &str) -> Result<crate::cloud::http::HttpResponse, String> {
    use crate::cloud::CloudError;
    let mut request = crate::cloud::http::HttpRequest::get(url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) NoteTypeSys",
        )
        .header("Accept", accept);
    request.timeout_secs = 25;
    crate::cloud::http::default_client()
        .send(&request)
        .and_then(|r| r.checked())
        .map_err(|e| match e {
            CloudError::Network(_) => "The page could not be reached. Check the address and your connection".into(),
            CloudError::Auth(_) => "The site refuses to give the page to an app. Save it in your browser with Ctrl+S and choose the file here".into(),
            CloudError::Http { status: 404, .. } => "There is no page at this address".into(),
            CloudError::Http { status, .. } => format!("The site answered with error {status}"),
            other => other.to_string(),
        })
}

/// The type of a picture by its first bytes.
fn picture_type(b: &[u8]) -> Option<&'static str> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

/// Fetch a page and its pictures. Takes a while: not for the thread of the window.
pub fn fetch(address: &str, pictures: bool) -> Result<Clip, String> {
    let page = get(address, "text/html,application/xhtml+xml")?;
    if page.body.len() > MAX_PAGE {
        return Err("The page is too large".into());
    }
    let kind = page
        .header("Content-Type")
        .unwrap_or("text/html")
        .to_ascii_lowercase();
    if !(kind.contains("html") || kind.contains("xml") || kind.contains("text/plain")) {
        return Err("This is a file and not a page. Download it and drop it on the window".into());
    }
    let own_network = is_private_address(address);
    make(
        address,
        &decode_page(&page.body, Some(&kind)),
        pictures,
        own_network,
    )
}

/// Make a clip of a page that is already here. Only an address that the user typed may lead to
/// pictures in their `own_network`, not one that a file says about itself.
pub fn make(address: &str, html: &str, pictures: bool, own_network: bool) -> Result<Clip, String> {
    let a = read(address, html);
    if a.length < 80 && a.pictures.is_empty() {
        return Err(
            "There is no text in this page until a browser has run it. Save it there with Ctrl+S and choose the file here"
                .into(),
        );
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let got: Vec<std::sync::Mutex<Option<String>>> = a
        .pictures
        .iter()
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    if pictures {
        std::thread::scope(|s| {
            for _ in 0..a.pictures.len().min(4) {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(url) = a.pictures.get(i) else {
                            return;
                        };
                        if !own_network && leads_home(url) {
                            continue;
                        }
                        let stored = get(url, "image/webp,image/png,image/jpeg,image/gif")
                            .ok()
                            .filter(|r| r.body.len() <= MAX_PICTURE)
                            .and_then(|r| {
                                let ext = picture_type(&r.body)?;
                                super::knowledge_blocks::store_bytes(&format!("p.{ext}"), &r.body)
                                    .ok()
                            });
                        if let Ok(mut g) = got[i].lock() {
                            *g = stored;
                        }
                    }
                });
            }
        });
    }
    let stored: Vec<Option<String>> = got
        .into_iter()
        .map(|g| g.into_inner().unwrap_or_default())
        .collect();
    let missing = stored.iter().filter(|s| s.is_none()).count();
    Ok(Clip {
        markdown: page_text(address, &a, &stored),
        title: a.title,
        missing: if pictures { missing } else { 0 },
    })
}

fn page_text(address: &str, a: &Article, stored: &[Option<String>]) -> String {
    let mut front = serde_yaml::Mapping::new();
    let mut put = |k: &str, v: &str| {
        if !v.is_empty() {
            front.insert(k.into(), v.into());
        }
    };
    put("title", &a.title);
    put(super::knowledge_vault::SOURCE, address);
    put("site", &a.site);
    put("author", &a.author);
    put("published", &a.published);
    put(
        "saved",
        &chrono::Local::now().format("%Y-%m-%d").to_string(),
    );
    let mut out = format!(
        "---\n{}---\n\n",
        serde_yaml::to_string(&front).unwrap_or_default()
    );
    for line in a.markdown.lines() {
        let picture = line
            .trim_start()
            .strip_prefix("![")
            .and_then(|l| l.split_once("](picture:"))
            .and_then(|(alt, n)| Some((alt, n.strip_suffix(')')?.parse::<usize>().ok()?)));
        match picture {
            Some((alt, n)) => {
                let pad = &line[..line.len() - line.trim_start().len()];
                match (stored.get(n).and_then(Option::as_ref), a.pictures.get(n)) {
                    (Some(name), _) => out.push_str(&format!(
                        "{pad}![{alt}]({}{name})",
                        super::knowledge_blocks::LINK_DIR
                    )),
                    (None, Some(url)) => {
                        let alt = if alt.is_empty() { "Picture" } else { alt };
                        out.push_str(&format!("{pad}[{alt}]({url})"));
                    }
                    _ => {}
                }
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r##"<!doctype html><html><head><title>Why the sky is blue | Daily</title>
<meta property="og:site_name" content="The Daily"><meta name="author" content="Ada Sky">
<meta property="article:published_time" content="2026-03-01T10:00:00Z"><style>p{color:red}</style></head>
<body><nav><a href="/">Home</a><a href="/news">News</a></nav>
<div class="cookie-banner">We value your privacy, truly, deeply, and always.</div>
<div id="wrap"><div class="post-content"><h1>Why the sky is blue</h1>
<p>Light from the sun looks <b>white</b>, but it is made of <a href="/colours?a=1&amp;b=2">all colours</a>, as Newton showed with a prism.</p>
<div class="share-tools"><a href="#">Share</a></div>
<figure><img src="data:image/gif;base64,xx" data-src="img/sky(1).jpg" alt="x"><figcaption>The sky, at noon</figcaption></figure>
<h2><a href="#s">#</a>Scattering</h2>
<p>Air scatters <em>short</em> waves more, by a factor of <math><semantics><mi>x</mi><annotation encoding="application/x-tex">\lambda^{-4}</annotation></semantics></math>, which is why blue wins.<br>Violet loses, for other reasons, in our eyes.</p>
<ul><li>Blue: 450 nm<ul><li>strong</li></ul></li><li><p>Red: 700 nm</p></li></ul>
<ol start="3"><li>three</li><li>four</li></ol>
<blockquote><p>The sky is not the limit.</p></blockquote>
<pre><code class="language-python">for x in y:
    print(x)</code></pre>
<table><tr><th>Colour</th><th>nm</th></tr><tr><td>Blue</td><td>450</td></tr></table>
<script>alert('hi')</script><img src="/dot.gif" width="1" height="1">
</div><aside>Read also: ten clouds you will not believe, number seven is odd.</aside></div>
<footer>Copyright, imprint, and so on, and so forth.</footer></body></html>"##;

    #[test]
    fn an_article_is_read_without_what_is_around_it() {
        let a = read("https://daily.example/a/sky", PAGE);
        assert_eq!(a.title, "Why the sky is blue");
        for (t, site, want) in [
            ("A - b | Figma Blog", "Figma", "A - b"),
            ("Glass \u{2014} kube.io", "kube.io", "Glass"),
            ("Life - and death", "Site", "Life - and death"),
        ] {
            assert_eq!(without_site(t, site), want);
        }
        assert_eq!(
            (a.site.as_str(), a.author.as_str()),
            ("The Daily", "Ada Sky")
        );
        assert_eq!(a.published, "2026-03-01");
        assert_eq!(a.pictures, ["https://daily.example/a/img/sky%281%29.jpg"]);
        let want = "Light from the sun looks **white**, but it is made of [all colours](https://daily.example/colours?a=1&b=2), as Newton showed with a prism.

![The sky, at noon](picture:0)

## Scattering

Air scatters *short* waves more, by a factor of $\\lambda^{-4}$, which is why blue wins.

Violet loses, for other reasons, in our eyes.

- Blue: 450 nm
    - strong
- Red: 700 nm

3. three
4. four

> The sky is not the limit.

```python
for x in y:
    print(x)
```

| Colour | nm |
| --- | --- |
| Blue | 450 |";
        // Whether a blank line stands between two lists does not matter.
        let lines = |s: &str| -> Vec<String> {
            s.lines()
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(lines(&a.markdown), lines(want), "\n{}", a.markdown);
    }

    #[test]
    fn a_clip_becomes_a_page() {
        let a = read("https://daily.example/a/sky", PAGE);
        let md = page_text("https://daily.example/a/sky", &a, &[None]);
        let (front, body) = crate::engine::knowledge_vault::front_matter(&md);
        assert_eq!(front.title.as_deref(), Some("Why the sky is blue"));
        assert_eq!(front.properties["source"], "https://daily.example/a/sky");
        assert!(body.contains("[The sky, at noon](https://daily.example/a/img/sky%281%29.jpg)"));
        assert!(
            make(
                "https://x.example",
                "<body><div id=app></div>",
                false,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn encodings_and_addresses() {
        assert_eq!(
            decode_page(b"caf\xe9", Some("text/html; charset=ISO-8859-1")),
            "café"
        );
        assert_eq!(
            decode_page(b"<meta charset='windows-1251'>\xcf", None)
                .chars()
                .last(),
            Some('П')
        );
        assert_eq!(decode_page("é".as_bytes(), None), "é");
        assert_eq!(
            web_address(" example.org/a ").as_deref(),
            Some("https://example.org/a")
        );
        assert_eq!(
            saved_from("<!DOCTYPE html>\n<!-- saved from url=(0021)https://example.org/a -->")
                .as_deref(),
            Some("https://example.org/a")
        );
        assert_eq!(web_address("javascript:alert(1)"), None);
        assert_eq!(web_address("two words.com"), None);
        assert_eq!(
            Archive::SaveToday.address("https://a.b/c?d=e"),
            "https://archive.is/?run=1&url=https%3A%2F%2Fa.b%2Fc%3Fd%3De"
        );
        assert_eq!(
            to_words("https://a.b/c#top", "Well-known, isn\u{2019}t it"),
            "https://a.b/c#:~:text=Well%2Dknown%2C%20isn%E2%80%99t%20it"
        );
        for (u, p) in [
            ("http://192.168.0.1/x", true),
            ("http://localhost/", true),
            ("http://localhost./", true),
            ("http://router/", true),
            ("http://[::ffff:127.0.0.1]/", true),
            ("http://[fe80::1]/", true),
            ("http://[2606:4700::1]/", false),
            ("https://a.b/", false),
        ] {
            assert_eq!(is_private(&Url::parse(u).unwrap()), p, "{u}");
        }
    }

    /// Reads saved pages, to look at what comes out: `CLIP_DIR=folder cargo test … -- --ignored`.
    #[test]
    #[ignore]
    fn read_a_folder_of_pages() {
        let dir = std::env::var("CLIP_DIR").unwrap();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "html") {
                let html = decode_page(&std::fs::read(&path).unwrap(), None);
                let t = std::time::Instant::now();
                let a = read("https://site.example/a/b", &html);
                println!(
                    "{} {:?} {} pictures",
                    path.display(),
                    t.elapsed(),
                    a.pictures.len()
                );
                let md = page_text("https://site.example/a/b", &a, &[]);
                std::fs::write(path.with_extension("md"), md).unwrap();
            }
        }
    }
}
