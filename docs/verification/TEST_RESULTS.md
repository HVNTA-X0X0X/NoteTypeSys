# NoteTypeSys v0.6.0 Verification Results

## Windows Workspace (`2026-12-15`)

- `python tools/audit_v38_stack.py` passed (`0` errors).
- `python tools/audit_ui_parity.py` passed (`0` errors across 679 catalog references).
- `cargo clippy --workspace --all-targets --locked -- -D warnings` passed with `0` warnings.
- `cargo test --workspace --locked` passed with **1,295 passed, 0 failed, 15 ignored**:
  - `notesys` (bin): 844 passed, 0 failed, 10 ignored
  - `notesys-core`: 352 passed, 0 failed, 4 ignored
  - `apex-ocr-core`: 35 passed, 0 failed (+ 1 ignored offline ONNX test)
  - `notesys-design-system`: 33 passed, 0 failed
  - `notesys-setup`: 18 passed, 0 failed
  - `notesys-renderer`: 5 passed, 0 failed
  - `notesys-text`: 4 passed, 0 failed
  - `notesys-pack`: 3 passed, 0 failed
  - `notesys-print`: 1 passed, 0 failed

## Release status

Interactive Windows GUI visual/DPI, Narrator/NVDA, pen hardware, and `--require-full` parity sign-off remain manual/hardware gates. See [the parity matrix](../UI_PARITY_MATRIX.md) and [catalog snapshot](../UI_PARITY_CATALOG.csv).
