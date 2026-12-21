//! Bridge semantic verse groups to the existing catalog and navigation.
use crate::{
    search::{SearchHit, SearchResultsViewModel},
    services::AppServices,
};
pub use ai_search::{Download, SIZE, URL, installed, loaded, progress, start};
use anyhow::Result;
use bible_domain::{
    ids::{BookNumber, ModuleId, VerseRef},
    ports::{ModuleCatalog, ModuleKind},
    search::Corpus,
};
use std::collections::BTreeSet;

pub fn run(
    services: &AppServices,
    query: &str,
    corpus: Corpus,
    excluded: &BTreeSet<ModuleId>,
    books: &BTreeSet<BookNumber>,
) -> Result<SearchResultsViewModel> {
    let dir = services.settings().modules_dir.clone();
    let ranked = ai_search::search(&dir, query)?;
    let numbering = ai_search::numbering(&dir)?;
    render(services, query, corpus, excluded, books, &numbering, ranked)
}

fn render(
    services: &AppServices,
    query: &str,
    corpus: Corpus,
    excluded: &BTreeSet<ModuleId>,
    books: &BTreeSet<BookNumber>,
    numbering: &ai_search::Numbering,
    ranked: Vec<ai_search::Hit>,
) -> Result<SearchResultsViewModel> {
    let modules: Vec<_> = services
        .registry
        .modules()
        .into_iter()
        .filter(|m| m.kind == ModuleKind::BibleTranslation && !excluded.contains(&m.id))
        .map(|m| {
            let column = numbering.column(&m.id.0, m.russian_numbering);
            let available = services
                .registry
                .lock()
                .books_of(&m.id)
                .into_iter()
                .map(|b| b.book_number)
                .collect::<BTreeSet<_>>();
            (m, column, available)
        })
        .collect();
    let descriptions = modules
        .iter()
        .map(|(m, _, _)| (m.id.to_string(), m.description.clone()))
        .collect();
    let names = crate::services::book_labels(services);
    let mut hits = vec![];
    let mut seen = BTreeSet::new();
    let mut passages = 0;
    for h in ranked {
        if books.contains(&BookNumber(h.book))
            || corpus
                .book_range()
                .is_some_and(|(lo, hi)| !(lo..=hi).contains(&h.book))
        {
            continue;
        }
        let before = hits.len();
        for (m, column, available) in &modules {
            let Some((number, chapter, verse)) = numbering.resolve(&h, *column) else {
                continue;
            };
            let book = BookNumber(number);
            if !available.contains(&number)
                || books.contains(&book)
                || !seen.insert((m.id.clone(), book, chapter, verse))
            {
                continue;
            }
            let reference = VerseRef::single(book, chapter, verse);
            let Ok(raw) = services.registry.lock().verse_range_text(&m.id, &reference) else {
                continue;
            };
            let text = crate::verse_formatting::plain_text(&raw);
            if text.is_empty() {
                continue;
            }
            let name = names
                .get(&number)
                .cloned()
                .unwrap_or_else(|| number.to_string());
            hits.push(SearchHit {
                module: m.id.clone(),
                book,
                chapter,
                verse,
                text,
                label: format!("{name} {chapter}:{verse}"),
                relevance: Some(h.relevance),
            });
        }
        if hits.len() > before {
            passages += 1;
            if passages == 50 {
                break;
            }
        }
    }
    let verse_groups =
        crate::search::group_hits_by_module(hits.clone(), &descriptions, |hit| hit.module.clone());
    Ok(SearchResultsViewModel {
        input: query.to_string(),
        highlight_terms: vec![],
        hit_count: hits.len(),
        hits,
        verse_groups,
        dictionary_groups: vec![],
        commentary_groups: vec![],
        fuzzy_corrections: vec![],
        building: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local RSTI, KJPCE+ and the v1 download"]
    fn installed_modules() {
        let path = std::env::var("MOB_AI_MODULES").unwrap();
        let services = crate::fixtures::services(std::path::Path::new(&path));
        let only = |name: &str| {
            services
                .registry
                .modules()
                .into_iter()
                .map(|m| m.id)
                .filter(|m| m.0 != name)
                .collect::<BTreeSet<_>>()
        };
        let mut both = only("RSTI");
        both.remove(&ModuleId("KJPCE+".into()));
        let numbering = ai_search::numbering(std::path::Path::new(&path)).unwrap();
        let psalm = ai_search::Hit {
            book: 230,
            chapter: 23,
            verse: 1,
            relevance: 0.91,
        };
        let result = render(
            &services,
            "psalm",
            Corpus::All,
            &both,
            &BTreeSet::new(),
            &numbering,
            vec![psalm],
        )
        .unwrap();
        assert_eq!(result.verse_groups.len(), 2);
        for group in result.verse_groups {
            let hit = &group.hits[0];
            println!("{} {} {}", hit.module, hit.label, hit.text);
            assert_eq!(hit.chapter, if hit.module.0 == "RSTI" { 22 } else { 23 });
            assert_eq!(hit.relevance, Some(0.91));
        }
        let query = "Не беспокойся о завтрашнем дне";
        let result = run(
            &services,
            query,
            Corpus::NewTestament,
            &only("RSTI"),
            &BTreeSet::new(),
        )
        .unwrap();
        let first = &result.hits[0];
        println!("{} {}", first.label, first.text);
        assert_eq!((first.book.0, first.chapter, first.verse), (470, 6, 34));
        assert!(
            result
                .hits
                .iter()
                .all(|h| h.module.0 == "RSTI" && h.book.0 >= 470)
        );
        let result = run(
            &services,
            "Jesus made breakfast on the shore",
            Corpus::All,
            &only("KJPCE+"),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(result.hits[0].book.0, 500);
        assert_eq!(result.hits[0].chapter, 21);
        let result = run(
            &services,
            query,
            Corpus::OldTestament,
            &only("RSTI"),
            &BTreeSet::from([BookNumber(240)]),
        )
        .unwrap();
        assert!(!result.hits.is_empty());
        assert!(
            result
                .hits
                .iter()
                .all(|h| h.book.0 < 470 && h.book.0 != 240)
        );
    }
}
