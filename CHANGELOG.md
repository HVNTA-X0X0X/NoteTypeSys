# Changelog

## [0.7.1] - 2026-12-28

### Added
- One folder of your choice for everything: notebooks, documents, PDFs, Knowledge and settings, such as an Obsidian vault. Every copy is checked before the old folder is no longer used, and nothing is kept in Documents.
- Notebooks lie in that folder under their own names, in folders with the names they have in the library. Rename, move or copy them in File Explorer, and the library follows.
- A PDF or Word copy next to every notebook, always up to date, for every other app. If you change a Word copy, the changes come into your document. If both were changed, both are kept.
- File Explorer shows the first page of a notebook as its picture and all pages in the preview, and Windows search finds the text inside. The installer sets this up.
- **Habits** in Study: every day, on some days or a few times a week, with streaks, days off, a year at a glance and reminders.
- Molecules: draw bonds that snap to the right angles, choose one of 44 known ones, or type a name or SMILES. Atoms with too many bonds are marked. Opens and saves molfiles.
- **Look up**: the book button above an open document, PDF, notebook or canvas opens the periodic table and a formula booklet beside your work. Physics and chemistry views, the Latin names, and element names in your language. 112 formulas for maths, physics, statistics and chemistry.
- Text documents: text boxes, rectangles, ellipses, lines and arrows anywhere on the page. They stay in Word files and PDFs.
- Word files with a password: open them, and save your own that way.
- Text documents: find and replace by formatting, different looks for letters inside one table cell, descriptions of pictures for screen readers, table styles in ODT files, selecting text while reading, and tables that go on over the next page.
- The tabs of a text document (File, Home, Insert and so on) are one sliding pill.
- **Continue** on Home takes you back to the page, the zoom and the pen you left.
- Tips that appear when they help, such as the straight line after you tried to draw one. Each comes once.
- Every menu shows the shortcut beside the command, and right-click, dragging, Space for a preview and Esc to go back work the same in Documents, Knowledge and Calendar.
- Text documents, tables: colours for cells, seven styles, several cells at once, joining and splitting, rows and columns anywhere, sorting, text into a table and back.
- Text documents, letters and styles: six kinds of underline, double strikethrough, all capitals, hidden text, and your own styles.
- Text documents, pictures: crop, turn, mirror, lighter, darker, more contrast, black and white.
- Text documents: select over several paragraphs with Shift and the arrows, everything with Ctrl+A, and copy, cut or type over it.
- Text documents: texts you keep for every document, author and keywords, how easy a text is to read, and more paper sizes including your own.
- A switch for the Matrix trail, in Settings and in the menu of Documents.
- **Check for updates** in Settings. It asks GitHub only when you press it, and checks the installer before it starts.
- Safe mode, without plugins and with the normal look. It is offered by itself when NoteTypeSys closed twice right after starting.
- Text documents: paste or drop pictures, and use every font that Windows has. The list shows each in its own letters.
- Copy and paste on pages with Ctrl+C, Ctrl+X and Ctrl+V, also into other programs as a picture.
- A PDF table that goes on over several pages becomes one table in Word and Markdown, without its repeated heading.
- Tables without lines, with titles over several columns or labels for several rows, are read from PDFs and scans.
- **School** in Study: a timetable that opens the notebook of the lesson, exams with a study plan that is made anew every day, grades with the mark you still need, study time per subject, the periodic table and formula sheets.
- Anki packages (`.apkg`) in both directions, with pictures, sets and schedule.
- Reminders for events and tasks while NoteTypeSys is closed, from a small icon next to the clock. Off until you turn it on in Settings.
- NoteTypeSys can open when Windows starts.
- Handwriting inside a Knowledge page: type `/` and choose Handwriting. It is stored as a picture that other apps show, too.
- Links to an exact spot: a passage in a PDF, a handwritten line, or a moment in a recording.
- Smart folders, a tag manager for documents and pages, renaming many things at once, and a search for duplicates.
- Reopen a closed tab with Ctrl+Shift+R, and pin tabs.
- Your own page templates that fill in the date, the week, the title and the current lesson.
- Knowledge as a website: a folder of finished pages with a search, for any web space.
- Your own style sheet for Knowledge.
- Mails (`.eml`) and Evernote exports (`.enex`) become Knowledge pages, with their pictures and files.
- Scan with a scanner that Windows knows.
- A button for your browser that saves the page you are on.
- A typeface that is easier to read for people with dyslexia, in Settings, Appearance.
- The whole interface in twelve languages: English, German, French, Italian, Portuguese, Spanish, Dutch, Polish, Chinese, Japanese, Arabic and Afrikaans. That includes settings, help, dates, plurals and messages.
- Arabic is written from right to left, with numbers and Latin names inside it, on screen and in PDFs. Cursor, selection and arrow keys follow.
- Dataview queries and Bases of Obsidian show their results inside a Knowledge page. Nothing in them is run as a program.
- A calendar account: any server that speaks CalDAV, such as Nextcloud, iCloud or Fastmail, with changes in both directions.
- A gallery of page templates, papers, plugins and styles in Settings. A file is taken only if its fingerprint is the one in the list.
- Several cursors in one text (Ctrl+D, Ctrl+Shift+L, Alt+click), and Vim keys if you want them.
- Unlock notebooks with Windows Hello: face, finger or PIN.
- Notes from Notability (`.note`), with ink, text, pictures and PDFs.
- Search by meaning finds pages that say the same thing in other words. It works without a model and without the internet.
- Half point sizes and small capitals in text documents.
- A website, in the same twelve languages.
- Names for screen readers on the controls that NoteTypeSys draws itself.

