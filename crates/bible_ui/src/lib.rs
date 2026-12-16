//! Presentation: единственный крейт, зависящий от gpui-kit (architecture.md §6).
//!
//! Этап 1: каркас окна «как в Zed» — TitleBar + DockArea + StatusBar,
//! раскладка сохраняется в layout.json и восстанавливается при запуске.

pub mod annotations;
pub mod article;
pub mod article_tab;
pub mod bidi;
pub mod chains;
mod chapter_cache;
pub mod command_palette;
pub mod context;
pub mod design;
mod dictionary;
pub mod i18n;
pub mod jump;
pub mod library;
pub mod mobile;
mod morphology_colors;
pub mod navigation;
mod note_events;
mod note_markup;
pub mod note_tab;
mod note_templates;
pub mod notes;
pub mod panels;
mod questions;
pub mod reader;
mod reading_plan;
pub mod search;
pub mod services;
pub mod settings;
pub mod sidebar;
mod sync;
pub mod text;
pub mod theme;
pub mod ui_scale;
mod usage;
mod verse_formatting;
mod verse_picker;
mod verse_preview;
pub mod workspace;
mod workspace_tabs;

#[cfg(not(target_os = "android"))]
use gpui_kit::assets::AllAssets;
use gpui_kit::component::TitleBar;
use gpui_kit::*;
use shell::services::AppServices;

#[cfg(not(target_os = "android"))]
pub fn run() {
    // Логирование в stderr (RUST_LOG, по умолчанию info): log::error! из
    // панелей и shell раньше улетал в никуда — логгера в приложении не было.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    // AllAssets — полный каталог lucide (Assets вшивает только дефолтный
    // набор компонентов): нужен для иконок Status bar (Link2, SquarePen)
    // и маркера цепочек (Link) — этапы 18/20.
    gpui_kit::application()
        .with_assets(AllAssets)
        // GPUI intentionally keeps a macOS application alive after its last
        // window closes. BibleOWN is a document-style single-workspace app,
        // so closing its window must terminate the process on every OS.
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| launch(cx, false));
}

/// Start BibleOWN inside a platform supplied by `gpui-mobile`.
///
/// Android owns the native event loop and surface, therefore this function
/// only initializes the shared UI and opens the workspace window. Domain and
/// application services are exactly the same ones used by the desktop entry.
#[cfg(target_os = "android")]
pub fn run_mobile(cx: &mut App) {
    launch(cx, true);
}

