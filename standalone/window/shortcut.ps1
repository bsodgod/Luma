# Puts Luma in the Start menu. Run it after the first build, and again if this folder moves.
param([string]$Folder = [Environment]::GetFolderPath('Programs'))
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'target\release\Luma.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "Build it first: cargo build --release" }
$to = Join-Path (Resolve-Path -LiteralPath $Folder).ProviderPath 'Luma.lnk'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($to)
$link.TargetPath = $exe
$link.WorkingDirectory = Split-Path $exe
$link.IconLocation = "$exe,0"
$link.Save()
"Luma is in $to"
