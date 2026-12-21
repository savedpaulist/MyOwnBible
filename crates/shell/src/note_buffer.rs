//! Optimistic writes and filesystem changes for both note editors.
use crate::notes::{self, IndexEvent, NotesHandle};

#[derive(Default)]
pub struct Buffer {
    pub dirty: bool,
    pub external_conflict: bool,
    saved_body: String,
    saving: bool,
    ignore_next_update: bool,
}
pub struct Write {
    path: String,
    body: String,
    expected: String,
    force: bool,
}
impl Write {
    pub fn run(self, index: &NotesHandle) -> anyhow::Result<Option<String>> {
        if self.force {
            notes::save_note(index, &self.path, &self.body)?;
        } else if !notes::save_note_if_current(index, &self.path, &self.expected, &self.body)? {
            return Ok(None);
        }
        Ok(Some(self.body))
    }
}
impl Buffer {
    pub fn new(saved_body: String) -> Self {
        Self {
            saved_body,
            ..Self::default()
        }
    }
    pub fn begin(&mut self, path: &str, body: &str, force: bool) -> Option<Write> {
        if self.saving || (!force && (!self.dirty || self.external_conflict)) {
            return None;
        }
        self.saving = true;
        self.ignore_next_update = true;
        Some(Write {
            path: path.to_owned(),
            body: body.to_owned(),
            expected: self.saved_body.clone(),
            force,
        })
    }
    pub fn finish(
        &mut self,
        result: anyhow::Result<Option<String>>,
        current: &str,
    ) -> anyhow::Result<bool> {
        self.saving = false;
        if !matches!(result, Ok(Some(_))) {
            self.ignore_next_update = false;
        }
        if let Some(body) = result? {
            self.saved_body = body;
            self.dirty = current != self.saved_body;
            Ok(self.dirty)
        } else {
            self.external_conflict = true;
            Ok(false)
        }
    }
    pub fn should_reload(&mut self, event: &IndexEvent, path: &str) -> bool {
        let (paths, deleted) = match event {
            IndexEvent::Updated { relpaths } => (relpaths, false),
            IndexEvent::Deleted { relpaths } => (relpaths, true),
        };
        if !paths.iter().any(|p| p == path) {
            return false;
        }
        if std::mem::take(&mut self.ignore_next_update) && !deleted {
            return false;
        }
        if deleted || self.dirty {
            self.external_conflict = true;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_during_save_are_retried_and_conflicts_require_confirmation() {
        let mut buf = Buffer::new("one".into());
        buf.dirty = true;
        assert!(buf.begin("a", "two", false).is_some());
        assert!(buf.begin("a", "three", false).is_none());
        assert!(buf.finish(Ok(Some("two".into())), "three").unwrap());
        assert!(buf.begin("a", "three", false).is_some());
        assert!(!buf.finish(Ok(None), "three").unwrap());
        assert!(buf.begin("a", "three", false).is_none());
        assert!(buf.begin("a", "three", true).is_some());
    }
    #[test]
    fn deletion_is_never_an_acknowledgement() {
        let mut buf = Buffer::default();
        buf.dirty = true;
        buf.begin("a", "body", false).unwrap();
        assert!(!buf.should_reload(
            &IndexEvent::Deleted {
                relpaths: vec!["a".into()]
            },
            "a"
        ));
        assert!(buf.external_conflict);
    }
}
