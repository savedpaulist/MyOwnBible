use crate::BookViewModel;
use bible_domain::ids::BookNumber;

/// Строка списка: заголовок главы или один стих.
pub enum Row {
    ChapterHeading {
        book: BookNumber,
        book_title: String,
        book_short: String,
        chapter: u16,
        section_name: Option<String>,
    },
    Verse {
        book: BookNumber,
        book_title: String,
        book_short: String,
        chapter: u16,
        verse: u16,
    },
    PlanCompletion,
}

pub fn book_rows(model: &BookViewModel<(u16, u16)>) -> (Vec<Row>, Vec<(u16, usize)>) {
    let mut rows = Vec::with_capacity(model.items.len() + 80);
    let mut current_chapter = None;
    let mut chapter_rows = Vec::new();

    for &(item_chapter, item_verse) in &model.items {
        if Some(item_chapter) != current_chapter {
            current_chapter = Some(item_chapter);
            chapter_rows.push((item_chapter, rows.len()));
            rows.push(Row::heading(model, item_chapter, None));
        }
        rows.push(Row::verse(model, item_chapter, item_verse));
    }

    (rows, chapter_rows)
}

/// Return the chapter fallback and the exact verse, if present. Linked tabs
/// use only exact matches so omitted verses never lead to a different chapter.
pub fn locate(
    rows: &[Row],
    chapters: &[(u16, usize)],
    chapter: Option<u16>,
    verse: Option<u16>,
) -> (usize, Option<(usize, u16, u16)>) {
    let ix = chapter.and_then(|ch| chapters.binary_search_by_key(&ch, |&(c, _)| c).ok());
    let start = ix.map_or(0, |i| chapters[i].1);
    let end = ix
        .and_then(|i| chapters.get(i + 1))
        .map_or(rows.len(), |r| r.1);
    let target = rows[start..end]
        .iter()
        .enumerate()
        .find_map(|(i, row)| match row {
            Row::Verse {
                chapter: ch,
                verse: v,
                ..
            } if chapter.is_none_or(|c| c == *ch) && verse.is_none_or(|n| n == *v) => {
                Some((start + i, *ch, *v))
            }
            _ => None,
        });
    (start, target)
}

#[test]
fn locate_uses_verse_numbers_across_headings_and_gaps() {
    let model = BookViewModel {
        module: "test".into(),
        book: BookNumber(10),
        title: "Genesis".into(),
        book_short: "Gen".into(),
        items: vec![(1, 1), (1, 3), (2, 1)],
    };
    let (rows, index) = book_rows(&model);
    assert_eq!(locate(&rows, &index, Some(1), Some(2)), (0, None));
    assert_eq!(
        locate(&rows, &index, Some(1), Some(3)),
        (0, Some((2, 1, 3)))
    );
    assert_eq!(locate(&rows, &index, Some(2), None), (3, Some((4, 2, 1))));
}

use crate::{
    AppServices,
    reading_plan::{self, PlannedChapter},
};
use bible_domain::{ids::ModuleId, tags::Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
type Index = BookViewModel<(u16, u16)>;
impl Row {
    fn heading(model: &Index, chapter: u16, section_name: Option<String>) -> Self {
        Self::ChapterHeading {
            book: model.book,
            book_title: model.title.clone(),
            book_short: model.book_short.clone(),
            chapter,
            section_name,
        }
    }
    fn verse(model: &Index, chapter: u16, verse: u16) -> Self {
        Self::Verse {
            book: model.book,
            book_title: model.title.clone(),
            book_short: model.book_short.clone(),
            chapter,
            verse,
        }
    }
}
pub struct PlanDay {
    pub module: ModuleId,
    pub readings: Vec<PlannedChapter>,
    pub completed: bool,
    pub rows: Vec<Row>,
    pub chapter_rows: Vec<(u16, usize)>,
    pub first_cursor: Option<(BookNumber, u16, u16)>,
    pub annotations: HashMap<BookNumber, crate::BookAnnotations>,
    pub chain_marks: HashMap<BookNumber, HashMap<u16, HashSet<u16>>>,
    pub tag_marks: HashMap<BookNumber, BTreeMap<(u16, u16), Vec<Tag>>>,
    pub cross_ref_marks: HashMap<BookNumber, BTreeSet<(u16, u16)>>,
    pub question_marks: HashMap<BookNumber, BTreeSet<(u16, u16)>>,
}
pub enum PlanError {
    MissingModule,
    Schedule(anyhow::Error),
    Section(String, anyhow::Error),
}
pub fn plan_day(
    services: &AppServices,
    date: chrono::NaiveDate,
    label: impl Fn(&str, &str) -> String,
) -> Result<PlanDay, PlanError> {
    let plan = reading_plan::load();
    let module = reading_plan::resolve_module(services, &plan).ok_or(PlanError::MissingModule)?;
    let readings = reading_plan::readings_for_date(services, &plan, &module, date)
        .map_err(PlanError::Schedule)?;
    let mut rows = Vec::new();
    let mut chapter_rows = Vec::new();
    let mut annotations = HashMap::new();
    let mut chain_marks = HashMap::new();
    let mut tag_marks = HashMap::new();
    let mut cross_ref_marks = HashMap::new();
    let mut question_marks = HashMap::new();
    let mut first_cursor = None;

    let mut books: HashMap<BookNumber, HashSet<u16>> = HashMap::new();
    for reading in &readings {
        let section = label(&reading.section_id, &reading.section_name);
        let book = BookNumber(reading.book);
        let model = crate::services::book_index(services, &module, book)
            .map_err(|error| PlanError::Section(section.clone(), error))?;
        chapter_rows.push((reading.chapter, rows.len()));
        rows.push(Row::heading(&model, reading.chapter, Some(section)));
        for &(chapter, verse) in model.items.iter().filter(|(ch, _)| *ch == reading.chapter) {
            first_cursor.get_or_insert((book, chapter, verse));
            rows.push(Row::verse(&model, chapter, verse));
        }
        books.entry(book).or_default().insert(reading.chapter);
    }
    for (book, chapters) in books {
        annotations.insert(book, crate::book_annotations(services, &module, book));
        chain_marks.insert(
            book,
            crate::chains::verses_with_chains_in_book(services, book.0, &chapters),
        );
        tag_marks.insert(book, crate::tags::book_tag_marks(services, book));
        cross_ref_marks.insert(book, crate::cross_ref_marks(services, book));
        question_marks.insert(book, crate::questions::marks(services, book));
    }
    rows.push(Row::PlanCompletion);

    Ok(PlanDay {
        module,
        readings,
        completed: plan.is_completed(&date.to_string()),
        rows,
        chapter_rows,
        first_cursor,
        annotations,
        chain_marks,
        tag_marks,
        cross_ref_marks,
        question_marks,
    })
}
