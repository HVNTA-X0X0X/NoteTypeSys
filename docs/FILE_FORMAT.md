# The `.notesysnote` format

One notebook is one file. It holds named entries, like a ZIP, and carries checksums, so damage is noticed. This page is enough to write a reader; the app's own is `src/model/nsn.rs`.

All numbers are little endian.

## Layout

| Offset | Size | Content |
| ---: | ---: | :--- |
| 0 | 8 | `NSYSNOTE` |
| 8 | 2 | Version: `0x0100`, or `0x0200` for the compact form |
| 10 | 2 | Flags: bit 0 deflate, bit 1 LZX |
| 12 | | Records |
| end − 33 | 1 | `0xFF`, the end of the records |
| end − 32 | 32 | SHA-256 of everything before it |

**Record 1, an entry**

| Size | Content |
| ---: | :--- |
| 1 | `1` |
| 1 | How it is stored: 0 as it is, 1 deflate, 2 LZX with a 64 KiB window |
| 2 | Length of the name |
| | Name, UTF-8 |
| 4 | Length before compression |
| 4 | Length as stored |
| 4 | CRC-32 before compression |
| | Data |

**Record 2, the same content once more** (compact form only)

| Size | Content |
| ---: | :--- |
| 1 | `2` |
| 2 | Length of the name, then the name |
| 2 | Length of the target's name, then the name of an earlier entry with this content |

A reader should check the SHA-256 first, refuse unknown versions, and limit how much it unpacks.

## Entries

| Name | Content |
| :--- | :--- |
| `manifest.json` | Title, order of pages, settings, list of attachments |
| `pages/<id>.json` | One page: paper, text boxes, shapes, pictures, links |
| `pages/<id>.ink` | The strokes of that page |
| `thumbnails/<id>.png` | A small picture of the first page |
| others | Pictures, PDFs and recordings, under the names in the manifest |

Ink is stored as `NSINK2`: position, pressure, tilt and time are written one after the other as small differences. Positions have steps of 1/128 mm and pressure has 4096 levels.

Some fields of text documents (`word_data` in the manifest):

| Field | Content |
| :--- | :--- |
| `blocks` | Paragraphs, tables, pictures and the rest, in their order |
| `looks` in a table | Colour and alignment of single cells. A table without it looks as its style says |
| `fx` in the look of letters | Bits: 1 all capitals, 2 double strikethrough, 4 hidden, 0x70 the kind of underline |
| `own_styles` | Styles made in this document |
| `about` | Author, subject, keywords and remarks |

A picture that was drawn as a molecule carries `molecule`, its atoms and bonds as text, so that it can be edited again. Readers can ignore it and show the picture.

Unknown JSON fields should be kept when a file is saved again.

## Locked notebooks

A notebook with a password is wrapped as a whole. Nothing about its content can be read, not even the title of a page.

| Size | Content |
| ---: | :--- |
| 8 | `NSLOCK01` |
| 4, 4, 4 | Argon2id: memory in KiB, rounds, lanes |
| 16 | Salt |
| 12 | Nonce, new for every save |
| | ChaCha20-Poly1305 of the whole notebook |

The fields before the nonce are authenticated too, so nobody can weaken them unnoticed.

## The older `.notes`

Earlier versions wrote a ZIP that also starts with `manifest.json`. NoteTypeSys still opens it, and saves it in the new format.

## In the folder

Each notebook is `<its name>.notesysnote` below `notebooks`, in folders with the names they have in the library. The id inside the file is what counts, so files may be renamed and moved at any time.

## Without NoteTypeSys

**Export › Plain files**, or `notesys --export notes.notesysnote notes.md`, writes Markdown, an SVG of every page and all attachments.
