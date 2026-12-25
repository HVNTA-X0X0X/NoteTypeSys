param(
    [Parameter(Mandatory = $true)][string]$CertThumbprint,
    [string]$TimestampUrl = "http://timestamp.digicert.com",
    [string]$DistDir = "dist"
)

$ErrorActionPreference = "Stop"
Set-Location -LiteralPath (Join-Path $PSScriptRoot "..")

$signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
if (-not $signtool) {
    throw "signtool.exe not found in PATH. Install Windows 11 SDK Signing Tools."
}

$targets = Get-ChildItem -LiteralPath $DistDir -Filter "*.exe"
if ($targets.Count -eq 0) {
    throw "No .exe artifacts found in $DistDir."
}

foreach ($f in $targets) {
    Write-Host "Signing $($f.Name)..."
    & $signtool.Path sign /sha1 $CertThumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $f.FullName
    if ($LASTEXITCODE -ne 0) { throw "signtool failed for $($f.FullName)" }
}
Write-Host "Signed $($targets.Count) artifacts successfully."
