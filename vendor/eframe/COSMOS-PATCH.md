# Cosmos patch to eframe 0.38.1

Upstream eframe calls `window.set_visible(true)` after the first painted frame
(`EpiIntegration::post_rendering`), ignoring `ViewportBuilder::with_visible(false)`.
Cosmos starts hidden in the tray at log-on, so this showed the window for a moment.

The only change: `EpiIntegration` remembers `native_options.viewport.visible` and makes
the first-frame `set_visible(true)` conditional on it. Everything else is the
crates.io release unchanged. Drop this directory and the `[patch.crates-io]` entry in
the workspace `Cargo.toml` once upstream honours `with_visible(false)`.
