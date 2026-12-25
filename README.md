<p align="center"><img src="docs/images/icon.png" width="112" alt="The NoteTypeSys icon"></p>

<h1 align="center">NoteTypeSys v0.6.5</h1>

<p align="center">Handwritten notes, PDFs, text documents and a knowledge base in one Windows app.<br>Written in Rust. No account. Your notes stay on your computer.</p>

![A notebook with handwriting](docs/images/notebook.png)

## What it does

| | |
| :--- | :--- |
| **Handwriting** | Six pens, a highlighter, crayon and watercolour, imported Procreate brushes, pressure and tilt, shapes, ruler, tape, about 86 paper templates |
| **PDF** | Write on PDFs, then combine, split, compress, number, sign, redact or convert them to Word |
| **Text documents** | A ribbon like Word's, with tables, charts, equations, footnotes, citations, tracked changes and mail merge |
| **Knowledge** | Pages of blocks, links in both directions, databases with nine views, canvas, graph, daily journal |
| **Calendar** | Day, week, month and year, recurring events, subscriptions, `.ics` files |
| **Study** | Spaced repetition, quizzes made from your own notes, exam mode, a focus timer |
| **Recording** | Recordings that follow your ink, dictation, transcripts, separate speakers |
| **Search** | Finds typed text, handwriting and scans |

Most of this runs on the computer itself. What needs the internet is listed under [Privacy](#privacy).

## Fast

| | |
| :---: | :---: |
| **1 ms** | **9× faster** |
| for a frame while you write on a page with 5,000 strokes. A 120 Hz screen allows 8.3 ms | than Microsoft's MarkItDown at turning 100 mixed documents into Markdown |
| **1.1 ms** | **0.37 s** |
| to search 300 pages | to open a notebook with 200 pages and 60,000 strokes |

| Benchmark | Result |
| :--- | ---: |
| Reacting to the pen, per report | 0.01 ms |
| Writing on a page with 5,000 strokes, per frame | 1.06 ms (95 % under 1.6 ms) |
| Scrolling through 100 pages with 80,000 strokes, per frame | 1.08 ms (95 % under 12.5 ms) |
| Writing while a 33 MB notebook is being saved, per frame | 1.00 ms (95 % under 1.6 ms) |
| Saving 200 pages after one more stroke | 0.23 s, in the background |
| Finding a word among 300 pages | 1.14 ms |
| Typing in Ctrl+K with 3,000 notebooks | 0.88 ms |
| 100 Word, PowerPoint, Excel and PDF files to Markdown | 1.8 s (MarkItDown: 16.2 s) |

And it reads well: FusionCore, the built-in text recognition, got **92 of 100** handwritten formulas of the CROHME 2019 test exactly right, and makes **5.8 %** character errors in English handwriting it was not tuned on ([its own tests](crates/fusioncore/README.md#how-well-it-reads), on another computer).

The times above are measured with the release build on 4 virtual cores of a 2.1 GHz Xeon, running under Wine: a modest machine, without help from a graphics card. Times per frame are the processor's part. [How it was measured, and where it is slower](docs/PERFORMANCE.md).

## A look around

| | |
| :---: | :---: |
| ![Home](docs/images/home.png) | ![A Knowledge page](docs/images/knowledge.png) |
| Home: today, to-dos, recent notes and cards due | Knowledge: pages of blocks, linked with each other |
| ![A database as a board](docs/images/database.png) | ![The calendar](docs/images/calendar.png) |
| One database, nine views | The calendar, with tasks beside it |
| ![A text document](docs/images/document.png) | ![The PDF tools](docs/images/pdf-tools.png) |
| Text documents with a full ribbon | PDF tools. The original file is never changed |
| ![Liquid Glass](docs/images/liquid-glass.png) | ![Edit Together](docs/images/edit-together.png) |
| Liquid Glass, an optional look | Edit Together: a code connects two computers in one network |

## Install

There is no finished download of 0.6.5 yet, so build it yourself. You need Windows 10 21H2 or Windows 11 (64-bit), [Rust](https://rustup.rs) 1.95 or newer, and the Visual Studio 2022 Build Tools with "Desktop development with C++".

```powershell
cargo build --release --bin notesys
```

```powershell
.\target\release\notesys.exe
```

The first build takes several minutes. [WINDOWS.md](WINDOWS.md) covers the installer and the tests.

## First steps

1. Choose **New** for a notebook, or drop a PDF, Word or image file on the window.
2. Write. Everything is saved by itself.
3. Press **Ctrl+K** and type what you are looking for: a note, a page or a command.
4. Text recognition and dictation use models that you download once under **Settings**.

| Key | | Key | |
| :--- | :--- | :--- | :--- |
| Ctrl+K | Search and commands | P, H, E | Pen, highlighter, eraser |
| Ctrl+F | Find in this document | L, T, S | Lasso, text box, shapes |
| Ctrl+Z, Ctrl+Y | Undo, redo | Ctrl+Shift+N | Quick note |
| Ctrl+Tab | Next tab | Ctrl+Shift+M | Dictation |

All of them can be changed. The [user guide](docs/USER_GUIDE.md) goes through the rest.

## Files it reads and writes

| | Opens | Saves |
| :--- | :--- | :--- |
| Notes | `.notesysnote`, `.notes`, GoodNotes, OneNote, Xournal++ | `.notesysnote`, Xournal++ |
| Documents | PDF, Word, PowerPoint, ODT, EPUB, RTF, Markdown, text | PDF, Word, EPUB, Markdown, text |
| Pictures | PNG, JPEG, TIFF, BMP, GIF | PNG, JPEG, TIFF, SVG |
| Knowledge | Notion export, Obsidian folder, CSV, `.ics` | Markdown folder, `.ics` |

You can always leave: **Export › Plain files** writes Markdown, an SVG of every page and all attachments. The file format itself is [documented](docs/FILE_FORMAT.md).

## Privacy

There is no account, no tracking and no advertising, and the app does not look for updates by itself. It goes online only for things you ask for:

- downloading models for recognition and dictation
- syncing with a cloud you connected
- saving a web page, reading a video's title, subscribing to a calendar
- **Translate**, which sends the text to the service MyMemory
- **Edit Together**, which stays in your local network and is encrypted

[PRIVACY.md](PRIVACY.md) lists each one with the address it talks to.

## What to know before you rely on it

- It has been tested with automated tests and under Wine. Real pens, touch screens and a range of graphics cards still need testing.
- Nobody outside the project has audited the encryption. Keep a [backup](docs/USER_GUIDE.md#backups).
- A forgotten notebook password cannot be recovered.
- PDF to Word rebuilds text, tables and pictures, but lines may break in other places. Scans need [PDF to search](docs/PDF_TOOLS.md#convert) first.
- Interface translations are not equally complete in all languages.

## Documentation

Everything is listed in [docs/README.md](docs/README.md). What changed in this version is in the [changelog](CHANGELOG.md).

## Feedback

Found a bug or missing something? Use the [feedback form](https://forms.gle/w8CjnG16q9DGMVwU7) or open an [issue](https://github.com/HVNTA-X0X0X/NoteTypeSys/issues).

## Thanks

Thanks to my good friend Verail for helping me out!

NoteTypeSys builds on the work of many open-source projects, among them egui, wgpu, hayro, lopdf and Xournal++. They are named in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
