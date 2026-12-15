<div align="center">

<img src="assets/brand/notesys.svg" alt="NoteTypeSys logo" width="88" height="88">

# NoteTypeSys

**Native Rust notetaking & knowledge workspace for Windows — pure `wgpu`, 120 Hz ink, zero Electron, zero lock-in.**

[![Version](https://img.shields.io/badge/version-0.6.0-0078D4)](CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%2011%20(x64)-182532)](WINDOWS.md)
[![Engine](https://img.shields.io/badge/renderer-Rust%20%2B%20WGPU%20(DX12)-FF5C35)](Cargo.toml)
[![License](https://img.shields.io/badge/license-MIT-2ea44f)](LICENSE)

*Handwritten notebooks, fast PDF annotation, a 65% Notion / 35% Obsidian knowledge base, a rich-text word processor, and offline neural OCR — unified in one fast native executable.*

</div>

---

<img width="1918" height="1198" alt="image" src="https://github.com/user-attachments/assets/4f43799c-fbd8-4374-be3b-9c62d330cdbd" />
<img width="1918" height="1198" alt="image" src="https://github.com/user-attachments/assets/927d8a68-1801-48be-bd4b-9777369bdd9b" />
<img width="1918" height="1198" alt="image" src="https://github.com/user-attachments/assets/4a913694-cfcb-4d2f-83d2-fe818522c8c3" />




## Why NoteTypeSys?

Most modern note apps force a painful compromise: either sluggish web wrappers that eat gigabytes of RAM and lag behind your stylus, or rigid single-purpose tools that lock your notes inside proprietary clouds.

- **True Native Performance:** Built in Rust 2024 on a pure `wgpu` (DirectX 12) rendering pipeline—no Electron, no WebView2, no OpenGL legacy overhead. Launches fast, stays lean on battery, and renders ink at 120/240 Hz.
- **Built for Windows 2-in-1s & Styluses:** Subclasses Win32 `WM_POINTER` directly for 4,096-level HID pressure (Wacom AES 2.0 & MPP), tilt/rotation telemetry, barrel button actions, hover previews, and multi-layer palm rejection.
- **All Your Workflows in One App:** Switch seamlessly between paged notebooks, infinite whiteboards, annotated textbooks, relational Notion-style databases, Markdown knowledge graphs, and formatted Word-compatible documents.
- **100% Local-First & Private:** Your notebooks live as portable files in `Documents\NoteTypeSys\`. No mandatory account, no subscription paywall, and **zero telemetry or analytics** (see [PRIVACY.md](PRIVACY.md)).

---

## Feature Tour

### 1. Precision Vector Ink & PDF Annotation
- **6 Physics-Tuned Writing Feels:** Zero-overshoot **Midpoint Quadratic Bézier**, velocity-adaptive EMA, Arithmetic Mean, Spring-Mass, Catmull-Rom Spline, and Direct.
- **Rich Brush & Tool Suite:** Fountain, ballpoint, fineliner, brush, calligraphy, Procreate-compatible textured graphite/crayon/watercolour brushes, zero-streak GPU SDF highlighters, precision stroke/segment eraser, Study Tape (tap-to-reveal occlusion), hold-to-snap geometric shapes, laser pointer, ruler/compass, and audio-synced ink.
- **6-Layer Win32 Palm Rejection:** Combines Windows Precision Touch hardware confidence flags, physical contact millimeter measurement, a tilt-aware directional wrist cone, Win32-level UI chrome touch swallowing, dynamic mid-touch swell cancellation, and 250 ms palm-first viewport rollback.
- **4-Edge Draggable Capsule Toolbar:** Dock the GoodNotes-style floating tool capsule to the Top, Bottom, Left, or Right edge of the canvas with spring-glide transitions.
- **Instant Large-PDF Engine:** Zero-copy `hayro` PDF rendering with nested outline bookmarks, interactive page links, text selection, redaction, and crisp stepped-PPM text boxes.

### 2. 65% Notion / 35% Obsidian Knowledge Workspace
- **22 Rich Block Types:** Paragraphs, Headings (`H1`–`H3`), **Toggle Headings**, To-Dos, Bulleted/Numbered/Toggle lists, Tinted Callouts, Quotes, Code blocks with **offline pure-Rust Mermaid flowchart rendering** (`Code | Split | Preview`), TeX Equations, 2-Column layouts, Synced Blocks, **1-Click Action Buttons**, Simple Tables, Sub-pages, and Linked Databases.
- **9-View Relational Databases:** View and edit the same data as a **Table, Board, Timeline, Calendar, Gallery, List, Chart, Form, or Feed**.
- **Typed Properties, Formulas & Automations:** Supports `Text`, `Number`, `Select`, `Multi-Select`, `Status`, `Date`, `Checkbox`, `URL`, auto-incrementing `Unique ID`s, live row formulas (`{Hours} * 10`, `if(...)`), selectable column footer aggregations (`Sum`, `Average`, `Median`, `Min`, `Max`, `% Done`), `When → Then` database automations, and **Side Peek / Center Peek / Full Page** row editing.
- **Obsidian Vault & Graph Foundation:** Bi-directional `[[wikilinks]]`, `![[Note#Heading]]` transclusions, `@today` / `@tomorrow` smart date chips, backlinks, and an interactive force-directed Knowledge Graph.

### 3. Apex Fusion OCR & Voice Dictation
- **Multi-Tier Local OCR:** Combines zero-setup native `Windows.Media.Ocr` for instant background indexing, unified 50-language **PP-OCRv6 / PP-OCRv5** ONNX models with CE-OCR consensus routing, offline LaTeX math (`PP-FormulaNet+M` / `Pix2Text`), handwriting (`TrOCR`), notebook vocabulary reconciliation, and an optional ephemeral `<1B` VLM sidecar (`PaddleOCR-VL-1.8` / `OvisOCR2`) with **0 MB idle RAM**.
- **Offline Speech-to-Text & Translation:** Built-in voice dictation with real-time 16-band spectrum visualization and offline neural translation pairs.

### 4. WordCraft Rich-Text Studio & Apple Finder-Style Library
- **WordCraft Document Editor:** Paginated rich-text editing with per-character styling, tables with cell merging/formulas, footnotes, mail merge, focus/typewriter mode, `Ctrl+Wheel` zoom (`50%–200%`), and export to `.docx`, `.pdf`, `.md`, `.html`, `.rtf`, and `.txt`.
- **Finder-Style Library & 3D Folder Peek:** Browse notebooks in **Icons, List, or Miller Columns** with a live Preview/Inspector pane, clickable breadcrumb Path Bar, interactive 3D cubic-Bézier folder peeks, and batch folder export.
- **Study Tools & Companion:** Built-in FSRS v4 / SM-2 flashcards, Exam Concealment mode, Focus Flight timer, **Borderless Fullscreen** (`F11` / `Alt+Enter`), and **Notebro**—an optional interactive desktop study companion.

### 5. One-Click Migration & Serverless Sync
- **Importers:** Native GoodNotes 6 (`.goodnotes` packages + Editable PDFs), **Notion Export (`.zip`)**, **Obsidian Vaults**, `.xopp`, `.docx`, `.pptx`, `.xlsx`, `.csv`, and Markdown.
- **Sync & Collaboration:** Works automatically with your existing **OneDrive, Google Drive, Dropbox, or iCloud Drive** folders, encrypted BYO-Cloud credentials (`Argon2id` + `ChaCha20-Poly1305`), and zero-server LAN P2P collaboration rooms.

---

## Keyboard & Touch Shortcuts

| Shortcut / Gesture | Action |
| :--- | :--- |
| `F11` or `Alt + Enter` | Toggle Borderless Fullscreen (hover top `6 px` to reveal tabs) |
| `Ctrl + K` | Open Global Command Palette |
| `Ctrl + F` | Find in current document or Knowledge base |
| `Ctrl + S` / `Ctrl + Z` / `Ctrl + Y` | Save / Undo / Redo |
| `Ctrl + Mouse Wheel` or Pinch | Cursor-locked smooth zoom |
| `Two-Finger Tap` / `Three-Finger Tap` | Undo / Redo on touchscreens |
| `Ctrl + Shift + N` | Quick Capture popup |
| `Ctrl + Shift + M` | Toggle Voice Dictation |

---

## Installation & Building from Source

### Prerequisites (Windows 11)
- **OS:** Windows 11 (`x64`, Per-Monitor High-DPI aware)
- **GPU:** Any DirectX 12 or Vulkan capable GPU
- **Toolchain:** Rust `1.92+` (`x86_64-pc-windows-msvc`), Visual Studio 2022 C++ Build Tools, Python `3.11+`

### Build, Test & Package Installer

```powershell
# Run full source audit, workspace tests, release build, and native WGPU installer
.\scripts\build_v38.ps1

# Optional: bundle ONNX Runtime + DirectML DLLs for GPU-accelerated OCR
.\scripts\build_v38.ps1 -RuntimeDir "C:\path\to\onnxruntime-win-x64"
```

### Run & Test During Development

```powershell
# Run in debug mode (logs: off | error | warn | info | debug)
$env:NOTESYS_LOG = "info"
cargo run

# Run all workspace unit & integration tests
cargo test --workspace --lib

# Update toolchains & dependencies safely (with automatic Cargo.lock rollback)
.\scripts\update_deps.ps1
```

See [WINDOWS.md](WINDOWS.md) for additional Windows build flags and diagnostics.

---

## Project Architecture

```text
NoteTypeSys/
├── src/
│   ├── main.rs                  # WGPU/eframe entry point, borderless window & frame loop
│   ├── brand.rs                 # Vector brand monogram, .ico & splash geometry
│   ├── engine/                  # Vector ink smoothing, spatial quadtree, PDF I/O, WordCraft,
│   │                            # Knowledge engine, Win32 WM_POINTER, STT & LAN collab
│   ├── migrate/                 # Native GoodNotes 6 (bv41 LZ4 + protobuf) & archive importers
│   ├── model/                   # Planar binary .notesysnote format, LZX/Deflate, crypto & saver
│   ├── ocr/                     # Hybrid Apex Fusion OCR coordinator (Windows OCR + ONNX + VLM)
│   └── ui/                      # Canvas viewport, 4-edge capsule toolbar, Finder library,
│                                # 3D folder peek, Knowledge UI & Notebro companion
├── crates/
│   ├── apex-ocr-core/           # Standalone hybrid ONNX + consensus + VLM sidecar OCR crate
│   ├── notesys-core/            # Core geometry & shared primitives
│   ├── notesys-design-system/   # NSM tokens, motion curves & reusable widgets
│   ├── notesys-renderer/        # Pure-Rust WGSL GPU ink SDF shaders
│   ├── notesys-text/            # Text layout & shaping helpers
│   ├── notesys-print/           # Native print pipeline
│   ├── notesys-setup/           # Native WGPU Windows installer & uninstaller
│   └── notesys-pack/            # Installer payload compressor & bundler
└── scripts/                     # Release build, benchmark & dependency update scripts
```

---

## Privacy & Data Storage

NoteTypeSys has **no backend servers and zero telemetry**. Everything is stored locally on your machine:
- **Notebooks & Profile:** `Documents\NoteTypeSys\`
- **Thumbnails, OCR Models & Encrypted Cloud Vault:** `%LOCALAPPDATA%\NoteTypeSys\`

Full details are documented in [PRIVACY.md](PRIVACY.md) and [TERMS.md](TERMS.md).

---

## Acknowledgments

Thanks to my good friend Verail for helping me out!

---

## For feature requests and general feedback

[Click Here!](https://forms.gle/w8CjnG16q9DGMVwU7)

---

## License

Released under the **MIT License** — see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
