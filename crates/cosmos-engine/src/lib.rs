//! `cosmos-engine` — ties the DSP, gaming and spatial crates into one real-time processor
//! with a non-real-time controller, profiles and telemetry. Platform-independent: audio
//! I/O lives in `cosmos-audio`.
//!
//! ```text
//! interleaved N-ch in ─► layout map ─► Gaming (8 ch) ─► Binaural renderer ─► PEQ ─► gain ─► limiter ─► stereo out
//! ```

pub mod control;
pub mod profile;
pub mod rt;
pub mod telemetry;

pub use control::EngineController;
pub use profile::{OutputParams, Profile};
pub use rt::EngineRt;
pub use telemetry::Telemetry;

pub use cosmos_dsp as dsp;
pub use cosmos_gaming as gaming;
pub use cosmos_spatial as spatial;
