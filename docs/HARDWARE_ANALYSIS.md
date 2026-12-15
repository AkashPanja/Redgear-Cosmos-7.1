# Hardware & Legacy Software Analysis

Source analysed: `RedGear_Cosmo_7.1-Hafix786.7z` (password-protected, 12,275 files).
The analysis was done **offline, in an isolated Linux container**. No file was executed and
no driver was installed. The original archive is untouched; it is **not** committed to this
repository (it contains proprietary C-Media binaries).

Legend: **[C]** = confirmed from file evidence · **[A]** = assumption / inference ·
**[T]** = must be tested on the real headset.

## 1. Package layout [C]

```
RedGear Cosmo 7.1/
  Setup.exe, AUTORUN.INF            OS selector (XP/WIN7/WIN8/WIN81/WIN10)
  CmiMergeSetup.ini                 OEM branding: "RedGear COSMO 7.1", publisher "Redwood Interactive",
                                    HWCHECKMODE="USB"
  WIN7/ WIN8/ WIN10/                InstallShield packages (data1.cab/data2.cab = installer support only)
    Program/                        CmEnhance.exe (tray), CmeAuVist*.exe, CmElv*.exe (elevation helper), DIFxAPI
    SoftwareDriver/Driver/
      CMUAC.inf / cmuac.cat         Driver package, DriverVer=02/13/2015, 8.1.12.26, Provider C-MEDIA
      X64|X86/CMUAC.sys             Kernel USB Audio Class 1.0/2.0 driver (file ver 8.1.0014.7337)
      X64|X86/CMEffectAPO.dll       User-mode Audio Processing Objects (GFX + LFX), "Xear" DSP
      X64|X86/CMCplExt.dll          Sound control-panel property-page extension
    SoftwareDriver/DLL/CPL/x64|x86/
      FaceLift_x64.exe              Control panel UI ("FaceLift" skin engine, .cml/.xaml skins)
      Driver/.../osConfLib.dll      Config library: endpoint volume + DeviceIoControl to the driver
      FactoryDefault.xml, profile/  Default parameter sets (Music / Movie / HiFi)
      Information.info              GFX/LFX module version 6.0.11.1103 (2011-11-03)
```

## 2. Hardware identity

| Item | Finding | Status |
|---|---|---|
| USB controller vendor | C-Media Electronics (VID `0x0D8C`) | [C] INF |
| Supported PIDs in INF | 0D8C: 0301, 0302, 0102, 016F, 0012, 0311 (CM6610A), 0312 (CM6620A), 0023, 0024, 0065; 147A:E055; 145F:01B4 | [C] |
| Exact PID of the RedGear Cosmo 7.1 | **Unknown** – the INF is a generic C-Media list; the package icon is `cmeau6620.ico` | [A] — likely a CM66xx/CM108-class chip, **[T]** read `Device Manager → Details → Hardware Ids` |
| USB audio class | UAC 1.0/2.0 ("C-MEDIA USB Audio Class 1.0 and 2.0 Device Driver") | [C] |
| Physical channels | **Unknown**. The driver has registry switches `Disable2ChOutSupported`, `Disable4ChOutSupported`, `Disable6ChOutSupported`, `Disable8ChOutSupported`, meaning the *driver* can present 2/4/6/8-ch render formats | [C] strings |
| Physical 7.1 drivers in the earcups | Not plausible for this product class; "7.1" is virtual (Xear Surround Headphone / Virtual Speaker Shifter APO) | [A] strong |
| Hardware DSP | `HWEQBassControl`, `HWEQTrebleControl`, `IsSupportXearSurround71`, `XearSurround71Control` exist in osConfLib.dll; UI pages `apoHeadPhoneHWEQ.cml` | [C] names; whether *this* chip implements them is [T] |
| Vendor control path | Private kernel interfaces `\CMEnumPrivateInterface`, `\CMASIOPrivateInterface` reached with `DeviceIoControl` from osConfLib.dll | [C] |
| HID | No HID code in the C-Media user-mode tools (no `HidD_*` imports). Volume/mute buttons on C-Media chips are normally a standard HID Consumer Control interface handled by Windows' inbox `hidclass` | [A] **[T]** check for a `HID-compliant consumer control device` with the same VID/PID |
| Jack/LED handling | `NeedMuteLED`, `ReverseMuteLED`, `SetJackConnect`, `SupportHPOut`, `SupportSpdifOut` | [C] strings (generic for the driver family) |

### What has to be tested on the real headset [T]

Run `cosmos-cli probe` (see `TESTING.md`) and, optionally, *USB Device Tree Viewer* on Windows:

1. VID/PID and interface list (audio control, audio streaming, HID).
2. Render formats the **inbox Windows `usbaudio.sys`/`usbaudio2.sys`** driver exposes
   (expected: 2 ch, 44.1/48 kHz, 16-bit). If the descriptor already offers 8 ch, Windows will
   show a 7.1 speaker configuration without any vendor driver.
3. Whether a HID consumer-control interface exists (volume wheel / mute).
4. Whether the mic is mono 16-bit 44.1/48 kHz.

## 3. Driver architecture [C]

```
 Game / App (WASAPI, 8-ch float mix when endpoint is 7.1)
        │
 Windows audio engine (audiodg.exe)
   ├─ SFX/LFX  : CMEffectLFX  {B48DEA3F-D962-425a-8D9A-9A5BB37A9904}  per-stream
   └─ MFX/GFX  : CMEffectGFX  {B4184CB7-DB0A-48de-B597-571AFF61718A}  global, does 8→2 virtualisation
        │
 CMUAC.sys (PortCls miniport + USB streaming, exposes 2/4/6/8-ch formats, ASIO private iface)
        │
 USB isochronous OUT → C-Media codec (stereo DAC) → headphones
```

