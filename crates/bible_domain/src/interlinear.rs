//! Interlinear MyBible notes use several conventions. Keep this parser
//! separate from the critical apparatus in ordinary translations.
use crate::verse::VerseToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    OriginalFirst,
    OriginalInNote,
    TranscriptionInNote,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub lines: [String; 3],
    pub strongs: Vec<String>,
    pub morph: Option<String>,
}

impl Word {
    pub fn token(&self, index: usize) -> VerseToken {
        VerseToken {
            text: self.lines[0].clone(),
            range: 0..self.lines[0].len(),
            word_index_in_verse: index as u32,
            strong: self.strongs.first().cloned(),
            morph: self.morph.clone(),
        }
    }
}

fn original(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c,'א'..='ת'|'\u{0370}'..='\u{03ff}'|'\u{1f00}'..='\u{1fff}'))
}

/// Require repeated pairs across a sample. A single gloss, Strong's or
/// a critical note in an otherwise ordinary module is insufficient.
pub fn detect(sample: &[String]) -> Option<Layout> {
    for layout in [
        Layout::TranscriptionInNote,
        Layout::OriginalFirst,
        Layout::OriginalInNote,
    ] {
        let mut pairs = 0;
        let mut matching = 0;
        for raw in sample {
            if !raw.contains("<n>") {
                continue;
            }
            let words = parse(raw, layout);
            let valid = words
                .iter()
                .filter(|w| {
                    if layout == Layout::TranscriptionInNote {
                        return !w.strongs.is_empty()
                            && w.lines[0].chars().any(|c| matches!(c, 'א'..='ת'))
                            && w.lines[1]
                                .chars()
                                .any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'));
                    }
                    original(&w.lines[0])
                        && !original(&w.lines[2])
                        && w.lines[2]
                            .chars()
                            .any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
                })
                .count();
            if valid > 0
                && (layout != Layout::TranscriptionInNote || valid * 4 >= words.len() * 3)
                && words.len() >= 2
                && words.iter().filter(|w| original(&w.lines[0])).count() * 4 >= words.len() * 3
                && (raw.contains("<e>") || raw.matches("<S>").count() >= words.len() / 2)
            {
                matching += 1;
                pairs += valid;
            }
        }
        if matching >= 2 && matching * 4 >= sample.len() * 3 && pairs >= 6 {
            return Some(layout);
        }
    }
    None
}

// Extract display text and metadata together, including secondary Strong's.
fn extract(mut s: &str, word: &mut Word) -> String {
    let mut out = String::new();
    while let Some((head, tail)) = s.split_once('<') {
        out.push_str(head);
        let Some((tag, rest)) = tail.split_once('>') else {
            s = &s[head.len()..];
            break;
        };
        s = rest;
        match tag {
            "S" => {
                if let Some((num, rest)) = s.split_once("</S>") {
                    word.strongs.push(num.trim().to_owned());
                    s = rest;
                }
            }
            "m" => {
                if let Some((code, rest)) = s.split_once("</m>") {
                    word.morph = Some(code.to_owned());
                    s = rest;
                }
            }
            "br" | "br/" => out.push(' '),
            _ => {}
        }
    }
    out.push_str(s);
    out.trim().to_owned()
}

// IHBT+ starts each column with <e>. The gloss after </n> is optional,
// and standalone Hebrew markers have neither a Strong's number nor a note.
fn transcription_in_note(raw: &str) -> Vec<Word> {
    let Some(body) = raw.trim_start().strip_prefix("<e>") else {
        return Vec::new();
    };
    let mut words = Vec::new();
    for block in body.split("<e>") {
        let Some((source, tail)) = block.split_once("</e>") else {
            return Vec::new();
        };
        let mut word = Word {
            lines: Default::default(),
            strongs: Vec::new(),
            morph: None,
        };
        word.lines[0] = extract(source, &mut word);
        if let Some((metadata, rest)) = tail.split_once("<n>") {
            let Some((pronunciation, gloss)) = rest.split_once("</n>") else {
                return Vec::new();
            };
            let extra = extract(metadata, &mut word);
            word.lines[0].push_str(&extra);
            word.lines[1] = extract(pronunciation, &mut word);
            word.lines[2] = extract(gloss, &mut word);
        } else {
            let marker = extract(tail, &mut word);
            word.lines[0].push_str(&marker);
        }
        words.push(word);
    }
    words
}

pub fn parse(raw: &str, layout: Layout) -> Vec<Word> {
    if layout == Layout::TranscriptionInNote {
        return transcription_in_note(raw);
    }
    if layout == Layout::OriginalFirst
        && (raw.contains("</n><S>")
            || raw.contains("</n><m>")
            || !raw.contains("<n>") && raw.contains("<m>"))
    {
        return trailing_metadata(raw);
    }
    let mut words = Vec::new();
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once("<n>") {
        let Some((note, tail)) = after.split_once("</n>") else {
            return Vec::new();
        };
        let mut word = Word {
            lines: Default::default(),
            strongs: Vec::new(),
            morph: None,
        };
        let lines = match layout {
            Layout::TranscriptionInNote => unreachable!(),
            Layout::OriginalFirst => {
                let mut source = extract(before, &mut word);
                let (pron, gloss) = note.split_once("<e>").unwrap_or(("", note));
                let pronunciation = extract(pron, &mut word).replace(['{', '}'], "");
                let translation = extract(gloss, &mut word);
                rest = tail;
                if !rest.contains("<n>") {
                    let end = extract(rest, &mut word);
                    if !end.is_empty() {
                        source.push(' ');
                        source.push_str(&end);
                    }
                }
                [source, pronunciation, translation]
            }
            Layout::OriginalInNote => {
                let split = tail.find("<n>").unwrap_or(tail.len());
                rest = &tail[split..];
                let source = extract(note, &mut word);
                let mut translation = extract(before, &mut word);
                translation.push_str(&extract(&tail[..split], &mut word));
                [source, String::new(), translation]
            }
        };
        word.lines = lines;
        words.push(word);
    }
    words
}

