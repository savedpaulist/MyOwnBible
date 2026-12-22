//! Панель поиска (architecture.md §6.5, этап 7).
//!
//! Поле запроса и фильтры источников и корпуса → поиск по готовым
//! FTS5-индексам на фоновом потоке. Результаты — виртуальный список
//! «Ин 3:16 · RST» + текст с подсветкой слов запроса; клик открывает
//! место в панели чтения (navigation::OpenBook).

use std::collections::BTreeSet;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use bible_domain::ids::{BookNumber, ModuleId, VerseRef};
use bible_domain::ports::{ModuleCatalog as _, ModuleKind};
use bible_domain::search::Corpus;

use crate::navigation::{self, OpenBook};
use crate::services::app_services_arc;
use shell::search::SearchMode;

#[derive(Clone, Copy)]
enum ResultKind {
    Bible,
    Dictionary,
    Commentary,
}

trait SearchModeLabel {
    fn label(self, cx: &App) -> SharedString;
}

impl SearchModeLabel for SearchMode {
    fn label(self, cx: &App) -> SharedString {
        crate::i18n::tr(
            cx,
            match self {
                Self::Exact => "Точное",
                Self::Partial => "Частичное",
                Self::Similar => "Похожее",
            },
        )
    }
}

#[derive(Clone, Copy)]
enum ResultRow {
    Category(ResultKind),
    Source(ResultKind, usize),
    Hit(ResultKind, usize, usize),
}

enum ResultAction {
    Verse(OpenBook),
    Topic(ModuleId, String),
    Commentary {
        module: ModuleId,
        reference: VerseRef,
        highlight_terms: Vec<String>,
    },
}

#[derive(Default)]
struct ResultRows {
    starts: Vec<(usize, ResultRow)>,
    len: usize,
}

impl ResultRows {
    fn push(&mut self, row: ResultRow, count: usize) {
        if count != 0 {
            self.starts.push((self.len, row));
            self.len += count;
        }
    }

    fn at(&self, index: usize) -> ResultRow {
        let entry = self.starts.partition_point(|(start, _)| *start <= index) - 1;
        let (start, row) = self.starts[entry];
        match row {
            ResultRow::Hit(kind, group, _) => ResultRow::Hit(kind, group, index - start),
            _ => row,
        }
    }
}

fn hit_count<T>(groups: &[shell::search::SearchModuleGroup<T>]) -> usize {
    groups.iter().map(|group| group.hits.len()).sum()
}

fn group_info<T>(group: &shell::search::SearchModuleGroup<T>) -> (&ModuleId, Option<&str>, usize) {
    (
        &group.module,
        group.description.as_deref(),
        group.hits.len(),
    )
}

pub struct SearchPanel {
    focus_handle: FocusHandle,
    query_input: Entity<InputState>,
    mobile_sources_open: bool,
    excluded_sources: BTreeSet<ModuleId>,
    source_categories: BTreeSet<&'static str>,
    excluded_books: BTreeSet<BookNumber>,
    result_list: ListState,
    result_list_dirty: bool,
    corpus: Corpus,
    search_mode: SearchMode,
    respect_diacritics: bool,
    ai: bool,
    loading_ai: bool,
    results: Option<shell::SearchResultsViewModel>,
    searching: bool,
    error: Option<String>,
    _search_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
    expanded_categories: BTreeSet<String>,
    expanded_sources: BTreeSet<String>,
}

struct SearchSourcesWindow {
    panel: Entity<SearchPanel>,
}

impl Render for SearchSourcesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = app_services_arc(cx)
            .settings()
            .interface_scale
            .clamp(0.8, 1.6);
        window.set_rem_size(px(16.0 * scale));
        let picker = self
            .panel
            .update(cx, |panel, cx| panel.render_source_picker(cx));
        crate::panel_window::frame(
            "Источники и книги поиска",
            "close-mobile-search-sources",
            cx,
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .p_3()
                .child(picker)
                .overflow_y_scrollbar(),
        )
    }
}

fn open_sources_window(panel: Entity<SearchPanel>, cx: &mut App) {
    if let Some(existing) = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<SearchSourcesWindow>())
    {
        let _ = existing.update(cx, |_, window, _| window.activate_window());
        return;
    }
    cx.defer(move |cx| {
        let options = crate::panel_window::options(
            cx,
            size(px(620.), px(720.)),
            size(px(420.), px(420.)),
            0.96,
        );
        if let Err(error) = gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|_| SearchSourcesWindow { panel })
        }) {
            log::error!("failed to open search sources window: {error:#}");
        }
    });
}

impl SearchPanel {
    fn ai_enabled(cx: &App) -> bool {
        let services = app_services_arc(cx);
        let settings = services.settings();
        settings.ai_search && shell::semantic::installed(&settings.modules_dir)
    }

    pub const NAME: &'static str = "search";

