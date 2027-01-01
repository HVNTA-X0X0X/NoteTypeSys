//! A notebook as files any program can open: one Markdown file with its words, a drawing (SVG) of
//! every page, and the pictures, recordings and PDFs that were in it.

use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::model::archive::{NotebookAssets, write_file_atomically};
use crate::model::document::{BlockKind, Notebook, Page, PageBlock};

/// Writes `file`, and a folder with the same name beside it. Returns everything written.
pub fn write(
    file: &Path,
    nb: &Notebook,
    assets: &NotebookAssets,
    pages: &[usize],
) -> Result<Vec<PathBuf>, String> {
    let clean = super::pdf_redact::safe(nb, &assets.files)?;
    let (nb, assets) = clean.as_ref().map_or((nb, assets), |c| (&c.0, &c.1));
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem} files");
    let folder = file.with_file_name(&name);
    let mut out = Vec::new();
    let mut save = |path: PathBuf, bytes: &[u8]| {
        let done = write_file_atomically(&path, bytes);
        done.map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(path);
        Ok::<_, String>(())
    };
    let link = |inner: &str| format!("{name}/{inner}").replace(' ', "%20");

    let mut text = format!("# {}\n", nb.title.trim());
    if !nb.flow_text.trim().is_empty() {
        let attrs = super::richtext::decode_runs(&nb.flow_attrs, nb.flow_text.chars().count());
        let body = super::docx::to_markdown(&nb.flow_text, &attrs);
        text += &format!("\n{}\n", body.trim());
    }
    let only_text = |p: &Page| nb.flow_text.trim().is_empty() || !is_empty(p);
    let drawn: Vec<usize> = pages
        .iter()
        .copied()
        .filter(|&p| only_text(&nb.pages[p]))
        .collect();
    if !drawn.is_empty() || !assets.files.is_empty() {
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    // Pages of a PDF nobody wrote on are in that PDF already.
    for part in drawn.chunks(16) {
        let pictures: Vec<Result<String, String>> = part
            .par_iter()
            .map(|&p| match untouched(&nb.pages[p]) {
                Some((_, true)) => Ok(String::new()),
                _ => super::svg_io::notebook_page_to_svg(nb, assets, p),
            })
            .collect();
        for (&p, svg) in part.iter().zip(pictures) {
            let (page, svg) = (&nb.pages[p], svg?);
            text += &format!("\n## Page {}\n", p + 1);
            if let Some((pdf, true)) = untouched(page) {
                let at = page.pdf_page_index.unwrap_or(0) + 1;
                text += &format!("\n[Page {at} of {pdf}]({}#page={at})\n", link(pdf));
            } else {
                let picture = format!("page-{}.svg", p + 1);
                save(folder.join(&picture), svg.as_bytes())?;
                text += &format!("\n![Page {}]({})\n", p + 1, link(&picture));
            }
            for part in words(page) {
                text += &format!("\n{part}\n");
            }
        }
    }
    let mut files: Vec<_> = assets.files.iter().collect();
    files.sort_by(|a, b| a.0.cmp(b.0));
    let mut list = String::new();
    for (key, bytes) in files {
        // A key is a plain file name; anything else stays out of other folders this way.
        let Some(plain) = Path::new(key.as_str()).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        save(folder.join(plain), bytes)?;
        list += &format!("- [{plain}]({})\n", link(plain));
    }
    if !list.is_empty() {
        text += &format!("\n## Files\n\n{list}");
    }
    save(file.to_path_buf(), text.as_bytes())?;
    Ok(out)
}

/// The PDF a page comes from, and whether nothing was added to it.
fn untouched(p: &Page) -> Option<(&str, bool)> {
    p.pdf_page_index?;
    let bare = p.strokes.is_empty()
        && p.shapes.is_empty()
        && p.images.is_empty()
        && p.text_boxes.is_empty()
        && p.sticky_notes.is_empty()
        && p.text_markups.is_empty()
        && p.pdf_text_overrides.is_empty()
        && p.tape_strips.is_empty()
        && p.redactions.is_empty();
    Some((p.pdf_asset.as_deref().unwrap_or("source.pdf"), bare))
}

fn is_empty(p: &Page) -> bool {
    p.strokes.is_empty()
        && p.shapes.is_empty()
        && p.images.is_empty()
        && p.background_asset.is_none()
        && p.pdf_page_index.is_none()
        && words(p).is_empty()
}

