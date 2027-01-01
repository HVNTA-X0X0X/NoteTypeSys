# Third-party notices

NoteTypeSys v0.7.2 is under the [MIT License](LICENSE). It contains, uses or learned from the following works of others.

## Fonts
- **NoteSys Sans** (`assets/fonts/NoteSysSans-*.ttf`): a modified version of **Inter**, Copyright 2020 The Inter Project Authors. **SIL Open Font License 1.1** (`assets/fonts/LICENSE-NoteSysSans-OFL.txt`).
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
- `spake2` (`0.4.0`, RustCrypto) — MIT / Apache-2.0, with `curve25519-dalek` (`4.1.4`) — BSD-3-Clause (the code of Edit Together)
- `serde`, `serde_json`, `uuid`, `chrono`, `rayon`, `regex`, `zip`, `calamine`, `pulldown-cmark`, `roxmltree`, `thiserror` — MIT / Apache-2.0
- `subsetter` (`0.2`), `write-fonts` (`0.48`) — MIT / Apache-2.0 (fonts in PDF files)
- `unicode-bidi` (`0.3`) — MIT / Apache-2.0 (the order of right-to-left text)
- `ruzstd` (`0.8`) — MIT (new Anki packages)
- `onenote_parser` (`2.1.1`) by Markus Siemens — MPL-2.0, unchanged (OneNote sections). Its source: https://github.com/msiemens/onenote.rs

## Data
- **mendeleev** by Lukasz Mentel (MIT): the values of the elements in `src/engine/element_data.rs`.
- **Interop-TestSuites** by Microsoft (MIT): one OneNote section for the tests, with names and the attached file written over (`tests/data/onenote`).

## Models and examples
- **Handy**: the model for how dictation cuts and cleans up speech (`src/engine/stt`).
- **PdfCraft** (<https://github.com/storytold/pdfcraft>, MIT or Apache-2.0): an example for the first PDF tools. The comparison in `src/engine/text_diff.rs` and `src/engine/pdf_compare.rs` is adapted from its `pdfcraft-compare`, used under the MIT License:

```text
MIT License

Copyright (c) 2026 ArtCraft Team and the PdfCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
- **Xournal++**: its file format and the names of its plugin functions.
- **Models FusionCore OCR downloads on request:** PP-OCRv6 Small and the PP-OCRv5 language packs (PaddlePaddle, Apache-2.0), TrOCR small (Microsoft, conversion by Xenova, MIT), TexTeller 3 (conversion by Ji-Ha, Apache-2.0), UVDoc (conversion by fredcallagan, Apache-2.0).
- **Real-ESRGAN** (`assets/models/realesr-general-x4v3.onnx`, Xintao Wang, BSD-3-Clause, `assets/models/LICENSE-Real-ESRGAN-BSD-3-Clause.txt`) enhances pictures. The weights are those of the original release, converted to ONNX by CoderViking.
- **MarkItDown** (Microsoft, MIT): the model for `src/engine/to_markdown.rs`, which is written anew in Rust. A few of its test files are in `tests/data/markdown`.
- **Models dictation downloads on request:** Parakeet (NVIDIA, CC BY 4.0), Whisper (OpenAI, MIT), Silero VAD (MIT).
- **TinyASR** (<https://github.com/dkaraush/tinyasr>, **Apache License 2.0**, text below): the speech recognition engine, part of the app (its source, unchanged, at commit `c2e03f2` in `vendor/tinyasr`), and its models, downloaded only when TinyASR is chosen for dictation. Upstream has no NOTICE file. The models were trained primarily on [YODAS v3](https://huggingface.co/datasets/espnet/yodas3) (ESPnet, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)), a corpus of Creative Commons licensed YouTube audio; its dataset card names the sources. The Uzbek model was trained in collaboration with [kotib.ai](https://kotib.ai/). Voice activity detection uses [Silero VAD](https://github.com/snakers4/silero-vad) (MIT). The language finder, tinylid, is built on the encoder of Whisper Tiny (OpenAI, MIT).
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

## Apache License 2.0
For TinyASR.

```text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS
```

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

### Grammar data

- Harper (Apache-2.0): English dictionary and irregular inflections, converted by `crates/notesys-grammar/examples/build_en_lexicon.rs`. The upstream license is in `crates/notesys-grammar/data/harper/LICENSE`.
- LanguageTool (`LGPL-2.1-or-later`, <https://github.com/languagetool-org/languagetool>): converted rule packs for 13 languages in `crates/notesys-grammar/data/languagetool/*.rules`, generated by `tools/grammar/convert.py`, and `common_words.txt` filtering used by `tools/grammar/build_wordlists.py`.
- FrequencyWords (`MIT`, <https://github.com/hermitdave/FrequencyWords>): multilingual frequency wordlists filtered into `crates/notesys-grammar/data/words/*.txt` by `tools/grammar/build_wordlists.py`.
