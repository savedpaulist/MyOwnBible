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

#[cfg(all(target_os = "android", feature = "eink"))]
fn apply_eink_defaults_once() {
    let marker = app_state::paths::data_dir().join("eink-font-defaults-v2-applied");
    if marker.exists() {
        return;
    }

    let mut settings = app_state::settings::load();
    settings.theme = "E-ink".to_string();
    settings.ui_font_family = "Noto Sans".to_string();
    settings.reading_font_family = "Noto Sans".to_string();
    settings.dictionary_font_family = "Noto Sans".to_string();
    settings.left_panel_font_family = "Noto Sans".to_string();
    settings.notes_font_family = "Noto Sans".to_string();
    settings.side_panel_font_family = "Noto Sans".to_string();
    settings.usage_chart_font_family = "Noto Sans".to_string();
    match app_state::settings::save(&settings) {
        Ok(()) => {
            if let Err(error) = std::fs::write(&marker, b"E-ink\n") {
                log::warn!("failed to save E-ink defaults marker: {error}");
            }
        }
        Err(error) => log::warn!("failed to select the E-ink default theme: {error:#}"),
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("BibleOWN"),
    );
    jni::install_panic_hook();

    // Some E-ink firmware advertises Vulkan support but crashes inside the
    // vendor driver before wgpu can perform its normal OpenGL fallback.
    #[cfg(feature = "eink")]
    gpui_mobile::android::host::set_gpu_backend(gpui_mobile::android::host::GpuBackend::Gl);
    #[cfg(feature = "eink")]
    gpui_mobile::android::window::set_high_refresh_enabled(false);
    #[cfg(feature = "eink")]
    gpui_mobile::android::platform::set_bundled_fonts_only(true);

    if let Some(data_dir) = app.internal_data_path() {
        app_state::paths::set_data_dir_override(Some(data_dir.join("BibleOWN")));
    }
    #[cfg(feature = "eink")]
    apply_eink_defaults_once();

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
