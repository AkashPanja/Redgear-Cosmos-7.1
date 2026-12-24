//! User profiles: everything the engine needs, serialisable to JSON.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use cosmos_dsp::biquad::FilterKind;
use cosmos_dsp::peq::{EqBand, EqParams};
use cosmos_gaming::{GamingParams, GamingPreset};
use cosmos_spatial::SpatialParams;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputParams {
    pub limiter_enabled: bool,
    pub ceiling_db: f32,
    pub master_gain_db: f32,
    /// Audio boost, 0 to [`MAX_BOOST_DB`]. While it is above 0 the limiter is always on.
    pub boost_db: f32,
}

/// Largest audio boost (+12 dB is four times the amplitude).
pub const MAX_BOOST_DB: f32 = 12.0;

impl Default for OutputParams {
    fn default() -> Self {
        Self { limiter_enabled: true, ceiling_db: -1.0, master_gain_db: 0.0, boost_db: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Bypass everything: plain ITU stereo downmix (reference for A/B tests).
    pub bypass: bool,
    pub spatial: SpatialParams,
    pub gaming: GamingParams,
    pub eq: EqParams,
    pub output: OutputParams,
}

impl Default for Profile {
    fn default() -> Self {
        Self::preset(GamingPreset::NaturalGaming)
    }
}

impl Profile {
    /// Built-in profiles. Numbers are documented in `docs/ARCHITECTURE.md §Presets`.
    pub fn preset(p: GamingPreset) -> Self {
        let mut spatial = SpatialParams::default();
        let mut eq = EqParams::default();
        match p {
            GamingPreset::CompetitiveFps => {
                spatial.spectral_enhance = 1.4;
                // 1.0: wider ITD pulled sounds towards the sides in listening tests and in the
                // localisation model (lateral error 7.1° → 4.6°, cosmos-eval example tune_fps)
                spatial.width = 1.0;
                spatial.room_amount = 0.12;
                spatial.distance_m = 1.2;
                // gentle de-emphasis of sub-bass rumble only; no broad treble boost
                eq.bands[0] = EqBand { enabled: true, kind: FilterKind::LowShelf, freq: 80.0, q: 0.707, gain_db: -3.0 };
            }
            GamingPreset::NaturalGaming => {
                spatial.spectral_enhance = 1.2;
                spatial.room_amount = 0.22;
            }
            GamingPreset::Cinematic => {
                spatial.spectral_enhance = 1.0;
                spatial.room_amount = 0.45;
                spatial.distance_m = 2.5;
                spatial.lfe_gain_db = 3.0;
            }
            GamingPreset::Custom => {}
        }
        Self { name: p.label().to_string(), bypass: false, spatial, gaming: GamingParams::with_preset(p), eq, output: OutputParams::default() }
    }

    /// Reference profile: no processing at all except the downmix (for comparisons).
    pub fn reference_downmix() -> Self {
        let mut p = Self::preset(GamingPreset::Cinematic);
        p.name = "Reference (plain stereo downmix)".into();
        p.bypass = true;
        p
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // write atomically: temp file then rename, so a crash never leaves a half profile
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, path)
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        let s = std::fs::read_to_string(path)?;
        serde_json::from_str(&s).map_err(std::io::Error::other)
    }
}

/// Per-user configuration directory (`%APPDATA%\CosmosAudio` on Windows).
pub fn config_dir() -> PathBuf {
    if let Some(a) = std::env::var_os("APPDATA") {
        return PathBuf::from(a).join("CosmosAudio");
    }
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(x).join("cosmos-audio");
    }
    if let Some(h) = std::env::var_os("HOME") {
        return PathBuf::from(h).join(".config").join("cosmos-audio");
    }
    PathBuf::from(".cosmos-audio")
}

pub fn profiles_dir() -> PathBuf {
    config_dir().join("profiles")
}

