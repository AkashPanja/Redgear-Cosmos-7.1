//! `cosmos-spatial` — HRTF loading, HRIR preparation and multichannel binaural rendering.
//! See `docs/DSP_MATHEMATICS.md §10–11`.

pub mod convolver;
pub mod hrir_prep;
pub mod layout;
pub mod renderer;
pub mod sofa;
pub mod spectral;

pub use layout::{Speaker, SpatialParams, SPEAKERS};
pub use renderer::BinauralRenderer;
pub use sofa::HrirDataset;
