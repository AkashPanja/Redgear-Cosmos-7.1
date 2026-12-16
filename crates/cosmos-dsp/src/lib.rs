//! `cosmos-dsp` — real-time safe DSP building blocks.
//!
//! Every processor in this crate:
//! * allocates only in its constructor / `prepare` call, never in `process`;
//! * takes no locks and performs no I/O;
//! * is independently unit-tested.
//!
//! The mathematics is documented in `docs/DSP_MATHEMATICS.md`.

pub mod biquad;
pub mod buffer;
pub mod crossover;
pub mod ducker;
pub mod dynamics;
pub mod envelope;
pub mod footstep;
pub mod limiter;
pub mod meter;
pub mod multiband;
pub mod noise_floor;
pub mod peq;
pub mod stationary;
pub mod transient;
pub mod util;

pub use buffer::PlanarBuffer;

/// Maximum number of channels handled by multichannel processors (7.1 = 8).
pub const MAX_CHANNELS: usize = 8;