### Changed
- Languages that were only half translated are gone. What is left is complete.
- The font of the app is called by its name, Allo.
- Ink of full pages gets sharp several times faster, so that scrolling and zooming through them hardly ever waits. The picture is the same, pixel by pixel.
- PDFs become Word or Markdown much faster.
- Handwriting is saved as PDF many times faster: 20 full pages take about a second instead of eleven.
- Lines in text documents are as far apart as in Word, and as on paper.
- **Translate** in the selection box reads scans and handwriting.
- PDFs made from text documents contain their real fonts and text that can be searched and copied, and lines are set evenly.

### Fixed
- Typing very fast in a text document could put a letter into the wrong line when Enter followed at once.
- Some messages showed their numbers in the wrong places, such as the word count of a text document.
- A notebook file that the library did not know was listed with its long number instead of its title.
- Tables opened from Word were given made-up numbers such as "Table 16", and pictures always the same width.
- An Anki package made to do harm could fill up the memory.
- A page of which only the paper look or the crop had changed could be taken for unchanged when saving.
- Links in pages, tables, bookmarks and events open only websites, mail and files on your own computer. A note from someone else can no longer point to a file on a stranger's server.
- A snip added to Knowledge is found by the search at once.
- The "/" menu at the end of a page is no longer below the edge of the window.
- Opening Knowledge or the calendar in Japanese or Chinese closed the app.
- Chinese characters that the Japanese font lacks were shown as boxes.
- Some web pages with unusual letters could stop an import.
- The question about safe mode and other messages before the window opens are in your language, and so are the reminders.

## [0.7.0] - 2026-12-26

### Added
- Calculator with scientific keys, history, maths notes, units and currencies.
- Snip: drag a box over print, handwriting, a formula or a picture, and copy, place, translate it or make a card of it. The lasso has a box, too.
- Documents work like a file manager: select several folders and notebooks, drag them into and out of folders, and look inside with the space bar, also in Icons and List.
- Focus Flight finds a place as far away as your session is long, stops for breaks, and keeps a logbook with stamps.
- Deleted letters turn to dust while you type. A switch in Settings turns it off.
- A new welcome that you learn by doing.
- Ctrl+K looks inside everything: PDFs, handwriting that was read, text boxes, Knowledge pages, tasks, events and cards. A hit opens the exact page.
- A snip becomes a task, with the date it mentions, or goes to Knowledge with a link back to its page.
- Study cards can be thrown: right when you knew it, left when you did not.
- Focus Flight offers your open tasks and checks them off after landing. Leaving the app for long is turbulence.
- Every new password shows how strong it is.
- Wheels to set the time of an event, next to typing it.
- Long PDF jobs show their progress in the button that stops them.
- A real book view: the cover alone on the right, then two pages facing each other. It works while you scroll and page by page, where the whole spread is fitted into the window.
- Page by page, a leaf turns over like paper, with the next page on its back, and follows the finger that pulls it. With reduced motion it changes at once.
- Pages turn with the wheel, a swipe, the arrow keys, Page Up and Page Down, and so with the pedals musicians use. The two keys can be changed.
- `scripts/update_deps.ps1` updates what the app is built from, and keeps only what passes all tests.

### Changed
- Editing a page in a shared Markdown folder writes only what you changed. Everything else in the file stays as it was written, down to empty lines and the marks of lists. Before, the whole file was written anew.
- A folder without a text of its own no longer gets an empty Markdown file beside it.
- How pages are shown is at the top of the **More** menu.
- PDF pages are sharp at every zoom. What is in view is drawn pixel for pixel, up to 800 %.
- Zooming a full notebook stutters far less, and ink stays sharp very close up.
- Scrolling prepares the pages you are moving towards.
- The cabin of Focus Flight sounds like a cabin: a deep rumble, moving air and two engines, in stereo.
- Setup is smaller. It no longer brings DirectML, which nothing used.
- Digits have the same width, so numbers no longer jump while they change.
- Menus are as wide as their words, and scroll only when they have to.
- Your accent colour reaches the calculator, the flight map and everything selected. Letters and icons in a colour too light for the page get just dark enough to read.
- "Saved" appears when the notebook really is on the disk, not when saving starts.
- The selected tool shows your accent colour exactly, on glass as well.

### Fixed
- With two pages side by side, jumping to a page went much too far down.
- In a Markdown folder, text could run into a table or a list above it, folding callouts turned into plain lines, and warnings collected exclamation marks.
- Pictures in a Markdown folder were copied into the app again each time their page changed.
- A Markdown file that another program takes away and puts back while it syncs keeps its page. A subfolder that cannot be read for a moment no longer counts as deleted.
- A canvas or database file of another program in a Markdown folder is no longer moved to `.trash` when the app writes one with the same name.
- Sound devices, handwriting and text recognition of Windows could crash the program when they were used from a second thread.
- A page that lay exactly at its edge could not be dragged back from it.
- Choosing a Markdown folder a second time could double its pages.
- Zoomed far out, some full pages were drawn stroke by stroke for as long as you stayed there.
- After undo, the frame of a selection stayed where the ink had been.
- The bar of a selection covered its top edge.
- The break of a long flight showed the time of the flight instead of the break.
- "1 notes", "1 pages" and the like.
- Focus Flight forgot all flights when the app was closed.
- Symbols in formulas of a PDF came after the text instead of inside it when copied.
- Text on buttons can be read with a very light accent colour.
- When the computer was slow, two quick strokes could become one and lose their end.
- The second password field of the lock window could not be reached.
- Messages stayed much longer than they should on slow computers, and kept the app busy.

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
