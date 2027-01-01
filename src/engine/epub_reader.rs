//! Native Pure-Rust EPUB Reader & Annotatable Notebook Converter (Zero WebView).
//!
//! Unpacks `.epub` archives (`META-INF/container.xml` -> OPF manifest & reading-order spine ->
//! XHTML chapters), strips markup cleanly into readable chapters, and converts into a NoteTypeSys
//! [`Notebook`] with outline TOC entries ready for margin ink and highlights.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use uuid::Uuid;

use crate::model::document::{
    CoverStyle, Notebook, OutlineItem, Page, PaperSize, PaperTemplate, PaperTheme,
};
use crate::model::ink::{RgbaColor, TextBox};

/// So much text a whole book may have. The longest novels stay below 20 MB.
const MOST_TEXT: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct EpubChapter {
    pub title: String,
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EpubBook {
    pub title: String,
    pub author: String,
    pub chapters: Vec<EpubChapter>,
}

/// Parse an `.epub` file from disk into structured reading-order chapters.
pub fn load_epub_file(path: &Path) -> Result<EpubBook, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Read EPUB: {e}"))?;
    load_epub_bytes(&bytes)
}

/// Parse raw `.epub` ZIP bytes into an [`EpubBook`].
pub fn load_epub_bytes(bytes: &[u8]) -> Result<EpubBook, String> {
    let (title, author, pages) = chapters(bytes)?;
    let chapters = pages
        .iter()
        .enumerate()
        .map(|(i, html)| extract_xhtml_chapter(html, i + 1))
        .filter(|(_, paragraphs)| !paragraphs.is_empty())
        .map(|(title, paragraphs)| EpubChapter { title, paragraphs })
        .collect();
    Ok(EpubBook {
        title,
        author,
        chapters,
    })
}

/// Title, author and the pages of a book in reading order, as they are in the file.
pub fn chapters(bytes: &[u8]) -> Result<(String, String, Vec<String>), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("Open EPUB zip: {e}"))?;

    let read_entry =
        |zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str| -> Option<String> {
            let f = zip.by_name(name).ok()?;
            let mut s = String::new();
            f.take(16 * 1024 * 1024).read_to_string(&mut s).ok()?;
            Some(s)
        };

    // 1. Locate OPF path from META-INF/container.xml
    let opf_path = read_entry(&mut zip, "META-INF/container.xml")
        .and_then(|xml| {
            let doc = crate::model::import_safety::parse_xml(&xml).ok()?;
            doc.descendants()
                .find(|n| n.tag_name().name() == "rootfile")
                .and_then(|n| n.attribute("full-path"))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "OEBPS/content.opf".to_owned());

    let opf_dir = opf_path
        .rsplit_once('/')
        .map(|(d, _)| format!("{d}/"))
        .unwrap_or_default();

    let mut title = "EPUB Book".to_owned();
    let mut author = String::new();
    let mut spine_paths: Vec<String> = Vec::new();

    if let Some(opf_xml) = read_entry(&mut zip, &opf_path)
        && let Ok(doc) = crate::model::import_safety::parse_xml(&opf_xml)
    {
        if let Some(t) = doc
            .descendants()
            .find(|n| n.tag_name().name() == "title")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            title = t.to_owned();
        }
        if let Some(a) = doc
            .descendants()
            .find(|n| n.tag_name().name() == "creator")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            author = a.to_owned();
        }
        let mut manifest: HashMap<String, String> = HashMap::new();
        for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
            if let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) {
                manifest.insert(id.to_owned(), format!("{opf_dir}{href}"));
            }
        }
        for itemref in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "itemref")
        {
            if let Some(idref) = itemref.attribute("idref")
                && let Some(href) = manifest.get(idref)
            {
                spine_paths.push(href.clone());
            }
        }
    }

    // Fallback: collect all .xhtml / .html files if OPF was non-standard.
    if spine_paths.is_empty() {
        for i in 0..zip.len() {
            if let Ok(f) = zip.by_index(i) {
                let n = crate::model::zip_names::text(f.name(), f.name_raw());
                let low = n.to_ascii_lowercase();
                if low.ends_with(".xhtml") || low.ends_with(".html") || low.ends_with(".htm") {
                    spine_paths.push(n);
                }
            }
        }
        spine_paths.sort();
    }

    // A small file can name one large chapter again and again.
    let mut seen = std::collections::HashSet::new();
    spine_paths.retain(|path| seen.insert(path.clone()));
    let mut left = MOST_TEXT;
    let mut pages = Vec::new();
    for page in spine_paths.iter().filter_map(|p| read_entry(&mut zip, p)) {
        left = left
            .checked_sub(page.len())
            .ok_or("This book is far larger inside than it should be")?;
        pages.push(page);
    }
    Ok((title, author, pages))
}

