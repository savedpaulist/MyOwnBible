use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use app_state::sync_data::{Key, Record, Records};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_ms: Option<u64>,
    pub key: Key,
    pub parents: Vec<Uuid>,
    pub value: Option<Value>,
}

impl Revision {
    pub fn new(key: Key, parents: Vec<Uuid>, value: Option<Value>) -> Self {
        Self {
            id: Uuid::now_v7(),
            edited_ms: None,
            key,
            parents,
            value,
        }
    }

    // Older journals have no explicit edit time. UUIDv7 records when the
    // device captured the revision, independently of Drive delivery order.
    fn freshness(&self) -> (u64, Uuid) {
        let updated = |v: &Value| v.get("updated_at")?.as_u64().filter(|s| *s > 0);
        let timestamp = self
            .edited_ms
            .or_else(|| {
                let value = self.value.as_ref()?;
                updated(value)
                    .into_iter()
                    .chain(
                        value
                            .get("nodes")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(updated),
                    )
                    .max()?
                    .checked_mul(1000)
            })
            .unwrap_or_else(|| (self.id.as_u128() >> 80) as u64);
        (timestamp, self.id)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    revisions: BTreeMap<Uuid, Revision>,
}

impl History {
    pub fn insert(&mut self, revision: Revision) -> Result<()> {
        ensure!(
            !revision.parents.contains(&revision.id),
            "Ревизия ссылается на себя"
        );
        if let Some(existing) = self.revisions.get(&revision.id) {
            ensure!(existing == &revision, "Содержимое ревизии изменилось");
        } else {
            self.revisions.insert(revision.id, revision);
        }
        Ok(())
    }

    pub fn heads(&self) -> Result<BTreeMap<Key, Vec<Uuid>>> {
        let mut heads = BTreeMap::<Key, Vec<Uuid>>::new();
        let mut superseded = BTreeSet::new();
        for revision in self.revisions.values() {
            for parent in &revision.parents {
                let parent = self
                    .revisions
                    .get(parent)
                    .ok_or_else(|| anyhow::anyhow!("Не найдена предыдущая ревизия"))?;
                ensure!(
                    parent.key == revision.key,
                    "Ревизия ссылается на другую запись"
                );
                // Parent links always take precedence over device clocks.
                superseded.insert(parent.id);
            }
        }
        for (id, revision) in &self.revisions {
            if !superseded.contains(id) {
                heads.entry(revision.key.clone()).or_default().push(*id);
            }
        }
        Ok(heads)
    }

    fn value(&self, id: Uuid) -> Option<&Value> {
        self.revisions
            .get(&id)
            .and_then(|revision| revision.value.as_ref())
    }

    fn ancestors(&self, id: Uuid) -> BTreeSet<Uuid> {
        let mut result = BTreeSet::new();
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            if result.insert(id)
                && let Some(revision) = self.revisions.get(&id)
            {
                pending.extend(revision.parents.iter().copied());
            }
        }
        result
    }

