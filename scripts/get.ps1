# Downloads the newest DeskPilot release and installs it for the current
# user. Needs no administrator rights. Run it with:
#   irm https://raw.githubusercontent.com/SahinurDEV/deskpilot/main/scripts/get.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$zipUrl = 'https://github.com/SahinurDEV/deskpilot/releases/latest/download/deskpilot-windows-x64.zip'
$work = Join-Path $env:TEMP ('deskpilot-setup-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $work | Out-Null
try {
    $zip = Join-Path $work 'deskpilot.zip'
    Write-Host 'Downloading DeskPilot ...'
    Invoke-WebRequest -Uri $zipUrl -OutFile $zip -UseBasicParsing
    $files = Join-Path $work 'files'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $files)
    & (Join-Path $files 'install.ps1')
    Write-Host "`nDone. Open a NEW terminal for the next step."
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
