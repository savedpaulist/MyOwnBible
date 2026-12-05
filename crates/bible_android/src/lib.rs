//! Android entry point for BibleOWN.
//!
//! The Java `NativeActivity` owns Android lifecycle and input. `gpui-mobile`
//! supplies the GPUI platform; all application logic remains in the existing
//! `bible_ui`, `shell`, and domain crates.

#[cfg(target_os = "android")]
use gpui::Application;
#[cfg(target_os = "android")]
use gpui_kit::assets::AllAssets;
#[cfg(target_os = "android")]
use gpui_mobile::android::jni;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("BibleOWN"),
    );
    jni::install_panic_hook();

    if let Some(data_dir) = app.internal_data_path() {
        app_state::paths::set_data_dir_override(Some(data_dir.join("BibleOWN")));
    }

    let _platform = jni::init_platform(&app);
    let Some(platform) = jni::shared_platform() else {
        log::error!("gpui-mobile did not initialize the Android platform");
        return;
    };

    // The mobile platform does not go through `gpui_kit::application()`, so
    // register the same embedded Lucide catalog explicitly. Without this,
    // SVG-backed buttons render as empty rounded rectangles on Android.
    Application::with_platform(platform.into_rc())
        .with_assets(AllAssets)
        .run(|cx| {
            bible_ui::run_mobile(cx);
        });
}
