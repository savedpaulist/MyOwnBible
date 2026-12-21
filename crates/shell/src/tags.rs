//! Сценарии тегов стихов (этап 21 polish-plan.md).
//!
//! Теги модуль-независимы (как цепочки): ставятся на каноническое место
//! и видны в любом переводе. Чтение грузит книгу целиком — маркеры
//! собираются одним проходом `book_tag_marks` (детали тегов только для
//! помеченных стихов, их немного).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::Result;
use bible_domain::ids::{BookNumber, VerseRef};
use bible_domain::ports::TagStore;
use bible_domain::tags::Tag;

use crate::services::AppServices;

fn store(services: &AppServices) -> Result<&Arc<dyn TagStore>> {
    services
        .tags
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("tags store is unavailable"))
}

/// Все теги по алфавиту. Ошибки — в лог и пустой список (пикер и
/// менюшка не должны падать из-за хранилища).
pub fn list_tags(services: &AppServices) -> Vec<Tag> {
    services
        .tags
        .as_ref()
        .map(|store| {
            store.list().unwrap_or_else(|error| {
                log::warn!("list tags failed: {error:#}");
                Vec::new()
            })
        })
        .unwrap_or_default()
}

/// Число стихов по каждому тегу (список в менюшке).
pub fn tag_verse_counts(services: &AppServices) -> HashMap<i64, i64> {
    services
        .tags
        .as_ref()
        .map(|store| {
            store.verse_counts().unwrap_or_else(|error| {
                log::warn!("tag verse counts failed: {error:#}");
                HashMap::new()
            })
        })
        .unwrap_or_default()
}

/// Создать тег (или обновить цвет существующего с тем же именем).
pub fn create_tag(services: &AppServices, name: &str, color: &str) -> Result<Tag> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "tag name is empty");
    store(services)?.create(name, color)
}

pub fn rename_tag(services: &AppServices, id: i64, name: &str) -> Result<()> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "tag name is empty");
    store(services)?.rename(id, name)
}

pub fn set_tag_color(services: &AppServices, id: i64, color: &str) -> Result<()> {
    store(services)?.set_color(id, color)
}

pub fn delete_tag(services: &AppServices, id: i64) -> Result<()> {
    store(services)?.delete(id)
}

/// Теги конкретного стиха (чипы пикера).
pub fn tags_of_verse(services: &AppServices, reference: &VerseRef) -> Vec<Tag> {
    services
        .tags
        .as_ref()
        .map(|store| {
            store.tags_of_verse(reference).unwrap_or_else(|error| {
                log::warn!("tags of verse failed: {error:#}");
                Vec::new()
            })
        })
        .unwrap_or_default()
}

/// Тогл тега на стихе. Возвращает новое состояние: true = тег стоит.
pub fn toggle_verse_tag(services: &AppServices, tag_id: i64, reference: &VerseRef) -> Result<bool> {
    let store = store(services)?;
    let selected = store
        .tags_of_verse(reference)?
        .iter()
        .any(|tag| tag.id == tag_id);
    if selected {
        store.remove_verse(tag_id, reference)?;
        Ok(false)
    } else {
        store.add_verse(tag_id, reference)?;
        Ok(true)
    }
}

/// Applies one tag uniformly to a consecutive selection. A range is expanded
/// here rather than stored as a range because the MyBible tag schema records
/// one canonical verse per row.
pub fn set_tag_for_verses(
    services: &AppServices,
    tag_id: i64,
    references: &[VerseRef],
    selected: bool,
) -> Result<()> {
    let store = store(services)?;
    for reference in references {
        if selected {
            store.add_verse(tag_id, reference)?;
        } else {
            store.remove_verse(tag_id, reference)?;
        }
    }
    Ok(())
}

/// Все места с тегом, по канону (список стихов тега в менюшке).
pub fn verses_of_tag(services: &AppServices, tag_id: i64) -> Vec<VerseRef> {
    services
        .tags
        .as_ref()
        .map(|store| {
            store.verses_of_tag(tag_id).unwrap_or_else(|error| {
                log::warn!("verses of tag failed: {error:#}");
                Vec::new()
            })
        })
        .unwrap_or_default()
}

/// Consecutive tagged verses are presented as one canonical range.
pub fn grouped_verses_of_tag(services: &AppServices, tag_id: i64) -> Vec<VerseRef> {
    coalesce_verse_ranges(verses_of_tag(services, tag_id))
}

pub fn coalesce_verse_ranges(mut verses: Vec<VerseRef>) -> Vec<VerseRef> {
    verses.sort_by_key(|reference| (reference.book, reference.chapter, reference.verse));
    let mut grouped: Vec<VerseRef> = Vec::new();
    for reference in verses {
        if let Some(last) = grouped.last_mut() {
            let last_end = last.end_verse.unwrap_or(last.verse);
            if last.book == reference.book
                && last.chapter == reference.chapter
                && reference.verse == last_end.saturating_add(1)
            {
                last.end_verse = Some(reference.verse);
                continue;
            }
        }
        grouped.push(VerseRef::single(
            reference.book,
            reference.chapter,
            reference.verse,
        ));
    }
    grouped
}

#[cfg(test)]
mod range_tests {
    use super::*;

    #[test]
    fn adjacent_tagged_verses_render_as_one_range() {
        let book = BookNumber(520);
        let grouped = coalesce_verse_ranges(vec![
            VerseRef::single(book, 6, 4),
            VerseRef::single(book, 6, 2),
            VerseRef::single(book, 6, 6),
            VerseRef::single(book, 6, 3),
            VerseRef::single(book, 6, 5),
        ]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].verse, 2);
        assert_eq!(grouped[0].end_verse, Some(6));
    }
}

/// Маркеры тегов книги для чтения: (глава, стих) → теги (для цветных
/// точек в строке стиха). Книга грузится целиком — один запрос мест
/// плюс детали только помеченных стихов.
pub fn book_tag_marks(services: &AppServices, book: BookNumber) -> BTreeMap<(u16, u16), Vec<Tag>> {
    let mut marks: BTreeMap<(u16, u16), Vec<Tag>> = BTreeMap::new();
    let Some(store) = services.tags.as_ref() else {
        return marks;
    };
    let places = store
        .verses_with_tags_in_book(book)
        .unwrap_or_else(|error| {
            log::warn!("verses with tags in book {} failed: {error:#}", book.0);
            Vec::new()
        });
    for place in places {
        let tags = store.tags_of_verse(&place).unwrap_or_else(|error| {
            log::warn!("tags of verse failed: {error:#}");
            Vec::new()
        });
        if !tags.is_empty() {
            marks.insert((place.chapter, place.verse), tags);
        }
    }
    marks
}

pub fn common_tags(services: &AppServices, verses: &[VerseRef]) -> std::collections::HashSet<i64> {
    let mut rows = verses.iter().map(|reference| {
        tags_of_verse(services, reference)
            .into_iter()
            .map(|tag| tag.id)
            .collect::<std::collections::HashSet<_>>()
    });
    let mut common = rows.next().unwrap_or_default();
    for tags in rows {
        common.retain(|id| tags.contains(id));
        if common.is_empty() {
            break;
        }
    }
    common
}
