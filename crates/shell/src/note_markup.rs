use crate::article_html as article;
use crate::notes::wikilink::{self, WikilinkTarget};
use bible_domain::{
    ids::{BookNumber, ModuleId, VerseRef},
    link::LinkTarget,
    ports::{ModuleCatalog as _, ModuleKind},
};
use std::{ops::Range, path::Path};
#[derive(Clone, Copy)]
pub enum Format {
    Wrap(&'static str, &'static str),
    Prefix(&'static str),
}

pub fn format_edit(
    text: &str,
    selected: Range<usize>,
    action: Format,
) -> (Range<usize>, String, Range<usize>) {
    match action {
        Format::Wrap(left, right) => {
            let value = &text[selected.clone()];
            let start = selected.start;
            let end = selected.end;
            if !value.is_empty() && text[..start].ends_with(left) && text[end..].starts_with(right)
            {
                let start = start - left.len();
                (
                    start..end + right.len(),
                    value.to_owned(),
                    start..start + value.len(),
                )
            } else {
                let caret = start + left.len();
                (
                    selected,
                    format!("{left}{value}{right}"),
                    caret..caret + value.len(),
                )
            }
        }
        Format::Prefix(prefix) => {
            let start = text[..selected.start]
                .rfind('\n')
                .map_or(0, |index| index + 1);
            let cursor = if selected.is_empty() {
                selected.end
            } else {
                text[..selected.end].trim_end_matches('\n').len()
            };
            let cursor = cursor.max(start);
            let end = text[cursor..]
                .find('\n')
                .map_or(text.len(), |index| cursor + index);
            let fragment = &text[start..end];
            let remove = fragment.split('\n').all(|line| line.starts_with(prefix));
            let replacement = fragment
                .split('\n')
                .map(|line| {
                    if remove {
                        line[prefix.len()..].to_owned()
                    } else {
                        format!("{prefix}{line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let selection = if selected.is_empty() {
                let caret = if remove {
                    selected.start.saturating_sub(prefix.len()).max(start)
                } else {
                    selected.start + prefix.len()
                };
                caret..caret
            } else {
                start..start + replacement.len()
            };
            (start..end, replacement, selection)
        }
    }
}

fn note_targets(services: &crate::AppServices) -> Vec<crate::notes::NoteSummary> {
    let index = crate::notes::current(services);
    index
        .and_then(|index| crate::notes::list_notes(&index).ok())
        .unwrap_or_default()
}

fn note_path(target: &str, current: &str, notes: &[crate::notes::NoteSummary]) -> Option<String> {
    let target = target.trim().trim_end_matches(".md").to_lowercase();
    let local = Path::new(current)
        .parent()
        .and_then(|path| path.to_str())
        .filter(|path| !path.is_empty())
        .map(|parent| format!("{}/{target}", parent.to_lowercase()));
    let matches_path = |note: &&crate::notes::NoteSummary, path: &str| {
        note.relpath.trim_end_matches(".md").to_lowercase() == path
    };
    if let Some(note) = local
        .as_ref()
        .and_then(|path| notes.iter().find(|note| matches_path(note, path)))
        .or_else(|| notes.iter().find(|note| matches_path(note, &target)))
    {
        return Some(note.relpath.clone());
    }
    let mut candidates = notes.iter().filter(|note| {
        note.title.to_lowercase() == target
            || note
                .relpath
                .rsplit('/')
                .next()
                .is_some_and(|part| part.trim_end_matches(".md").to_lowercase() == target)
            || note
                .aliases
                .iter()
                .any(|name| name.to_lowercase() == target)
    });
    match (candidates.next(), candidates.next()) {
        (Some(note), None) => Some(note.relpath.clone()),
        _ => None,
    }
}

fn destination(
    target: &WikilinkTarget,
    current: &str,
    notes: &[crate::notes::NoteSummary],
    services: &crate::AppServices,
) -> Option<LinkTarget> {
    let reference = |text: &str, fallback_verse| {
        let registry = services.registry.lock();
        let parsed = bible_domain::reference::parse(text, |book| registry.lookup_book(book))?;
        Some(VerseRef {
            book: BookNumber(parsed.book_number),
            chapter: parsed.chapter,
            verse: parsed.verse.unwrap_or(fallback_verse),
            end_verse: parsed.end_verse,
        })
    };
    match target {
        WikilinkTarget::Bible(text) => reference(text, 1).map(LinkTarget::Bible),
        WikilinkTarget::BibleNumeric {
            book,
            chapter,
            verse,
            end_verse,
        } => Some(LinkTarget::Bible(VerseRef {
            book: BookNumber(*book),
            chapter: *chapter,
            verse: verse.unwrap_or(1),
            end_verse: *end_verse,
        })),
        WikilinkTarget::Dict { module_id, topic } => {
            let module = ModuleId(module_id.clone());
            services.registry.module(&module).filter(|meta| {
                matches!(
                    meta.kind,
                    ModuleKind::GeneralDictionary | ModuleKind::StrongsDictionary
                )
            })?;
            Some(LinkTarget::DictionaryEntry {
                module,
                topic: topic.clone(),
            })
        }
        WikilinkTarget::Commentary {
            module_id,
            reference: text,
        } => {
            let module = ModuleId(module_id.clone());
            services
                .registry
                .module(&module)
                .filter(|meta| meta.kind == ModuleKind::Commentary)?;
            Some(LinkTarget::Commentary {
                module,
                reference: reference(text, 0)?,
            })
        }
        WikilinkTarget::Note(text) => note_path(text, current, notes)
            .map(LinkTarget::Note)
            .or_else(|| reference(text, 1).map(LinkTarget::Bible)),
        _ => None,
    }
}

pub fn wiki_url(raw: &str, relpath: &str, services: &crate::AppServices) -> Option<String> {
    let wiki = wikilink::scan(raw).into_iter().next()?;
    let target = destination(&wiki.target, relpath, &note_targets(services), services)?;
    article::link_target_to_url(&target)
}

pub fn preview_source(raw: &str, relpath: &str, services: &crate::AppServices) -> String {
    let links = wikilink::scan(raw);
    let notes = if links
        .iter()
        .any(|link| matches!(link.target, WikilinkTarget::Note(_)))
    {
        note_targets(services)
    } else {
        Vec::new()
    };
    render_links(raw, links, |target| {
        destination(target, relpath, &notes, services)
    })
}

fn render_links(
    raw: &str,
    links: Vec<wikilink::Wikilink>,
    resolve: impl Fn(&WikilinkTarget) -> Option<LinkTarget>,
) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0;
    for link in links {
        let Some(url) =
            resolve(&link.target).and_then(|target| article::link_target_to_url(&target))
        else {
            continue;
        };
        let start = link.raw_range.start;
        let end = link.raw_range.end;
        let label = link
            .alias
            .as_deref()
            .filter(|alias| !alias.is_empty())
            .unwrap_or(raw[start + 2..end - 2].trim());
        let text_end = if start > cursor && raw.as_bytes()[start - 1] == b'!' {
            start - 1
        } else {
            start
        };
        out.push_str(&raw[cursor..text_end]);
        out.push('[');
        for ch in label.chars() {
            if matches!(ch, '\\' | '[' | ']') {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push_str("](<");
        out.push_str(&url);
        out.push_str(">)");
        cursor = end;
    }
    out.push_str(&raw[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::{BookNumber, Format, LinkTarget, VerseRef, format_edit, render_links, wikilink};

    #[test]
    fn formats_utf8_selection_and_toggles_existing_markup() {
        let action = Format::Wrap("**", "**");
        let (range, text, selection) = format_edit("мир", 0..6, action);
        assert_eq!((range, text.as_str(), selection), (0..6, "**мир**", 2..8));
        let (range, text, selection) = format_edit("**мир**", 2..8, action);
        assert_eq!((range, text.as_str(), selection), (0..10, "мир", 0..6));
    }

    #[test]
    fn turns_wiki_links_into_internal_links_only_outside_fenced_code() {
        let raw = "[[bible:John 3:16|verse]]\n```\n[[bible:John 3:16]]\n```";
        let output = render_links(raw, wikilink::scan(raw), |_| {
            Some(LinkTarget::Bible(VerseRef {
                book: BookNumber(500),
                chapter: 3,
                verse: 16,
                end_verse: None,
            }))
        });
        assert_eq!(
            output,
            "[verse](<bibleown://bible/500/3/16>)\n```\n[[bible:John 3:16]]\n```"
        );
    }
}

pub fn wiki_alias(selection: &str) -> Option<&str> {
    let alias = selection.trim();
    (!alias.is_empty() && !alias.contains(['[', ']', '|', '\n', '\r'])).then_some(alias)
}

pub enum LinkError {
    Invalid,
    Missing,
}
pub fn link(
    services: &crate::AppServices,
    relpath: &str,
    prefix: &str,
    selected: &str,
    input: &str,
) -> Result<String, LinkError> {
    let address = wiki_alias(input).ok_or(LinkError::Invalid)?;
    let target = format!("[[{prefix}{address}]]");
    let parsed = wikilink::scan(&target);
    let link = parsed.first().ok_or(LinkError::Invalid)?;
    let notes = matches!(link.target, WikilinkTarget::Note(_))
        .then(|| note_targets(services))
        .unwrap_or_default();
    destination(&link.target, relpath, &notes, services).ok_or(LinkError::Missing)?;
    Ok(
        if let Some(alias) = wiki_alias(selected).filter(|alias| *alias != address) {
            format!("[[{prefix}{address}|{alias}]]")
        } else if selected.is_empty() || selected.trim() == address {
            target
        } else {
            format!("{selected}{target}")
        },
    )
}
