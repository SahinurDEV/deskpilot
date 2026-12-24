# Removes what install.ps1 added. Entries in AI clients' settings stay; the
# backups that `deskpilot connect` made lie next to those files.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\DeskPilot'
$target = Join-Path $dir 'deskpilot.exe'
if (Test-Path $target) {
    & $target stop --daemon | Out-Null
    Remove-Item $target -Force
    Write-Host "Removed $target"
}
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
$kept = ($path -split ';') | Where-Object { $_ -and $_ -ne $dir }
[Environment]::SetEnvironmentVariable('Path', ($kept -join ';'), 'User')
Write-Host "Settings and logs, if you want to delete them too: $env:LOCALAPPDATA\DeskPilot"
