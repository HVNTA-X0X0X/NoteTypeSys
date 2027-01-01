# Changelog

## [0.7.2] - 2027-01-01

### Added
- **PDF comments, threads, review status & Summary PDF**: exported PDFs emit interoperable review status (`/StateModel /State`) and `/IRT` reply threads; importing a PDF restores markup annotations, sticky notes, replies, and status. The markup panel adds kind/author filters, inline note editing, background **Export XFDF** / **Import XFDF**, and **Summary PDF…**.
- **PDF editing, pictures, deskew, print options & rubber stamps**: **Edit PDF Text** supports bold, italic, font size, ink colour, multiline replacement, and re-editing or removing prior edits. Added embedded **Pictures** tab (extract, replace, remove), **Straighten scans** (background deskew with progress and cancel), **Scan review** for uncertain OCR lines with amber highlight toggle, **Rubber stamps** (Approved, Draft, Confidential, Reviewed, Final, Custom) with vector appearances, **Print options…** (page range, odd/even, reverse, copies up to 99, collation, printer picker), inline unlock for password-protected PDFs, and bounded salvage for damaged PDFs.
- **Word parity upgrades**: page-numbered **Table of Contents**, auto-renumbering **Captions** and **Table of Figures**, live cross-reference page numbers, auto-refreshing **References** when citation style changes, **DOCX endnotes** (`word/endnotes.xml` and `<w:endnoteReference>`), custom/modified style export in `word/styles.xml`, **first-line and hanging indent** (sliders, split ruler handles, `Ctrl+T`, and `epaint` layout support), **3-zone tab-delimited headers/footers**, **page number formats** (`1/i/I/a/A` and **Start at**), expanded **Styles** gallery (`Subtitle`, `Heading 4–6`, `Ctrl+Alt+4..6`), direct **Accept/Reject/Previous/Next** tracked-change controls on the Review tab, **CSV/XLSX recipient import** for Mail Merge, and expanded thesaurus (~100+ keys) and symbol picker (82 symbols).
- **Tagged PDF and PDF/A-2b export** for text documents: exported PDFs include a structure tree (headings, lists, tables, links, formulas, footnotes and picture descriptions) for screen readers. **PDF/A for archiving (.pdf)** adds uncompressed XMP metadata, an embedded sRGB colour profile and embedded subsetted fonts only. Not yet verified in external PDF/A validators or on real Windows.
- **PDF tools**: add diagonal or straight watermarks (behind or over pages, with opacity and page range), a Bates numbering preset, embedded attachments (list, attach, extract and remove), page labels (decimal, Roman, letters and prefixes), and combine pictures, text and Word files alongside PDFs.
- **PDF forms**: create text, checkbox, dropdown and signature fields, detect blank fields in the background, and stamp text, checkmarks, crosses and handwritten or typed signatures under **Fill and sign**.
- **Date and time formats** can be chosen under Settings, Editing: six ways to write a date and five a time. "Automatic" stays as the language of the app does it.
- The **window** comes back on the same monitor, with the same size and place, maximised if it was. Without that monitor it opens wholly on another one.
- **Last opened page** as a choice for "Start with": the app opens what was on the screen last, or Home if that is gone or has a password.
- **Edit a PDF as text**: a PDF opens as a new text document with its headings, lists, tables, links, pictures, header and footer. In the File tab of a text document, under Convert in the PDF tools and for an open PDF notebook.
- A **portable** download: notes, settings and models stay in the folder of the program and move with it.
- **Automatic updates**: once a day NoteTypeSys looks for a new version, checks it and installs it when you close the app. A portable copy updates itself too and leaves your notes alone. Can be turned off under Settings, Storage & speed.
- **Eight more languages**, twenty in all: Korean, Russian, Turkish, Hindi, Telugu, Tamil, Punjabi and Urdu, for the whole interface and the website. Urdu runs from right to left.
- **TinyASR** as a dictation model: 75 languages, about 40 MB for each group of languages. It is built into NoteTypeSys (Apache-2.0); only the models are downloaded.

