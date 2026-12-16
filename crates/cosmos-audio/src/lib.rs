//! `cosmos-audio` — device manager and real-time capture/render pipeline (cpal; WASAPI on
//! Windows). See `docs/ARCHITECTURE.md` for the Windows routing.

pub mod devices;
pub mod drift;
pub mod pipeline;
pub mod player;
pub mod routing;

pub use devices::{enumerate, DeviceInfo};
pub use pipeline::{Pipeline, PipelineConfig, Source};
pub use player::Player;
pub use routing::{CableStatus, RoutingSuggestion, SourceSide};
