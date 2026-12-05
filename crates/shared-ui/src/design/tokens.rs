//! The colours and metrics the shell paints with, fixed for the dark
//! and light base themes. TFT's primary interactive accent is `#0083f0`.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    pub a: f32,
}

use Color as Hsla;

/// TFT's primary interactive color (`#0083f0`).
const PRIMARY_ACCENT: Hsla = Hsla {
    h: 0.57575756,
    s: 1.0,
    l: 0.47058824,
    a: 1.0,
};

impl Color {
    pub const BLACK: Color = Color {
        h: 0.,
        s: 0.,
        l: 0.,
        a: 1.,
    };
    pub const WHITE: Color = Color {
        h: 0.,
        s: 0.,
        l: 1.,
        a: 1.,
    };
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShadowLayer<C = Color> {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: C,
    pub inset: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tokens<C = Color> {
    pub background_modifier_active_hover: C,
    pub background_modifier_border: C,
    pub background_modifier_border_focus: C,
    pub background_modifier_border_hover: C,
    pub background_modifier_error: C,
    pub background_modifier_form_field: C,
    pub background_modifier_hover: C,
    pub background_primary: C,
    pub background_primary_alt: C,
    pub background_secondary: C,
    pub canvas_color: C,
    pub color_blue: C,
    pub color_cyan: C,
    pub color_green: C,
    pub color_orange: C,
    pub color_pink: C,
    pub color_purple: C,
    pub color_yellow: C,
    pub dropdown_background: C,
    pub highlight_background: C,
    pub icon_opacity: f32,
    pub icon_opacity_active: f32,
    pub icon_opacity_hover: f32,
    pub indentation_guide_color: C,
    pub indentation_guide_color_active: C,
    pub interactive_accent: C,
    pub interactive_hover: C,
    pub pdf_shadow: Vec<ShadowLayer<C>>,
    pub pdf_thumbnail_shadow: Vec<ShadowLayer<C>>,
    pub pill_background: C,
    pub shadow_s: Vec<ShadowLayer<C>>,
    pub text_faint: C,
    pub text_muted: C,
    pub text_normal: C,
    pub text_on_accent: C,
    pub text_selection: C,
    pub tooltip_background: C,
    pub tooltip_color: C,
}

#[rustfmt::skip]
pub fn dark() -> Tokens<Color> {
    // Shared swatches; the fields below retain their distinct semantic roles.
    const BORDER_SUBTLE: Color = Hsla { h: 0.0, s: 0.0, l: 0.2, a: 1.0 };
    const BORDER_HOVER: Color = Hsla { h: 0.0, s: 0.0, l: 0.24705882, a: 1.0 };
    const ERROR: Color = Hsla { h: 0.9944751, s: 0.95767194, l: 0.62941176, a: 1.0 };
    const HOVER_WASH: Color = Hsla { h: 0.0, s: 0.0, l: 0.99999994, a: 0.067 };
    const SURFACE_PRIMARY: Color = Hsla { h: 0.0, s: 0.0, l: 0.10980392, a: 1.0 };
    const SURFACE_PRIMARY_ALT: Color = Hsla { h: 0.0, s: 0.0, l: 0.13725491, a: 1.0 };
    const SURFACE_SECONDARY: Color = Hsla { h: 0.0, s: 0.0, l: 0.15686275, a: 1.0 };
    const TEXT_FAINT: Color = Hsla { h: 0.0, s: 0.0, l: 0.4, a: 1.0 };
    const ORANGE: Color = Hsla { h: 0.08627451, s: 0.7943926, l: 0.5803922, a: 1.0 };
    const YELLOW: Color = Hsla { h: 0.16366367, s: 0.6416185, l: 0.6607843, a: 1.0 };
    const GREEN: Color = Hsla { h: 0.38369307, s: 0.5914894, l: 0.5392157, a: 1.0 };
    const CYAN: Color = Hsla { h: 0.49761903, s: 0.6862745, l: 0.6, a: 1.0 };
    const PURPLE: Color = Hsla { h: 0.7173333, s: 1.0000001, l: 0.754902, a: 1.0 };
    const TEXT_MUTED: Color = Hsla { h: 0.0, s: 0.0, l: 0.7019608, a: 1.0 };
    const PINK: Color = Hsla { h: 0.91065294, s: 0.90654194, l: 0.79019606, a: 1.0 };
    const TEXT_NORMAL: Color = Hsla { h: 0.0, s: 0.0, l: 0.85490197, a: 1.0 };
    const TRANSPARENT: Color = Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.0 };
    const WHITE: Color = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 };

