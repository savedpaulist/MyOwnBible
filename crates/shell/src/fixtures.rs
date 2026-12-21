use crate::AppServices;
use app_state::settings::Settings;
use mybible::{ModuleRegistry, SharedRegistry};
use parking_lot::Mutex;
use std::{path::Path, sync::Arc};
pub fn services(modules_dir: &Path) -> AppServices {
    let mut settings = Settings::default();
    settings.modules_dir = modules_dir.to_path_buf();
    AppServices {
        settings: parking_lot::RwLock::new(settings),
        registry: SharedRegistry::new(ModuleRegistry::scan(modules_dir)),
        current_location: Arc::new(Mutex::new(None)),
        state_db: None,
        user_cross_refs: None,
        annotations: None,
        chains: None,
        tags: None,
        search_index: Default::default(),
        index_building: Default::default(),
        notes: parking_lot::RwLock::new(None),
        _notes_watcher: Mutex::new(None),
    }
}

pub use mybible::fixtures::bible;
pub fn john(dir: &Path, name: &str) -> sqlez::connection::Connection {
    let connection = bible(dir, name);
    connection
        .exec("INSERT INTO books VALUES(500, 'Ин', 'Иоанн')")
        .unwrap()()
    .unwrap();
    connection
}
