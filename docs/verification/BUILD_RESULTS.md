# Build Verification Results (`v0.6.0`)

- **Environment:** Windows x86_64 MSVC toolchain (`rustc` / `cargo` `--locked`).
- **Verified Gates (`2026-12-15`):**
  - `python tools/audit_v38_stack.py` — passed (`0` errors).
  - `python tools/audit_ui_parity.py` — passed (`0` errors).
  - `cargo clippy --workspace --all-targets --locked -- -D warnings` — passed (`0` warnings).
  - `cargo test --workspace --locked` — passed (`1,295 passed, 0 failed, 15 ignored`).
  - `.\scripts\build_v38.ps1` — builds release binary + `NoteTypeSys-Setup-v0.6.0.exe` + `SHA256SUMS.txt`.