INF evidence:

* `[SysFx.AddReg]` registers FX\0 with `PKEY_FX_StreamEffectClsid`, `PKEY_FX_ModeEffectClsid`,
  `PKEY_FX_UiClsid`; processing modes `AUDIO_SIGNALPROCESSINGMODE_DEFAULT`.
* `KSNODETYPE_HEADPHONES`, `KSNODETYPE_SPEAKER`, `KSNODETYPE_SPDIF_INTERFACE`,
  `KSNODETYPE_MICROPHONE` endpoints.

**Key architectural point [C+A]:** the vendor kernel driver lets a stereo USB device present
an **8-channel endpoint**; the GFX APO then folds 8 → 2 channels binaurally. With the inbox
Microsoft driver the endpoint is stereo-only, so games down-mix to stereo themselves and the
discrete rear/side information is lost *before* any software can virtualise it. Any
replacement must therefore provide an 8-channel endpoint some other way (see `RESEARCH.md §5`).

## 4. Legacy DSP features [C]

Effect names (CMCplExt.dll, skins): *7.1 Virtual Speaker Shifter*, *Xear Surround Headphone*,
*Xear Surround Speaker*, *Xear Surround Max*, *Xear Dynamic Bass*, *Xear Smart Volume*,
*Xear Audio Brilliant*, *Xear Voice Clarity*, *Environment (EM) reverb*, 10-band EQ, plus
licensed-but-OEM-gated *Dolby Headphone / PLIIx*, *DTS Surround Sensation*.

APO class names (RTTI in CMEffectAPO.dll): `CXearSurrLib`, `CSpeakerShifterLib`,
`CVirtualBassLib`, `CReverbLib`, `CEnvFXReverb`, `CI3DL2ReverbCtl`, `CEax1ReverbCtl`,
`CEax2ReverbCtl`, `CHSSwReverb`, `CMicLFXLib` (AEC/beam-forming/noise reduction).

### Virtual Speaker Shifter parameters (FactoryDefault.xml) [C]

| Property | Default | Meaning (inferred [A]) |
|---|---|---|
| `Enable_SS_LFX` | 1 | Enable speaker shifter in the LFX |
| `SS_LF_DIST`, `SS_RF_DIST`, `SS_LS_DIST`, `SS_RS_DIST`, `SS_LB_DIST`, `SS_RB_DIST`, `SS_C_DIST` | 26 | Per-virtual-speaker distance / level index |
| `SS_LFE_DIST` | 24 | Subwoofer distance / level |
| `Enable_Channel_COPY_LFX` | 1 | Copy (up-mix) stereo into the 8 virtual speakers |

The UI (`apoHeadPhoneVirtual.cml`) exposes clockwise / counter-clockwise rotation, "wise
around" (automatic rotation), manual drag of L, R, C, Ls, Rs, Lb, Rb, Sw around a head, and per
speaker gain in **–13 … +4 dB**. So the legacy model is: *8 virtual loudspeakers on a ring at
movable azimuths with per-speaker level*, i.e. azimuth-only, no elevation.

### Environment reverb [C]

Presets are the 26 classic EAX/I3DL2 environments (Generic, Padded Cell, Room, Bathroom,
Living Room, Stone Room, Auditorium, Concert Hall, Cave, Arena, Hangar, Carpeted Hallway,
Hallway, Stone Corridor, Alley, Forest, City, Mountains, Quarry, Plain, Parking Lot, Sewer
Pipe, Under Water, Drugged, Dizzy, Psychotic) with `RFX_ENVIRONMENT` and `RFX_ROOMSIZE`.
The "Movie" profile enables environment 8 (Bathroom-class) reverb — long reverb is harmful to
localisation in competitive games, so our design keeps room simulation short and optional.

### Profiles [C]

`Music.profile`, `Movie.profile`, `HiFi.profile` — 10-band graphic EQ (`EQ_Slider1..10`,
integer dB) + EM reverb. No gaming / footstep profile exists in this release.

## 5. What we can and cannot reuse

* **Cannot reuse** any C-Media binary or table: proprietary, 32/64-bit Windows-only, kernel
  driver last signed in 2015, and the 2011 APO DSP. We do not install CMUAC.sys on the main
  Windows installation (instruction #14); it is not needed because the device is UAC-compliant.
* **Reuse as reference**: channel layout (L R C LFE Lb Rb Ls Rs), per-speaker gain range
  (–13…+4 dB), azimuth-rotatable speaker ring, EQ band count (≥10), reverb as optional effect.
* **Hardware EQ / Xear71 hardware switch** require the vendor kernel driver's private
  IOCTL interface. Without that driver they are unavailable; we implement EQ in software
  instead (documented limitation).

## 6. Additional testing required

| Question | How |
|---|---|
| Exact PID / chip | Device Manager → Hardware Ids; `cosmos-cli probe` |
| Native channel count & rates | `cosmos-cli probe` (lists every supported config) |
| HID buttons | Device Manager → Human Interface Devices with VID_0D8C |
| Frequency response of the drivers | Measurement rig (IEC 60318-4 coupler or a calibrated mic in a flat-plate fixture) — needed for a headset-specific correction EQ; until then a neutral preset is used |
| Legacy-vs-new comparison | Install the legacy package **only in a disposable Windows VM / spare PC** with USB passthrough, record the 8-ch test sweep through both chains with a loopback recorder (see `TESTING.md`) |
