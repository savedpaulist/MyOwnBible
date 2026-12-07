//! Persistent Professor Horner reading-plan configuration.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::paths;

/// Serializes normal plan edits against sync compare-and-replace.
pub static WRITE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingPlanSection {
    pub id: String,
    pub name: String,
    pub books: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedChapter {
    pub section_id: String,
    pub section_name: String,
    pub book: i64,
    pub chapter: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedReadingDay {
    pub readings: Vec<PlannedChapter>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingPlan {
    pub version: u32,
    /// ISO-8601 calendar date (`YYYY-MM-DD`).
    pub start_date: String,
    /// Preferred Bible module. A missing module is replaced explicitly in UI.
    pub module: Option<String>,
    pub sections: Vec<ReadingPlanSection>,
    #[serde(default)]
    pub completed: BTreeMap<String, CompletedReadingDay>,
}

impl ReadingPlan {
    pub fn professor_horner(start_date: impl Into<String>) -> Self {
        let sections = vec![
            section("gospels", "Евангелия и Деяния", &[470, 480, 490, 500, 510]),
            section("torah", "Тора", &[10, 20, 30, 40, 50]),
            section(
                "paul-1",
                "Послания Павла I",
                &[520, 530, 540, 550, 560, 570, 580, 650],
            ),
            section(
                "letters",
                "Послания и Откровение",
                &[
                    590, 600, 610, 620, 630, 640, 660, 670, 680, 690, 700, 710, 720, 730,
                ],
            ),
            section("wisdom", "Поэзия и мудрость", &[220, 250, 260, 240]),
            section("psalms", "Псалмы", &[230]),
            section("history-1", "Ранняя история", &[60, 70, 80, 90, 100]),
            section(
                "history-2",
                "Поздняя история",
                &[110, 120, 130, 140, 150, 160, 190],
            ),
            section(
                "prophets-major",
                "Большие пророки",
                &[290, 300, 310, 330, 340],
            ),
            section(
                "prophets-minor",
                "Малые пророки",
                &[350, 360, 370, 380, 390, 400, 410, 420, 430, 440, 450, 460],
            ),
        ];
        Self {
            version: FORMAT_VERSION,
            start_date: start_date.into(),
            module: None,
            sections,
            completed: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.start_date.trim().is_empty(),
            "Не указана дата начала плана"
        );
        ensure!(!self.sections.is_empty(), "В плане нет секций");
        ensure!(
            self.sections
                .iter()
                .all(|section| !section.books.is_empty()),
            "Есть пустые секции или нераспределённые книги"
        );
        let assigned = self
            .sections
            .iter()
            .flat_map(|section| section.books.iter().copied())
            .collect::<Vec<_>>();
        let unique = assigned.iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            assigned.len() == unique.len(),
            "Одна книга не может находиться в двух секциях"
        );
        let required = standard_books().iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            unique == required,
            "Есть пустые секции или нераспределённые книги"
        );
        Ok(())
    }

    pub fn is_completed(&self, date: &str) -> bool {
        self.completed.contains_key(date)
    }
}

fn section(id: &str, name: &str, books: &[i64]) -> ReadingPlanSection {
    ReadingPlanSection {
        id: id.to_string(),
        name: name.to_string(),
        books: books.to_vec(),
    }
}

pub fn standard_books() -> &'static [i64] {
    &[
        10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 190, 220, 230, 240,
        250, 260, 290, 300, 310, 330, 340, 350, 360, 370, 380, 390, 400, 410, 420, 430, 440, 450,
        460, 470, 480, 490, 500, 510, 520, 530, 540, 550, 560, 570, 580, 590, 600, 610, 620, 630,
        640, 650, 660, 670, 680, 690, 700, 710, 720, 730,
    ]
}

pub fn load_or_default(today: &str) -> ReadingPlan {
    load_at(&paths::reading_plan_file()).unwrap_or_else(|error| {
        log::warn!("load reading plan failed: {error:#}");
        ReadingPlan::professor_horner(today)
    })
}

pub fn load_at(path: &Path) -> Result<ReadingPlan> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let plan: ReadingPlan =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?;
    Ok(plan)
}

pub fn save(plan: &ReadingPlan) -> Result<()> {
    save_at(&paths::reading_plan_file(), plan)
}

pub fn save_at(path: &Path, plan: &ReadingPlan) -> Result<()> {
    let _guard = WRITE.lock();
    save_at_locked(path, plan)
}

pub fn save_at_locked(path: &Path, plan: &ReadingPlan) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(plan)?)?;
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plan_assigns_every_standard_book_exactly_once() {
        let plan = ReadingPlan::professor_horner("2026-12-07");
        plan.validate().unwrap();
        assert_eq!(plan.sections.len(), 10);
        assert_eq!(
            plan.sections
                .iter()
                .map(|section| section.books.len())
                .sum::<usize>(),
            66
        );
    }

    #[test]
    fn validation_rejects_empty_and_duplicate_sections() {
        let mut plan = ReadingPlan::professor_horner("2026-12-07");
        let moved = plan.sections[0].books[0];
        plan.sections[1].books.push(moved);
        assert!(plan.validate().is_err());
        plan.sections[1].books.pop();
        plan.sections[0].books.clear();
        assert!(plan.validate().is_err());
    }
}
