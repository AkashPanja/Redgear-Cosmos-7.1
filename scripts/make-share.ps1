<#
.SYNOPSIS
    Cosmos 7.1 - build the package to share with other people.

.DESCRIPTION
    Creates out\Cosmos-7.1-<version>-windows.zip containing:

        Cosmos-7.1-<version>-setup.exe   the installer (per-user, no admin needed)
        START HERE.html                  the illustrated user guide (open in a browser)
        USER_GUIDE.md                    the same guide as Markdown
        images\guide\*.jpg               screenshots used by the guide
        README.txt                       the short version
        LICENSE-MIT.txt, LICENSE-APACHE.txt
        SHA256SUMS.txt                   checksum of the installer

    VB-Audio Virtual Cable is NOT included: it is donationware that must be downloaded
    from vb-audio.com (the guide links to it).

    Build the installer first (cargo build --release; iscc /DBinDir=..\target\release
    installer\cosmos.iss). The guide HTML is regenerated from docs\USER_GUIDE.md when
    Python is available.
#>
[CmdletBinding()]
param([string]$Installer)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

if (-not $Installer) {
    $Installer = Get-ChildItem -Path (Join-Path $root 'out') -Filter 'Cosmos-7.1-*setup.exe' -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $Installer -or -not (Test-Path $Installer)) { throw 'Installer not found in out\. Build it first, or pass -Installer <path>.' }
$ver = [regex]::Match((Split-Path $Installer -Leaf), 'Cosmos-7\.1-(.+)-setup\.exe').Groups[1].Value

$py = Get-Command python -ErrorAction SilentlyContinue
if ($py) { & $py.Source (Join-Path $PSScriptRoot 'guide_html.py') | Out-Null }

$stage = Join-Path $root "out\Cosmos-7.1-$ver-windows"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'images\guide') | Out-Null

Copy-Item $Installer $stage
Copy-Item (Join-Path $root 'docs\USER_GUIDE.html') (Join-Path $stage 'START HERE.html')
Copy-Item (Join-Path $root 'docs\USER_GUIDE.md') $stage
Copy-Item (Join-Path $root 'docs\images\guide\*') (Join-Path $stage 'images\guide')
Copy-Item (Join-Path $root 'LICENSE-MIT') (Join-Path $stage 'LICENSE-MIT.txt')
Copy-Item (Join-Path $root 'LICENSE-APACHE') (Join-Path $stage 'LICENSE-APACHE.txt')

$exe = Split-Path $Installer -Leaf
@"
Cosmos 7.1 $ver - 3D surround and clearer footsteps for headsets on Windows 10/11
=================================================================================
Open "START HERE.html" for the illustrated guide. In short:

1. Install VB-Audio Virtual Cable (free): https://vb-audio.com/Cable/
   Run VBCABLE_Setup_x64.exe as administrator, Install Driver, restart Windows.
2. Win+R -> mmsys.cpl -> Playback:
   CABLE Input: Set Default, Configure -> 7.1 Surround, Advanced -> 48000 Hz,
                Spatial sound -> Off.
   Your headset: Advanced -> 48000 Hz, Spatial sound -> Off.
3. Run $exe (SmartScreen: More info -> Run anyway; it is not code-signed).
   Cosmos starts by itself, finds the cable and headset, and starts with Windows.
4. In games: speakers 7.1 / Surround, game HRTF / 3D headphone mode off, restart the game.
   Cosmos Home -> "Game audio" must read "7.1 surround".

Cosmos installs no drivers and changes no security settings (Secure Boot, Memory
Integrity, Defender, anti-cheat keep working). Not affiliated with RedGear or C-Media.
Licence: MIT or Apache-2.0 (see the licence files).
"@ | Set-Content -Path (Join-Path $stage 'README.txt') -Encoding UTF8

'{0} *{1}' -f (Get-FileHash -Algorithm SHA256 $Installer).Hash.ToLower(), $exe |
    Set-Content -Path (Join-Path $stage 'SHA256SUMS.txt') -Encoding ASCII

$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
# Compress-Archive in Windows PowerShell 5.1 writes '\' into entry names; use '/' so every unzip tool works
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::Open($zip, 'Create')
try {
    $root = (Resolve-Path $stage).Path.TrimEnd('\') + '\'
    Get-ChildItem $stage -Recurse -File | ForEach-Object {
        $entry = $_.FullName.Substring($root.Length).Replace('\', '/')
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $_.FullName, $entry, 'Optimal')
    }
} finally { $archive.Dispose() }
Write-Host "Package ready: $zip" -ForegroundColor Green
Get-Item $zip | Select-Object Name, Length
