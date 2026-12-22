//! Полноценная панель настроек приложения.
//!
//! Настройки сгруппированы по задачам: каталоги и базовые параметры,
//! оформление, отдельная страница типографики, чтение и переходы.
//! Изменения интерфейса применяются сразу; каталоги — по явной кнопке.

use shell::settings::{Directory, DirectoryChange, DirectoryError};
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::setting::{
    SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use bible_domain::ports::{ModuleCatalog as _, ModuleKind};

use crate::navigation;
use crate::services::app_services;

mod learning;

#[derive(Clone, Copy)]
enum FontPreviewTarget {
    Interface,
    Bible,
    SidePanels,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeyTarget {
    ScrollUp,
    ScrollDown,
}

static LAST_SETTINGS_SAVE_STATUS: StdMutex<Option<String>> = StdMutex::new(None);
static SETTINGS_WINDOW_OPENING: AtomicBool = AtomicBool::new(false);
static REINDEX_TOTAL: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_save_status(message: String) {
    if let Ok(mut status) = LAST_SETTINGS_SAVE_STATUS.lock() {
        *status = Some(message);
    }
}

fn last_save_status() -> Option<String> {
    LAST_SETTINGS_SAVE_STATUS
        .lock()
        .ok()
        .and_then(|status| status.clone())
}

// Android's SAF bridge returns a private cache copy. Desktop pickers return
// the user's original path, which must never be removed.
struct PickedFile(std::path::PathBuf);

#[cfg(target_os = "android")]
impl Drop for PickedFile {
    fn drop(&mut self) {
        if let Some(parent) = self.0.parent()
            && parent
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("gpui-import-"))
        {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_dir(parent);
        }
    }
}

pub struct SettingsPanel {
    focus_handle: FocusHandle,
    modules_dir_input: Entity<InputState>,
    notes_dir_input: Entity<InputState>,
    theme_name_input: Entity<InputState>,
    theme_background_picker: Entity<ColorPickerState>,
    custom_theme_pickers: Vec<(&'static str, Entity<ColorPickerState>)>,
    status: Option<String>,
    pages: Option<Vec<SettingPage>>,
    system_fonts: Option<Vec<String>>,
    mobile_page: usize,
    capturing_hotkey: Option<HotkeyTarget>,
    /// Theme active before the first live generator preview.
    theme_before_preview: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// Root of the dedicated settings window. Keeping this separate from
/// `SettingsPanel` means the same settings UI remains testable as a normal
/// entity while it is no longer part of the workspace dock/layout.
pub struct SettingsWindow {
    panel: Entity<SettingsPanel>,
    initial_setup: bool,
}

impl SettingsWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.on_release(|_, cx| {
            cx.defer(|cx| navigation::request_close_mobile_settings(cx));
        })
        .detach();
        Self {
            panel: cx.new(|cx| SettingsPanel::new(window, cx)),
            initial_setup: !app_services(cx).settings().initial_setup_completed,
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = app_services(cx).settings().interface_scale.clamp(0.8, 1.6);
        window.set_rem_size(px(16.0 * scale));
        let initial_setup = self.initial_setup;
        let mobile = crate::mobile::is_mobile_layout();
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .children(mobile.then(|| {
                div()
                    .h(px(32.))
                    .flex_shrink_0()
                    .bg(cx.theme().background)
            }))
            .children((!mobile).then(|| {
                TitleBar::new().child(
                    h_flex()
                        .h_full()
                        .px_3()
                        .items_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if initial_setup {
                            crate::i18n::tr_static("Первоначальная настройка").to_string()
                        } else {
                            crate::i18n::tr(cx, "Настройки").to_string()
                        }),
                )
            }))
            .children(mobile.then(|| {
crate::panel_window::toolbar(crate::i18n::tr(cx,"Настройки"),cx)
                    .child(
                        Button::new("close-mobile-settings")
                            .ghost()
                            .small()
                            .label(crate::i18n::tr(cx, "Закрыть настройки"))
                            .on_click(|_, window, _| window.remove_window()),
                    )
            }))
            .when(initial_setup, |this| {
                this.child(
                    v_flex()
                        .mx_4()
                        .mt_3()
                        .p_3()
                        .gap_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().sidebar)
                        .child(crate::i18n::tr_static("Выберите язык и папки модулей/заметок на странице «Общие», затем тему и масштаб на странице «Внешний вид». Модули нужно скачать, распаковать из архивов в одну папку и указать эту папку здесь."))
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    Button::new("first-run-download-modules")
                                        .small()
                                        .label(crate::i18n::tr_static("Где скачать модули"))
                                        .on_click(|_, _, cx| cx.open_url("https://www.ph4.ru/b4_1.php")),
                                )
                                .child(
                                    Button::new("finish-first-run")
                                        .primary()
                                        .small()
                                        .label(crate::i18n::tr_static("Завершить настройку"))
                                        .on_click(|_, window, cx| {
                                            match shell::settings::update(app_services(cx), |settings| {
                                                settings.initial_setup_completed = true;
                                            }) {
                                                Ok(()) => window.remove_window(),
                                                Err(error) => log::error!("failed to finish initial setup: {error:#}"),
                                            }
                                        }),
                                ),
                        ),
                )
            })
            .child(div().flex_1().min_h_0().child(self.panel.clone()))
    }
}

/// Open or focus the single settings window, following Zed's additional
/// window pattern. A second click never creates a duplicate window.
pub fn open_settings_window(cx: &mut App) {
    if crate::mobile::is_mobile_layout() {
        navigation::request_open_mobile_settings(cx);
        return;
    }
    if let Some(existing) = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<SettingsWindow>())
    {
        let _ = existing.update(cx, |_, window, _| window.activate_window());
        return;
    }

    // Two click/key events can arrive before the deferred open runs. Treat
    // that short interval as an existing window as well, otherwise both
    // callbacks create their own Settings window.
    if SETTINGS_WINDOW_OPENING.swap(true, Ordering::AcqRel) {
        return;
    }

    cx.defer(|cx| {
        let options = crate::panel_window::options(
            cx,
            size(px(980.), px(720.)),
            size(px(720.), px(480.)),
            0.9,
        );
        let result = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| SettingsWindow::new(window, cx))
        });
        SETTINGS_WINDOW_OPENING.store(false, Ordering::Release);
        if let Err(error) = result {
            log::error!("failed to open settings window: {error:#}");
        }
    });
}

