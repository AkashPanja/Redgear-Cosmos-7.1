# Cosmos 7.1 — User Guide

Cosmos turns a game's 7.1 surround sound into 3D sound on your headphones, and makes
footsteps easier to hear without moving them. It was made for the **RedGear Cosmo 7.1**
USB headset after its own software stopped being available, but it works with any
headset or headphones on Windows 10 and 11.

![Cosmos Home page](images/guide/01-home.jpg)

> Cosmos is an independent, free project. It is not made by or affiliated with RedGear or
> C-Media. It installs no drivers of its own, and changes no security settings: Secure
> Boot, Memory Integrity, Defender and anti-cheat (Vanguard, Ricochet, BattlEye) keep working.

---

## How it works

```
Game (7.1)  ──►  CABLE Input (VB-CABLE)  ──►  Cosmos  ──►  your headset (3D stereo)
```

Windows plays the game into a free **virtual 7.1 cable**. Cosmos listens to that cable,
places the eight speakers around your head, lifts footsteps, and plays the result on
your headset. You need the cable because most USB headsets only accept stereo, so games
would otherwise never send 7.1.

---

## 1. Install the virtual 7.1 cable (once)

1. Download **VB-CABLE Driver Pack** from the official site:
   <https://vb-audio.com/Cable/>. It is free (donationware), signed by its publisher.
2. Unzip it, right-click **VBCABLE_Setup_x64.exe** → **Run as administrator** →
   **Install Driver**.
3. **Restart Windows.**

## 2. Set up Windows sound (once)

Press **Win + R**, type `mmsys.cpl`, press **Enter**. On the **Playback** tab:

**CABLE Input** (the virtual cable):

1. Select it and click **Set Default**: it gets a green tick.
2. Click **Configure** → choose **7.1 Surround** → **Next** until **Finish**.
3. **Properties** → **Advanced** → a **48000 Hz** format (e.g. *24 bit, 48000 Hz*) → **OK**.
4. **Properties** → **Spatial sound** → **Off**.

**Your headset** (for the RedGear Cosmo: *Speakers (USB Audio Device)*):

1. **Properties** → **Advanced** → **48000 Hz**.
2. **Properties** → **Spatial sound** → **Off**.

Also turn **off** any surround in other headset software (RedGear / Xear, Dolby Access,
DTS Sound Unbound), so the sound is not made 3D twice.

## 3. Install Cosmos

1. Run **Cosmos-7.1-0.1.0-setup.exe**. No administrator rights are needed.
2. Windows SmartScreen may say *"Windows protected your PC"*, because the installer is not
   code-signed. Click **More info** → **Run anyway**.
3. Click through the installer and leave **Launch Cosmos 7.1** ticked.

Cosmos finds the cable and the headset by itself, turns spatial sound on, and starts with
Windows from then on. Closing the window keeps it running in the notification area (the
red cat icon next to the clock); click that icon to open it again.

## 4. Set up your game

In the game's **audio settings**:

* **Speaker setup / output:** **7.1**, **Surround** or **Home theatre**. Not *Stereo* and
  not *Headphones*.
* **HRTF / 3D audio / Binaural / Headphone mode:** **Off**. Cosmos does this part.
* **Restart the game**: many games only read the speaker setup when they start.

**Check that it worked:** play, then look at **Home → Game audio** (in the row of live
numbers). It must say **7.1 surround**.

* **Stereo only**: the game is still sending stereo, so nothing can sound behind you.
  Check the game's speaker setting again, and that *CABLE Input* is configured as 7.1.
  Cosmos also shows a yellow notice when this happens.
* **silent**: the game is not playing into the cable. Make *CABLE Input* the default
  device (step 2) or pick it in the game's audio-device option.

---

## The pages

### Home

![Home](images/guide/01-home.jpg)

