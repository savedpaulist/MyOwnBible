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
use shell::sync::{SyncService, Trigger};

use crate::{navigation, services::app_services};

mod network;

struct SyncUi {
    service: Arc<SyncService>,
    running: bool,
    cancel: Option<shell::sync::Cancellation>,
    message: Option<String>,
    debounce: Option<Task<()>>,
    pending: Option<Trigger>,
    notes: Option<shell::notes::NotesSubscription>,
    _network: network::Monitor,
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

// A refresh also uploads local edits. Bursts during an in-flight operation
// collapse into a single follow-up, preserving any explicit refresh.
use shell::sync::enqueue;
pub(crate) fn init(cx: &mut App) {
    let data = app_services(cx);
    let service = SyncService::for_services(data);
    let (monitor, restored) = network::watch();
    cx.set_global(SyncUi {
        service: service.clone(),
        running: true,
        cancel: None,
        message: None,
        debounce: None,
        pending: None,
        notes: None,
        _network: monitor,
    });
    cx.spawn(async move |cx| {
        while restored.recv().await.is_ok() {
            cx.update(|cx| {
                let status = cx.global::<SyncUi>().service.status();
                if status.connected && status.pending_upload {
                    // The local-edit path rechecks the journal before contacting
                    // Drive if a running sync has already drained the queue.
                    local_edit(cx);
                }
            });
        }
    })
    .detach();
    bind_notes(cx);
    cx.subscribe(
        &navigation::bus(cx),
        |_, _: &navigation::ReadingPlanChanged, cx| local_edit(cx),
    )
    .detach();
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
            sync_now(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

pub(crate) fn bind_notes(cx: &mut App) {
    let (sender, receiver) = async_channel::bounded(1);
    let subscription = shell::notes::current(app_services(cx)).map(|notes| {
        notes.subscribe(move |_| {
            let _ = sender.try_send(());
        })
    });
    cx.global_mut::<SyncUi>().notes = subscription;
    // Replacing the subscription drops the old sender and ends its task.
    cx.spawn(async move |cx| {
        while receiver.recv().await.is_ok() {
            cx.update(local_edit);
        }
    })
    .detach();
}

pub(crate) fn local_edit(cx: &mut App) {
    request(Trigger::LocalEdit, cx);
}

fn request(trigger: Trigger, cx: &mut App) {
    let Some(ui) = cx.try_global::<SyncUi>() else {
        return;
    };
    if !ui.service.status().connected {
        return;
    }
    enqueue(&mut cx.global_mut::<SyncUi>().pending, trigger);
    schedule_pending(cx);
}

fn schedule_pending(cx: &mut App) {
    let ui = cx.global_mut::<SyncUi>();
    ui.debounce = None;
    if !ui.service.status().connected {
        ui.pending = None;
        return;
    }
    if ui.running || !foreground() {
        return;
    }
    match ui.pending {
        None => (),
        Some(Trigger::Refresh) => start_pending(cx),
        Some(Trigger::LocalEdit | Trigger::SaveOffline) => {
            // One trailing save after a burst. No clock runs between edits.
            let task = cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                cx.update(start_pending);
            });
            cx.global_mut::<SyncUi>().debounce = Some(task);
        }
    }
}

fn start_pending(cx: &mut App) {
    let ui = cx.global_mut::<SyncUi>();
    if ui.running || !foreground() || !ui.service.status().connected {
        return;
    }
    let Some(trigger) = ui.pending.take() else {
        return;
    };
    let stop = shell::sync::Cancellation::default();
    ui.cancel = Some(stop.clone());
    run(cx, move |service, vault| {
        let trigger = if trigger == Trigger::LocalEdit && network::offline() {
            Trigger::SaveOffline
        } else {
            trigger
        };
        let result = service.run_cancellable(vault, trigger, stop)?;
        Ok(Outcome {
            changed: result.changed,
            // Connectivity may have returned while the offline snapshot was
            // being written, before the event could see the new journal.
            sync_after: (result.pending_upload && !network::offline())
                .then_some(Trigger::LocalEdit),
            ..Outcome::default()
        })
    });
}

pub(crate) fn activation_changed(active: bool, cx: &mut App) {
    if active {
        sync_now(cx);
    } else if cfg!(target_os = "android") {
        cx.global_mut::<SyncUi>().debounce = None;
    }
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
        .when_some(ui.cancel.clone(), |this, stop| {
            this.child(
                Button::new("sync-cancel")
                    .small()
                    .label(crate::i18n::tr(cx, "Прервать"))
                    .disabled(stop.cancelled())
                    .on_click(move |_, _, cx| {
                        stop.cancel();
                        let ui = cx.global_mut::<SyncUi>();
                        ui.pending = None;
                        ui.debounce = None;
                        cx.refresh_windows();
                    }),
            )
        })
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
        .when(status.connected && status.pending_upload && !running, |this| {
            this.child(div().text_color(theme.muted_foreground).child(crate::i18n::tr_static("Есть неотправленные изменения")))
        })
        .when_some(status.last_success.filter(|_| status.connected), |this, time| {
            let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs().saturating_sub(time));
            let label = match elapsed {
                0..=59 if crate::i18n::is_english(cx) => "Last synced just now".to_owned(),
                0..=59 => crate::i18n::tr_static("Последняя синхронизация только что").to_owned(),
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
        .when_some(status.error, |this, error| this.child(div().text_color(theme.danger).child(crate::i18n::error_message(&error))))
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
 .when(crate::mobile::is_mobile_layout(),|b|b.min_h(px(48.)))
.on_click(move |_, window, cx| {
let handle=window.window_handle();
            let config = matches!(action, PathAction::Configure);
            let prompt = match action {
                PathAction::Configure => if crate::i18n::is_english(cx) {
                    "Choose the Google OAuth client JSON file"
                } else {
                    crate::i18n::tr_static("Выберите JSON-файл OAuth-клиента Google")
                },
                PathAction::Export => if crate::i18n::is_english(cx) {
                    "Choose a folder for the export"
                } else {
                    crate::i18n::tr_static("Выберите папку, в которой создать экспорт")
                },
                PathAction::Import => if crate::i18n::is_english(cx) {
                    "Choose an exported BibleOWN folder"
                } else {
                    crate::i18n::tr_static("Выберите экспортированную папку BibleOWN")
                },
            };
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: config, directories: !config, multiple: false, prompt: Some(prompt.into()),
            });
            cx.spawn(async move |cx| {
                match picker.await {
                    Ok(Ok(Some(paths))) => {
let Some(path) = paths.into_iter().next() else { return };
if matches!(action,PathAction::Import) && crate::mobile::is_mobile_layout(){
let name=path.file_name().unwrap_or_default().to_string_lossy().to_string();
let confirmation=cx.update(|cx|handle.update(cx,|_,window,cx|window.prompt(PromptLevel::Warning,crate::mobile::text("Импортировать данные?","Import data?"),Some(&format!("{} · {}",name,crate::mobile::text("Разные версии попадут в «Конфликты».","Different versions will appear in Conflicts."))),&[PromptButton::cancel(crate::i18n::tr_static("Отмена")),PromptButton::new(crate::mobile::text("Импортировать","Import"))],cx)).ok());
let Some(confirmation)=confirmation else{return};
if confirmation.await!=Ok(1){return;}
}
                        cx.update(|cx| run(cx, move |service, vault| match action {
                            PathAction::Configure => {
                                service.configure(&path)?;
                                Ok(Outcome::default())
                            }
                            PathAction::Export => {
                                let path = service.export(&path, vault)?;
                                Ok(Outcome { message: Some(crate::i18n::message("Данные экспортированы в {}", path.display())), ..Outcome::default() })
                            }
                            PathAction::Import => {
                                service.import(&path, vault)?;
                                Ok(Outcome { message: Some(crate::i18n::tr_static("Импорт завершён. Разные версии одной записи доступны в разделе «Конфликты».").into()), changed: true, sync_after: Some(Trigger::LocalEdit) })
                            }
                        }));
                    }
                    Ok(Ok(None)) => {}
                    _ => cx.update(|cx| {
                        cx.global_mut::<SyncUi>().message = Some(crate::i18n::tr_static("Не удалось открыть выбор файла или папки.").into());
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
    sync_after: Option<Trigger>,
}

fn run(
    cx: &mut App,
    action: impl FnOnce(Arc<SyncService>, Option<PathBuf>) -> anyhow::Result<Outcome> + Send + 'static,
) {
    let vault = app_services(cx).settings().notes_dir.clone();
    let ui = cx.global_mut::<SyncUi>();
    if ui.running {
        return;
    }
    ui.running = true;
    ui.debounce = None;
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
            ui.cancel = None;
            match result {
                Ok(outcome) => {
                    if let Some(message) = outcome.message {
                        ui.message = Some(message);
                    }
                    if outcome.changed {
                        // Refresh views without reporting downloaded records as local edits.
                        navigation::bus(cx).update(cx, |_, cx| {
                            cx.emit(navigation::AnnotationsChanged);
                            cx.emit(navigation::ChainsChanged);
                            cx.emit(navigation::TagsChanged);
                            cx.emit(navigation::UserDataSynced);
                        });
                    }
                    if let Some(trigger) = outcome.sync_after {
                        enqueue(&mut cx.global_mut::<SyncUi>().pending, trigger);
                    }
                }
                Err(error) => service.report_error(&error),
            }
            schedule_pending(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

fn sync_now(cx: &mut App) {
    request(Trigger::Refresh, cx);
}

fn sign_in(cx: &mut App) {
    let service = cx.global::<SyncUi>().service.clone();
    match service.start_login() {
        Ok(login) => {
            #[cfg(target_os = "android")]
            let login = login.with_foreground_check(foreground);
            let stop = shell::sync::Cancellation::default();
            cx.global_mut::<SyncUi>().cancel = Some(stop.clone());
            let login = login.with_cancel(stop);
            cx.open_url(login.url());
            run(cx, |service, _| {
                service.complete_login(login)?;
                Ok(Outcome {
                    sync_after: Some(Trigger::Refresh),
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
