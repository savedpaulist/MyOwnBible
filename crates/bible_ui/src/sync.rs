use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    setting::{SettingGroup, SettingItem, SettingPage},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shell::sync::SyncService;

use crate::{navigation, services::app_services};

struct SyncUi {
    service: Arc<SyncService>,
    running: bool,
    message: Option<String>,
}

impl Global for SyncUi {}

fn foreground() -> bool {
    #[cfg(target_os = "android")]
    {
        !gpui_mobile::android::jni::activity_paused()
            && gpui_mobile::android::jni::platform().is_some_and(|p| p.is_active())
    }
    #[cfg(not(target_os = "android"))]
    true
}

fn auto_sync_delay(failures: u32) -> Duration {
    let seconds = if cfg!(feature = "eink") { 180 } else { 45 };
    Duration::from_secs((seconds << failures.min(5)).min(900))
}

#[core::prelude::v1::test]
fn background_retry_delay_is_bounded() {
    let base = auto_sync_delay(0);
    assert_eq!(base.as_secs(), if cfg!(feature = "eink") { 180 } else { 45 });
    assert_eq!(auto_sync_delay(1), base * 2);
    assert_eq!(auto_sync_delay(100), Duration::from_secs(900));
}

pub(crate) fn init(cx: &mut App) {
    let data = app_services(cx);
    let service = SyncService::for_services(data);
    cx.set_global(SyncUi {
        service: service.clone(),
        running: true,
        message: None,
    });
    cx.spawn(async move |cx| {
        let initializer = service.clone();
        let result = cx
            .background_executor()
            .spawn(async move { initializer.initialize() })
            .await;
        cx.update(|cx| {
            if let Err(error) = result {
                service.report_error(&error);
            }
            cx.global_mut::<SyncUi>().running = false;
            if foreground() && service.status().connected {
                sync_now(cx);
            } else {
                cx.refresh_windows();
            }
        });
        let mut failures = 0;
        loop {
            let status = service.status();
            failures = if cfg!(target_os = "android") && status.connected && status.error.is_some()
            {
                failures + 1
            } else {
                0
            };
            cx.background_executor()
                .timer(auto_sync_delay(failures))
                .await;
            if foreground() && service.status().connected {
                cx.update(sync_now);
            }
        }
    })
    .detach();
}

pub(crate) fn page() -> SettingPage {
    SettingPage::new(crate::i18n::tr_static("Синхронизация")).groups([
        SettingGroup::new().title("Google Drive").items([
            SettingItem::render(|_, _, cx| render_connection(cx)),
        ]),
        SettingGroup::new().title(crate::i18n::tr_static("Перенос данных")).items([
            SettingItem::render(|_, _, cx| {
                let mobile = crate::mobile::is_mobile_layout();
                let export = path_button(
                    "sync-export",
                    crate::i18n::tr_static("Экспортировать…"),
                    PathAction::Export,
                    cx,
                )
                .when(mobile, |button| button.w_full().h(px(44.)));
                let import = path_button(
                    "sync-import",
                    crate::i18n::tr_static("Импортировать…"),
                    PathAction::Import,
                    cx,
                )
                .when(mobile, |button| button.w_full().h(px(44.)));
                let actions = if mobile {
                    v_flex().w_full()
                } else {
                    h_flex()
                }
                .min_w_0()
                .gap_2()
                .child(export)
                .child(import);
                v_flex().w_full().min_w_0().gap_2()
                    .child(crate::i18n::tr_static("Экспорт создаёт папку с заметками Markdown и файлом bibleown.json. Для экспорта и импорта Google Drive не требуется."))
                    .child(actions)
                    .when_some(cx.global::<SyncUi>().message.clone(), |this, message| this.child(message))
            }),
        ]),
    ])
}

