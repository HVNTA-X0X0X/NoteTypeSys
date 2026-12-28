# Knowledge

Pages, databases, a calendar, study cards, boards, canvases and a graph, all on your computer.

![A Knowledge page](images/knowledge.png)

## Pages

A page is made of blocks. Type `/` on an empty line to choose one of 26 kinds, from headings and tables to equations, code and live searches. Markdown works while you type: `# `, `- `, `1. `, `[] `, `> `, `---` and `$$`.

- **Move:** drag a block by its handle. Tab and Shift+Tab move it in and out, with everything inside it.
- **Link:** type `[[` and the name of a page. If there is none, it is made. The linked page shows where it is mentioned.
- **Tag:** type `#`. Properties such as status or date stand under the title.
- **Reuse:** a synced block is the same on every page. An embedded page shows another page in place.
- **Handwriting:** type `/hand`. The drawing is kept as a picture that other apps show too. Double-click to change it.
- **Templates:** give a page the tag `#template`. A page made from it fills in `{{date}}`, `{{title}}`, `{{week}}`, `{{subject}}` and more.
- **Your own style:** **Edit my style sheet** (Ctrl+K) opens a small `knowledge.css` for the colours and sizes of text and headings.
- **Exact links:** a passage of a PDF, a handwritten line or a moment of a recording has **Copy link**. Paste it into a page.
- **Several cursors:** Ctrl+D takes the next same word along, Ctrl+Shift+L all of them, and Alt+click sets one more. Vim keys can be turned on in Settings.
- **Go back:** each page has comments and a history.

## Journal

One page for each day. NoteTypeSys can open there when it starts, and can put the time in front of every new line.

## Databases

Nine views of the same rows: Table, Board, Timeline, Calendar, Gallery, List, Chart, Form and Feed. Every saved view has its own filters, sorting and grouping.

- 19 kinds of property, among them relations between databases, rollups, formulas, ratings and progress
- Sums and averages below a column, and simple automations
- Every row is a page of its own
- A database can also show all pages with a certain tag

## Live searches

A search block keeps itself up to date. `tag:bio in:"Year 1" status:done -draft` lists pages, and `task:open` lists to-dos.

| Write | Finds |
| :--- | :--- |
| `tag:bio` | Pages with this tag |
| `in:"Year 1"` | Pages below this page |
| `task:open`, `task:done`, `task:any` | To-dos |
| `"exact words"` | Exactly these words |
| `-draft` | Leaves out what contains this |
| `sort:title limit:20` | Order and number |

## Study cards

A line `Question :: Answer` is a study card. **Review** shows the ones that are due.

## Calendar

Day, week, month and year. Drag to make an event, or type it: "Lunch with Alex tomorrow 1-2pm at Cafe Rio". Events can repeat and remind you. Tasks and database dates appear too.

**Connect a calendar account** keeps the calendar in step with a server that speaks CalDAV, such as Nextcloud, iCloud or Fastmail. Use an app password if your provider has them.

You can subscribe to a calendar's link, which is read and never written, and import or export `.ics` files.

## Boards, canvas and graph

- **Boards** collect to-dos, notes and pictures as tiles.
- **Canvas** is an endless surface for cards, pages and connections.
- **Graph** shows how pages are linked.

## Saving web pages

Paste an address into **Save a web page**. The readable part and its pictures are stored on your computer. You can also look for a copy in public archives (archive.is, Wayback Machine) or save one there.

A page that needs a sign-in has to be saved in the browser first, then imported.

## A folder of Markdown files

Under **Settings › Sync & backup** you can keep Knowledge as a folder of Markdown files. Changes go both ways, so another editor can work in it. If both sides changed the same page, both versions are kept. Nothing is erased: deleted files move to `.trash` in that folder.

The rest of the library can be in the same place: **Settings › Storage & speed › Folder for everything** moves notebooks, documents, PDFs and settings into the vault as well, and nothing stays in Documents.

An Obsidian vault can be used this way by both programs:

- Everything whose name starts with a dot, such as `.obsidian`, is neither read nor written nor watched. Another program can change it at any time.
- **Dataview:** a `dataview` block shows its list, table, tasks or calendar inside the page. **Bases:** a `base` block or a `.base` file shows its views. Both are only read. `dataviewjs` is a program, so it is not run.
- Files of other kinds stay as they are. Pictures and attachments that a page uses are copied into the app, and the originals are left alone.
- When you edit a page, only what you changed is written into its file. The rest stays as it was, with Dataview blocks, comments and footnotes.
- Pages, databases and the canvas you already have in Knowledge are added to the folder. If a file that is not from NoteTypeSys already has the name of one of them, it stays and ours gets a number, such as `Canvas 2.canvas`.
- Files of more than 8 MB and folders with more than 50,000 files are not read.

If a cloud keeps the folder, make its files available offline. Avoid editing the same page on two devices before both have caught up: each program can only keep both versions of what it has seen.

## Bring in and take out

| Format | In | Out |
| :--- | :---: | :---: |
| Notion export (ZIP) | Yes | |
| Obsidian folder, with Dataview and Bases | Yes | As a Markdown folder |
| Word, PowerPoint, Excel, PDF, EPUB, mail, web pages, Jupyter | As pages | |
| Mails (`.eml`), Evernote (`.enex`) | As pages, with files | |
| CSV | As a database | |
| Website | | A folder of finished pages with a search. Nothing is uploaded |
| `.ics` | Yes | Yes |

## Coming from Notion or Obsidian

It is made to feel familiar, but it is not the same program:

- Dataview queries, Bases and canvas files work. Other Obsidian plugins do not run here; what they wrote stays in the file.
- Only pictures and files that are part of the export or folder come along.
- Notion's automations, permissions and comments are not taken over.
- Several people can edit a notebook together, but not a Knowledge page.
