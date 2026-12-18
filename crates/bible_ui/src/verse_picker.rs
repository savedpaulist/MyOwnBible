use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::Duration,
};

use crate::chapter_cache::{ChapterCache, Lookup};
use bible_domain::{
    ids::{BookNumber, ModuleId, VerseRef},
    ports::{ModuleCatalog as _, ModuleKind, VerseSource as _},
    search::Corpus,
};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shell::BookEntry;

use crate::services::{app_services, app_services_arc};

fn parse_reference_queries(
    services: &shell::services::AppServices,
    input: &str,
) -> Vec<bible_domain::reference::Reference> {
    let registry = services.registry.lock();
    // Exact names and built-in aliases win and yield one unambiguous book.
    if let Some(reference) =
        bible_domain::reference::parse(input, |name| registry.lookup_book(name))
    {
        return vec![reference];
    }

    // A fragment can legitimately match several books. Keep all of them so
    // `Ио 1 1`, for example, never silently jumps to an arbitrary first book.
    let mut references = registry
        .book_entries()
        .iter()
        .filter_map(|book| {
            bible_domain::reference::parse(input, |name| {
                let needle = bible_domain::reference::normalize_book_key(name);
                let short = bible_domain::reference::normalize_book_key(&book.short_name);
                let long = bible_domain::reference::normalize_book_key(&book.long_name);
                (!needle.is_empty()
                    && (short.starts_with(&needle)
                        || long.starts_with(&needle)
                        || fuzzy_search::matches(&needle, &short)
                        || fuzzy_search::matches(&needle, &long)
                        || short.contains(&needle)
                        || long.contains(&needle)))
                .then_some(book.book_number)
            })
        })
        .collect::<Vec<_>>();
    references.sort_unstable();
    references.dedup();
    references
}

fn reference_hits(
    services: &shell::services::AppServices,
    references: &[bible_domain::reference::Reference],
) -> anyhow::Result<Vec<shell::search::SearchHit>> {
    let modules = services
        .registry
        .modules()
        .into_iter()
        .filter(|meta| meta.kind == ModuleKind::BibleTranslation)
        .map(|meta| meta.id)
        .collect::<Vec<_>>();
    let english =
        services.settings.read().interface_language == shell::settings::InterfaceLanguage::English;
    let mut registry = services.registry.lock();
    let mut hits = Vec::new();
    for reference in references {
        for module in &modules {
            let Some(book) = registry
                .books_of(module)
                .into_iter()
                .find(|book| book.book_number == reference.book_number)
            else {
                continue;
            };
            for (chapter, verse, text) in
                registry.verses_of_book(module, BookNumber(reference.book_number))?
            {
                if chapter != reference.chapter {
                    continue;
                }
                if let Some(start) = reference.verse {
                    let end = reference.end_verse.unwrap_or(start);
                    if !(start..=end).contains(&verse) {
                        continue;
                    }
                }
                hits.push(shell::search::SearchHit {
                    module: module.clone(),
                    book: BookNumber(reference.book_number),
                    chapter,
                    verse,
                    text,
                    label: format!(
                        "{} {chapter}:{verse}",
                        shell::services::localized_names(&book, english)
                            .map(|n| n.1)
                            .unwrap_or(&book.short_name)
                    ),
                });
            }
        }
    }
    // Keep deterministic ordering; the active module is promoted by the UI.
    hits.sort_by(|left, right| {
        left.module
            .cmp(&right.module)
            .then_with(|| left.book.cmp(&right.book))
            .then_with(|| left.chapter.cmp(&right.chapter))
            .then_with(|| left.verse.cmp(&right.verse))
    });
    Ok(hits)
}

#[derive(Clone)]
pub(crate) struct PickedVerse {
    pub module: ModuleId,
    pub reference: VerseRef,
}

impl PickedVerse {
    pub(crate) fn label(&self, cx: &App) -> String {
        let book_label = crate::i18n::short_book(self.reference.book.0, cx)
            .map(str::to_owned)
            .or_else(|| {
                app_services(cx)
                    .registry
                    .lock()
                    .books_of(&self.module)
                    .into_iter()
                    .find(|book| book.book_number == self.reference.book.0)
                    .map(|book| book.short_name)
            })
            .unwrap_or_else(|| "Неизвестная книга".to_owned());
        format!(
            "{book_label} {}:{}{}",
            self.reference.chapter,
            self.reference.verse,
            self.reference
                .end_verse
                .filter(|end| *end > self.reference.verse)
                .map(|end| format!("–{end}"))
                .unwrap_or_default()
        )
    }
}

type Confirm = Rc<dyn Fn(PickedVerse, &mut Window, &mut App) -> anyhow::Result<()>>;