impl SettingsPanel {
    pub const NAME: &'static str = "settings";

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = shell::settings::current(app_services(cx));
        let modules_dir_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.modules_dir.to_string_lossy().to_string())
        });
        let notes_dir_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr(cx, "Не выбрано — заметки отключены"))
                .default_value(
                    settings
                        .notes_dir
                        .as_ref()
                        .map(|dir| dir.to_string_lossy().to_string())
                        .unwrap_or_default(),
                )
        });
        let generated_background =
            crate::annotations::parse_hex(&settings.theme_generator_background)
                .unwrap_or_else(|| hsla(0.43, 0.12, 0.18, 1.0));
        let theme_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Моя тема"))
                .default_value(settings.theme_generator_name.clone())
        });
        let theme_background_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(generated_background));
        let current_palette = crate::theme::current_palette(cx);
        let custom_theme_pickers = crate::theme::CUSTOM_THEME_FIELDS
            .iter()
            .map(|&(key, fallback)| {
                let value = current_palette
                    .get(key)
                    .map(String::as_str)
                    .unwrap_or(fallback);
                let color = crate::annotations::parse_hex(value)
                    .or_else(|| crate::annotations::parse_hex(fallback))
                    .unwrap_or_else(|| hsla(0., 0., 0., 1.));
                (
                    key,
                    cx.new(|cx| ColorPickerState::new(window, cx).default_value(color)),
                )
            })
            .collect::<Vec<_>>();
        let settings_bus = navigation::bus(cx);
        let settings_subscription = cx.subscribe(
            &settings_bus,
            |this, _, _: &navigation::SettingsChanged, cx| {
                this.pages = None;
                cx.notify();
            },
        );

        let theme_preview_subscription = cx.subscribe(
            &theme_background_picker,
            |this, _, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(Some(color)) = event else {
                    return;
                };
                if this.theme_before_preview.is_none() {
                    this.theme_before_preview = Some(app_services(cx).settings().theme.clone());
                }
                let color = crate::annotations::to_hex(*color);
                if let Err(error) = crate::theme::preview_analogous(&color, cx) {
                    this.status =
                        Some(crate::i18n::message("Не удалось показать тему: {}", &error));
                }
                cx.refresh_windows();
            },
        );

        let mut subscriptions = vec![settings_subscription, theme_preview_subscription];
        for (_, picker) in &custom_theme_pickers {
            subscriptions.push(
                cx.subscribe(picker, |this, _, event: &ColorPickerEvent, cx| {
                    let ColorPickerEvent::Change(Some(_)) = event else {
                        return;
                    };
                    if this.theme_before_preview.is_none() {
                        this.theme_before_preview = Some(app_services(cx).settings().theme.clone());
                    }
                    let colors = this.custom_palette(cx);
                    if let Err(error) = crate::theme::preview_custom_theme(&colors, cx) {
                        this.status =
                            Some(crate::i18n::message("Не удалось показать тему: {}", &error));
                    }
                    this.pages = None;
                    cx.refresh_windows();
                    cx.notify();
                }),
            );
        }

        Self {
            focus_handle: cx.focus_handle(),
            modules_dir_input,
            notes_dir_input,
            theme_name_input,
            theme_background_picker,
            custom_theme_pickers,
            status: None,
            pages: None,
            system_fonts: None,
            mobile_page: 0,
            capturing_hotkey: None,
            theme_before_preview: None,
            _subscriptions: subscriptions,
        }
    }

    fn cancel_theme_preview(&mut self, cx: &mut Context<Self>) {
        let theme = self
            .theme_before_preview
            .take()
            .unwrap_or_else(|| app_services(cx).settings().theme.clone());
        crate::theme::apply(&theme, cx);
        self.status = Some(crate::i18n::tr(cx, "Предпросмотр отменён").to_string());
        cx.refresh_windows();
    }

    fn custom_palette(&self, cx: &App) -> std::collections::BTreeMap<String, String> {
        self.custom_theme_pickers
            .iter()
            .filter_map(|(key, picker)| {
                picker
                    .read(cx)
                    .value()
                    .map(|color| ((*key).to_string(), crate::annotations::to_hex(color)))
            })
            .collect()
    }

    fn reload_custom_theme_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let colors = crate::theme::current_palette(cx);
        for (key, picker) in &self.custom_theme_pickers {
            let Some(color) = colors
                .get(*key)
                .and_then(|value| crate::annotations::parse_hex(value))
            else {
                continue;
            };
            picker.update(cx, |picker, cx| picker.set_value(color, window, cx));
        }
        self.pages = None;
        cx.notify();
    }

    fn hotkey_label(value: Option<&str>, cx: &App) -> String {
        match value {
            None => crate::i18n::tr(cx, "Не назначена").to_string(),
            Some("volumeup") => crate::i18n::tr(cx, "Громкость +").to_string(),
            Some("volumedown") => crate::i18n::tr(cx, "Громкость −").to_string(),
            Some("volumemute") => crate::i18n::tr(cx, "Отключение звука").to_string(),
            Some(key) => Keystroke::parse_with_os(key, cx.platform_info().os)
                .map(|key| key.display(cx.platform_info().os).to_string())
                .unwrap_or_else(|_| key.to_string()),
        }
    }

    fn hotkey_assignment_item(
        panel: &WeakEntity<Self>,
        target: HotkeyTarget,
        title: &'static str,
    ) -> SettingItem {
        let panel = panel.clone();
        SettingItem::render(move |_options, _window, cx| {
            let mobile = crate::mobile::is_mobile_layout();
            let capturing = panel
                .upgrade()
                .is_some_and(|panel| panel.read(cx).capturing_hotkey == Some(target));
            let settings = app_services(cx).settings();
            let assigned = match target {
                HotkeyTarget::ScrollUp => settings.scroll_up_hotkey.as_deref(),
                HotkeyTarget::ScrollDown => settings.scroll_down_hotkey.as_deref(),
            };
            let has_binding = assigned.is_some();
            let assigned = Self::hotkey_label(assigned, cx);
            drop(settings);
            let assign_id = match target {
                HotkeyTarget::ScrollUp => "assign-scroll-up-hotkey",
                HotkeyTarget::ScrollDown => "assign-scroll-down-hotkey",
            };
            let clear_id = match target {
                HotkeyTarget::ScrollUp => "clear-scroll-up-hotkey",
                HotkeyTarget::ScrollDown => "clear-scroll-down-hotkey",
            };
            let assign_panel = panel.clone();
            let clear_panel = panel.clone();
            let summary = v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(crate::i18n::tr(cx, title))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(assigned),
                );
            let assign = Button::new(assign_id)
                .small()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(if capturing {
                    crate::i18n::tr(cx, "Нажмите клавишу…")
                } else {
                    crate::i18n::tr(cx, "Назначить клавишу")
                })
                .on_click(move |_, window, cx| {
                    let _ = assign_panel.update(cx, |panel, cx| {
                        panel.capturing_hotkey = Some(target);
                        panel.focus_handle.focus(window, cx);
                        cx.notify();
                    });
                });
            let clear = Button::new(clear_id)
                .ghost()
                .small()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(crate::i18n::tr(cx, "Сбросить"))
                .on_click(move |_, _, cx| {
                    let cleared = Self::persist_settings(cx, move |settings| match target {
                        HotkeyTarget::ScrollUp => settings.scroll_up_hotkey = None,
                        HotkeyTarget::ScrollDown => settings.scroll_down_hotkey = None,
                    });
                    if cleared {
                        let _ = clear_panel.update(cx, |panel, cx| {
                            panel.capturing_hotkey = None;
                            cx.notify();
                        });
                    }
                });
            if mobile {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(summary)
                    .child(assign)
                    .when(has_binding && !capturing, |v| v.child(clear))
                    .when(capturing, |v| {
                        v.child(crate::mobile::text(
                            "Нажмите «Назад», чтобы отменить назначение.",
                            "Press Back to cancel.",
                        ))
                    })
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(summary)
                    .child(assign)
                    .child(clear)
                    .into_any_element()
            }
        })
    }

    fn handle_hotkey_capture(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.capturing_hotkey else {
            return;
        };
        if crate::mobile::is_mobile_layout() && event.keystroke.key == "escape" {
            self.capturing_hotkey = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let key = event.keystroke.unparse(cx.platform_info().os);
        if Self::persist_settings(cx, move |settings| match target {
            HotkeyTarget::ScrollUp => {
                settings.scroll_up_hotkey = Some(key.clone());
                if settings.scroll_down_hotkey.as_deref() == Some(key.as_str()) {
                    settings.scroll_down_hotkey = None;
                }
            }
            HotkeyTarget::ScrollDown => {
                settings.scroll_down_hotkey = Some(key.clone());
                if settings.scroll_up_hotkey.as_deref() == Some(key.as_str()) {
                    settings.scroll_up_hotkey = None;
                }
            }
        }) {
            self.capturing_hotkey = None;
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn theme_selection_item(panel: &WeakEntity<Self>) -> SettingItem {
        let panel = panel.clone();
        SettingItem::new(
            crate::i18n::tr_static("Цветовая тема"),
            SettingField::render(move |_options, _window, cx| {
                let current = app_services(cx).settings().theme.clone();
                let previewing = panel
                    .upgrade()
                    .is_some_and(|panel| panel.read(cx).theme_before_preview.is_some());
                let display_name = if previewing {
                    crate::i18n::tr(cx, "Предпросмотр темы").to_string()
                } else {
                    current.clone()
                };
                let previous_panel = panel.clone();
                let next_panel = panel.clone();
                let menu_panel = panel.clone();
                let selected = current.clone();
                let mobile = crate::mobile::is_mobile_layout();
                h_flex()
                    .w(px(if mobile { 328. } else { 360. }))
                    .max_w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("previous-colour-theme")
                            .ghost()
                            .small()
                            .w(px(crate::design::TOUCH_TARGET))
                            .h(px(crate::design::TOUCH_TARGET))
                            .icon(IconName::ChevronLeft)
                            .accessibility_label(crate::i18n::tr(cx, "Предыдущая тема"))
                            .on_click(move |_, window, cx| {
                                crate::theme::select_adjacent(false, cx);
                                let _ = previous_panel.update(cx, |panel, cx| {
                                    panel.theme_before_preview = None;
                                    panel.reload_custom_theme_pickers(window, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("colour-theme-menu")
                            .small()
                            .w(px(if mobile {
                                crate::design::MOBILE_STEPPER_LABEL_WIDTH
                            } else {
                                264.
                            }))
                            .flex_none()
                            .min_w_0()
                            .h(px(crate::design::TOUCH_TARGET))
                            .justify_between()
                            .label(display_name)
                            .dropdown_menu(move |mut menu, _, cx| {
                                for name in crate::theme::available(cx) {
                                    let name = name.to_string();
                                    let checked = name == selected;
                                    let selected_name = name.clone();
                                    let panel = menu_panel.clone();
                                    menu = menu.item(
                                        crate::mobile::menu_item(name).checked(checked).on_click(
                                            move |_, window, cx| {
                                                crate::theme::select(&selected_name, cx);
                                                let _ = panel.update(cx, |panel, cx| {
                                                    panel.theme_before_preview = None;
                                                    panel.reload_custom_theme_pickers(window, cx);
                                                });
                                            },
                                        ),
                                    );
                                }
                                menu.scrollable(true)
                            }),
                    )
                    .child(
                        Button::new("next-colour-theme")
                            .ghost()
                            .small()
                            .w(px(crate::design::TOUCH_TARGET))
                            .h(px(crate::design::TOUCH_TARGET))
                            .icon(IconName::ChevronRight)
                            .accessibility_label(crate::i18n::tr(cx, "Следующая тема"))
                            .on_click(move |_, window, cx| {
                                crate::theme::select_adjacent(true, cx);
                                let _ = next_panel.update(cx, |panel, cx| {
                                    panel.theme_before_preview = None;
                                    panel.reload_custom_theme_pickers(window, cx);
                                });
                            }),
                    )
            }),
        )
    }

    fn generated_theme_item(
        panel: &WeakEntity<Self>,
        name_input: &Entity<InputState>,
        picker: &Entity<ColorPickerState>,
    ) -> SettingItem {
        let panel = panel.clone();
        let name_input = name_input.clone();
        let picker = picker.clone();
        SettingItem::render(move |_options, _window, cx| {
            let mobile = crate::mobile::is_mobile_layout();
            let create_panel = panel.clone();
            let cancel_panel = panel.clone();
            let name_input = name_input.clone();
            let picker = picker.clone();
            let create_picker = picker.clone();
            let create_name_input = name_input.clone();
            let preview_active = panel
                .upgrade()
                .is_some_and(|panel| panel.read(cx).theme_before_preview.is_some());
            let name_label = div()
                .when(!mobile, |this| this.w(px(120.)).flex_shrink_0())
                .text_sm()
                .child(crate::i18n::tr(cx, "Название"));
            let name_field = div().flex_1().min_w_0().child(Input::new(&name_input));
            let color_label = div()
                .when(!mobile, |this| this.w(px(120.)).flex_shrink_0())
                .text_sm()
                .child(crate::i18n::tr(cx, "Базовый цвет"));
            let color_field = div()
                .flex_1()
                .min_w_0()
                .child(ColorSelect::new(&picker).small().w_full());
            let create = Button::new("generate-colour-harmonies")
                .xsmall()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(crate::i18n::tr(cx, "Создать тему"))
                .on_click(move |_, _, cx| {
                    let value = create_picker
                        .read(cx)
                        .value()
                        .map(crate::annotations::to_hex)
                        .unwrap_or_else(|| "#272E33".to_string());
                    let name = create_name_input.read(cx).value().trim().to_string();
                    let result = crate::theme::generate_from_background(&value, &name, cx);
                    let _ = create_panel.update(cx, |this, cx| {
                        match result {
                            Ok(names) => {
                                this.theme_before_preview = None;
                                this.status = Some(crate::i18n::pair(
                                    "Создано {} вариантов USER+{}. Выбрана аналоговая тема.",
                                    names.len(),
                                    if name.is_empty() {
                                        "Моя тема"
                                    } else {
                                        &name
                                    },
                                ));
                                navigation::notify_settings_changed(cx);
                            }
                            Err(error) => {
                                this.status = Some(crate::i18n::message(
                                    "Не удалось собрать тему: {}",
                                    &error,
                                ));
                            }
                        }
                        cx.notify();
                    });
                });
            let cancel = Button::new("cancel-colour-harmony-preview")
                .ghost()
                .xsmall()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .disabled(!preview_active)
                .label(crate::i18n::tr(cx, "Отмена"))
                .on_click(move |_, _, cx| {
                    let _ = cancel_panel.update(cx, |this, cx| {
                        this.cancel_theme_preview(cx);
                    });
                });
            let name_row = if mobile {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(name_label)
                    .child(name_field)
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(name_label)
                    .child(name_field)
                    .into_any_element()
            };
            let color_row = if mobile {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(color_label)
                    .child(color_field)
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(color_label)
                    .child(color_field)
                    .into_any_element()
            };
            let actions = if mobile {
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(create)
                    .child(cancel)
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(create)
                    .child(cancel)
                    .into_any_element()
            };
            v_flex()
                .w_full()
                .min_w_0()
                .gap_3()
                .child(name_row)
                .child(color_row)
                .child(actions)
        })
    }

    fn custom_token_example(key: &str, english: bool) -> &'static str {
        let ru = if key == "background" {
            "Фон окна"
        } else if key == "foreground" {
            "Обычный текст"
        } else if key.contains("hover") {
            "Наведение указателя"
        } else if key.contains("active") {
            "Выбранный элемент"
        } else if key.starts_with("sidebar") {
            "Левая панель"
        } else if key.starts_with("tab") {
            "Вкладки"
        } else if key.starts_with("title_bar") {
            "Заголовок окна"
        } else if key.starts_with("status_bar") {
            "Строка состояния"
        } else if key.starts_with("scrollbar") {
            "Полоса прокрутки"
        } else if key.starts_with("list") {
            "Строка списка"
        } else if key.starts_with("table") {
            "Таблица"
        } else if key.starts_with("danger") {
            "Удаление / ошибка"
        } else if key.starts_with("warning") {
            "Предупреждение"
        } else if key.starts_with("info") {
            "Информация"
        } else if key.starts_with("success") {
            "Успешное действие"
        } else if key.starts_with("link") {
            "Ссылка"
        } else if key.starts_with("primary") {
            "Основная кнопка"
        } else if key.starts_with("secondary") {
            "Вторичная кнопка"
        } else if key.starts_with("popover") {
            "Всплывающее меню"
        } else if key.starts_with("muted") {
            "Приглушённый элемент"
        } else if key.starts_with("input") {
            "Поле ввода"
        } else if key.starts_with("selection") {
            "Выделение текста"
        } else if key.starts_with("base") {
            "Смысловой цвет"
        } else {
            "Элемент интерфейса"
        };
        if english {
            match ru {
                "Фон окна" => "Window background",
                "Обычный текст" => "Normal text",
                "Наведение указателя" => "Pointer hover",
                "Выбранный элемент" => "Selected item",
                "Левая панель" => "Left panel",
                "Вкладки" => "Tabs",
                "Заголовок окна" => "Window title bar",
                "Строка состояния" => "Status bar",
                "Полоса прокрутки" => "Scrollbar",
                "Строка списка" => "List row",
                "Таблица" => "Table",
                "Удаление / ошибка" => "Delete / error",
                "Предупреждение" => "Warning",
                "Информация" => "Information",
                "Успешное действие" => "Success",
                "Ссылка" => "Link",
                "Основная кнопка" => "Primary button",
                "Вторичная кнопка" => "Secondary button",
                "Всплывающее меню" => "Popup menu",
                "Приглушённый элемент" => "Muted element",
                "Поле ввода" => "Input field",
                "Выделение текста" => "Text selection",
                "Смысловой цвет" => "Semantic color",
                _ => "Interface element",
            }
        } else {
            ru
        }
    }

    fn custom_token_usage(key: &str, english: bool) -> &'static str {
        if english {
            return match key {
                "background" => "Main canvas: reading, settings and empty workspace areas.",
                "foreground" => "Default text: verses, headings and control labels.",
                "caret" => "Text cursor in search and editing fields.",
                "border" => "Default dividers and outlines around cards and panels.",
                "ring" => "Focus outline around the active input or control.",
                key if key.starts_with("sidebar") => "Left navigation panel and its selected item.",
                key if key.starts_with("tab") => "Tab strip, inactive tabs and the active tab.",
                key if key.starts_with("title_bar") => {
                    "Application title bar at the top of the window."
                }
                key if key.starts_with("status_bar") => "Status and progress surfaces.",
                key if key.starts_with("scrollbar") => {
                    "Scrollbar thumb in lists and reading views."
                }
                key if key.starts_with("input") => "Search, name and path input fields.",
                key if key.starts_with("list") => "Rows in search results and selectable lists.",
                key if key.starts_with("table") => "Table body, header and selected rows.",
                key if key.starts_with("base") => {
                    "Semantic accent used for annotations and syntax colours."
                }
                key if key.starts_with("primary") => {
                    "Primary actions such as Save, Create and Apply."
                }
                key if key.starts_with("secondary") => "Secondary and neutral action buttons.",
                key if key.starts_with("danger") => "Destructive actions and error messages.",
                key if key.starts_with("warning") => "Warnings that require attention.",
                key if key.starts_with("info") => "Informational notices and badges.",
                key if key.starts_with("success") => {
                    "Successful completion and confirmation states."
                }
                key if key.starts_with("link") => {
                    "Clickable links in articles, notes and references."
                }
                key if key.starts_with("selection") => "Background of selected text.",
                key if key.starts_with("popover") => "Dropdowns, context menus and floating cards.",
                key if key.starts_with("muted") => {
                    "Subdued surfaces and secondary explanatory text."
                }
                _ => "Semantic interface colour used by the current component state.",
            };
        }
        match key {
            "background" => "Главный фон: чтение Библии, настройки и пустые области вкладок.",
            "foreground" => "Основной текст: стихи, заголовки и подписи элементов управления.",
            "caret" => "Текстовый курсор в поиске, заметках и других полях ввода.",
            "border" => "Обычные границы карточек, панелей и разделители между областями.",
            "ring" => "Контур фокуса вокруг активного поля или выбранного элемента.",
            "muted.background" => {
                "Приглушённая поверхность: неактивные блоки и второстепенный фон."
            }
            "muted.foreground" => "Второстепенный текст: пояснения, счётчики и неактивные подписи.",
            "popover.background" => {
                "Фон выпадающих списков, контекстных меню и всплывающих карточек."
            }
            "popover.foreground" => "Текст внутри выпадающих списков и контекстных меню.",
            "accent.background" => "Акцентная поверхность: выбранные пункты и подсветка элементов.",
            "accent.foreground" => "Текст и иконки поверх акцентной поверхности.",
            "primary.background" => {
                "Основные действия: фон кнопок «Создать», «Сохранить», «Применить»."
            }
            "primary.foreground" => "Текст и иконки на основных кнопках.",
            "primary.hover.background" => "Основная кнопка, когда на неё наведён указатель.",
            "primary.active.background" => "Основная кнопка в момент нажатия.",
            "secondary.background" => "Нейтральные и второстепенные кнопки и переключатели.",
            "secondary.foreground" => "Текст и иконки на второстепенных кнопках.",
            "secondary.hover.background" => "Второстепенная кнопка при наведении.",
            "secondary.active.background" => "Второстепенная кнопка в момент нажатия.",
            "danger.background" => "Удаление, критическая ошибка и другие опасные действия.",
            "danger.foreground" => "Текст и иконки поверх цвета ошибки или удаления.",
            "warning.background" => "Предупреждения, требующие внимания пользователя.",
            "warning.foreground" => "Текст и иконки внутри предупреждения.",
            "info.background" => "Информационные сообщения, подсказки и служебные значки.",
            "info.foreground" => "Текст и иконки внутри информационного сообщения.",
            "success.background" => {
                "Подтверждение успешного сохранения, импорта или синхронизации."
            }
            "success.foreground" => "Текст и иконки внутри сообщения об успехе.",
            "link" => "Обычные ссылки в словарях, заметках и параллельных местах.",
            "link.hover" => "Ссылка при наведении указателя.",
            "selection.background" => "Фон выделенного текста в стихах и редакторах.",
            "sidebar.background" => "Фон левого меню библиотеки, поиска и навигации.",
            "sidebar.foreground" => "Текст и иконки в левом меню.",
            "sidebar.border" => "Граница, отделяющая боковую панель от рабочей области.",
            "sidebar.accent.background" => "Фон выбранного пункта в боковой панели.",
            "sidebar.accent.foreground" => "Текст и иконка выбранного пункта боковой панели.",
            "tab.background" => "Фон неактивной вкладки.",
            "tab.foreground" => "Название и иконка неактивной вкладки.",
            "tab.active.background" => "Фон вкладки, которая сейчас открыта.",
            "tab.active.foreground" => "Название и иконка активной вкладки.",
            "tab_bar.background" => "Полоса, на которой расположены вкладки и кнопка «+».",
            "title_bar.background" => "Верхняя панель приложения с текущим местом чтения.",
            "title_bar.border" => "Нижняя граница верхней панели приложения.",
            "status_bar.background" => "Фон служебных сообщений и индикаторов выполнения.",
            "status_bar.border" => "Граница служебной области состояния.",
            "scrollbar.thumb.background" => {
                "Ползунок полосы прокрутки в чтении, списках и настройках."
            }
            "scrollbar.thumb.hover.background" => {
                "Ползунок прокрутки при наведении или перетаскивании."
            }
            "input.border" => "Контур поиска, названия темы, путей и других полей ввода.",
            "list.background" => "Основной фон строк списков, например результатов поиска.",
            "list.even.background" => "Чередующийся фон каждой второй строки списка.",
            "list.hover.background" => "Строка списка при наведении указателя.",
            "list.active.background" => "Фон выбранной строки списка.",
            "list.active.border" => "Контур выбранной строки списка.",
            "list.highlight.foreground" => {
                "Подсвеченное совпадение, например найденное слово в результате поиска."
            }
            "table.background" => "Основной фон таблиц.",
            "table.head.background" => "Фон строки заголовков таблицы.",
            "table.head.foreground" => "Текст в заголовках столбцов таблицы.",
            "table.even.background" => "Чередующийся фон каждой второй строки таблицы.",
            "table.hover.background" => "Строка таблицы при наведении.",
            "table.active.background" => "Фон выбранной строки таблицы.",
            "table.active.border" => "Контур выбранной строки таблицы.",
            "table.row.border" => "Разделитель между строками таблицы.",
            "base.red" => "Красный смысловой цвет: ошибки и красные пометки текста.",
            "base.yellow" => "Жёлтый смысловой цвет: предупреждения и жёлтые пометки.",
            "base.green" => "Зелёный смысловой цвет: успех и зелёные пометки.",
            "base.cyan" => "Бирюзовый смысловой цвет для пометок и акцентов.",
            "base.blue" => "Синий смысловой цвет для пометок и акцентов.",
            "base.magenta" => "Пурпурный смысловой цвет для пометок и акцентов.",
            _ => "Цвет отдельного состояния элемента интерфейса.",
        }
    }

    fn custom_theme_item(
        panel: &WeakEntity<Self>,
        pickers: &[(&'static str, Entity<ColorPickerState>)],
    ) -> SettingItem {
        let panel = panel.clone();
        let pickers = pickers.to_vec();
        SettingItem::render(move |_options, _window, cx| {
            let mobile = crate::mobile::is_mobile_layout();
            let mut column = v_flex().w_full().min_w_0().gap_1();
            for (key, picker) in &pickers {
                let key = *key;
                let color = picker.read(cx).value().unwrap_or(cx.theme().accent);
                let example = Self::custom_token_example(key, crate::i18n::is_english(cx));
                let usage = Self::custom_token_usage(key, crate::i18n::is_english(cx));
                let label = div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(key);
                let usage = div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(if mobile {
                        cx.theme().foreground
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(usage);
                let picker = div()
                    .when(mobile, |this| this.w(px(164.)).flex_shrink_0())
                    .when(!mobile, |this| this.flex_basis(px(160.)).flex_1())
                    .min_w_0()
                    .child(
                        ColorSelect::new(picker)
                            .when(!mobile, |p| p.xsmall())
                            .w_full(),
                    );
                let is_text = key.ends_with("foreground")
                    || matches!(
                        key,
                        "foreground"
                            | "link"
                            | "link.hover"
                            | "list.highlight.foreground"
                            | "base.red"
                            | "base.yellow"
                            | "base.green"
                            | "base.cyan"
                            | "base.blue"
                            | "base.magenta"
                    );
                let is_outline =
                    key.contains("border") || matches!(key, "ring" | "caret" | "input.border");
                let contrast_ink = if color.l > 0.55 {
                    Hsla::black()
                } else {
                    Hsla::white()
                };
                let example = div()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if is_outline { color } else { cx.theme().border })
                    .when(is_text, |item| item.text_color(color))
                    .when(!is_text && !is_outline, |item| {
                        item.bg(color).text_color(contrast_ink)
                    })
                    .child(example);
                if mobile {
                    column = column.child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .py_2()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(usage)
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .child(label)
                                    .child(picker),
                            )
                            .when(is_text, |v| {
                                let ratio = crate::design::contrast(color, cx.theme().background);
                                v.child(
                                    div()
                                        .text_sm()
                                        .text_color(if ratio < 4.5 {
                                            cx.theme().danger
                                        } else {
                                            cx.theme().muted_foreground
                                        })
                                        .child(format!(
                                            "{} · {:.1} : 1 {}",
                                            crate::mobile::text(
                                                "На фоне окна",
                                                "On window background"
                                            ),
                                            ratio,
                                            if ratio < 4.5 {
                                                crate::mobile::text(
                                                    "Низкий контраст",
                                                    "Low contrast",
                                                )
                                            } else {
                                                ""
                                            }
                                        )),
                                )
                            })
                            .child(example),
                    );
                } else {
                    column = column.child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(label)
                                    .child(usage),
                            )
                            .child(picker)
                            .child(div().flex_1().min_w_0().child(example)),
                    );
                }
            }
            let apply_pickers = pickers.clone();
            let apply_panel = panel.clone();
            let cancel_panel = panel.clone();
            let save = Button::new("apply-custom-theme")
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(crate::i18n::tr(cx, "Сохранить как отдельную тему"))
                .on_click(move |_, _, cx| {
                    let colors = apply_pickers
                        .iter()
                        .filter_map(|(key, picker)| {
                            picker.read(cx).value().map(|color| {
                                ((*key).to_string(), crate::annotations::to_hex(color))
                            })
                        })
                        .collect();
                    let result = crate::theme::save_custom_theme(colors, cx);
                    let _ = apply_panel.update(cx, |this, cx| {
                        this.status = Some(match result {
                            Ok(()) => {
                                this.theme_before_preview = None;
                                crate::i18n::tr_static(
                                    "Текущая редакция сохранена отдельной темой «Моя тема».",
                                )
                                .to_string()
                            }
                            Err(error) => {
                                crate::i18n::message("Не удалось сохранить тему: {}", &error)
                            }
                        });
                        this.pages = None;
                        navigation::notify_settings_changed(cx);
                        cx.notify();
                    });
                });
            let cancel = Button::new("cancel-custom-theme-preview")
                .ghost()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(crate::i18n::tr(cx, "Отмена"))
                .on_click(move |_, window, cx| {
                    let _ = cancel_panel.update(cx, |this, cx| {
                        this.cancel_theme_preview(cx);
                        this.reload_custom_theme_pickers(window, cx);
                    });
                });
            let actions = if mobile {
                v_flex()
                    .w_full()
                    .pt_3()
                    .gap_2()
                    .child(save)
                    .child(cancel)
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .pt_3()
                    .gap_2()
                    .justify_end()
                    .child(cancel)
                    .child(save)
                    .into_any_element()
            };
            column.child(actions)
        })
    }

    /// Сохранить изменение до публикации события. Ошибки не проглатываются:
    /// если settings.json нельзя записать, новое значение не считается применённым.
    pub(crate) fn persist_settings(
        cx: &mut App,
        patch: impl FnOnce(&mut shell::settings::Settings),
    ) -> bool {
        match shell::settings::update(app_services(cx), patch) {
            Ok(()) => {
                set_save_status(
                    crate::i18n::tr_static("Последнее изменение успешно записано в settings.json.")
                        .to_string(),
                );
                true
            }
            Err(error) => {
                let message = crate::i18n::message(
                    "Не удалось сохранить settings.json: {}",
                    format_args!("{error:#}"),
                );
                log::error!("{message}");
                set_save_status(message);
                // Notify even on failure so the settings page can display the
                // error and controls can revert to the last persisted value.
                navigation::notify_settings_changed(cx);
                false
            }
        }
    }

    fn apply_dir(&mut self, kind: Directory, cx: &mut Context<Self>) {
        let input = match kind {
            Directory::Modules => &self.modules_dir_input,
            Directory::Notes => &self.notes_dir_input,
        }
        .read(cx)
        .value();
        let result = shell::settings::change_directory(app_services(cx), kind, &input);
        let changed = result.is_ok();
        self.status = Some(match result {
            Err(DirectoryError::Missing) => {
                crate::i18n::tr_static("Укажите папку с модулями MyBible.").to_owned()
            }
            Err(DirectoryError::NotFound(dir)) => crate::i18n::message(
                if kind == Directory::Notes {
                    "Папка заметок не найдена: {}"
                } else {
                    "Папка не найдена: {}"
                },
                dir.display(),
            ),
            Err(DirectoryError::Save(error)) => crate::i18n::message(
                "Не удалось сохранить настройки: {}",
                format_args!("{error:#}"),
            ),
            Ok(DirectoryChange::Modules(count)) => {
                crate::module_events::wake(cx);
                let services = crate::services::app_services_arc(cx);
                cx.background_spawn(async move { shell::search::warm_indexes(&services) })
                    .detach();
                crate::i18n::message("Каталог модулей применён. Найдено модулей: {}.", count)
            }
            Ok(DirectoryChange::Notes { enabled, disabled }) => {
                crate::sync::bind_notes(cx);
                crate::sync::local_edit(cx);
                if enabled {
                    crate::i18n::tr_static("Папка заметок применена.").to_string()
                } else if disabled {
                    crate::i18n::tr_static("Хранилище заметок отключено.").to_string()
                } else {
                    crate::i18n::tr_static(
                        "Не удалось открыть хранилище заметок. Подробности — в журнале.",
                    )
                    .to_string()
                }
            }
        });
        if changed {
            navigation::notify_settings_changed(cx);
        }
        cx.notify();
    }

    /// Поле пути: текстовый путь остаётся доступен для ручного ввода,
    /// кнопка «Обзор» открывает системный выбор папки.
    fn path_item(
        panel: &WeakEntity<Self>,
        input: &Entity<InputState>,
        kind: Directory,
        apply_id: &'static str,
    ) -> SettingItem {
        let is_notes = kind == Directory::Notes;
        let input = input.clone();
        let panel_for_apply = panel.clone();
        let panel_for_browse = panel.clone();
        let field = SettingField::render(move |_options, _window, _cx| {
            let mobile = crate::mobile::is_mobile_layout();
            let panel = panel_for_apply.clone();
            let picker_panel = panel_for_browse.clone();
            let input = input.clone();
            let full = input.read(_cx).value();
            let short = full
                .trim_end_matches(['/', char::from(92)])
                .rsplit(['/', char::from(92)])
                .next()
                .unwrap_or("")
                .to_string();
            let expanded = _window.use_keyed_state(
                SharedString::from(format!("path-expanded-{apply_id}")),
                _cx,
                |_, _| false,
            );
            let input = div().flex_1().min_w_0().child(Input::new(&input));
            let browse = Button::new(if is_notes {
                "browse-notes-dir"
            } else {
                "browse-modules-dir"
            })
            .xsmall()
            .ghost()
            .when(mobile, |button| button.w_full().h(px(44.)))
            .label(crate::i18n::tr(_cx, "Обзор…"))
            .when(!crate::mobile::is_mobile_layout(), |item| {
                item.tooltip(crate::i18n::tr(_cx, "Выбрать папку в проводнике"))
            })
            .on_click(move |_, window, cx| {
                let _ = picker_panel.update(cx, |this, cx| {
                    let prompt = if is_notes {
                        crate::i18n::tr_static("Выберите папку для хранилища заметок")
                    } else {
                        crate::i18n::tr_static("Выберите папку с модулями MyBible")
                    };
                    let receiver = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some(prompt.into()),
                    });
                    this.status = Some(crate::i18n::tr_static("Ожидаю выбор папки…").to_string());
                    cx.notify();
                    cx.spawn_in(window, async move |this, window| {
                        let result = receiver.await;
                        let _ = this.update_in(window, |this, window, cx| {
                            match result {
                                Ok(Ok(Some(paths))) => {
                                    if let Some(path) = paths.into_iter().next() {
                                        let value = path.to_string_lossy().to_string();
                                        let target = if is_notes {
                                            &this.notes_dir_input
                                        } else {
                                            &this.modules_dir_input
                                        };
                                        target.update(cx, |state, cx| {
                                            state.set_value(value, window, cx);
                                        });
                                        this.apply_dir(kind, cx);
                                    } else {
                                        this.status = Some(
                                            crate::i18n::tr_static("Папка не выбрана.").to_string(),
                                        );
                                    }
                                }
                                Ok(Ok(None)) => {
                                    this.status = Some(
                                        crate::i18n::tr_static("Выбор папки отменён.").to_string(),
                                    );
                                }
                                Ok(Err(error)) => {
                                    this.status = Some(crate::i18n::message(
                                        "Не удалось открыть проводник: {}",
                                        format_args!("{error:#}"),
                                    ));
                                }
                                Err(_) => {
                                    this.status = Some(
                                        crate::i18n::tr_static(
                                            "Диалог выбора папки закрылся без результата.",
                                        )
                                        .to_string(),
                                    );
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
            });
            let apply_button = Button::new(apply_id)
                .xsmall()
                .when(mobile, |button| button.w_full().h(px(44.)))
                .label(crate::i18n::tr(_cx, "Применить"))
                .on_click(move |_, _window, cx| {
                    let _ = panel.update(cx, |this, cx| this.apply_dir(kind, cx));
                });
            if mobile {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("path-{apply_id}")))
                            .w_full()
                            .h(px(48.))
                            .icon(gpui_kit::assets::IconName::ChevronDown)
                            .label(if short.is_empty() {
                                crate::mobile::text("Указать папку", "Set folder").to_string()
                            } else {
                                short
                            })
                            .on_click({
                                let state = expanded.clone();
                                move |_, _, cx| {
                                    state.update(cx, |v, cx| {
                                        *v = !*v;
                                        cx.notify();
                                    })
                                }
                            }),
                    )
                    .when(*expanded.read(_cx), |v| {
                        v.child(div().text_sm().child(full)).child(input)
                    })
                    .child(browse)
                    .child(apply_button)
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(input)
                    .child(browse)
                    .child(apply_button)
                    .into_any_element()
            }
        });
        let title = if is_notes {
            "Папка заметок"
        } else {
            "Папка модулей"
        };
        SettingItem::new(crate::i18n::tr_static(title), field).layout(Axis::Vertical)
    }

    fn font_options(fonts: &[String], selected: &str) -> Vec<(SharedString, SharedString)> {
        let mut options = vec![("".into(), crate::i18n::tr_static("По умолчанию").into())];
        if !selected.is_empty() && !fonts.iter().any(|font| font.eq_ignore_ascii_case(selected)) {
            options.push((
                selected.into(),
                crate::i18n::message("{} (не найден сейчас)", &selected).into(),
            ));
        }
        options.extend(fonts.iter().map(|font| {
            let font = SharedString::from(font.clone());
            (font.clone(), font)
        }));
        options
    }

    fn font_preview_item(target: FontPreviewTarget) -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let mobile = crate::mobile::is_mobile_layout();
            let (family, font_size, profile_title) = {
                let settings = app_services(cx).settings();
                match target {
                    FontPreviewTarget::Interface => (
                        settings.ui_font_family.clone(),
                        settings.ui_font_size,
                        crate::i18n::tr_static("Предпросмотр интерфейса"),
                    ),
                    FontPreviewTarget::Bible => (
                        settings.reading_font_family.clone(),
                        if settings.reading_font_size > 0.0 {
                            settings.reading_font_size
                        } else {
                            settings.ui_font_size
                        },
                        crate::i18n::tr_static("Предпросмотр текста Библии"),
                    ),
                    FontPreviewTarget::SidePanels => (
                        settings.side_panel_font_family.clone(),
                        settings.side_panel_font_size,
                        crate::i18n::tr_static("Предпросмотр боковых панелей"),
                    ),
                }
            };
            let preview_size = if font_size.is_finite() {
                font_size.clamp(10.0, 32.0)
            } else {
                16.0
            };
            let muted = cx.theme().muted_foreground;
            let font_label = if family.is_empty() {
                crate::i18n::tr_static("Системный шрифт (по умолчанию)").to_string()
            } else {
                family.clone()
            };
            let preview_header = if mobile {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(profile_title),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("{font_label} · {:.0} px", preview_size)),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(profile_title),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("{font_label} · {:.0} px", preview_size)),
                    )
                    .into_any_element()
            };
            let mut preview = v_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .when(mobile, |this| this.p_2())
                .when(!mobile, |this| this.p_3())
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(preview_header);

            // Preview layouts deliberately mirror the real destination of
            // each typography profile instead of showing three copies of the
            // same generic sample card.
            let samples: [(&str, &str, bool); 4] = match target {
                FontPreviewTarget::Interface => {
                    preview = preview.child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .gap_1()
                            .items_center()
                            .child(div().px_2().py_1().rounded_sm().bg(cx.theme().accent.opacity(0.14)).child(crate::i18n::tr_static("Библия")))
                            .child(div().px_2().py_1().child(crate::i18n::tr_static("Поиск")))
                            .child(div().px_2().py_1().child(crate::i18n::tr_static("Библиотека")))
                            .child(div().px_2().py_1().child(crate::i18n::tr_static("Настройки"))),
                    );
                    [
                        ("Ελληνικά", "Ἐν ἀρχῇ ἦν ὁ λόγος.", false),
                        ("English", "Search · Library · Settings", false),
                        ("Русский", "Поиск · Библиотека · Настройки", false),
                        ("עברית", "בְּרֵאשִׁית בָּרָא אֱלֹהִים", true),
                    ]
                }
                FontPreviewTarget::Bible => {
                    preview = preview.child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Бытие · Глава 1")))
                            .child(div().text_xs().text_color(muted).child(crate::i18n::tr_static("1:1 · Образец текста Писания"))),
                    );
                    [
                        (crate::i18n::tr_static("Греческий"), "Ἐν ἀρχῇ ἦν ὁ λόγος, καὶ ὁ λόγος ἦν πρὸς τὸν θεόν.", false),
                        ("English", "In the beginning was the Word, and the Word was with God.", false),
                        ("Русский", "В начале было Слово, и Слово было у Бога.", false),
                        ("עברית", "בְּרֵאשִׁית בָּרָא אֱלֹהִים אֵת הַשָּׁמַיִם וְאֵת הָאָרֶץ", true),
                    ]
                }
                FontPreviewTarget::SidePanels => {
                    let header = if mobile {
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .gap_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Словарь · Статья «Логос»")))
                            .child(div().text_xs().text_color(muted).child(crate::i18n::tr_static("Панель справа")))
                            .into_any_element()
                    } else {
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Словарь · Статья «Логос»")))
                            .child(div().text_xs().text_color(muted).child(crate::i18n::tr_static("Панель справа")))
                            .into_any_element()
                    };
                    preview = preview.child(header);
                    [
                        ("Ελληνικά", "Λόγος — значение и употребление", false),
                        ("English", "Dictionary article and commentary", false),
                        ("Русский", "Словарная статья и комментарий", false),
                        ("עברית", "בְּרֵאשִׁית בָּרָא אֱלֹהִים", true),
                    ]
                }
            };

let expanded=_window.use_keyed_state(("font-samples",target as usize),cx,|_,_|false);
for (language, sample, rtl) in samples {
if mobile && !*expanded.read(cx) && language!=crate::mobile::text("Русский","English"){continue;}
                let mut sample_text = div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(preview_size))
                    .child(sample.to_string());
                if !family.is_empty() {
                    sample_text = sample_text.font_family(family.clone());
                }
                if rtl {
                    sample_text = sample_text.text_right();
                }
                if mobile {
                    preview = preview.child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(language.to_string()),
                            )
                            .child(sample_text),
                    );
                } else {
                    preview = preview.child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_3()
                            .items_center()
                            .child(
                                div()
                                    .w(px(84.))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(language.to_string()),
                            )
                            .child(sample_text),
                    );
                }
            }