fn extract_xhtml_chapter(html: &str, num: usize) -> (String, Vec<String>) {
    if let Ok(doc) = crate::model::import_safety::parse_xml(html) {
        let heading = doc
            .descendants()
            .find(|n| matches!(n.tag_name().name(), "h1" | "h2" | "title"))
            .map(collect_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Chapter {num}"));
        let mut paras = Vec::new();
        for node in doc.descendants().filter(|n| {
            matches!(
                n.tag_name().name(),
                "p" | "h1" | "h2" | "h3" | "li" | "blockquote"
            )
        }) {
            let txt = collect_text(node);
            if !txt.is_empty() {
                paras.push(txt);
            }
        }
        if !paras.is_empty() {
            return (heading, paras);
        }
    }
    let plain = crate::engine::formats::html_to_plain_text(html);
    let paras: Vec<String> = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    (format!("Chapter {num}"), paras)
}

fn collect_text(node: roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for d in node.descendants() {
        if d.is_text()
            && let Some(t) = d.text()
        {
            out.push_str(t);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Convert a parsed [`EpubBook`] into an annotatable [`Notebook`] with wide note-taking margins & TOC outline.
pub fn epub_to_notebook(book: &EpubBook) -> Notebook {
    let mut nb = Notebook::new(
        book.title.clone(),
        None,
        CoverStyle::Custom {
            background: RgbaColor::rgb(42, 92, 130),
            accent: RgbaColor::rgb(235, 244, 255),
        },
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::Cream,
    );
    nb.pages.clear();
    nb.outline.clear();

    for ch in &book.chapters {
        let start_page = nb.pages.len();
        nb.outline.push(OutlineItem {
            title: ch.title.clone(),
            page_index: start_page,
            children: Vec::new(),
        });
        let mut page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::Cream);
        let mut y = 18.0_f32;
        for p in &ch.paragraphs {
            let est_lines = (p.chars().count() / 62).max(1);
            let h = (est_lines as f32 * 5.2 + 4.0).clamp(9.0, 120.0);
            if y + h > 274.0 {
                nb.pages.push(page);
                page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::Cream);
                y = 18.0;
            }
            page.text_boxes.push(TextBox {
                id: Uuid::new_v4(),
                x: 16.0,
                y,
                width: 152.0, // Leaves a generous 42 mm right margin for handwritten annotations!
                height: h,
                text: p.clone(),
                font_size_pt: 11.0,
                color: RgbaColor::rgb(30, 32, 38),
                ..Default::default()
            });
            y += h + 3.5;
        }
        nb.pages.push(page);
    }
    if nb.pages.is_empty() {
        nb.pages.push(Page::new(
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::Cream,
        ));
    }
    nb
}

#[cfg(test)]
mod size_tests {
    use std::io::Write as _;

    /// A book whose reading order names its only chapter `times` times.
    fn book(times: usize) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let mut put = |name: &str, text: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        };
        put(
            "META-INF/container.xml",
            r#"<container><rootfile full-path="b.opf"/></container>"#,
        );
        let order = r#"<itemref idref="a"/>"#.repeat(times);
        put(
            "b.opf",
            &format!(
                r#"<package><title>T</title><item id="a" href="a.xhtml"/><spine>{order}</spine></package>"#
            ),
        );
        put("a.xhtml", "<html><body><p>Once</p></body></html>");
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_chapter_named_many_times_is_read_once() {
        let (title, _, pages) = super::chapters(&book(5_000)).unwrap();
        assert_eq!((title.as_str(), pages.len()), ("T", 1));
    }
}
