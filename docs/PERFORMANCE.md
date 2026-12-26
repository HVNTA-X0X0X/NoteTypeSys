# Speed

## What keeps it fast

- Nothing is drawn while nothing changes.
- Finished ink is kept on the graphics card. Zooming draws it anew only when it would look blurred.
- PDF pages are drawn in the background, the visible ones first. Zoomed in, only the part on the screen is drawn, at full sharpness.
- Only changed pages are written when a notebook is saved.
- Large models are loaded when needed and removed from memory afterwards.

## If it is slow

**Low power** in Settings switches off glass, blur and most motion. On computers with one or two logical cores it is on from the start.

## Results

Version 0.7.0, release build, 26 December 2026. The machine was a cloud server with 4 virtual cores (Intel Xeon, 2.1 GHz) and 15 GB of memory, and the app ran under Wine. "Usual" is the median. "95 % under" is the time that only one frame in twenty exceeds.

| Time for one frame | Usual | 95 % under | Slowest |
| :--- | ---: | ---: | ---: |
| Page with 5,000 strokes, nothing happening | 1.01 ms | 1.18 ms | 1.22 ms |
| Writing on that page | 1.04 ms | 1.50 ms | 3.21 ms |
| Lifting the pen on that page | 2.28 ms | 3.23 ms | 3.28 ms |
| Scrolling fast through 100 pages, 80,000 strokes | 1.12 ms | 13.91 ms | 28.97 ms |
| Zooming the same notebook from 40 to 300 % | 1.29 ms | 14.52 ms | 41.57 ms |
| Turning pages in a book, 2,000 strokes on each page | 2.48 ms | 9.32 ms | 47.68 ms |
| Writing while 60 pages (33 MB) are saved | 1.07 ms | 1.69 ms | 15.23 ms |

A 60 Hz screen allows 16.7 ms for a frame, a 120 Hz screen 8.3 ms.

| Notebook | Size | Open | First save | Save after one more stroke |
| :--- | ---: | ---: | ---: | ---: |
| 20 pages with 300 strokes each | 14.9 MB | 50 ms | 381 ms | 41 ms |
| 200 pages with 300 strokes each | 82.4 MB | 324 ms | 646 ms | 192 ms |
| 40 pages with 3,000 strokes each | 31.6 MB | 525 ms | 303 ms | 100 ms |

| Searching 300 pages of 3 kB | |
| :--- | ---: |
| A word that occurs once on each page | 0.56 ms |
| A pattern | 0.61 ms |
| Something with very many hits | 21.31 ms |
| Something that is not there | 0.11 ms |

### Documents to Markdown

Compared with [MarkItDown](https://github.com/microsoft/markitdown) 0.1.10 on Python 3.13, on the same machine. Each number is the median of three runs and includes starting the program.

| Files | NoteTypeSys | MarkItDown | |
| :--- | ---: | ---: | ---: |
| 1 Word file | 186 ms | 875 ms | 4.7× |
| 1 PowerPoint file | 179 ms | 849 ms | 4.7× |
| 1 Excel file | 174 ms | 957 ms | 5.5× |
| 1 PDF, 4 pages | 219 ms | 1,281 ms | 5.8× |
| 25 of each, in one go | 1.74 s | 14.10 s | 8.1× |

NoteTypeSys uses all cores, MarkItDown one. The two do not write exactly the same Markdown, and MarkItDown reads some formats that NoteTypeSys does not.

### Text recognition

The accuracy of FusionCore, with its tests and limits, is in [its README](../crates/fusioncore/README.md#how-well-it-reads).

## Where it is slower

Zooming a page with thousands of strokes: one frame in 25 takes longer than the 16.7 ms of a 60 Hz screen, at worst 42 ms on this machine, so zooming such a page can stutter for a moment. Scrolling very fast through many full pages does so in one frame of 32. The first look at a page with 5,000 strokes takes about a second to become fully sharp in the background; you can write meanwhile.

## What is not measured

The work of the graphics card, and the delay between the pen and the screen. The latter needs a real pen and a camera.

## Measure it yourself

```powershell
cargo test --release -p notesys bench_ -- --ignored --nocapture --test-threads=1
```

It runs the real screens with large notebooks. `BENCH_SCALE` set to `0.2` gives a short run. Compare release builds only: a debug build is many times slower.
