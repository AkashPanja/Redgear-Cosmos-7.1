//! Follow the Windows volume of the virtual cable.
//!
//! Games play into "CABLE Input", which is also the Windows default playback device, so the
//! taskbar volume slider and the volume keys change *its* volume. VB-CABLE does not apply
//! that volume to the audio it passes on, so without this the slider would do nothing.
//! Cosmos reads the endpoint's volume and mute and applies them to the headset output.

/// Volume and mute of a playback endpoint as Windows applies them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndpointVolume {
    /// Gain in dB relative to the endpoint's maximum (0 = full volume).
    pub db: f32,
    pub muted: bool,
}

impl EndpointVolume {
    /// Value for `Telemetry::external_gain_db` (≤ -100 means mute).
    pub fn as_gain_db(&self) -> f32 {
        if self.muted {
            -120.0
        } else {
            self.db
        }
    }
}

/// Name of the playback endpoint whose volume Cosmos should follow, or None when the
/// source is the headset itself (Windows already applies that volume).
pub fn follow_target(source_name: &str, source_is_capture: bool, headset_name: &str) -> Option<String> {
    let name = if source_is_capture {
        // VB-CABLE: the recording side "CABLE Output (...)" belongs to "CABLE Input (...)"
        if source_name.contains("CABLE Output") {
            source_name.replacen("CABLE Output", "CABLE Input", 1)
        } else {
            return None;
        }
    } else {
        source_name.to_string()
    };
    (!name.is_empty() && name != headset_name).then_some(name)
}

#[cfg(windows)]
mod imp {
    use super::EndpointVolume;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED, STGM_READ};

    pub struct VolumeReader {
        enumerator: Option<IMMDeviceEnumerator>,
        cached: Option<(String, IAudioEndpointVolume)>,
    }

    impl VolumeReader {
        pub fn new() -> Self {
            unsafe {
                // the UI thread is already COM-initialised by winit; this is a no-op then
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let enumerator = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
                Self { enumerator, cached: None }
            }
        }

        fn find(&self, name: &str) -> Option<IAudioEndpointVolume> {
            unsafe {
                let devices = self.enumerator.as_ref()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
                for i in 0..devices.GetCount().ok()? {
                    let Ok(dev) = devices.Item(i) else { continue };
                    let Ok(props) = dev.OpenPropertyStore(STGM_READ) else { continue };
                    let Ok(v) = props.GetValue(&PKEY_Device_FriendlyName) else { continue };
                    if v.to_string() == name {
                        return dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
                    }
                }
                None
            }
        }

        /// Current volume of the named playback endpoint.
        pub fn read(&mut self, name: &str) -> Option<EndpointVolume> {
            if self.cached.as_ref().is_none_or(|(n, _)| n != name) {
                self.cached = self.find(name).map(|v| (name.to_string(), v));
            }
            let vol = &self.cached.as_ref()?.1;
            let r = unsafe {
                let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let scalar = vol.GetMasterVolumeLevelScalar().ok()?;
                let level = vol.GetMasterVolumeLevel().ok()?;
                let (mut min, mut max, mut step) = (0f32, 0f32, 0f32);
                let _ = vol.GetVolumeRange(&mut min, &mut max, &mut step);
                let db = if scalar <= 0.0 { -120.0 } else { (level - max).clamp(-96.0, 0.0) };
                Some(EndpointVolume { db, muted })
            };
            if r.is_none() {
                // endpoint went away (cable removed / driver reset): look it up again next time
                self.cached = None;
            }
            r
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::EndpointVolume;
    pub struct VolumeReader;
    impl VolumeReader {
        pub fn new() -> Self {
            Self
        }
        pub fn read(&mut self, _name: &str) -> Option<EndpointVolume> {
            None
        }
    }
}

pub use imp::VolumeReader;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cable_capture_maps_to_cable_input() {
        assert_eq!(follow_target("CABLE Output (VB-Audio Virtual Cable)", true, "Speakers (USB Audio Device)").as_deref(), Some("CABLE Input (VB-Audio Virtual Cable)"));
        assert_eq!(follow_target("Microphone (USB)", true, "Speakers (USB Audio Device)"), None);
        assert_eq!(follow_target("Speakers (USB Audio Device)", false, "Speakers (USB Audio Device)"), None);
        assert_eq!(follow_target("CABLE Input (VB-Audio Virtual Cable)", false, "Speakers (USB Audio Device)").as_deref(), Some("CABLE Input (VB-Audio Virtual Cable)"));
    }
    #[test]
    fn mute_is_below_threshold() {
        assert!(EndpointVolume { db: -3.0, muted: true }.as_gain_db() <= -100.0);
        assert_eq!(EndpointVolume { db: -3.0, muted: false }.as_gain_db(), -3.0);
    }
}
