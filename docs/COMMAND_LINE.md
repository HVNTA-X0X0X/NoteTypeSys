# Command line

These commands do their work and end, without opening a window. Notebooks can be `.notesysnote` or `.notes`.

## Export a notebook

```powershell
notesys --export lecture.notesysnote lecture.pdf
```

The ending picks the format: `.pdf`, `.png`, `.svg`, `.xopp` or `.md`. Several pictures are numbered. Markdown comes with a folder of drawings and attachments.

| Option | |
| :--- | :--- |
| `--pages 1-3,7` | Only these pages |
| `--width 1600` | Width of PNG pages in pixels |
| `--dpi 300` | Or their resolution. 150 if you say nothing |
| `--one-per-layer` | Repeats each page, adding one layer each time (PDF, PNG, SVG) |
| `--no-background` | Without the paper (PDF, PNG) |
| `--no-annotations` | Without anything written or drawn (PDF, PNG) |

## Look into notebooks

```powershell
notesys --inspect lecture.notesysnote
```

```powershell
notesys --search "heat engine" lecture.notesysnote physics.notesysnote
```

`--search` prints every line with these words and its page.

## Convert files

```powershell
notesys --markdown report.docx slides.pptx
```

```powershell
notesys --word paper.pdf
```

```powershell
notesys --searchable scan.pdf
```

Each writes a new file beside the original. `--markdown` reads Word, PowerPoint, Excel, PDF, EPUB, Outlook mail, web pages, feeds, Jupyter notebooks, CSV, JSON and ZIPs of them.

## Others

- `notesys --quick-capture` opens the window for a quick note.
- `notesys --safe` starts without plugins and with the normal look, if one of them causes trouble.
- `notesys --help` prints this in short.

## A second copy of the library

`notesys-syncd` is a small separate program that keeps two folders in step.

```powershell
notesys-syncd --local "D:\Notes" --remote "E:\Notes copy" --interval 30
```

`--once` does it once and ends. `--account NAME` keeps several apart.

## Environment variables

| Variable | |
| :--- | :--- |
| `NOTESYS_DATA_DIR` | Folder for everything the app saves, for example on a USB stick. It wins over the folder chosen in Settings |
| `NOTESYS_LANG` | Interface language, such as `de-CH` |
| `NOTESYS_LOG` | `off`, `error`, `warn`, `info` or `debug` |
| `NOTESYS_LOW_POWER` | `1` saves power |
| `NOTESYS_OCR_MODEL_DIR` | Folder with recognition models |
| `NOTESYS_STT_MODEL_DIR` | Folder with dictation models |
| `NOTESYS_VLM_ENDPOINT` | Address of your own PaddleOCR-VL server. Page pictures are sent there |