### Improved
- **Home Liquid Glass & concentric radii**, **linked folders** raised to 200,000 files / 32 MiB per page with adaptive backoff, **handwriting recognition language** wired to Windows `InkRecognizerContainer`, and `.notes` included in Explorer preview/file-association registration (Windows Search `IFilter` is not yet implemented, and `notesys-shell` currently thumbnails `.notesysnote` containers only).
- Removed Reviewing (24) and Compare (20) display caps in the document drawer and raised inline proofreading underline cap from 24 to 256 per paragraph.
- **Hardened file & print boundaries**: sanitized printer names passed to Windows `ShellExecuteW("printto")`, bounded PDF opens (256 MiB), Compare document reads (32 MiB), Mail Merge imports (32 MiB), and `.pfx`/`.p12` certificate reads (16 MiB).
- Importing a password-protected PDF asks for its password in the standard NoteTypeSys sheet and makes an unlocked notebook copy only after confirmation. The original PDF is unchanged.
- Word link editing uses the same modal sheet as other editing tools. PDF replacement ink, scan review and comment replies follow the shared theme, compact control size and spacing grid.
- Expanded 20-language grammar, inflection, agreement, diacritic restoration and spelling checks (bundled word lists, German two-way preposition case checks, Afrikaans auxiliary checks, South Asian postposition/ergative guards and Tamil sandhi handling). Holdout exact matches rose from 7/100 to 57/100 with 140/140 clean controls passing; Chinese, Russian, Arabic, South Asian and Japanese rules still have narrower coverage.
- XFDF comment interchange keeps reply threads, markup quadrilaterals and supported review status; malformed imports are rejected without changing the notebook. Nested reply chains are flattened.
- Expanded language-specific grammar regression coverage and corrected malformed Korean rules; protected links and code from phrase correction. Added missing PDF and redaction interface translations.
- Reduced uncached grammar allocation traffic and skipped unchanged document ends during localized comparisons. Added repeatable benchmark, multilingual, archive recovery and 60/120 Hz CPU frame gates.
- The multilingual grammar engine is integrated into the editor's proofing pipeline; the English lexicon is rebuilt from Harper data. Rule coverage varies by language. Added multilingual regression fixtures and bounded the grammar cache by estimated retained payload with incremental eviction.
- PDF exports include standard review markup and comment threads. Editable PDF text replacement rewrites source glyphs in the exported PDF before drawing replacement text, preserving overlapping graphics. Ambiguous or unsupported selections fail instead of exporting a misleading overlay. The notebook retains its original bytes for undo; this is not secure redaction.
- OneNote sections and exported notebooks keep their pages, titles and order. Handwriting arrives as strokes you can edit, and text, lists, tables, links and pictures stand where they stood.
- Compare finds changes by their words: an added line or page no longer marks everything after it, accepting or rejecting one change keeps the rest in place, long documents are compared in the background, and for PDFs a click on a change goes to it.
- Cloud sync: a page changed on two computers is merged stroke by stroke and item by item. An extra copy of the page is only added when that is not possible, for example after the page was resized on one side. Text documents are merged paragraph by paragraph; one that was rewritten on both computers stands there twice, yours first.
- Flashcards are scheduled with FSRS 6, the newest version of the method that Anki uses. What you have learnt so far is kept.
- The rotation of the pen is saved with the ink, and the nib of the calligraphy pen turns with it. Needs a pen that reports its rotation.
- Erasing and undo draw only the part of the page that changed, not the whole page.
- Zooming is smoother: pages near the one you see are ready before they come into view, also when you zoom out from very close up.
- Saving Knowledge no longer copies every page first, and the graph only compares pages that are near each other.
- Linked folders are looked through less often when they are large.

### Fixed
- PDF replacements follow page rotation instead of reflowing into a rotated selection.
- PDF form filling writes inherited field values, preserves custom checkbox states and supports Unicode values. Read-only fields are left untouched.
- Failed PDF redactions cannot be exported as completed redactions; a local draft can be saved with explicit pending marks.
- Word files lost things when they were opened or saved: footnotes, tables of contents and other content controls, words beside pictures, equations and section breaks, line breaks, the addresses of links and all formatting that comes from styles. They are kept now. When saving, list points keep their formatting and numbers, tracked changes stand once and in their place, and comments stay at their words with their answers.
- **Redact did not remove the words.** Earlier versions only painted a box over them: the words were still in the exported PDF and in the saved notebook, and could be copied out. Words, parts of pictures, notes and form values under a box are now taken out of the file itself, and the result is checked. If you have shared a PDF redacted with an earlier version, treat it as not redacted: open the notebook and export it again. Older versions in the history of a notebook and in backups still have the words.
- Redaction boxes are plain. "REDACTED" is no longer written on them, also not on boxes you already have. A label you type yourself stays.
- Cloud sync could lose changes made on another computer: when you closed a notebook or quit, when a notebook was open with unsaved changes, or when it was saved during a download. They are now merged. Deleting or closing a notebook also no longer makes the window wait for a running transfer.
- A small e-book made to name one large chapter thousands of times could fill all memory. Each chapter is now read once, and there is a limit for the whole book. The same goes for Anki packages and Procreate brushes.
- A cloud service that answers with a file name leading out of the folder can no longer place a file elsewhere.
- Once everything in a cloud folder is encrypted, a readable file put there by someone else is refused.
- Crafted Word, PowerPoint, Excel, e-book, XML, ZIP and PDF files that are nested without end, lead back into themselves or unpack to far more than they should could end the app or make it hang. They are now refused with a message or read up to a limit, and the password of a Word file is tried without holding up the window.
- Pictures of a clipped page are not fetched from your own network, also not after a redirect.
- A plugin can only replace files that you chose for saving, not ones you opened, and a slow text search is stopped.
- Edit Together: a device that tries wrong codes no longer keeps others from joining.
- Edit Together: whoever listens in the network can no longer record a connection and try codes on it afterwards. Both computers need this version, and the app says so if one is older.
- **Saved versions of a locked notebook were readable.** The history kept beside a locked notebook was not locked itself. It is now, and versions from before are locked the next time you lock or unlock the notebook. Closing a notebook with **Lock Now** or after a pause also saves it first; a save that came too late could write it without its lock.
- The security of the program: libraries and the tools of Windows are only started from their own places, pages kept for undo or printing do not stay in the temporary folder, and reports of a crash no longer quote text. Updates can be signed by the owner; until there is a key, they are checked as before. What is protected and what is not is in [SECURITY.md](SECURITY.md).
- **Save a copy of the PDF…** now exports all pages with notes, highlights, replies, ink and redactions atomically in the background instead of dropping annotations.
- **Word watermark export** now preserves the watermark when a header is already present.
- **Caption counting** now counts table captions as well as figure, equation and paragraph captions.

_Verification note: v0.7.2 checks ran on Linux with MSVC cross-compilation and Wine; testing on a real Windows PC, external PDF/A validators (e.g. veraPDF), and Windows-only helpers (`fastsh`) was not performed._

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
