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
