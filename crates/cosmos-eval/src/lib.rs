//! `cosmos-eval` — objective, repeatable evaluation of the Cosmos engine.
//!
//! * [`signals`] — seeded synthetic test signals (bursts, footsteps, explosions, gunshots, sweeps)
//! * [`localization`] — template-matching localisation model (DSP_MATHEMATICS §12)
//! * [`render`] — offline rendering of an 8-channel scene through any profile
//! * [`systems`] — the systems under comparison (reference downmix, plain-HRIR proxy, Cosmos presets)
//! * [`scenario`] — localisation sweep and footstep-masking scenario
//! * [`bench`] — CPU cost of the real-time path
//! * [`report`] — runs everything and writes a Markdown report
//!
//! None of these metrics replaces listening tests; see `docs/TESTING.md`.

pub mod bench;
pub mod footbench;
pub mod localization;
pub mod render;
pub mod report;
pub mod scenario;
pub mod signals;
pub mod systems;
