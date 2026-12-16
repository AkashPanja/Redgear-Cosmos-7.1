<#
.SYNOPSIS
    Cosmos 7.1 - set everything up again after a fresh Windows install.

.DESCRIPTION
    Run from the CosmosKit folder (USB stick or another drive) as your normal user.
    Easiest: double-click setup-after-reinstall.cmd next to this file.

    Steps (each is skipped if already done, so the script can simply be run again):
      1. Install Cosmos 7.1 for the current user (no administrator rights needed).
      2. Restore your settings and profiles from .\profiles.
      3. Install VB-Audio Virtual Cable from your own copy in .\vb-cable, after checking
         that its installer carries a valid digital signature. Windows asks for
         administrator approval for this step only. VB-Audio recommends a restart
         afterwards: the script tells you, it never restarts by itself.
      4. Check that the cable is set to 7.1 (8 channels); if not, open the Sound
         control panel and show the exact clicks, then re-check.
      5. Offer to start Cosmos.

    What this script never does: change Secure Boot, test-signing, Memory Integrity,
    Defender or any other security setting; install unsigned drivers; touch the
    RedGear / C-Media driver; restart the PC.

.PARAMETER Kit
    Kit folder. Default: the folder this script is in.
#>
[CmdletBinding()]
param(
    [string]$Kit = $PSScriptRoot
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$AppId = '{6C1C1E4B-7E5B-4E8C-9C0B-3B0A5F2C7A71}_is1'

function Say([string]$msg, [string]$color = 'Gray') { Write-Host $msg -ForegroundColor $color }
function Step([string]$msg) { Write-Host ''; Write-Host "== $msg" -ForegroundColor Cyan }
function Confirm([string]$question) {
    $a = Read-Host "$question [y/N]"
    return ($a -match '^(y|yes)$')
}

function Get-CosmosDir {
    $keys = @(
        "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId",
        "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId",
        "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\$AppId"
    )
    foreach ($key in $keys) {
        $p = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue
        if ($p -and $p.PSObject.Properties['InstallLocation'] -and (Test-Path (Join-Path $p.InstallLocation 'cosmos-cli.exe'))) {
            return $p.InstallLocation.TrimEnd('\')
        }
    }
    return $null
}

function Test-VBCable {
    $d = Get-CimInstance -ClassName Win32_SoundDevice -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'VB-Audio' -or $_.Manufacturer -match 'VB-Audio' }
    return [bool]$d
}

function Test-Sha256([string]$file) {
    # make-kit.ps1 writes SHA256SUMS.txt; detects a damaged or swapped file on the kit drive.
    $sums = Join-Path $Kit 'SHA256SUMS.txt'
    if (-not (Test-Path $sums)) { Say "  (no SHA256SUMS.txt in the kit; skipping integrity check)" 'Yellow'; return $true }
    $name = Split-Path $file -Leaf
    $line = Get-Content $sums | Where-Object { $_ -match ('\s\*?' + [regex]::Escape($name) + '$') } | Select-Object -First 1
    if (-not $line) { Say "  ($name is not listed in SHA256SUMS.txt)" 'Yellow'; return $true }
    $want = ($line -split '\s+')[0].ToLower()
    $have = (Get-FileHash -Algorithm SHA256 -Path $file).Hash.ToLower()
    if ($want -ne $have) { Say "  $name does NOT match its recorded SHA-256. The file was changed or damaged; not using it." 'Red'; return $false }
    Say "  $name SHA-256 OK" 'Green'
    return $true
}

Say "Cosmos 7.1 - setup after Windows reinstall" 'White'
Say "Kit folder: $Kit"
if (-not (Test-Path $Kit)) { throw "Kit folder not found: $Kit" }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($admin) {
    Say "Note: this window runs as administrator. That works, but it is not needed; Windows asks for approval only for the cable driver." 'Yellow'
}

# ---------------------------------------------------------------------------------------
Step '1/5  Cosmos 7.1 application'
$cosmos = Get-CosmosDir
if ($cosmos) {
    Say "  already installed in $cosmos" 'Green'
} else {
    $setup = Get-ChildItem -Path $Kit -Filter 'Cosmos-7.1-*setup.exe' -File -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
    if (-not $setup) { throw "No Cosmos-7.1-*-setup.exe in $Kit. Re-create the kit with make-kit.ps1." }
    if (-not (Test-Sha256 $setup.FullName)) { throw 'Cosmos installer failed the integrity check.' }
    Say "  installing $($setup.Name) for the current user ..."
    $p = Start-Process -FilePath $setup.FullName -ArgumentList '/SILENT', '/CURRENTUSER', '/NORESTART', '/SUPPRESSMSGBOXES' -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "Cosmos installer exited with code $($p.ExitCode)." }
    $cosmos = Get-CosmosDir
    if (-not $cosmos) { throw 'Cosmos installed, but its install folder could not be found in the registry.' }
    Say "  installed in $cosmos" 'Green'
}
$cli = Join-Path $cosmos 'cosmos-cli.exe'

