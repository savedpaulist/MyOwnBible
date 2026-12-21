use crate::AppServices;
use bible_domain::{
    ids::{BookNumber, ModuleId, VerseRef},
    ports::VerseSource as _,
    reference::Reference,
};

pub fn format_citation(
    text: &str,
    reference: &str,
    settings: &crate::settings::Settings,
) -> String {
    let text = if settings.copy_bible_quote_text {
        format!("«{text}»")
    } else {
        text.to_owned()
    };
    if !settings.copy_bible_include_reference {
        return text;
    }
    match settings.copy_reference_position {
        crate::settings::CopyReferencePosition::Start => format!("{reference}\n{text}"),
        crate::settings::CopyReferencePosition::End => format!("{text}\n{reference}"),
    }
}

pub fn format_numbered_verses(rows: &[(u16, String)]) -> String {
    rows.iter()
        .map(|(verse, text)| format!("{verse} {}", text.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

// Mobile selection can skip verses. Never cite a gap as part of a range.
pub fn selected_reference(book_short: &str, module: &ModuleId, refs: &[(u16, u16)]) -> String {
    let mut parts = Vec::new();
    let mut last_chapter = None;
    let mut remaining = refs;
    while let Some((&(chapter, start), tail)) = remaining.split_first() {
        remaining = tail;
        let mut end = start;
        while let Some((&(ch, next), tail)) = remaining.split_first() {
            if ch != chapter || end.checked_add(1) != Some(next) {
                break;
            }
            end = next;
            remaining = tail;
        }
        let prefix = if last_chapter == Some(chapter) {
            String::new()
        } else {
            format!("{chapter}:")
        };
        let suffix = if start == end {
            String::new()
        } else {
            format!("-{end}")
        };
        parts.push(format!("{prefix}{start}{suffix}"));
        last_chapter = Some(chapter);
    }
    format!("{book_short} {} · {module}", parts.join(", "))
}

pub fn candidate_modules(services: &AppServices, preferred: Option<ModuleId>) -> Vec<ModuleId> {
    let current = services
        .current_location
        .lock()
        .as_ref()
        .map(|loc| loc.module.clone());
    let mut modules: Vec<_> = preferred
        .into_iter()
        .chain(current)
        .chain(services.default_translation())
        .collect();
    let mut seen = std::collections::HashSet::new();
    modules.retain(|id| seen.insert(id.clone()));
    for meta in services.translations() {
        if !modules.contains(&meta.id) {
            modules.push(meta.id);
        }
    }
    modules
}

pub fn read_verse(
    services: &AppServices,
    reference: &VerseRef,
    modules: &[ModuleId],
    format: fn(&str) -> String,
) -> Option<(ModuleId, String)> {
    modules.iter().find_map(|module| {
        let raw = services.registry.verse_range(module, reference).ok()?;
        let text = format(&raw);
        (!text.is_empty()).then(|| (module.clone(), text))
    })
}

pub struct ChainVerse {
    pub module: ModuleId,
    pub text: String,
}

pub fn read_reference(
    services: &AppServices,
    reference: &Reference,
    modules: &[ModuleId],
    format: fn(&str) -> String,
) -> Option<ChainVerse> {
    let book = BookNumber(reference.book_number);
    let chapter = reference.chapter;
    if let Some(verse) = reference.verse {
        let address = VerseRef {
            book,
            chapter,
            verse,
            end_verse: reference.end_verse,
        };
        let (module, text) = read_verse(services, &address, modules, format)?;
        return Some(ChainVerse { module, text });
    }
    modules.iter().find_map(|module| {
        let text = services
            .registry
            .chapter(module, book, chapter)
            .ok()?
            .into_iter()
            .map(|verse| format(&verse.text))
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then(|| ChainVerse {
            module: module.clone(),
            text,
        })
    })
}

use crate::interlinear;
// 16..31, so the former prefix's `0x4500` leaked into decoded chapters
// (e.g. `17` became `17681`).
const BIBLE_COPY_GROUP_PREFIX: u64 = 0x4249_0000_0000_0000;

pub fn bible_copy_group(book: BookNumber, chapter: u16, verse: u16) -> u64 {
    BIBLE_COPY_GROUP_PREFIX
        | ((book.0 as u64 & 0xFFFF) << 32)
        | (u64::from(chapter) << 16)
        | u64::from(verse)
}

pub fn decode_bible_copy_group(group: u64) -> Option<(BookNumber, u16, u16)> {
    ((group & 0xFFFF_0000_0000_0000) == BIBLE_COPY_GROUP_PREFIX).then_some((
        BookNumber(((group >> 32) & 0xFFFF) as i64),
        ((group >> 16) & 0xFFFF) as u16,
        (group & 0xFFFF) as u16,
    ))
}

pub fn format_selection(
    services: &AppServices,
    text: String,
    groups: &[u64],
    fallback: impl Fn(i64) -> String,
) -> String {
    let refs = groups
        .iter()
        .map(|group| decode_bible_copy_group(*group))
        .collect::<Option<Vec<_>>>();
    let Some(refs) = refs.filter(|refs| !refs.is_empty()) else {
        return text;
    };
    let Some(location) = services.current_location.lock().clone() else {
        return text;
    };
    // TextSelectionCopy exposes grouped selected text but not the offsets in
    // each verse. Compare every group with its plain source verse instead.
    // This also naturally handles a selection spanning several verses.
    let copy_profile = interlinear::copy_profile(&location.module, services);
    let selected_parts = text.split('\n').collect::<Vec<_>>();
    let display_text = if selected_parts.len() == refs.len() {
        selected_parts
            .iter()
            .zip(&refs)
            .map(|(selected, (book, chapter, verse))| {
                let full = services
                    .registry
                    .verse_range(&location.module, &VerseRef::single(*book, *chapter, *verse))
                    .map(|raw| {
                        interlinear::copy_text(&raw, copy_profile.as_ref())
                            .unwrap_or_else(|| crate::verse_formatting::plain_text(&raw))
                    })
                    .unwrap_or_default();
                if full.is_empty() || selected.trim().is_empty() || selected.trim() == full.trim() {
                    (*selected).to_string()
                } else {
                    let left_cut = !full.trim_start().starts_with(selected.trim_start());
                    let right_cut = !full.trim_end().ends_with(selected.trim_end());
                    format!(
                        "{}{}{}",
                        if left_cut { "..." } else { "" },
                        selected,
                        if right_cut { "..." } else { "" }
                    )
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.clone()
    };
    let settings = services.settings.read();
    if !settings.copy_bible_include_reference {
        return format_citation(&display_text, "", &settings);
    }
    let (first_book, first_chapter, first_verse) = refs[0];
    let (last_book, last_chapter, last_verse) = refs[refs.len() - 1];
    let books = services.registry.lock().books_of(&location.module);
    let short = |book: BookNumber| {
        if let Some((_, short)) = bible_domain::book_aliases::display_names(
            book.0,
            settings.interface_language == crate::settings::InterfaceLanguage::English,
        ) {
            return short.to_owned();
        }
        books
            .iter()
            .find(|entry| entry.book_number == book.0)
            .map(|entry| entry.short_name.clone())
            .unwrap_or_else(|| fallback(book.0))
    };
    let range = if first_book != last_book {
        format!(
            "{} {}:{} – {} {}:{}",
            short(first_book),
            first_chapter,
            first_verse,
            short(last_book),
            last_chapter,
            last_verse
        )
    } else if (first_chapter, first_verse) == (last_chapter, last_verse) {
        format!("{first_chapter}:{first_verse}")
    } else if first_chapter == last_chapter {
        format!("{first_chapter}:{first_verse}-{last_verse}")
    } else {
        format!("{first_chapter}:{first_verse}–{last_chapter}:{last_verse}")
    };
    let reference = if first_book == last_book {
        format!("{} {range} · {}", short(first_book), location.module)
    } else {
        format!("{range} · {}", location.module)
    };
    format_citation(&display_text, &reference, &settings)
}

/// Направление строки чтения определяется языком всего модуля, а не
/// отдельными символами стиха. Поэтому еврейская цитата внутри LXX не
/// переставляет номер, а BHSEK+ с legacy-кодом `iw` переставляет.
pub fn module_language_is_hebrew(language: Option<&str>) -> bool {
    let Some(language) = language else {
        return false;
    };
    let language = language.trim().to_ascii_lowercase();
    let primary = language.split(['-', '_']).next().unwrap_or_default();
    matches!(primary, "he" | "iw" | "heb" | "hbo" | "hebrew")
}

pub fn bible_copy_text(
    services: &AppServices,
    text: &str,
    module: Option<&ModuleId>,
    book_short: &str,
    chapter: u16,
    verse_from: u16,
    verse_to: Option<u16>,
) -> String {
    let range = verse_to
        .filter(|end| *end != verse_from)
        .map_or_else(String::new, |end| format!("-{end}"));
    let module = module.map_or_else(String::new, |module| format!(" · {module}"));
    let reference = format!("{book_short} {chapter}:{verse_from}{range}{module}");
    format_citation(text, &reference, &services.settings.read())
}

pub fn copy_numbered_verses(
    services: &AppServices,
    module: &ModuleId,
    book: BookNumber,
    book_short: &str,
    references: &[(u16, u16)],
) -> Option<String> {
    let critical = services.settings.read().show_critical_text;
    let profile = interlinear::copy_profile(module, services);
    let rows = references
        .iter()
        .filter_map(|(chapter, verse)| {
            services
                .registry
                .verse_range(module, &VerseRef::single(book, *chapter, *verse))
                .ok()
                .map(|raw| {
                    (
                        *verse,
                        interlinear::copy_text(&raw, profile.as_ref()).unwrap_or_else(|| {
                            crate::verse_formatting::display_text(&raw, critical)
                        }),
                    )
                })
        })
        .collect::<Vec<_>>();
    if rows.is_empty() || rows.len() != references.len() {
        return None;
    }
    let text = if rows.len() == 1 {
        rows[0].1.trim().to_owned()
    } else {
        format_numbered_verses(&rows)
    };
    let reference = selected_reference(book_short, module, references);
    Some(format_citation(
        &text,
        &reference,
        &services.settings.read(),
    ))
}

pub fn label(
    services: &AppServices,
    module: &ModuleId,
    reference: &VerseRef,
    unknown: &str,
) -> String {
    let english =
        services.settings.read().interface_language == crate::settings::InterfaceLanguage::English;
    let book_label = bible_domain::book_aliases::display_names(reference.book.0, english)
        .map(|(_, short)| short.to_owned())
        .or_else(|| {
            services
                .books_of(module)
                .into_iter()
                .find(|book| book.book_number == reference.book.0)
                .map(|b| b.short_name)
        })
        .unwrap_or_else(|| unknown.to_owned());
    format!(
        "{book_label} {}:{}{}",
        reference.chapter,
        reference.verse,
        reference
            .end_verse
            .filter(|end| *end > reference.verse)
            .map(|end| format!("–{end}"))
            .unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_citation_preserves_gaps_and_copy_preferences() {
        let module = bible_domain::ids::ModuleId::from("RST");
        let reference = super::selected_reference("Ин", &module, &[(3, 16), (3, 17), (3, 19)]);
        assert_eq!(reference, "Ин 3:16-17, 19 · RST");
        let reference = super::selected_reference("Ин", &module, &[(3, 16)]);
        let mut settings = crate::settings::Settings::default();
        settings.copy_reference_position = crate::settings::CopyReferencePosition::End;
        assert_eq!(
            super::format_citation("Текст", &reference, &settings),
            "«Текст»\nИн 3:16 · RST"
        );
        settings.copy_bible_quote_text = false;
        settings.copy_reference_position = crate::settings::CopyReferencePosition::Start;
        assert_eq!(
            super::format_citation("Текст", &reference, &settings),
            "Ин 3:16 · RST\nТекст"
        );
        settings.copy_bible_include_reference = false;
        assert_eq!(
            super::format_citation("Текст", &reference, &settings),
            "Текст"
        );
    }

    #[test]
    fn copied_verse_range_has_one_numbered_verse_per_line() {
        let text = format_numbered_verses(&[
            (16, "Ибо так возлюбил Бог мир".to_string()),
            (17, "Ибо не послал Бог Сына".to_string()),
        ]);
        assert_eq!(
            text,
            "16 Ибо так возлюбил Бог мир\n17 Ибо не послал Бог Сына"
        );
    }

    #[test]
    fn hebrew_layout_follows_module_language_metadata() {
        for language in ["iw", "he", "he-IL", "heb", "hbo", "Hebrew"] {
            assert!(module_language_is_hebrew(Some(language)), "{language}");
        }
        for language in ["el", "grc", "ru", "en", "mixed"] {
            assert!(!module_language_is_hebrew(Some(language)), "{language}");
        }
        assert!(!module_language_is_hebrew(None));
    }
}

pub fn exact_text(
    services: &AppServices,
    module: &ModuleId,
    reference: &VerseRef,
) -> Option<String> {
    read_verse(
        services,
        reference,
        std::slice::from_ref(module),
        crate::verse_formatting::plain_text,
    )
    .map(|(_, text)| text)
}
pub fn read_clean(
    services: &AppServices,
    reference: &VerseRef,
    preferred: Option<ModuleId>,
) -> Option<(ModuleId, String)> {
    read_verse(
        services,
        reference,
        &candidate_modules(services, preferred),
        crate::verse_formatting::plain_text,
    )
}

pub type Address = (BookNumber, u16, u16);
/// MyBible ranges cannot span chapters.
pub fn range(first: Address, last: Address) -> Option<VerseRef> {
    let (book, chapter, verse) = first;
    (book == last.0 && chapter == last.1).then_some(VerseRef {
        book,
        chapter,
        verse,
        end_verse: (verse != last.2).then_some(last.2),
    })
}
pub fn selected_range(groups: &[u64]) -> Option<VerseRef> {
    let mut iter = groups.iter().map(|g| decode_bible_copy_group(*g));
    let first = iter.next()??;
    let last = iter.try_fold(first, |_, item| item)?;
    range(first, last)
}
#[test]
fn ranges_reject_cross_chapter_and_unknown_groups() {
    let group = |ch, v| bible_copy_group(BookNumber(500), ch, v);
    assert!(selected_range(&[group(1, 1), group(2, 1)]).is_none());
    assert!(selected_range(&[group(1, 1), 0, group(1, 3)]).is_none());
    assert_eq!(
        selected_range(&[group(1, 1), group(1, 3)])
            .unwrap()
            .end_verse,
        Some(3)
    );
}

/// A selection belongs to a single chapter. Its first remaining address is
/// enough to decide whether the next tap should start another selection.
pub fn toggle_selection(selected: &mut std::collections::BTreeSet<Address>, address: Address) {
    if selected
        .first()
        .is_some_and(|first| first.0 != address.0 || first.1 != address.1)
    {
        selected.clear();
    }
    if !selected.remove(&address) {
        selected.insert(address);
    }
}
#[test]
fn selection_can_have_gaps_but_cannot_span_chapters() {
    let address = |chapter, verse| (BookNumber(500), chapter, verse);
    let mut selected = std::collections::BTreeSet::new();
    for v in [1, 2, 3, 2] {
        toggle_selection(&mut selected, address(1, v));
    }
    assert_eq!(selected.len(), 2);
    toggle_selection(&mut selected, address(2, 1));
    assert_eq!(selected.into_iter().collect::<Vec<_>>(), [address(2, 1)]);
}