/// List saved user profiles (name, path).
pub fn list_profiles() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(profiles_dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                if let Ok(prof) = Profile::load(&p) {
                    v.push((prof.name, p));
                }
            }
        }
    }
    v.sort();
    v
}

/// Files that make up a user's Cosmos configuration (relative to [`config_dir`]).
const CONFIG_FILES: [&str; 2] = ["settings.json", "current_profile.json"];

/// Copy the configuration (settings, current profile, saved profiles) from `from` to `to`.
/// Used for the reinstall kit: `backup` = config_dir → kit folder, `restore` = the reverse.
/// Only `.json` files are copied; other files in either folder are left alone. Every file is
/// parsed before it is copied so that a damaged or foreign file never overwrites a good one.
/// Returns the number of files copied.
pub fn copy_config(from: &Path, to: &Path) -> std::io::Result<usize> {
    use std::io::{Error, ErrorKind};
    if !from.is_dir() {
        return Err(Error::new(ErrorKind::NotFound, format!("{} does not exist", from.display())));
    }
    let valid = |p: &Path| -> bool { std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).is_some() };
    let mut n = 0;
    std::fs::create_dir_all(to)?;
    for f in CONFIG_FILES {
        let src = from.join(f);
        if src.is_file() && valid(&src) {
            std::fs::copy(&src, to.join(f))?;
            n += 1;
        }
    }
    let pfrom = from.join("profiles");
    if let Ok(rd) = std::fs::read_dir(&pfrom) {
        let pto = to.join("profiles");
        std::fs::create_dir_all(&pto)?;
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") && Profile::load(&p).is_ok() {
                std::fs::copy(&p, pto.join(e.file_name()))?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// File-name-safe slug for a profile name.
pub fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "profile".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_roundtrip_and_tolerates_missing_fields() {
        let p = Profile::preset(GamingPreset::CompetitiveFps);
        let s = serde_json::to_string(&p).unwrap();
        let q: Profile = serde_json::from_str(&s).unwrap();
        assert_eq!(p, q);
        // older/partial files still load thanks to #[serde(default)]
        let partial: Profile = serde_json::from_str(r#"{"name":"x","bypass":true}"#).unwrap();
        assert!(partial.bypass);
        assert_eq!(partial.eq.bands.len(), 10);
    }

    #[test]
    fn backup_and_restore_config() {
        let base = std::env::temp_dir().join(format!("cosmos-cfg-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (cfg, kit, fresh) = (base.join("cfg"), base.join("kit"), base.join("fresh"));
        std::fs::create_dir_all(cfg.join("profiles")).unwrap();
        std::fs::write(cfg.join("settings.json"), r#"{"autostart":true}"#).unwrap();
        Profile::preset(GamingPreset::Cinematic).save(&cfg.join("current_profile.json")).unwrap();
        Profile::preset(GamingPreset::CompetitiveFps).save(&cfg.join("profiles").join("mine.json")).unwrap();
        std::fs::write(cfg.join("profiles").join("broken.json"), "{not json").unwrap();
        std::fs::write(cfg.join("notes.txt"), "ignored").unwrap();

        assert_eq!(copy_config(&cfg, &kit).unwrap(), 3);
        assert!(!kit.join("notes.txt").exists() && !kit.join("profiles").join("broken.json").exists());
        assert_eq!(copy_config(&kit, &fresh).unwrap(), 3);
        let p = Profile::load(&fresh.join("profiles").join("mine.json")).unwrap();
        assert_eq!(p, Profile::preset(GamingPreset::CompetitiveFps));
        assert!(copy_config(&base.join("missing"), &fresh).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn save_load() {
        let dir = std::env::temp_dir().join(format!("cosmos-test-{}", std::process::id()));
        let path = dir.join("p.json");
        let p = Profile::preset(GamingPreset::Cinematic);
        p.save(&path).unwrap();
        assert_eq!(Profile::load(&path).unwrap(), p);
        let _ = std::fs::remove_dir_all(dir);
    }
}