fn launch(cx: &mut App, mobile_host: bool) {
    gpui_kit::init(cx);
    #[cfg(not(target_os = "android"))]
    for bytes in [
        include_bytes!("../../../android/app/src/main/assets/fonts/GentiumPlus-Regular.ttf")
            .as_slice(),
        include_bytes!("../../../android/app/src/main/assets/fonts/NotoSans-Regular.ttf")
            .as_slice(),
        include_bytes!("../../../android/app/src/main/assets/fonts/NotoSerifHebrew-Variable.ttf")
            .as_slice(),
    ] {
        if let Err(error) = cx
            .text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(bytes)])
        {
            log::warn!("Interlinear font: {error}");
        }
    }
    gpui_kit::base::set_mobile_interactions(crate::mobile::is_mobile_layout());
    cx.set_app_identity(
        if mobile_host {
            "com.bibleown.mobile"
        } else {
            "com.bibleown.desktop"
        },
        "MyOwnBible",
    );

    // Глобальные горячие клавиши (architecture.md §5.5, §6.5): история
    // ←/→ и палитра перехода к стиху. Обработчики — на корневом div окна.
    cx.bind_keys([
        KeyBinding::new("ctrl-alt-left", navigation::NavigateBack, None),
        KeyBinding::new("ctrl-alt-right", navigation::NavigateForward, None),
        KeyBinding::new("ctrl-p", navigation::OpenVerseJump, None),
        KeyBinding::new("ctrl-shift-p", navigation::OpenCommandPalette, None),
        KeyBinding::new("ctrl-t", navigation::NewReadingTab, None),
        // `ctrl` maps to Command on macOS in GPUI key bindings.
        KeyBinding::new("ctrl-+", navigation::IncreaseInterfaceScale, None),
        KeyBinding::new("ctrl-=", navigation::IncreaseInterfaceScale, None),
        KeyBinding::new("ctrl--", navigation::DecreaseInterfaceScale, None),
    ]);

    // Глобалы приложения: сервисы (модули, настройки) и шина навигации.
    // Должны появиться до создания панелей — они читают их в new().
    cx.set_global(services::Services(std::sync::Arc::new(
        AppServices::bootstrap(),
    )));
    gpui_kit::base::TextSelection::set_copy_formatter(reader::format_bible_selection, cx);
    i18n::sync(cx);
    // Тема — после глобала services (init читает сохранённый выбор),
    // до создания окон (они рисуются уже в ней).
    theme::init(cx);
    navigation::init(cx);
    sync::init(cx);

    panels::register_all(cx);

    #[cfg(feature = "mobile-layout-preview")]
    let mut window_size = size(px(412.0), px(892.0));
    #[cfg(not(feature = "mobile-layout-preview"))]
    let mut window_size = size(px(1440.0), px(900.0));
    if let Some(display) = cx.primary_display() {
        let display_size = display.bounds().size;
        window_size.width = window_size.width.min(display_size.width * 0.9);
        window_size.height = window_size.height.min(display_size.height * 0.9);
    }
    let bounds = Bounds::centered(None, window_size, cx);

    #[cfg(feature = "mobile-layout-preview")]
    let window_min_size = Size {
        width: px(360.),
        height: px(640.),
    };
    #[cfg(not(feature = "mobile-layout-preview"))]
    let window_min_size = Size {
        width: px(640.),
        height: px(480.),
    };

    let options = if mobile_host {
        WindowOptions::default()
    } else {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(window_min_size),
            ..TitleBar::window_options()
        }
    };

    let main_window = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| workspace::WorkspaceView::new(window, cx))
    })
    .expect("failed to open window");

    // Closing the main workspace is stronger than closing an auxiliary
    // window: it also closes Settings/Search windows and stops background
    // executors. This covers the case where Settings is still open.
    if !mobile_host {
        let main_window_id = main_window.0.window_id();
        cx.on_window_closed(move |cx, closed| {
            if closed == main_window_id {
                // Quit after GPUI finishes dispatching the close event;
                // platform shutdown must not re-enter a borrowed App.
                cx.defer(|cx| cx.quit());
            }
        })
        .detach();
    }

    if !mobile_host
        && !services::app_services_arc(cx)
            .settings
            .read()
            .initial_setup_completed
    {
        settings::open_settings_window(cx);
    }

    cx.activate(true);
    let services = services::app_services_arc(cx);
    cx.spawn(async move |cx| {
        let initial = services.clone();
        cx.background_executor()
            .spawn(async move {
                shell::search::warm_indexes(&initial);
            })
            .await;
        let mut watcher = shell::search::ModuleWatcher::default();
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            #[cfg(target_os = "android")]
            if gpui_mobile::android::jni::activity_paused() {
                continue;
            }
            let app = services.clone();
            let changed;
            (watcher, changed) = cx
                .background_executor()
                .spawn(async move {
                    let changed = watcher.poll(&app.registry).unwrap_or_else(|error| {
                        log::debug!("module scan unavailable: {error:#}");
                        false
                    });
                    if changed {
                        shell::search::warm_indexes(&app);
                    }
                    (watcher, changed)
                })
                .await;
            if changed {
                cx.update(|cx| {
                    navigation::notify_settings_changed(cx);
                    cx.refresh_windows();
                });
            }
        }
    })
    .detach();
}
