//! Private, per-note snapshots of the Markdown before successful local edits.
//! Callers serialize writes with NOTE_WRITE. Media files are immutable and shared.
use super::{NotesHandle, safe_relative_path};
use anyhow::{Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Version {
    pub timestamp_ms: i64,
    file: String,
}

fn directory(path: &Path) -> Result<PathBuf> {
    let root = path.with_file_name(".bibleown-history");
    let dir = root.join(path.file_name().unwrap());
    ensure!(
        !root.is_symlink() && !dir.is_symlink(),
        "Недопустимый путь истории"
    );
    Ok(dir)
}

fn list(path: &Path) -> Result<Vec<Version>> {
    let dir = directory(path)?;
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut entries = vec![];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file()
            && let Some((ms, id)) = file
                .strip_suffix(".txt")
                .and_then(|stem| stem.split_once('-'))
            && uuid::Uuid::parse_str(id).is_ok()
            && let Ok(timestamp_ms) = ms.parse()
        {
            entries.push(Version { timestamp_ms, file });
        }
    }
    entries.sort_by(|a, b| b.file.cmp(&a.file));
    Ok(entries)
}

pub fn versions(notes: &NotesHandle, relpath: &str) -> Result<Vec<Version>> {
    list(&notes.0.notes_dir().join(safe_relative_path(relpath)?))
}

pub fn read_version(notes: &NotesHandle, relpath: &str, version: &Version) -> Result<String> {
    let path = notes.0.notes_dir().join(safe_relative_path(relpath)?);
    let file = directory(&path)?.join(&version.file);
    ensure!(!file.is_symlink(), "Недопустимый файл истории");
    Ok(fs::read_to_string(file)?)
}

pub(super) fn snapshot(path: &Path, body: &str) -> Result<()> {
    let dir = directory(path)?;
    let versions = list(path)?;
    let now = chrono::Utc::now().timestamp_millis();
    let file = dir.join(format!("{now}-{}.txt", uuid::Uuid::now_v7()));
    crate::sync::write_note(&file, body)?;
    // Keep the 20 most recent autosaves, then one per hour, up to 100 total.
    let mut kept = 1;
    let mut hour = now / 3_600_000;
    for version in versions {
        let bucket = version.timestamp_ms / 3_600_000;
        if kept < 20 || (kept < 100 && hour != bucket) {
            kept += 1;
            hour = bucket;
        } else if let Err(e) = fs::remove_file(dir.join(version.file)) {
            log::warn!("Prune note history: {e}");
        }
    }
    Ok(())
}

pub(super) fn relocate(from: &Path, to: &Path) -> Result<()> {
    let old = directory(from)?;
    if !old.exists() {
        return Ok(());
    }
    let new = directory(to)?;
    ensure!(!new.exists(), "Уже есть история заметки с таким именем");
    fs::create_dir_all(new.parent().unwrap())?;
    fs::rename(old, new)?;
    Ok(())
}

pub(super) fn delete(path: &Path) -> Result<()> {
    let dir = directory(path)?;
    for item in list(path)? {
        fs::remove_file(dir.join(item.file))?;
    }
    if dir.exists() {
        fs::remove_dir(dir)?;
    }
    Ok(())
}
