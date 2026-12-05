//! Единое визуальное форматирование текста Писания.
//!
//! Модуль намеренно работает только на границе представления. Исходный текст
//! модулей, индекс поиска и модели Shell не меняются.

use std::ops::Range;

use bible_domain::verse::CleanVerse;

/// Текст стиха, подготовленный для показа вместе с новыми диапазонами слов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisplayVerseText {
    pub text: String,
    pub token_ranges: Vec<Range<usize>>,
}

/// Форматирует распарсенный стих для интерактивного рендера.
///
/// Горизонтальные пробелы схлопываются, а пробел перед завершающим знаком
/// препинания убирается. Переводы строк сохраняются как структура текста.
pub(crate) fn format_verse(clean: &CleanVerse) -> DisplayVerseText {
    let source = &clean.clean_text;
    let mut text = String::with_capacity(source.len());
    let mut positions = vec![0usize; source.len() + 1];

    for (start, ch) in source.char_indices() {
        positions[start] = text.len();
        let end = start + ch.len_utf8();
        if is_horizontal_whitespace(ch) {
            if !text.ends_with(' ') {
                text.push(' ');
            }
        } else if is_closing_punctuation(ch) {
            if text.ends_with(' ') {
                text.pop();
            }
            text.push(ch);
        } else {
            text.push(ch);
        }
        positions[end] = text.len();
    }

    DisplayVerseText {
        text,
        token_ranges: clean
            .tokens
            .iter()
            .map(|token| positions[token.range.start]..positions[token.range.end])
            .collect(),
    }
}

/// Форматирует уже очищенный текст Писания в списках, поиске и превью.
pub(crate) fn format_text(text: &str) -> String {
    let text = crate::text::unescape_markup_entities(text);
    format_verse(&CleanVerse {
        clean_text: text,
        tokens: Vec::new(),
        verse_starts: Vec::new(),
        had_hidden_critical: false,
    })
    .text
}

fn is_horizontal_whitespace(ch: char) -> bool {
    ch.is_whitespace() && !matches!(ch, '\n' | '\r')
}

fn is_closing_punctuation(ch: char) -> bool {
    matches!(
        ch,
        ',' | '.'
            | ';'
            | ':'
            | '!'
            | '?'
            | '\u{2026}'
            | '\u{037E}'
            | '\u{00B7}'
            | '\u{0387}'
            | '\u{05C3}'
            | '\u{05BE}'
            | '\u{060C}'
            | '\u{061B}'
            | '\u{061F}'
    )
}

#[cfg(test)]
mod tests {
    use bible_domain::verse::parse_verse_full;

    use super::*;

    #[test]
    fn removes_space_before_latin_and_greek_punctuation() {
        assert_eq!(
            format_text("Word ,  next ? τέλος ·  τέλος ;"),
            "Word, next? τέλος· τέλος;"
        );
    }

    #[test]
    fn collapses_extra_spaces_and_keeps_token_ranges() {
        let clean = parse_verse_full("Alpha  {apparatus}  ,  Beta", false, false, false);
        let formatted = format_verse(&clean);

        assert_eq!(formatted.text, "Alpha, Beta");
        assert_eq!(&formatted.text[formatted.token_ranges[0].clone()], "Alpha");
        assert_eq!(&formatted.text[formatted.token_ranges[1].clone()], "Beta");
        assert_eq!(clean.clean_text, "Alpha    ,  Beta");
    }
}