* **Spatial sound** switch: turns the 3D processing on and off.
* **Sound mode:**
  * **Competitive FPS:** clearest footsteps, explosions tamed, dry room.
  * **Natural:** balanced, a natural sense of space.
  * **Cinematic:** full dynamics and a bigger room, for films and story games.
  * **Custom:** your own settings from the Gaming and Spatial pages.
* **Footstep clarity**, **Loud-event control**, **Front / back separation**, **Room**:
  the everyday adjustments. *Front / back separation* between **1.2 and 1.5** suits most
  people. Raise it if sounds behind you seem to come from the front.
* **Boost** (the tall vertical bar): makes everything up to 12 dB louder. Drag it up; double-click
  to turn it off. Loud peaks are held back so they do not distort, and *Limiting* appears while
  that happens. Raise it a little at a time: quiet and loud sounds move closer together, and high
  volume can harm your hearing.
* **A/B compare:** plain stereo with no processing, to hear the difference.
* The labels around the headset open the matching page.
* Below: live numbers (latency, load, dropouts, game audio, footsteps recognised), level
  meters for every channel, and the audio routing (which devices Cosmos uses).

### Spatial sound


Where the eight virtual speakers sit around your head (drag them), and how they are
rendered: front/back cue strength, width, room, distance, bass and the 3D filter set
(HRTF). You can load your own measured HRTF as a `.sofa` file.

### Gaming


* **Footstep clarity & dynamics:** lifts quiet, sudden sounds and pushes back steady noise
  such as rain, wind and engines.
* **Footstep detection:** recognises footsteps and lifts just those, on the channels they
  come from, so their direction is kept. *Detection sensitivity* sets how readily it
  reacts.
* **Live activity:** what the processing is doing right now.

### Equalizer


A parametric equaliser after the 3D stage, for headphone correction and taste. Drag the
points, or use the presets. **Auto preamp** prevents clipping. Changing the EQ never moves
sounds.

### Test lab


Blind listening tests: you hear a sound, then click where it came from. Cosmos scores how
accurately you place sounds with your settings against a plain reference. Use it to check
that a change really helps *you*. Results can be saved as a CSV file.

### Settings


* **Startup:** start with Windows, turn spatial sound on automatically, keep running when
  the window is closed.
* **Sound:** follow the Windows volume keys, headset name.
* **Advanced:** buffer sizes, turning each processing stage on or off, saving and loading
  profiles, exporting an HRIR for HeSuVi, and a factory reset.

---

## Troubleshooting

| Problem | What to do |
|---|---|
| No sound at all | Check *CABLE Input* is the **default** playback device and the headset is chosen in **Home → Audio routing → Headset output**. Click **Auto-detect**. |
| "Game audio: Stereo only" | Set the game's speakers to **7.1 / Surround**, then restart the game. Check *CABLE Input* is set to **7.1 Surround** under **Configure**. |
| Footsteps behind you sound in front | First make sure Game audio shows **7.1 surround**. Then raise **Front / back separation** (Home) to about 1.5, and check with the **Test lab**. |
| Clicks, crackle or a buzz | Look at **Dropouts** on Home. A few at start-up are normal. If the number keeps climbing, raise **Settings → Advanced → Sync cushion** (e.g. to 30 ms) (Cosmos already enlarges it by itself after dropouts). Close other audio-heavy apps. |
| Sound is doubled or smeared | Turn off the game's own HRTF/3D headphone mode, Windows **Spatial sound** and the headset software's surround. Only Cosmos should do 3D. |
| "…runs at … Hz but Cosmos is set to 48000 Hz" | Set **both** *CABLE Input* and the headset to **48000 Hz** (step 2). |
| Volume keys do nothing | Turn on **Settings → Follow Windows volume**. |
| Window disappeared | Cosmos is still running: click the red cat icon in the notification area (next to the clock), or start *Cosmos 7.1* from the Start menu. |

**Uninstall:** **Settings → Apps → Installed apps → Cosmos 7.1 → Uninstall.** VB-CABLE is
removed separately: run its setup again as administrator and click **Remove Driver**.
After that, set your headset back as the default playback device.
