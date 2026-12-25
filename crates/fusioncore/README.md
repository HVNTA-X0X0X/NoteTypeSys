# FusionCore

The text recognition of NoteTypeSys: an offline engine in Rust that lets several readers work together. Each one only gets the lines it is best at. The result is one document with text in reading order, tables, formulas and the place of everything on the page.

How the app uses it is described in [docs/OCR.md](../../docs/OCR.md).

## Who reads what

| Reader | Used for | When |
| :-- | :-- | :-- |
| PP-OCRv6 Small | Finding lines; Latin, Chinese and Japanese | Every page |
| PP-OCRv5 language packs | Korean, Cyrillic, Arabic, Devanagari, Greek, Thai, Tamil, Telugu | Lines the first one cannot make sense of |
| TrOCR small | English handwriting | Sentences the first one is unsure of |
| TexTeller 3 | Printed and handwritten formulas | Places with fractions, roots and operators |
| UVDoc | Flattening curved or tilted pages | Photos with text |
| PaddleOCR-VL | Handwriting in other languages | Doubtful lines, if its server is running |

Before reading, a page is straightened, turned the right way up and freed of ruled lines.

## Size

| Group | Download | Memory it adds at most |
| :-- | --: | --: |
| Print | 31 MB | |
| More scripts | 76 MB | 150 MB |
| Handwriting | 133 MB | 150 MB |
| Formulas | 319 MB | 400 MB |
| Photos | 32 MB | 65 MB |

Models are loaded when a line needs them, and the ones used longest ago are dropped when memory gets tight.

## How well it reads

These results come from the development of FusionCore: real material that was **not used for tuning**, read on Windows 11 with a Ryzen 7 8840HS. "With server" means with PaddleOCR-VL on the same computer.

| Test | Measure | Without server | With server |
| :-- | :-- | --: | --: |
| English handwriting, 100 lines | character errors | 5.8% | 3.8% |
| French handwriting, 100 lines | character errors | 23.7% | 14.5% |
| German handwriting, 100 lines | character errors | 14.8% | 7.2% |
| Chinese handwriting, 100 lines | character errors | 12.3% | 11.1% |
| Vietnamese handwriting, 100 lines | character errors | 72.6% | 16.1% |
| Handwritten formulas, CROHME 2019 / 2023 / MathWriting, 100 each | exactly right | 92 / 96 / 76 | 92 / 95 / 79 |
| The same formulas, read as ordinary pages | exactly right | 80 / 82 / 72 | not measured |
| Pen strokes, 100 English lines | character errors | 5.3% | 5.3% |
| Pen strokes, 100 formulas | exactly right | 81 | 79 |
| Scanned forms, 50 pages | words found / correct | 91.7% / 90.1% | 94.3% / 91.6% |
| Camera photos of paper, 126 | words found / correct | 86.8% / 92.6% | 88.0% / 93.2% |

Synthetic pages, which the engine **was** tuned on for the most part. Hebrew was read through
Tesseract 5.4, a separate program:

| Test | Pages | Character errors |
| :-- | --: | --: |
| Printed pages in many languages | 34 | 0.17% |
| Tilted, turned, tables, more languages | 37 | 0.07% |
| Photo-like, tiny print, code, mixed languages | 18 | 0.57% |
| Curled book pages | 12 | 0.10% |

With the models loaded, an English page takes about 0.4 s, a form 0.9 s, a photo about 5 s. With the server a
photo took 13 s in the version of 23 December; that was not measured again.

English handwriting, forms without the server and CROHME 2019 were read again with the version of 24 December. The other
rows are from 23 December.

What to know before relying on it:

- **Doubtful readings are marked** (`doubtful`). In English handwriting, lines marked as sure had 8.84 % errors and doubtful ones 29.56 %. Always keep the original ink beside the text.
- French, German and Vietnamese handwriting need the server. No small, freely licensed model was found.
- Hebrew needs Tesseract to be installed; without it, Hebrew is misread. Only three clean synthetic Hebrew pages were tested
  (no errors in 309 characters).
- The table of real material was measured without Tesseract. On the tuning items it changed 2 of
  380 items, both slightly for the worse.
- PP-OCRv6 has no characters for most accented Vietnamese letters, so without the server printed Vietnamese
  loses accents too.
- Windows.Media.Ocr ran with English only. Alone, it made 16.7% errors on 29 English pages where FusionCore
  made 0.05%, so it serves only as a second opinion.
- The formula, handwriting and PaddleOCR-VL models may have been trained on some of these collections.
- Scribbles are simulated (tuning): 830 of 869 were recognised, and 1 of 5,900 written lines lost a stroke.

Printed text is from tuned test pages, handwriting is IAM, forms are FUNSD, photos are WarpDoc, and formulas are CROHME and MathWriting. None of them are in this repository.

## Licences

The code is MIT or Apache-2.0. The models are downloaded separately. Their publishers state:

| Model | Published at (Hugging Face) | Licence |
| :-- | :-- | :-- |
| PP-OCRv6 Small, detection and recognition | `PaddlePaddle/PP-OCRv6_small_{det,rec}_onnx` | Apache-2.0 |
| PP-OCRv5 language packs (9) | `PaddlePaddle/*_PP-OCRv5_mobile_rec_onnx` | Apache-2.0 |
| TrOCR small, handwritten | `Xenova/trocr-small-handwritten` (conversion) | MIT |
| TexTeller 3 | `Ji-Ha/TexTeller3-ONNX-dynamic` (conversion) | Apache-2.0 |
| UVDoc | `fredcallagan/uvdoc-grid-onnx` (conversion) | Apache-2.0 |
| PP-FormulaNet+M, optional | `jinzhenj/PP-FormulaNet_plus-M_onnx` (conversion) | Apache-2.0 |
| PaddleOCR-VL 1.8, optional | `PaddlePaddle/PaddleOCR-VL-1.8-GGUF` | Apache-2.0 |

## Crates

| Crate | Content |
| :-- | :-- |
| `core` | Pictures, geometry, settings, memory for models |
| `preprocess` | Straightening, flattening, removing ruled lines, tables, diagrams |
| `backends` | The readers |
| `vlm` | The connection to a PaddleOCR-VL server |
| `router` | Decides who reads what, and the reading order |
| `document` | The result, and its export |

In Rust, start with `FusionOcrEngine::load_from_dir`. Without models it returns an error instead of invented text.
