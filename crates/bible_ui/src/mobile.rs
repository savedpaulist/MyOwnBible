//! Presentation-only mobile switches.
//!
//! Android uses the same views through the external GPUI mobile host.  The
//! preview feature deliberately selects the same composition on desktop so
//! the layout can be developed and regression-tested without an emulator.

/// Whether the current window should use the Android workspace composition.
pub const fn is_mobile_layout() -> bool {
    cfg!(target_os = "android") || cfg!(feature = "mobile-layout-preview")
}

/// Top system-bar inset in logical pixels. Android renders the GPUI surface
/// edge-to-edge, so application chrome must explicitly stay below the status
/// bar. The desktop preview intentionally has no synthetic inset.
pub fn safe_area_top() -> f32 {
    #[cfg(target_os = "android")]
    {
        // Android's traditional status bar is 24 dp high. On Android 15 the
        // NativeActivity content rect may still report zero while edge-to-edge
        // enforcement draws our surface below the system bar, so always keep
        // at least that standard inset. Devices with a taller cutout continue
        // to use the larger platform-reported safe area.
        const ANDROID_STATUS_BAR_DP: f32 = 24.0;
        gpui_mobile::safe_area_insets().0.max(ANDROID_STATUS_BAR_DP)
    }
    #[cfg(not(target_os = "android"))]
    {
        0.0
    }
}

pub(crate) fn quit(cx: &gpui_kit::App) {
    #[cfg(target_os = "android")]
    {
        // GPUI's shutdown callback needs an exclusive App borrow. Queue it
        // outside the click handler so Android can finish the native loop.
        cx.foreground_executor()
            .spawn(async {
                if let Some(platform) = gpui_mobile::android::jni::platform() {
                    platform.quit();
                }
            })
            .detach();
    }
    #[cfg(not(target_os = "android"))]
    cx.quit();
}