// VIN-el places metadata after the gloss. Even untranslated articles
// have their own metadata, so a note alone cannot delimit a column.
fn trailing_metadata(mut raw: &str) -> Vec<Word> {
    let mut words = Vec::new();
    while !raw.is_empty() {
        let mut end = raw.find("</n>").map_or(raw.len(), |i| i + 4);
        for close in ["</S>", "</m>"] {
            if let Some(i) = raw.find(close) {
                end = end.min(i + 4);
            }
        }
        while let Some(close) = if raw[end..].starts_with("<S>") {
            Some("</S>")
        } else if raw[end..].starts_with("<m>") {
            Some("</m>")
        } else {
            None
        } {
            let Some(i) = raw[end..].find(close) else {
                break;
            };
            end += i + 4;
        }
        let (part, next) = raw.split_at(end);
        raw = next;
        let (source, note) = part.split_once("<n>").unwrap_or((part, ""));
        let mut word = Word {
            lines: Default::default(),
            strongs: Vec::new(),
            morph: None,
        };
        let source = extract(source, &mut word);
        let gloss = extract(note, &mut word);
        if !source.is_empty()
            || !gloss.is_empty()
            || !word.strongs.is_empty()
            || word.morph.is_some()
        {
            word.lines = [source, String::new(), gloss];
            words.push(word);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ihbt_keeps_gloss_with_its_source_and_handles_missing_lines() {
        let raw = " <e>בְּרֵאשִׁ֖ית</e> <S>7225</S> <n>бэ·рэ·ши́т</n> В начале <e>בָּרָ֣א</e> <S>1254</S> <n>ба·ра́</n> <i>создал</i> <e>ק</e>; <e>אֱלֹהִ֑ים</e> <S>430</S> <n>э́·ло·hи́м</n>";
        let layout = detect(&vec![raw.to_owned(); 3]).unwrap();
        assert_eq!(layout, Layout::TranscriptionInNote);
        let words = parse(raw, layout);
        assert_eq!(words[0].lines, ["בְּרֵאשִׁ֖ית", "бэ·рэ·ши́т", "В начале"]);
        assert_eq!(words[1].lines, ["בָּרָ֣א", "ба·ра́", "создал"]);
        assert_eq!(words[1].token(1).strong.as_deref(), Some("1254"));
        assert_eq!(words[2].lines, ["ק;", "", ""]);
        assert_eq!(words[3].lines, ["אֱלֹהִ֑ים", "э́·ло·hи́м", ""]);
    }
    #[test]
    fn keeps_secondary_numbers_and_missing_gloss() {
        let w = parse(
            "בָּרָ֣א <S>1254</S><m>qal</m><S>8804</S> <n>{ба:рˈа:} <e>сотворил</e></n>",
            Layout::OriginalFirst,
        );
        assert_eq!(w[0].lines, ["בָּרָ֣א", "ба:рˈа:", "сотворил"]);
        assert_eq!(w[0].strongs, ["1254", "8804"]);
        let g = parse(
            "<J><n>ὁ</n><S>3588</S><m>T</m> <n>θεὸς</n> Бог<S>2316</S></J>",
            Layout::OriginalInNote,
        );
        assert_eq!(g[0].lines, ["ὁ", "", ""]);
        assert_eq!(g[1].token(1).strong.as_deref(), Some("2316"));
        assert_eq!(g[1].lines, ["θεὸς", "", "Бог"]);
        assert_eq!(
            parse("אָב <n><e>отец</e></n>", Layout::OriginalFirst)[0].lines,
            ["אָב", "", "отец"]
        );
    }
    #[test]
    fn recognizes_both_greek_editions_and_keeps_untranslated_articles() {
        for (raw, layout) in [
            (
                "Ἐν <n>В</n><S>1722</S><m>PREP</m> ὁ<S>3588</S><m>T</m> θεὸς <n>Бог</n><S>2316</S>",
                Layout::OriginalFirst,
            ),
            (
                "<n>Ἐν</n> В<S>1722</S><m>PREP</m> <n>ὁ</n><S>3588</S><m>T</m> <n>θεὸς</n> Бог<S>2316</S>",
                Layout::OriginalInNote,
            ),
        ] {
            assert_eq!(detect(&vec![raw.to_owned(); 4]), Some(layout));
            let words = parse(raw, layout);
            assert_eq!(words.len(), 3);
            assert_eq!(words[1].lines, ["ὁ", "", ""]);
            assert_eq!(words[1].strongs, ["3588"]);
            assert_eq!(words[2].lines, ["θεὸς", "", "Бог"]);
        }
    }

    #[test]
    fn ordinary_notes_are_not_interlinear() {
        for s in [
            "Слово<S>1</S> <n>примечание</n>",
            "καὶ <n>NA27 variant:</n> { καὶ | δὲ }",
            "В<S>1</S> начале<S>2</S>",
        ] {
            assert_eq!(detect(&vec![s.to_owned(); 8]), None);
        }
    }
}
