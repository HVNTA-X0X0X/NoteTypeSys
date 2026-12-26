<#
.SYNOPSIS
Updates the crates, packages and build tools of NoteTypeSys, and keeps only what passes all tests.
.EXAMPLE
.\scripts\update_deps.ps1 --dry-run
.EXAMPLE
.\scripts\update_deps.ps1 --schedule weekly
#>
$python = Get-Command python, py -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $python) { throw "Python 3.11 or newer is needed: winget install Python.Python.3.13" }
& $python.Source (Join-Path $PSScriptRoot "update_deps.py") @args
exit $LASTEXITCODE
