# PDF tools

Press Ctrl+K and type "PDF", or choose **PDF tools** in the menu of a page. Drop your files on the window.

The original is never changed: every tool writes a new file. Everything happens on your computer.

![The PDF tools](images/pdf-tools.png)

## Combine

Puts PDFs, pictures, plain text, Markdown and Word (`.docx`) files into one PDF. For each file you can choose pages such as `1-3, 7` and turn them.

**Front and back sides:** for scanners that read one side at a time. Scan all fronts, turn the pile over, scan all backs. Combine puts them in turn, also when the backs came out last page first.

## Split

One file for every page, for every few pages, or for the ranges you type.

## Compress

Makes pictures in the PDF smaller. Text stays sharp. If the file cannot get smaller, it tells you.

## Pages

| Tool | What it does |
| :--- | :--- |
| Numbers and text | Writes into any of six places at the top and bottom. `{page}`, `{pages}`, `{date}` and `{file}` are filled in. Includes a Bates prefix preset for zero-padded evidence numbers |
| Watermark | Places light diagonal or straight text behind or over the chosen pages, with angle, opacity, size and page range |
| Page labels | Sets how page numbers appear in PDF readers, such as `i`, `ii`, `A-1` or `1` |
| Attachments | Lists, attaches (up to 64 MB per file), extracts and removes embedded files |
| Straighten scans | Detects tilted scanned pages (5–20°) and rotates them straight in the background. Straight pages are kept unchanged |
| Room for notes | Adds empty, lined, squared or dotted space beside or below the page |
| Pages per sheet | Several pages on one sheet, with or without frames |
| Booklet | Orders the pages so that you can print on both sides, fold and staple |

New text is written over the page unless **Behind page content** is on for a watermark. If the PDF has page numbers already, choose another place.

## Convert

| Tool | What it does |
| :--- | :--- |
| PDF to Word | Headings, paragraphs, lists, tables, links and pictures become a `.docx` you can edit |
| PDF to text document | The same, opened straight as a new text document. Also in a text document's File tab (**Edit a PDF as text…**) and for an open PDF notebook. Takes files with a password |
| PDF to search | Reads a scan and lays invisible text over it, so you can find and copy words. The page looks the same |

What to expect of PDF to Word and PDF to text document:

- Lines and pages break in other places than in the PDF.
- Two columns become one, in reading order.
- Drawings and charts become pictures.
- A scan becomes a picture of each page. Use PDF to search if you want its text; PDF to text document offers that first.

PDF to search needs the recognition pack **Print** from Settings, or uses the recognition of Windows.

## Clean

Shows what the file says about itself, such as author and program, and removes it. Hidden data in photos goes too.

This does not black out anything on the page. To remove words, open the PDF in NoteTypeSys and use **Redact**.

## Sign

Signs the file with a certificate, so that readers can tell who signed and whether anything changed since. Use a `.pfx` or `.p12` file (up to 16 MB), or a certificate that Windows makes for you. Your private key stays with Windows.

Other people's PDF readers call a certificate you made yourself "unknown" until they trust it. For contracts, use one from a recognised provider.

To only draw your signature on the page, write it with the pen.

## Forms, Fill and sign, and Pictures

For an open PDF, the tools sheet covers **Fill** (edit text, checkbox, dropdown and inherited values, with Unicode support), **Add field** (create text, checkbox, dropdown or signature fields, or detect blank fields in the background), **Fill and sign** (stamp text, checkmarks, crosses, rubber stamps such as Approved, Draft, Confidential, Reviewed, Final or Custom, and handwritten or typed signatures), **Pictures** (extract, replace or remove embedded images in the background), and **Passwords**.

## Comments, text editing, printing and Save a copy

- **Interoperable comments:** exported PDFs include review status, reply threads and sticky notes; importing a PDF restores supported markup annotations, threads and status. The markup panel adds kind/author filters, inline note editing, **Export XFDF** / **Import XFDF**, and **Summary PDF…**.
- **Save a copy of the PDF…** exports all pages with notes, highlights, replies, ink and redactions written beside the old file before swapping in.
- **Edit PDF Text:** select text on the PDF to adjust font size, bold, italic and ink colour, or click an existing edit to update or remove it.
- **Scan review:** the markup sidebar lists uncertain OCR lines for confirmation or inline correction, with an amber highlight toggle on the page.
- **Print options…:** choose page range, odd/even pages, reverse order, copies (up to 99), collation and target printer before sending to Windows.

## Passwords and damaged files

PDF export in NoteTypeSys can protect a file with AES-256. Password-protected PDFs can be unlocked inline in PDF tools when adding files. Damaged PDFs with broken cross-reference tables go through a bounded salvage reader before returning a plain error message.

When importing a protected PDF as a notebook, enter the password in the import sheet. The sheet tells you that the new notebook will not be password protected. The original PDF stays unchanged. To protect the new notebook, use Add lock in its menu.

These tools are tested under Linux and Wine; clicking through them on a real Windows PC is still pending.