    // The outer Option indicates whether automatic merge is safe. The inner
    // Option contains the merged value, including deletion.
    fn merge(&self, heads: &[Uuid]) -> Option<Option<Value>> {
        let (first, rest) = heads.split_first()?;
        let key = &self.revisions.get(first)?.key;
        // Workspace synchronization was removed. Treat every legacy tabs
        // revision as deleted, regardless of how many old device heads are
        // still present in the journal.
        if key.kind == app_state::sync_data::Kind::Workspace && key.id == "tabs" {
            return Some(None);
        }
        let first_value = self.value(*first);
        if rest.iter().all(|id| self.value(*id) == first_value) {
            return Some(first_value.cloned());
        }

        let mut common = self.ancestors(*first);
        for id in rest {
            let ancestors = self.ancestors(*id);
            common.retain(|ancestor| ancestors.contains(ancestor));
        }
        let mut superseded = BTreeSet::new();
        for id in &common {
            if let Some(revision) = self.revisions.get(id) {
                superseded.extend(revision.parents.iter().copied());
            }
        }
        common.retain(|id| !superseded.contains(id));
        if common.len() != 1 {
            return None;
        }
        let base = self.value(*common.first()?)?.as_object()?;
        let mut result = base.clone();
        for id in heads {
            let version = self.value(*id)?.as_object()?;
            for (field, value) in version {
                if field == "updated_at" {
                    if value.as_i64() > result.get(field).and_then(Value::as_i64) {
                        result.insert(field.clone(), value.clone());
                    }
                    continue;
                }
                if base.get(field) == Some(value) {
                    continue;
                }
                if result.get(field) != base.get(field) && result.get(field) != Some(value) {
                    return None;
                }
                result.insert(field.clone(), value.clone());
            }
        }
        Some(Some(Value::Object(result)))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Materialized {
    pub key: Key,
    pub value: Option<Value>,
    pub parents: Vec<Uuid>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Apply {
    pub previous: Option<Value>,
    pub next: Materialized,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Batch {
    pub version: u32,
    pub revisions: Vec<Revision>,
}

#[derive(Serialize, Deserialize)]
pub struct Upload {
    pub drive_id: String,
    pub batch: Batch,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Journal {
    pub enabled: bool,
    pub client_id: Option<String>,
    pub account: Option<String>,
    pub cursor: Option<String>,
    pub vault: Option<std::path::PathBuf>,
    pub history: History,
    pub applied: Vec<Materialized>,
    pub outgoing: Vec<Revision>,
    pub upload: Option<Upload>,
    pub apply: Vec<Apply>,
    pub last_success: Option<u64>,
}

impl Journal {
    pub(super) fn has_pending_upload(&self) -> bool {
        self.upload.is_some() || !self.outgoing.is_empty()
    }

    pub fn import_variant(&mut self, original: Revision) -> Result<()> {
        if self.history.revisions.contains_key(&original.id) {
            return Ok(());
        }
        // The export omits parent links. Reusing the original ID would
        // collide with the full revision when Drive is next downloaded.
        let timestamp = original.freshness().0;
        let mut revision = Revision::new(original.key, Vec::new(), original.value);
        revision.edited_ms = Some(timestamp);
        self.commit(revision)
    }

    // Persist one decision for all devices, including older clients. Keep the
    // edit time so resolving a conflict never outranks a later offline edit.
    pub fn resolve_heads(&mut self, heads: &mut Vec<Uuid>) -> Result<Option<Value>> {
        if let Some(value) = self.history.merge(heads) {
            return Ok(value);
        }
        let newest = heads
            .iter()
            .map(|id| &self.history.revisions[id])
            .max_by_key(|revision| revision.freshness())
            .ok_or_else(|| anyhow::anyhow!("Нет ревизий для синхронизации"))?;
        let value = newest.value.clone();
        let mut resolution = Revision::new(newest.key.clone(), heads.clone(), value.clone());
        resolution.edited_ms = Some(newest.freshness().0);
        let id = resolution.id;
        self.commit(resolution)?;
        *heads = vec![id];
        Ok(value)
    }

    pub fn materialized(&self, key: &Key) -> Option<&Materialized> {
        self.applied
            .binary_search_by(|item| item.key.cmp(key))
            .ok()
            .map(|index| &self.applied[index])
    }

    pub fn set_materialized(&mut self, item: Materialized) {
        match self
            .applied
            .binary_search_by(|existing| existing.key.cmp(&item.key))
        {
            Ok(index) => self.applied[index] = item,
            Err(index) => self.applied.insert(index, item),
        }
    }

    pub fn commit(&mut self, revision: Revision) -> Result<()> {
        self.history.insert(revision.clone())?;
        self.outgoing.push(revision);
        Ok(())
    }

    pub fn capture(&mut self, current: &Records, root: Option<&std::path::Path>) -> Result<()> {
        let keys: BTreeSet<_> = current
            .keys()
            .chain(self.applied.iter().map(|record| &record.key))
            .cloned()
            .collect();
        for key in keys {
            if key.kind == app_state::sync_data::Kind::Note && root.is_none() {
                continue;
            }
            let previous = self.materialized(&key);
            let value = current.get(&key);
            if previous.and_then(|it| it.value.as_ref()) == value {
                continue;
            }
            let parents = previous.map(|it| it.parents.clone()).unwrap_or_default();
            let mut revision = Revision::new(key.clone(), parents, value.cloned());
            if let Some(root) = root
                && value.is_some()
            {
                revision.edited_ms = super::files::note_modified_ms(root, &key);
            }
            let id = revision.id;
            self.commit(revision)?;
            self.set_materialized(Materialized {
                key,
                value: value.cloned(),
                parents: vec![id],
            });
        }
        Ok(())
    }
}

pub fn records(values: Records) -> Vec<Record> {
    values
        .into_iter()
        .map(|(key, value)| Record { key, value })
        .collect()
}

#[cfg(test)]
mod tests {
    use app_state::sync_data::{Key, Kind};

    use super::*;

    fn branch(key: &Key, id: u128, value: Option<Value>) -> Revision {
        Revision {
            key: key.clone(),
            id: Uuid::from_u128((id << 80) | 0x7000_0000_0000_0000_0000),
            value,
            parents: vec![],
            edited_ms: None,
        }
    }

    #[test]
    fn newest_edit_wins_even_if_older_record_syncs_last() {
        let key = Key {
            kind: Kind::VerseComment,
            id: "1".into(),
        };
        let old = branch(
            &key,
            30000,
            Some(serde_json::json!({"body":"old","updated_at":10})),
        );
        let new = branch(
            &key,
            20000,
            Some(serde_json::json!({"body":"new","updated_at":20})),
        );
        for pair in [[old.clone(), new.clone()], [new.clone(), old.clone()]] {
            let mut journal = Journal::default();
            for entry in pair {
                journal.history.insert(entry).unwrap();
            }
            let mut heads = journal.history.heads().unwrap().remove(&key).unwrap();
            assert_eq!(journal.resolve_heads(&mut heads).unwrap(), new.value);
            assert_eq!(journal.outgoing.len(), 1);
            assert_eq!(journal.outgoing[0].parents.len(), 2);
            assert_eq!(journal.history.heads().unwrap()[&key], heads);
            assert_eq!(journal.resolve_heads(&mut heads).unwrap(), new.value);
            assert_eq!(journal.outgoing.len(), 1);
        }
    }

    #[test]
    fn legacy_note_deletion_and_later_offline_edit_converge() {
        let key = Key {
            kind: Kind::Note,
            id: "test.md".into(),
        };
        let mut journal = Journal::default();
        let old = branch(&key, 10, Some(Value::from("old")));
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("edited_ms"));
        journal
            .history
            .insert(serde_json::from_str(&json).unwrap())
            .unwrap();
        journal.history.insert(branch(&key, 20, None)).unwrap();
        let mut heads = journal.history.heads().unwrap().remove(&key).unwrap();
        assert_eq!(journal.resolve_heads(&mut heads).unwrap(), None);
        let later = branch(&key, 30, Some(Value::from("new")));
        journal.history.insert(later.clone()).unwrap();
        let mut heads = journal.history.heads().unwrap().remove(&key).unwrap();
        assert_eq!(journal.resolve_heads(&mut heads).unwrap(), later.value);
    }

    #[test]
    fn file_modification_time_beats_capture_order() {
        let dir = tempfile::tempdir().unwrap();
        let key = Key {
            kind: Kind::Note,
            id: "test.md".into(),
        };
        let file = std::fs::File::create(dir.path().join(&key.id)).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(10))
            .unwrap();
        let mut journal = Journal::default();
        journal
            .capture(
                &Records::from([(key.clone(), Value::from("old"))]),
                Some(dir.path()),
            )
            .unwrap();
        let newer = branch(&key, 20000, Some(Value::from("new")));
        journal.history.insert(newer.clone()).unwrap();
        let mut heads = journal.history.heads().unwrap().remove(&key).unwrap();
        assert_eq!(journal.resolve_heads(&mut heads).unwrap(), newer.value);
    }

    #[test]
    fn existing_note_conflict_is_applied_once_across_restarts() {
        let storage = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let service = super::super::SyncService::new(storage.path().to_owned(), None, None);
        let key = Key {
            kind: Kind::Note,
            id: "memo.md".into(),
        };
        let path = vault.path().join(&key.id);
        std::fs::write(&path, "local").unwrap();
        let mut journal = Journal::default();
        let old = branch(&key, 10, Some(Value::from("local")));
        journal.set_materialized(Materialized {
            key: key.clone(),
            value: old.value.clone(),
            parents: vec![old.id],
        });
        journal.history.insert(old).unwrap();
        journal
            .history
            .insert(branch(&key, 20, Some(Value::from("remote"))))
            .unwrap();
        service.save_journal(&journal).unwrap();
        let mut loaded = service.read_journal().unwrap();
        assert!(
            service
                .materialize(&mut loaded, Some(vault.path()))
                .unwrap()
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "remote");
        let mut restored = service.read_journal().unwrap();
        assert!(
            !service
                .materialize(&mut restored, Some(vault.path()))
                .unwrap()
        );
        assert_eq!(restored.outgoing.len(), 1);
        assert!(restored.apply.is_empty());
    }

    #[test]
    fn independent_changes_keep_both_fields() {
        let key = Key {
            kind: Kind::Tag,
            id: "theme".into(),
        };
        let mut journal = Journal::default();
        let base = branch(&key, 10, Some(serde_json::json!({"color":1,"verses":[]})));
        let mut a = branch(&key, 20, Some(serde_json::json!({"color":2,"verses":[]})));
        let mut b = branch(&key, 30, Some(serde_json::json!({"color":1,"verses":[1]})));
        a.parents.push(base.id);
        b.parents.push(base.id);
        for item in [base, a, b] {
            journal.history.insert(item).unwrap();
        }
        let mut heads = journal.history.heads().unwrap().remove(&key).unwrap();
        assert_eq!(
            journal.resolve_heads(&mut heads).unwrap(),
            Some(serde_json::json!({"color":2,"verses":[1]}))
        );
    }

    #[test]
    fn legacy_workspace_revisions_are_ignored_as_deleted() {
        let key = Key {
            kind: Kind::Workspace,
            id: "tabs".into(),
        };
        let revision = Revision::new(
            key,
            Vec::new(),
            Some(serde_json::json!({"v": 1, "center": {}})),
        );
        let head = revision.id;
        let mut history = History::default();
        history.insert(revision).unwrap();

        assert_eq!(history.merge(&[head]), Some(None));
    }
}
