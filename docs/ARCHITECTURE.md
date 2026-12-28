# Architecture

One Windows program, written in Rust. The window is drawn with egui on wgpu (DirectX 12, or OpenGL if that fails). There is no web view and no server.

## Where things are

| Folder | |
| :--- | :--- |
| `src/main.rs` | Start, window, the loop of every frame |
| `src/cli.rs` | Commands that run without a window |
| `src/model` | Notebooks, ink, files, backup, locks, undoable data |
| `src/engine` | Everything that computes without drawing: PDF, Word, search, study, calendar, glass, speech |
| `src/ui` | Screens and controls |
| `src/ocr` | The app's side of text recognition |
| `src/cloud` | Sync, sign-in, encryption |
| `src/migrate` | GoodNotes and OneNote |
| `src/i18n` | Interface languages |
| `src/demo` | Records demo videos of the real app |

| Crate | |
| :--- | :--- |
| `notesys-core` | Parts of the engine that build without the app |
| `notesys-design-system` | Colours, icons and motion |
| `notesys-renderer` | Ink on the graphics card |
| `notesys-text` | Text layout |
| `notesys-print` | Printing |
| `notesys-setup`, `notesys-pack` | The installer and what goes into it |
| `notesys-shell` | The small library that shows notebooks in File Explorer and gives their text to Windows search. It only reads |
| `fusioncore` | Text recognition ([its own README](../crates/fusioncore/README.md)) |
| `vendor/egui-wgpu`, `vendor/epaint` | egui's renderer and shapes with small changes for glass and corners |
| `vendor/hayro-interpret` | The PDF interpreter, with a faster way to find glyphs |
| `vendor/hayro-syntax` | The PDF reader, with a limit for nested objects |

## From the pen to the page

1. `engine/pen_native.rs` receives every report of the pen from Windows.
2. `engine/input.rs` decides what is pen, finger or palm.
3. `ui/canvas/tools.rs` gives the points to the tool in hand.
4. `engine/smoothing.rs` turns them into a smooth stroke, which is drawn at once.
5. Finished strokes are drawn once, in the background, into pictures of 512 × 512 pixels (`engine/inkcache.rs`, `engine/inkraster.rs`), pages in view first. The curves stay the truth: a picture is shown only while it matches them exactly.

[PEN.md](PEN.md) has the details.

## Saving

The model is copied cheaply and written on another thread. A new file is written beside the old one, checked and swapped in, so a power cut leaves the old file intact. Pages that did not change are taken over as they are. The format is described in [FILE_FORMAT.md](FILE_FORMAT.md).

`model/places.rs` keeps the names of files and the names in the library the same, in both directions. `ui/copies.rs` writes the PDF and Word copies and takes changes from Word back.

## PDFs

`hayro` draws pages and `lopdf` changes files. `engine/pdf_files.rs` is the shared base of the PDF tools: opening, checking and saving. `pdf_layout.rs`, `pdf_searchable.rs` and `pdf_to_word.rs` build on it. A tool gets bytes and returns bytes, and never touches the original.

## Glass

`engine/glass.rs` and its shaders bend and blur what was drawn before. This needs the small addition in `vendor/egui-wgpu`. Without the graphics card's help, surfaces are plain.

## Threads

The thread that draws never waits. Recognition, import, export, sync and saving run elsewhere and report through channels. When nothing changes, nothing is drawn.

## Parts that could be better

- `ui/canvas/viewport.rs` contains one very long function and should be divided.
- `src` and `notesys-core` overlap in places.
- Pen and touch cannot be tested automatically without a real device.
