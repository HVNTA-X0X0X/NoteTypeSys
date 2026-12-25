//! `notesys --export <input> <output>`: convert any file the app opens to PDF, PNG, SVG or `.xopp`
//! without opening a window.

use std::path::{Path, PathBuf};

use crate::engine::pdf_io::{ExportLayers, export_pdf_layers, render_page_png};
use crate::model::archive::{NotebookAssets, load_notes_archive, write_file_atomically};
use crate::model::document::Notebook;

pub const HELP: &str = "\
Usage: notesys --export <input> <output> [options]

The output's ending picks the format: .pdf, .png, .svg, .xopp or .md. Markdown comes with a folder
of drawings (SVG) and the notebook's files.
Several PNG or SVG pages are numbered: notes-1.png, notes-2.png, ...

  --pages 1-3,7      only these pages
  --width <px>       width of PNG pages in pixels
  --dpi <n>          or their resolution (default 150)
  --one-per-layer    repeat every page, adding one layer each time (PDF, PNG and SVG)
  --no-background    leave the paper out (PDF and PNG)
  --no-annotations   leave everything drawn or written out (PDF and PNG)

Usage: notesys --inspect <notebooks...>

Prints what is in them: title, pages, words, drawings and files.

Usage: notesys --search <words> <notebooks...>

Prints every line with these words and its page.

Usage: notesys --markdown <files...>

Writes a Markdown file beside each one. Reads Word, PowerPoint, Excel, PDF, EPUB, Outlook mail,
web pages, feeds, Jupyter notebooks, CSV, JSON and ZIPs of them.

Usage: notesys --word <files.pdf...>

Writes a Word document beside each PDF.

Usage: notesys --searchable <files.pdf...>

Writes a copy beside each scanned PDF whose text can be found and copied.
";

/// What to export of a document, and where to.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportJob {
    pub output: PathBuf,
    /// Like `1-3,7`; all pages when unset.
    pub pages: Option<String>,
    /// Pixels across a PNG page; `dpi` decides when unset.
    pub width: Option<u32>,
    pub dpi: f32,
    pub layers: ExportLayers,
}

impl Default for ExportJob {
    fn default() -> Self {
        Self {
            output: PathBuf::new(),
            pages: None,
            width: None,
            dpi: 150.0,
            layers: ExportLayers::default(),
        }
    }
}

fn parse(args: &[String]) -> Result<(PathBuf, ExportJob), String> {
    let mut files = Vec::new();
    let mut job = ExportJob::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .map(String::as_str)
                .ok_or(format!("{arg} needs a value"))
        };
        let number = |text: &str, low: f32, high: f32| {
            text.parse::<f32>()
                .ok()
                .filter(|n| (low..=high).contains(n))
                .ok_or(format!("{arg} takes a number from {low} to {high}"))
        };
        match arg.as_str() {
            "--pages" => job.pages = Some(value()?.to_owned()),
            "--width" => job.width = Some(number(value()?, 16.0, 16384.0)? as u32),
            "--dpi" => job.dpi = number(value()?, 10.0, 1200.0)?,
            "--one-per-layer" => job.layers.reveal_layers = true,
            "--no-background" => job.layers.background = false,
            "--no-annotations" => job.layers.annotations = false,
            other if other.starts_with("--") => return Err(format!("Unknown option {other}")),
            file => files.push(PathBuf::from(file)),
        }
    }
    let [input, output] = <[PathBuf; 2]>::try_from(files)
        .map_err(|_| "Give one input file and one output file".to_owned())?;
    job.output = output;
    Ok((input, job))
}