fn render_connection(cx: &App) -> AnyElement {
    let mobile = crate::mobile::is_mobile_layout();
    let ui = cx.global::<SyncUi>();
    let status = ui.service.status();
    let running = ui.running || status.busy;
    let state = if status.connected {
        crate::i18n::tr_static("Google Drive подключён")
    } else if running {
        crate::i18n::tr_static("Выполняется…")
    } else {
        crate::i18n::tr_static("Google Drive отключён")
    };
    let theme = cx.theme();
    let actions = if mobile { v_flex().w_full() } else { h_flex() }
        .min_w_0()
        .gap_2()
        .when(!status.connected, |this| {
            this.child(
                Button::new("sync-sign-in")
                    .small()
                    .primary()
                    .when(mobile, |button| button.w_full().h(px(44.)))
                    .label(crate::i18n::tr(cx, "Подключить Google Drive"))
                    .disabled(running || !status.configured)
                    .on_click(|_, _, cx| sign_in(cx)),
            )
            .when(!status.bundled_client, |this| {
                this.child(
                    path_button(
                        "sync-config",
                        crate::i18n::tr_static("OAuth-клиент…"),
                        PathAction::Configure,
                        cx,
                    )
                    .when(mobile, |button| button.w_full().h(px(44.))),
                )
            })
        })
        .when(status.connected, |this| {
            this.child(
                Button::new("sync-now")
                    .small()
                    .primary()
                    .when(mobile, |button| button.w_full().h(px(44.)))
                    .label(crate::i18n::tr(cx, "Синхронизировать сейчас"))
                    .disabled(running)
                    .on_click(|_, _, cx| sync_now(cx)),
            )
            .child(
                Button::new("sync-sign-in-again")
                    .small()
                    .when(mobile, |button| button.w_full().h(px(44.)))
                    .label(crate::i18n::tr(cx, "Переподключить…"))
                    .disabled(running)
                    .on_click(|_, _, cx| sign_in(cx)),
            )
            .child(
                Button::new("sync-sign-out")
                    .small()
                    .ghost()
                    .when(mobile, |button| button.w_full().h(px(44.)))
                    .label(crate::i18n::tr(cx, "Выйти из Google-аккаунта"))
                    .disabled(running)
                    .on_click(|_, _, cx| {
                        run(cx, |service, _| {
                            service.disconnect()?;
                            Ok(Outcome::default())
                        })
                    }),
            )
        });
    v_flex().w_full().min_w_0().gap_2()
        .child(crate::i18n::tr_static("Заметки из выбранной папки и записи для изучения Библии синхронизируются напрямую с вашим Google Drive."))
        .child(div().text_color(theme.muted_foreground).child(state))
        .when_some(status.last_success.filter(|_| status.connected), |this, time| {
            let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs().saturating_sub(time));
            let label = match elapsed {
                0..=59 if crate::i18n::is_english(cx) => "Last synced just now".to_owned(),
                0..=59 => "Последняя синхронизация только что".to_owned(),
                60..=3599 if crate::i18n::is_english(cx) => {
                    format!("Minutes since last sync: {}", elapsed / 60)
                }
                60..=3599 => format!("Минут с последней синхронизации: {}", elapsed / 60),
                _ if crate::i18n::is_english(cx) => {
                    format!("Hours since last sync: {}", elapsed / 3600)
                }
                _ => format!("Часов с последней синхронизации: {}", elapsed / 3600),
            };
            this.child(div().text_color(theme.muted_foreground).child(label))
        })
        .when_some(status.error, |this, error| this.child(div().text_color(theme.danger).child(error)))
        .child(actions)
        .when(!status.configured, |this| this.child(
            div().text_color(theme.muted_foreground).child(crate::i18n::tr(cx, "Выберите JSON-файл OAuth-клиента Google типа Desktop app.")),
        ))
        .into_any_element()
}

#[derive(Clone, Copy)]
enum PathAction {
    Configure,
    Export,
    Import,
}

