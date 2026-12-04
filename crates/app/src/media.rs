//! Media embeds shared with the media plugin: the audio player and video
//! card, with the app theme translated to their small palette.

use crate::theme::Theme;
use gpui::AnyElement;

pub use tft_media_view::{
    clock, file_size, players, video_facts, AudioState, MediaEmbed, MediaTheme, Players,
};

/// The few theme colours the player and video card paint with.
pub fn media_theme(theme: &Theme) -> MediaTheme {
    let t = &theme.tokens;
    MediaTheme {
        background_secondary: t.background_secondary,
        background_modifier_border: t.background_modifier_border,
        background_modifier_hover: t.background_modifier_hover,
        interactive_normal: t.interactive_normal,
        interactive_hover: t.interactive_hover,
        text_normal: t.text_normal,
        text_muted: t.text_muted,
    }
}

pub fn audio(embed: &MediaEmbed, theme: &Theme) -> AnyElement {
    tft_media_view::audio(embed, &media_theme(theme))
}

pub fn video(embed: &MediaEmbed, theme: &Theme) -> AnyElement {
    tft_media_view::video(embed, &media_theme(theme))
}
