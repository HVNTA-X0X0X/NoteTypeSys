# Local Windows release verification. Never commits, tags, pushes or publishes.
# Requires PowerShell 7.3+, Rust 1.95, Python 3.11+, supported Windows hardware.
param(
    [ValidateSet(60,120)][int]$RefreshHz = 120,
    [string]$OutputDir = ("benchmarks/0.7.2-" + (Get-Date -Format "yyyyMMdd-HHmmss")),
    [string]$BaselineDir = ""
)
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot "..")
if (Test-Path $OutputDir) { throw "Choose a new output directory" }
New-Item -ItemType Directory -Path $OutputDir | Out-Null
$OutputDir = (Resolve-Path $OutputDir).Path

function Measure-Workload {
    param([string]$Id, [string]$Exe, [string[]]$Arguments = @(), [int]$Operations = 0)
    $report = Join-Path $OutputDir "$Id.json"
    $runner = @("scripts/measure.py", "--workload", $Id, "--output", $report, "--repeat", "3", "--timeout", "1800")
    if ($Operations -gt 0) { $runner += @("--operations", "$Operations") }
    if ($BaselineDir) { $runner += @("--baseline", (Join-Path $BaselineDir "$Id.json")) }
    & python @runner -- $Exe @Arguments
}
function Build-TestExecutable {
    param([string]$Package, [string[]]$Selection)
    $lines = & cargo test --release --locked -p $Package @Selection --no-run --message-format=json
    if ($LASTEXITCODE -ne 0) { throw "Could not build $Package test executable" }
    $artifacts = $lines | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq "compiler-artifact" -and $_.profile.test -and $_.executable }
    $paths = @($artifacts | ForEach-Object { $_.executable } | Select-Object -Unique)
    if ($paths.Count -ne 1) { throw "Expected exactly one $Package test executable, got $($paths.Count)" }
    return $paths[0]
}
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
python -m unittest discover -s scripts -p 'test_*.py'
cargo build --locked --release -p notesys-grammar --examples
$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
Measure-Workload -Id "grammar-quality-v2" -Exe (Join-Path $targetRoot "release/examples/quality_bench.exe") -Operations 4000
Measure-Workload -Id "grammar-alloc-v2" -Exe (Join-Path $targetRoot "release/examples/allocation_bench.exe") -Operations 2000
$core = Build-TestExecutable -Package "notesys-core" -Selection @("--lib")
Measure-Workload -Id "core-latency-v2" -Exe $core -Arguments @("perf_baseline", "--ignored", "--nocapture", "--test-threads=1")
$coreAlloc = Build-TestExecutable -Package "notesys-core" -Selection @("--lib", "--features", "perf-alloc")
Measure-Workload -Id "core-alloc-v1" -Exe $coreAlloc -Arguments @("perf_allocations", "--ignored", "--nocapture", "--test-threads=1")
$app = Build-TestExecutable -Package "notesys" -Selection @("--bin", "notesys")
$oldHz = $env:NOTESYS_FRAME_GATE_HZ
$oldScale = $env:BENCH_SCALE
try {
    $env:NOTESYS_FRAME_GATE_HZ = "$RefreshHz"
    $env:BENCH_SCALE = "1"
    foreach ($test in "bench_1_inking_on_dense_page", "bench_2_pan_zoom_heavy_notebook", "bench_3_edit_during_autosave") {
        Measure-Workload -Id "$test-${RefreshHz}hz" -Exe $app -Arguments @($test, "--ignored", "--nocapture", "--test-threads=1")
    }
} finally {
    $env:NOTESYS_FRAME_GATE_HZ = $oldHz
    $env:BENCH_SCALE = $oldScale
}
cargo build --locked --release --bin notesys
$exe = Join-Path $targetRoot "release/notesys.exe"
& $exe --bench-all --report (Join-Path $OutputDir "headless-soak.md") --soak-seconds 1800
Write-Host "Automated checks complete. Real GPU, scanout, pen/input, printing, dictation, and file-dialog verification still required."
Write-Host "Reports: $OutputDir"