fn ending(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn load(path: &Path) -> Result<(Notebook, NotebookAssets), String> {
    match ending(path).as_str() {
        "notes" | "notesysnote" => load_notes_archive(path),
        "xopp" | "xoj" => {
            let title = path.file_stem().unwrap_or_default().to_string_lossy();
            let (nb, assets, missing) = crate::engine::xopp::import_xopp_file(path, &title)?;
            for what in missing {
                eprintln!("Could not find {what}");
            }
            Ok((nb, assets))
        }
        _ => crate::engine::formats::import_any_document(path, None, "Personal"),
    }
}

/// `notes.png` as is for one page, `notes-3.png` for the third of several.
fn numbered(output: &Path, page: usize, single: bool) -> PathBuf {
    if single {
        return output.to_path_buf();
    }
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    output.with_file_name(format!("{stem}-{}.{}", page + 1, ending(output)))
}

fn run((input, job): (PathBuf, ExportJob)) -> Result<Vec<PathBuf>, String> {
    let (nb, assets) = load(&input)?;
    write(&job, nb, &assets)
}

/// Write the document as `job` says; returns the files written.
pub fn write(
    job: &ExportJob,
    mut nb: Notebook,
    assets: &NotebookAssets,
) -> Result<Vec<PathBuf>, String> {
    let format = ending(&job.output);
    if !matches!(format.as_str(), "pdf" | "png" | "svg" | "xopp" | "md") {
        return Err("The output must end in .pdf, .png, .svg, .xopp or .md".into());
    }
    let named = |p: &crate::model::document::Page| p.text_boxes.iter().any(|t| t.font.is_some());
    if nb.pages.iter().any(named) {
        crate::ui::sysfonts::scan_now();
    }
    let total = nb.pages.len();
    let mut pages = match &job.pages {
        Some(range) => crate::engine::pdf_crop::parse_page_range(range, total),
        None => (0..total).collect(),
    };
    if pages.is_empty() {
        return Err(format!("No such page: the document has {total}"));
    }
    let mut layers = job.layers;
    if layers.reveal_layers && format != "xopp" {
        nb = crate::model::layers::reveal_by_layer(&nb, &pages);
        pages = (0..nb.pages.len()).collect();
        layers.reveal_layers = false;
    }
    match format.as_str() {
        "pdf" => {
            export_pdf_layers(&job.output, &nb, assets, &pages, layers)?;
            return Ok(vec![job.output.clone()]);
        }
        "md" => return crate::engine::plain_copy::write(&job.output, &nb, assets, &pages),
        "xopp" => {
            let chosen: Vec<_> = pages.iter().map(|&i| nb.pages[i].clone()).collect();
            nb.pages = chosen;
            for what in crate::engine::xopp::export_xopp_file(&nb, assets, &job.output)? {
                eprintln!("Left out: {what}");
            }
            return Ok(vec![job.output.clone()]);
        }
        _ => {}
    }
    let mut written = Vec::with_capacity(pages.len());
    for &page in &pages {
        let bytes = if format == "svg" {
            crate::engine::svg_io::notebook_page_to_svg(&nb, assets, page)?.into_bytes()
        } else {
            let (w_mm, _) = nb.pages[page].effective_dimensions_mm();
            let px = job
                .width
                .unwrap_or(((w_mm / 25.4 * job.dpi).round() as u32).clamp(16, 16384));
            render_page_png(&nb, assets, page, px, layers)?
        };
        let file = numbered(&job.output, page, pages.len() == 1);
        write_file_atomically(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        written.push(file);
    }
    Ok(written)
}

/// Print to the terminal the app was started from: a windowed Windows program has none of its own.
fn attach_terminal() {
    // SAFETY: takes no pointers; failing (no parent console) changes nothing.
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn help() -> i32 {
    attach_terminal();
    println!("{HELP}");
    0
}

/// Prints what `tell` says about each notebook.
fn about(files: &[String], tell: impl Fn(&Notebook, &NotebookAssets) -> String) -> i32 {
    attach_terminal();
    if files.is_empty() {
        eprintln!("{HELP}");
        return 2;
    }
    let mut code = 0;
    for file in files {
        match load(Path::new(file)) {
            Ok((nb, assets)) => print!("{}", tell(&nb, &assets)),
            Err(e) => {
                eprintln!("{file}: {e}");
                code = 1;
            }
        }
    }
    code
}

/// `notesys --inspect <notebooks...>`
pub fn inspect(args: &[String]) -> i32 {
    about(args, describe)
}

fn describe(nb: &Notebook, assets: &NotebookAssets) -> String {
    let words: usize = crate::engine::study::passages(nb, &[])
        .iter()
        .map(|p| p.text.split_whitespace().count())
        .sum();
    let sum = |of: &dyn Fn(&crate::model::document::Page) -> usize| -> usize {
        nb.pages.iter().map(of).sum()
    };
    let bytes: usize = assets.files.iter().map(|f| f.1.len()).sum();
    format!(
        "{}\n  Pages         {}\n  Words         {words}\n  Pen strokes   {}\n  Shapes        {}\n  \
         Pictures      {}\n  Files         {} ({} KB)\n",
        nb.title,
        nb.pages.len(),
        sum(&|p| p.strokes.len()),
        sum(&|p| p.shapes.len()),
        sum(&|p| p.images.len()),
        assets.files.len(),
        bytes.div_ceil(1024),
    )
}

/// `notesys --search <words> <notebooks...>`
pub fn search(args: &[String]) -> i32 {
    let Some((what, files)) = args.split_first() else {
        return about(&[], describe);
    };
    about(files, |nb, _| found(nb, what))
}

fn found(nb: &Notebook, what: &str) -> String {
    use crate::engine::study::Place;
    let what = what.to_lowercase();
    let all = crate::engine::study::passages(nb, &[]);
    let hits = all.iter().filter(|p| p.text.to_lowercase().contains(&what));
    hits.map(|p| match p.place {
        Place::Page(n) => format!("{}, page {}: {}\n", nb.title, n + 1, p.text),
        _ => format!("{}: {}\n", nb.title, p.text),
    })
    .collect()
}

/// `notesys --markdown <files...>`: all of them side by side.
pub fn markdown(args: &[String]) -> i32 {
    beside(args, "md", |file, bytes| {
        let done = crate::engine::to_markdown::convert(file, &bytes)?;
        Ok(done.markdown.into_bytes())
    })
}

/// `notesys --word <files.pdf...>`
pub fn word(args: &[String]) -> i32 {
    beside(args, "docx", |file, bytes| {
        let source = crate::engine::pdf_files::Source::open(file, bytes)?;
        crate::engine::pdf_to_word::to_word(&source, &Default::default())
    })
}

/// `notesys --searchable <files.pdf...>`
pub fn searchable(args: &[String]) -> i32 {
    let engine = crate::ocr::engine();
    let how = crate::ocr::Reading {
        language: String::new(),
        budget_mb: 560,
        fast: false,
        words: String::new(),
    };
    beside(args, "searchable.pdf", |file, bytes| {
        let source = crate::engine::pdf_files::Source::open(file, bytes)?;
        let read = |picture: &image::DynamicImage, size| {
            let page = engine.recognize_page(picture, size, &how, &Default::default());
            page.map(|p| p.spans).map_err(|e| e.to_string())
        };
        let progress = Default::default();
        match crate::engine::pdf_searchable::make_searchable(&source, &progress, read)? {
            (_, 0) => Err("there is nothing to read that cannot be searched already".into()),
            (bytes, _) => Ok(bytes),
        }
    })
}

/// Writes a file with another ending beside each of `args`.
fn beside(
    args: &[String],
    ending: &str,
    make: impl Fn(&str, Vec<u8>) -> Result<Vec<u8>, String> + Sync,
) -> i32 {
    use rayon::prelude::*;
    attach_terminal();
    if args.is_empty() {
        eprintln!("{HELP}");
        return 2;
    }
    let one = |file: &String| {
        let path = Path::new(file);
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let done = make(file, bytes)?;
        // `notes.md` is not written over by itself.
        let mut to = path.with_extension(ending);
        if to.exists() {
            to = PathBuf::from(format!("{file}.{ending}"));
        }
        if to.exists() {
            return Err(format!("{} is there already", to.display()));
        }
        write_file_atomically(&to, &done).map_err(|e| e.to_string())?;
        Ok(to)
    };
    let done: Vec<Result<PathBuf, String>> = args.par_iter().map(one).collect();
    let mut code = 0;
    for (file, d) in args.iter().zip(done) {
        match d {
            Ok(to) => println!("{}", to.display()),
            Err(e) => {
                eprintln!("{file}: {e}");
                code = 1;
            }
        }
    }
    code
}

pub fn export(args: &[String]) -> i32 {
    attach_terminal();
    match parse(args).and_then(run) {
        Ok(files) => {
            for file in files {
                println!("{}", file.display());
            }
            0
        }
        Err(e) => {
            eprintln!("{e}\nTry: notesys --help");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn options_are_read_and_mistakes_are_named() {
        let (_, job) = parse(&args(
            "a.notes b.png --pages 2-3 --width 800 --no-background",
        ))
        .unwrap();
        assert_eq!(job.width, Some(800));
        assert_eq!(job.pages.as_deref(), Some("2-3"));
        assert!(!job.layers.background && job.layers.annotations);
        assert!(parse(&args("a.notes")).is_err());
        assert!(
            parse(&args("a.notes b.png --width"))
                .unwrap_err()
                .contains("--width")
        );
        assert!(parse(&args("a.notes b.png --dpi fast")).is_err());
        assert!(
            parse(&args("a.notes b.png --shiny"))
                .unwrap_err()
                .contains("--shiny")
        );
    }

    #[test]
    fn a_document_exports_to_every_format() {
        use crate::model::document::{CoverStyle, Page, PaperSize, PaperTemplate, PaperTheme};
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("in.notes");
        let mut nb = Notebook::new(
            "Export",
            None,
            CoverStyle::Navy,
            PaperSize::A5,
            PaperTemplate::Grid,
            PaperTheme::White,
        );
        nb.pages.push(Page {
            id: uuid::Uuid::new_v4(),
            ..nb.pages[0].clone()
        });
        crate::model::archive::save_notes_archive(&input, &nb, &NotebookAssets::default()).unwrap();
        for (name, starts, files) in [
            ("out.pdf", &b"%PDF"[..], 1),
            ("out.png", &b"\x89PNG"[..], 2),
            ("out.svg", &b"<"[..], 2),
            ("out.xopp", &[0x1f, 0x8b][..], 1),
        ] {
            let line = vec![
                input.display().to_string(),
                dir.path().join(name).display().to_string(),
                "--width".to_owned(),
                "200".to_owned(),
            ];
            let written = run(parse(&line).unwrap()).unwrap();
            assert_eq!(written.len(), files, "{name}");
            for file in written {
                assert!(std::fs::read(&file).unwrap().starts_with(starts), "{name}");
            }
        }
        let line = format!("{} x.png --pages 9", input.display());
        assert!(run(parse(&args(&line)).unwrap()).is_err());
    }

    #[test]
    fn notebooks_are_described_and_searched() {
        let mut nb = Notebook::new(
            "Physics",
            None,
            Default::default(),
            crate::model::document::PaperSize::A4,
            crate::model::document::PaperTemplate::Blank,
            crate::model::document::PaperTheme::White,
        );
        nb.pages[0].text_boxes.push(crate::model::ink::TextBox {
            text: "Entropy never falls.".into(),
            ..Default::default()
        });
        let told = describe(&nb, &NotebookAssets::default());
        assert!(
            told.starts_with("Physics\n  Pages         1\n  Words         3\n"),
            "{told}"
        );
        assert_eq!(
            found(&nb, "ENTROPY"),
            "Physics, page 1: Entropy never falls.\n"
        );
        assert_eq!(found(&nb, "energy"), "");
    }
}
