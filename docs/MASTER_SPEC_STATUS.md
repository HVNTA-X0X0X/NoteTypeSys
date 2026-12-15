# NoteTypeSys v0.6.0 master specification status

This source snapshot documents NoteTypeSys v0.6.0. Its screens use NoteTypeSys's own visual identity and the native `egui` + pure `wgpu` (DX12) stack.

| Area | What you can use from the source | Remaining work |
| --- | --- | --- |
| Storage | Choose a `.notesysnote` in Filee and export a compact copy. The reader accepts v0.6.0 and compact versions. Regular saves write v0.6.0-format entries. | Run multi-note compatibility fixtures on Windows and measure size and latency on representative notebooks. Compact copies use archive version 2 and require the updated reader. |
| UI | Core library backgrounds and cards use cached OKLCH tokens. Floating surfaces use physical-pixel hairlines over the existing glass renderer. Notesy reacts in the focus screen and selected toasts. | Full design-token migration, native scroll-linked animation, and visual verification across DPI scales. |
| Workspace | Open Page blocks from the Outline sidebar to add headings, tasks, toggles, callouts, two-column text, and simple tables. Open Notebook links from Outline or the Library creation menu. | Complete rich block editing and relational views, templates, synced blocks, split panes, and vault import and indexing parity. Page blocks live in a separate page panel. Link resolution uses unique notebook titles in the active workspace. |
| Ink and study | Windows Ctrl+F can request handwriting recognition on an active page without recognized spans. The Measure menu has vector curve stamps. The image crop dialog has a local plain-background remover. Study Sets includes a focus flight with pause and resume. | Continuous handwriting indexing, equation recognition, handwriting beautification, compass and triangular scale, broader image segmentation, in-note media and web, and ambient flight audio. v0.6.0 already has recall tape, reusable elements, and a protractor. |
| Filee | Find the converter in the Library creation menu. Filee supports compact NoteTypeSys copies and format-specific paths for Pandoc, LibreOffice, Ghostscript, FFmpeg, and MarkItDown. External programs need to be present on PATH. | Upscayl, PDFium, PDFsharp, broader drag-and-drop formats, bundled converters and their dependencies, and cross-platform integration testing. |
| Reference apps | Public reference material informed the feature inventory. | Full WordCraft, GridCraft, DeckCraft, PdfCraft, Oxynote, Kept, Delphi Tools, Notion, Obsidian, and Freenotes parity. |

## Data and verification

- Block data uses defaulted page fields so existing files can load without a block migration. Use this updated source to edit files containing page blocks because older builds can discard unrecognized fields when resaving.
- Filee writes to a staging directory beside the requested output and publishes only after the operation reports success. Existing destinations are protected. Compact export checks each entry and retains its original encoding if LZX produces a larger result.
- Pure Rust archive and UI tests require a Rust toolchain. This environment lacked Cargo and Windows pen hardware. The updated Rust suite, Windows packaging, native visuals, and input latency remain unverified.
- The supplied `Cargo.lock` matches the v0.6.0 workspace baseline. Use `cargo test --workspace --locked` before a Windows release build.
- Direct Pandoc Markdown and FFmpeg WAV command checks passed. Those checks exercise the command arguments independently of NoteTypeSys.
