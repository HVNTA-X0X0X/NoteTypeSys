# User guide

Press **Ctrl+K** whenever you are looking for something. It finds notes, settings and commands, and it looks inside notebooks, PDFs, recognised handwriting, Knowledge pages, tasks, events and cards. A hit opens the page it is on.

- [Library](#library) · [Writing](#writing) · [Pages and paper](#pages-and-paper) · [PDFs](#pdfs) · [Text documents](#text-documents)
- [Recording and dictation](#recording-and-dictation) · [Text recognition](#text-recognition) · [Studying](#studying) · [Working together](#working-together)
- [Export](#export) · [Passwords](#passwords) · [Backups](#backups) · [Appearance](#appearance) · [All shortcuts](#shortcuts)

## Library

The library holds notebooks, PDFs and text documents. **New** makes one. To import, drop files or a whole folder on the window.

- Folders can lie inside folders and have a colour. Drag a document onto a folder to move it.
- The filters show all, documents, folders, PDFs or starred.
- Notebooks from GoodNotes, Notability, OneNote and Xournal++ can be dropped on the window as well.
- Deleted documents go to the trash first. Deleting them there is final.
- **New smart folder** (Ctrl+K) makes a folder that fills itself with everything that fits its words, tags, kind or age.
- **Tags**, **Rename** and **Duplicates** (Ctrl+K) work on many documents and pages at once.
- Ctrl+Shift+R opens a closed tab again. The menu of a tab pins it.
- **New › Scan** reads a page from a scanner that Windows knows.
- Workspaces, under Settings, keep separate collections such as school and work.

Everything is saved while you work, in `Documents\NoteTypeSys`. **Settings › Storage & speed › Folder for everything** moves it all to another folder, such as an Obsidian vault or the folder of a cloud app. Every copy is checked, and the old folder stays until you remove it.

**Your notebooks in File Explorer.** Each notebook is a file with its own name, in folders like those of the library. Rename, move or copy it there, and NoteTypeSys follows. After installing with the installer, File Explorer shows the first page as the picture of the file and all pages in the preview (Alt+P), and Windows search finds the text inside.

**A PDF or Word copy next to every notebook** is a switch in the same place. Notebooks and whiteboards become PDFs, text documents become Word files, and both stay up to date for every other app. Change a Word copy, and the changes come into your document. If you changed both, both are kept. Locked notebooks have no copy.

**The same everywhere.** In Documents, Knowledge and Calendar a right-click opens the menu with its shortcuts, Space shows a preview, Enter opens, F2 renames, Ctrl+D duplicates, Del deletes and Esc goes back.

**Continue** on Home opens what you worked on last: same page, same zoom, same pen.

## Writing

| Tool | Notes |
| :--- | :--- |
| Pens | Six kinds, with width, colour, line style and optional fill. Two can be kept ready as P1 and P2 |
| Highlighter | Lies behind the ink. **Straight Line** keeps it level |
| Eraser | Whole strokes or only the part you touch |
| Lasso | Draw a box around something, or circle it, to move, scale, recolour, copy or convert it |
| Snip | Drag a box over print, handwriting, a formula or a picture. Copy it as text or picture, put it on the page, make a card or a task, translate it, or keep it in Knowledge with a link back |
| Text box | Tap and type. The text can be formatted |
| Shapes | Drag to draw. Holding still at the end of a stroke straightens it too |
| Molecule | Under **More**, or type "molecule" in Ctrl+K. Drag to draw bonds, which snap to the right angles, or type a name or SMILES. Atoms with too many bonds are marked. Molfiles can be opened and saved |
| Tape | Covers an answer. Tap to look underneath |
| Ruler | Lines drawn along it are straight. A protractor measures angles |

- **Undo:** Ctrl+Z, or tap with two fingers. Three fingers redo.
- **Zoom:** pinch, or Ctrl with the mouse wheel.
- **Beautify** makes handwriting more even without replacing it with type.
- **Sums:** write `12 × 4 =` and the answer appears, if this is on in Settings.

Under **Settings › Pen & touch** you choose whether fingers may draw and how the ink feels. **Pen buttons & pressure** shows live what your pen sends, and lets you give its buttons a job. More about pens is in [PEN.md](PEN.md).

## Pages and paper

The **page+** button adds a page. Templates cover lined, squared and dotted paper, music, planners, engineering and more, 162 in all. Size, colour and direction can differ from page to page.

The panel at the left shows thumbnails, outline and bookmarks. Drag thumbnails to change the order.

NoteTypeSys keeps earlier states of a page and of the whole notebook by itself. Press Ctrl+K and type "history" or "version" to look at one and bring it back.

## PDFs

Under **More › View** you choose one page, two pages, or a book, whose cover lies alone on the right. **Continuous** scrolls through them, **By page** shows one page or spread at a time, fitted into the window. Turn pages with the wheel, a swipe, the arrow keys, or Page Up and Page Down, which pedals for musicians send as well. The leaf turns over like paper; pull it with a finger to look at what comes next, and let go early to stay.

A PDF opens as a notebook: write on it, mark text, fill in forms, follow links. Two documents can stand side by side, and a second window can show another page.

**Redact** removes what lies underneath, not only from view. Earlier versions in the history of the notebook, backups and other copies of the PDF still have it. **Flatten** makes your notes a fixed part of the page.

Combining, converting, numbering and the rest have [their own page](PDF_TOOLS.md).

In the markup list, **Export XFDF** and **Import XFDF** exchange supported annotations and replies. Invalid annotation geometry or reply references are refused without changing the notebook. Nested replies are kept as one thread; interoperability with other PDF readers still needs checking.

## Text documents

A text document has the ribbon you know from Word: Home, Insert, Design, Layout, References, Mailings, Review and View. It opens and saves `.docx`.

- **References:** page-numbered table of contents, real Word endnotes and footnotes, citations with auto-updating bibliography, renumbered captions and table of figures, live cross-references, index
- **Layout:** first-line and hanging indents (sliders, split ruler handles, `Ctrl+T`), three-zone tab-delimited headers and footers, and page number formats (`1`, `i`, `I`, `a`, `A`) with custom starting page
- **Review:** spelling, thesaurus, comments, tracked changes with Accept/Reject/Previous/Next buttons on the ribbon, comparing two versions, reading aloud
- **Mailings:** letters, envelopes, labels and `.csv`/`.xlsx` recipient import for a list of people

**Selecting:** drag over several paragraphs, or hold Shift and use the arrows. Ctrl+A takes the whole document. Copy, cut, format or type over it.

**Tables:** drag over several cells, then right-click to colour, join, split, sort, or insert and delete rows and columns. **Text to table** makes a table of chosen lines.

**Text boxes and shapes:** **Insert › Shapes**. Drag one to move it, drag the dot at its corner to change its size, right-click for colours, to put it behind the text, or to delete it.

**Pictures:** click one to crop it, turn it, make it lighter or black and white, and to choose how text flows around it.

**My Styles** keeps how a paragraph looks under a name. **My Texts** keeps paragraphs, such as a letterhead, for every document. **More effects** has six underlines, double strikethrough, all capitals and hidden text. The word count tells how easy the text is to read.

The font list has every font of Windows, each in its own letters. Pictures can be pasted or dropped. PDFs keep the real fonts, and their text can be searched and copied.

**Several cursors:** Ctrl+D takes the next same word along, Ctrl+Shift+L all of them, Alt+click sets one more. **Vim keys** are under Settings › Editing.

**Passwords:** a Word file that has one asks for it when you open it. **Word with a password** in the export list saves one. The older lock of Word 2007 cannot be opened.

Very elaborate Word layouts can look different after opening. Check them before you save over the original, or save a copy.

## Portable copy

Unpack `NoteTypeSys-…-portable.zip` anywhere, such as a USB stick, and start `NoteTypeSys.exe`. The file `portable.txt` beside it keeps notebooks, settings and downloaded models in the `Data` folder there. Move or copy the whole folder and they go with it. Close NoteTypeSys first. New versions put themselves in when you close it, and `Data` stays.

## Updates

NoteTypeSys looks for a new version once a day, checks what it downloads and installs it when you close the app. Windows asks for permission first; if you say no, it does not ask again for that version. To look at once, or to turn **Automatic updates** off, go to Settings › Storage & speed.

## Recording and dictation

**Recording** saves sound in the notebook. While you write, the ink remembers when it was written: Alt-click a word to hear that moment.

The recording editor can cut, split and join, make voices clearer and tell speakers apart. A transcript can become notes. **Podcast** reads your notes aloud into a sound file.

**Dictation** (Ctrl+Shift+M) types what you say. Choose a model under Settings › Dictation:

| Model | Languages | |
| :--- | :--- | :--- |
| Parakeet | 25 European | Largest download, about 660 MB |
| Whisper Small | 99 | |
| Whisper Base | 99 | Makes more mistakes |
| TinyASR | 75 | Smallest, about 40 MB for each group of languages |

TinyASR takes the group that knows the language chosen under **Language**, or the app's own language while that says Automatic. Its models are downloaded only when you choose it.

Without a model, the speech recognition of Windows is used. Sound is never uploaded by NoteTypeSys.

## Text recognition

Recognition makes handwriting and scans searchable, and turns them into text or formulas. Settings › Editing › Handwriting has five packs to download as you need them: Print, more scripts, Handwriting, Formulas and Photos. Without them, the recognition of Windows does what it can.

- Lasso handwriting, then convert it to text or a formula.
- Ctrl+Alt+S reads text or a formula from anywhere on the screen.
- Check important results. Untidy handwriting is read less reliably than print.

## Studying

- **Cards:** write `Question :: Answer` in a Knowledge page, or have cards made from your notes. Study shows each one again when you are about to forget it.
- **Timetable:** put your week in once, also with two different weeks. The notebook of a lesson is one click away when it begins.
- **Exams:** say when it is and what it is about, and get a plan for every day until then. It changes by itself when a day goes differently.
- **Grades** shows your averages and the mark you still need. **Study time** counts the time in the notebooks of each subject.
- **Habits:** tick them off every day, on some days or a few times a week. Days off do not break a streak, and a reminder comes only while a habit is still open.
- **Look up** has the periodic table and a formula booklet for maths, physics, statistics and chemistry. See [Looking things up](#looking-things-up).
- **Anki:** packages (`.apkg`) go in and out, with pictures, sets and schedule.
- **Quiz, summary, tasks:** made from the sentences in your notes. No chatbot is involved, and nothing is invented.
- **Exam mode** (Ctrl+Shift+E) hides aids and shows the time.
- **Focus Flight** is a timer in the shape of a journey. Choose how long you want to work, and it finds a place that is as far away. Sessions over an hour stop for a five-minute break on the way. The logbook keeps every flight, with a stamp for each place.
- **Calculator** (Ctrl+Shift+U) floats over your page. **Sci** has the scientific keys. In **Notes** you write lines such as `rent = 850`, `15% of 60`, `5 km in miles` or `total`, and each answer stands beside its line. **Units** converts, currencies too once you download the daily rates. One click puts an answer on the page.
- **Course to calendar** finds the dates in a syllabus. **Notes from a video** turns a transcript into a page.

## Looking things up

The **book button** at the top right of an open document, PDF, notebook or canvas opens the periodic table and the formula booklet in a window of its own. Drag it aside and go on working; **Close** or the same button puts it away. The same pages are in Study, under **Look up**.

- **Periodic table:** a physics view (state at room temperature) and a chemistry view (kind of element, radii). **Every detail** writes everything into the cells. Point at an element for its names, the Latin one too.
- **Formula booklet:** choose a subject, or search. A click copies a formula as LaTeX.

## Working together

**Share › Edit Together** shows a code. On the other computer, choose **New › Join a Shared Notebook** and type it. Both must be in the same local network. Every change is encrypted, and undo only takes back your own.

If Windows Firewall asks, allow NoteTypeSys in private networks.

**Presentation Mode** shows the page on a second screen without your tools.

## Export

For notebooks:

| Choice | Good for |
| :--- | :--- |
| PDF | Printing and sharing. Can have a password |
| PNG, JPEG, TIFF | Pictures of pages |
| SVG | Drawings to edit in Figma or Inkscape |
| Reviews | Your highlights and comments as a list |
| Plain files | Everything, readable without NoteTypeSys |
| Xournal++ | Going on writing in Xournal++ |
| NoteTypeSys | Another computer with NoteTypeSys |

Text documents are saved as Word, tagged PDF (with structure for screen readers), **PDF/A for archiving (.pdf)**, EPUB, Markdown or plain text. PDF export runs in the background and writes beside the old file before swapping it in. Checking PDF/A files in external validators and on a real Windows PC is still pending. To get text out of handwriting, convert it first, as described under [Text recognition](#text-recognition).

## Passwords

Add lock in the menu of a notebook encrypts it. Under **Settings › Privacy** you choose the password and how soon notebooks lock again.

**Open them with Windows Hello** uses your face, finger or PIN in place of the password on this computer. The password stays valid.

> **Nobody can recover a password that you forget.** Write it down somewhere safe.

A PDF export can have its own password, with limits for printing, copying and changing. Not every PDF reader respects those limits. When importing a protected PDF as a notebook, the password sheet asks before making an unlocked copy. The original PDF is unchanged. Use Add lock if you want to protect the new notebook.

## Backups

**Settings › Sync & backup** writes one ZIP with all notebooks and folders, by hand or by itself. Keep a copy on another disk. **Restore from a backup** shows what is inside before anything is replaced.

Cloud sync is not a backup: what you delete is deleted there too.

## Appearance

Light, dark or like Windows, with any accent colour. The interface can be 85 to 200 % large. **Liquid Glass**, under Look & feel, turns bars and menus into glass. **Low power** switches off glass, blur and most motion. **Matrix trail in documents** switches the falling letters behind the library on or off.

**Easier to read (dyslexia)**, under Text, changes to letters that are hard to mix up.

Under Editing, **With Windows** lets NoteTypeSys remind you of events and tasks while it is closed, from a small icon next to the clock, and open when Windows starts. Both are off at first.

**App language** offers twenty languages. Without a choice, NoteTypeSys takes the one of Windows, or English.

**Gallery** has page templates, papers, plugins and styles to add with a click. Some come with the app. More are fetched from GitHub when you ask for them.

NoteBro, the little helper, follows your accent colour.

## Shortcuts

**Keys** at the bottom left shows them all and lets you change them. This is how they start out:

| Key | Does |
| :--- | :--- |
| Ctrl+K | Search and commands |
| Ctrl+, | Settings |
| Ctrl+/ | Help |
| Ctrl+S | Save now |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+Alt+Z | Undo on this page only |
| Ctrl+F | Find |
| Ctrl+G | Go to page |
| Ctrl+Tab, Ctrl+W | Next tab, close tab |
| P, H, E | Pen, highlighter, eraser |
| L, T, S | Lasso, text box, shapes |
| X | Snip |
| N | Scratchpad |
| Ctrl+Shift+N | Quick note |
| Ctrl+Shift+M | Dictation |
| Ctrl+Shift+T | Translate (sends the text to MyMemory) |
| Ctrl+Shift+D | Look up a word |
| Ctrl+Alt+S | Read text from the screen |
| Ctrl+Shift+U | Calculator |
| Ctrl+Shift+E | Exam mode |
| Space, Enter, F2, Del | Preview, open, rename, delete what is chosen |
| Ctrl+D | Duplicate what is chosen |
| F11 | Full screen |
