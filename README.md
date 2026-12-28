<div align="center">

<img src="docs/images/icon.png" width="104" alt="The NoteTypeSys icon">

<h1>NoteTypeSys v0.7</h1>

<h3>Write by hand. Work on PDFs. Type documents. Connect what you know.</h3>

<p>One native Windows app, written in Rust. No account, no tracking, no browser inside.<br>Your notes are files on your own computer.</p>

<p>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/version-0.7.0-257de0?style=flat-square" alt="Version 0.7.0"></a>
  <a href="WINDOWS.md"><img src="https://img.shields.io/badge/Windows-10%20%C2%B7%2011-257de0?style=flat-square" alt="Windows 10 and 11"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-1.95-257de0?style=flat-square" alt="Rust 1.95"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-257de0?style=flat-square" alt="MIT license"></a>
</p>

<p>
  <a href="https://notetypesys.github.io/"><b>Website</b></a> ·
  <a href="#fast-where-you-feel-it"><b>Speed</b></a> ·
  <a href="#what-you-can-do"><b>Tour</b></a> ·
  <a href="#install"><b>Install</b></a> ·
  <a href="#private-by-design"><b>Privacy</b></a> ·
  <a href="docs/USER_GUIDE.md"><b>User guide</b></a> ·
  <a href="#how-far-it-has-come"><b>What's new</b></a>
</p>

<a href="docs/video/NoteTypeSys-intro.mp4"><img src="docs/images/intro.webp" width="100%" alt="The NoteTypeSys intro film: handwriting, PDF tools, documents, Knowledge, the calendar and the light, dark and glass looks"></a>

<p><a href="docs/video/NoteTypeSys-intro.mp4"><b>▶ Watch it with sound</b></a> (31 seconds)</p>

</div>

## Why NoteTypeSys

A lecture ends up in four apps: one for handwriting, one for PDFs, one for the report, one for the notes that tie it together. NoteTypeSys is all four, and they know about each other.

- **It keeps up with your pen.** A page with 5,000 strokes takes 1 ms of processor time per frame.
- **It works offline.** Text recognition, dictation, picture enhancement and every PDF tool run on your computer.
- **It lets you leave.** The [file format](docs/FILE_FORMAT.md) is documented, and any notebook can be saved as plain Markdown, SVG drawings and attachments.
- **It never changes your originals.** Every PDF tool writes a new file.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/notebook-dark.png">
  <img src="docs/images/notebook.png" width="100%" alt="A lecture notebook with typed text, a highlighted formula and a drawn curve">
</picture>

## New in 0.7

| | |
| :---: | :---: |
| <img src="docs/images/snip.png" alt="A box over a problem on a PDF page, with its text and buttons beside it"> | <img src="docs/images/search.png" alt="A search that finds a word inside a PDF"> |
| **Snip**: a box over anything, and its text becomes a card, a task or a note that links back | **Ctrl+K** looks inside everything, PDFs and handwriting too, and opens the exact page |
| <img src="docs/images/calculator.png" alt="The calculator beside a PDF page"> | <img src="docs/images/flight.png" alt="The logbook of Focus Flight with stamps"> |
| **Calculator**: scientific, with notes that calculate, units and currencies | **Focus Flight**: study for as long as a real route takes, and collect the stamps |

Also new: folders you select and drag like in Explorer, a welcome you learn by doing, study cards you throw, letters that turn to dust, and your accent colour everywhere. [The whole list](CHANGELOG.md)

## Fast where you feel it

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/speed-frames-dark.svg">
  <img src="docs/images/speed-frames-light.svg" width="100%" alt="Processor time for one frame. Writing: usually 1.04 ms. Writing during a save: 1.07 ms. Scrolling fast: 1.12 ms. Zooming: 1.29 ms.">
</picture>

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/speed-convert-dark.svg">
  <img src="docs/images/speed-convert-light.svg" width="100%" alt="100 mixed documents to Markdown: NoteTypeSys 1.7 seconds, MarkItDown 14.1 seconds">
</picture>

