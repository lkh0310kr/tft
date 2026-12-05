//! GPUI's view of the shared design tokens.

use gpui::Hsla;

pub type Tokens = crate::foundation::design::Tokens<Hsla>;
pub type ShadowLayer = crate::foundation::design::ShadowLayer<Hsla>;

fn color(c: crate::foundation::design::Color) -> Hsla {
    Hsla {
        h: c.h,
        s: c.s,
        l: c.l,
        a: c.a,
    }
}

pub fn dark() -> Tokens {
    crate::foundation::design::dark().map(color)
}

pub fn light() -> Tokens {
    crate::foundation::design::light().map(color)
}
