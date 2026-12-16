# Virtual 7.1 device and reinstall kit

Cosmos needs an 8-channel playback device for games to render 7.1 into, because the
RedGear/C-Media headset exposes a stereo endpoint (see HARDWARE_ANALYSIS.md). This
document explains which device is used, why, and how the setup comes back after
reinstalling Windows.

## Decision: VB-Audio Virtual Cable, not a driver of our own

| Option | Cost | Works with Secure Boot / Memory Integrity | Works with Vanguard, Ricochet, BattlEye | Survives Windows reinstall |
|---|---|---|---|---|
| Own SysVAD-based driver, **test-signed** | free | **No**: test signing cannot be enabled while Secure Boot is on | **No**: these anti-cheat systems refuse Test Mode and/or require Secure Boot | with a script, but needs Secure Boot off every time |
| Own driver, attestation-signed by Microsoft | EV certificate (yearly fee) | yes | yes | yes |
| **VB-Audio Virtual Cable** (chosen) | free (donationware) | **yes**: signed by its publisher | **yes**: an ordinary signed audio driver | **yes**: CosmosKit (below) |
| RedGear driver set to 7.1 + loopback | free | yes | yes | yes, but only if `cosmos-cli devices` shows the RedGear endpoint offering 8 channels (not confirmed) |

The user plays Valorant (Vanguard), Call of Duty Warzone (Ricochet) and GTA V Online
(BattlEye). Vanguard on Windows 11 and recent Call of Duty titles require Secure Boot,
and these anti-cheat systems commonly block Test Mode. A test-signed driver would mean
switching Secure Boot and test mode off and on around every gaming session, so that
route was dropped before any driver code was written.

Cosmos itself is a normal user-mode program (WASAPI capture and render). It installs no
driver and hooks no game, so anti-cheat has nothing to object to.

## How Cosmos uses the cable

```
Game ──7.1──▶ "CABLE Input" (playback endpoint, configured as 7.1 Surround)
                   │ VB-CABLE copies the audio internally
                   ▼
              "CABLE Output" (recording endpoint) ──▶ Cosmos ──stereo──▶ headset
```

`cosmos-audio/src/routing.rs` picks the source automatically:

1. a cable **recording** endpoint that reports 8 channels (steady device clock), else
2. **loopback** of a cable **playback** endpoint that reports 8 channels. WASAPI loopback
   uses the endpoint's mix format, which is exactly what *Configure speakers → 7.1* sets,
   else
3. the cable's recording side, with a warning that the cable is still stereo and the exact
   clicks to fix it.

The headset is the first non-cable render device that looks like a USB headset, then the
default output. The cable is never chosen as the headset.

Saved devices are re-attached **by id, then by name**. Endpoint ids change after a Windows
reinstall or when a USB headset moves to another port, but names such as
"CABLE Output (VB-Audio Virtual Cable)" do not. A remembered headset that is merely
unplugged stays selected and shows "(not connected)" instead of being replaced.

`cosmos-cli check-setup` prints the same diagnosis and exits with 0 (ready),
2 (no cable) or 3 (cable not set to 7.1). The reinstall script uses it.

## CosmosKit: one folder that rebuilds the setup after a Windows reinstall

Keep it on a USB stick or a drive that is not reformatted.

```
CosmosKit\
  setup-after-reinstall.cmd    double-click this after reinstalling Windows
  setup-after-reinstall.ps1
  Cosmos-7.1-<ver>-setup.exe
  vb-cable\VBCABLE_Driver_Pack<ver>.zip   your own download from vb-audio.com
  profiles\                    settings.json, current_profile.json, profiles\*.json
  SHA256SUMS.txt               integrity check of the .exe and .zip
  README.txt
```

### Creating or refreshing the kit (on your working Windows)

1. Download *VBCABLE_Driver_Pack* from the official site vb-audio.com (Cable section).
   It is donationware; the kit keeps your own copy for your own PC and is not shared.
2. Run, from the Cosmos install folder or the repository:

   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\make-kit.ps1 -Kit E:\CosmosKit `
       -Installer <path>\Cosmos-7.1-0.1.0-setup.exe
   ```

   `-VBCableZip` defaults to the newest `VBCABLE_Driver_Pack*.zip` in Downloads.
   `-ExecutionPolicy Bypass` affects that one PowerShell process only.
3. After changing profiles later, either run `make-kit.ps1` again or use
   *Cosmos → Advanced → Backup for Windows reinstall* with the folder `E:\CosmosKit\profiles`.

### After reinstalling Windows

Double-click `setup-after-reinstall.cmd` as your normal user. Every step is skipped when
already done, so the script is simply run again after the restart.

| Step | What happens | Admin? |
|---|---|---|
| 1 | Installs Cosmos for the current user (`/SILENT /CURRENTUSER`), after checking the installer's SHA-256 | no |
| 2 | `cosmos-cli restore profiles` (the old configuration, if any, is copied aside first) | no |
| 3 | Unpacks your VB-CABLE zip, checks its SHA-256 **and** that `VBCABLE_Setup_x64.exe` has a valid Authenticode signature, shows the signer, asks, then runs it. **Restart needed**; the script says so and never restarts by itself | Windows asks once |
| 4 | `cosmos-cli check-setup`; if the cable is still stereo it opens the Sound control panel, lists the clicks (CABLE Input → Configure speakers → 7.1 Surround; Advanced → 48000 Hz; Set as default) and re-checks | no |
| 5 | Offers to start Cosmos | no |

What survives a reinstall on its own: Secure Boot and other firmware settings. Nothing in
the kit changes them.

### What the scripts never do

* change Secure Boot, test signing, Memory Integrity, Defender or the execution policy;
* install an unsigned driver, or run an installer whose signature is not valid;
* touch the RedGear / C-Media driver;
* restart the PC;
* upload anything.

## In-game settings

| Game | Setting |
|---|---|
| Valorant | Turn the game's HRTF off. Whether Valorant outputs discrete 7.1 or stereo is not confirmed here: check the channel meters on the Cosmos Dashboard while playing. |
| Warzone | Audio mix / speaker mode for home theatre or speakers, not its headphone mode. |
| GTA V | Audio output: 7.1 / surround. |

If a game sends only stereo, Cosmos's input meters show only FL/FR moving. Spatial
processing then works from the stereo image only (Spatial → stereo mode).

## Not verified yet

These scripts were syntax-checked and their checksum logic was tested with PowerShell 7 on
Linux. They have not yet been run on Windows. VB-CABLE's channel options were not tested
here; the routing logic handles both sides (recording or loopback) so that either 8-channel
path works.
