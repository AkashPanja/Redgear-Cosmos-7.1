//! The systems compared in the evaluation.

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::Profile;

pub struct System {
    pub key: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub profile: Profile,
}

/// "Plain HRIR" virtualiser: diffuse-field-equalised KEMAR, no cue enhancement, no room, no
/// gaming processing. This is the *proxy* for the legacy driver's Xear virtual 7.1, which cannot
/// be run here (Windows-only APO, proprietary HRTF). It is NOT a measurement of the legacy
/// software; see docs/TESTING.md §Legacy comparison.
pub fn plain_hrir() -> Profile {
    let mut p = Profile::preset(GamingPreset::Custom);
    p.name = "Plain HRIR (legacy-style proxy)".into();
    p.spatial.spectral_enhance = 1.0;
    p.spatial.width = 1.0;
    p.spatial.room_amount = 0.0;
    p.spatial.distance_m = 1.5;
    p.gaming.enabled = false;
    p
}

pub fn all() -> Vec<System> {
    vec![
        System { key: "downmix", label: "Stereo downmix", note: "unprocessed reference (ITU downmix, no HRTF)", profile: Profile::reference_downmix() },
        System { key: "plain", label: "Plain HRIR", note: "proxy for a conventional/legacy virtual 7.1", profile: plain_hrir() },
        System { key: "natural", label: "Cosmos Natural", note: "Natural Gaming preset", profile: Profile::preset(GamingPreset::NaturalGaming) },
        System { key: "competitive", label: "Cosmos Competitive", note: "Competitive FPS preset", profile: Profile::preset(GamingPreset::CompetitiveFps) },
    ]
}
