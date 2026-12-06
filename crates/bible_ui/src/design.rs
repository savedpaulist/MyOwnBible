//! Shared geometry for BibleOWN's responsive interface.
//!
//! The visual language stays theme-driven; this module only makes spacing,
//! control heights and touch targets consistent between mobile screens.

/// Base spacing unit used by the mobile UI.
pub const SPACE: f32 = 4.0;
/// Standard horizontal inset for screen content.
pub const SCREEN_INSET: f32 = 16.0;
/// Minimum Android touch target and standard mobile control height.
pub const TOUCH_TARGET: f32 = 44.0;
/// Standard mobile toolbar height.
pub const TOOLBAR_HEIGHT: f32 = 48.0;
/// Standard icon glyph size inside a touch target.
pub const ICON_SIZE: f32 = 20.0;
/// Standard rounded corner radius for controls and cards.
pub const RADIUS: f32 = 8.0;

/// Width left for a label between two 44 px arrow buttons on the narrowest
/// supported 360 px viewport (16 px outer insets and two 4 px gaps).
pub const MOBILE_STEPPER_LABEL_WIDTH: f32 = 232.0;

/// Fixed tab widths keep the close button and the next tab at a stable x
/// coordinate while titles change. Desktop has room for a little more text;
/// mobile deliberately keeps two tabs partially discoverable on screen.
pub const MOBILE_TAB_WIDTH: f32 = 180.0;
pub const DESKTOP_TAB_WIDTH: f32 = 240.0;
