//! Application: сценарии использования, Link Router, навигация (architecture.md §5).
//!
//! Не зависит от GPUI. Представления получают данные через AppServices.

pub mod annotations;
pub mod article;
pub mod article_html;
pub mod bidi;
pub mod catalog;
pub mod chains;
pub mod interlinear;
pub mod layout;
pub mod module_import;
pub mod navigation;
pub mod note_buffer;
pub mod note_markup;
pub mod notes;
pub mod palette;
pub mod passages;
pub mod questions;
pub mod reading_plan;
pub mod reading_rows;
pub mod search;
pub mod semantic;
pub mod services;
pub mod settings;
pub mod sync;
pub mod tab_sync;
pub mod tags;
pub mod text;
pub mod themes;
pub mod verse_context;
pub mod verse_formatting;

#[cfg(test)]
mod fixtures;

pub use annotations::{
    BookAnnotations, VerseMarks, book_annotations, clear_annotation, clear_word_colors,
    remove_verse_comment, save_verse_comment, set_annotation, split_annotations, verse_comment,
    verse_comments,
};
pub use article::{
    ArticleViewModel, ReferenceViewModel, open_commentary, open_cross_references,
    open_dictionary_article,
};
pub use mybible::BookEntry;
pub use navigation::NavigationCommand;
pub use search::{SearchHit, SearchResultsViewModel, search_bible};
pub use services::{
    AppServices, BookViewModel, CurrentLocation, VerseItem, WordDescription, WordUsageBook,
    WordUsageHit, WordUsageViewModel, describe_word, open_book, redescribe, word_usage,
};
pub use verse_context::{VerseContextViewModel, cross_ref_marks, verse_context};
