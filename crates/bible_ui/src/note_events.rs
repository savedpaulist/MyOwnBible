use shell::notes::IndexEvent;
use std::sync::{Arc, Mutex};

/// One wake per burst. Dropping the last sender ends the view's listener
/// even if the vault never emits another event.
#[derive(Clone)]
pub(crate) struct PendingNotes {
    events: Arc<Mutex<Vec<IndexEvent>>>,
    wake: async_channel::Sender<()>,
}

pub(crate) struct NoteListener {
    events: Arc<Mutex<Vec<IndexEvent>>>,
    wake: async_channel::Receiver<()>,
}

impl PendingNotes {
    pub fn channel() -> (Self, NoteListener) {
        let (tx, rx) = async_channel::bounded(1);
        let events = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                events: events.clone(),
                wake: tx,
            },
            NoteListener { events, wake: rx },
        )
    }

    pub fn push(&self, event: IndexEvent) {
        self.events.lock().unwrap().push(event);
        let _ = self.wake.try_send(());
    }

    pub fn clear(&self) {
        self.events.lock().unwrap().clear();
    }
}

impl NoteListener {
    pub async fn next(&self) -> Option<Vec<IndexEvent>> {
        while self.wake.recv().await.is_ok() {
            let batch = std::mem::take(&mut *self.events.lock().unwrap());
            if !batch.is_empty() {
                return Some(batch);
            }
        }
        None
    }
}

pub(crate) fn notes_index(cx: &gpui_kit::App) -> Option<shell::notes::NotesHandle> {
    shell::notes::current(crate::services::app_services(cx))
}

pub(crate) struct VaultListener {
    pending: PendingNotes,
    index: Option<shell::notes::NotesHandle>,
    subscription: Option<shell::notes::NotesSubscription>,
}

impl VaultListener {
    pub fn new(pending: PendingNotes, cx: &gpui_kit::App) -> Self {
        let mut listener = Self {
            pending,
            index: None,
            subscription: None,
        };
        listener.refresh(cx);
        listener
    }

    pub fn refresh(&mut self, cx: &gpui_kit::App) -> bool {
        let current = notes_index(cx);
        match (&self.index, &current) {
            (None, None) => return false,
            (Some(old), Some(new)) if old.same_storage(new) => return false,
            _ => {}
        }
        self.subscription = None;
        self.pending.clear();
        self.index = current;
        self.subscription = self.index.as_ref().map(|index| {
            let pending = self.pending.clone();
            index.subscribe(move |event| pending.push(event.clone()))
        });
        true
    }
}

use gpui_kit::component::input::EditorState;
use gpui_kit::{Context, Entity, Subscription, Task, Window};
use shell::note_buffer::Buffer;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteMode {
    Edit,
    Preview,
}

impl NoteMode {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Edit => Self::Preview,
            Self::Preview => Self::Edit,
        };
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Edit => crate::i18n::tr_static("Просмотр"),
            Self::Preview => crate::i18n::tr_static("Правка"),
        }
    }
}
pub(crate) trait NoteHost: Sized + 'static {
    fn active(&mut self) -> Option<(&mut Buffer, &str, &Entity<EditorState>)>;
    fn error(&mut self) -> &mut Option<String>;
    fn timer(&mut self) -> &mut Option<Task<()>>;
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        *self.timer() = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            _ = this.update(cx, |this, cx| this.save_now(false, cx));
        }));
    }
    fn save_now(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else { return };
        let Some((buffer, path, editor)) = self.active() else {
            return;
        };
        let Some(write) = buffer.begin(path, editor.read(cx).value().as_ref(), force) else {
            return;
        };
        let editor = editor.clone();
        cx.spawn(async move|this,cx|{
 let result=cx.background_executor().spawn(async move{write.run(&index)}).await;
 _=this.update(cx,|this,cx|{
 let Some((buffer,_,_))=this.active().filter(|(_,_,active)|*active==&editor) else{
 if !matches!(result,Ok(Some(_))){*this.error()=Some(crate::i18n::tr_static("Не удалось сохранить предыдущую заметку. Откройте её, чтобы проверить изменения.").to_owned());cx.notify();}
 return;
 };
 match buffer.finish(result,editor.read(cx).value().as_ref()){
 Ok(true)=>this.schedule_save(cx),
 Ok(false)=>{},
 Err(error)=>*this.error()=Some(error.to_string())
 }
 cx.notify();
 });
 }).detach();
        cx.notify();
    }
}
pub(crate) fn listen<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    settings: fn(&mut T, &mut Context<T>),
    event_handler: fn(&mut T, IndexEvent, &mut Window, &mut Context<T>),
) -> (Subscription, VaultListener) {
    let subscription = cx.subscribe(
        &crate::navigation::bus(cx),
        move |this, _, _: &crate::navigation::SettingsChanged, cx| settings(this, cx),
    );
    let (pending_events, listener) = PendingNotes::channel();
    cx.spawn_in(window, async move |this, window| {
        while let Some(events) = listener.next().await {
            let alive = this
                .update_in(window, |this, window, cx| {
                    for event in events {
                        event_handler(this, event, window, cx);
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        }
    })
    .detach();
    (subscription, VaultListener::new(pending_events, cx))
}