# ---------------------------------------------------------------------------------------
Step '2/5  Settings and profiles'
$prof = Join-Path $Kit 'profiles'
$marker = Join-Path $env:APPDATA 'CosmosAudio\.restored-from-kit'
if (-not (Test-Path $prof)) {
    Say '  no profiles folder in the kit; Cosmos will start with its built-in presets' 'Yellow'
} elseif (Test-Path $marker) {
    Say '  already restored earlier (delete %APPDATA%\CosmosAudio\.restored-from-kit to restore again)' 'Green'
} else {
    & $cli restore $prof
    if ($LASTEXITCODE -ne 0) { throw "Restoring profiles failed (exit $LASTEXITCODE)." }
    New-Item -ItemType File -Path $marker -Force | Out-Null
    Say '  restored' 'Green'
}

# ---------------------------------------------------------------------------------------
Step '3/5  VB-Audio Virtual Cable (signed virtual 7.1 device)'
if (Test-VBCable) {
    Say '  already installed' 'Green'
} else {
    $zip = Get-ChildItem -Path (Join-Path $Kit 'vb-cable') -Filter '*.zip' -File -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $zip) {
        Say '  Your kit has no VB-CABLE package (vb-cable\*.zip).' 'Red'
        Say '  Download "VBCABLE_Driver_Pack" from the official site vb-audio.com (Cable), put the zip in'
        Say "  $(Join-Path $Kit 'vb-cable') and run this script again."
        exit 1
    }
    if (-not (Test-Sha256 $zip.FullName)) { throw 'VB-CABLE package failed the integrity check.' }
    $tmp = Join-Path $env:TEMP 'CosmosKit-vbcable'
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
    Expand-Archive -Path $zip.FullName -DestinationPath $tmp
    $exeName = 'VBCABLE_Setup_x64.exe'
    if (-not [Environment]::Is64BitOperatingSystem) { $exeName = 'VBCABLE_Setup.exe' }
    $exe = Get-ChildItem -Path $tmp -Filter $exeName -Recurse -File | Select-Object -First 1
    if (-not $exe) { throw "$exeName not found inside $($zip.Name)." }

    $sig = Get-AuthenticodeSignature -FilePath $exe.FullName
    if ($sig.Status -ne 'Valid') {
        throw "The VB-CABLE installer's digital signature is not valid ($($sig.Status)). Not running it. Download a fresh copy from vb-audio.com."
    }
    Say "  signature: Valid" 'Green'
    Say "  signed by: $($sig.SignerCertificate.Subject)"
    if ($sig.SignerCertificate.Subject -notmatch 'VB-Audio|Burel') {
        Say '  The signer is not VB-Audio. Check the name above carefully before continuing.' 'Yellow'
    }
    Say '  The VB-CABLE installer opens next. Windows asks for administrator approval;'
    Say '  then click "Install Driver" and wait for "Installation complete".'
    if (-not (Confirm '  Run the VB-CABLE installer now?')) { Say '  Skipped. Run this script again when you are ready.' 'Yellow'; exit 0 }
    Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -Verb RunAs -Wait
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-VBCable) {
        Say '  VB-CABLE installed.' 'Green'
    } else {
        Say '  VB-CABLE does not show up yet.' 'Yellow'
    }
    Write-Host ''
    Say 'RESTART NEEDED: VB-Audio recommends restarting Windows after installing the cable.' 'Yellow'
    Say 'Restart the PC yourself when convenient, then run setup-after-reinstall again to finish.' 'Yellow'
    Say '(This script does not restart the PC.)'
    exit 0
}

# ---------------------------------------------------------------------------------------
Step '4/5  Is the cable set to 7.1?'
while ($true) {
    & $cli check-setup
    $code = $LASTEXITCODE
    if ($code -eq 0) { Say '  ready' 'Green'; break }
    if ($code -eq 2) {
        Say '  Windows reports no virtual cable yet. If you just installed it, restart the PC and run this script again.' 'Yellow'
        exit 0
    }
    if ($code -ne 3) { throw "check-setup failed (exit $code)." }
    Say ''
    Say '  Set the cable to 7.1 (one-time, about 30 seconds):' 'White'
    Say '   a. In the window that opens, tab Playback: right-click "CABLE Input" > Configure Speakers.'
    Say '   b. Choose "7.1 Surround" > Next > Next > Finish.'
    Say '   c. Right-click "CABLE Input" > Properties > Advanced > "24 bit, 48000 Hz" > OK.'
    Say '   d. Right-click "CABLE Input" > Set as Default Device (or pick it inside each game).'
    Say '   e. Do the same 48000 Hz step for your headset.'
    Start-Process 'control.exe' -ArgumentList 'mmsys.cpl,,0'
    $a = Read-Host '  Press Enter to check again (or type q to stop)'
    if ($a -eq 'q') { exit 0 }
}

# ---------------------------------------------------------------------------------------
Step '5/5  Done'
Say 'In games: choose speaker / home theatre / 7.1 output and turn the game''s own HRTF or' 'White'
Say 'headphone mode off, so Cosmos does the spatial processing.' 'White'
Say 'Security settings were not changed: Secure Boot, Memory Integrity and anti-cheat keep working.'
if (Confirm 'Start Cosmos now?') { Start-Process (Join-Path $cosmos 'cosmos.exe') }
