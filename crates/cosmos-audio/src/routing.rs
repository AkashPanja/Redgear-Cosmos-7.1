//! Automatic routing: find the virtual 7.1 cable and the headset, check that the cable really
//! carries 8 channels, and re-attach saved devices after a Windows reinstall (device ids
//! change, names do not).
//!
//! Everything here is a pure function over [`DeviceInfo`] so it can be unit-tested without
//! audio hardware.

use crate::devices::DeviceInfo;

/// Which side of a device Cosmos reads the game's 7.1 from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceSide {
    /// Recording endpoint of the cable (e.g. VB-Audio "CABLE Output").
    Capture,
    /// WASAPI loopback of the cable's playback endpoint (e.g. "CABLE Input").
    Loopback,
}

/// State of the virtual 7.1 cable as Windows reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CableStatus {
    /// No virtual cable is installed.
    NotFound,
    /// A cable exists but Windows exposes fewer than 8 channels on it: the user still has to
    /// set "7.1 Surround" in the Sound control panel.
    NotSurround { name: String, channels: u16 },
    /// A cable endpoint carries 8 channels.
    Ready { name: String, side: SourceSide },
}

impl CableStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, CableStatus::Ready { .. })
    }

    /// One-paragraph explanation for the dashboard / CLI.
    pub fn explain(&self) -> String {
        match self {
            CableStatus::NotFound => "No virtual audio cable found. Install VB-Audio Virtual Cable (free, signed by its \
                 publisher; no test mode, works with Secure Boot and anti-cheat), then click Refresh."
                .into(),
            CableStatus::NotSurround { name, channels } => format!(
                "'{name}' is installed but Windows exposes only {channels} channel(s). Open Sound settings \
                 (Win+R → mmsys.cpl) → Playback → right-click 'CABLE Input' → Configure speakers → 7.1 Surround → \
                 Next → Finish. Then set it to 48000 Hz under Properties → Advanced and click Refresh."
            ),
            CableStatus::Ready { name, side } => {
                let how = match side {
                    SourceSide::Capture => "recording side",
                    SourceSide::Loopback => "loopback of the playback side",
                };
                format!("'{name}' carries 7.1 (8 channels); Cosmos reads it via the {how}. Set the cable as the game's (or Windows' default) output.")
            }
        }
    }
}

/// Suggested routing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutingSuggestion {
    /// (side, device id) to read 7.1 from.
    pub source: Option<(SourceSide, String)>,
    /// Headset device id.
    pub output: Option<String>,
    pub cable: CableStatus,
}

/// VB-Audio's endpoint names first, then other cable-like devices.
fn cable_rank(d: &DeviceInfo) -> u8 {
    let n = d.name.to_lowercase();
    if n.contains("cable output") || n.contains("cable input") {
        0
    } else if n.contains("vb-audio") {
        1
    } else {
        2
    }
}

/// Pick a 7.1 source and a headset output.
///
/// Preference: a cable recording endpoint with 8 channels (steady device clock), then the
/// loopback of a cable playback endpoint with 8 channels (WASAPI loopback uses the endpoint's
/// mix format, i.e. exactly what "Configure speakers → 7.1" set). If no cable side has 8
/// channels the cable's recording side is still suggested so that the user can fix the
/// speaker setup and press Start.
pub fn suggest(devices: &[DeviceInfo]) -> RoutingSuggestion {
    let mut cables: Vec<&DeviceInfo> = devices.iter().filter(|d| d.looks_like_virtual_cable()).collect();
    cables.sort_by_key(|d| cable_rank(d));

    let cap8 = cables.iter().find(|d| d.max_input_channels() >= 8);
    let lb8 = cables.iter().find(|d| d.max_output_channels() >= 8);
    let (source, cable) = if let Some(d) = cap8 {
        (Some((SourceSide::Capture, d.id.clone())), CableStatus::Ready { name: d.name.clone(), side: SourceSide::Capture })
    } else if let Some(d) = lb8 {
        (Some((SourceSide::Loopback, d.id.clone())), CableStatus::Ready { name: d.name.clone(), side: SourceSide::Loopback })
    } else if let Some(d) = cables.iter().find(|d| d.max_input_channels() > 0) {
        // report the playback side's count if there is one: that is what the user configures
        let shown = cables.iter().find(|c| c.max_output_channels() > 0).map(|c| (c.name.clone(), c.max_output_channels())).unwrap_or((d.name.clone(), d.max_input_channels()));
        (Some((SourceSide::Capture, d.id.clone())), CableStatus::NotSurround { name: shown.0, channels: shown.1 })
    } else if let Some(d) = cables.first() {
        (None, CableStatus::NotSurround { name: d.name.clone(), channels: d.max_input_channels().max(d.max_output_channels()) })
    } else {
        (None, CableStatus::NotFound)
    };

    // headset: a real (non-cable) render device; USB/RedGear-looking first, then the default
    let renders: Vec<&DeviceInfo> = devices.iter().filter(|d| d.max_output_channels() > 0 && !d.looks_like_virtual_cable()).collect();
    let output = renders.iter().find(|d| d.looks_like_headset()).or_else(|| renders.iter().find(|d| d.is_default_output)).or_else(|| renders.first()).map(|d| d.id.clone());

    RoutingSuggestion { source, output, cable }
}