    fn placeholder(ai: bool) -> &'static str {
        crate::i18n::tr_static(if ai {
            "Опишите стих своими словами…"
        } else {
            "возлюбил* мир, \"благодать и истина\", G26…"
        })
    }

    fn set_ai(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.update(cx, |input, cx| {
            input.set_placeholder(Self::placeholder(enabled), window, cx);
        });
        if enabled != self.ai {
            self.ai = enabled;
            self._search_task = None;
            self.searching = false;
            self.loading_ai = false;
            self.error = None;
            self.results = None;
            self.result_list.reset(0);
        }
        cx.notify();
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ai = Self::ai_enabled(cx);
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(Self::placeholder(ai)));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &query_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.run_search(window, cx);
                } else if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        // Запрос из другой панели («Искать слово»/«Искать Strong's» в
        // секции «Слово», §6.4): подставляем запрос и сразу ищем. Панель
        // уже раскрыта WorkspaceView (reveal_search_panel).
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &navigation::SearchExecute, window, cx| {
                this.close_mobile_sources(cx);
                let query = event.query.clone();
                this.set_ai(false, window, cx); // Explicit word and Strong commands always use text search.
                this.corpus = Corpus::All;
                if event.bible_only {
                    this.excluded_sources = app_services_arc(cx)
                        .modules()
                        .into_iter()
                        .filter(|module| module.kind != ModuleKind::BibleTranslation)
                        .map(|module| module.id)
                        .collect();
                }
                this.query_input.update(cx, |input, cx| {
                    input.set_value(query, window, cx);
                });
                this.run_search(window, cx);
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::SettingsChanged, window, cx| {
                this.set_ai(Self::ai_enabled(cx), window, cx);
            },
        ));

        Self {
            focus_handle: cx.focus_handle(),
            query_input,
            mobile_sources_open: false,
            excluded_sources: BTreeSet::new(),
            source_categories: BTreeSet::new(),
            excluded_books: BTreeSet::new(),
            result_list: ListState::new(0, ListAlignment::Top, px(300.)),
            result_list_dirty: false,
            corpus: Corpus::All,
            search_mode: SearchMode::Partial,
            respect_diacritics: false,
            ai,
            loading_ai: false,
            results: None,
            searching: false,
            error: None,
            _search_task: None,
            _subscriptions: subscriptions,
            expanded_categories: BTreeSet::new(),
            expanded_sources: BTreeSet::new(),
        }
    }

    /// Запуск поиска: сам сценарий уходит на фоновый поток (построение
    /// индекса по новому модулю — секунды), панель показывает «Ищу…».
    fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_input = self.query_input.read(cx).value().to_string();
        if raw_input.trim().is_empty() {
            return;
        }
        let ai = self.ai;
        let input = if ai {
            raw_input.clone()
        } else {
            self.search_mode.query(&raw_input)
        };
        let services = app_services_arc(cx);
        remember(&services, &raw_input);
        let excluded = self.excluded_sources.clone();
        let excluded_books = self.excluded_books.clone();
        let corpus = self.corpus;
        let respect_diacritics = self.respect_diacritics;
        self.loading_ai = ai && !shell::semantic::loaded(&services.settings().modules_dir);
        self.searching = true;
        self.error = None;
        cx.notify();

        self._search_task = Some(cx.spawn_in(window, async move |this, window| {
            let mut first_result = true;
            loop {
                let search_services = services.clone();
                let input = input.clone();
                let raw_input = raw_input.clone();
                let excluded = excluded.clone();
                let excluded_books = excluded_books.clone();
                let result = window
                    .background_executor()
                    .spawn(async move {
                        if ai {
                            return shell::semantic::run(
                                &search_services,
                                &raw_input,
                                corpus,
                                &excluded,
                                &excluded_books,
                            );
                        }
                        let mut results = shell::search::search_sources(
                            &search_services,
                            &input,
                            corpus,
                            |id| !excluded.contains(id),
                        )?;
                        results.filter_hits(
                            &excluded_books,
                            respect_diacritics.then_some(raw_input.as_str()),
                        );
                        Ok::<_, anyhow::Error>(results)
                    })
                    .await;
                let waiting = match &result {
                    Ok(results) => results.building.clone(),
                    Err(_) => Vec::new(),
                };
                if this
                    .update_in(window, |this, _, cx| {
                        this.searching = false;
                        this.loading_ai = false;
                        match result {
                            Ok(results) => {
                                if first_result {
                                    this.result_list.reset(0);
                                }
                                this.result_list_dirty = true;
                                if ai {
                                    this.expanded_categories.insert("bible".into());
                                    if let [group] = results.verse_groups.as_slice() {
                                        this.expanded_sources.insert(group.module.0.clone());
                                    }
                                }
                                this.results = Some(results);
                                this.error = None;
                            }
                            Err(error) => {
                                log::error!("search failed: {error:#}");
                                this.error = Some(format!("{error:#}"));
                                this.results = None;
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                    || waiting.is_empty()
                {
                    break;
                }
                first_result = false;
                services.indexing().wait_for_completion(&waiting).await;
            }
        }));
    }

    fn highlighted_text(text: &str, terms: &[String], cx: &App) -> StyledText {
        let mut offset = 0;
        let highlights = text.split_whitespace().filter_map(|word| {
            let start = offset + text[offset..].find(word)?;
            offset = start + word.len();
            let normalized = bible_domain::normalize::normalize(
                word.trim_matches(|character: char| !character.is_alphanumeric()),
            );
            terms
                .iter()
                .any(|term| normalized.starts_with(term))
                .then_some((
                    start..offset,
                    HighlightStyle {
                        color: Some(cx.theme().list_highlight_foreground),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                ))
        });
        StyledText::new(text.to_owned()).with_highlights(highlights)
    }

    fn toggle_expanded(&mut self, key: String, is_category: bool, cx: &mut Context<Self>) {
        let set = if is_category {
            &mut self.expanded_categories
        } else {
            &mut self.expanded_sources
        };
        if !set.insert(key.clone()) {
            set.remove(&key);
        }
        self.result_list_dirty = true;
        cx.notify();
    }

    fn group_trigger(
        &self,
        key: String,
        title: String,
        count: usize,
        category: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let open = if category {
            self.expanded_categories.contains(&key)
        } else {
            self.expanded_sources.contains(&key)
        };
        let event_key = key.clone();
        h_flex()
            .id(ElementId::Name(format!("search-group-{key}").into()))
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .when(category, |style| style.bg(cx.theme().secondary))
            .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
            .child(expander_icon(open))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .text_size(px(crate::ui_scale::panel_font_size(
                        cx,
                        if category { 14.0 } else { 13.0 },
                    )))
                    .when(category, |style| style.font_weight(FontWeight::SEMIBOLD))
                    .child(title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 11.0)))
                    .text_color(cx.theme().muted_foreground)
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_expanded(event_key.clone(), category, cx);
            }))
    }

    fn source_tile(
        category: &'static str,
        open: bool,
        mobile: bool,
        cx: &mut Context<Self>,
        checkbox: impl IntoElement,
    ) -> Div {
        let font_size = crate::ui_scale::panel_font_size(cx, 15.0);
        // Let the grid drop columns as the text grows, even in a resized window.
        v_flex()
            .min_w_0()
            .when(mobile, |tile| tile.w_full())
            .when(!mobile, |tile| {
                tile.flex_grow_1()
                    .flex_basis(px((18. * font_size).max(270.)))
            })
            .border_1()
            .border_color(cx.theme().border)
            .rounded_lg()
            .bg(cx.theme().sidebar)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .when(mobile, |header| header.p_2())
                    .when(!mobile, |header| header.p_3())
                    .child(
                        h_flex()
                            .id(ElementId::Name(format!("source-tile-{category}").into()))
                            .flex_grow_1()
                            .flex_basis(px(10. * font_size))
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .hover(|style| style.text_color(cx.theme().accent))
                            .child(
                                Icon::new(if open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .xsmall(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal()
                                    .text_size(px(font_size))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::tr(cx, category)),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.source_categories.insert(category) {
                                    this.source_categories.remove(category);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_shrink_0().child(checkbox)),
            )
    }

    pub(crate) fn close_mobile_sources(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.mobile_sources_open {
            return false;
        }
        self.mobile_sources_open = false;
        cx.notify();
        true
    }

    fn render_source_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let mobile = crate::mobile::is_mobile_layout();
        let modules = app_services_arc(cx).modules();
        let all: BTreeSet<_> = modules
            .iter()
            .filter(|meta| source_category(meta.kind).is_some())
            .map(|meta| meta.id.clone())
            .collect();
        let mut picker = v_flex()
            .w_full()
            .gap(if mobile { px(8.) } else { px(16.) })
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_auto()
                            .min_w_0()
                            .text_size(px(crate::ui_scale::panel_font_size(cx, 18.0)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::i18n::tr(cx, "Источники")),
                    )
                    .child(
                        Button::new("sources-all")
                            .xsmall()
                            .label(crate::i18n::tr(cx, "Выбрать все"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.excluded_sources.clear();
                                this.run_search(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sources-none")
                            .xsmall()
                            .label(crate::i18n::tr(cx, "Снять все"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.excluded_sources = all.clone();
                                this.run_search(window, cx);
                                cx.notify();
                            })),
                    ),
            );
        let mut source_tiles =
            h_flex()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap(if mobile { px(8.) } else { px(12.) });
        for category in ["Библия", "Комментарии", "Словари"] {
            let open = self.source_categories.contains(category);
            let category_ids: Vec<_> = modules
                .iter()
                .filter(|meta| source_category(meta.kind) == Some(category))
                .map(|meta| meta.id.clone())
                .collect();
            let category_all = category_ids
                .iter()
                .all(|id| !self.excluded_sources.contains(id));
            let selected_count = category_ids
                .iter()
                .filter(|id| !self.excluded_sources.contains(*id))
                .count();
            if mobile && category_ids.is_empty() {
                continue;
            }
            let mut tile = Self::source_tile(
                category,
                open,
                mobile,
                cx,
                Checkbox::new(SharedString::from(format!("search-source-all-{category}")))
                    .label(if mobile {
                        format!(
                            "{}{} / {}",
                            if !category_all && selected_count > 0 {
                                "− "
                            } else {
                                ""
                            },
                            selected_count,
                            category_ids.len()
                        )
                    } else {
                        crate::i18n::tr(cx, "Все").to_string()
                    })
                    .checked(category_all)
                    .on_click(cx.listener(move |this, checked, window, cx| {
                        shell::search::select_group(
                            &mut this.excluded_sources,
                            &category_ids,
                            *checked,
                        );
                        this.run_search(window, cx);
                        cx.notify();
                    })),
            );
            if open {
                let mut list = filter_list(cx);
                for meta in modules
                    .iter()
                    .filter(|meta| source_category(meta.kind) == Some(category))
                {
                    let id = meta.id.clone();
                    let label = meta
                        .description
                        .as_ref()
                        .map_or_else(|| id.to_string(), |d| format!("{id} — {d}"));
                    list = list.child(
                        Checkbox::new(SharedString::from(format!("search-source-{id}")))
                            .label(label)
                            .checked(!self.excluded_sources.contains(&id))
                            .on_click(cx.listener(move |this, checked, window, cx| {
                                shell::search::select_group(
                                    &mut this.excluded_sources,
                                    std::slice::from_ref(&id),
                                    *checked,
                                );
                                this.run_search(window, cx);
                                cx.notify();
                            })),
                    );
                }
                tile = tile.child(list.overflow_y_scrollbar());
            }
            source_tiles = source_tiles.child(tile);
        }
        picker = picker.child(source_tiles).child(
            div()
                .mt_2()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 18.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::i18n::tr(cx, "Выбранные книги Библии")),
        );
        let books = app_services_arc(cx)
            .default_translation()
            .map(|module| app_services_arc(cx).books_of(&module))
            .unwrap_or_default();
        let mut book_tiles =
            h_flex()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap(if mobile { px(8.) } else { px(12.) });
        for (group, from, to) in BOOK_GROUPS {
            let group_books: Vec<_> = books
                .iter()
                .filter(|book| (*from..=*to).contains(&book.book_number))
                .cloned()
                .collect();
            if group_books.is_empty() {
                continue;
            }
            let open = self.source_categories.contains(group);
            let all_selected = group_books
                .iter()
                .all(|book| !self.excluded_books.contains(&BookNumber(book.book_number)));
            let all_books = group_books
                .iter()
                .map(|book| BookNumber(book.book_number))
                .collect::<Vec<_>>();
            let mut tile = Self::source_tile(
                group,
                open,
                mobile,
                cx,
                Checkbox::new(SharedString::from(format!("search-book-all-{group}")))
                    .label(if mobile {
                        let n = all_books
                            .iter()
                            .filter(|id| !self.excluded_books.contains(*id))
                            .count();
                        format!(
                            "{}{} / {}",
                            if !all_selected && n > 0 { "− " } else { "" },
                            n,
                            all_books.len()
                        )
                    } else {
                        crate::i18n::tr(cx, "Все").to_string()
                    })
                    .checked(all_selected)
                    .on_click(cx.listener(move |this, checked, window, cx| {
                        shell::search::select_group(&mut this.excluded_books, &all_books, *checked);
                        this.run_search(window, cx);
                        cx.notify();
                    })),
            );
            if open {
                let mut list = filter_list(cx);
                for book in group_books {
                    let number = BookNumber(book.book_number);
                    list = list.child(
                        Checkbox::new(SharedString::from(format!(
                            "search-book-{}",
                            book.book_number
                        )))
                        .label(book.long_name)
                        .checked(!self.excluded_books.contains(&number))
                        .on_click(cx.listener(
                            move |this, checked, window, cx| {
                                shell::search::select_group(
                                    &mut this.excluded_books,
                                    &[number],
                                    *checked,
                                );
                                this.run_search(window, cx);
                                cx.notify();
                            },
                        )),
                    );
                }
                tile = tile.child(list.overflow_y_scrollbar());
            }
            book_tiles = book_tiles.child(tile);
        }
        picker
            .child(book_tiles)
            .id("search-source-picker")
            .into_any_element()
    }

    fn result_row(&self, row: ResultRow, cx: &mut Context<Self>) -> AnyElement {
        let Some(results) = &self.results else {
            return div().into_any_element();
        };
        let (label, text, action) = match row {
            ResultRow::Category(kind) => {
                let (title, key, count) = match kind {
                    ResultKind::Bible => ("Библия", "bible", hit_count(&results.verse_groups)),
                    ResultKind::Dictionary => (
                        "Словари",
                        "dictionary",
                        hit_count(&results.dictionary_groups),
                    ),
                    ResultKind::Commentary => (
                        "Комментарии",
                        "commentary",
                        hit_count(&results.commentary_groups),
                    ),
                };
                return self
                    .group_trigger(
                        key.into(),
                        crate::i18n::tr(cx, title).to_string(),
                        count,
                        true,
                        cx,
                    )
                    .into_any_element();
            }
            ResultRow::Source(kind, group) => {
                let (id, description, count) = match kind {
                    ResultKind::Bible => group_info(&results.verse_groups[group]),
                    ResultKind::Dictionary => group_info(&results.dictionary_groups[group]),
                    ResultKind::Commentary => group_info(&results.commentary_groups[group]),
                };
                let title = description.map_or_else(|| id.to_string(), |d| format!("{id} — {d}"));
                return div()
                    .pl_3()
                    .child(self.group_trigger(id.to_string(), title, count, false, cx))
                    .into_any_element();
            }
            ResultRow::Hit(ResultKind::Bible, group, hit) => {
                let hit = &results.verse_groups[group].hits[hit];
                let action = ResultAction::Verse(OpenBook::at(
                    hit.module.clone(),
                    hit.book,
                    hit.chapter,
                    hit.verse,
                ));
                (
                    hit.relevance.map_or_else(
                        || hit.label.clone(),
                        |score| format!("{} · {:.3}", hit.label, score),
                    ),
                    crate::verse_formatting::format_text(&hit.text),
                    Some(action),
                )
            }
            ResultRow::Hit(ResultKind::Dictionary, group, hit) => {
                let hit = &results.dictionary_groups[group].hits[hit];
                let label = hit.lexeme.as_ref().map_or_else(
                    || hit.topic.clone(),
                    |word| format!("{} · {word}", hit.topic),
                );
                let action = ResultAction::Topic(hit.module.clone(), hit.topic.clone());
                (label, hit.snippet.clone(), Some(action))
            }
            ResultRow::Hit(ResultKind::Commentary, group, hit) => {
                let hit = &results.commentary_groups[group].hits[hit];
                let action = ResultAction::Commentary {
                    module: hit.module.clone(),
                    reference: VerseRef {
                        book: hit.book,
                        chapter: hit.chapter_from,
                        verse: hit.verse_from,
                        end_verse: hit.verse_to,
                    },
                    highlight_terms: results.highlight_terms.clone(),
                };
                (hit.label.clone(), hit.snippet.clone(), Some(action))
            }
        };
        div()
            .pl_7()
            .child(
                v_flex()
                    .id("search-hit")
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(action.is_some(), |row| {
                        row.cursor_pointer()
                            .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    })
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::panel_font_size(cx, 13.0)))
                            .child(Self::highlighted_text(&text, &results.highlight_terms, cx)),
                    )
                    .on_click(move |_, _, cx| match &action {
                        Some(ResultAction::Verse(open)) => {
                            navigation::request_open_book(cx, open.clone())
                        }
                        Some(ResultAction::Topic(module, topic)) => {
                            navigation::request_open_topic(cx, module.clone(), topic.clone())
                        }
                        Some(ResultAction::Commentary {
                            module,
                            reference,
                            highlight_terms,
                        }) => navigation::request_open_commentary_with_highlight(
                            cx,
                            module.clone(),
                            *reference,
                            highlight_terms.clone(),
                        ),
                        None => {}
                    }),
            )
            .into_any_element()
    }

    fn append_result_rows<T>(
        &self,
        rows: &mut ResultRows,
        kind: ResultKind,
        key: &str,
        groups: &[shell::search::SearchModuleGroup<T>],
    ) {
        if groups.is_empty() {
            return;
        }
        rows.push(ResultRow::Category(kind), 1);
        if self.expanded_categories.contains(key) {
            for (group, source) in groups.iter().enumerate() {
                rows.push(ResultRow::Source(kind, group), 1);
                if self.expanded_sources.contains(source.module.0.as_str()) {
                    rows.push(ResultRow::Hit(kind, group, 0), source.hits.len());
                }
            }
        }
    }

    fn render_results(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Копируем цвета (Hsla: Copy), чтобы не держать заимствование `cx`
        // во время вызовов `group_trigger(.., cx)` / `render_*_groups(cx)`.
        let (muted_fg, danger, accent) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.danger, theme.accent)
        };
        if let Some(error) = &self.error {
            let message = if crate::i18n::is_english(cx) {
                format!("Search error: {error:#}")
            } else {
                format!("Ошибка поиска: {error:#}")
            };
            return div()
                .p_4()
                .text_color(danger)
                .child(message)
                .into_any_element();
        }
        let Some(results) = &self.results else {
            let mut empty = v_flex().w_full().p_4().gap_3();
            if self.searching {
                empty = empty.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui_kit::component::progress::ProgressCircle::new(
                                "search-progress-empty",
                            )
                            .xsmall()
                            .loading(true)
                            .color(cx.theme().accent),
                        )
                        .child(div().text_color(muted_fg).child(crate::i18n::tr(
                            cx,
                            if self.loading_ai {
                                "Загрузка модели AI…"
                            } else {
                                "Выполняется поиск по модулям…"
                            },
                        ))),
                );
            }
            return empty
                .child(
                    div().text_color(muted_fg).child(if self.ai {
                        crate::i18n::tr(cx, "Опишите стих своими словами. Поиск по смыслу охватывает переводы Библии.")
                    } else if self.searching {
                        crate::i18n::tr(cx, "Первый поиск может занять больше времени: приложение подготавливает поисковые индексы.")
                    } else {
                        crate::i18n::tr(cx, "Введите слово, фразу в кавычках или Strong’s-номер. Поиск охватывает переводы, словари и комментарии.")
                    }),
                )
                .into_any_element();
        };

        let mut header = h_flex().w_full().flex_wrap().gap_2().items_center().pb_2();
        if self.searching {
            header = header
                .child(
                    gpui_kit::component::progress::ProgressCircle::new("search-progress-refresh")
                        .xsmall()
                        .loading(true)
                        .color(accent),
                )
                .child(
                    div()
                        .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                        .text_color(accent)
                        .child(crate::i18n::tr(
                            cx,
                            if self.loading_ai {
                                "Загрузка модели AI…"
                            } else {
                                "Обновляю результаты…"
                            },
                        )),
                );
        }
        header = header.child(
            div()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                .text_color(muted_fg)
                .child(if crate::i18n::is_english(cx) {
                    format!("Found: {}", results.hit_count)
                } else {
                    format!("Найдено: {}", results.hit_count)
                }),
        );
        if !results.fuzzy_corrections.is_empty() {
            let substitutions = results
                .fuzzy_corrections
                .iter()
                .map(|(typed, found)| format!("{typed} → {found}"))
                .collect::<Vec<_>>()
                .join(", ");
            header = header.child(
                div()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                    .text_color(accent)
                    .child(if crate::i18n::is_english(cx) {
                        format!("Typo correction: {substitutions}")
                    } else {
                        format!("С учётом опечатки: {substitutions}")
                    }),
            );
        }
        if !results.building.is_empty() {
            header = header.child(
                div()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                    .text_color(accent)
                    .child(if crate::i18n::is_english(cx) {
                        format!("Indexing: {}", results.building.join(", "))
                    } else {
                        format!("Индексируется: {}", results.building.join(", "))
                    }),
            );
        }

        if results.hit_count == 0 && results.building.is_empty() {
            return v_flex()
                .p_2()
                .child(header)
                .child(
                    div()
                        .p_3()
                        .text_color(muted_fg)
                        .child(crate::i18n::tr(cx, "Ничего не найдено")),
                )
                .into_any_element();
        }

        let mut rows = ResultRows::default();
        self.append_result_rows(&mut rows, ResultKind::Bible, "bible", &results.verse_groups);
        self.append_result_rows(
            &mut rows,
            ResultKind::Commentary,
            "commentary",
            &results.commentary_groups,
        );
        self.append_result_rows(
            &mut rows,
            ResultKind::Dictionary,
            "dictionary",
            &results.dictionary_groups,
        );
        if self.result_list_dirty || self.result_list.item_count() != rows.len {
            let top = self.result_list.logical_scroll_top();
            self.result_list.reset(rows.len);
            self.result_list.scroll_to(top);
            self.result_list_dirty = false;
        }
        let panel = cx.entity().downgrade();
        let results_list = list(self.result_list.clone(), move |index, _, cx| {
            div()
                .id(("search-result", index))
                .child(
                    panel
                        .update(cx, |panel, cx| panel.result_row(rows.at(index), cx))
                        .unwrap_or_else(|_| div().into_any_element()),
                )
                .into_any_element()
        })
        .size_full();
        v_flex()
            .size_full()
            .min_h_0()
            .p_2()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(results_list)
                    .vertical_scrollbar(&self.result_list),
            )
            .into_any_element()
    }
}