preview.when(mobile,|v|v.child(Button::new(("more-alphabets",target as usize)).h(px(48.)).ghost()
.label(if *expanded.read(cx){crate::mobile::text("Свернуть","Show less")}else{crate::mobile::text("Другие письменности","More scripts")})
.on_click(move|_,_,cx|expanded.update(cx,|v,cx|{*v=!*v;cx.notify();}))))
        })
        .description(crate::i18n::tr_static("Проверка шрифта на греческом, английском, русском и иврите в контексте выбранного профиля. Недостающие глифы могут отображаться системным fallback-шрифтом."))
    }

    fn font_size_options(include_auto: bool) -> Vec<(SharedString, SharedString)> {
        let mut values: Vec<(SharedString, SharedString)> = [
            ("10", "10"),
            ("11", "11"),
            ("12", "12"),
            ("13", "13"),
            ("14", "14"),
            ("15", "15"),
            ("16", "16"),
            ("17", "17"),
            ("18", "18"),
            ("20", "20"),
            ("22", "22"),
            ("24", "24"),
            ("26", "26"),
            ("28", "28"),
            ("30", "30"),
            ("32", "32"),
        ]
        .into_iter()
        // SettingField::dropdown принимает (сохраняемое значение, подпись).
        .map(|(label, value)| (value.into(), label.into()))
        .collect();
        if include_auto {
            values.insert(
                0,
                ("".into(), crate::i18n::tr_static("По умолчанию").into()),
            );
        }
        values
    }

    fn line_spacing_item(
        cx: &App,
        get: fn(&shell::settings::Settings) -> f32,
        set: fn(&mut shell::settings::Settings, f32),
    ) -> SettingItem {
        SettingItem::new(
            crate::i18n::tr(cx, "Межстрочное расстояние"),
            SettingField::dropdown(
                crate::ui_scale::LINE_SCALES
                    .into_iter()
                    .map(|n| (n.to_string().into(), format!("{n}%").into()))
                    .collect::<Vec<_>>(),
                move |cx| format!("{:.0}", 100. * get(&app_services(cx).settings())).into(),
                move |value, cx| {
                    let scale =
                        crate::ui_scale::line_scale(value.parse::<f32>().unwrap_or(100.) / 100.);
                    if Self::persist_settings(cx, move |s| set(s, scale)) {
                        navigation::notify_settings_changed(cx);
                    }
                },
            ),
        )
    }

    fn font_profile(
        title: SharedString,
        cx: &App,
        fonts: Vec<(SharedString, SharedString)>,
        family: fn(&shell::settings::Settings) -> &String,
        set_family: fn(&mut shell::settings::Settings, String),
        size: fn(&shell::settings::Settings) -> f32,
        set_size: fn(&mut shell::settings::Settings, f32),
    ) -> SettingGroup {
        SettingGroup::new().title(title).items([
            SettingItem::new(
                crate::i18n::tr(cx, "Семейство шрифта"),
                SettingField::scrollable_dropdown(
                    fonts,
                    move |cx| family(&app_services(cx).settings()).clone().into(),
                    move |value, cx| {
                        let value = value.to_string();
                        if Self::persist_settings(cx, move |settings| set_family(settings, value)) {
                            navigation::notify_settings_changed(cx);
                        }
                    },
                ),
            ),
            SettingItem::new(
                crate::i18n::tr(cx, "Размер шрифта"),
                SettingField::dropdown(
                    Self::font_size_options(true),
                    move |cx| {
                        let size = size(&app_services(cx).settings());
                        if size > 0. {
                            (size.round() as u32).to_string().into()
                        } else {
                            "".into()
                        }
                    },
                    move |value, cx| {
                        let value = value.parse::<f32>().unwrap_or(0.);
                        if Self::persist_settings(cx, move |settings| set_size(settings, value)) {
                            navigation::notify_settings_changed(cx);
                        }
                    },
                ),
            ),
        ])
    }

    fn pick_import(panel: WeakEntity<Self>, model: bool, cx: &mut App) {
        let prompt = if model {
            "Установить модель из файла"
        } else {
            "Добавить модуль вручную из файлов"
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::tr(cx, prompt)),
        });
        cx.spawn(async move |cx| {
            let status = |cx: &mut AsyncApp, text: String| {
                let _ = panel.update(cx, |this, cx| {
                    this.status = Some(text);
                    cx.notify();
                });
            };
            let source = match receiver.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => PickedFile(path),
                    None => return,
                },
                Ok(Ok(None)) => return,
                Ok(Err(e)) => return status(cx, crate::i18n::message("Не удалось открыть проводник: {}", e)),
                Err(_) => return status(cx, crate::i18n::tr_static("Диалог выбора папки закрылся без результата.").into()),
            };
            if model {
                cx.update(|cx| Self::start_ai(Some(source), cx));
                return;
            }
            status(cx, crate::i18n::tr_static("Добавление модуля…").into());
            let dir = cx.update(|cx| app_services(cx).settings().modules_dir.clone());
            let result = cx.background_executor().spawn(async move {
                let count = shell::module_import::import(&source.0, &dir)?;
                Ok::<_, anyhow::Error>((count, dir))
            }).await;
            let message = match result {
                Ok((count, dir)) => {
                    cx.update(|cx| crate::module_events::wake(cx));
                    crate::i18n::pair("Скопировано модулей: {}. Папка: {}. Исходный файл можно удалить из «Загрузок».", count, dir.display())
                }
                Err(error) => crate::i18n::message("Не удалось добавить модуль: {}", format_args!("{error:#}")),
            };
            status(cx, message);
        }).detach();
    }

    fn start_ai(source: Option<PickedFile>, cx: &mut App) {
        use shell::semantic::{self, Download};
        let dir = app_services(cx).settings().modules_dir.clone();
        if !semantic::start(dir.clone(), source.as_ref().map(|file| file.0.clone())) {
            return;
        }
        cx.refresh_windows();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let (state, _) = semantic::progress(&dir);
                cx.update(|cx| {
                    if matches!(state, Download::Done)
                        && app_services(cx).settings().modules_dir == dir
                        && Self::persist_settings(cx, |s| s.ai_search = true)
                    {
                        navigation::notify_settings_changed(cx);
                    }
                    cx.refresh_windows();
                });
                if !matches!(state, Download::Running) {
                    break;
                }
            }
            drop(source);
        })
        .detach();
    }

    fn ai_item(panel: WeakEntity<Self>) -> SettingItem {
        SettingItem::render(move |_, _, cx| {
            use shell::semantic::{self, Download};
            let dir = app_services(cx).settings().modules_dir.clone();
            let (state, bytes) = semantic::progress(&dir);
            let busy = matches!(state, Download::Running);
            let installed = semantic::installed(&dir);
            let activate = installed && !app_services(cx).settings().ai_search && bytes == 0;
            let text = match state {
                Download::Running => crate::i18n::tr(cx, "Загрузка модели AI…").to_string(),
                Download::Failed(e) => format!("{} · {e}", crate::i18n::tr(cx, "Ошибка загрузки")),
                _ if installed => crate::i18n::tr(
                    cx,
                    "Установлено. Переключатель AI находится в панели поиска.",
                )
                .to_string(),
                _ => crate::i18n::tr(cx, "331,5 МБ с GitHub. Поиск работает без интернета.")
                    .to_string(),
            };
            let label = if busy {
                "Скачивание…"
            } else if bytes > 0 {
                "Продолжить загрузку"
            } else if activate {
                "Включить AI-поиск"
            } else if installed {
                "Скачать заново"
            } else {
                "Включить AI-поиск, скачать модель и векторы"
            };
            let mobile = crate::mobile::is_mobile_layout();
            let action = |id: &'static str, label: &'static str| {
                Button::new(id)
                    .small()
                    .when(mobile, |b| b.w_full().h(px(44.)))
                    .label(crate::i18n::tr(cx, label))
            };
            let button =
                action("download-ai-search", label)
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        let dir = app_services(cx).settings().modules_dir.clone();
                        if activate && semantic::installed(&dir) {
                            if Self::persist_settings(cx, |s| s.ai_search = true) {
                                navigation::notify_settings_changed(cx);
                                cx.refresh_windows();
                            }
                            return;
                        }
                        Self::start_ai(None, cx);
                    });
            let picker = panel.clone();
            let copy = panel.clone();
            v_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(button)
                .when(bytes > 0, |row| {
                    row.child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(cx.theme().muted)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(bytes as f32 / semantic::SIZE as f32))
                                    .bg(cx.theme().primary),
                            ),
                    )
                    .child(div().text_sm().child(format!(
                        "{:.1} / {:.1} MB",
                        bytes as f64 / 1e6,
                        semantic::SIZE as f64 / 1e6
                    )))
                })
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            action("manual-ai", "Скачать вручную")
                                .outline()
                                .on_click(|_, _, cx| cx.open_url(semantic::URL)),
                        )
                        .child(
                            action("copy-ai-link", "Скопировать ссылку")
                                .outline()
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        semantic::URL.to_owned(),
                                    ));
                                    let _ = copy.update(cx, |this, cx| {
                                        this.status = Some(
                                            crate::i18n::tr_static("Ссылка скопирована").into(),
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            action("import-ai", "Установить модель из файла")
                                .outline()
                                .disabled(busy)
                                .on_click(move |_, _, cx| {
                                    Self::pick_import(picker.clone(), true, cx)
                                }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(dir.join("AI-search").display().to_string()),
                )
                .into_any_element()
        })
    }

    fn toggle(
        id: &'static str,
        label: SharedString,
        read: fn(&App) -> bool,
        set: fn(bool, &mut App),
    ) -> SettingItem {
        if !crate::mobile::is_mobile_layout() {
            return SettingItem::new(label, SettingField::checkbox(read, set));
        }
        let keyword = label.clone();
        SettingItem::render(move |_, _, cx| {
            let checked = read(cx);
            Button::new(id)
                .ghost()
                .min_h(px(48.))
                .w_full()
                .justify_between()
                .accessibility_label(label.clone())
                .child(div().flex_1().min_w_0().child(label.clone()))
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .items_center()
                        .size(px(24.))
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().muted_foreground)
                        .when(checked, |b| {
                            b.bg(cx.theme().primary)
                                .text_color(cx.theme().primary_foreground)
                                .child("✓")
                        }),
                )
                .on_click(move |_, _, cx| set(!checked, cx))
        })
        .keywords([keyword])
    }
    fn mobile_help(panel: WeakEntity<Self>, cx: &App) -> SettingPage {
        use crate::mobile::text;
        SettingPage::new(crate::i18n::tr(cx,"Обучение")).resettable(false).groups([
SettingGroup::new().title(text("Первое чтение","First steps")).item(SettingItem::render(move |_,_,_|{
let weak=panel.clone();
v_flex().gap_3()
.child(text("1. В общих настройках добавьте перевод MyBible из ZIP или SQLite3.","1. In General, import a MyBible ZIP or SQLite3 file."))
.child(Button::new("help-general").h(px(48.)).label(text("Открыть общие настройки","Open General")).on_click(move|_,_,cx|{let _=weak.update(cx,|p,cx|{p.mobile_page=0;cx.notify();});}))
.child(text("2. В чтении нажмите на адрес. Выберите книгу, главу и стих или введите адрес.","2. Tap the reference. Choose a book, chapter and verse or enter a reference."))
.child(Button::new("help-book").primary().h(px(48.)).label(text("Выбрать книгу","Choose book")).on_click(|_,_,cx|navigation::request_mobile_book_picker(cx)))
})),
SettingGroup::new().title(text("Изучение текста","Study tools")).item(SettingItem::render(|_,_,_|v_flex().gap_3()
.child(text("Коснитесь слова и откройте нижнюю панель. В меню «Слово» доступны переводы, ссылки, комментарии и заметки.","Tap a word, open the bottom panel and choose translations, references, commentary or notes."))
.child(text("Удерживайте стих для выделения. Коснитесь последнего стиха диапазона и откройте меню действий.","Hold a verse, tap the end of the range and open the action menu."))
.child(text("В меню разделов доступны поиск, план, словари, вопросы и цепочки. «Назад» закрывает один уровень.","Open Sections for search, reading plans, dictionaries, questions and chains. Back closes one level."))))
])
    }
    fn build_pages(&mut self, cx: &mut Context<Self>) -> Vec<SettingPage> {
        let translations: Vec<(SharedString, SharedString)> = std::iter::once((
            SharedString::from(""),
            SharedString::from(crate::i18n::tr_static("Авто — первый доступный перевод")),
        ))
        .chain(std::iter::once((
            "current_module".into(),
            crate::i18n::tr_static("Текущий перевод").into(),
        )))
        .chain(app_services(cx).translations().map(|module| {
            let label = module
                .description
                .clone()
                .unwrap_or_else(|| module.id.to_string());
            (
                SharedString::from(module.id.to_string()),
                SharedString::from(label),
            )
        }))
        .collect();

        let panel = cx.entity().downgrade();
        let current = shell::settings::current(app_services(cx));
        let fonts = self.system_fonts.get_or_insert_with(|| {
            let mut fonts = cx.text_system().all_font_names();
            fonts.sort_by_cached_key(|font| font.to_lowercase());
            fonts.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
            fonts
        });
        let count = fonts.len();
        let ui_fonts = Self::font_options(fonts, &current.ui_font_family);
        let bible_fonts = Self::font_options(fonts, &current.reading_font_family);
        let usage_chart_fonts = Self::font_options(fonts, &current.usage_chart_font_family);
        let notes_fonts = Self::font_options(fonts, &current.notes_font_family);
        let panel_fonts = Self::font_options(fonts, &current.side_panel_font_family);

        let left_fonts = Self::font_options(fonts, &current.left_panel_font_family);
        let dictionary_fonts = Self::font_options(fonts, &current.dictionary_font_family);
        let mobile = crate::mobile::is_mobile_layout();
        let language_group = SettingGroup::new()
            .title(crate::i18n::tr(cx, "Язык"))
            .items([SettingItem::new(
                crate::i18n::tr(cx, "Язык интерфейса"),
                SettingField::dropdown(
                    vec![
                        ("russian".into(), "Русский".into()),
                        ("english".into(), "English".into()),
                    ],
                    |cx: &App| match app_services(cx).settings().interface_language {
                        shell::settings::InterfaceLanguage::Russian => "russian".into(),
                        shell::settings::InterfaceLanguage::English => "english".into(),
                    },
                    |value, cx| {
                        let language = if value.as_ref() == "english" {
                            shell::settings::InterfaceLanguage::English
                        } else {
                            shell::settings::InterfaceLanguage::Russian
                        };
                        if Self::persist_settings(cx, move |settings| {
                            settings.interface_language = language;
                        }) {
                            crate::i18n::sync(cx);
                            navigation::notify_settings_changed(cx);
                            cx.refresh_windows();
                        }
                    },
                ),
            )
            .description(crate::i18n::tr(
                cx,
                "Изменение языка применяется сразу во всех окнах приложения.",
            ))]);
        let import_group = SettingGroup::new()
            .title(crate::i18n::tr(cx, "Загрузка модулей"))
            .items([
                SettingItem::render(|_options, _window, cx| {
                    let mobile = crate::mobile::is_mobile_layout();
                    let description = div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::i18n::tr(
                            cx,
                            "Скачайте модули MyBible и выберите файл ZIP или SQLite3.",
                        ));
                    let button = Button::new("download-modules-link")
                        .small()
                        .when(mobile, |button| button.w_full().h(px(44.)))
                        .label(crate::i18n::tr(cx, "Где скачать модули"))
                        .on_click(|_, _, cx| cx.open_url("https://www.ph4.ru/b4_1.php"));
                    action_row(mobile, description, button)
                }),
                SettingItem::render({
                    let picker = panel.clone();
                    move |_, _, cx| {
                        let picker = picker.clone();
                        Button::new("import-module")
                            .small()
                            .when(crate::mobile::is_mobile_layout(), |b| b.w_full().h(px(44.)))
                            .label(if crate::mobile::is_mobile_layout() {
                                crate::mobile::text(
                                    "Добавить модуль из файла",
                                    "Add module from file",
                                )
                            } else {
                                crate::i18n::tr_static("Добавить модуль вручную из файлов")
                            })
                            .on_click(move |_, _, cx| Self::pick_import(picker.clone(), false, cx))
                            .into_any_element()
                    }
                }),
            ]);
        let [first, second] = if mobile {
            [import_group, language_group]
        } else {
            [language_group, import_group]
        };
        vec![
                SettingPage::new(crate::i18n::tr(cx, "Общие")).groups([
first,second,
                    SettingGroup::new()
                        .title(crate::i18n::tr(cx, "Пути хранения"))
                        .items([
                            Self::path_item(
                                &panel,
                                &self.modules_dir_input,
                                Directory::Modules, "apply-modules-dir",
                            )
                            .description(
                                crate::i18n::tr(cx, "Папка с базами модулей MyBible (*.sqlite3). Выберите её через проводник или вставьте путь вручную."),
                            ),
                            Self::path_item(
                                &panel,
                                &self.notes_dir_input,
                                Directory::Notes, "apply-notes-dir",
                            )
                            .description(
                                crate::i18n::tr(cx, "Папка Markdown-хранилища (например, Obsidian). Пустое значение отключает заметки."),
                            ),
                        ]),
                    SettingGroup::new()
                        .title(crate::i18n::tr(cx, "AI-поиск"))
                        .items([Self::ai_item(panel.clone())]),
                    SettingGroup::new()
                        .title(crate::i18n::tr(cx, "Поисковый индекс"))
                        .items([SettingItem::render(|_options, _window, cx| {
                            let mobile = crate::mobile::is_mobile_layout();
                            let total = REINDEX_TOTAL.load(Ordering::Acquire);
                            let pending = app_services(cx).indexing().pending_count().min(total);
                            let complete = total.saturating_sub(pending);
                            let fraction = if total == 0 { 0. } else { complete as f32 / total as f32 };
                            let description = div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(crate::i18n::tr(
                                    cx,
                                    "Полностью пересоздаёт индексы переводов, словарей и комментариев.",
                                ));
                            let button = Button::new("force-reindex-modules")
                                .small()
                                .when(mobile, |button| button.w_full().h(px(44.)))
                                .label(crate::i18n::tr(cx, "Реиндексировать модули"))
                                .on_click(|_, _, cx| {
                                    let total = shell::search::force_reindex_all(app_services(cx));
                                    REINDEX_TOTAL.store(total, Ordering::Release);
                                    cx.refresh_windows();
                                });
let actions=action_row(mobile,description,button);
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap_2()
                                .child(actions)
                                .children((total > 0).then(|| {
                                    v_flex()
                                        .w_full()
                                        .gap_1()
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .justify_between()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(if pending == 0 { crate::i18n::tr(cx, "Индексация завершена").to_string() } else { crate::i18n::tr(cx, "Индексация модулей").to_string() })
                                                .child(format!("{complete}/{total}")),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(6.))
                                                .rounded_full()
                                                .overflow_hidden()
                                                .bg(cx.theme().muted)
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(relative(fraction))
                                                        .bg(cx.theme().primary),
                                                ),
                                        )
                                }))
                        })]),
                    SettingGroup::new()
                        .title(crate::i18n::tr(cx, "Подсказки"))
                        .items([Self::toggle("show_feature_hints",crate::i18n::tr(cx,"Показывать подсказки функций"),|cx|app_services(cx).settings().show_feature_hints,|value,cx|{if Self::persist_settings(cx,move |s| s.show_feature_hints=value){navigation::notify_settings_changed(cx);}})
                        .description(crate::i18n::tr(cx, "Скрывает знаки вопроса и развёрнутые подсказки интерфейса."))]),
                    SettingGroup::new().title(crate::i18n::tr(cx, "Файл настроек")).items([
                        SettingItem::render(|_options, _window, _cx| {
                            let status = last_save_status()
                                .unwrap_or_else(|| crate::i18n::tr_static("Ожидает первого изменения настроек.").to_string());
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .child(status),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(_cx.theme().muted_foreground)
                                        .child(shell::settings::file_path().display().to_string()),
                                )
                        }),
                    ]),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Внешний вид")).groups([
                    SettingGroup::new().title(crate::i18n::tr(cx, "Оформление окна")).items([
                        Self::theme_selection_item(&panel)
.description(if mobile {crate::mobile::text("Выберите тему для чтения и меню.","Choose a theme for reading and menus.").to_owned()}else if crate::i18n::is_english(cx) {
                            format!(
                                "Changes backgrounds, surfaces, contrast, and accent colors. Zed JSON themes are loaded from {} and the user Zed theme folder; restart the app after adding files.",
                                shell::themes::storage_dir().display()
                            )
                        } else {
                            format!(
                                "Меняет фон, поверхности, контраст и акцентные цвета. Zed JSON темы автоматически подхватываются из папки {} и из пользовательской папки Zed; для новых файлов перезапустите приложение.",
                                shell::themes::storage_dir().display()
                            )
                        }),

                        SettingItem::new(
                            crate::i18n::tr(cx, "Масштаб интерфейса"),
                            SettingField::dropdown(
                                vec![
                                    ("0.8".into(), "80 %".into()),
                                    ("0.9".into(), "90 %".into()),
                                    ("1.0".into(), "100 %".into()),
                                    ("1.1".into(), "110 %".into()),
                                    ("1.2".into(), "120 %".into()),
                                    ("1.3".into(), "130 %".into()),
                                    ("1.4".into(), "140 %".into()),
                                    ("1.5".into(), "150 %".into()),
                                    ("1.6".into(), "160 %".into()),
                                ],
                                |cx: &App| format!("{:.1}", app_services(cx).settings().interface_scale).into(),
                                |value, cx| {
                                    let scale = shell::settings::number(value.as_ref(),1.0,0.8,1.6);
                                    if Self::persist_settings(cx, move |s| {
                                        s.interface_scale = scale;
                                    }) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Увеличивает или уменьшает элементы и отступы во всех окнах.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер вкладок"),
                            SettingField::dropdown(
                                vec![
                                    ("compact".into(), crate::i18n::tr_static("Компактный").into()),
                                    ("normal".into(), crate::i18n::tr_static("Обычный").into()),
                                    ("large".into(), crate::i18n::tr_static("Крупный").into()),
                                ],
                                |cx: &App| {
                                    use shell::settings::TabSize;
                                    match app_services(cx).settings().tab_size {
                                        TabSize::Compact => "compact",
                                        TabSize::Normal => "normal",
                                        TabSize::Large => "large",
                                    }.into()
                                },
                                |value, cx| {
                                    use shell::settings::TabSize;
                                    let size = match value.as_ref() {
                                        "compact" => TabSize::Compact,
                                        "large" => TabSize::Large,
                                        _ => TabSize::Normal,
                                    };
                                    if Self::persist_settings(cx, move |settings| settings.tab_size = size) {
                                        cx.refresh_windows();
                                    }
                                },
                            ),
                        ),
                        SettingItem::new(crate::i18n::tr(cx, "Размер иконок"), SettingField::dropdown(
                            [12, 14, 16, 18, 20, 22, 24].into_iter()
                                .map(|size| (size.to_string().into(), format!("{size} px").into())).collect(),
                            |cx| (app_services(cx).settings().icon_size.round() as u32).to_string().into(),
                            |value, cx| {
                                let size = value.parse::<f32>().unwrap_or(18.);
                                if Self::persist_settings(cx, move |settings| settings.icon_size = size) {
                                    navigation::notify_settings_changed(cx);
                                }
                            },
                        )),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Ширина текста Библии"),
                            SettingField::dropdown(
                                vec![
                                    ("0".into(), crate::i18n::tr_static("Автоматически").into()),
                                    ("720".into(), crate::i18n::tr_static("720 px — компактно").into()),
                                    ("880".into(), crate::i18n::tr_static("880 px — стандарт").into()),
                                    ("1040".into(), crate::i18n::tr_static("1040 px — широко").into()),
                                    ("1200".into(), crate::i18n::tr_static("1200 px — очень широко").into()),
                                ],
                                |cx: &App| format!("{}", app_services(cx).settings().reading_column_width as u32).into(),
                                |value, cx| {
                                    let width = shell::settings::number(value.as_ref(),0.0,0.0,1600.0);
                                    if Self::persist_settings(cx, move |s| {
                                        s.reading_column_width = width;
                                    }) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Ограничивает ширину текстовой колонки. Полезно для чтения на широких мониторах.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Интервал между стихами"),
                            SettingField::dropdown(
                                vec![
                                    ("0.70".into(), crate::i18n::tr_static("Плотно").into()),
                                    ("0.85".into(), crate::i18n::tr_static("Компактно").into()),
                                    ("1.00".into(), crate::i18n::tr_static("Обычно").into()),
                                    ("1.25".into(), crate::i18n::tr_static("Свободно").into()),
                                    ("1.50".into(), crate::i18n::tr_static("Очень свободно").into()),
                                ],
                                |cx: &App| format!("{:.2}", app_services(cx).settings().reading_line_spacing).into(),
                                |value, cx| {
                                    let spacing = shell::settings::number(value.as_ref(),1.0,0.6,1.8);
                                    if Self::persist_settings(cx, move |s| {
                                        s.reading_line_spacing = spacing;
                                    }) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Меняет отступ между стихами. Расстояние между строками настраивается в разделе «Шрифты».")),
                        Self::generated_theme_item(
                            &panel,
                            &self.theme_name_input,
                            &self.theme_background_picker,
                        )
                            .description(crate::i18n::tr(cx, "Изменение базового цвета сразу показывает аналоговую тему. «Создать тему» сохраняет варианты и выбирает аналоговый; «Отмена» возвращает прежнюю тему.")),
                    ]),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Редактор своей темы")).groups([
                    SettingGroup::new()
                        .title(crate::i18n::tr(cx, "Все цвета темы"))
                        .items([
                            Self::custom_theme_item(&panel, &self.custom_theme_pickers)
                                .description(crate::i18n::tr(cx, "Редактор загружает текущую тему. Каждое движение ползунка сразу применяется ко всему приложению без сохранения. Кнопка внизу сохраняет результат отдельно как тему «Моя тема», а «Отмена» возвращает исходную тему.")),
                        ]),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Шрифты")).groups([
                    SettingGroup::new().title(crate::i18n::tr(cx, "Системные шрифты")).items([
                        SettingItem::render({
                            let panel = panel.clone();
                            move |_options, _window, cx| {
                                let mobile = crate::mobile::is_mobile_layout();
                                let panel = panel.clone();
                                let summary = div()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if crate::i18n::is_english(cx) {
                                                format!("Available font families: {count}")
                                            } else {
                                                format!("Доступно семейств шрифтов: {count}")
                                            });
                                let button = Button::new("refresh-system-fonts")
                                    .xsmall()
                                    .ghost()
                                    .when(mobile, |button| button.w_full().h(px(44.)))
                                    .label(crate::i18n::tr(cx, "Обновить список"))
                                    .on_click(move |_, _, cx| {
                                        let _ = panel.update(cx, |this, cx| {
                                            this.system_fonts = None;
                                            this.pages = None;
                                            cx.notify();
                                        });
                                    });
                                if mobile {
                                    v_flex()
                                        .w_full()
                                        .min_w_0()
                                        .gap_2()
                                        .child(summary)
                                        .child(button)
                                        .into_any_element()
                                } else {
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(summary)
                                        .child(button)
                                        .into_any_element()
                                }
                            }
                        }),
                    ]),
                    SettingGroup::new().title(crate::i18n::tr(cx, "Интерфейс приложения")).items([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Семейство шрифта"),
                            SettingField::scrollable_dropdown(
                                ui_fonts,
                                |cx: &App| app_services(cx).settings().ui_font_family.clone().into(),
                                |value, cx| {
                                    let family = value.to_string();
                                    if Self::persist_settings(cx, move |s| {
                                        s.ui_font_family = family;
                                    }) {
                                        crate::theme::refresh_typography(cx);
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Основное семейство для меню, кнопок, заголовков и всех рабочих окон. Список берётся из шрифтов, доступных GPUI в системе.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер шрифта интерфейса"),
                            SettingField::dropdown(
                                Self::font_size_options(false),
                                |cx: &App| format!("{}", app_services(cx).settings().ui_font_size.round() as u32).into(),
                                |value, cx| {
                                    let size = shell::settings::number(value.as_ref(),16.0,10.0,32.0);
                                    if Self::persist_settings(cx, move |s| s.ui_font_size = size) {
                                        crate::theme::refresh_typography(cx);
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Базовый кегль интерфейса. Масштаб окна применяется дополнительно.")),
                        Self::font_preview_item(FontPreviewTarget::Interface),
                    ]),
                    SettingGroup::new().title(crate::i18n::tr(cx, "Текст Библии")).items([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Семейство шрифта"),
                            SettingField::scrollable_dropdown(
                                bible_fonts,
                                |cx: &App| app_services(cx).settings().reading_font_family.clone().into(),
                                |value, cx| {
                                    let family = value.to_string();
                                    if Self::persist_settings(cx, move |s| s.reading_font_family = family) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Независимый шрифт текста Писания. Значение «По умолчанию» наследует шрифт интерфейса.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер текста Библии"),
                            SettingField::dropdown(
                                Self::font_size_options(true),
                                |cx: &App| {
                                    let size = app_services(cx).settings().reading_font_size;
                                    if size > 0.0 { format!("{}", size.round() as u32).into() } else { "".into() }
                                },
                                |value, cx| {
                                    let size = shell::settings::number(value.as_ref(),0.0,0.0,40.0);
                                    if Self::persist_settings(cx, move |s| s.reading_font_size = size) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Размер основного текста иврита, греческого и переводов Библии.")),
                        Self::font_preview_item(FontPreviewTarget::Bible),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Масштаб текста иврита"),
                            SettingField::dropdown(
                                vec![
                                    ("1.00".into(), "100 %".into()),
                                    ("1.05".into(), "105 %".into()),
                                    ("1.10".into(), "110 %".into()),
                                    ("1.15".into(), "115 %".into()),
                                    ("1.20".into(), "120 %".into()),
                                    ("1.25".into(), "125 %".into()),
                                    ("1.30".into(), "130 %".into()),
                                    ("1.40".into(), "140 %".into()),
                                    ("1.50".into(), "150 %".into()),
                                ],
                                |cx: &App| format!("{:.2}", app_services(cx).settings().hebrew_font_scale.clamp(1.0, 2.0)).into(),
                                |value, cx| {
                                    let scale = shell::settings::number(value.as_ref(),1.15,1.0,2.0);
                                    if Self::persist_settings(cx, move |s| s.hebrew_font_scale = scale) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Положительный коэффициент для увеличения текста в еврейских модулях.")),
                        Self::line_spacing_item(cx,|s|s.reading_line_scale,|s,v|s.reading_line_scale=v),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер номера стиха"),
                            SettingField::dropdown(
                                Self::font_size_options(true),
                                |cx: &App| {
                                    let size = app_services(cx).settings().verse_number_font_size;
                                    if size > 0.0 { format!("{}", size.round() as u32).into() } else { "".into() }
                                },
                                |value, cx| {
                                    let size = shell::settings::number(value.as_ref(),0.0,0.0,40.0);
                                    if Self::persist_settings(cx, move |s| s.verse_number_font_size = size) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        ),
                    ]),
                    SettingGroup::new().title(crate::i18n::tr(cx, "График употребляемости")).items([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Семейство шрифта"),
                            SettingField::scrollable_dropdown(
                                usage_chart_fonts,
                                |cx: &App| app_services(cx).settings().usage_chart_font_family.clone().into(),
                                |value, cx| {
                                    let family = value.to_string();
                                    if Self::persist_settings(cx, move |s| s.usage_chart_font_family = family) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Независимый шрифт окна графика употребляемости. Значение «По умолчанию» наследует шрифт интерфейса.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер шрифта"),
                            SettingField::dropdown(
                                Self::font_size_options(true),
                                |cx: &App| {
                                    let size = app_services(cx).settings().usage_chart_font_size;
                                    if size > 0.0 { format!("{}", size.round() as u32).into() } else { "".into() }
                                },
                                |value, cx| {
                                    let size = shell::settings::number(value.as_ref(),0.0,0.0,40.0);
                                    if Self::persist_settings(cx, move |s| s.usage_chart_font_size = size) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Размер текста окна графика. Значение «По умолчанию» использует размер интерфейса.")),
                    ]),
                    Self::font_profile(crate::i18n::tr(cx, "Левое меню"), cx, left_fonts,
                        |s| &s.left_panel_font_family, |s, family| s.left_panel_font_family = family,
                        |s| s.left_panel_font_size, |s, size| s.left_panel_font_size = size),
                    Self::font_profile(crate::i18n::tr(cx, "Словари"), cx, dictionary_fonts,
                        |s| &s.dictionary_font_family, |s, family| s.dictionary_font_family = family,
                        |s| s.dictionary_font_size, |s, size| s.dictionary_font_size = size)
                        .item(Self::line_spacing_item(cx,|s|s.dictionary_line_scale,|s,v|s.dictionary_line_scale=v)),
                    Self::font_profile(crate::i18n::tr(cx, "Заметки"), cx, notes_fonts,
                        |s| &s.notes_font_family, |s, family| s.notes_font_family = family,
                        |s| s.notes_font_size, |s, size| s.notes_font_size = size)
                        .item(Self::line_spacing_item(cx,|s|s.notes_line_scale,|s,v|s.notes_line_scale=v)),
                    SettingGroup::new().title(crate::i18n::tr(cx, "Правая панель")).items([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Семейство шрифта"),
                            SettingField::scrollable_dropdown(
                                panel_fonts,
                                |cx: &App| app_services(cx).settings().side_panel_font_family.clone().into(),
                                |value, cx| {
                                    let family = value.to_string();
                                    if Self::persist_settings(cx, move |s| s.side_panel_font_family = family) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Шрифт правой панели и областей с общим профилем.")),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Размер текста правой панели"),
                            SettingField::dropdown(
                                Self::font_size_options(false),
                                |cx: &App| format!("{}", app_services(cx).settings().side_panel_font_size.round() as u32).into(),
                                |value, cx| {
                                    let size = shell::settings::number(value.as_ref(),14.0,10.0,32.0);
                                    if Self::persist_settings(cx, move |s| s.side_panel_font_size = size) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Базовый кегль боковых панелей. Относительные подписи сохраняют визуальную иерархию.")),
                        Self::font_preview_item(FontPreviewTarget::SidePanels),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Дополнительный масштаб панелей"),
                            SettingField::dropdown(
                                vec![
                                    ("0.8".into(), "80 %".into()), ("0.9".into(), "90 %".into()),
                                    ("1.0".into(), "100 %".into()), ("1.1".into(), "110 %".into()),
                                    ("1.2".into(), "120 %".into()), ("1.3".into(), "130 %".into()),
                                    ("1.4".into(), "140 %".into()), ("1.5".into(), "150 %".into()),
                                    ("1.6".into(), "160 %".into()),
                                ],
                                |cx: &App| format!("{:.1}", app_services(cx).settings().side_panel_font_scale).into(),
                                |value, cx| {
                                    let scale = shell::settings::number(value.as_ref(),1.0,0.8,1.6);
                                    if Self::persist_settings(cx, move |s| s.side_panel_font_scale = scale) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Тонкая подстройка поверх базового размера шрифта.")),
                    ]),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Чтение")).groups([
                    SettingGroup::new().title(crate::i18n::tr(cx, "Содержание текста")).items([
                        Self::toggle("sync_tab_selection",crate::i18n::tr(cx,"Синхронизировать выделение во вкладках"),|cx|app_services(cx).settings().sync_tab_selection,|value,cx|{if Self::persist_settings(cx,move |s| s.sync_tab_selection=value){navigation::notify_settings_changed(cx);}}),
                        Self::toggle("show_reading_cursor",crate::i18n::tr(cx,"Отображать курсор"),|cx|app_services(cx).settings().show_reading_cursor,|value,cx|{if Self::persist_settings(cx,move |s| s.show_reading_cursor=value){navigation::notify_settings_changed(cx);}})
                        .description(crate::i18n::tr(cx, "Показывать курсор на выбранном слове.")),
].into_iter().chain((!mobile || current.show_reading_cursor).then(|| [                        SettingItem::new(
                            crate::i18n::tr(cx, "Форма курсора"),
                            SettingField::dropdown(
                                vec![("block".into(), crate::i18n::tr(cx,"Блок")),
                                     ("narrow".into(), crate::i18n::tr(cx,"Узкий блок")),
                                     ("bar".into(), crate::i18n::tr(cx,"Палочка"))],
                                |cx: &App| {
                                    use shell::settings::ReadingCursorShape::*;
                                    match app_services(cx).settings().reading_cursor_shape {
                                        Block => "block", Narrow => "narrow", Bar => "bar",
                                    }.into()
                                },
                                |value, cx| {
                                    use shell::settings::ReadingCursorShape::*;
                                    let shape = match value.as_ref() {
                                        "narrow" => Narrow, "bar" => Bar, _ => Block,
                                    };
                                    if Self::persist_settings(cx, move |s| s.reading_cursor_shape = shape) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        ),
                        Self::toggle("reading_cursor_blink",crate::i18n::tr(cx,"Мигание курсора"),|cx|app_services(cx).settings().reading_cursor_blink,|value,cx|{if Self::persist_settings(cx,move |s| s.reading_cursor_blink=value){navigation::notify_settings_changed(cx);}}),]).into_iter().flatten()).chain([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Подсветка морфологии"),
                            SettingField::dropdown(
                                vec![("off".into(), crate::i18n::tr_static("Выкл").into()), ("parts_of_speech".into(), crate::i18n::tr_static("По частям речи").into())],
                                |cx: &App| {
                                    use shell::settings::MorphologyColorScheme::*;
                                    match app_services(cx).settings().morphology_color_scheme {
                                        Off => "off".into(),
                                        PartsOfSpeech => "parts_of_speech".into(),
                                    }
                                },
                                |value, cx| {
                                    use shell::settings::MorphologyColorScheme::*;
                                    let mode = if value.as_ref() == "parts_of_speech" { PartsOfSpeech } else { Off };
                                    if Self::persist_settings(cx, move |s| s.morphology_color_scheme = mode) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
 .description(if mobile{crate::mobile::text("Подсветка грамматических признаков слов.","Color grammatical features.").into()}else{crate::i18n::tr(cx,"Цвета можно переопределить в разделе morphology_colors файла settings.json.")}),
]).chain((!mobile || !matches!(current.morphology_color_scheme,shell::settings::MorphologyColorScheme::Off)).then(||
                        SettingItem::new(
                            crate::i18n::tr(cx, "Контрастность морфологии"),
                            SettingField::dropdown(
                                vec![
                                    ("0.60".into(), "60 %".into()),
                                    ("0.80".into(), "80 %".into()),
                                    ("1.00".into(), "100 %".into()),
                                    ("1.20".into(), "120 %".into()),
                                    ("1.40".into(), "140 %".into()),
                                ],
                                |cx: &App| format!("{:.2}", app_services(cx).settings().morphology_color_contrast.clamp(0.6, 1.4)).into(),
                                |value, cx| {
                                    let contrast = shell::settings::number(value.as_ref(),1.0,0.6,1.4);
                                    if Self::persist_settings(cx, move |s| s.morphology_color_contrast = contrast) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Регулирует яркость и насыщенность цветов раскраски морфологии.")))).chain([
                        Self::toggle("show_critical_text",crate::i18n::tr(cx,"Критический аппарат"),|cx|app_services(cx).settings().show_critical_text,|value,cx|{if Self::persist_settings(cx,move |s| s.show_critical_text=value){navigation::notify_settings_changed(cx);}})
                        .description(crate::i18n::tr(cx, "Показывать текстологические пометки ({…}, 「…」, <n>…) в переводе.")),
                        Self::toggle("show_verse_numbers",crate::i18n::tr(cx,"Номера стихов"),|cx|app_services(cx).settings().show_verse_numbers,|value,cx|{if Self::persist_settings(cx,move |s| s.show_verse_numbers=value){navigation::notify_settings_changed(cx);}})
                        .description(crate::i18n::tr(cx, "Показывать номера стихов в отдельной колонке.")),
])),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Горячие клавиши")).groups([
                    SettingGroup::new()
.title(if mobile {crate::mobile::text("Внешняя клавиатура","External keyboard").to_owned()}else{crate::i18n::tr(cx,"Прокрутка активной вкладки").to_string()})
                        .items([
                            Self::hotkey_assignment_item(&panel, HotkeyTarget::ScrollUp, "Скролл вверх"),
                            SettingItem::new(
                                crate::i18n::tr(cx, "Скролл вверх по"),
                                SettingField::dropdown(
                                    vec![("verse".into(), crate::i18n::tr_static("Стиху").into()), ("page".into(), crate::i18n::tr_static("Странице").into())],
                                    |cx: &App| match app_services(cx).settings().scroll_up_mode {
                                        shell::settings::HotkeyScrollMode::Verse => "verse".into(),
                                        shell::settings::HotkeyScrollMode::Page => "page".into(),
                                    },
                                    |value, cx| {
                                        let mode = if value.as_ref() == "page" { shell::settings::HotkeyScrollMode::Page } else { shell::settings::HotkeyScrollMode::Verse };
                                        Self::persist_settings(cx, move |s| s.scroll_up_mode = mode);
                                    },
                                ),
                            ),
                            Self::hotkey_assignment_item(&panel, HotkeyTarget::ScrollDown, "Скролл вниз"),
                            SettingItem::new(
                                crate::i18n::tr(cx, "Скролл вниз по"),
                                SettingField::dropdown(
                                    vec![("verse".into(), crate::i18n::tr_static("Стиху").into()), ("page".into(), crate::i18n::tr_static("Странице").into())],
                                    |cx: &App| match app_services(cx).settings().scroll_down_mode {
                                        shell::settings::HotkeyScrollMode::Verse => "verse".into(),
                                        shell::settings::HotkeyScrollMode::Page => "page".into(),
                                    },
                                    |value, cx| {
                                        let mode = if value.as_ref() == "page" { shell::settings::HotkeyScrollMode::Page } else { shell::settings::HotkeyScrollMode::Verse };
                                        Self::persist_settings(cx, move |s| s.scroll_down_mode = mode);
                                    },
                                ),
                            ),
                        ]),
                ]),
                SettingPage::new(crate::i18n::tr(cx, "Копирование")).groups([
                    SettingGroup::new().title(crate::i18n::tr(cx, "Ссылки на источник")).items([
                        Self::toggle("copy_bible_include_reference",crate::i18n::tr(cx,"Библия: вставлять ссылку"),|cx|app_services(cx).settings().copy_bible_include_reference,|value,cx|{if Self::persist_settings(cx,move |s| s.copy_bible_include_reference=value){navigation::notify_settings_changed(cx);}}),
                        Self::toggle("copy_bible_quote_text",crate::i18n::tr(cx,"Библия: брать текст в кавычки"),|cx|app_services(cx).settings().copy_bible_quote_text,|value,cx|{if Self::persist_settings(cx,move |s| s.copy_bible_quote_text=value){navigation::notify_settings_changed(cx);}}),
                        Self::toggle("copy_dictionary_include_reference",crate::i18n::tr(cx,"Словари: вставлять ссылку на модуль"),|cx|app_services(cx).settings().copy_dictionary_include_reference,|value,cx|{if Self::persist_settings(cx,move |s| s.copy_dictionary_include_reference=value){navigation::notify_settings_changed(cx);}}),
                        Self::toggle("copy_commentary_include_reference",crate::i18n::tr(cx,"Комментарии: вставлять ссылку на модуль"),|cx|app_services(cx).settings().copy_commentary_include_reference,|value,cx|{if Self::persist_settings(cx,move |s| s.copy_commentary_include_reference=value){navigation::notify_settings_changed(cx);}}),
                        SettingItem::new(
                            crate::i18n::tr(cx, "Положение ссылки"),
                            SettingField::dropdown(
                                vec![
                                    ("start".into(), crate::i18n::tr_static("В начале").into()),
                                    ("end".into(), crate::i18n::tr_static("В конце").into()),
                                ],
                                |cx: &App| match app_services(cx).settings().copy_reference_position {
                                    shell::settings::CopyReferencePosition::Start => "start".into(),
                                    shell::settings::CopyReferencePosition::End => "end".into(),
                                },
                                |value, cx| {
                                    let position = if value.as_ref() == "start" {
                                        shell::settings::CopyReferencePosition::Start
                                    } else {
                                        shell::settings::CopyReferencePosition::End
                                    };
                                    if Self::persist_settings(cx, move |s| s.copy_reference_position = position) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        ),
 ].into_iter().chain(mobile.then(||SettingItem::render(|_,_,cx|{
let settings=app_services(cx).settings();
let mut text=crate::mobile::text("И сказал Бог: да будет свет. И стал свет.","And God said, Let there be light: and there was light.").to_owned();
if settings.copy_bible_quote_text{text=format!("«{text}»");}
if settings.copy_bible_include_reference {
let reference=crate::mobile::text("Быт 1:3","Gen 1:3");
text=match settings.copy_reference_position{shell::settings::CopyReferencePosition::Start=>format!("{reference} {text}"),shell::settings::CopyReferencePosition::End=>format!("{text} {reference}")};
}
v_flex().p_3().gap_2().rounded_md().bg(cx.theme().secondary).child(div().text_sm().child(crate::mobile::text("Пример копирования","Copy preview"))).child(text)
})))) ,
                ]),
                crate::sync::page(),
                SettingPage::new(crate::i18n::tr(cx, "Переходы")).groups([
                    SettingGroup::new().title(crate::i18n::tr(cx, "По умолчанию")).items([
                        SettingItem::new(
                            crate::i18n::tr(cx, "Перевод для новых вкладок"),
                            SettingField::dropdown(
                                translations,
                                |cx: &App| {
                                    let services = app_services(cx);
                                    let settings = services.settings();
                                    if settings.new_tabs_use_current_module {
                                        return "current_module".into();
                                    }
                                    let configured = settings.default_translation.clone();
                                    drop(settings);
                                    configured
                                        .filter(|value| services.module(&bible_domain::ids::ModuleId(value.clone()))
                                            .is_some_and(|meta| meta.kind == ModuleKind::BibleTranslation))
                                        .unwrap_or_default()
                                        .into()
                                },
                                |value, cx| {
                                    let value = value.to_string();
                                    if Self::persist_settings(cx, move |s| {
                                        s.new_tabs_use_current_module = value == "current_module";
                                        if !s.new_tabs_use_current_module {
                                            s.default_translation = (!value.is_empty()).then_some(value);
                                        }
                                    }) {
                                        navigation::notify_settings_changed(cx);
                                    }
                                },
                            ),
                        )
                        .description(crate::i18n::tr(cx, "Перевод, который будет выбран при открытии нового окна чтения.")),
                    ]),
                    SettingGroup::new()
                    .title(crate::i18n::tr(cx, "Библейские ссылки"))
                    .items([SettingItem::new(
                        crate::i18n::tr(cx, "Открывать места Писания"),
                        SettingField::dropdown(
                            vec![
                                ("reuse_current".into(), crate::i18n::tr_static("В текущей вкладке").into()),
                                ("new_tab".into(), crate::i18n::tr_static("В новой вкладке").into()),
                            ],
                            |cx: &App| match app_services(cx).settings().link_open_mode {
                                shell::settings::LinkOpenMode::ReuseCurrent => "reuse_current".into(),
                                shell::settings::LinkOpenMode::NewTab => "new_tab".into(),
                            },
                            |value, cx| {
                                let mode = match value.as_ref() {
                                    "new_tab" => shell::settings::LinkOpenMode::NewTab,
                                    _ => shell::settings::LinkOpenMode::ReuseCurrent,
                                };
                                if Self::persist_settings(cx, move |s| {
                                    s.link_open_mode = mode;
                                }) {
                                    navigation::notify_settings_changed(cx);
                                }
                            },
                        ),
                    )
 .description(if mobile {match current.link_open_mode {
shell::settings::LinkOpenMode::ReuseCurrent=>crate::mobile::text("Глава → ссылка → тот же экран. «Назад» вернёт к предыдущему месту.","Chapter → link → same tab. Back returns to the previous passage."),
shell::settings::LinkOpenMode::NewTab=>crate::mobile::text("Глава → ссылка → новая вкладка. «Назад» вернёт к исходной вкладке.","Chapter → link → new tab. Back returns to the previous tab."),
}.into()}else{crate::i18n::tr(cx,"Куда открываются перекрёстные ссылки, результаты поиска и переходы из статей.")})])]),
if mobile {Self::mobile_help(panel.clone(),cx)}else{learning::page(cx)},
        ]
    }
}

impl EventEmitter<PanelEvent> for SettingsPanel {}

impl Focusable for SettingsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for SettingsPanel {
    fn panel_name(&self) -> &'static str {
        Self::NAME
    }
}

impl Panel for SettingsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::i18n::tr_static("Настройки")
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status_color = cx.theme().muted_foreground;
        // The settings widget consumes its pages. Cloning the cached page
        // descriptors only clones the Rc handles to fields and their options.
        if self.pages.is_none() {
            self.pages = Some(self.build_pages(cx));
        }
        let mobile = crate::mobile::is_mobile_layout();
        let page_labels = [
            crate::i18n::tr(cx, "Общие").to_string(),
            crate::i18n::tr(cx, "Внешний вид").to_string(),
            crate::i18n::tr(cx, "Редактор своей темы").to_string(),
            crate::i18n::tr(cx, "Шрифты").to_string(),
            crate::i18n::tr(cx, "Чтение").to_string(),
            crate::i18n::tr(cx, "Горячие клавиши").to_string(),
            crate::i18n::tr(cx, "Копирование").to_string(),
            crate::i18n::tr(cx, "Синхронизация").to_string(),
            crate::i18n::tr(cx, "Переходы").to_string(),
            crate::i18n::tr(cx, "Обучение").to_string(),
        ];
        let page_count = self.pages.as_ref().map_or(0, Vec::len);
        self.mobile_page = self.mobile_page.min(page_count.saturating_sub(1));
        let selected_page = self.mobile_page;
        let mut hidden_header = div().h(px(0.)).min_h_0().p_0().overflow_hidden();
        let hidden_header_style = hidden_header.style().clone();
        let settings = Settings::new(if mobile {
            format!("bibleown-settings-mobile-{selected_page}")
        } else {
            "bibleown-settings".to_string()
        })
        .pages(self.pages.iter().flatten().cloned().map(|page| {
            if mobile {
                page.title("").header_style(&hidden_header_style)
            } else {
                page
            }
        }))
        .when(mobile, |settings| {
            settings
                .sidebar_width(px(0.))
                .sidebar_size_range(px(0.)..px(1.))
                .default_selected_index(SelectIndex {
                    page_ix: selected_page,
                    group_ix: None,
                })
        });
        let mobile_page_menu = mobile.then(|| {
            let weak = cx.weak_entity();
            Button::new("mobile-settings-page-menu")
                .icon(gpui_kit::assets::IconName::ChevronDown)
                .w_full()
                .h(px(crate::design::TOUCH_TARGET))
                .justify_between()
                .label(
                    page_labels
                        .get(selected_page)
                        .cloned()
                        .unwrap_or_else(|| crate::i18n::tr(cx, "Настройки").to_string()),
                )
                .dropdown_menu(move |mut menu, _, _| {
                    for (page_ix, label) in page_labels.iter().cloned().enumerate() {
                        if matches!(page_ix, 1 | 4 | 7 | 9) {
                            menu = menu.separator();
                        }
                        let weak = weak.clone();
                        menu = menu.item(
                            crate::mobile::menu_item(label)
                                .checked(page_ix == selected_page)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |panel, cx| {
                                        panel.capturing_hotkey = None;
                                        panel.mobile_page = page_ix;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                })
        });
        v_flex()
            .size_full()
            .min_h_0()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_hotkey_capture))
            .children(mobile_page_menu.map(|menu| {
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().flex_1().min_w_0().child(menu))
                    .child(
                        Button::new("close-mobile-settings")
                            .ghost()
                            .small()
                            .w(px(crate::design::TOUCH_TARGET))
                            .h(px(crate::design::TOUCH_TARGET))
                            .icon(gpui_kit::assets::IconName::X)
                            .accessibility_label(crate::i18n::tr(cx, "Закрыть настройки"))
                            .on_click(|_, _, cx| {
                                navigation::request_close_mobile_settings(cx);
                                cx.stop_propagation();
                            }),
                    )
            }))
            .when_some(self.status.clone(), |this, status| {
                this.child(
                    div()
                        .w_full()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(status_color)
                        .child(status),
                )
            })
            .child(div().w_full().flex_1().min_w_0().min_h_0().child(settings))
    }
}

fn action_row(mobile: bool, description: impl IntoElement, button: impl IntoElement) -> AnyElement {
    if mobile {
        v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(description)
            .child(button)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .min_w_0()
            .justify_between()
            .items_center()
            .gap_3()
            .child(description)
            .child(button)
            .into_any_element()
    }
}
