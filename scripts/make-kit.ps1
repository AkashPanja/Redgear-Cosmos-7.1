<#
.SYNOPSIS
    Cosmos 7.1 - build (or refresh) your "CosmosKit" for reinstalling Windows.

.DESCRIPTION
    Run this on your working Windows, as your normal user. It creates:

        <Kit>\
          setup-after-reinstall.cmd   double-click after a Windows reinstall
          setup-after-reinstall.ps1
          Cosmos-7.1-<ver>-setup.exe  the Cosmos installer
          vb-cable\<your VBCABLE_Driver_Pack zip>
          profiles\                   your settings + profiles (cosmos-cli backup)
          SHA256SUMS.txt              integrity check used by the setup script
          README.txt

    Run it again whenever you change profiles or update Cosmos; it overwrites the
    kit's copies only. Nothing here changes Windows settings, and nothing is uploaded.

    VB-Audio Virtual Cable is donationware from vb-audio.com. Download the zip
    yourself from the official site; the kit keeps your own copy for your own PC.

.PARAMETER Kit
    Destination folder, e.g. E:\CosmosKit (a USB stick or a drive that survives a
    Windows reinstall - not C:).

.PARAMETER VBCableZip
    Path to the VBCABLE_Driver_Pack*.zip you downloaded. Default: the newest one in
    your Downloads folder.

.PARAMETER Installer
    Path to Cosmos-7.1-*-setup.exe. Default: the newest one in ..\out next to this
    script, then the script's own folder.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Kit,
    [string]$VBCableZip,
    [string]$Installer
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
$AppId = '{6C1C1E4B-7E5B-4E8C-9C0B-3B0A5F2C7A71}_is1'

function Say([string]$msg, [string]$color = 'Gray') { Write-Host $msg -ForegroundColor $color }

function Find-Newest([string[]]$dirs, [string]$filter) {
    foreach ($d in $dirs) {
        if ($d -and (Test-Path $d)) {
            $f = Get-ChildItem -Path $d -Filter $filter -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1
            if ($f) { return $f.FullName }
        }
    }
    return $null
}

function Get-CosmosCli {
    $keys = @(
        "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId",
        "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId",
        "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\$AppId"
    )
    foreach ($key in $keys) {
        $p = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue
        if ($p -and $p.PSObject.Properties['InstallLocation']) {
            $c = Join-Path $p.InstallLocation 'cosmos-cli.exe'
            if (Test-Path $c) { return $c }
        }
    }
    $c = Join-Path $PSScriptRoot '..\target\release\cosmos-cli.exe'
    if (Test-Path $c) { return (Resolve-Path $c).Path }
    return $null
}

$sysDrive = $env:SystemDrive.TrimEnd('\')
$kitFull = [IO.Path]::GetFullPath($Kit)
if ($kitFull.StartsWith($sysDrive, [StringComparison]::OrdinalIgnoreCase)) {
    Say "Warning: $kitFull is on the Windows drive ($sysDrive). A reinstall may erase it; copy the kit to a USB stick or another drive afterwards." 'Yellow'
}
New-Item -ItemType Directory -Force -Path $kitFull, (Join-Path $kitFull 'vb-cable'), (Join-Path $kitFull 'profiles') | Out-Null

# 1. setup scripts
foreach ($f in 'setup-after-reinstall.ps1', 'setup-after-reinstall.cmd') {
    Copy-Item -Path (Join-Path $PSScriptRoot "kit\$f") -Destination $kitFull -Force
}
Say "scripts copied" 'Green'

# 2. Cosmos installer
if (-not $Installer) { $Installer = Find-Newest @((Join-Path $PSScriptRoot '..\out'), $PSScriptRoot) 'Cosmos-7.1-*setup.exe' }
if (-not $Installer -or -not (Test-Path $Installer)) {
    throw 'Cosmos installer not found. Build it (iscc installer\cosmos.iss) or pass -Installer <path>.'
}
Get-ChildItem -Path $kitFull -Filter 'Cosmos-7.1-*setup.exe' -File | Remove-Item -Force
Copy-Item -Path $Installer -Destination $kitFull -Force
Say "installer: $(Split-Path $Installer -Leaf)" 'Green'

# 3. VB-CABLE package (your own download)
if (-not $VBCableZip) { $VBCableZip = Find-Newest @((Join-Path $env:USERPROFILE 'Downloads')) 'VBCABLE_Driver_Pack*.zip' }
if ($VBCableZip -and (Test-Path $VBCableZip)) {
    Get-ChildItem -Path (Join-Path $kitFull 'vb-cable') -Filter '*.zip' -File | Remove-Item -Force
    Copy-Item -Path $VBCableZip -Destination (Join-Path $kitFull 'vb-cable') -Force
    Say "VB-CABLE: $(Split-Path $VBCableZip -Leaf)" 'Green'
} elseif (Get-ChildItem -Path (Join-Path $kitFull 'vb-cable') -Filter '*.zip' -File) {
    Say 'VB-CABLE: keeping the copy already in the kit' 'Green'
} else {
    Say 'VB-CABLE: not found. Download VBCABLE_Driver_Pack from vb-audio.com and run this again (or pass -VBCableZip).' 'Yellow'
}

# 4. settings + profiles
$cli = Get-CosmosCli
if ($cli) {
    & $cli backup (Join-Path $kitFull 'profiles')
    if ($LASTEXITCODE -ne 0) { throw "cosmos-cli backup failed (exit $LASTEXITCODE)." }
} else {
    Say 'cosmos-cli.exe not found (is Cosmos installed?); profiles not backed up.' 'Yellow'
}

# 5. checksums of the binaries
$lines = Get-ChildItem -Path $kitFull -Recurse -File -Include '*.exe', '*.zip' | ForEach-Object {
    '{0} *{1}' -f (Get-FileHash -Algorithm SHA256 -Path $_.FullName).Hash.ToLower(), $_.Name
}
Set-Content -Path (Join-Path $kitFull 'SHA256SUMS.txt') -Value $lines -Encoding ASCII

@"
CosmosKit - Cosmos 7.1 setup for a fresh Windows install
=========================================================
After reinstalling Windows, double-click setup-after-reinstall.cmd (as your normal user).
It installs Cosmos, restores your profiles, installs VB-Audio Virtual Cable (Windows asks
for approval; restart afterwards and run it once more) and helps you set the cable to 7.1.

No security setting is changed: Secure Boot, Memory Integrity, Defender and anti-cheat
(Vanguard, Ricochet, BattlEye) keep working.

Refresh this kit after changing profiles: Cosmos > Advanced > "Back up settings + profiles"
(folder: this kit's profiles folder) or run scripts\make-kit.ps1 again.
Created: $(Get-Date -Format 'yyyy-MM-dd HH:mm')
"@ | Set-Content -Path (Join-Path $kitFull 'README.txt') -Encoding UTF8

Say ''
Say "Kit ready: $kitFull" 'White'