pub(crate) fn open(
    title: &'static str,
    preferred: Option<ModuleId>,
    confirm: impl Fn(PickedVerse, &mut Window, &mut App) -> anyhow::Result<()> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    open_picker(
        title,
        preferred,
        Rc::new(confirm),
        !crate::mobile::is_mobile_layout(),
        None,
        window,
        cx,
    );
}

fn open_picker(
    title: &'static str,
    preferred: Option<ModuleId>,
    confirm: Confirm,
    focus_search: bool,
    assertion: Option<Entity<InputState>>,
    window: &mut Window,
    cx: &mut App,
) {
    let picker = cx.new(|cx| {
        let mut picker = VersePicker::new(preferred, confirm, window, cx);
        picker.assertion = assertion;
        picker
    });
    let initial_focus = Cell::new(focus_search);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            picker
                .read(cx)
                .input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
        let back = picker.clone();
        dialog
            .title(title)
            .width(px(820.))
            .when(crate::mobile::is_mobile_layout(), |dialog| {
                dialog
                    .margin_top(px(36.))
                    .on_cancel(move |event, window, cx| {
                        !matches!(event, ClickEvent::Keyboard(_))
                            || !back.update(cx, |picker, cx| picker.back(window, cx))
                    })
            })
            .child(picker.clone())
    });
}

/// Pick a target for a personal parallel reference. `source` may cover a
/// consecutive range; it is stored as one MyBible-compatible record.
pub(crate) fn open_for_personal_cross_ref(
    source: VerseRef,
    preferred: Option<ModuleId>,
    window: &mut Window,
    cx: &mut App,
) {
    open_picker(
        "Добавить параллельное место",
        preferred,
        Rc::new(move |picked, _, cx| {
            shell::verse_context::add_user_cross_ref(app_services(cx), source, picked.reference)?;
            crate::navigation::verse_action_done(cx);
            crate::navigation::notify_annotations_changed(cx);
            Ok(())
        }),
        false,
        None,
        window,
        cx,
    );
}

/// Uses the same results, book grid, range validation and preview as personal references.
pub(crate) fn open_for_graph(
    title: &'static str,
    preferred: Option<ModuleId>,
    confirm: impl Fn(PickedVerse, String, &mut App) -> anyhow::Result<()> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let thought =
        cx.new(|cx| InputState::new(window, cx).placeholder("Мысль к стиху (необязательно)"));
    let value = thought.clone();
    open_picker(
        title,
        preferred,
        Rc::new(move |picked, _, cx| {
            let text = value.read(cx).value().trim().to_owned();
            confirm(picked, text, cx)
        }),
        false,
        Some(thought),
        window,
        cx,
    );
}

/// Append a Scripture address to an existing comma-separated field.
pub(crate) fn append_to_field(
    input: Entity<InputState>,
    title: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    open(
        title,
        None,
        move |picked, window, cx| {
            let reference = bible_domain::reference::Reference {
                book_number: picked.reference.book.0,
                chapter: picked.reference.chapter,
                verse: Some(picked.reference.verse),
                end_verse: picked.reference.end_verse,
            };
            let label = picked.label(cx);
            let address = if crate::chains::parse_refs_input(app_services(cx), &label)
                .is_ok_and(|refs| refs == [reference.clone()])
            {
                label
            } else {
                bible_domain::chains::reference_to_compact(&reference)
            };
            input.update(cx, |input, cx| {
                let current = input.value();
                let current = current.trim().trim_end_matches(',').trim_end();
                let value = if current.is_empty() {
                    address
                } else {
                    format!("{current}, {address}")
                };
                input.set_value(value, window, cx);
            });
            Ok(())
        },
        window,
        cx,
    );
}

#[derive(Clone)]
struct PreviewRow {
    picked: PickedVerse,
    text: PreviewText,
}

#[derive(Clone)]
struct PreviewText {
    raw: String,
    display: OnceCell<(SharedString, bool)>,
}

impl PreviewText {
    fn new(raw: String) -> Self {
        Self {
            raw,
            display: OnceCell::new(),
        }
    }

    fn display(&self) -> &(SharedString, bool) {
        self.display.get_or_init(|| {
            let text = crate::verse_preview::plain_text(&self.raw);
            let rtl = crate::bidi::is_hebrew_paragraph(&text);
            (text.into(), rtl)
        })
    }
}

struct PickerHit {
    picked: PickedVerse,
    label: SharedString,
    text: PreviewText,
}

fn picker_hits(hits: Vec<shell::search::SearchHit>) -> Rc<Vec<PickerHit>> {
    Rc::new(
        hits.into_iter()
            .map(|hit| PickerHit {
                label: format!("{} · {}", hit.label, hit.module).into(),
                picked: PickedVerse {
                    module: hit.module,
                    reference: VerseRef::single(hit.book, hit.chapter, hit.verse),
                },
                text: PreviewText::new(hit.text),
            })
            .collect(),
    )
}

