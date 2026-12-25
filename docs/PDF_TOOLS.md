# PDF tools

Press Ctrl+K and type "PDF", or choose **PDF tools** in the menu of a page. Drop your files on the window.

The original is never changed: every tool writes a new file. Everything happens on your computer.

![The PDF tools](images/pdf-tools.png)

## Combine

Puts several PDFs into one. For each file you can choose pages such as `1-3, 7` and turn them.

**Front and back sides:** for scanners that read one side at a time. Scan all fronts, turn the pile over, scan all backs. Combine puts them in turn, also when the backs came out last page first.

## Split

One file for every page, for every few pages, or for the ranges you type.

## Compress

Makes pictures in the PDF smaller. Text stays sharp. If the file cannot get smaller, it tells you.

## Pages

| Tool | What it does |
| :--- | :--- |
| Numbers and text | Writes into any of six places at the top and bottom. `{page}`, `{pages}`, `{date}` and `{file}` are filled in |
| Room for notes | Adds empty, lined, squared or dotted space beside or below the page |
| Pages per sheet | Several pages on one sheet, with or without frames |
| Booklet | Orders the pages so that you can print on both sides, fold and staple |

New text is written over the page. If the PDF has page numbers already, choose another place.

## Convert

| Tool | What it does |
| :--- | :--- |
| PDF to Word | Headings, paragraphs, lists, tables, links and pictures become a `.docx` you can edit |
| PDF to search | Reads a scan and lays invisible text over it, so you can find and copy words. The page looks the same |

What to expect of PDF to Word:

- Lines and pages break in other places than in the PDF.
- Two columns become one, in reading order.
- Drawings and charts become pictures.
- A scan becomes a picture of each page. Use PDF to search if you want its text.

PDF to search needs the recognition pack **Print** from Settings, or uses the recognition of Windows.

## Clean

Shows what the file says about itself, such as author and program, and removes it. Hidden data in photos goes too.

This does not black out anything on the page. To remove words, open the PDF in NoteTypeSys and use **Redact**.

## Sign

Signs the file with a certificate, so that readers can tell who signed and whether anything changed since. Use a `.pfx` or `.p12` file, or a certificate that Windows makes for you. Your private key stays with Windows.

Other people's PDF readers call a certificate you made yourself "unknown" until they trust it. For contracts, use one from a recognised provider.

To only draw your signature on the page, write it with the pen.

## Passwords

PDF export in NoteTypeSys can protect a file with AES-256. A file that needs a password must be opened with it before a tool can work on it.
