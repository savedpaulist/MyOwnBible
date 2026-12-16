//! Application boundary for study questions.
//!
//! The presentation layer works with these use cases and never receives a
//! database handle. SQLite remains an implementation detail of `app_state`.

use anyhow::{Context as _, Result};

use crate::services::AppServices;

pub use app_state::questions::{Question, QuestionSummary, QuestionVerse};

fn database(services: &AppServices) -> Result<&app_state::db::StateDb> {
    services
        .state_db
        .as_deref()
        .context("База вопросов недоступна.")
}

pub fn available(services: &AppServices) -> bool {
    services.state_db.is_some()
}

pub fn list(services: &AppServices) -> Result<Vec<QuestionSummary>> {
    database(services)?.questions()
}

pub fn search(services: &AppServices, query: &str) -> Result<Vec<QuestionSummary>> {
    let words = bible_domain::normalize::normalize(query)
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut found = Vec::new();
    for summary in list(services)? {
        if words.is_empty() {
            found.push(summary);
            continue;
        }
        let Some(question) = get(services, &summary.id)? else {
            continue;
        };
        let text = bible_domain::normalize::normalize(&format!(
            "{} {} {}",
            summary.question,
            question.answer,
            question
                .links
                .iter()
                .map(|link| link.comment.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        ));
        if words.iter().all(|word| text.contains(word)) {
            found.push(summary);
        }
    }
    Ok(found)
}

pub fn attach_verses(
    services: &AppServices,
    id: &str,
    module: bible_domain::ids::ModuleId,
    reference: bible_domain::ids::VerseRef,
) -> Result<()> {
    let mut question = get(services, id)?.context("Вопрос удалён")?;
    for verse in reference.verse..=reference.end_verse.unwrap_or(reference.verse) {
        let reference =
            bible_domain::ids::VerseRef::single(reference.book, reference.chapter, verse);
        if !question
            .links
            .iter()
            .any(|link| link.module == module && link.reference == reference)
        {
            question.links.push(QuestionVerse {
                module: module.clone(),
                reference,
                comment: String::new(),
            });
        }
    }
    save_if_current(
        services,
        id,
        &question.summary.question,
        &question.answer,
        question.answered_at,
        &question.links,
        Some(&question.version),
    )
}

pub fn marks(
    services: &AppServices,
    book: bible_domain::ids::BookNumber,
) -> std::collections::BTreeSet<(u16, u16)> {
    database(services)
        .and_then(|database| database.question_marks(book))
        .unwrap_or_else(|error| {
            log::warn!("question marks for book {} failed: {error:#}", book.0);
            Default::default()
        })
}

pub fn get(services: &AppServices, id: &str) -> Result<Option<Question>> {
    database(services)?.question(id)
}

pub fn delete(services: &AppServices, id: &str) -> Result<bool> {
    database(services)?.delete_question(id)
}

pub fn save_if_current(
    services: &AppServices,
    id: &str,
    question: &str,
    answer: &str,
    answered_at: Option<i64>,
    links: &[QuestionVerse],
    previous: Option<&serde_json::Value>,
) -> Result<()> {
    database(services)?.save_question_if_current(id, question, answer, answered_at, links, previous)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bible_domain::ids::{BookNumber, ModuleId, VerseRef};
    use parking_lot::{Mutex, RwLock};
    use std::{collections::HashSet, sync::Arc};

    #[test]
    fn attach_range_preserves_answer_and_deduplicates_links_and_searches_comments() {
        let directory = tempfile::tempdir().unwrap();
        let services = AppServices {
            settings: RwLock::new(app_state::settings::Settings::default()),
            registry: mybible::SharedRegistry::new(mybible::ModuleRegistry::scan(directory.path())),
            current_location: Arc::new(Mutex::new(None)),
            state_db: Some(app_state::db::StateDb::in_memory().unwrap()),
            user_cross_refs: None,
            annotations: None,
            chains: None,
            tags: None,
            search_index: Default::default(),
            index_building: Arc::new(Mutex::new(HashSet::new())),
            notes: RwLock::new(None),
            _notes_watcher: Mutex::new(None),
        };
        let first = QuestionVerse {
            module: ModuleId("T".into()),
            reference: VerseRef::single(BookNumber(500), 3, 16),
            comment: "Редкое пояснение".into(),
        };
        save_if_current(
            &services,
            "q",
            "Вопрос о любви",
            "Сохранить ответ",
            Some(100),
            &[first],
            None,
        )
        .unwrap();
        let range = VerseRef {
            book: BookNumber(500),
            chapter: 3,
            verse: 16,
            end_verse: Some(18),
        };
        attach_verses(&services, "q", ModuleId("T".into()), range).unwrap();
        attach_verses(&services, "q", ModuleId("T".into()), range).unwrap();
        let saved = get(&services, "q").unwrap().unwrap();
        assert_eq!(saved.links.len(), 3);
        assert_eq!(saved.links[0].comment, "Редкое пояснение");
        assert_eq!(saved.answer, "Сохранить ответ");
        assert_eq!(saved.answered_at, Some(100));
        assert_eq!(search(&services, "редкое пояс").unwrap().len(), 1);
        assert_eq!(search(&services, "сохранить ответ").unwrap().len(), 1);
        assert!(search(&services, "нет совпадений").unwrap().is_empty());
    }
}