/// What can be read on a page, a paragraph each.
fn words(page: &Page) -> Vec<String> {
    let mut out = Vec::new();
    out.push(blocks(&page.blocks));
    out.push(super::pdf_text::lines(&page.pdf_text_spans));
    let mut boxes: Vec<_> = page.text_boxes.iter().collect();
    boxes.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    out.extend(boxes.iter().map(|b| b.text.clone()));
    let quoted = |s: &str| {
        s.trim()
            .lines()
            .map(|l| format!("> {l}\n"))
            .collect::<String>()
    };
    out.extend(page.sticky_notes.iter().map(|n| quoted(&n.text)));
    let read = |all: Vec<&str>| all.join("\n");
    out.push(if page.recognized_ink.is_empty() {
        read(page.ocr_spans.iter().map(|s| s.text.as_str()).collect())
    } else {
        read(
            page.recognized_ink
                .iter()
                .map(|s| s.text.as_str())
                .collect(),
        )
    });
    out.iter_mut().for_each(|t| *t = t.trim().to_owned());
    out.retain(|t| !t.is_empty());
    out
}

fn blocks(all: &[PageBlock]) -> String {
    use BlockKind as K;
    let mut out = String::new();
    let mut number = 0;
    let mut in_list = false;
    for b in all {
        let list = matches!(b.kind, K::Task | K::Bullet | K::Numbered | K::Toggle);
        if !(out.is_empty() || list && in_list) {
            out.push('\n');
        }
        in_list = list;
        number = if b.kind == K::Numbered { number + 1 } else { 0 };
        let t = b.text.trim();
        let line = match b.kind {
            K::Heading => format!("### {t}"),
            K::Task => format!("- [{}] {t}", if b.checked { 'x' } else { ' ' }),
            K::Bullet | K::Toggle => format!("- {t}"),
            K::Numbered => format!("{number}. {t}"),
            K::Quote | K::Callout => t.lines().map(|l| format!("> {l}\n")).collect(),
            K::Code => format!("```\n{t}\n```"),
            K::Equation => format!("$$\n{t}\n$$"),
            K::Divider => "---".to_owned(),
            K::Table if !b.rows.is_empty() => super::to_markdown::table(&b.rows),
            _ => t.to_owned(),
        };
        out += line.trim_end();
        out.push('\n');
        if !b.detail.trim().is_empty() && b.kind != K::Table {
            out += &format!("\n{}\n", b.detail.trim());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::TextBox;

    #[test]
    fn the_words_the_drawing_and_the_files_all_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let mut nb = Notebook::new(
            "Water: cells",
            None,
            CoverStyle::default(),
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let page = &mut nb.pages[0];
        for (text, y) in [("second", 90.0), ("first", 20.0)] {
            page.text_boxes.push(TextBox {
                text: text.into(),
                x: 15.0,
                y,
                ..Default::default()
            });
        }
        let mut task = PageBlock::new(BlockKind::Task);
        task.text = "Read chapter 2".into();
        task.checked = true;
        page.blocks = vec![task];
        let mut assets = NotebookAssets::default();
        assets.files.insert("../audio.wav".into(), vec![1, 2, 3]);

        let file = dir.path().join("my notes.md");
        let made = write(&file, &nb, &assets, &[0]).unwrap();
        assert_eq!(made.len(), 3);
        assert!(made.iter().all(|f| f.starts_with(dir.path()) && f.exists()));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# Water: cells\n\n## Page 1\n\n![Page 1](my%20notes%20files/page-1.svg)\n\n- [x] Read chapter 2\n\nfirst\n\nsecond\n"), "{text}");
        assert!(text.ends_with("## Files\n\n- [audio.wav](my%20notes%20files/audio.wav)\n"));
        let svg = std::fs::read_to_string(dir.path().join("my notes files/page-1.svg")).unwrap();
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn a_text_document_is_only_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut nb = Notebook::new(
            "Letter",
            None,
            CoverStyle::default(),
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.flow_text = "Dear reader".into();
        let made = write(&dir.path().join("a.md"), &nb, &Default::default(), &[0]).unwrap();
        assert_eq!(made.len(), 1);
        let text = std::fs::read_to_string(&made[0]).unwrap();
        assert_eq!(text, "# Letter\n\nDear reader\n");
    }
}