| Also measured | |
| :--- | ---: |
| Open a notebook with 200 pages and 60,000 strokes | **0.37 s** |
| Save it after one more stroke, in the background | **0.23 s** |
| Find a word among 300 pages | **0.6 ms** |
| Search 3,000 notebooks with Ctrl+K, per letter typed | **1.0 ms** |
| React to the pen, per report | **0.01 ms** |

<sub>Release build on 4 virtual cores of a 2.1 GHz Xeon under Wine, processor time only, without the graphics card. MarkItDown is Microsoft's converter, version 0.1.10. [All results, the slow spots and how to repeat them](docs/PERFORMANCE.md)</sub>

## What you can do

### ✍️ Write as on paper

<img src="docs/images/writing.gif" width="100%" alt="A short film: a heading is underlined with the pen, a formula highlighted, and a scribble erased">

Six pens, a highlighter that stays behind the ink, pencil, crayon and watercolour, and your own Procreate brushes, with pressure and tilt. Choose among six writing feels and **161 paper templates**, from Cornell to staves.

- Hold still at the end of a stroke and it becomes a clean shape
- Cover answers with **tape** and tap to look
- **Record a lecture** and Alt-click a word to hear the moment you wrote it

### 📚 A library you want to open

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/library-dark.png"><img src="docs/images/library.png" width="100%" alt="The library with coloured folders"></picture>

Folders that open their lid, icons, lists or columns, stars, workspaces, and one search for everything: **Ctrl+K**. Select several, drag them anywhere, and press Space to look inside.

### 📄 Everything a PDF needs

| | |
| :---: | :---: |
| <img src="docs/images/pdf-tools.png" alt="The PDF window, adding page numbers"> | <img src="docs/images/pdf-to-word.png" alt="The PDF window, converting to Word"> |
| **Pages**: numbers, booklets, room for notes | **Convert**: into Word, or a scan you can search |

Write on it, fill in forms, read it side by side. Combine, split, compress, crop, sign, redact, or lock it with AES-256. [All PDF tools](docs/PDF_TOOLS.md)

### 📝 Documents with a real ribbon

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/document-dark.png"><img src="docs/images/document.png" width="100%" alt="A text document under a ribbon with styles"></picture>

Tables that calculate, charts, equations, footnotes, citations, tracked changes, mail merge and reading aloud. It opens and saves `.docx`.

### 🧠 A knowledge base that is yours

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/knowledge-dark.png"><img src="docs/images/knowledge.png" width="100%" alt="A page about cell biology with links, a hint, tasks and an embedded lab note"></picture>

Pages of 26 kinds of block, linked in both directions. Look at them in whatever way helps you think:

| | |
| :---: | :---: |
| <img src="docs/images/graph.png" alt="The graph of linked pages"> | <img src="docs/images/canvas.png" alt="A canvas with connected cards"> |
| **Graph**: what belongs together | **Canvas**: ideas and arrows |

| | |
| :---: | :---: |
| <img src="docs/images/database.png" alt="A database as a board"> | <img src="docs/images/boards.png" alt="A board with coloured tiles"> |
| **Databases**: 9 views, 19 kinds of property | **Boards**: your week at a glance |

Bring in a Notion export or an Obsidian folder, and keep it all as a live folder of Markdown files if you like. [More about Knowledge](docs/KNOWLEDGE.md)

### 🗓️ Your day in one place

| | |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/calendar-dark.png"><img src="docs/images/calendar.png" alt="The calendar in month view with tasks"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/home-dark.png"><img src="docs/images/home.png" alt="The home screen with tiles"></picture> |
| **Calendar**: type "Lunch with Alex tomorrow 1-2pm" | **Home**: tiles you move and resize |

Events that repeat, reminders, calendars you subscribe to, and `.ics` files in and out.

### 🔎 It reads your handwriting

**FusionCore** recognises print, handwriting, formulas, tables and photos of paper, without uploading anything. **Ctrl+Alt+S** reads text or a formula from anywhere on the screen.

| On material it was not tuned on | |
| :--- | ---: |
| Handwritten formulas exactly right, CROHME 2019 | **92 of 100** |
| Handwritten formulas exactly right, CROHME 2023 | **96 of 100** |
| Wrong characters in English handwriting, IAM | **5.8 %** |

