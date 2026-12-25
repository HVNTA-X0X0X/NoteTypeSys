# Speed

## What keeps it fast

- Nothing is drawn while nothing changes.
- Finished ink is kept on the graphics card. Zooming draws it anew only when it would look blurred.
- PDF pages are drawn in the background, the visible ones first.
- Only changed pages are written when a notebook is saved.
- Large models are loaded when needed and removed from memory afterwards.

## If it is slow

**Low power** in Settings switches off glass, blur and most motion. On computers with one or two logical cores it is on from the start.

## Results

Version 0.6.5, release build, 25 December 2026. The machine was a cloud server with 4 virtual cores (Intel Xeon, 2.1 GHz) and 15 GB of memory, and the app ran under Wine. "Usual" is the median. "95 % under" is the time that only one frame in twenty exceeds.

| Time for one frame | Usual | 95 % under | Slowest |
| :--- | ---: | ---: | ---: |
| Page with 5,000 strokes, nothing happening | 0.99 ms | 1.24 ms | 1.28 ms |
| Writing on that page | 1.06 ms | 1.55 ms | 3.34 ms |
| Lifting the pen on that page | 2.66 ms | 3.29 ms | 6.22 ms |
| Scrolling fast through 100 pages, 80,000 strokes | 1.08 ms | 12.42 ms | 25.66 ms |
| Zooming the same notebook from 40 to 300 % | 1.30 ms | 20.38 ms | 44.29 ms |
| Writing while 60 pages (33 MB) are saved | 1.00 ms | 1.53 ms | 13.97 ms |

A 60 Hz screen allows 16.7 ms for a frame, a 120 Hz screen 8.3 ms.

| Notebook | Size | Open | First save | Save after one more stroke |
| :--- | ---: | ---: | ---: | ---: |
| 20 pages with 300 strokes each | 14.9 MB | 46 ms | 396 ms | 43 ms |
| 200 pages with 300 strokes each | 82.4 MB | 367 ms | 660 ms | 232 ms |
| 40 pages with 3,000 strokes each | 31.6 MB | 558 ms | 350 ms | 108 ms |

| Searching 300 pages of 3 kB | |
| :--- | ---: |
| A word that occurs once on each page | 1.14 ms |
| A pattern | 0.66 ms |
| Something with very many hits | 26.96 ms |
| Something that is not there | 0.13 ms |

### Documents to Markdown

Compared with [MarkItDown](https://github.com/microsoft/markitdown) 0.1.10 on Python 3.13, on the same machine. Each number is the median of three runs and includes starting the program.

| Files | NoteTypeSys | MarkItDown | |
| :--- | ---: | ---: | ---: |
| 1 Word file | 163 ms | 790 ms | 4.8× |
| 1 PowerPoint file | 167 ms | 782 ms | 4.7× |
| 1 Excel file | 174 ms | 792 ms | 4.6× |
| 1 PDF, 4 pages | 256 ms | 1,270 ms | 5.0× |
| 25 of each, in one go | 1.77 s | 16.24 s | 9.2× |

NoteTypeSys uses all cores, MarkItDown one. The two do not write exactly the same Markdown, and MarkItDown reads some formats that NoteTypeSys does not.

### Text recognition

The accuracy of FusionCore, with its tests and limits, is in [its README](../crates/fusioncore/README.md#how-well-it-reads).

## Where it is slower

Zooming a page with thousands of strokes: until the sharp picture is ready, a frame takes about 18 ms and at worst 44 ms on this machine, so zooming such a page can stutter for a moment. The first look at a page with 5,000 strokes takes about a second to become fully sharp in the background; you can write meanwhile.

## What is not measured

The work of the graphics card, and the delay between the pen and the screen. The latter needs a real pen and a camera.

## Measure it yourself

```powershell
cargo test --release -p notesys bench_ -- --ignored --nocapture --test-threads=1
```

It runs the real screens with large notebooks. `BENCH_SCALE` set to `0.2` gives a short run. Compare release builds only: a debug build is many times slower.