    Tokens {
        background_modifier_active_hover: Hsla { h: 0.038889088, s: 0.62000054, l: 0.45999968, a: 0.1 },
        background_modifier_border: BORDER_SUBTLE,
        background_modifier_border_focus: Hsla { h: 0.0, s: 0.0, l: 0.33333334, a: 1.0 },
        background_modifier_border_hover: BORDER_HOVER,
        background_modifier_error: ERROR,
        background_modifier_form_field: Hsla { h: 0.0, s: 0.0, l: 0.18039216, a: 1.0 },
        background_modifier_hover: HOVER_WASH,
        background_primary: SURFACE_PRIMARY,
        background_primary_alt: SURFACE_PRIMARY_ALT,
        background_secondary: SURFACE_SECONDARY,
        canvas_color: Hsla { h: 0.0, s: 0.0, l: 0.49411765, a: 1.0 },
        color_blue: Hsla { h: 0.5876153, s: 1.0, l: 0.50392157, a: 1.0 },
        color_cyan: CYAN,
        color_green: GREEN,
        color_orange: ORANGE,
        color_pink: PINK,
        color_purple: PURPLE,
        color_yellow: YELLOW,
        dropdown_background: BORDER_SUBTLE,
        highlight_background: Hsla { h: 0.16366369, s: 0.64161855, l: 0.6607841, a: 0.3 },
        icon_opacity: 0.85,
        icon_opacity_active: 1.0,
        icon_opacity_hover: 1.0,
        indentation_guide_color: Hsla { h: 0.0, s: 0.0, l: 0.99999994, a: 0.12 },
        indentation_guide_color_active: Hsla { h: 0.0, s: 0.0, l: 0.99999994, a: 0.3 },
        interactive_accent: PRIMARY_ACCENT,
        interactive_hover: BORDER_HOVER,
        pdf_shadow: vec![ShadowLayer { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: Hsla { h: 0.0, s: 0.0, l: 0.2, a: 1.0 }, inset: false }, ],
        pdf_thumbnail_shadow: vec![ShadowLayer { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: Hsla { h: 0.0, s: 0.0, l: 0.2, a: 1.0 }, inset: false }, ],
        pill_background: TRANSPARENT,
        shadow_s: vec![ShadowLayer { x: 0.0, y: 1.0, blur: 2.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.121 }, inset: false }, ShadowLayer { x: 0.0, y: 3.4, blur: 6.7, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.179 }, inset: false }, ShadowLayer { x: 0.0, y: 15.0, blur: 30.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.3 }, inset: false }, ],
        text_faint: TEXT_FAINT,
        text_muted: TEXT_MUTED,
        text_normal: TEXT_NORMAL,
        text_on_accent: WHITE,
        text_selection: Hsla { a: 0.33, ..PRIMARY_ACCENT },
        tooltip_background: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.9 },
        tooltip_color: Hsla { h: 0.0, s: 0.0, l: 0.98039216, a: 1.0 },
    }
}
#[rustfmt::skip]
pub fn light() -> Tokens<Color> {
    // Shared swatches; the fields below retain their distinct semantic roles.
    const BORDER_SUBTLE: Color = Hsla { h: 0.0, s: 0.0, l: 0.89411765, a: 1.0 };
    const BORDER_HOVER: Color = Hsla { h: 0.0, s: 0.0, l: 0.85490197, a: 1.0 };
    const ERROR: Color = Hsla { h: 0.9800725, s: 0.8070176, l: 0.5529412, a: 1.0 };
    const WHITE: Color = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 };
    const HOVER_WASH: Color = Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.067 };
    const SURFACE_PRIMARY_ALT: Color = Hsla { h: 0.0, s: 0.0, l: 0.98039216, a: 1.0 };
    const SURFACE_SECONDARY: Color = Hsla { h: 0.0, s: 0.0, l: 0.9647059, a: 1.0 };
    const TEXT_FAINT: Color = Hsla { h: 0.0, s: 0.0, l: 0.67058825, a: 1.0 };
    const ORANGE: Color = Hsla { h: 0.08262712, s: 1.0, l: 0.4627451, a: 1.0 };
    const YELLOW: Color = Hsla { h: 0.1279762, s: 1.0, l: 0.4392157, a: 1.0 };
    const GREEN: Color = Hsla { h: 0.3992467, s: 0.91709846, l: 0.37843138, a: 1.0 };
    const CYAN: Color = Hsla { h: 0.4973822, s: 1.0, l: 0.3745098, a: 1.0 };
    const PURPLE: Color = Hsla { h: 0.70726496, s: 0.8210526, l: 0.627451, a: 1.0 };
    const TEXT_MUTED: Color = Hsla { h: 0.0, s: 0.0, l: 0.36078432, a: 1.0 };
    const PINK: Color = Hsla { h: 0.9198718, s: 0.65000004, l: 0.5294118, a: 1.0 };
    const TEXT_NORMAL: Color = Hsla { h: 0.0, s: 0.0, l: 0.13333334, a: 1.0 };
    const TRANSPARENT: Color = Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.0 };

    Tokens {
        background_modifier_active_hover: Hsla { h: 0.036111046, s: 0.62619954, l: 0.4945001, a: 0.1 },
        background_modifier_border: BORDER_SUBTLE,
        background_modifier_border_focus: Hsla { h: 0.0, s: 0.0, l: 0.7411765, a: 1.0 },
        background_modifier_border_hover: BORDER_HOVER,
        background_modifier_error: ERROR,
        background_modifier_form_field: WHITE,
        background_modifier_hover: HOVER_WASH,
        background_primary: WHITE,
        background_primary_alt: SURFACE_PRIMARY_ALT,
        background_secondary: SURFACE_SECONDARY,
        canvas_color: Hsla { h: 0.0, s: 0.0, l: 0.7529412, a: 1.0 },
        color_blue: Hsla { h: 0.58763695, s: 0.930131, l: 0.4490196, a: 1.0 },
        color_cyan: CYAN,
        color_green: GREEN,
        color_orange: ORANGE,
        color_pink: PINK,
        color_purple: PURPLE,
        color_yellow: YELLOW,
        dropdown_background: WHITE,
        highlight_background: Hsla { h: 0.1279762, s: 1.0, l: 0.43921575, a: 0.3 },
        icon_opacity: 0.85,
        icon_opacity_active: 1.0,
        icon_opacity_hover: 1.0,
        indentation_guide_color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.12 },
        indentation_guide_color_active: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.3 },
        interactive_accent: PRIMARY_ACCENT,
        interactive_hover: SURFACE_PRIMARY_ALT,
        pdf_shadow: vec![ShadowLayer { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.05 }, inset: false }, ShadowLayer { x: 0.0, y: 2.0, blur: 8.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.1 }, inset: false }, ],
        pdf_thumbnail_shadow: vec![ShadowLayer { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.15 }, inset: false }, ShadowLayer { x: 0.0, y: 2.0, blur: 8.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.2 }, inset: false }, ],
        pill_background: TRANSPARENT,
        shadow_s: vec![ShadowLayer { x: 0.0, y: 1.0, blur: 2.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.028 }, inset: false }, ShadowLayer { x: 0.0, y: 3.4, blur: 6.7, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.042 }, inset: false }, ShadowLayer { x: 0.0, y: 15.0, blur: 30.0, spread: 0.0, color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.07 }, inset: false }, ],
        text_faint: TEXT_FAINT,
        text_muted: TEXT_MUTED,
        text_normal: TEXT_NORMAL,
        text_on_accent: WHITE,
        text_selection: Hsla { a: 0.2, ..PRIMARY_ACCENT },
        tooltip_background: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.9 },
        tooltip_color: SURFACE_PRIMARY_ALT,
    }
}

