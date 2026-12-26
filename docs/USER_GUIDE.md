# User guide

Press **Ctrl+K** whenever you are looking for something. It finds notes, settings and commands, and it looks inside notebooks, PDFs, recognised handwriting, Knowledge pages, tasks, events and cards. A hit opens the page it is on.

- [Library](#library) · [Writing](#writing) · [Pages and paper](#pages-and-paper) · [PDFs](#pdfs) · [Text documents](#text-documents)
- [Recording and dictation](#recording-and-dictation) · [Text recognition](#text-recognition) · [Studying](#studying) · [Working together](#working-together)
- [Export](#export) · [Passwords](#passwords) · [Backups](#backups) · [Appearance](#appearance) · [All shortcuts](#shortcuts)

## Library

The library holds notebooks, PDFs and text documents. **New** makes one. To import, drop files or a whole folder on the window.

- Folders can lie inside folders and have a colour. Drag a document onto a folder to move it.
- The filters show all, documents, folders, PDFs or starred.
- Deleted documents go to the trash first. Deleting them there is final.
- Workspaces, under Settings, keep separate collections such as school and work.

Everything is saved while you work, in `Documents\NoteTypeSys`.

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
| Tape | Covers an answer. Tap to look underneath |
| Ruler | Lines drawn along it are straight. A protractor measures angles |

- **Undo:** Ctrl+Z, or tap with two fingers. Three fingers redo.
- **Zoom:** pinch, or Ctrl with the mouse wheel.
- **Beautify** makes handwriting more even without replacing it with type.
- **Sums:** write `12 × 4 =` and the answer appears, if this is on in Settings.

Under **Settings › Stylus** you choose whether fingers may draw and how the ink feels. **Pen buttons & pressure** shows live what your pen sends, and lets you give its buttons a job. More about pens is in [PEN.md](PEN.md).

## Pages and paper

The **page+** button adds a page. Templates cover lined, squared and dotted paper, music, planners, engineering and more, 161 in all. Size, colour and direction can differ from page to page.

The panel at the left shows thumbnails, outline and bookmarks. Drag thumbnails to change the order.

NoteTypeSys keeps earlier states of a page and of the whole notebook by itself. Press Ctrl+K and type "history" or "version" to look at one and bring it back.

## PDFs

Under **More › View** you choose one page, two pages, or a book, whose cover lies alone on the right. **Continuous** scrolls through them, **By page** shows one page or spread at a time, fitted into the window. Turn pages with the wheel, a swipe, the arrow keys, or Page Up and Page Down, which pedals for musicians send as well. The leaf turns over like paper; pull it with a finger to look at what comes next, and let go early to stay.

A PDF opens as a notebook: write on it, mark text, fill in forms, follow links. Two documents can stand side by side, and a second window can show another page.

**Redact** removes what lies underneath, not only from view. **Flatten** makes your notes a fixed part of the page.

Combining, converting, numbering and the rest have [their own page](PDF_TOOLS.md).

## Text documents

A text document has the ribbon you know from Word: Home, Insert, Design, Layout, References, Mailings, Review and View. It opens and saves `.docx`.

- **References:** contents, footnotes, endnotes, citations with a source list, captions, index
- **Review:** spelling, comments, tracked changes, comparing two versions, reading aloud
- **Mailings:** letters, envelopes and labels for a list of people

Very elaborate Word layouts can look different after opening. Check them before you save over the original, or save a copy.

## Recording and dictation

**Recording** saves sound in the notebook. While you write, the ink remembers when it was written: Alt-click a word to hear that moment.

The recording editor can cut, split and join, make voices clearer and tell speakers apart. A transcript can become notes. **Podcast** reads your notes aloud into a sound file.

**Dictation** (Ctrl+Shift+M) types what you say. Choose a model under Settings › Dictation:

| Model | Languages | |
| :--- | :--- | :--- |
| Parakeet | 25 European | Largest download, about 660 MB |
| Whisper Small | 99 | |
| Whisper Base | 99 | Smallest, makes more mistakes |

Without a model, the speech recognition of Windows is used. Sound is never uploaded by NoteTypeSys.

## Text recognition

Recognition makes handwriting and scans searchable, and turns them into text or formulas. Settings › Handwriting has five packs to download as you need them: Print, more scripts, Handwriting, Formulas and Photos. Without them, the recognition of Windows does what it can.

- Lasso handwriting, then convert it to text or a formula.
- Ctrl+Alt+S reads text or a formula from anywhere on the screen.
- Check important results. Untidy handwriting is read less reliably than print.

## Studying

- **Cards:** write `Question :: Answer` in a Knowledge page, or have cards made from your notes. Study shows each one again when you are about to forget it.
- **Quiz, summary, tasks:** made from the sentences in your notes. No chatbot is involved, and nothing is invented.
- **Exam mode** (Ctrl+Shift+E) hides aids and shows the time.
- **Focus Flight** is a timer in the shape of a journey. Choose how long you want to work, and it finds a place that is as far away. Sessions over an hour stop for a five-minute break on the way. The logbook keeps every flight, with a stamp for each place.
- **Calculator** (Ctrl+Shift+U) floats over your page. **Sci** has the scientific keys. In **Notes** you write lines such as `rent = 850`, `15% of 60`, `5 km in miles` or `total`, and each answer stands beside its line. **Units** converts, currencies too once you download the daily rates. One click puts an answer on the page.
- **Course to calendar** finds the dates in a syllabus. **Notes from a video** turns a transcript into a page.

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

Text documents are saved as Word, PDF, EPUB, Markdown or plain text. To get text out of handwriting, convert it first, as described under [Text recognition](#text-recognition).

## Passwords

Add lock in the menu of a notebook encrypts it. Under **Settings › Privacy** you choose the password and how soon notebooks lock again.

> **Nobody can recover a password that you forget.** Write it down somewhere safe.

A PDF export can have its own password, with limits for printing, copying and changing. Not every PDF reader respects those limits.

## Backups

**Settings › Backup** writes one ZIP with all notebooks and folders, by hand or by itself. Keep a copy on another disk. **Restore from a backup** shows what is inside before anything is replaced.

Cloud sync is not a backup: what you delete is deleted there too.

## Appearance

Light, dark or like Windows, with any accent colour. The interface can be 85 to 200 % large. **Liquid Glass**, under Look & feel, turns bars and menus into glass. **Low power** switches off glass, blur and most motion.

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
| F11 | Full screen |
