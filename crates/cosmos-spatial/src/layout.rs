//! Speaker layout, channel mapping and user-facing spatial parameters.

use serde::{Deserialize, Serialize};

/// Canonical channel order = WAVEFORMATEXTENSIBLE 7.1 (KSAUDIO_SPEAKER_7POINT1_SURROUND).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Speaker {
    FL,
    FR,
    FC,
    LFE,
    BL,
    BR,
    SL,
    SR,
}

pub const SPEAKERS: [Speaker; 8] = [Speaker::FL, Speaker::FR, Speaker::FC, Speaker::LFE, Speaker::BL, Speaker::BR, Speaker::SL, Speaker::SR];

impl Speaker {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn short(self) -> &'static str {
        ["FL", "FR", "C", "LFE", "BL", "BR", "SL", "SR"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["Front Left", "Front Right", "Center", "Subwoofer (LFE)", "Back Left", "Back Right", "Side Left", "Side Right"][self as usize]
    }
}

/// How the incoming channels are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputLayout {
    /// Decide from the channel count (2 → stereo, 4 → quad, 6 → 5.1 side, 8 → 7.1).
    Auto,
    Stereo,
    Quad,
    /// 5.1 with side surrounds (Windows "5.1" = KSAUDIO_SPEAKER_5POINT1_SURROUND).
    Surround51Side,
    /// 5.1 with back surrounds (KSAUDIO_SPEAKER_5POINT1).
    Surround51Back,
    Surround71,
}

impl InputLayout {
    /// For each input channel index, the canonical speaker it feeds.
    pub fn map(self, channels: usize) -> &'static [Speaker] {
        use Speaker::*;
        let layout = match self {
            InputLayout::Auto => match channels {
                0..=2 => InputLayout::Stereo,
                3 | 4 => InputLayout::Quad,
                5 | 6 => InputLayout::Surround51Side,
                _ => InputLayout::Surround71,
            },
            l => l,
        };
        match layout {
            InputLayout::Stereo => &[FL, FR],
            InputLayout::Quad => &[FL, FR, BL, BR],
            InputLayout::Surround51Side => &[FL, FR, FC, LFE, SL, SR],
            InputLayout::Surround51Back => &[FL, FR, FC, LFE, BL, BR],
            _ => &[FL, FR, FC, LFE, BL, BR, SL, SR],
        }
    }
}

/// Which HRTF data set to use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HrtfChoice {
    /// MIT KEMAR (normal pinna), built in.
    BuiltinKemar,
    /// Any SimpleFreeFieldHRIR SOFA file.
    SofaFile(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StereoMode {
    /// Place L/R on the two front virtual speakers (externalised stereo).
    Virtualize,
    /// No HRTF for stereo sources: pass through.
    Passthrough,
}

/// User-facing spatial parameters. Angles use the "compass" convention: 0° = front,
/// +90° = right, ±180° = behind; elevation + = up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpatialParams {
    pub enabled: bool,
    pub hrtf: HrtfChoice,
    pub speaker_az: [f32; 8],
    pub speaker_el: [f32; 8],
    /// Per-speaker level (legacy software range −13…+4 dB).
    pub speaker_gain_db: [f32; 8],
    /// Rotate the whole virtual speaker ring (legacy "speaker shifter" feature).
    pub rotation_deg: f32,
    /// Common elevation offset for all virtual speakers.
    pub elevation_deg: f32,
    /// ITD scale ("spatial width"), 0.8 … 1.3.
    pub width: f32,
    /// Spectral-cue contrast α (1.0 = measured HRTF, 1.3–1.6 = enhanced front/back cues).
    pub spectral_enhance: f32,
    /// Diffuse-field equalisation of the HRTF set.
    pub diffuse_eq: bool,
    /// Virtual speaker distance (m), affects early reflection timing/ratio.
    pub distance_m: f32,
    /// Early-reflection level, 0 = anechoic, 1 = full.
    pub room_amount: f32,
    /// Bass management crossover (Hz): below this all channels bypass HRTF.
    pub bass_xover_hz: f32,
    pub lfe_gain_db: f32,
    /// Direct HRIR length in samples at 48 kHz (256…1024).
    pub ir_len: usize,
    pub input_layout: InputLayout,
    pub stereo_mode: StereoMode,
    /// Output gain after the binaural sum.
    pub output_gain_db: f32,
}

impl Default for SpatialParams {
    fn default() -> Self {
        Self {
            enabled: true,
            hrtf: HrtfChoice::BuiltinKemar,
            //            FL     FR    FC   LFE    BL     BR    SL    SR
            speaker_az: [-30.0, 30.0, 0.0, 0.0, -140.0, 140.0, -90.0, 90.0],
            speaker_el: [0.0; 8],
            speaker_gain_db: [0.0; 8],
            rotation_deg: 0.0,
            elevation_deg: 0.0,
            width: 1.0,
            spectral_enhance: 1.0,
            diffuse_eq: true,
            distance_m: 1.5,
            room_amount: 0.25,
            bass_xover_hz: 100.0,
            lfe_gain_db: 0.0,
            ir_len: 512,
            input_layout: InputLayout::Auto,
            stereo_mode: StereoMode::Virtualize,
            output_gain_db: -3.0,
        }
    }
}

impl SpatialParams {
    /// True if a change from `old` requires regenerating the HRIR filters (offline work).
    pub fn filters_differ(&self, old: &SpatialParams) -> bool {
        self.hrtf != old.hrtf
            || self.speaker_az != old.speaker_az
            || self.speaker_el != old.speaker_el
            || self.rotation_deg != old.rotation_deg
            || self.elevation_deg != old.elevation_deg
            || self.width != old.width
            || self.spectral_enhance != old.spectral_enhance
            || self.diffuse_eq != old.diffuse_eq
            || self.distance_m != old.distance_m
            || self.room_amount != old.room_amount
            || self.ir_len != old.ir_len
    }

    /// Effective direction of speaker `i` in compass convention (az, el).
    pub fn direction(&self, i: usize) -> (f32, f32) {
        let mut az = self.speaker_az[i] + self.rotation_deg;
        az = (az + 540.0).rem_euclid(360.0) - 180.0;
        let el = (self.speaker_el[i] + self.elevation_deg).clamp(-40.0, 80.0);
        (az, el)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts() {
        assert_eq!(InputLayout::Auto.map(2), &[Speaker::FL, Speaker::FR]);
        assert_eq!(InputLayout::Auto.map(8).len(), 8);
        assert_eq!(InputLayout::Auto.map(6)[4], Speaker::SL);
    }
    #[test]
    fn rotation_wraps() {
        let p = SpatialParams { rotation_deg: 60.0, ..Default::default() };
        assert_eq!(p.direction(5).0, -160.0);
    }
}
