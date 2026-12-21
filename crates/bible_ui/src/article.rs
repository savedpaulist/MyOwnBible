//! Рендер статей: ContentBlock → нормализованный HTML для TextView
//! (architecture.md §6.3.3) и обратный разбор внутренних ссылок
//! `bibleown://…` (UI-сторона Link Router, §5.4).
//!
//! TextView (gpui-base) покрывает `a b i u s code mark img br`, заголовки,
//! списки, таблицы, blockquote, p/div — сериализатор выдаёт ровно это
//! подмножество. `<sup>` уже нормализован парсером (small/StrongRef);
//! здесь small-текст отдаём как есть (TextView sup не знает).
//!
//! Внутренние ссылки кодируются схемой `bibleown://`:
//! - `bibleown://bible/{book}/{chapter}/{verse}[/{end}]`
//! - `bibleown://dict/{module}/{topic}`   (topic percent-encoded)
//! - `bibleown://strongs/{topic}`         (topic percent-encoded)
//! - `bibleown://note/{relpath}`          (relpath percent-encoded)

use bible_domain::link::LinkTarget;
use bible_domain::ports::ModuleCatalog as _;
use gpui_kit::base::TextView;
use gpui_kit::{App, SharedString, Styled, px};

use crate::navigation;
use crate::services::app_services;

pub use shell::article_html::*;
/// TextView с типографикой чтения и обработкой ссылок (§6.3.3) — общий
/// рендер статей/комментариев для вкладок (article_tab) и панелей.
/// Ссылки кликабельны (follow_url), у ссылок на Писание — tooltip с
/// текстом стиха, текст выделяемый.
pub fn article_text_view(id: impl Into<gpui_kit::ElementId>, html: String, cx: &App) -> TextView {
    linked_text_view(TextView::html(id, html), cx)
        .scrollable(true)
        .size_full()
        .p_3()
}

/// Общие правила перехода и превью для статей и встроенных фрагментов.
pub(crate) fn linked_text_view(view: TextView, cx: &App) -> TextView {
    crate::verse_preview::with_preview(view)
        .selectable(true)
        .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
        .on_link_click(|url, _event, _window, cx| {
            follow_url(url, cx);
        })
}

/// Клик по ссылке в TextView: внутренние цели — через шину навигации,
/// внешние — системным браузером.
pub fn follow_url(url: &SharedString, cx: &mut App) {
    if let Some(topic) = url_to_strongs_topic(url) {
        // Strong's-ссылка: первый Strong's-словарь каталога.
        let dict = app_services(cx)
            .modules()
            .into_iter()
            .find(|m| m.kind == bible_domain::ports::ModuleKind::StrongsDictionary)
            .map(|m| m.id);
        if let Some(dict) = dict {
            navigation::request_open_topic(cx, dict, topic);
        }
        return;
    }
    match url_to_link_target(url) {
        Some(LinkTarget::Bible(reference)) => crate::verse_preview::follow(reference, None, cx),
        Some(LinkTarget::DictionaryEntry { module, topic }) => {
            navigation::request_open_topic(cx, module, topic);
        }
        Some(LinkTarget::Commentary { module, reference }) => {
            navigation::request_open_commentary(cx, module, reference);
        }
        Some(LinkTarget::Note(relpath)) => {
            navigation::request_open_note(cx, relpath);
        }
        Some(LinkTarget::ExternalUrl(_)) | None => {
            cx.open_url(url);
        }
        Some(_) => {}
    }
}
