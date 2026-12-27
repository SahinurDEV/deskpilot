# Installs DeskPilot for the current user. Needs no administrator rights.
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Exe path] [-Connect claude-code]
param(
    # Left empty, the program is taken from beside this script (a downloaded
    # release) or from the build folder (a source checkout).
    [string]$Exe = '',
    [ValidateSet('', 'claude-desktop', 'claude-code', 'codex', 'cursor')]
    [string]$Connect = ''
)
$ErrorActionPreference = 'Stop'

if (-not $Exe) {
    $beside = Join-Path $PSScriptRoot 'deskpilot.exe'
    $built = Join-Path $PSScriptRoot '..\target\release\deskpilot.exe'
    $Exe = if (Test-Path $beside) { $beside } else { $built }
}
if (-not (Test-Path $Exe)) {
    throw "Cannot find $Exe. Download a release, or build with: cargo build --release"
}
$dir = Join-Path $env:LOCALAPPDATA 'Programs\DeskPilot'
$target = Join-Path $dir 'deskpilot.exe'
New-Item -ItemType Directory -Force $dir | Out-Null

# A running copy locks the file; ask it to exit first.
if (Test-Path $target) {
    & $target stop --daemon | Out-Null
}
# The file can stay locked for a moment after the daemon exits.
$copied = $false
foreach ($try in 1..5) {
    try {
        Copy-Item $Exe $target -Force
        $copied = $true
        break
    } catch {
        Start-Sleep -Seconds 1
    }
}
if (-not $copied) {
    # An AI app still runs the old copy. A running program can be renamed,
    # so move it aside; leftovers are removed at a later install.
    $old = Join-Path $dir ('deskpilot.old-' + [DateTime]::Now.Ticks + '.exe')
    Rename-Item $target $old
    Copy-Item $Exe $target -Force
    Write-Host "An AI app was still using the old version. Restart that app (or reconnect its MCP servers) to use the new one."
}
Get-ChildItem $dir -Filter 'deskpilot.old*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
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
    Write-Host "`nNext: deskpilot connect   (adds DeskPilot to every AI app found on this PC)"
}
