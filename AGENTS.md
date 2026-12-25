# Rules for contributors, human or not

NoteTypeSys v0.6.5 · Rust 2024 (1.95+) · egui 0.38.1 · wgpu 30 · Windows only

Start with [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). [WINDOWS.md](WINDOWS.md) says how to build.

## Never

- Lose or damage a note. Files are written beside the old one and then swapped in. Changes to a format need a test that opens an old file.
- Panic on a file somebody gives us. Importers return an error, and limit how much they unpack.
- Send anything anywhere without the user asking for it. A new address on the network belongs in [PRIVACY.md](PRIVACY.md) in the same change.
- Log the content of notes, passwords or tokens.
- Do slow work on the thread that draws. Reading, exporting and recognising run in the background and can be stopped.

## Always

- Use the theme's colours, the controls in `src/ui/widgets` and icons from `src/ui/icons.rs`. The `design_check` tests catch the rest.
- Try light, dark and Liquid Glass, a narrow window, and 200 % size.
- Write texts for people: short, plain, no jargon, no exclamation marks.
- Add a test for every bug you fix.
- Run `cargo fmt`, `clippy` and the tests. All must be clean.

## Documentation

- Each topic has one place. Link to it instead of repeating it.
- Describe what the code does today. If something is not tested, say so.
- When you change what users see, change the guide and the [changelog](CHANGELOG.md) too.

After a change to the theme, `DESIGN.md` is brought up to date with:

```powershell
$env:UPDATE_DESIGN = 1; cargo test design_md
```
