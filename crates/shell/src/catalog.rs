//! Read-only module queries. Locks stay local to each request.
use crate::AppServices;
use anyhow::Result;
use bible_domain::{
    ids::{BookNumber, ModuleId, VerseRef},
    ports::{ModuleCatalog, ModuleKind, ModuleMeta, RawVerse, VerseSource},
};
use std::sync::atomic::{AtomicBool, Ordering};
impl ModuleCatalog for AppServices {
    fn module(&self, id: &ModuleId) -> Option<ModuleMeta> {
        self.registry.module(id)
    }
    fn modules(&self) -> Vec<ModuleMeta> {
        self.registry.modules()
    }
}
impl VerseSource for AppServices {
    fn chapter(&self, module: &ModuleId, book: BookNumber, chapter: u16) -> Result<Vec<RawVerse>> {
        self.registry.chapter(module, book, chapter)
    }
    fn verse_range(&self, module: &ModuleId, reference: &VerseRef) -> Result<String> {
        self.registry.verse_range(module, reference)
    }
}
impl AppServices {
    pub fn books_of(&self, id: &ModuleId) -> Vec<mybible::BookEntry> {
        self.registry.lock().books_of(id)
    }
    pub fn commentary_entries(&self, id: &ModuleId) -> Vec<mybible::CommentaryEntry> {
        self.registry.lock().commentary_entries(id)
    }
    pub fn verse_index(&self, id: &ModuleId, book: BookNumber) -> Result<Vec<(u16, u16)>> {
        self.registry.verse_index(id, book)
    }
    pub fn chapter_count_of(&self, id: &ModuleId, book: BookNumber) -> u16 {
        self.registry.lock().chapter_count_of(id, book)
    }
    pub fn verse_count_of(&self, id: &ModuleId, book: BookNumber, chapter: u16) -> u16 {
        self.registry.lock().verse_count_of(id, book, chapter)
    }
    pub fn verse_numbers_of(&self, id: &ModuleId, book: BookNumber, chapter: u16) -> Vec<u16> {
        self.registry.lock().verse_numbers_of(id, book, chapter)
    }
    pub fn modules_dir(&self) -> std::path::PathBuf {
        self.registry.modules_dir()
    }
    pub fn refresh_modules(
        &self,
        watcher: &mut crate::search::ModuleWatcher,
        initial: bool,
    ) -> bool {
        let changed = watcher.poll(&self.registry).unwrap_or_else(|error| {
            log::debug!("module scan unavailable: {error:#}");
            false
        });
        if initial || changed {
            crate::search::warm_indexes(self);
        }
        changed
    }
    pub fn dictionaries(&self) -> Vec<ModuleMeta> {
        self.modules()
            .into_iter()
            .filter(|m| {
                matches!(
                    m.kind,
                    ModuleKind::GeneralDictionary | ModuleKind::StrongsDictionary
                )
            })
            .collect()
    }
    pub fn dictionary_topics(
        &self,
        modules: Vec<ModuleMeta>,
        query: String,
        include_body: bool,
        flag: &AtomicBool,
    ) -> (Vec<Topic>, Vec<String>) {
        let mut results = Vec::new();
        let mut errors = Vec::new();
        for module in modules {
            if flag.load(Ordering::Relaxed) {
                break;
            }
            match self
                .registry
                .search_dictionary_topics(&module, &query, include_body, || {
                    flag.load(Ordering::Relaxed)
                }) {
                Ok(topics) => results.extend(topics.into_iter().map(|title| Topic {
                    module: module.id.clone(),
                    title,
                })),
                Err(error) => {
                    log::warn!("dictionary search in {}: {error:#}", module.id);
                    errors.push(module.id.to_string());
                }
            }
        }
        (results, errors)
    }
}
#[derive(Clone)]
pub struct Topic {
    pub module: ModuleId,
    pub title: String,
}
