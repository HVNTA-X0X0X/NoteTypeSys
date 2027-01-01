# Building on Windows

## You need

- Windows 10 21H2 or Windows 11, 64-bit
- [Rust](https://rustup.rs) 1.95 or newer
- Visual Studio 2022 Build Tools with **Desktop development with C++**
- A graphics driver with DirectX 12. OpenGL is the fallback

## Build and run

```powershell
cargo build --release --bin notesys
```

```powershell
.\target\release\notesys.exe
```

A smaller app without the flight, matrix and orb extras:

```powershell
cargo build --release --bin notesys --no-default-features --features egui
```

To try it without touching your own notes, set another data folder first:

```powershell
$env:NOTESYS_DATA_DIR = "$PWD\try-out"
```

## Check your changes

These are what the automatic checks on GitHub run:

```powershell
cargo fmt --all -- --check
```

```powershell
cargo clippy --workspace --all-targets
```

```powershell
cargo test --workspace
```

Tests marked `ignored` need downloaded models or measure speed.

## Installer

With [Inno Setup](https://jrsoftware.org/isinfo.php) installed:

```powershell
.\scripts\build.ps1 -Inno
```

`scripts\sign_release.ps1` signs the result if you have a certificate. The winget manifest in `packaging/winget` points at release 0.7.1 and is ready to submit. The Scoop file is a draft: check its address and checksum before using it.

## Publishing

Pushing a version tag builds and publishes a release on GitHub. [How to do it](docs/RELEASING.md)

## Updating what it is built from

```powershell
.\scripts\update_deps.ps1
```

This updates crates, Python and Node packages, and build tools that winget installed. It takes compatible versions only, and only ones that have been public for a week. The tests run before and after. Whatever breaks something goes back, the rest stays. The parts of egui and hayro with changes of our own in `vendor` never move, nor do crates pinned with `=`, such as ONNX Runtime.

| | |
|---|---|
| `--dry-run` | Only show what would change |
| `--schedule weekly` | Run every Sunday night. `--schedule off` ends that |
| `--restore` | Go back after an interrupted run |

It does not commit anything. The report is in `target\update\report.md`.

## Good to know

- If an antivirus program slows the build, exclude the `target` folder.
- The first build compiles several hundred packages. Later ones are much faster.
- Speech recognition of Windows is used through a hidden PowerShell process when no dictation model is installed.
