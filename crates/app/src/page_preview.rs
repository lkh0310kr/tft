//! Shared page-preview sources and their vault-configured modifier behavior.

use std::time::Duration;

pub use tft_plugin_api::PagePreviewSource as Source;

/// Delay before showing a page-preview popover after hovering its source.
pub const SHOW_DELAY: Duration = Duration::from_millis(300);
/// Delay before hiding page-preview popovers after leaving their source and popover.
pub const HIDE_DELAY: Duration = Duration::from_millis(300);

/// Whether a hover preview source is enabled by the vault configuration.
pub fn requires_mod(source: Source, config: &tft_formats::config::PagePreviewConfig) -> bool {
    match source {
        Source::Reading => config.preview.unwrap_or(false),
        Source::Editor => config.editor.unwrap_or(true),
        Source::Files => config.files.unwrap_or(true),
        Source::TabHeader => config.tab_header.unwrap_or(true),
        Source::Graph => config.graph.unwrap_or(true),
    }
}