struct VersePicker {
    input: Entity<InputState>,
    reference_input: Entity<InputState>,
    modules: Vec<ModuleId>,
    module: Option<ModuleId>,
    books: Vec<BookEntry>,
    book: Option<BookEntry>,
    chapters: Vec<u16>,
    chapter: Option<u16>,
    verses: Vec<u16>,
    list: ListState,
    preview_list: ListState,
    preview_rows: Rc<Vec<(u16, u16)>>,
    preview_cache: Option<Rc<ChapterCache<PreviewText>>>,
    preview_task: Option<Task<()>>,
    pending: Option<PreviewRow>,
    range_end: Entity<InputState>,
    assertion: Option<Entity<InputState>>,
    selected: Option<PickedVerse>,
    hits: Rc<Vec<PickerHit>>,
    reference_hits: Rc<Vec<PickerHit>>,
    reference_list: ListState,
    reference_searching: bool,
    reference_error: Option<String>,
    searching: bool,
    indexing: bool,
    search_error: Option<String>,
    save_error: Option<String>,
    confirm: Confirm,
    search: Option<Task<()>>,
    reference_search: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl VersePicker {
    fn new(
        preferred: Option<ModuleId>,
        confirm: Confirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Поиск по всем переводам Библии"))
        });
        let reference_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(crate::i18n::tr_static("Рим 6:14")));
        let search_subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.search(window, cx);
            }
        });
        let reference_subscription =
            cx.subscribe_in(&reference_input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_reference(window, cx);
                }
            });
        let services = app_services(cx);
        let preferred = preferred
            .or_else(|| {
                services
                    .current_location
                    .lock()
                    .as_ref()
                    .map(|loc| loc.module.clone())
            })
            .or_else(|| services.default_translation());
        let modules = crate::verse_preview::bible_modules(cx);
        let module = preferred
            .filter(|id| modules.contains(id))
            .or_else(|| modules.first().cloned());
        let books = module
            .as_ref()
            .map(|id| services.registry.lock().books_of(id))
            .unwrap_or_default();
        Self {
            input,
            reference_input,
            modules,
            module,
            books,
            book: None,
            chapters: Vec::new(),
            chapter: None,
            verses: Vec::new(),
            list: ListState::new(
                0,
                ListAlignment::Top,
                px(if crate::mobile::is_mobile_layout() {
                    96.
                } else {
                    350.
                }),
            ),
            preview_list: ListState::new(
                0,
                ListAlignment::Top,
                px(if crate::mobile::is_mobile_layout() {
                    96.
                } else {
                    340.
                }),
            ),
            preview_rows: Rc::default(),
            preview_cache: None,
            preview_task: None,
            pending: None,
            assertion: None,
            range_end: cx.new(|cx| {
                InputState::new(window, cx).placeholder("По стих включительно (необязательно)")
            }),
            selected: None,
            hits: Rc::default(),
            reference_hits: Rc::default(),
            reference_list: ListState::new(
                0,
                ListAlignment::Top,
                px(if crate::mobile::is_mobile_layout() {
                    96.
                } else {
                    340.
                }),
            ),
            reference_searching: false,
            reference_error: None,
            searching: false,
            indexing: false,
            search_error: None,
            save_error: None,
            confirm,
            search: None,
            reference_search: None,
            _subscriptions: vec![search_subscription, reference_subscription],
        }
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.hits = Rc::default();
        self.list.reset(0);
        self.save_error = None;
        self.search_error = None;
        self.indexing = false;
        let query = self.input.read(cx).value().trim().to_owned();
        self.searching = !query.is_empty();
        cx.notify();
        if query.is_empty() {
            return;
        }
        let services = app_services_arc(cx);
        self.search = Some(cx.spawn_in(window, async move |this, window| {
            let executor = window.background_executor().clone();
            executor.timer(Duration::from_millis(220)).await;
            loop {
                let (search_services, query) = (services.clone(), query.clone());
                let result = executor
                    .spawn(async move {
                        shell::search::search_translations_partial(
                            &search_services,
                            &query,
                            Corpus::All,
                        )
                    })
                    .await;
                let pending = result
                    .as_ref()
                    .map(|results| results.building.clone())
                    .unwrap_or_default();
                if this
                    .update_in(window, |this, _, cx| {
                        this.searching = false;
                        this.indexing = !pending.is_empty();
                        match result {
                            Ok(results) => {
                                this.list.reset(results.hits.len());
                                this.hits = picker_hits(results.hits);
                            }
                            Err(error) => this.search_error = Some(error.to_string()),
                        }
                        cx.notify();
                    })
                    .is_err()
                    || pending.is_empty()
                {
                    break;
                }
                services.index_building.wait_for_completion(&pending).await;
            }
        }));
    }

    fn search_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reference_search = None;
        self.reference_hits = Rc::default();
        self.reference_list.reset(0);
        self.reference_error = None;
        let query = self.reference_input.read(cx).value().trim().to_owned();
        self.reference_searching = !query.is_empty();
        cx.notify();
        if query.is_empty() {
            return;
        }
        let services = app_services_arc(cx);
        self.reference_search = Some(cx.spawn_in(window, async move |this, window| {
            let executor = window.background_executor().clone();
            executor.timer(Duration::from_millis(120)).await;
            let result = executor
                .spawn(async move {
                    let references = parse_reference_queries(&services, &query);
                    anyhow::ensure!(!references.is_empty(), "Ссылка не распознана.");
                    reference_hits(&services, &references)
                })
                .await;
            let _ = this.update_in(window, |this, _, cx| {
                this.reference_searching = false;
                match result {
                    Ok(mut hits) => {
                        // The selected module is a priority, never a filter.
                        // It starts as the module of the reader tab that
                        // opened this dialog.
                        if let Some(preferred) = &this.module {
                            hits.sort_by_key(|hit| hit.module != *preferred);
                        }
                        this.reference_list.reset(hits.len());
                        this.reference_hits = picker_hits(hits);
                    }
                    Err(error) => this.reference_error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
    }

    fn pick_module(&mut self, module: ModuleId, cx: &mut Context<Self>) {
        if self.module.as_ref() == Some(&module) {
            return;
        }
        let book = self.book.as_ref().map(|book| book.book_number);
        let chapter = self.chapter;
        let verse = self.selected.as_ref().map(|picked| picked.reference.verse);
        self.books = app_services(cx).registry.lock().books_of(&module);
        self.module = Some(module);
        if let Some(entry) = self
            .books
            .iter()
            .find(|entry| Some(entry.book_number) == book)
            .cloned()
        {
            self.pick_book(entry, cx);
            if let Some(chapter) = chapter.filter(|chapter| self.chapters.contains(chapter)) {
                self.pick_chapter(chapter, cx);
                if let Some(verse) = verse.filter(|verse| self.verses.contains(verse)) {
                    self.select_numbered_verse(verse, cx);
                }
            }
        } else {
            self.reset_book();
        }
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pending.take().is_some() {
            self.save_error = None;
        } else if !self.input.read(cx).value().is_empty() {
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
        } else if !self.reference_input.read(cx).value().is_empty() {
            self.reference_input
                .update(cx, |input, cx| input.set_value("", window, cx));
        } else if self.book.is_some() {
            self.reset_book();
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn reset_book(&mut self) {
        self.book = None;
        self.chapter = None;
        self.selected = None;
        self.preview_task = None;
        self.preview_cache = None;
        self.preview_rows = Rc::default();
        self.preview_list.reset(0);
    }

    fn pick_book(&mut self, book: BookEntry, cx: &mut Context<Self>) {
        let Some(module) = self.module.clone() else {
            return;
        };
        let number = BookNumber(book.book_number);
        let count = app_services(cx)
            .registry
            .lock()
            .chapter_count_of(&module, number);
        self.reset_book();
        self.chapters = (1..=count).collect();
        self.book = Some(book);
        if count > 0 {
            self.pick_chapter(1, cx);
        }
        let services = app_services_arc(cx);
        let source = module.clone();
        let job = cx
            .background_executor()
            .spawn_with_priority(Priority::High, async move {
                services.registry.verse_index(&source, number)
            });
        self.preview_task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let rows = result.unwrap_or_else(|error| {
                    this.save_error = Some(error.to_string());
                    Vec::new()
                });
                this.preview_cache = Some(ChapterCache::new(
                    module,
                    cx.entity_id(),
                    &this.preview_list,
                    rows.iter().map(|(chapter, _)| Some((number, *chapter))),
                    |_, _, raw| {
                        let text = PreviewText::new(raw);
                        text.display();
                        text
                    },
                ));
                this.preview_list
                    .reset_with_uniform_height(rows.len(), px(84.));
                this.preview_rows = Rc::new(rows);
                this.preview_task = None;
                let verse = this.selected.as_ref().map(|picked| picked.reference.verse);
                this.scroll_to(this.chapter.unwrap_or(1), verse, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn pick_chapter(&mut self, chapter: u16, cx: &mut Context<Self>) {
        let (Some(book), Some(module)) = (&self.book, &self.module) else {
            return;
        };
        self.verses = if self.preview_rows.is_empty() {
            app_services(cx).registry.lock().verse_numbers_of(
                module,
                BookNumber(book.book_number),
                chapter,
            )
        } else {
            let start = self.preview_rows.partition_point(|&(ch, _)| ch < chapter);
            self.preview_rows[start..]
                .iter()
                .take_while(|(ch, _)| *ch == chapter)
                .map(|&(_, v)| v)
                .collect()
        };
        self.chapter = Some(chapter);
        self.selected = None;
        self.scroll_to(chapter, None, cx);
        cx.notify();
    }

    fn select_numbered_verse(&mut self, verse: u16, cx: &mut Context<Self>) {
        let (Some(book), Some(module), Some(chapter)) = (&self.book, &self.module, self.chapter)
        else {
            return;
        };
        self.select_verse(
            PickedVerse {
                module: module.clone(),
                reference: VerseRef::single(BookNumber(book.book_number), chapter, verse),
            },
            cx,
        );
    }

    fn scroll_to(&self, chapter: u16, verse: Option<u16>, cx: &mut App) {
        let index = self
            .preview_rows
            .partition_point(|&(ch, v)| (ch, v) < (chapter, verse.unwrap_or_default()));
        if self
            .preview_rows
            .get(index)
            .is_some_and(|&(ch, v)| ch == chapter && verse.is_none_or(|n| n == v))
        {
            if let Some(cache) = &self.preview_cache {
                cache.prioritize(index, cx);
            }
            self.preview_list.scroll_to(ListOffset {
                item_ix: index,
                offset_in_item: px(0.),
            });
        }
    }

    fn select_verse(&mut self, picked: PickedVerse, cx: &mut Context<Self>) {
        let reference = picked.reference;
        if self.chapter != Some(reference.chapter) {
            self.pick_chapter(reference.chapter, cx);
        }
        self.scroll_to(reference.chapter, Some(reference.verse), cx);
        self.selected = Some(picked);
        cx.notify();
    }

    fn choose(&mut self, picked: PickedVerse, cx: &mut Context<Self>) {
        self.scroll_to(picked.reference.chapter, Some(picked.reference.verse), cx);
        let text = self
            .preview_cache
            .as_ref()
            .filter(|_| {
                self.module.as_ref() == Some(&picked.module)
                    && self
                        .book
                        .as_ref()
                        .is_some_and(|b| b.book_number == picked.reference.book.0)
            })
            .and_then(|cache| {
                let index = self
                    .preview_rows
                    .binary_search(&(picked.reference.chapter, picked.reference.verse))
                    .ok()?;
                cache
                    .cached(index, picked.reference.verse)
                    .map(|t| (*t).clone())
            })
            .or_else(|| {
                app_services(cx)
                    .registry
                    .verse_range(&picked.module, &picked.reference)
                    .ok()
                    .map(PreviewText::new)
            })
            .unwrap_or_else(|| PreviewText::new(String::new()));
        self.pending = Some(PreviewRow { picked, text });
        self.save_error = None;
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = &self.pending else { return };
        let mut picked = row.picked.clone();
        let end = self.range_end.read(cx).value().trim().to_owned();
        if !end.is_empty() {
            match end.parse::<u16>() {
                Ok(end) if end >= picked.reference.verse => {
                    let last =
                        VerseRef::single(picked.reference.book, picked.reference.chapter, end);
                    if !app_services(cx)
                        .registry
                        .verse_range(&picked.module, &last)
                        .is_ok_and(|text| !text.trim().is_empty())
                    {
                        self.save_error =
                            Some("Последний стих отсутствует в выбранной главе.".into());
                        cx.notify();
                        return;
                    }
                    picked.reference.end_verse = Some(end);
                }
                _ => {
                    self.save_error = Some("Последний стих должен быть не меньше первого.".into());
                    cx.notify();
                    return;
                }
            }
        }
        self.commit(picked, window, cx);
    }

    fn commit(&mut self, picked: PickedVerse, window: &mut Window, cx: &mut Context<Self>) {
        match (self.confirm)(picked, window, cx) {
            Ok(()) => window.close_dialog(cx),
            Err(error) => {
                self.save_error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let rows = self.preview_rows.clone();
        let selected = self.selected.as_ref().map(|picked| picked.reference);
        if rows.is_empty() {
            return div()
                .p_2()
                .child(if self.preview_task.is_some() {
                    "Загрузка стихов…"
                } else {
                    "Стихи отсутствуют."
                })
                .into_any_element();
        }
        let cache = self.preview_cache.as_ref().expect("installed preview rows");
        let frame = cache.frame(cx);
        let module = self.module.clone().expect("preview module");
        let book = BookNumber(self.book.as_ref().expect("preview book").book_number);
        div()
            .relative()
            .size_full()
            .child(
                list(self.preview_list.clone(), move |index, _, cx| {
                    let (chapter, verse) = rows[index];
                    let new_chapter = index == 0 || rows[index - 1].0 != chapter;
                    let picked = PickedVerse {
                        module: module.clone(),
                        reference: VerseRef::single(book, chapter, verse),
                    };
                    let weak = weak.clone();
                    let preview = match frame.verse(index, verse) {
                        Lookup::Ready(text) => text,
                        Lookup::Pending => {
                            return div()
                                .w_full()
                                .h(px(84.))
                                .p_2()
                                .child(format!("{chapter}:{verse} …"))
                                .into_any_element();
                        }
                        Lookup::Missing => {
                            return div()
                                .p_2()
                                .child(format!("{chapter}:{verse} — текст недоступен"))
                                .into_any_element();
                        }
                    };
                    let (text, rtl) = preview.display();
                    v_flex()
                        .id(("browse-verse-row", index))
                        .p_2()
                        .gap_1()
                        .bg(if selected == Some(picked.reference) {
                            cx.theme().accent.opacity(0.22)
                        } else {
                            transparent_black()
                        })
                        .cursor_pointer()
                        .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                        .children(new_chapter.then(|| {
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Глава {chapter}"))
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{chapter}:{} · {}",
                                    picked.reference.verse, picked.module
                                )),
                        )
                        .child(
                            div()
                                .when(*rtl, |text| text.text_right())
                                .child(text.clone()),
                        )
                        .on_click(move |_, _, cx| {
                            let _ =
                                weak.update(cx, |this, cx| this.select_verse(picked.clone(), cx));
                        })
                        .into_any_element()
                })
                .size_full(),
            )
            .vertical_scrollbar(&self.preview_list)
            .into_any_element()
    }

    fn render_confirmation(&self, row: &PreviewRow, cx: &mut Context<Self>) -> AnyElement {
        let (text, rtl) = row.text.display();
        let label = row.picked.label(cx);
        v_flex()
            .size_full()
            .gap_2()
            .child(Input::new(&self.range_end))
            .children(self.assertion.as_ref().map(Input::new))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{label} · {}", row.picked.module)),
            )
            .child(
                div()
                    .id("confirm-verse-text")
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .when(*rtl, |text| text.text_right())
                    .child(text.clone())
                    .overflow_y_scrollbar(),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("verse-confirm-back")
                            .ghost()
                            .icon(gpui_kit::assets::IconName::ArrowLeft)
                            .label(crate::i18n::tr_static("← Назад").trim_start_matches("← "))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending = None;
                                this.save_error = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("verse-confirm-add")
                            .primary()
                            .label(crate::i18n::tr_static("Добавить"))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_dropdown<T: Clone + PartialEq + ToString + 'static>(
        id: &'static str,
        label: &'static str,
        options: Vec<T>,
        selected: Option<T>,
        cx: &mut Context<Self>,
        choose: fn(&mut Self, T, &mut Context<Self>),
    ) -> AnyElement {
        let caption = selected
            .as_ref()
            .map_or_else(|| label.to_owned(), |item| item.to_string());
        let weak = cx.weak_entity();
        v_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::tr_static(label)),
            )
            .child(
                Button::new(id)
                    .small()
                    .outline()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .accessibility_label(format!("{label}: {caption}"))
                    .child(div().min_w_0().truncate().child(caption))
                    .disabled(options.is_empty())
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.scrollable(true);
                        for item in &options {
                            let checked = selected.as_ref() == Some(item);
                            let item = item.clone();
                            let weak = weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(item.to_string())
                                    .checked(checked)
                                    .on_click(move |_, _, cx| {
                                        let _ = weak
                                            .update(cx, |this, cx| choose(this, item.clone(), cx));
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .into_any_element()
    }

    fn render_browse(&self, cx: &mut Context<Self>) -> AnyElement {
        use bible_domain::ids::OLD_TESTAMENT_BOUNDARY;
        let reference_query = self.reference_input.read(cx).value();
        let modules = Self::render_dropdown(
            "verse-picker-module",
            "Модуль Библии",
            self.modules.clone(),
            self.module.clone(),
            cx,
            Self::pick_module,
        );
        let mut fields = h_flex()
            .w_full()
            .gap_1()
            .items_center()
            .child(modules)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::i18n::tr_static("Ссылка")),
                    )
                    .child(Input::new(&self.reference_input).small()),
            );
        if !reference_query.trim().is_empty() {
            return v_flex()
                .size_full()
                .min_h_0()
                .gap_1()
                .child(fields)
                .child(self.render_reference_results(cx))
                .into_any_element();
        }
        if self.book.is_some() {
            fields = fields
                .child(Self::render_dropdown(
                    "verse-picker-chapter",
                    "Глава",
                    self.chapters.clone(),
                    self.chapter,
                    cx,
                    Self::pick_chapter,
                ))
                .child(Self::render_dropdown(
                    "verse-picker-verse",
                    "Стих",
                    self.verses.clone(),
                    self.selected.as_ref().map(|picked| picked.reference.verse),
                    cx,
                    Self::select_numbered_verse,
                ));
        }
        let mut body = v_flex().w_full().gap_1().child(fields);
        if let Some(book) = &self.book {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("verse-picker-back")
                            .xsmall()
                            .ghost()
                            .icon(gpui_kit::assets::IconName::ArrowLeft)
                            .label(crate::i18n::tr_static("← Книги").trim_start_matches("← "))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reset_book();
                                cx.notify();
                            })),
                    )
                    .child(
                        div().min_w_0().truncate().child(
                            bible_domain::book_aliases::display_names(
                                book.book_number,
                                crate::i18n::is_english(cx),
                            )
                            .map(|(full, _)| full)
                            .unwrap_or(&book.long_name)
                            .to_owned(),
                        ),
                    ),
            );
        } else {
            for (title, new_testament) in [("Ветхий Завет", false), ("Новый Завет", true)]
            {
                let cells: Vec<_> = self
                    .books
                    .iter()
                    .filter(|book| (book.book_number >= OLD_TESTAMENT_BOUNDARY) == new_testament)
                    .map(|book| {
                        let choice = book.clone();
                        responsive_book_cell(book, cx)
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.pick_book(choice.clone(), cx)
                                }),
                            )
                            .into_any_element()
                    })
                    .collect();
                if !cells.is_empty() {
                    body = body
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(title),
                        )
                        .child(responsive_grid(cells));
                }
            }
            if self.books.is_empty() {
                body = body.child(crate::i18n::tr_static(
                    "Установите хотя бы один перевод Библии.",
                ));
            }
        }
        if self.book.is_some() {
            v_flex()
                .size_full()
                .min_h_0()
                .gap_1()
                .child(body.flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(self.render_preview(cx)),
                )
                .into_any_element()
        } else {
            div()
                .id("verse-picker-books")
                .h_full()
                .min_h_0()
                .child(body)
                .overflow_y_scrollbar()
                .into_any_element()
        }
    }

    fn render_reference_results(&self, cx: &mut Context<Self>) -> AnyElement {
        let hits = self.reference_hits.clone();
        let weak = cx.weak_entity();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent.opacity(0.12);
        let status = if self.reference_searching {
            Some("Поиск ссылки…")
        } else if hits.is_empty() && self.reference_error.is_none() {
            Some("Стихи не найдены.")
        } else {
            None
        };
        v_flex()
            .size_full()
            .min_h_0()
            .children(status.map(|status| div().p_2().text_sm().text_color(muted).child(status)))
            .children(
                self.reference_error
                    .clone()
                    .map(|error| div().p_2().text_color(cx.theme().danger).child(error)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        list(self.reference_list.clone(), move |index, _, _| {
                            let Some(hit) = hits.get(index) else {
                                return div().into_any_element();
                            };
                            let picked = hit.picked.clone();
                            let weak = weak.clone();
                            // Reference search is deliberately a normal Bible
                            // rendering: no Strong's numbers or morphology.
                            let (text, rtl) = hit.text.display();
                            v_flex()
                                .id(("verse-picker-reference-hit", index))
                                .p_2()
                                .gap_1()
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|style| style.bg(hover))
                                .child(div().text_xs().text_color(muted).child(hit.label.clone()))
                                .child(
                                    div()
                                        .text_sm()
                                        .when(*rtl, |el| el.text_right())
                                        .child(text.clone()),
                                )
                                .on_click(move |_, _window, cx| {
                                    let _ = weak
                                        .update(cx, |picker, cx| picker.choose(picked.clone(), cx));
                                })
                                .into_any_element()
                        })
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.reference_list),
            )
            .into_any_element()
    }

    fn render_results(&self, cx: &mut Context<Self>) -> AnyElement {
        let hits = self.hits.clone();
        let weak = cx.weak_entity();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent.opacity(0.12);
        let status = if self.searching {
            Some("Поиск…")
        } else if self.indexing {
            Some("Ожидаю индексацию переводов…")
        } else if hits.is_empty() && self.search_error.is_none() {
            Some("Стихи не найдены.")
        } else {
            None
        };
        v_flex()
            .size_full()
            .min_h_0()
            .children(status.map(|status| div().p_2().text_sm().text_color(muted).child(status)))
            .children(
                self.search_error
                    .clone()
                    .map(|error| div().p_2().text_color(cx.theme().danger).child(error)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        list(self.list.clone(), move |index, _, _| {
                            let Some(hit) = hits.get(index) else {
                                return div().into_any_element();
                            };
                            let picked = hit.picked.clone();
                            let weak = weak.clone();
                            let (text, rtl) = hit.text.display();
                            v_flex()
                                .id(("verse-picker-hit", index))
                                .p_2()
                                .gap_1()
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|style| style.bg(hover))
                                .child(div().text_xs().text_color(muted).child(hit.label.clone()))
                                .child(
                                    div()
                                        .text_sm()
                                        .when(*rtl, |el| el.text_right())
                                        .child(text.clone()),
                                )
                                .on_click(move |_, _window, cx| {
                                    let _ = weak
                                        .update(cx, |picker, cx| picker.choose(picked.clone(), cx));
                                })
                                .into_any_element()
                        })
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.list),
            )
            .into_any_element()
    }
}