impl EventEmitter<PanelEvent> for SearchPanel {}

fn source_category(kind: ModuleKind) -> Option<&'static str> {
    match kind {
        ModuleKind::BibleTranslation => Some("Библия"),
        ModuleKind::Commentary => Some("Комментарии"),
        ModuleKind::StrongsDictionary | ModuleKind::GeneralDictionary => Some("Словари"),
        _ => None,
    }
}

const BOOK_GROUPS: &[(&str, i64, i64)] = &[
    ("Тора", 10, 50),
    ("Исторические книги", 60, 190),
    ("Поэтические книги", 220, 260),
    ("Большие пророки", 290, 330),
    ("Малые пророки", 340, 460),
    ("Евангелия и Деяния", 470, 510),
    ("Послания Павла", 520, 650),
    ("Соборные послания", 660, 720),
    ("Откровение", 730, 730),
];

impl Focusable for SearchPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for SearchPanel {
    fn panel_name(&self) -> &'static str {
        Self::NAME
    }
}

impl Panel for SearchPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::i18n::tr(cx, "Поиск")
    }
}

impl Render for SearchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mobile = crate::mobile::is_mobile_layout();
        let active = self.excluded_books.len()
            + self.excluded_sources.len()
            + usize::from(self.ai)
            + usize::from(self.respect_diacritics)
            + usize::from(self.search_mode != SearchMode::Partial);
        let theme = cx.theme();
        let modes = h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .child(
                Checkbox::new("search-ai")
                    .label("AI")
                    .checked(self.ai)
                    .on_click(cx.listener(|this, checked, window, cx| {
                        if *checked
                            && !shell::semantic::installed(
                                &app_services_arc(cx).settings().modules_dir,
                            )
                        {
                            if crate::mobile::is_mobile_layout() {
                                navigation::request_open_mobile_settings(cx);
                            } else {
                                crate::settings::open_settings_window(cx);
                            }
                            this.error = Some(
                                crate::i18n::tr(
                                    cx,
                                    "Скачайте модель в настройках → Общие → AI-поиск.",
                                )
                                .to_string(),
                            );
                            cx.notify();
                            return;
                        }
                        if let Err(error) = shell::settings::update(&app_services_arc(cx), |s| {
                            s.ai_search = *checked
                        }) {
                            this.error = Some(error.to_string());
                            cx.notify();
                            return;
                        }
                        this.set_ai(*checked, window, cx);
                    })),
            )
            .when(self.ai, |row| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(crate::i18n::tr(cx, "По смыслу · до 50 стихов")),
                )
            })
            .when(!self.ai, |row| {
                row.child(
                    Button::new("search-mode")
                        .when(crate::mobile::is_mobile_layout(), |b| b.h(px(48.)))
                        .xsmall()
                        .label(self.search_mode.label(cx))
                        .dropdown_menu({
                            let selected = self.search_mode;
                            let panel = cx.weak_entity();
                            move |mut menu, _, cx| {
                                for mode in
                                    [SearchMode::Exact, SearchMode::Partial, SearchMode::Similar]
                                {
                                    let panel = panel.clone();
                                    menu = menu.item(
                                        crate::mobile::menu_item(mode.label(cx))
                                            .checked(mode == selected)
                                            .on_click(move |_, _, cx| {
                                                _ = panel.update(cx, |this, cx| {
                                                    this.search_mode = mode;
                                                    cx.notify();
                                                });
                                            }),
                                    );
                                }
                                menu
                            }
                        }),
                )
                .child(
                    Checkbox::new("search-diacritics")
                        .label(if crate::mobile::is_mobile_layout() {
                            crate::mobile::text("Учитывать диакритику", "Match diacritics")
                        } else {
                            crate::i18n::tr_static("Уч.Диак.")
                        })
                        .when(!crate::mobile::is_mobile_layout(), |item| {
                            item.tooltip(crate::i18n::tr(cx, "Учитывать диакритику/огласовки"))
                        })
                        .checked(self.respect_diacritics)
                        .on_click(cx.listener(|this, checked, _window, cx| {
                            this.respect_diacritics = *checked;
                            cx.notify();
                        })),
                )
            });
        if self.mobile_sources_open {
            let title = crate::i18n::tr(cx, "Источники и книги поиска");
            return v_flex()
                .size_full()
                .min_h_0()
                .track_focus(&self.focus_handle)
                .child(
                    crate::panel_window::toolbar(title, cx).child(
                        Button::new("close-mobile-search-sources")
                            .ghost()
                            .w(px(crate::design::TOUCH_TARGET))
                            .h(px(crate::design::TOUCH_TARGET))
                            .icon(gpui_kit::assets::IconName::X)
                            .accessibility_label(crate::i18n::tr(cx, "Закрыть"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_mobile_sources(cx);
                            })),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .p_2()
                        .child(
                            v_flex()
                                .gap_3()
                                .child(modes)
                                .child(self.render_source_picker(cx)),
                        )
                        .overflow_y_scrollbar(),
                )
                .child(
                    Button::new("apply-filters")
                        .primary()
                        .w_full()
                        .h(px(48.))
                        .label(crate::i18n::tr_static("Готово"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_mobile_sources(cx);
                            this.run_search(window, cx);
                        })),
                );
        }

        v_flex()
            .size_full()
            .min_h_0()
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(theme.border)
                    // Row 1: query and the primary action. Pressing Enter in
                    // the input is wired to the same run_search path in new().
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(
                                Input::new(&self.query_input).when(mobile, |f| f.h(px(48.))),
                            ))
                            .child(
                                Button::new("search-run")
                                    .primary()
                                    .xsmall()
                                    .when(mobile, |b| b.h(px(48.)).px_3())
                                    .label(crate::i18n::tr(cx, "Найти"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.run_search(window, cx);
                                    })),
                            ),
                    )
                    .children(history_rows(&self.query_input, cx, Self::run_search))
                    // Row 2: source selection and reset.
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("search-sources")
                                    .xsmall()
                                    .when(mobile, |b| b.h(px(48.)))
                                    .label(if mobile {
                                        format!(
                                            "{} · {active}",
                                            crate::mobile::text("Фильтры", "Filters")
                                        )
                                    } else {
                                        crate::i18n::tr(cx, "Источники").to_string()
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if crate::mobile::is_mobile_layout() {
                                            this.mobile_sources_open = true;
                                            this.focus_handle.focus(window, cx);
                                            cx.notify();
                                        } else {
                                            open_sources_window(cx.entity(), cx);
                                        }
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("search-clear")
                                    .xsmall()
                                    .when(mobile, |b| b.h(px(48.)))
                                    .ghost()
                                    .label(crate::i18n::tr(cx, "Сбросить"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this._search_task = None;
                                        this.loading_ai = false;
                                        this.results = None;
                                        this.error = None;
                                        this.searching = false;
                                        this.result_list.reset(0);
                                        this.expanded_categories.clear();
                                        this.expanded_sources.clear();
                                        this.excluded_sources.clear();
                                        this.excluded_books.clear();
                                        this.query_input.update(cx, |input, cx| {
                                            input.set_value("", window, cx)
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                    // Row 3: one compact search-mode menu and diacritics.
                    .when(!mobile, |header| header.child(modes))
                    .when(
                        mobile && self.query_input.read(cx).value().is_empty(),
                        |header| {
                            header.child(
                                h_flex().gap_2().flex_wrap().children(
                                    [
                                        crate::mobile::text("свет", "light"),
                                        crate::mobile::text("«да будет»", "“let there”"),
                                        "G26",
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, example)| {
                                        Button::new(("sample", i))
                                            .ghost()
                                            .h(px(48.))
                                            .label(example)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let query =
                                                    example.replace(['«', '»', '“', '”'], "\"");
                                                this.query_input.update(cx, |field, cx| {
                                                    field.set_value(query, window, cx)
                                                });
                                                this.run_search(window, cx);
                                            }))
                                    }),
                                ),
                            )
                        },
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.render_results(cx)))
            .when(!crate::ui_scale::panel_font_family(cx).is_empty(), |root| {
                root.font_family(crate::ui_scale::panel_font_family(cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use shell::search::SearchMode;

    #[test]
    fn search_modes_build_stable_fts_queries() {
        assert_eq!(
            SearchMode::Exact.query("благодать и истина"),
            "\"благодать и истина\""
        );
        assert_eq!(SearchMode::Partial.query("благо мир"), "благо* мир*");
        assert_eq!(SearchMode::Partial.query("хром слеп"), "хром* слеп*");
        assert_eq!(SearchMode::Similar.query("благо мир"), "благо* OR мир*");
        assert_eq!(SearchMode::Partial.query("\"благо\""), "благо*");
    }
}

fn filter_list(cx: &App) -> Div {
    v_flex()
        .w_full()
        .max_h(px(260.))
        .p_2()
        .gap_1()
        .border_t_1()
        .border_color(cx.theme().border)
}

fn expander_icon(open: bool) -> impl IntoElement {
    Icon::new(if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    })
    .xsmall()
}

fn remember(services: &shell::services::AppServices, query: &str) {
    if let Some(db) = services.history() {
        if let Err(error) = db.remember_search(query) {
            log::warn!("save search history: {error:#}");
        }
    }
}

/// Live filters run on every edit. Wait for a pause so intermediate letters
/// don't become separate history rows. Enter or leaving the field commits now.
pub(crate) fn track_live<T: 'static>(input: &Entity<InputState>, cx: &mut Context<T>) {
    let mut pending = None;
    cx.subscribe(input, move |_, input, event: &InputEvent, cx| {
        let query = input.read(cx).value().trim().to_owned();
        match event {
            InputEvent::Change => {
                let services = app_services_arc(cx);
                let executor = cx.background_executor().clone();
                pending = (!query.is_empty()).then(|| {
                    executor.clone().spawn(async move {
                        executor.timer(std::time::Duration::from_secs(1)).await;
                        remember(&services, &query);
                    })
                });
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur if pending.take().is_some() => {
                remember(&app_services_arc(cx), &query);
            }
            _ => {}
        }
    })
    .detach();
}

/// Show the same unfiltered list everywhere. Only an explicit tap reruns a query.
pub(crate) fn history_rows<T: 'static>(
    input: &Entity<InputState>,
    cx: &Context<T>,
    run: fn(&mut T, &mut Window, &mut Context<T>),
) -> Option<AnyElement> {
    if !input.read(cx).value().trim().is_empty() {
        return None;
    }
    let rows = app_services_arc(cx).history()?.recent_searches().ok()?;
    if rows.is_empty() {
        return None;
    }
    Some(
        v_flex()
            .id("recent-searches")
            .w_full()
            .max_h(px(108.))
            .children(rows.into_iter().enumerate().map(|(index, query)| {
                let input = input.clone();
                div()
                    .id(("recent-query", index))
                    .w_full()
                    .flex_shrink_0()
                    .px_2()
                    .py_2()
                    .text_sm()
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().muted))
                    .child(query.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        remember(&app_services_arc(cx), &query);
                        input.update(cx, |state, cx| state.set_value(query.clone(), window, cx));
                        run(this, window, cx);
                    }))
            }))
            .overflow_y_scrollbar()
            .into_any_element(),
    )
}
