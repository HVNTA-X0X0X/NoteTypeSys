# Text recognition

NoteTypeSys reads print, handwriting and formulas on the computer with **FusionCore**, its own engine in [`crates/fusioncore`](../crates/fusioncore/README.md). For how to use it, see the [user guide](USER_GUIDE.md#text-recognition).

## The app's side

| File in `src/ocr` | |
| :--- | :--- |
| `engine.rs` | Holds the one engine. Pages, selections and formulas take turns |
| `models.rs` | The list of models, each with a fixed version, size and SHA-256, and the download |
| `windows_ocr.rs` | The reader built into Windows, used while the pack "Print" is missing |
| `mod.rs` | Runs pages in the background and can stop them |

After 15 seconds without work the engine is removed from memory.

## What gets used when

| Task | Reader |
| :--- | :--- |
| Making notes searchable in the background | The fast profile, PP-OCRv6 only. Blank pages are skipped |
| Recognising a page or selection yourself | All installed packs |
| No pack installed | Windows |
| A PaddleOCR-VL server is running | That server too, see [Privacy](../PRIVACY.md) |

A line the engine is unsure of is kept, but marked with a confidence of 0.5 at most.

## Models

They are stored in `ocr\fusioncore` in the data folder, or where `NOTESYS_OCR_MODEL_DIR` points. A file with a wrong checksum is not used.

## Testing with the real models

The normal tests need no models. This one does:

```powershell
$env:NOTESYS_OCR_MODEL_DIR = "D:\models"; cargo test reads_the_fixtures -- --ignored --nocapture
```
