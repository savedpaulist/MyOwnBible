//! Android's surface may remain full size while the keyboard covers its bottom.
use std::ops::Range;

/// The caret is already translated by the previous frame. Recover its original
/// position first, so repeated frames and keyboard animation never accumulate pan.
pub(super) fn offset(
    caret: Range<f32>,
    previous: f32,
    height: f32,
    keyboard: f32,
    safe_top: f32,
) -> f32 {
    if keyboard <= 0. {
        return 0.;
    }
    let bottom = height - keyboard - 16.;
    let required = caret.end + previous - bottom;
    let available = caret.start + previous - safe_top.max(24.);
    required.min(available).clamp(0., keyboard + 16.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_keyboard_and_resets() {
        let pan = offset(700.0..720., 0., 800., 300., 24.);
        assert_eq!(pan, 236.);
        assert_eq!(offset(464.0..484., pan, 800., 300., 24.), pan);
        assert_eq!(offset(464.0..484., pan, 800., 200., 24.), 136.);
        assert_eq!(offset(464.0..484., pan, 800., 0., 24.), 0.);
    }

    #[test]
    fn leaves_visible_caret_alone_and_respects_cutout() {
        assert_eq!(offset(100.0..120., 0., 800., 300., 24.), 0.);
        assert_eq!(offset(310.0..334., 0., 360., 290., 46.), 264.);
    }
}
