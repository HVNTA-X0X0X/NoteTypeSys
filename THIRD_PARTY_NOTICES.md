# Third-party notices

NoteTypeSys v0.7.1 is under the [MIT License](LICENSE). It contains, uses or learned from the following works of others.

## Fonts
- **Allo 1.2.5** (`assets/fonts/AlloVariable.ttf`): the interface. **SIL Open Font License 1.1** (`assets/fonts/LICENSE-Allo-OFL.txt`).
- **JetBrains Mono** (`assets/fonts/JetBrainsMono.ttf`): code and numbers. **SIL Open Font License 1.1** (`assets/fonts/LICENSE-JetBrainsMono-OFL.txt`).
- **OpenDyslexic**, Latin letters, under the name Easy Reading (`assets/fonts/EasyReading-*.ttf`): the typeface for easier reading. Copyright Abbie Gonzalez. **SIL Open Font License 1.1** (`assets/fonts/EasyReading-LICENSE.txt`).

## Word list
- **SCOWL** by Kevin Atkinson, through `wordlist-english` 1.2.1 (`assets/words/english.z`): the words autocorrect knows. Its notice is in `assets/words/LICENSE-SCOWL.txt`.

## Rust libraries
- `egui` / `eframe` / `epaint` (`0.38.1`) — MIT / Apache-2.0
- `wgpu` (`30.0.2`) — MIT / Apache-2.0
- `lopdf` (`0.35`) — MIT (changing PDF files)
- `hayro` (`0.7.1`) — Apache-2.0 / MIT (drawing PDF pages)
- `resvg` / `usvg` / `tiny-skia` (`0.45`) — MPL-2.0 / BSD-3-Clause
- `image` (`0.25`) — MIT / Apache-2.0
- `cpal` (`0.15`) & `hound` (`3.5`) — Apache-2.0 (audio capture & PCM WAV editing)
- `ort` (`2.0.0-rc.15`) — MIT / Apache-2.0 (optional local ONNX inference)
- `aes`, `cbc`, `argon2`, `chacha20poly1305`, `sha2`, `zeroize`, `getrandom` (RustCrypto and rust-random), `cfb`, `base64` — MIT / Apache-2.0
- `serde`, `serde_json`, `uuid`, `chrono`, `rayon`, `regex`, `zip`, `calamine`, `pulldown-cmark`, `roxmltree`, `thiserror` — MIT / Apache-2.0
- `subsetter` (`0.2`), `write-fonts` (`0.48`) — MIT / Apache-2.0 (fonts in PDF files)
- `unicode-bidi` (`0.3`) — MIT / Apache-2.0 (the order of right-to-left text)
- `ruzstd` (`0.8`) — MIT (new Anki packages)

## Data
- **mendeleev** by Lukasz Mentel (MIT): the values of the elements in `src/engine/element_data.rs`.

## Models and examples
- **Handy**: the model for how dictation cuts and cleans up speech (`src/engine/stt`).
- **PdfCraft**: an example for the first PDF tools.
- **Xournal++**: its file format and the names of its plugin functions.
- **Models FusionCore OCR downloads on request:** PP-OCRv6 Small and the PP-OCRv5 language packs (PaddlePaddle, Apache-2.0), TrOCR small (Microsoft, conversion by Xenova, MIT), TexTeller 3 (conversion by Ji-Ha, Apache-2.0), UVDoc (conversion by fredcallagan, Apache-2.0).
- **Real-ESRGAN** (`assets/models/realesr-general-x4v3.onnx`, Xintao Wang, BSD-3-Clause, `assets/models/LICENSE-Real-ESRGAN-BSD-3-Clause.txt`) enhances pictures. The weights are those of the original release, converted to ONNX by CoderViking.
- **MarkItDown** (Microsoft, MIT): the model for `src/engine/to_markdown.rs`, which is written anew in Rust. A few of its test files are in `tests/data/markdown`.
- **Models dictation downloads on request:** Parakeet (NVIDIA, CC BY 4.0), Whisper (OpenAI, MIT), Silero VAD (MIT).
- **Notability's file format** is not published. What the reader knows about it comes from the descriptions of [tim4431/gamma](https://github.com/tim4431/gamma) and [nokcha0/Notability-notes-converter](https://github.com/nokcha0/Notability-notes-converter). No code was taken.
- **Obsidian, Dataview and Bases**: their query languages, read by code of our own.
- **Lua 5.4** (MIT, Lua.org, PUC-Rio) and **mlua** (MIT) run plugins.