impl<C> Tokens<C> {
    pub fn map<D>(self, f: impl Fn(C) -> D + Copy) -> Tokens<D> {
        Tokens {
            background_modifier_active_hover: f(self.background_modifier_active_hover),
            background_modifier_border: f(self.background_modifier_border),
            background_modifier_border_focus: f(self.background_modifier_border_focus),
            background_modifier_border_hover: f(self.background_modifier_border_hover),
            background_modifier_error: f(self.background_modifier_error),
            background_modifier_form_field: f(self.background_modifier_form_field),
            background_modifier_hover: f(self.background_modifier_hover),
            background_primary: f(self.background_primary),
            background_primary_alt: f(self.background_primary_alt),
            background_secondary: f(self.background_secondary),
            canvas_color: f(self.canvas_color),
            color_blue: f(self.color_blue),
            color_cyan: f(self.color_cyan),
            color_green: f(self.color_green),
            color_orange: f(self.color_orange),
            color_pink: f(self.color_pink),
            color_purple: f(self.color_purple),
            color_yellow: f(self.color_yellow),
            dropdown_background: f(self.dropdown_background),
            highlight_background: f(self.highlight_background),
            indentation_guide_color: f(self.indentation_guide_color),
            indentation_guide_color_active: f(self.indentation_guide_color_active),
            interactive_accent: f(self.interactive_accent),
            interactive_hover: f(self.interactive_hover),
            pill_background: f(self.pill_background),
            text_faint: f(self.text_faint),
            text_muted: f(self.text_muted),
            text_normal: f(self.text_normal),
            text_on_accent: f(self.text_on_accent),
            text_selection: f(self.text_selection),
            tooltip_background: f(self.tooltip_background),
            tooltip_color: f(self.tooltip_color),
            icon_opacity: self.icon_opacity,
            icon_opacity_active: self.icon_opacity_active,
            icon_opacity_hover: self.icon_opacity_hover,
            pdf_shadow: self.pdf_shadow.into_iter().map(|s| s.map(f)).collect(),
            pdf_thumbnail_shadow: self
                .pdf_thumbnail_shadow
                .into_iter()
                .map(|s| s.map(f))
                .collect(),
            shadow_s: self.shadow_s.into_iter().map(|s| s.map(f)).collect(),
        }
    }
}

impl<C> ShadowLayer<C> {
    pub fn map<D>(self, f: impl Fn(C) -> D + Copy) -> ShadowLayer<D> {
        ShadowLayer {
            x: self.x,
            y: self.y,
            blur: self.blur,
            spread: self.spread,
            color: f(self.color),
            inset: self.inset,
        }
    }
}
