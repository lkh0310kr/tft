//! The shell's GPUI theme over a host-resolved color-scheme choice. Token
//! values come from `crate::foundation::design`; paint sites read the surface's own token.

pub mod registry;

use std::sync::OnceLock;

use gpui::{Global, Hsla, SharedString};

pub use crate::foundation::design::{
    DEFAULT_MONO_FONT, FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, HEADER_HEIGHT, HEADINGS,
    ICON_SIZE, SIDEBAR_WIDTH, WINDOW_BUTTON_WIDTH, heading_style,
};
pub use registry::Tokens;

#[derive(Debug, Clone)]
pub struct Theme {
    pub dark: bool,
    pub ui_font: SharedString,
    pub text_font: SharedString,
    pub mono_font: SharedString,
    pub base_font_size: f32,
    /// The canvas: card background and the border of a card with no colour
    /// of its own, the dot grid, the six preset colours a card or edge can
    /// carry (`"1"` red through `"6"` purple), the stroke of an edge with no
    /// colour, the label text above a card and inside a group, and the wash
    /// of a group's body and a marquee.
    pub canvas: CanvasColors,
    /// The shared semantic color palette.
    pub tokens: Tokens,
}

pub type CanvasColors = crate::foundation::design::CanvasColors<Hsla>;

/// The semantic color-scheme choice, independent of how a host stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

impl Global for Theme {}

/// The fixed tokens of one base theme, including TFT's primary accent
/// (`#0083f0`).
fn base_tokens(dark: bool) -> &'static Tokens {
    static DARK: OnceLock<Tokens> = OnceLock::new();
    static LIGHT: OnceLock<Tokens> = OnceLock::new();
    let cell = if dark { &DARK } else { &LIGHT };
    cell.get_or_init(|| {
        if dark {
            registry::dark()
        } else {
            registry::light()
        }
    })
}

impl Theme {
    pub fn dark() -> Theme {
        Theme::from_tokens(true, base_tokens(true).clone())
    }

    /// Obsidian's light theme with TFT's accent. The app's windows reach
    /// the light theme through its configured mode; Export to PDF prints in
    /// this one, as Obsidian prints in its light theme whatever is on
    /// screen, and the tests reach it here.
    pub fn light() -> Theme {
        Theme::from_tokens(false, base_tokens(false).clone())
    }

    /// A theme over a token set.
    pub fn from_tokens(dark: bool, tokens: Tokens) -> Theme {
        Theme {
            dark,
            ui_font: crate::foundation::assets::FONT_FAMILY.into(),
            text_font: crate::foundation::assets::FONT_FAMILY.into(),
            mono_font: DEFAULT_MONO_FONT.into(),
            base_font_size: 16.0,
            canvas: CanvasColors::from_tokens(
                dark,
                &tokens,
                if dark { gpui::black() } else { gpui::white() },
            ),
            tokens,
        }
    }

    /// Builds the selected base scheme. The host resolves `System` from its
    /// platform appearance before passing the result here.
    pub fn from_mode(mode: ThemeMode, system_dark: bool) -> Theme {
        let dark = match mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => system_dark,
        };
        Theme::from_tokens(dark, base_tokens(dark).clone())
    }
}

/// A shadow token as gpui draws it: one [`gpui::BoxShadow`] per outer
/// layer. gpui has no inset shadow, so an inset layer is left out.
pub fn box_shadows(layers: &[registry::ShadowLayer]) -> Vec<gpui::BoxShadow> {
    layers
        .iter()
        .filter(|l| !l.inset)
        .map(|l| gpui::BoxShadow {
            color: l.color,
            offset: gpui::point(gpui::px(l.x), gpui::px(l.y)),
            blur_radius: gpui::px(l.blur),
            spread_radius: gpui::px(l.spread),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_palettes_are_the_probes_own() {
        let dark = Theme::dark();
        let light = Theme::light();
        assert!(dark.dark && !light.dark);
        assert_eq!(
            dark.tokens.background_primary,
            registry::dark().background_primary
        );
        assert_eq!(
            light.tokens.background_primary,
            registry::light().background_primary
        );
        assert_ne!(
            dark.tokens.background_primary,
            light.tokens.background_primary
        );
        assert_eq!(dark.canvas.background, registry::dark().background_primary);
        assert_eq!(
            light.canvas.background,
            registry::light().background_primary
        );
    }

    #[test]
    fn mode_picks_dark_light_or_the_system() {
        assert!(Theme::from_mode(ThemeMode::Dark, false).dark);
        assert!(!Theme::from_mode(ThemeMode::Light, true).dark);
        assert!(Theme::from_mode(ThemeMode::System, true).dark);
        assert!(!Theme::from_mode(ThemeMode::System, false).dark);
    }

    #[test]
    fn a_shadow_token_drops_its_inset_layers() {
        let shadow = registry::ShadowLayer {
            x: 0.,
            y: 1.,
            blur: 2.,
            spread: 3.,
            color: gpui::black(),
            inset: false,
        };
        let inset = registry::ShadowLayer {
            inset: true,
            ..shadow.clone()
        };
        assert_eq!(box_shadows(&[shadow, inset]).len(), 1);
    }
}
