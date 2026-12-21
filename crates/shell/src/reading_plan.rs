//! Professor Horner reading-plan scheduling and persistence facade.

use anyhow::{Context as _, Result, ensure};
use app_state::reading_plan::CompletedReadingDay;
pub use app_state::reading_plan::{PlannedChapter, ReadingPlan, ReadingPlanSection};
use bible_domain::ids::{BookNumber, ModuleId};
use bible_domain::ports::ModuleCatalog as _;
use chrono::{Local, NaiveDate};

use crate::services::AppServices;

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn load() -> ReadingPlan {
    app_state::reading_plan::load_or_default(&today().to_string())
}

pub fn save(plan: &ReadingPlan) -> Result<()> {
    plan.validate()?;
    app_state::reading_plan::save(plan)
}

pub fn resolve_module(services: &AppServices, plan: &ReadingPlan) -> Option<ModuleId> {
    plan.module
        .as_ref()
        .map(|module| ModuleId(module.clone()))
        .filter(|module| services.registry.module(module).is_some())
        .or_else(|| services.default_translation())
}

pub fn chapter_total(services: &AppServices, module: &ModuleId, books: &[i64]) -> u32 {
    let mut registry = services.registry.lock();
    books
        .iter()
        .map(|book| u32::from(registry.chapter_count_of(module, BookNumber(*book))))
        .sum()
}

pub fn readings_for_date(
    services: &AppServices,
    plan: &ReadingPlan,
    module: &ModuleId,
    date: NaiveDate,
) -> Result<Vec<PlannedChapter>> {
    plan.validate()?;
    let start = NaiveDate::parse_from_str(&plan.start_date, "%Y-%m-%d")
        .context("Неверная дата начала плана")?;
    ensure!(date >= start, "Выбранная дата раньше начала плана");
    let date_key = date.to_string();
    if let Some(day) = plan.completed.get(&date_key) {
        return Ok(day.readings.clone());
    }

    let mut registry = services.registry.lock();
    let mut result = Vec::with_capacity(plan.sections.len());
    for section in &plan.sections {
        let mut cycle = Vec::new();
        for book in &section.books {
            let count = registry.chapter_count_of(module, BookNumber(*book));
            ensure!(
                count > 0,
                "В модуле {module} отсутствует книга {} из секции «{}»",
                book,
                section.name
            );
            cycle.extend((1..=count).map(|chapter| (*book, chapter)));
        }
        ensure!(!cycle.is_empty(), "Секция «{}» пуста", section.name);

        // After the section editor changes, continue after the latest chapter
        // that was actually marked as read and still belongs to this section.
        // Calendar gaps remain gaps: every date advances the cyclic schedule.
        let last_read = plan
            .completed
            .iter()
            .filter_map(|(completed_date, day)| {
                let completed_date = NaiveDate::parse_from_str(completed_date, "%Y-%m-%d").ok()?;
                (completed_date < date).then_some((completed_date, day))
            })
            .flat_map(|(completed_date, day)| {
                day.readings
                    .iter()
                    .map(move |reading| (completed_date, reading))
            })
            .filter(|(_, reading)| section.books.contains(&reading.book))
            .max_by_key(|(completed_date, reading)| {
                (*completed_date, reading.section_id == section.id)
            });

        let index = if let Some((completed_date, reading)) = last_read {
            let base = cycle
                .iter()
                .position(|(book, chapter)| *book == reading.book && *chapter == reading.chapter)
                .unwrap_or(0);
            let elapsed = (date - completed_date).num_days().max(1) as usize;
            (base + elapsed) % cycle.len()
        } else {
            ((date - start).num_days() as usize) % cycle.len()
        };
        let (book, chapter) = cycle[index];
        result.push(PlannedChapter {
            section_id: section.id.clone(),
            section_name: section.name.clone(),
            book,
            chapter,
        });
    }
    Ok(result)
}