fn path_button(id: &'static str, label: &'static str, action: PathAction, cx: &App) -> Button {
    Button::new(id).small().label(label).disabled(cx.global::<SyncUi>().running)
        .on_click(move |_, _, cx| {
            let config = matches!(action, PathAction::Configure);
            let prompt = match action {
                PathAction::Configure => if crate::i18n::is_english(cx) {
                    "Choose the Google OAuth client JSON file"
                } else {
                    "Выберите JSON-файл OAuth-клиента Google"
                },
                PathAction::Export => if crate::i18n::is_english(cx) {
                    "Choose a folder for the export"
                } else {
                    "Выберите папку, в которой создать экспорт"
                },
                PathAction::Import => if crate::i18n::is_english(cx) {
                    "Choose an exported BibleOWN folder"
                } else {
                    "Выберите экспортированную папку BibleOWN"
                },
            };
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: config, directories: !config, multiple: false, prompt: Some(prompt.into()),
            });
            cx.spawn(async move |cx| {
                match picker.await {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else { return };
                        cx.update(|cx| run(cx, move |service, vault| match action {
                            PathAction::Configure => {
                                service.configure(&path)?;
                                Ok(Outcome::default())
                            }
                            PathAction::Export => {
                                let path = service.export(&path, vault)?;
                                Ok(Outcome { message: Some(format!("Данные экспортированы в {}", path.display())), ..Outcome::default() })
                            }
                            PathAction::Import => {
                                service.import(&path, vault)?;
                                Ok(Outcome { message: Some("Импорт завершён. Разные версии одной записи доступны в разделе «Конфликты».".into()), changed: true, ..Outcome::default() })
                            }
                        }));
                    }
                    Ok(Ok(None)) => {}
                    _ => cx.update(|cx| {
                        cx.global_mut::<SyncUi>().message = Some("Не удалось открыть выбор файла или папки.".into());
                        cx.refresh_windows();
                    }),
                }
            }).detach();
        })
}

#[derive(Default)]
struct Outcome {
    message: Option<String>,
    changed: bool,
    sync_after: bool,
}

fn run(
    cx: &mut App,
    action: impl FnOnce(Arc<SyncService>, Option<PathBuf>) -> anyhow::Result<Outcome> + Send + 'static,
) {
    let vault = app_services(cx).settings.read().notes_dir.clone();
    let ui = cx.global_mut::<SyncUi>();
    if ui.running {
        return;
    }
    ui.running = true;
    let service = ui.service.clone();
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let worker = service.clone();
        let result = cx
            .background_executor()
            .spawn(async move { action(worker, vault) })
            .await;
        cx.update(|cx| {
            let ui = cx.global_mut::<SyncUi>();
            ui.running = false;
            match result {
                Ok(outcome) => {
                    if let Some(message) = outcome.message {
                        ui.message = Some(message);
                    }
                    if outcome.changed {
                        navigation::notify_annotations_changed(cx);
                        navigation::notify_chains_changed(cx);
                        navigation::notify_tags_changed(cx);
                        navigation::bus(cx).update(cx, |_, cx| cx.emit(navigation::UserDataSynced));
                    }
                    if outcome.sync_after && foreground() {
                        sync_now(cx);
                    }
                }
                Err(error) => service.report_error(&error),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn sync_now(cx: &mut App) {
    if cx.global::<SyncUi>().service.status().connected {
        run(cx, |service, vault| {
            Ok(Outcome {
                changed: service.run(vault)?,
                ..Outcome::default()
            })
        });
    }
}

fn sign_in(cx: &mut App) {
    let service = cx.global::<SyncUi>().service.clone();
    match service.start_login() {
        Ok(login) => {
            #[cfg(target_os = "android")]
            let login = login.with_foreground_check(foreground);
            cx.open_url(login.url());
            run(cx, |service, _| {
                service.complete_login(login)?;
                Ok(Outcome {
                    sync_after: true,
                    ..Outcome::default()
                })
            });
        }
        Err(error) => {
            service.report_error(&error);
            cx.refresh_windows();
        }
    }
}
