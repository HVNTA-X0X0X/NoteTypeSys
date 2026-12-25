param(
    [string]$RuntimeDir,
    [switch]$Inno,
    [switch]$Strict
)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location -LiteralPath (Join-Path $PSScriptRoot "..")

if ($Strict) {
    Write-Host "Running strict pre-flight checks (fmt, clippy, audit, deny)..."
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    if (Get-Command cargo-deny -ErrorAction SilentlyContinue) {
        cargo deny check advisories licenses sources
    }
}

$argsList = @()
if ($RuntimeDir) { $argsList += @("-RuntimeDir", $RuntimeDir) }
if ($Inno) { $argsList += "-Inno" }
& (Join-Path $PSScriptRoot "build_v38.ps1") @argsList