pub fn set_completed(
    plan: &mut ReadingPlan,
    date: NaiveDate,
    readings: Vec<PlannedChapter>,
    completed: bool,
) -> Result<()> {
    if completed {
        plan.completed
            .insert(date.to_string(), CompletedReadingDay { readings });
    } else {
        plan.completed.remove(&date.to_string());
    }
    app_state::reading_plan::save(plan)
}

pub fn earliest_missed_date(plan: &ReadingPlan, through: NaiveDate) -> Option<NaiveDate> {
    let start = NaiveDate::parse_from_str(&plan.start_date, "%Y-%m-%d").ok()?;
    if start > through {
        return None;
    }
    let mut date = start;
    while date <= through {
        if !plan.completed.contains_key(&date.to_string()) {
            return Some(date);
        }
        date = date.succ_opt()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule_with(
        plan: &ReadingPlan,
        date: NaiveDate,
        chapter_count: impl Fn(i64) -> u16,
    ) -> Vec<PlannedChapter> {
        let start = NaiveDate::parse_from_str(&plan.start_date, "%Y-%m-%d").unwrap();
        plan.sections
            .iter()
            .map(|section| {
                let cycle = section
                    .books
                    .iter()
                    .flat_map(|book| {
                        (1..=chapter_count(*book)).map(move |chapter| (*book, chapter))
                    })
                    .collect::<Vec<_>>();
                let (book, chapter) = cycle[(date - start).num_days() as usize % cycle.len()];
                PlannedChapter {
                    section_id: section.id.clone(),
                    section_name: section.name.clone(),
                    book,
                    chapter,
                }
            })
            .collect()
    }

    #[test]
    fn every_section_advances_one_chapter_and_wraps() {
        let plan = ReadingPlan::professor_horner("2026-12-01");
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let first = schedule_with(&plan, start, |_| 2);
        let second = schedule_with(&plan, start.succ_opt().unwrap(), |_| 2);
        assert_eq!(first.len(), 10);
        assert_eq!(first[0].chapter, 1);
        assert_eq!(second[0].chapter, 2);
        let wrapped = schedule_with(&plan, start + chrono::Days::new(10), |_| 2);
        assert_eq!(wrapped[0], first[0]);
    }

    #[test]
    fn earliest_gap_is_reported() {
        let mut plan = ReadingPlan::professor_horner("2026-12-01");
        plan.completed.insert(
            "2026-12-01".into(),
            CompletedReadingDay {
                readings: Vec::new(),
            },
        );
        assert_eq!(
            earliest_missed_date(&plan, NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()),
            NaiveDate::from_ymd_opt(2026, 12, 2)
        );
    }
}

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

pub fn add_section(draft: &mut ReadingPlan, name: String) {
    draft.sections.push(ReadingPlanSection {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        books: Vec::new(),
    });
}
pub fn remove_last_section(draft: &mut ReadingPlan) -> bool {
    if draft.sections.len() <= 1 {
        return false;
    }
    let removed = draft.sections.pop().unwrap();
    draft
        .sections
        .last_mut()
        .unwrap()
        .books
        .extend(removed.books);
    true
}
pub fn move_book(draft: &mut ReadingPlan, book: i64, target: usize) {
    if target >= draft.sections.len() {
        return;
    }
    for section in &mut draft.sections {
        section.books.retain(|candidate| *candidate != book);
    }
    draft.sections[target].books.push(book);
}

#[test]
fn moving_books_and_removing_sections_preserves_the_plan() {
    let mut plan = ReadingPlan::professor_horner("2026-01-01");
    let original = plan.sections.clone();
    let book = original[0].books[0];
    move_book(&mut plan, book, usize::MAX);
    assert_eq!(plan.sections, original);
    add_section(&mut plan, "test".into());
    move_book(&mut plan, book, original.len());
    assert!(!plan.sections[0].books.contains(&book));
    assert!(remove_last_section(&mut plan));
    assert_eq!(plan.sections.last().unwrap().books.last(), Some(&book));
    assert_eq!(
        plan.sections
            .iter()
            .flat_map(|s| &s.books)
            .filter(|b| **b == book)
            .count(),
        1
    );
}