impl Render for VersePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let browse = self.input.read(cx).value().trim().is_empty();
        v_flex()
            .gap_2()
            .children(
                self.pending
                    .is_none()
                    .then(|| Input::new(&self.input).small()),
            )
            .children(
                self.save_error
                    .clone()
                    .map(|error| div().text_sm().text_color(cx.theme().danger).child(error)),
            )
            .child(
                div()
                    .h(if crate::mobile::is_mobile_layout() {
                        (window.viewport_size().height - px(230.)).clamp(px(160.), px(560.))
                    } else {
                        px(340.)
                    })
                    .min_h_0()
                    .child(if let Some(row) = &self.pending {
                        self.render_confirmation(row, cx)
                    } else if browse {
                        self.render_browse(cx)
                    } else {
                        self.render_results(cx)
                    }),
            )
            .children(
                (browse && self.pending.is_none())
                    .then(|| self.selected.clone())
                    .flatten()
                    .map(|picked| {
                        h_flex().justify_end().child(
                            Button::new("verse-next")
                                .small()
                                .primary()
                                .label(crate::i18n::tr_static("Далее"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.choose(picked.clone(), cx)
                                })),
                        )
                    }),
            )
    }
}

pub(crate) fn book_cell(book: &BookEntry, cx: &App) -> Stateful<Div> {
    grid_cell(
        book.book_number as usize,
        shell::services::localized_names(book, crate::i18n::is_english(cx))
            .map(|n| n.1)
            .unwrap_or(&book.short_name)
            .to_owned(),
        book_tint(BookNumber(book.book_number), cx),
        px(52.),
    )
}

