param([switch]$SkipInstallerBuild)
$ErrorActionPreference = "Stop"
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$logDir = "dist\windows11-verification"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
Write-Host "=== NoteTypeSys v0.6.5: checks on Windows 11 ===" -ForegroundColor Cyan
python tools/audit_v38_stack.py
if (-not $SkipInstallerBuild) { & pwsh scripts/build_v38.ps1 } else {
    cargo check --workspace --all-targets --locked
    cargo test --workspace --locked
    cargo build --release --workspace --locked
}
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --release --locked -p notesys bench_ -- --ignored --nocapture --test-threads=1 2>&1 | Tee-Object -FilePath (Join-Path $logDir "release_bench.log")
Write-Host "Automated Windows checks passed." -ForegroundColor Green
