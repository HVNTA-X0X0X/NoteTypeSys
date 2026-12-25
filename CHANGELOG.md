# Changelog

## [0.6.5] - 2026-12-25

### Added

**PDF**
- Six new PDF tools: page numbers and text, room for notes, several pages per sheet and booklets, front and back sides of a scan, PDF to Word, and PDF to search.
- One window for all PDF tools: combine, split, compress, pages, convert, clean and sign with a certificate.
- PDF passwords use AES-256 and cover the whole notebook with your notes, with limits for printing, copying and changing.

**Writing and documents**
- Edit Together: several people write in one notebook at the same time, in the same local network, encrypted with a code.
- Complete Xournal++ documents: pictures, formulas, backgrounds, layers, links, fills and dashes come in and go out again.
- Fill for pen strokes, a curve placed point by point, and more paper templates.
- Enhance makes a picture four times as large and sharper, on your computer.
- Text documents have a ribbon with nine tabs, a status bar, endnotes, hyphenation, paragraph borders and reading aloud.
- Text recognition with FusionCore: print, handwriting, formulas, tables and photos.
- Dictation with Parakeet or Whisper, a recording editor with undo, clearer voices, separate speakers, and podcast export.

**Knowledge**
- Databases with nine views, 19 kinds of property, relations and rollups. Views over pages, too.
- A Markdown folder that stays in step, daily notes, study cards from "Question :: Answer", live searches, web clipper and deep links.
- Word, PowerPoint, Excel, PDF, EPUB, mail, web pages and Jupyter notebooks become pages.
- A calendar with day, week, month and year, subscriptions and `.ics` files.

**Everywhere**
- Liquid Glass, an optional look, drawn live on the graphics card.
- A new icon, NoteBro redrawn in your accent colour, icons that move, Home tiles you can arrange, and Settings with search.
- End-to-end encryption for cloud copies, and working offline from the cloud button.
- Export as plain files: Markdown, a drawing of every page and all attachments.
- Lua plugins and simple text plugins.
- On the command line: `--export`, `--inspect`, `--search`, `--markdown`, `--word`, `--searchable` and `--quick-capture`.

### Changed
- Allo is the only typeface, with weight and roundness in Settings. Icons have one style.
- Handwriting on full pages needs a third to half of the work for the same picture.
- The first save of a notebook with much ink is up to three times faster. Searching long texts with many hits takes about half the time.
- Translate says that the text is sent to an online service.
- Benchmarks are measured with the release build and published with how they were made.
- The libraries that read PDF, Excel and ZIP files are updated to versions without known security holes, and a PDF nested without end can no longer crash the app.
- All documentation is written anew and checked against the program. Old plans and reports are gone.

### Fixed
- Text boxes on a page can no longer turn into scrambled letters after a change of look or a long session.
- PDFs from some programs, among them ReportLab, could not be saved by the PDF tools.
- `--export` did not open `.notesysnote` files.
- Pictures in Word files are no longer wider than the text.
- Importing a `.goodnotes` file no longer deletes the original.
- PDF, PNG and SVG export keep wrapping, turning, dashes, crops, opacity and all scripts.
- Words of justified PDF text no longer stick together in search and copies.
- Headings from a Word in another language are headings again.
- An Excel file that claims billions of cells no longer closes the app.
- If the graphics driver fails at the start, OpenGL is used.
- Highlighter strokes are always visible, and quickly tapped shortcuts are not lost.
- Focus Flight's clock moves without the pointer moving.

### Removed
- The chatbot. Summaries, quizzes and tasks still come from your own notes, on your computer.
- Icon styles, and the choice of another interface font.
- The commands `inspect`, `search` and `export-md` of `notesys-pack`. They are in `notesys` now.

## [0.6.0] - 2026-12-11

### Added
- GoodNotes 6 files open with their ink, shapes, text, pictures and PDFs.
- The library can show icons, a list or columns, with a preview and a path bar. Folders have colours, can be moved, and export as ZIP.
- Folders open slightly when you point at them and show what is inside.
- Knowledge pages made of blocks, with headings that fold.
- Text documents zoom with Ctrl and the mouse wheel, or by pinching.
- A log with adjustable detail (`NOTESYS_LOG`).

### Changed
- Smoother ink that never overshoots, and dots that look like dots.

### Fixed
- Zooming long documents no longer drifts downwards.
- Long highlighter strokes are no longer cut off.
- Turned PDF pages from GoodNotes have the right size.

## [0.5.4] - 2026-12-09

### Fixed
- Opening a notebook or PDF could freeze the app.
- PDF pages no longer blink while they are on screen, and pictures no longer load again and again.
- Printing and exporting run in the background.
- Damaged pictures, PDFs and formulas are no longer tried again in every frame.

### Changed
- Focus Flight is simpler, with one clear column for setting up.
- All icons come from one set.

## [0.5.3] - 2026-12-06

### Added
- Buttons to sign out of all clouds and to clear temporary files.
- The license, privacy policy, third-party notices and this changelog.

### Changed
- Cloud sync downloads less and waits when a service asks it to.
- Search waits until you pause typing.

### Security
- Cloud keys are stored encrypted by Windows and removed from memory after use.
- Imported files are checked for their real type, for unsafe paths and for unpacking to an enormous size.
- The page for signing in accepts only what it should.

### Fixed
- Saving tries again when an antivirus program holds the file for a moment.
