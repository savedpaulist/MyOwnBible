//! Единое визуальное форматирование текста Писания.
//!
//! Модуль намеренно работает только на границе представления. Исходный текст
//! модулей, индекс поиска и модели Shell не меняются.

use std::ops::Range;

use bible_domain::verse::CleanVerse;

/// Текст стиха, подготовленный для показа вместе с новыми диапазонами слов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayVerseText {
    pub text: String,
    pub token_ranges: Vec<Range<usize>>,
}

/// Форматирует распарсенный стих для интерактивного рендера.
///
/// Горизонтальные пробелы схлопываются, а пробел перед завершающим знаком
/// препинания убирается. Переводы строк сохраняются как структура текста.
pub fn format_verse(clean: &CleanVerse) -> DisplayVerseText {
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
pub fn format_text(text: &str) -> String {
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
pub fn plain_text(raw: &str) -> String {
    display_text(raw, false)
}

pub fn display_text(raw: &str, critical: bool) -> String {
    let raw = raw
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p/>", "\n")
        .replace("</p>", "\n");
    let parsed = bible_domain::verse::parse_verse_full(&raw, false, false, critical);
    let text = crate::verse_formatting::format_text(&parsed.clean_text);
    text.trim().to_owned()
}

#[derive(Debug, Clone)]
pub struct PreparedVerse<T = String> {
    pub columns: Vec<bible_domain::interlinear::Word>,
    pub has_critical: bool,
    pub text: T,
    pub prefix: usize,
    pub tokens: Vec<bible_domain::verse::VerseToken>,
    pub rtl: bool,
}

impl<T: From<String> + AsRef<str>> PreparedVerse<T> {
    pub fn new(verse: u16, clean: CleanVerse) -> Self {
        let display = format_verse(&clean);
        let rtl = crate::bidi::is_hebrew_paragraph(&display.text);
        let mut tokens = clean.tokens;
        for (token, range) in tokens.iter_mut().zip(display.token_ranges) {
            token.range = range;
            let word = &display.text[token.range.clone()];
            if token.text != word {
                token.text = word.to_owned();
            }
        }
        let mut text = format!("{verse} ");
        let prefix = text.len();
        text.push_str(&display.text);
        Self {
            columns: Vec::new(),
            has_critical: clean.had_hidden_critical,
            text: text.into(),
            prefix,
            tokens,
            rtl,
        }
    }

    pub fn body(&self) -> &str {
        &self.text.as_ref()[self.prefix..]
    }

    pub fn token_at(&self, byte: usize) -> Option<&bible_domain::verse::VerseToken> {
        let byte = byte.checked_sub(self.prefix)?;
        let ix = self.tokens.partition_point(|token| token.range.end <= byte);
        self.tokens
            .get(ix)
            .filter(|token| token.range.contains(&byte))
    }
}

#[cfg(test)]
mod preparation {
    type PreparedVerse = super::PreparedVerse<String>;
    #[test]
    fn prepared_text_maps_formatted_words_and_skips_number_and_separators() {
        let raw = bible_domain::verse::parse_verse("Бог   сказал  ,  и  стало.");
        let verse = PreparedVerse::new(103, raw);
        assert_eq!(verse.body(), "Бог сказал, и стало.");
        assert!(verse.token_at(0).is_none());
        assert!(verse.token_at(verse.text.find(',').unwrap()).is_none());
        for token in &verse.tokens {
            assert_eq!(
                verse.token_at(verse.prefix + token.range.start),
                Some(token)
            );
            assert_eq!(&verse.body()[token.range.clone()], token.text);
        }
        assert_eq!(
            verse
                .token_at(verse.text.find("стало").unwrap())
                .unwrap()
                .text,
            "стало"
        );
    }

    #[test]
    fn prepared_text_retains_original_language_metadata() {
        let verse = PreparedVerse::new(1, bible_domain::verse::parse_verse("λόγος<S>3056</S>"));
        assert_eq!(
            verse.token_at(verse.prefix).unwrap().strong.as_deref(),
            Some("3056")
        );
        assert!(PreparedVerse::new(1, bible_domain::verse::parse_verse("בְּרֵאשִׁית")).rtl);
    }
}