/// Re-attach a saved device. Returns the id to use:
/// * the saved id if that device is present,
/// * otherwise the id of a present device with the same name (ids change after a Windows
///   reinstall or when a USB headset moves to another port),
/// * otherwise `None` (device absent; the caller decides whether to auto-detect).
pub fn resolve(devices: &[DeviceInfo], saved_id: &str, saved_name: &str, want_input: bool) -> Option<String> {
    let usable = |d: &&DeviceInfo| if want_input { d.max_input_channels() > 0 } else { d.max_output_channels() > 0 };
    if !saved_id.is_empty() {
        if let Some(d) = devices.iter().filter(usable).find(|d| d.id == saved_id) {
            return Some(d.id.clone());
        }
    }
    if !saved_name.is_empty() {
        if let Some(d) = devices.iter().filter(usable).find(|d| d.name == saved_name) {
            return Some(d.id.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::ConfigRange;

    fn dev(id: &str, name: &str, out_ch: u16, in_ch: u16, usb: bool) -> DeviceInfo {
        let r = |c: u16| if c == 0 { vec![] } else { vec![ConfigRange { channels: c, min_rate: 48_000, max_rate: 48_000, format: "F32".into() }] };
        DeviceInfo {
            id: id.into(),
            name: name.into(),
            manufacturer: None,
            interface: if usb { "Usb".into() } else { "Unknown".into() },
            is_default_output: false,
            is_default_input: false,
            output_configs: r(out_ch),
            input_configs: r(in_ch),
            default_output: None,
            default_input: None,
        }
    }

    #[test]
    fn no_cable() {
        let d = vec![dev("hs", "Headset Earphone (RedGear Cosmo 7.1)", 2, 0, true), dev("spk", "Speakers (Realtek)", 2, 0, false)];
        let s = suggest(&d);
        assert_eq!(s.cable, CableStatus::NotFound);
        assert_eq!(s.source, None);
        assert_eq!(s.output.as_deref(), Some("hs"));
    }

    #[test]
    fn stereo_cable_needs_speaker_setup() {
        let d = vec![dev("ci", "CABLE Input (VB-Audio Virtual Cable)", 2, 0, false), dev("co", "CABLE Output (VB-Audio Virtual Cable)", 0, 2, false), dev("hs", "Headset (USB Audio)", 2, 0, true)];
        let s = suggest(&d);
        assert_eq!(s.cable, CableStatus::NotSurround { name: "CABLE Input (VB-Audio Virtual Cable)".into(), channels: 2 });
        assert_eq!(s.source, Some((SourceSide::Capture, "co".into())));
        assert_eq!(s.output.as_deref(), Some("hs"), "the cable must never be picked as the headset");
    }

    #[test]
    fn prefers_8ch_capture_then_loopback() {
        let hs = dev("hs", "Headset (USB Audio)", 2, 0, true);
        let d = vec![dev("ci", "CABLE Input (VB-Audio Virtual Cable)", 8, 0, false), dev("co", "CABLE Output (VB-Audio Virtual Cable)", 0, 8, false), hs.clone()];
        let s = suggest(&d);
        assert_eq!(s.source, Some((SourceSide::Capture, "co".into())));
        assert!(s.cable.is_ready());
        // recording side stuck at 2 ch but playback side is 7.1 → loopback
        let d = vec![dev("ci", "CABLE Input (VB-Audio Virtual Cable)", 8, 0, false), dev("co", "CABLE Output (VB-Audio Virtual Cable)", 0, 2, false), hs];
        let s = suggest(&d);
        assert_eq!(s.source, Some((SourceSide::Loopback, "ci".into())));
        assert!(s.cable.is_ready());
    }

    #[test]
    fn resolve_by_name_after_reinstall() {
        let d = vec![dev("{new-id}", "CABLE Output (VB-Audio Virtual Cable)", 0, 8, false), dev("{hs-new}", "Headset (USB Audio)", 2, 0, true)];
        assert_eq!(resolve(&d, "{old-id}", "CABLE Output (VB-Audio Virtual Cable)", true).as_deref(), Some("{new-id}"));
        assert_eq!(resolve(&d, "{hs-new}", "whatever", false).as_deref(), Some("{hs-new}"));
        assert_eq!(resolve(&d, "{gone}", "Unplugged headset", false), None);
        // direction matters: a capture-only device cannot be the output
        assert_eq!(resolve(&d, "{new-id}", "", false), None);
    }
}
