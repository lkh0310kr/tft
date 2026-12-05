//! Application adapter from the persisted appearance config to the UI theme.

use tft_formats::config::AppearanceConfig;
use tft_shared_ui::foundation::theme::{Theme, ThemeMode};

/// Builds the UI theme from the vault's saved appearance and host system mode.
pub fn theme_from_config(config: &AppearanceConfig, system_dark: bool) -> Theme {
    let mode = match config.theme.as_deref() {
        Some("light") => ThemeMode::Light,
        Some("dark") => ThemeMode::Dark,
        _ => ThemeMode::System,
    };
    Theme::from_mode(mode, system_dark)
}