## Code this app builds on
These parts were rewritten in Rust and WGSL from the sources named here, all under the MIT License below.

- **Liquid Glass** (`src/engine/glass.rs`, `glass.wgsl`, `glass_blur.wgsl`): the shape, the optics and Apple's measured values follow [Glass-HQ/liquid-glass](https://github.com/Glass-HQ/liquid-glass), © 2026 Glass HQ, and [ktiays/UiUi and IPR](https://github.com/ktiays/UiUi), © 2026 ktiays. The smooth reading of the blur follows [rust-glass](https://github.com/masterkpg/rust-glass), © 2026 Mohammad Amara (MIT or Apache-2.0).
- **Switches and sliders** (`src/ui/glass_controls.rs`): their motion follows [bilalgursen/liquid-glass](https://github.com/bilalgursen/liquid-glass), © 2026 Bilal Abdullah Gürşen.
- **Moving icons** (`crates/notesys-design-system/src/morph.rs`): the matching of outlines follows [morphicons](https://github.com/guillermolg00/morphicons), © 2026 Guillermo.
- **`vendor/egui-wgpu`**: egui's renderer (MIT or Apache-2.0, © 2018-2021 Emil Ernerfeldt), with one addition: a paint callback can read what was painted before it. Glass needs this.
- **`vendor/epaint`** and **`vendor/egui`**: egui's text and interface (MIT or Apache-2.0, © 2018-2021 Emil Ernerfeldt), with text from right to left.
- **`vendor/hayro-interpret`**: the PDF interpreter of hayro 0.7 (MIT or Apache-2.0, © The Hayro Authors), with a table for finding glyphs by name.
- **`vendor/hayro-syntax`**: the PDF reader of hayro 0.7 (MIT or Apache-2.0, © The Hayro Authors), with the nesting limit of version 0.10, so a crafted PDF cannot overflow the stack.

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Resolved Crate Versions (`Cargo.lock`)

<!-- third-party-lock:begin (generated by tools/sync_third_party.py) -->
- `eframe` (`0.38.1`)
- `egui` (`0.38.1`)
- `wgpu` (`30.0.2`)
- `serde` (`1.0.230`)
- `serde_json` (`1.0.157`)
- `serde_yaml` (`0.9.34+deprecated`)
- `uuid` (`1.29.3`)
- `chrono` (`0.4.46`)
- `thiserror` (`1.0.69, 2.0.21`)
- `regex` (`1.13.2`)
- `url` (`2.5.9`)
- `zip` (`9.10.1`)
- `flate2` (`1.1.11`)
- `crc32fast` (`1.5.6`)
- `lzxc` (`0.2.0`)
- `lzxd` (`0.2.7`)
- `image` (`0.25.10`)
- `resvg` (`0.45.1`)
- `ttf-parser` (`0.25.1`)
- `lopdf` (`0.48.0`)
- `hayro` (`0.7.1`)
- `argon2` (`0.5.3`)
- `chacha20poly1305` (`0.10.1`)
- `sha2` (`0.10.9, 0.11.3`)
- `getrandom` (`0.2.17, 0.3.4, 0.4.4`)
- `zeroize` (`1.9.2`)
- `ort` (`2.0.0-rc.15`)
- `cpal` (`0.15.3`)
- `hound` (`3.5.1`)
- `rfd` (`0.15.4`)
- `arboard` (`3.7.0`)
- `dirs` (`6.0.0`)
- `tempfile` (`3.27.0`)
- `rayon` (`1.12.0`)
- `rustc-hash` (`1.1.0, 2.1.5`)
- `smallvec` (`1.16.7`)
- `roxmltree` (`0.20.0, 0.21.3`)
- `plist` (`1.10.5`)
- `csv` (`1.4.0`)
- `calamine` (`0.41.0`)
- `pulldown-cmark` (`0.13.6`)
- `windows` (`0.54.0, 0.58.0, 0.61.3, 0.62.2`)
- `windows-sys` (`0.101.0, 0.45.0, 0.52.0, 0.59.0, 0.61.2`)
- `raw-window-handle` (`0.6.2`)
<!-- third-party-lock:end -->
