//! Device manager: enumeration and capability reporting. Reports only what the OS audio
//! stack says the device supports — it never assumes "7.1" from a product name.

use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigRange {
    pub channels: u16,
    pub min_rate: u32,
    pub max_rate: u32,
    pub format: String,
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// Stable id string (cpal `DeviceId`), used to reopen the device.
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub interface: String,
    pub is_default_output: bool,
    pub is_default_input: bool,
    pub output_configs: Vec<ConfigRange>,
    pub input_configs: Vec<ConfigRange>,
    pub default_output: Option<(u16, u32, String)>,
    pub default_input: Option<(u16, u32, String)>,
}

impl DeviceInfo {
    pub fn max_output_channels(&self) -> u16 {
        self.output_configs.iter().map(|c| c.channels).max().unwrap_or(0)
    }
    pub fn max_input_channels(&self) -> u16 {
        self.input_configs.iter().map(|c| c.channels).max().unwrap_or(0)
    }
    pub fn supports_output_rate(&self, rate: u32, channels: u16) -> bool {
        self.output_configs.iter().any(|c| c.channels == channels && (c.min_rate..=c.max_rate).contains(&rate))
    }

    /// Heuristic: looks like a USB headset (C-Media / RedGear / generic USB audio).
    pub fn looks_like_headset(&self) -> bool {
        let n = self.name.to_lowercase();
        let m = self.manufacturer.clone().unwrap_or_default().to_lowercase();
        self.interface == "Usb" || ["cosmo", "redgear", "c-media", "cmedia", "usb audio", "headset", "headphone"].iter().any(|k| n.contains(k) || m.contains(k))
    }

    /// Heuristic: a virtual cable that can carry 7.1 into our app.
    pub fn looks_like_virtual_cable(&self) -> bool {
        let n = self.name.to_lowercase();
        ["cable", "virtual", "vb-audio", "voicemeeter", "cosmos 7.1"].iter().any(|k| n.contains(k))
    }

    /// Plain-language capability summary (confirmed facts only).
    pub fn capability_report(&self) -> String {
        let mut s = format!("{}\n  interface: {}{}\n", self.name, self.interface, self.manufacturer.as_ref().map(|m| format!(", manufacturer: {m}")).unwrap_or_default());
        if let Some((ch, sr, f)) = &self.default_output {
            s += &format!("  default output: {ch} ch, {sr} Hz, {f}\n");
        }
        if let Some((ch, sr, f)) = &self.default_input {
            s += &format!("  default input:  {ch} ch, {sr} Hz, {f}\n");
        }
        for c in &self.output_configs {
            s += &format!("  out: {} ch {}–{} Hz {}\n", c.channels, c.min_rate, c.max_rate, c.format);
        }
        for c in &self.input_configs {
            s += &format!("  in:  {} ch {}–{} Hz {}\n", c.channels, c.min_rate, c.max_rate, c.format);
        }
        let mo = self.max_output_channels();
        if mo > 0 {
            s += &match mo {
                0..=2 => "  → stereo render endpoint: games will down-mix to 2 ch. Use a virtual 7.1 device as the game output and select this headset as Cosmos output.\n".to_string(),
                3..=7 => format!("  → {mo}-channel render endpoint.\n"),
                _ => "  → 8-channel render endpoint exposed by the driver: games can output discrete 7.1 here; Cosmos can capture it via loopback.\n".to_string(),
            };
        }
        s
    }
}

fn fmt_ranges<I: Iterator<Item = cpal::SupportedStreamConfigRange>>(it: I) -> Vec<ConfigRange> {
    let mut v: Vec<ConfigRange> =
        it.map(|r| ConfigRange { channels: r.channels(), min_rate: r.min_sample_rate(), max_rate: r.max_sample_rate(), format: format!("{:?}", r.sample_format()) }).collect();
    v.dedup();
    v
}

/// Enumerate all devices of the default host (WASAPI on Windows).
pub fn enumerate() -> Vec<DeviceInfo> {
    let host = cpal::default_host();
    let def_out = host.default_output_device().and_then(|d| d.id().ok()).map(|i| i.to_string());
    let def_in = host.default_input_device().and_then(|d| d.id().ok()).map(|i| i.to_string());
    let mut out = Vec::new();
    let Ok(devs) = host.devices() else { return out };
    for d in devs {
        let id = match d.id() {
            Ok(i) => i.to_string(),
            Err(_) => continue,
        };
        let desc = d.description().ok();
        let name = desc.as_ref().map(|x| x.name().to_string()).unwrap_or_else(|| d.to_string());
        let output_configs = d.supported_output_configs().map(fmt_ranges).unwrap_or_default();
        let input_configs = d.supported_input_configs().map(fmt_ranges).unwrap_or_default();
        let default_output = d.default_output_config().ok().map(|c| (c.channels(), c.sample_rate(), format!("{:?}", c.sample_format())));
        let default_input = d.default_input_config().ok().map(|c| (c.channels(), c.sample_rate(), format!("{:?}", c.sample_format())));
        out.push(DeviceInfo {
            is_default_output: def_out.as_deref() == Some(id.as_str()),
            is_default_input: def_in.as_deref() == Some(id.as_str()),
            manufacturer: desc.as_ref().and_then(|x| x.manufacturer().map(str::to_string)),
            interface: desc.as_ref().map(|x| format!("{:?}", x.interface_type())).unwrap_or_else(|| "Unknown".into()),
            id,
            name,
            output_configs,
            input_configs,
            default_output,
            default_input,
        });
    }
    out
}

/// Find a device by id string.
pub fn device_by_id(id: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let did = id.parse().ok()?;
    host.device_by_id(&did)
}