/// A book tile with a stable readable width. In a wrapping row the number of
/// columns now follows the available width instead of squeezing a fixed ten.
pub(crate) fn responsive_book_cell(book: &BookEntry, cx: &App) -> Stateful<Div> {
    book_cell(book, cx)
        .flex_basis(px(68.))
        .min_w(px(54.))
        .max_w(px(86.))
}

pub(crate) fn responsive_grid(cells: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    h_flex()
        .w_full()
        .flex_wrap()
        .items_start()
        .gap_1()
        .children(cells)
        .into_any_element()
}

pub(crate) fn grid_cell(id: usize, label: String, tint: Hsla, height: Pixels) -> Stateful<Div> {
    h_flex()
        .id(("verse-picker-cell", id))
        .flex_1()
        .min_w_0()
        .h(height)
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .bg(tint.opacity(0.22))
        .hover(|style| style.bg(tint.opacity(0.38)))
        .child(div().text_xs().truncate().child(label))
}

pub(crate) fn grid(columns: usize, cells: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    let mut body = v_flex().w_full().gap_1();
    let mut row = Vec::with_capacity(columns);
    for cell in cells {
        row.push(cell);
        if row.len() == columns {
            body = body.child(h_flex().w_full().gap_1().children(row.drain(..)));
        }
    }
    if !row.is_empty() {
        row.resize_with(columns, || div().flex_1().into_any_element());
        body = body.child(h_flex().w_full().gap_1().children(row));
    }
    body.into_any_element()
}
pub(crate) fn book_tint(book: BookNumber, cx: &App) -> Hsla {
    match book.0 {
        10..=50 => cx.theme().red,
        60..=190 => cx.theme().yellow,
        220..=260 => cx.theme().green,
        290..=340 => cx.theme().cyan,
        350..=460 => cx.theme().blue,
        470..=510 => cx.theme().magenta,
        520..=650 => cx.theme().warning,
        660..=730 => cx.theme().info,
        _ => cx.theme().muted_foreground,
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewText;

    #[test]
    fn preview_only_formats_requested_rows_and_reuses_text() {
        let rows: Vec<_> = (0..3000)
            .map(|_| PreviewText::new("בְּרֵאשִׁית<S>7225</S>".into()))
            .collect();
        let (text, rtl) = rows[2900].display();
        assert!(rtl);
        assert!(!text.contains("<S>"));
        assert_eq!(
            rows.iter()
                .filter(|row| row.display.get().is_some())
                .count(),
            1
        );
        assert!(std::ptr::eq(text, &rows[2900].display().0));
    }
}
