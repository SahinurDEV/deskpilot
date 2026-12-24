# Installs DeskPilot for the current user. Needs no administrator rights.
#   powershell -ExecutionPolicy Bypass -File scripts\install.ps1 [-Exe path] [-Connect claude-code]
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\deskpilot.exe'),
    [ValidateSet('', 'claude-desktop', 'claude-code', 'codex', 'cursor')]
    [string]$Connect = ''
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Exe)) {
    throw "Cannot find $Exe. Build it first with: cargo build --release"
}
$dir = Join-Path $env:LOCALAPPDATA 'Programs\DeskPilot'
$target = Join-Path $dir 'deskpilot.exe'
New-Item -ItemType Directory -Force $dir | Out-Null

# A running copy locks the file; ask it to exit first.
if (Test-Path $target) {
    & $target stop --daemon | Out-Null
}
Copy-Item $Exe $target -Force
Write-Host "Installed $target"

$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($path -split ';') -notcontains $dir) {
    [Environment]::SetEnvironmentVariable('Path', ($path.TrimEnd(';') + ';' + $dir), 'User')
    Write-Host "Added $dir to your PATH (new terminals will see it)."
}

& $target doctor
if ($Connect) {
    & $target connect $Connect
} else {
    Write-Host "`nNext: deskpilot connect <claude-desktop|claude-code|codex|cursor>"
}
