//! Native module notifications. Only an observed change starts a settling timer.
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use gpui_kit::*;
use notify::event::{AccessKind, AccessMode, ModifyKind};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Clone)]
struct Signal {
    sender: async_channel::Sender<()>,
    reconnect: Arc<AtomicBool>,
}
impl Global for Signal {}

impl Signal {
    fn send(&self, reconnect: bool) {
        if reconnect {
            self.reconnect.store(true, Ordering::Release);
        }
        let _ = self.sender.try_send(());
    }
}

pub(crate) fn wake(cx: &App) {
    if let Some(signal) = cx.try_global::<Signal>() {
        signal.send(true);
    }
}

fn relevant(root: &Path, event: &Event) -> bool {
    if event.need_rescan() {
        return true;
    }
    match event.kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => (),
        EventKind::Access(_) => return false,
        _ => (),
    }
    event.paths.is_empty()
        || event.paths.iter().any(|path| {
            let Ok(relative) = path.strip_prefix(root) else {
                return false;
            };
            if relative
                .components()
                .any(|part| part.as_os_str().eq_ignore_ascii_case("index.modules"))
            {
                return false;
            }
            // A whole subdirectory can arrive or disappear in a single event.
            !matches!(
                event.kind,
                EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_))
                    | EventKind::Access(_)
            ) || path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("sqlite") || ext.eq_ignore_ascii_case("sqlite3")
            })
        })
}

fn subscribe(root: PathBuf, signal: Signal) -> notify::Result<RecommendedWatcher> {
    let dir = root.clone();
    let mut watcher = RecommendedWatcher::new(
        move |result: notify::Result<Event>| match result {
            Ok(event) if relevant(&dir, &event) => {
                signal.send(event.need_rescan() || event.paths.contains(&dir));
            }
            Ok(_) => (),
            Err(error) => {
                log::warn!("module notifications: {error}");
                signal.send(true);
            }
        },
        Config::default().with_follow_symlinks(false),
    )?;
    if root.is_dir() {
        watcher.watch(&root, RecursiveMode::Recursive)?;
    } else if let Some(parent) = root.parent() {
        watcher.watch(parent, RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}

pub(crate) fn init(cx: &mut App) {
    let services = crate::services::app_services_arc(cx);
    let (sender, receiver) = async_channel::bounded(1);
    let signal = Signal {
        sender,
        reconnect: Arc::new(AtomicBool::new(true)),
    };
    cx.set_global(signal.clone());
    signal.send(true);
    cx.spawn(async move |cx| {
        let mut subscription = None;
        let mut watcher = shell::search::ModuleWatcher::default();
        let mut initial = true;
        while receiver.recv().await.is_ok() {
            #[cfg(target_os = "android")]
            if !initial && gpui_mobile::android::jni::activity_paused() {
                continue;
            }
            let app = services.clone();
            let events = signal.clone();
            let changed;
            (subscription, watcher, changed) = cx
                .background_executor()
                .spawn(async move {
                    if events.reconnect.swap(false, Ordering::AcqRel) {
                        subscription = subscribe(app.registry.modules_dir(), events)
                            .map_err(|error| log::warn!("cannot watch module directory: {error}"))
                            .ok();
                    }
                    // Also close the gap between startup scanning and registration.
                    let changed = watcher.poll(&app.registry).unwrap_or_else(|error| {
                        log::debug!("module scan unavailable: {error:#}");
                        false
                    });
                    if initial || changed {
                        shell::search::warm_indexes(&app);
                    }
                    (subscription, watcher, changed)
                })
                .await;
            initial = false;
            if changed {
                cx.update(|cx| {
                    crate::navigation::notify_settings_changed(cx);
                    cx.refresh_windows();
                });
            }
            if watcher.needs_confirmation() {
                cx.background_executor()
                    .timer(Duration::from_millis(900))
                    .await;
                signal.send(false);
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Signal, relevant, subscribe};
    use notify::{
        Event, EventKind,
        event::{AccessKind, CreateKind},
    };
    use std::{
        path::Path,
        sync::Arc,
        time::{Duration, Instant},
    };

    #[test]
    fn ignore_reads_and_index_publication() {
        let root = Path::new("modules");
        let create = Event::new(EventKind::Create(CreateKind::File));
        assert!(!relevant(
            root,
            &create
                .clone()
                .add_path(root.join("index.modules/abc.sqlite"))
        ));
        let path = root.join("nested/T.SQLite3");
        assert!(relevant(root, &create.add_path(path.clone())));
        assert!(!relevant(
            root,
            &Event::new(EventKind::Access(AccessKind::Read)).add_path(path)
        ));
    }

    #[test]
    fn native_watcher_signals_nested_add_rename_and_delete() {
        let root = std::env::temp_dir().join(format!("module-watch-{}", uuid::Uuid::new_v4()));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        let (sender, receiver) = async_channel::bounded(1);
        let signal = Signal {
            sender,
            reconnect: Arc::default(),
        };
        let watcher = subscribe(root.clone(), signal).unwrap();
        let wait = || {
            let start = Instant::now();
            while receiver.try_recv().is_err() {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "missing native event"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(100));
            while receiver.try_recv().is_ok() {}
        };
        let path = nested.join("A.SQLite3");
        let renamed = nested.join("B.SQLite3");
        std::fs::write(&path, b"test").unwrap();
        wait();
        std::fs::rename(path, &renamed).unwrap();
        wait();
        std::fs::remove_file(renamed).unwrap();
        wait();
        drop(watcher);
        std::fs::remove_dir(nested).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
