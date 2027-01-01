# Run locally on a real Windows PC. Requires PresentMon's console executable and Python 3.11+.
# Captures only an already-running NoteTypeSys process; never uploads data.
param(
    [Parameter(Mandatory)][string]$PresentMon,
    [Parameter(Mandatory)][ValidateSet(60,120)][int]$RefreshHz,
    [Parameter(Mandatory)][ValidateSet("dense-ink","pen-up","pan-zoom","autosave","liquid-glass")][string]$Workload,
    [string]$OutputDir = ("benchmarks/windows-gpu-" + (Get-Date -Format "yyyyMMdd-HHmmss")),
    [ValidateRange(30,300)][int]$Seconds = 40
)
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot "..")
if (-not $IsWindows) { throw "Windows hardware is required." }
if (Test-Path $OutputDir) { throw "Choose an unused output directory." }
$processes = @(Get-Process -Name notesys)
if ($processes.Count -ne 1) { throw "Run exactly one NoteTypeSys window before capture." }
$app = $processes[0]
$binary = $app.Path
$presentMonExe = (Resolve-Path -LiteralPath $PresentMon).Path
New-Item -ItemType Directory -Path $OutputDir | Out-Null
$dir = (Resolve-Path $OutputDir).Path
$metadata = [ordered]@{
    workload = $Workload
    refresh_hz = $RefreshHz
    seconds = $Seconds
    captured_at = (Get-Date).ToString("o")
    app_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash
    capture_tool_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $presentMonExe).Hash
    os = Get-CimInstance Win32_OperatingSystem | Select-Object Caption, Version, BuildNumber
    cpu = Get-CimInstance Win32_Processor | Select-Object Name, NumberOfLogicalProcessors
    gpu = Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion, CurrentRefreshRate, CurrentHorizontalResolution, CurrentVerticalResolution
}
$metadata | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $dir "hardware.json")
Write-Host "Set your monitor to fixed $RefreshHz Hz, disable VRR, use a synthetic notebook and keep the app active. Begin $Workload after switching to the app."
Read-Host "Press Enter to start capture after a five-second delay"
$csv = Join-Path $dir "frames.csv"
& $presentMonExe --process_id $app.Id --output_file $csv --delay 5 --timed $Seconds --terminate_after_timed --no_console_stats
& python scripts/gpu_frame_gate.py $csv --hz $RefreshHz --workload $Workload --output (Join-Path $dir "gate.json")
Write-Host "Local capture saved to $dir. Repeat each workload three times at each refresh rate; inspect hardware.json and raw CSV."
