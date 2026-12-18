use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail, ensure};
use app_state::sync_data::{FORMAT_VERSION, Key, Kind, Record, Records};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tempfile::{Builder, NamedTempFile};
use walkdir::WalkDir;

use super::journal::{Journal, records};
use super::{Conflict, SyncService};

#[derive(Serialize, Deserialize)]
struct Export {
    format: String,
    version: u32,
    records: Vec<Record>,
    #[serde(default)]
    conflicts: Vec<Conflict>,
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match File::open(path) {
        Ok(file) => Ok(Some(
            serde_json::from_reader(BufReader::new(file))
                .with_context(|| format!("Чтение {}", path.display()))?,
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn write_json(path: &Path, value: &impl Serialize, pretty: bool) -> Result<()> {
    let parent = path.parent().context("Нет каталога для записи")?;
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(file.as_file_mut());
        if pretty {
            serde_json::to_writer_pretty(&mut writer, value)?;
        } else {
            serde_json::to_writer(&mut writer, value)?;
        }
        writer.flush()?;
    }
    file.as_file().sync_all()?;
    file.persist(path)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn vault_root(path: Option<PathBuf>) -> Result<Option<PathBuf>> {
    path.map(|path| {
        let root = path.canonicalize().context("Папка заметок недоступна")?;
        ensure!(root.is_dir(), "Папка заметок недоступна");
        Ok(root)
    })
    .transpose()
}

fn note_path(root: &Path, relpath: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in relpath.split('/') {
        ensure!(
            !part.is_empty()
                && !part.starts_with('.')
                && part != "node_modules"
                && !part.contains(['\\', ':', '\0']),
            "Недопустимый путь заметки"
        );
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) => ensure!(
                !meta.file_type().is_symlink(),
                "Путь заметки содержит символическую ссылку"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    ensure!(
        path.extension() == Some(OsStr::new("md")),
        "Поддерживаются заметки Markdown"
    );
    Ok(path)
}

pub(super) fn note_modified_ms(root: &Path, key: &Key) -> Option<u64> {
    if key.kind != Kind::Note {
        return None;
    }
    let modified = note_path(root, &key.id)
        .ok()?
        .metadata()
        .ok()?
        .modified()
        .ok()?;
    u64::try_from(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis(),
    )
    .ok()
}

fn read_note(path: &Path) -> Result<Option<Value>> {
    match fs::read_to_string(path) {
        Ok(body) => Ok(Some(body.into())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn note_records(root: &Path) -> Result<Records> {
    let mut result = Records::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0 || (!name.starts_with('.') && name != "node_modules")
        })
    {
        let entry = entry.context("Не удалось прочитать папку заметок")?;
        if entry.file_type().is_file() && entry.path().extension() == Some(OsStr::new("md")) {
            let id = notes_core::vault::relpath_for(root, entry.path())
                .context("Имя заметки не в UTF-8")?;
            let path = note_path(root, &id)?;
            let body = read_note(&path)?.context("Заметка изменилась при чтении")?;
            result.insert(
                Key {
                    kind: Kind::Note,
                    id,
                },
                body,
            );
        }
    }
    Ok(result)
}

fn reading_plan_records() -> Result<Records> {
    let path = app_state::paths::reading_plan_file();
    let Some(plan) = read_json::<app_state::reading_plan::ReadingPlan>(&path)? else {
        return Ok(Records::new());
    };
    let mut records = Records::new();
    let mut settings = plan.clone();
    settings.completed.clear();
    records.insert(
        Key {
            kind: Kind::ReadingPlan,
            id: "settings".to_string(),
        },
        serde_json::to_value(settings)?,
    );
    for (date, day) in plan.completed {
        records.insert(
            Key {
                kind: Kind::ReadingPlan,
                id: format!("day:{date}"),
            },
            serde_json::to_value(day)?,
        );
    }
    Ok(records)
}

fn replace_reading_plan(
    key: &Key,
    expected: Option<&Value>,
    target: Option<&Value>,
) -> Result<bool> {
    ensure!(
        key.id == "settings" || key.id.starts_with("day:"),
        "Неизвестная запись плана чтения"
    );
    let _guard = app_state::reading_plan::WRITE.lock();
    let path = app_state::paths::reading_plan_file();
    let existing = read_json::<app_state::reading_plan::ReadingPlan>(&path)?;
    let current = if key.id == "settings" {
        existing.as_ref().map(|plan| {
            let mut settings = plan.clone();
            settings.completed.clear();
            serde_json::to_value(settings).expect("reading plan is serializable")
        })
    } else {
        let date = key.id.trim_start_matches("day:");
        existing
            .as_ref()
            .and_then(|plan| plan.completed.get(date))
            .map(|day| serde_json::to_value(day).expect("reading plan day is serializable"))
    };
    if current.as_ref() == target {
        return Ok(true);
    }
    if current.as_ref() != expected {
        return Ok(false);
    }
    if key.id == "settings" && target.is_none() {
        match fs::remove_file(&path) {
            Ok(()) => return Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(error.into()),
        }
    }
    let mut plan = existing.unwrap_or_else(|| {
        app_state::reading_plan::ReadingPlan::professor_horner(
            crate::reading_plan::today().to_string(),
        )
    });
    if key.id == "settings" {
        let mut settings: app_state::reading_plan::ReadingPlan =
            serde_json::from_value(target.cloned().context("Нет настроек плана чтения")?)?;
        settings.validate()?;
        settings.completed = std::mem::take(&mut plan.completed);
        plan = settings;
    } else {
        let date = key.id.trim_start_matches("day:");
        if let Some(target) = target {
            let day: app_state::reading_plan::CompletedReadingDay =
                serde_json::from_value(target.clone())?;
            plan.completed.insert(date.to_string(), day);
        } else {
            plan.completed.remove(date);
        }
    }
    app_state::reading_plan::save_at_locked(&path, &plan)?;
    Ok(true)
}

// Serialize app writes against sync's compare-and-replace. Files edited by
// other programs are checked again immediately before being replaced.
pub(crate) static NOTE_WRITE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub fn replace_note(
    root: &Path,
    id: &str,
    expected: Option<&Value>,
    target: Option<&Value>,
) -> Result<bool> {
    let _guard = NOTE_WRITE.lock();
    let path = note_path(root, id)?;
    let current = read_note(&path)?;
    if current.as_ref() == target {
        return Ok(true);
    }
    if current.as_ref() != expected {
        return Ok(false);
    }
    if let Some(value) = target {
        let body = value.as_str().context("Некорректный текст заметки")?;
        write_note(&path, body)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(true)
}

pub(crate) fn write_note(path: &Path, body: &str) -> Result<()> {
    let parent = path.parent().context("Нет каталога для заметки")?;
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(body.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

impl SyncService {
    pub(super) fn snapshot(&self, root: Option<&Path>) -> Result<Records> {
        let mut records = self
            .db
            .as_ref()
            .context("Хранилище приложения недоступно")?
            .sync_records()?;
        records.extend(
            self.cross_refs
                .as_ref()
                .context("Хранилище параллельных мест недоступно")?
                .sync_records()?,
        );
        records.extend(reading_plan_records()?);
        if let Some(root) = root {
            records.extend(note_records(root)?);
        }
        Ok(records)
    }

    pub(super) fn replace(
        &self,
        root: Option<&Path>,
        key: &Key,
        expected: Option<&Value>,
        target: Option<&Value>,
    ) -> Result<bool> {
        match key.kind {
            Kind::Workspace => {
                ensure!(
                    key.id == "tabs",
                    "Неизвестное состояние рабочего пространства"
                );
                // Kept only so journals created by older builds can be
                // consumed. Workspace tabs are no longer materialized or
                // captured by current builds.
                Ok(true)
            }
            Kind::ReadingPlan => replace_reading_plan(key, expected, target),
            Kind::Note => replace_note(
                root.context("Выберите папку для заметок")?,
                &key.id,
                expected,
                target,
            ),
            Kind::CrossReference => self
                .cross_refs
                .as_ref()
                .context("Хранилище параллельных мест недоступно")?
                .sync_replace(key, expected, target),
            _ => self
                .db
                .as_ref()
                .context("Хранилище приложения недоступно")?
                .sync_replace(key, expected, target),
        }
    }

    pub fn export(&self, parent: &Path, vault: Option<PathBuf>) -> Result<PathBuf> {
        let _operation = self.lock_journal()?;
        let root = vault_root(vault)?;
        let parent = parent.canonicalize()?;
        ensure!(
            !root.as_ref().is_some_and(|root| parent.starts_with(root)),
            "Выберите папку за пределами хранилища заметок"
        );
        let mut records = self.snapshot(root.as_deref())?;

        let temp = Builder::new()
            .prefix(".bibleown-export-")
            .tempdir_in(&parent)?;
        let notes_root = temp.path().join("notes");
        let mut note_keys = Vec::new();
        for (key, value) in &records {
            if key.kind == Kind::Note {
                let path = note_path(&notes_root, &key.id)?;
                write_note(&path, value.as_str().context("Некорректная заметка")?)?;
                note_keys.push(key.clone());
            }
        }
        for key in note_keys {
            records.remove(&key);
        }
        write_json(
            &temp.path().join("bibleown.json"),
            &Export {
                format: "bibleown-user-data".into(),
                version: FORMAT_VERSION,
                records: self::records(records),
                conflicts: Vec::new(),
            },
            true,
        )?;
        let destination = parent.join(format!("BibleOWN-{}", uuid::Uuid::now_v7()));
        fs::rename(temp.path(), &destination)?;
        Ok(destination)
    }

    pub fn import(&self, folder: &Path, vault: Option<PathBuf>) -> Result<()> {
        let _operation = self.lock_journal()?;
        let exported: Export =
            read_json(&folder.join("bibleown.json"))?.context("В папке нет bibleown.json")?;
        ensure!(
            exported.format == "bibleown-user-data" && exported.version == FORMAT_VERSION,
            "Неизвестный формат экспорта"
        );
        let notes = folder.join("notes");
        let mut incoming: Records = exported
            .records
            .into_iter()
            .map(|record| (record.key, record.value))
            .collect();
        if notes.exists() {
            incoming.extend(note_records(
                &vault_root(Some(notes.clone()))?.context("Нет заметок")?,
            )?);
        }
        let root = vault_root(vault)?;
        if incoming.keys().any(|key| key.kind == Kind::Note) && root.is_none() {
            bail!("Укажите папку заметок перед импортом");
        }

        let mut journal: Journal = self.read_journal()?;
        self.bind_vault(&mut journal, root.as_deref())?;
        self.finish_apply(&mut journal, root.as_deref())?;
        let current = self.snapshot(root.as_deref())?;
        journal.capture(&current, root.as_deref())?;
        // Legacy exports contain all competing versions in addition to the
        // displayed snapshot. Preserve their original chronology on import.
        for conflict in exported.conflicts {
            if !conflict.variants.is_empty() {
                incoming.remove(&conflict.key);
            }
            for variant in conflict.variants {
                let revision = super::journal::Revision {
                    id: variant.id,
                    key: conflict.key.clone(),
                    parents: Vec::new(),
                    value: variant.value,
                    edited_ms: None,
                };
                journal.import_variant(revision)?;
            }
        }
        for (key, value) in incoming {
            if current.get(&key) != Some(&value) {
                let mut revision = super::journal::Revision::new(key, Vec::new(), Some(value));
                revision.edited_ms = note_modified_ms(&notes, &revision.key);
                journal.commit(revision)?;
            }
        }
        self.save_journal(&journal)?;
        self.materialize(&mut journal, root.as_deref()).map(|_| ())
    }
}

#[cfg(test)]
mod reading_plan_tests {
    use super::*;
    use app_state::reading_plan::{CompletedReadingDay, PlannedChapter, ReadingPlan};

    struct DataDirGuard;

    impl Drop for DataDirGuard {
        fn drop(&mut self) {
            app_state::paths::set_data_dir_override(None);
        }
    }

    #[test]
    fn note_echo_skips_drive_but_edits_and_refresh_reach_the_client() {
        use crate::sync::{SyncService, Trigger, journal::Journal};
        let _lock = crate::settings::DATA_DIR_LOCK.lock().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        app_state::paths::set_data_dir_override(Some(root.to_owned()));
        let _guard = DataDirGuard;
        let vault = root.join("notes");
        std::fs::create_dir(&vault).unwrap();
        let vault = vault.canonicalize().unwrap();
        let note = vault.join("test.md");
        std::fs::write(&note, "from Drive").unwrap();
        let service = SyncService::new(
            root.join("sync"),
            Some(app_state::db::StateDb::open_at(&root.join("state.db")).unwrap()),
            Some(app_state::user_cross_refs::UserCrossRefs::open(&root.join("refs.db")).unwrap()),
        );
        let mut journal = Journal {
            enabled: true,
            ..Journal::default()
        };
        service.bind_vault(&mut journal, Some(&vault)).unwrap();
        journal
            .capture(&service.snapshot(Some(&vault)).unwrap(), Some(&vault))
            .unwrap();
        journal.outgoing.clear();
        service.save_journal(&journal).unwrap();
        service.publish(&journal).unwrap();
        let run = |trigger| service.run(Some(vault.clone()), trigger);
        // No OAuth client is installed in this fixture. A call to drive()
        // is observable without sending a network request.
        let echo = run(Trigger::LocalEdit).unwrap();
        assert!(!echo.changed && !echo.pending_upload);
        assert!(!service.status().pending_upload);
        assert!(
            run(Trigger::Refresh)
                .err()
                .unwrap()
                .to_string()
                .contains("OAuth")
        );
        assert!(run(Trigger::LocalEdit).is_ok());
        assert!(service.status().error.is_some());
        std::fs::write(&note, "local edit").unwrap();
        // Offline capture must not touch the OAuth client or create a
        // second revision for a duplicate filesystem notification.
        assert!(run(Trigger::SaveOffline).unwrap().pending_upload);
        assert!(service.status().pending_upload);
        assert!(run(Trigger::SaveOffline).unwrap().pending_upload);
        assert_eq!(service.read_journal().unwrap().outgoing.len(), 1);
        assert!(
            run(Trigger::LocalEdit)
                .err()
                .unwrap()
                .to_string()
                .contains("OAuth")
        );
        assert_eq!(service.read_journal().unwrap().outgoing.len(), 1);
        assert!(run(Trigger::LocalEdit).is_err());
        assert_eq!(service.read_journal().unwrap().outgoing.len(), 1);
        assert!(service.status().pending_upload);
        let mut uploaded = service.read_journal().unwrap();
        uploaded.outgoing.clear();
        service.save_journal(&uploaded).unwrap();
        assert!(!service.status().pending_upload);
        assert!(!run(Trigger::LocalEdit).unwrap().pending_upload);
    }

    #[test]
    fn plan_settings_and_completed_days_are_independent_sync_records() {
        let _lock = crate::settings::DATA_DIR_LOCK.lock().unwrap();
        let directory = tempfile::tempdir().unwrap();
        app_state::paths::set_data_dir_override(Some(directory.path().to_path_buf()));
        let _guard = DataDirGuard;
        let mut plan = ReadingPlan::professor_horner("2026-12-01");
        plan.module = Some("RST".to_string());
        plan.completed.insert(
            "2026-12-02".to_string(),
            CompletedReadingDay {
                readings: vec![PlannedChapter {
                    section_id: "torah".to_string(),
                    section_name: "Тора".to_string(),
                    book: 10,
                    chapter: 2,
                }],
            },
        );
        app_state::reading_plan::save(&plan).unwrap();

        let records = reading_plan_records().unwrap();
        let settings_key = Key {
            kind: Kind::ReadingPlan,
            id: "settings".to_string(),
        };
        let day_key = Key {
            kind: Kind::ReadingPlan,
            id: "day:2026-12-02".to_string(),
        };
        assert!(records.contains_key(&settings_key));
        assert!(records.contains_key(&day_key));
        assert!(
            records[&settings_key]["completed"]
                .as_object()
                .unwrap()
                .is_empty()
        );

        let new_day = CompletedReadingDay {
            readings: vec![PlannedChapter {
                section_id: "torah".to_string(),
                section_name: "Тора".to_string(),
                book: 10,
                chapter: 3,
            }],
        };
        let new_day_key = Key {
            kind: Kind::ReadingPlan,
            id: "day:2026-12-03".to_string(),
        };
        assert!(
            replace_reading_plan(
                &new_day_key,
                None,
                Some(&serde_json::to_value(new_day).unwrap())
            )
            .unwrap()
        );
        let merged =
            app_state::reading_plan::load_at(&app_state::paths::reading_plan_file()).unwrap();
        assert!(merged.completed.contains_key("2026-12-02"));
        assert!(merged.completed.contains_key("2026-12-03"));
    }
}
