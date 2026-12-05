//! Shared page-preview sources and their vault-configured modifier behavior.

pub use tft_plugin_api::PagePreviewSource as Source;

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