<sub>Measured on a Ryzen 7 8840HS. [All tests, including the harder ones](crates/fusioncore/README.md#how-well-it-reads)</sub>

### 🎓 Study with your own notes

Write `Question :: Answer` anywhere, and the card comes back shortly before you would forget it. Quizzes and summaries are made from your own sentences, so nothing is invented. Dictate in up to 99 languages, offline.

### 🤝 Write together

<img src="docs/images/edit-together.png" width="100%" alt="Edit Together with its code">

One code connects the computers in your network. Everything is encrypted, there is no server, and undo only takes back your own strokes.

### 💎 Liquid Glass, if you want it

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/glass-library.png"><img src="docs/images/liquid-glass.png" width="100%" alt="The library with a glass sidebar"></picture>

Bars, menus and the sidebar bend and blur what lies behind them. It is a look you switch on, in light or dark.

## How far it has come

| 0.6.0 | 0.6.5 |
| :---: | :---: |
| <img src="https://github.com/user-attachments/assets/4f43799c-fbd8-4374-be3b-9c62d330cdbd" alt="A notebook in version 0.6.0"> | <img src="docs/images/notebook-dark.png" alt="A notebook in version 0.6.5"> |
| <img src="https://github.com/user-attachments/assets/927d8a68-1801-48be-bd4b-9777369bdd9b" alt="A text document in version 0.6.0"> | <img src="docs/images/document-dark.png" alt="A text document in version 0.6.5"> |
| <img src="https://github.com/user-attachments/assets/4a913694-cfcb-4d2f-83d2-fe818522c8c3" alt="Knowledge in version 0.6.0"> | <img src="docs/images/knowledge-dark.png" alt="Knowledge in version 0.6.5"> |

| | 0.6.0 | 0.7 |
| :--- | :---: | :---: |
| Paper templates | 93 | **161** |
| Kinds of block in Knowledge | 22 | **26** |
| Kinds of database property | 10 | **19** |
| Automated tests | 947 | **1,315** |
| Search in everything with Ctrl+K | – | ✓ |
| Book view with the cover on the right, and pages that turn like paper | – | ✓ |
| Calculator, snipping, Focus Flight with a logbook | – | ✓ |
| PDF to Word, booklets, signing with a certificate | – | ✓ |
| Plugins in Lua | – | ✓ |
| Export, search and convert from the command line | – | ✓ |
| Dictation with Parakeet | – | ✓ |
| Enlarging pictures | needed another program | built in |
| Text recognition | Apex | **FusionCore**, new |

Every change is in the [changelog](CHANGELOG.md).

## Private by design

| Stays on your computer | Goes online, only when you ask |
| :--- | :--- |
| Notebooks, documents, Knowledge, calendar | Downloading a recognition or dictation model |
| Text recognition and dictation | A cloud you connected, encrypted first if you choose |
| Summaries, quizzes and cards | Saving a web page, subscribing to a calendar |
| All PDF tools and picture enhancement | **Translate**, which sends the text to MyMemory |

No account, no telemetry, no automatic update check. [PRIVACY.md](PRIVACY.md) names every address. Notebooks can be locked with Argon2id and ChaCha20-Poly1305.

## Install


```powershell
git clone https://github.com/HVNTA-X0X0X/NoteTypeSys.git
cd NoteTypeSys
cargo build --release --bin notesys
.\target\release\notesys.exe
```

The first build takes several minutes. [WINDOWS.md](WINDOWS.md) covers the installer. Signing in to a cloud from your own build needs [a one-time setup](docs/CLOUD_SETUP.md).

**Then:** choose **New**, or drop a PDF, Word file or picture on the window, and write. Everything is saved by itself. **Ctrl+K** finds the rest.

## More

<details>
<summary><b>Files it opens and saves</b></summary>

| | Opens | Saves |
| :--- | :--- | :--- |
| Notes | `.notesysnote`, `.notes`, GoodNotes, OneNote, Xournal++ | `.notesysnote`, Xournal++, Markdown with SVG |
| Documents | PDF, Word, PowerPoint, ODT, EPUB, RTF, HTML, Markdown, text | PDF, Word, EPUB, Markdown, text |
| Pictures | PNG, JPEG, TIFF, BMP, GIF | PNG, JPEG, TIFF, SVG |
| Knowledge | Notion export, Obsidian folder, CSV, `.ics` | Markdown folder, `.ics` |
| To Markdown | Word, PowerPoint, Excel, PDF, EPUB, Outlook mail, web pages, Jupyter, CSV, JSON, ZIP | |

</details>

<details>
<summary><b>Shortcuts</b></summary>

| Key | | Key | |
| :--- | :--- | :--- | :--- |
| Ctrl+K | Search and commands | P, H, E | Pen, highlighter, eraser |
| Ctrl+F, Ctrl+G | Find, go to page | L, T, S | Lasso, text box, shapes |
| Ctrl+Z, Ctrl+Y | Undo, redo (or tap with 2, 3 fingers) | Ctrl+Shift+N | Quick note |
| Ctrl+Tab, Ctrl+W | Next tab, close tab | Ctrl+Shift+M | Dictation |
| Ctrl+Alt+S | Read text from the screen | Ctrl+Shift+E | Exam mode |
| X | Snip | Ctrl+Shift+U | Calculator |

**Keys** at the bottom left shows them all and lets you change them.

</details>

<details>
<summary><b>Command line</b></summary>

```powershell
# A notebook as PDF, PNG, SVG, Xournal++ or Markdown
notesys --export lecture.notesysnote lecture.pdf --pages 1-5

# Search notebooks without opening them
notesys --search "heat engine" lecture.notesysnote physics.notesysnote

# Convert files. The result lies beside the original
notesys --markdown report.docx slides.pptx sheet.xlsx paper.pdf
notesys --word paper.pdf
notesys --searchable scan.pdf

# Keep a second copy of the library
notesys-syncd --local "D:\Notes" --remote "E:\Notes copy" --interval 30
```

[All commands](docs/COMMAND_LINE.md)

</details>

<details>
<summary><b>Plugins in Lua</b></summary>

Function names follow Xournal++, so many of its plugins work. A plugin has 5 seconds and 256 MB, cannot reach your files or the network, and everything it does can be undone.

```lua
function initUi()
  app.registerUi{ menu = "Stamp a heading", callback = "stamp", accelerator = "<Control><Alt>h" }
end

function stamp()
  app.addTexts{ texts = {{ text = "Lecture notes", x = 72, y = 72 }} }
end
```

[Write a plugin](docs/PLUGINS.md)

</details>

<details>
<summary><b>For developers</b></summary>

Rust 2024 with egui 0.38 and wgpu 30, drawing with DirectX 12 and falling back to OpenGL. 14 crates, 1,315 automated tests.

| | |
| :--- | :--- |
| `src/engine` | Ink, PDF, documents, Knowledge, glass, plugins, speech |
| `src/model` | Notebooks, file format, templates, saving, locking |
| `src/ui` | Everything you see |
| `src/cloud`, `src/migrate`, `src/ocr` | Sync, GoodNotes and OneNote, recognition inside the app |
| `crates/fusioncore` | The text recognition, usable without the app |
| `crates/notesys-*` | Core, renderer, design tokens, text, print, installer |

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

[How it is built](docs/ARCHITECTURE.md) · [Design rules](DESIGN.md) · [Everything else](docs/README.md)

</details>

## Good to know

NoteTypeSys is young. Before you trust it with work you cannot replace:

- It is tested automatically and under Wine. Real pens, touch screens and many graphics cards still need testing. **Your report helps most here.**
- Nobody outside the project has audited the encryption, and a forgotten password cannot be recovered. Keep a [backup](docs/USER_GUIDE.md#backups).
- PDF to Word rebuilds text, tables and pictures, but lines may break in other places.
- Most of the longer settings and help texts are in English only.

## Say hello

<img src="assets/notebro/notebro-wave.svg" width="96" align="right" alt="NoteBro, the helper in the app, waving">

Found a bug, or missing something? Open an [issue](https://github.com/HVNTA-X0X0X/NoteTypeSys/issues) or use the [feedback form](https://forms.gle/w8CjnG16q9DGMVwU7).

Thanks to my good friend **Verail** for helping me out, and to the people behind egui, wgpu, hayro, lopdf, Xournal++ and [many more](THIRD_PARTY_NOTICES.md).

[MIT license](LICENSE)
