//! Infrastructure состояния приложения (architecture.md §4.2).
//! Своя БД app_state.db, свои миграции, ничего чужого.

pub mod annotations;
pub mod chains;
pub mod db;
pub mod history;
pub mod paths;
pub mod questions;
pub mod reading_plan;
pub mod session;
pub mod settings;
pub mod sync_data;
pub mod tags;
pub mod user_cross_refs;

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
