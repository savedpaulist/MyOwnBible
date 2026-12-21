//! Сценарии справочных текстов (architecture.md §5.3, таблица портов):
//! статья словаря, комментарий к главе, параллельные ссылки к стиху.
//!
//! Все выдают ViewModel с деревом `ContentBlock` (§3.7) — UI только
//! рисует и не видит сырой HTML MyBible.

use bible_domain::content::{ContentBlock, ContentInline, TextMarks};
use bible_domain::ids::ModuleId;
use bible_domain::link::LinkTarget;

use crate::services::{AppServices, CurrentLocation};

/// Статья словаря для DictionaryTextView.
#[derive(Debug, Clone)]
pub struct ArticleViewModel {
    pub module: ModuleId,
    pub topic: String,
    pub blocks: Vec<ContentBlock>,
}

/// Сценарий «открыть статью словаря». None — темы нет в модуле.
pub fn open_dictionary_article(
    services: &AppServices,
    module: &ModuleId,
    topic: &str,
) -> Option<ArticleViewModel> {
    let raw = services.registry.lock().dictionary_entry(module, topic)?;
    let blocks = parse_module_html(&raw, module);
    Some(ArticleViewModel {
        module: module.clone(),
        topic: topic.to_string(),
        blocks,
    })
}

/// Разбор разметки MyBible в дерево содержимого — для мест, где сырой
/// текст приходит не из `dictionary_entry` (например, strong_entry
/// в карточке слова). UI вызывает только это, `mybible` напрямую не трогает.
pub fn parse_module_html(raw: &str, module: &ModuleId) -> Vec<ContentBlock> {
    mybible::html::parse_article(raw, module)
}

/// Готовый справочный текст: комментарий к главе / ссылки к стиху.
#[derive(Debug, Clone)]
pub struct ReferenceViewModel {
    pub title: String,
    pub blocks: Vec<ContentBlock>,
}

impl ReferenceViewModel {
    fn plain(title: String, body: &str) -> Self {
        Self {
            title,
            blocks: vec![ContentBlock::Paragraph(vec![ContentInline::Text {
                text: body.to_string(),
                marks: TextMarks::default(),
            }])],
        }
    }
}

/// Комментарий модуля к главе из текущего места чтения.
pub fn open_commentary(
    services: &AppServices,
    module: &ModuleId,
    label: &str,
    location: &CurrentLocation,
) -> ReferenceViewModel {
    open_commentary_range(services, module, label, location, None)
}

pub fn open_commentary_range(
    services: &AppServices,
    module: &ModuleId,
    label: &str,
    location: &CurrentLocation,
    requested: Option<(u16, u16)>,
) -> ReferenceViewModel {
    let mut title = format!("{label} — {} {}", location.book_title, location.chapter);
    if let Some((first, last)) = requested {
        title.push_str(&format!(":{first}"));
        if last > first {
            title.push_str(&format!("–{last}"));
        }
    }
    let rows =
        services
            .registry
            .lock()
            .commentary_for_chapter(module, location.book, location.chapter);
    let mut blocks = Vec::new();
    for (verse_from, verse_to, raw) in &rows {
        if requested.is_some_and(|(first, last)| {
            *verse_from != 0 && (*verse_from > last || (*verse_to).max(*verse_from) < first)
        }) {
            continue;
        }
        let anchor = if *verse_to > *verse_from {
            format!("{verse_from}–{verse_to}")
        } else {
            verse_from.to_string()
        };
        blocks.push(ContentBlock::Paragraph(vec![ContentInline::Text {
            text: anchor,
            marks: TextMarks {
                bold: true,
                ..Default::default()
            },
        }]));
        blocks.extend(mybible::html::parse_article(raw, module));
    }
    if blocks.is_empty() {
        return ReferenceViewModel::plain(title, "Нет комментария к этому месту.");
    }
    ReferenceViewModel { title, blocks }
}

/// Параллельные ссылки к стиху из текущего места чтения.
/// Имена целевых книг — из активного перевода (location.module).
pub fn open_cross_references(
    services: &AppServices,
    module: &ModuleId,
    label: &str,
    location: &CurrentLocation,
) -> ReferenceViewModel {
    let title = format!(
        "{label} — {} {}:{}",
        location.book_title, location.chapter, location.verse
    );
    let Some(group) = crate::verse_context::module_cross_refs(services, location)
        .into_iter()
        .find(|group| &group.module == module)
    else {
        return ReferenceViewModel::plain(title, "Нет параллельных мест для этого стиха.");
    };
    let items = group
        .targets
        .into_iter()
        .map(|target| {
            vec![
                ContentInline::Link {
                    target: LinkTarget::Bible(target.reference),
                    label: target.label,
                },
                ContentInline::Text {
                    text: format!(" ({})", target.votes),
                    marks: TextMarks {
                        small: true,
                        ..Default::default()
                    },
                },
            ]
        })
        .collect();
    ReferenceViewModel {
        title,
        blocks: vec![ContentBlock::List {
            ordered: false,
            items,
        }],
    }
}

pub fn commentary_range(entry: &mybible::CommentaryEntry) -> String {
    if entry.chapter_to != entry.chapter_from {
        format!(
            "{}:{}–{}:{}",
            entry.chapter_from, entry.verse_from, entry.chapter_to, entry.verse_to
        )
    } else if entry.verse_to != entry.verse_from {
        format!(
            "{}:{}–{}",
            entry.chapter_from, entry.verse_from, entry.verse_to
        )
    } else {
        format!("{}:{}", entry.chapter_from, entry.verse_from)
    }
}
