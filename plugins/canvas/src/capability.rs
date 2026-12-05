//! Host services required by Canvas cards and embedded notes.

use std::path::PathBuf;
use std::sync::Arc;
use tft_plugin_api::tft_formats::config::PropertyTypes;
use tft_plugin_api::tft_formats::FileKind;
use tft_plugin_api::tft_reading::BuildOptions;
use tft_plugin_api::tft_suggest::SuggestionSource;
use tft_plugin_api::tft_vault::WriteStatus;

pub trait CanvasCapability: Send + Sync {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String>;
    fn read_text(&self, path: &str) -> Option<String>;
    fn absolute_path(&self, path: &str) -> PathBuf;
    fn file_path(&self, path: &str) -> Option<(String, FileKind)>;
    fn exists(&self, path: &str) -> bool;
    fn build_options(&self) -> BuildOptions;
    fn property_types(&self) -> PropertyTypes;
    fn write_if_unchanged_by(
        &self,
        path: &str,
        unchanged: &dyn Fn(&str) -> bool,
        bytes: &[u8],
    ) -> Result<WriteStatus, String>;
    fn suggestion_source(&self) -> Arc<dyn SuggestionSource>;
}
