//! Shared geometry for BibleOWN's responsive interface.
//!
//! The visual language stays theme-driven; this module only makes spacing,
//! control heights and touch targets consistent between mobile screens.

/// Base spacing unit used by the mobile UI.
pub const SPACE: f32 = 4.0;
/// Standard horizontal inset for screen content.
pub const SCREEN_INSET: f32 = 16.0;
/// Minimum Android touch target and standard mobile control height.
pub const TOUCH_TARGET: f32 = 48.0;
/// Standard mobile toolbar height.
pub const TOOLBAR_HEIGHT: f32 = 48.0;
/// Standard icon glyph size inside a touch target.
pub const ICON_SIZE: f32 = 20.0;
/// Standard rounded corner radius for controls and cards.
pub const RADIUS: f32 = 8.0;

/// Width left for a label between two 48 px arrow buttons on the narrowest
/// supported 360 px viewport (16 px outer insets and two 4 px gaps).
pub const MOBILE_STEPPER_LABEL_WIDTH: f32 = 224.0;

/// Maximum tab widths. Short titles keep their natural width; long titles are
/// truncated so several tabs remain visible on narrow screens.
pub const MOBILE_TAB_WIDTH: f32 = 150.0;
pub const DESKTOP_TAB_WIDTH: f32 = 210.0;

/// Contrast for a text sample over an opaque background, in linear sRGB.
pub(crate) fn contrast(ink: gpui_kit::Hsla, paper: gpui_kit::Hsla) -> f32 {
    fn luminance(c: gpui_kit::Rgba) -> f32 {
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    let bg = gpui_kit::Rgba::from(paper);
    let mut fg = gpui_kit::Rgba::from(ink);
    fg.r = fg.r * fg.a + bg.r * (1. - fg.a);
    fg.g = fg.g * fg.a + bg.g * (1. - fg.a);
    fg.b = fg.b * fg.a + bg.b * (1. - fg.a);
    let (a, b) = (luminance(fg), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[::core::prelude::v1::test]
fn contrast_endpoints() {
    use gpui_kit::Hsla;
    assert!((contrast(Hsla::black(), Hsla::white()) - 21.).abs() < 0.01);
    assert_eq!(contrast(Hsla::white(), Hsla::white()), 1.);
}
