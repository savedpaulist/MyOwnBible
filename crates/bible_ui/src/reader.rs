//! Панель чтения: книга целиком (architecture.md §8.1).
//!
//! Список — `gpui::list` с ленивым измерением высот строк. Точный переход
//! к главе/стиху: после смены данных `ListState::reset` сбрасывает измерения,
//! а `scroll_to(ListOffset { item_ix, offset_in_item: px(0.) })` ставит якорь
//! прокрутки на точный индекс строки — стих оказывается у верхней кромки
//! viewport, то есть гарантированно в зоне видимости.
//!
//! Шапка: выбор перевода (Select, короткое имя модуля), кнопка места
//! «Книга глава:стих» (по верхнему видимому стиху, открывает навигатор
//! «книга → глава → стих», порт BibleNavigator из форка) и поле быстрого
//! перехода «3:16». Текст стихов — `SelectableText` (по handle на стих):
//! выделение через границы стихов собирает оконный слой gpui-base,
//! Ctrl+C обрабатывает Root.

mod caret;
mod interlinear;
mod linked;
use interlinear::Interlinear;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bible_domain::ports::VerseSource as _;
use gpui_kit::base::ElementExt as _;
use gpui_kit::base::{SelectableText, TextSelection, TextSelectionCopy, h_flex, v_flex};
use gpui_kit::component::Icon;
use gpui_kit::component::IndexPath;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPickerState, ColorSelect};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState, TabGroup};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

#[derive(Default)]
struct ReaderLineBounds(RefCell<HashMap<u64, BTreeMap<(usize, usize), Bounds<Pixels>>>>);
impl Global for ReaderLineBounds {}

use bible_domain::annotations::AnnotationKind;
use bible_domain::ids::{AnchoredRef, BookNumber, ModuleId, VerseRef};
use bible_domain::ports::ModuleCatalog as _;
use bible_domain::tags::Tag;

use shell::BookEntry;
use shell::services::{BookViewModel, RawVerseItem};

use crate::annotations as palette;
use crate::chapter_cache::{ChapterCache, Frame, Lookup};
use crate::navigation::{self, OpenBook, WordPanelVisibilityChanged};
use crate::services::app_services;
use crate::text::strip_markup;

use bible_domain::ids::OLD_TESTAMENT_BOUNDARY;
// Reserve only the high 32 bits for the magic value. Chapters occupy bits
use shell::passages::bible_copy_group;
pub(crate) fn format_bible_selection(copy: TextSelectionCopy, cx: &App) -> String {
    shell::passages::format_selection(app_services(cx), copy.text, &copy.groups, |n| {
        crate::i18n::message("Книга {}", n)
    })
}
use shell::passages::{bible_copy_text, copy_numbered_verses, module_language_is_hebrew};
type PreparedVerse = shell::verse_formatting::PreparedVerse<SharedString>;

use shell::reading_rows::Row;

/// Пункт выпадающего списка переводов.
#[derive(Clone)]
struct TranslationOption {
    id: ModuleId,
    description: Option<String>,
}

impl SelectItem for TranslationOption {
    type Value = ModuleId;

    /// Короткое название модуля (= stem файла): «RSTI», «LSV».
    fn title(&self) -> SharedString {
        self.id.to_string().into()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        shell::search::matches_option(query, &self.id.to_string(), self.description.as_deref())
    }

    /// В выпадающем списке — короткое имя и полное описание из info.
    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut row = h_flex()
            .w_full()
            .gap_2()
            .items_baseline()
            .child(div().flex_shrink_0().child(self.id.to_string()));
        if let Some(description) = &self.description {
            row = row.child(
                div()
                    .min_w_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(description.clone()),
            );
        }
        row
    }
}

/// Стадия навигатора (как в форке: picker.rs, BibleNavigator).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavStage {
    Book,
    Chapter,
    Verse,
}

/// Состояние всплывающего навигатора «книга → глава → стих».
#[derive(Debug, Clone)]
struct Navigator {
    stage: NavStage,
    books: Rc<Vec<BookEntry>>,
    picked_book: Option<BookEntry>,
    picked_chapter: Option<u16>,
    chapter_count: u16,
    verse_count: u16,
    reference_input: Entity<InputState>,
    text_search_input: Entity<InputState>,
}

/// Состояние модального пикера тегов стиха (этап 21, перенос
/// tag_verse_picker форка): чипы-тоглы, фильтр/создание, цвет нового.
struct TagPicker {
    /// One or several consecutive canonical verses.
    references: Vec<VerseRef>,
    tags: Vec<Tag>,
    /// Теги, которые стоят на стихе прямо сейчас.
    selected: HashSet<i64>,
    filter_input: Entity<InputState>,
    _filter_subscription: Subscription,
    /// Цвет создаваемого тега (имя из палитры).
    new_color: Entity<ColorPickerState>,
    error: Option<String>,
}

/// Position of the optional VIM-like block cursor in the reader.
#[derive(Clone)]
struct ReadingCursor {
    module: ModuleId,
    book: BookNumber,
    chapter: u16,
    verse: u16,
    word_index: u32,
    token_start: Option<usize>,
    offset: usize,
    line: usize,
}

impl ReadingCursor {
    fn from_event(event: &navigation::WordSelected) -> Self {
        let description = &event.description;
        Self {
            module: description.module.clone(),
            book: description.book,
            chapter: description.chapter,
            verse: description.verse,
            word_index: description.token.word_index_in_verse,
            token_start: Some(description.token.range.start),
            offset: event.offset,
            line: event.line,
        }
    }

    // A word interrupted by markup can consist of multiple displayed tokens.
    fn matches_token(&self, token: &bible_domain::verse::VerseToken) -> bool {
        self.word_index == token.word_index_in_verse
            && self
                .token_start
                .is_none_or(|start| start == token.range.start)
    }

    fn matches(
        &self,
        module: &Option<ModuleId>,
        book: Option<BookNumber>,
        chapter: u16,
        verse: u16,
        word_index: u32,
    ) -> bool {
        module.as_ref() == Some(&self.module)
            && book == Some(self.book)
            && self.chapter == chapter
            && self.verse == verse
            && self.word_index == word_index
    }
}

/// The chapter loads asynchronously. Reveal the matching word once, using
/// actual line geometry, without pulling the reader back on manual scroll.
struct HistoryHighlight {
    target: ReadingCursor,
    reader: WeakEntity<ReaderPanel>,
    pending: Cell<bool>,
}

impl HistoryHighlight {
    fn reveal(self: &Rc<Self>, bounds: Bounds<Pixels>, window: &mut Window) {
        if !self.pending.replace(false) {
            return;
        }
        let highlight = self.clone();
        window.on_next_frame(move |_, cx| {
            let _ = highlight.reader.update(cx, |reader, cx| {
                if !reader
                    .history_highlight
                    .as_ref()
                    .is_some_and(|active| Rc::ptr_eq(active, &highlight))
                {
                    return;
                }
                let viewport = reader.list_state.viewport_bounds();
                if viewport.size.height <= px(0.) {
                    highlight.pending.set(true);
                    return;
                }
                if bounds.bottom() > viewport.bottom() || bounds.top() < viewport.top() {
                    let inset = ((viewport.size.height - bounds.size.height) * 0.4).max(px(0.));
                    reader
                        .list_state
                        .scroll_by(bounds.top() - viewport.top() - inset);
                    cx.notify();
                }
            });
        });
    }
}

/// Место вставки задаётся явно, включая добавление независимого корня.
struct ChainPicker {
    chosen: Option<shell::chains::ChainView>,
    insertion: Option<crate::chains::Placement>,
    /// Стих, который добавляется в цепочку (модуль-независимая ссылка).
    reference: VerseRef,
    chains: Vec<shell::chains::ChainSummary>,
    filter_input: Entity<InputState>,
    _filter_subscription: Subscription,
    refs_input: Entity<InputState>,
    assertion_input: Entity<TextareaState>,
    error: Option<String>,
}

struct QuestionComposer {
    module: ModuleId,
    reference: VerseRef,
    input: Entity<TextareaState>,
    error: Option<String>,
}

/// Счётчик идентификаторов вкладок чтения: per-вкладка стеки истории и
/// адресная навигация из неё (§5.5). Не персистентен — после перезапуска
/// вкладка получает новый id, а её стек восстанавливается из payload.
static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

/// Состояние вкладки чтения в payload layout.json (§7.2): место (верхний
/// видимый стих) + стек истории ←/→ этой вкладки. При восстановлении
/// открывается обычным путём — тем же кодом, что и клик пользователя.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReaderTabPayload {
    /// Версия схемы payload — мягкое чтение старых записей.
    pub v: u32,
    /// ModuleId (stem файла). Пустая строка — вкладка без открытой книги.
    pub module: String,
    pub book: i64,
    pub chapter: u16,
    pub verse: u16,
    /// Стек ←/→ вкладки (§5.5: история переживает перезапуск вместе с ней).
    #[serde(default)]
    pub history: Option<shell::navigation::HistoryDump>,
    /// A plan tab is rebuilt from the stored plan snapshot for this date.
    #[serde(default)]
    pub plan_date: Option<String>,
}

pub struct ReaderPanel {
    focus_handle: FocusHandle,
    /// Идентификатор вкладки (per-вкладка история, адресные события).
    tab_id: u64,
    following: Rc<Cell<bool>>,
    /// Вкладка сейчас отображается в своей группе (set_active от дока).
    /// Публикуют место и пишут current_location ТОЛЬКО активные вкладки.
    active: bool,
    module_select: Entity<SelectState<SearchableVec<TranslationOption>>>,
    /// Копия списка переводов (в SelectState геттера нет) — для поиска
    /// индекса модуля при синхронизации выбора.
    translation_options: Vec<TranslationOption>,
    list_state: ListState,
    rows: Rc<Vec<Row>>,
    interlinear: Interlinear,
    chapters_cache: Option<Rc<ChapterCache<PreparedVerse>>>,
    chapter_rows: Vec<(u16, usize)>,
    module: Option<ModuleId>,
    book: Option<BookNumber>,
    /// Название книги из модуля («Бытие») — заголовок вкладки.
    book_title: String,
    /// Короткое имя книги из модуля («Быт») — бегунок места и
    /// заголовок вкладки (этап 20).
    book_short: String,
    /// Текущее место по верхнему видимому стиху — в шапке «Бытие 3:16».
    position: (u16, u16),
    /// Non-fatal explanation when a synchronized tab requests a module that
    /// is not installed on this device.
    restore_notice: Option<String>,
    last_position_publish: Instant,
    _position_publish_task: Option<Task<()>>,
    error: Option<String>,
    navigator: Option<Navigator>,
    /// Панель «Слово» сейчас видна: hover-карточки тогда не показываем
    /// (условие из форка: hover — только когда панель закрыта).
    word_panel_visible: bool,
    word_preview: Option<(Point<Pixels>, shell::services::WordDescription)>,
    /// Word-usage graph owned by this reading tab. It remains attached while
    /// another tab is active and reappears when the user returns.
    usage: Option<Entity<crate::usage::UsageWindow>>,
    /// The graph fills the complete dock area, including the context dock.
    /// Keep the owning group so opening/closing the graph can temporarily
    /// zoom that group without destroying the user's dock layout.
    tab_group: Option<WeakEntity<TabGroup>>,
    usage_owns_zoom: bool,
    /// Monotonic token for deferred zoom work. Opening, closing and changing
    /// tabs can happen in one event flush; stale deferred work must not undo
    /// the newest state.
    usage_zoom_generation: u64,
    /// Last clicked word, rendered as an optional block cursor.
    reading_cursor: Option<ReadingCursor>,
    history_highlight: Option<Rc<HistoryHighlight>>,
    blink_timer: Option<Task<()>>,
    cursor_hidden: bool,
    /// Android long-press enters verse-selection mode. Further taps toggle
    /// individual verses in the active chapter.
    mobile_selected_verses: BTreeSet<(BookNumber, u16, u16)>,
    /// Модуль комментариев для надстрочных маркеров (из BookViewModel).
    /// Аннотации открытой книги: свои — оформление, чужие — индикатор
    /// (этап 6, architecture.md §3.6).
    annotations: Rc<shell::BookAnnotations>,
    /// Стихи, помеченные цепочками: глава -> набор стихов (маркер ⛓,
    /// этап 12, architecture.md §6.8). Ссылки цепочек модуль-независимы,
    /// поэтому маркер показывается в любом переводе.
    chain_marks: Rc<HashMap<u16, HashSet<u16>>>,
    /// Теги стихов книги: (глава, стих) -> теги (цветные точки в строке,
    /// этап 21). Модуль-независимы, как цепочки.
    tag_marks: Rc<BTreeMap<(u16, u16), Vec<Tag>>>,
    /// Personal parallel references are module-independent, like tags.
    cross_ref_marks: Rc<std::collections::BTreeSet<(u16, u16)>>,
    question_marks: Rc<std::collections::BTreeSet<(u16, u16)>>,
    /// Multi-book marker caches used by a reading-plan tab.
    plan_annotations: Rc<HashMap<BookNumber, shell::BookAnnotations>>,
    plan_chain_marks: Rc<HashMap<BookNumber, HashMap<u16, HashSet<u16>>>>,
    plan_tag_marks: Rc<HashMap<BookNumber, BTreeMap<(u16, u16), Vec<Tag>>>>,
    plan_cross_ref_marks: Rc<HashMap<BookNumber, std::collections::BTreeSet<(u16, u16)>>>,
    plan_question_marks: Rc<HashMap<BookNumber, std::collections::BTreeSet<(u16, u16)>>>,
    plan_date: Option<chrono::NaiveDate>,
    plan_readings: Vec<shell::reading_plan::PlannedChapter>,
    plan_completed: bool,
    /// Открытый пикер тегов (модалка поверх списка стихов).
    tag_picker: Option<TagPicker>,
    /// Открытый пикер «стих → цепочка» (модалка, этап 23).
    chain_picker: Option<ChainPicker>,
    question_composer: Option<QuestionComposer>,
    _subscriptions: Vec<Subscription>,
}

impl ReaderPanel {
    pub const NAME: &'static str = "reader";

    /// Вкладка чтения из дефолтной раскладки / старого layout.json без
    /// payload: наследует место из session.json (миграция с MVP, §7.2).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::build(None, window, cx);
        // Если модуль исчез из каталога — restore вернёт None, панель
        // откроется пустой, как при самом первом запуске.
        if let Some((module, book, chapter, verse)) = app_services(cx).restore_reading_position() {
            this.open_book(&OpenBook::at(module, book, chapter, verse), window, cx);
        }

        this
    }

    /// Пустая вкладка (Ctrl+T, новая ссылка в режиме new_tab): выбор книги
    /// навигатором, ничего не восстанавливаем.
    pub fn new_empty(
        source: Option<ModuleId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let services = app_services(cx);
        let preferred = if services.settings().new_tabs_use_current_module {
            source.or_else(|| services.current_module())
        } else {
            None
        };
        Self::build(preferred, window, cx)
    }

    /// One calendar day of the Horner plan rendered by the ordinary reader.
    pub fn new_reading_plan(
        date: chrono::NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::build(None, window, cx);
        this.load_reading_plan(date, window, cx);
        this
    }

    pub(crate) fn module(&self) -> Option<ModuleId> {
        self.module.clone()
    }

    /// Вкладка из payload layout.json (§7.2): открываем сохранённое место
    /// обычным путём открытия и возвращаем её стек истории ←/→.
    pub fn new_restored(
        window: &mut Window,
        cx: &mut Context<Self>,
        payload: ReaderTabPayload,
    ) -> Self {
        let mut this = Self::build(None, window, cx);
        if let Some(history) = payload.history {
            navigation::history_register_stack(cx, this.tab_id, history);
        }
        if let Some(date) = payload
            .plan_date
            .as_deref()
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        {
            this.load_reading_plan(date, window, cx);
            if let Some(item_ix) = this.rows.iter().position(|row| {
                matches!(row,
                Row::Verse { book, chapter, verse, .. }
                if book.0 == payload.book && *chapter == payload.chapter && *verse == payload.verse)
            }) {
                this.list_state.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
            }
            return this;
        }
        // Пустая вкладка (module == "") переживает перезапуск пустой.
        if !payload.module.is_empty() && payload.book > 0 {
            let requested_module = ModuleId(payload.module.clone());
            let module_available = app_services(cx).module(&requested_module).is_some();
            let module = if module_available {
                Some(requested_module)
            } else {
                app_services(cx).default_translation()
            };
            let Some(module) = module else {
                this.restore_notice = Some(crate::i18n::message(
                    "Модуль «{}» из синхронизированной вкладки отсутствует на этом устройстве.",
                    payload.module,
                ));
                return this;
            };
            let books = app_services(cx).books_of(&module);
            let book = books
                .iter()
                .find(|book| book.book_number == payload.book)
                .or_else(|| books.first())
                .map(|book| BookNumber(book.book_number));
            let Some(book) = book else {
                this.restore_notice = Some(crate::i18n::message(
                    "Для синхронизированной вкладки не найдено доступной книги в модуле «{}».",
                    &module,
                ));
                return this;
            };
            this.open_book(
                &OpenBook::at(module, book, payload.chapter, payload.verse),
                window,
                cx,
            );
            if !module_available {
                this.restore_notice = Some(crate::i18n::message(
                    "Модуль «{}» отсутствует на этом устройстве. Открыт доступный перевод.",
                    payload.module,
                ));
            }
        }
        this
    }

    fn translations(
        preferred: Option<&ModuleId>,
        cx: &App,
    ) -> (Vec<TranslationOption>, Option<usize>) {
        let services = app_services(cx);
        let translations = services
            .translations()
            .map(|m| TranslationOption {
                id: m.id,
                description: m.description,
            })
            .collect::<Vec<_>>();
        let find = |id: &ModuleId| translations.iter().position(|t| t.id == *id);
        let selected = preferred
            .and_then(find)
            .or_else(|| services.default_translation().as_ref().and_then(find));
        (translations, selected)
    }

    fn build(preferred: Option<ModuleId>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if !cx.has_global::<ReaderLineBounds>() {
            cx.set_global(ReaderLineBounds::default());
        }
        // Переводы для выпадающего списка; дефолт — из настроек.
        let (translations, default_index) = Self::translations(preferred.as_ref(), cx);
        let module = default_index
            .and_then(|index| translations.get(index))
            .map(|option| option.id.clone());

        let module_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(translations.clone()),
                default_index.map(IndexPath::new),
                window,
                cx,
            )
        });

        let mut subscriptions = Vec::new();

        // Выбор перевода в шапке.
        subscriptions.push(cx.subscribe_in(
            &module_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<TranslationOption>>, window, cx| {
                if let SelectEvent::Confirm(Some(module)) = event {
                    this.switch_module(module.clone(), window, cx);
                }
            },
        ));

        // Запросы навигации (перекрёстные ссылки, поиск, палитра) НЕ
        // слушаем: с появлением вкладок их маршрутизирует WorkspaceView —
        // в активную вкладку или в новую, по настройке link_open_mode (§5.4).

        // Видимость панели «Слово» управляет hover-карточками.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &WordPanelVisibilityChanged, _, cx| {
                if this.word_panel_visible != event.0 {
                    this.word_panel_visible = event.0;
                    this.word_preview = None;
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &navigation::WordSelected, _, cx| {
                if this.active
                    && this.module.as_ref() == Some(&event.description.module)
                    && this.book == Some(event.description.book)
                {
                    this.reset_blink();
                    this.history_highlight = None;
                    this.reading_cursor = Some(ReadingCursor::from_event(event));
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::WordCleared, _, cx| {
                if this.reading_cursor.take().is_some() {
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::VerseActionDone, window, cx| {
                if this.active {
                    TextSelection::clear(window, cx);
                    this.clear_mobile_verse_selection(cx);
                }
            },
        ));

        subscriptions.push(cx.subscribe(
            &navigation::bus(cx),
            |this, _, _: &navigation::VerseActivated, cx| {
                if this.active && this.history_highlight.take().is_some() {
                    cx.notify();
                }
            },
        ));

        // Аннотации изменились (контекстное меню стиха, панель «Контекст») —
        // перечитываем оформление открытой книги.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::AnnotationsChanged, _, cx| {
                this.reload_annotations(cx);
                this.reload_cross_ref_marks(cx);
            },
        ));

        // Цепочки изменились — перечитываем маркеры ⛓ открытой книги.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::ChainsChanged, _, cx| {
                this.reload_chain_marks(cx);
            },
        ));

        // Теги изменились (пикер, список в менюшке) — перечитываем
        // маркеры открытой книги.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::TagsChanged, _, cx| {
                this.reload_tag_marks(cx);
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::QuestionsChanged, _, cx| {
                this.reload_question_marks(cx);
            },
        ));

        // Запрос пикера тегов (Status bar — без ссылки, контекстное
        // меню стиха — со ссылкой). Откликается только активная вкладка.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &navigation::OpenTagPicker, window, cx| {
                if event.target_tab == Some(this.tab_id) {
                    let reference = event.reference.or_else(|| this.current_reference());
                    if let Some(reference) = reference {
                        this.open_tag_picker(reference, window, cx);
                    }
                }
            },
        ));

        // Запрос пикера «стих → цепочка» (этап 23, та же схема, что и
        // пикер тегов). Откликается только активная вкладка.
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &navigation::OpenChainPicker, window, cx| {
                if event.target_tab == Some(this.tab_id) {
                    let reference = event.reference.or_else(|| this.current_reference());
                    if let Some(reference) = reference {
                        this.open_chain_picker(reference, window, cx);
                    }
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, event: &navigation::OpenQuestionComposer, window, cx| {
                if event.target_tab == this.tab_id {
                    this.open_question_composer(event.module.clone(), event.reference, window, cx);
                }
            },
        ));

        // Настройки изменились: обновляем список переводов (каталог мог
        subscriptions.push(cx.subscribe(
            &navigation::bus(cx),
            |this, _, _: &navigation::ReadingPlanChanged, cx| {
                if let Some(date) = this.plan_date {
                    this.plan_completed =
                        shell::reading_plan::load().is_completed(&date.to_string());
                    cx.notify();
                }
            },
        ));

        // Настройки изменились: обновляем список переводов (каталог мог
        // быть пересканирован) и переоткрываем книгу с новыми опциями
        // разбора текста (критический аппарат и др., architecture.md §9).
        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::SettingsChanged, window, cx| {
                this.on_settings_changed(window, cx);
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &navigation::bus(cx),
            window,
            |this, _, _: &navigation::UserDataSynced, window, cx| {
                if let Some(date) = this.plan_date {
                    this.load_reading_plan(date, window, cx);
                } else {
                    this.reload_question_marks(cx);
                }
            },
        ));

        // Переход из истории ←/→ (кнопки в title bar, ctrl-alt-left/right):
        // открываем место без записи в стек (architecture.md §5.5).
        // Событие адресное — откликается только СВОЯ вкладка.
        subscriptions.push(cx.subscribe_in(
            &navigation::history(cx),
            window,
            |this, _, event: &navigation::HistoryNavigate, window, cx| {
                if event.tab == this.tab_id {
                    this.open_book_from_history(&event.entry, window, cx);
                }
            },
        ));

        // Start small until the viewport and reading mode are known.
        let overdraw = if crate::mobile::is_mobile_layout() {
            px(128.)
        } else {
            px(1024.)
        };
        let list_state = ListState::new(0, ListAlignment::Top, overdraw);
        // Верхний видимый элемент списка управляет подписью места в шапке
        // и разделяемым «текущим местом чтения» (architecture.md §5.2).
        list_state.set_scroll_handler({
            let this = cx.entity().downgrade();
            move |event, window, cx| {
                _ = this.update(cx, |this, cx| {
                    if this.word_preview.take().is_some() {
                        cx.notify();
                    }
                    if !this.interlinear.continuous() {
                        this.sync_position_to(event.visible_range.start, window, cx);
                    }
                });
            }
        });

        let this = Self {
            focus_handle: cx.focus_handle(),
            tab_id: NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed),
            following: Rc::default(),
            active: false,
            module_select,
            translation_options: translations,
            list_state,
            rows: Rc::new(Vec::new()),
            interlinear: Interlinear::default(),
            chapters_cache: None,
            chapter_rows: Vec::new(),
            module,
            book: None,
            book_title: String::new(),
            book_short: String::new(),
            position: (1, 1),
            restore_notice: None,
            last_position_publish: Instant::now() - Duration::from_secs(1),
            _position_publish_task: None,
            error: None,
            navigator: None,
            word_panel_visible: navigation::word_panel_visible(cx),
            word_preview: None,
            usage: None,
            tab_group: None,
            usage_owns_zoom: false,
            usage_zoom_generation: 0,
            reading_cursor: None,
            history_highlight: None,
            blink_timer: None,
            cursor_hidden: false,
            mobile_selected_verses: BTreeSet::new(),
            annotations: Rc::new(shell::BookAnnotations::default()),
            chain_marks: Rc::new(HashMap::new()),
            tag_marks: Rc::new(BTreeMap::new()),
            cross_ref_marks: Rc::default(),
            question_marks: Rc::default(),
            plan_annotations: Rc::new(HashMap::new()),
            plan_chain_marks: Rc::new(HashMap::new()),
            plan_tag_marks: Rc::new(HashMap::new()),
            plan_cross_ref_marks: Rc::new(HashMap::new()),
            plan_question_marks: Rc::new(HashMap::new()),
            plan_date: None,
            plan_readings: Vec::new(),
            plan_completed: false,
            tag_picker: None,
            chain_picker: None,
            question_composer: None,
            _subscriptions: subscriptions,
        };

        this.register_reader(cx);
        this
    }

    /// Настройки/каталог изменились: перечитать список переводов (модули
    /// могли появиться/исчезнуть после перескана) и переоткрыть текущую
    /// книгу на том же месте — применить новые опции разбора текста.
    fn on_settings_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (translations, selected) = Self::translations(self.module.as_ref(), cx);
        self.translation_options = translations.clone();
        self.module_select.update(cx, |select, cx| {
            select.set_items(SearchableVec::new(translations), window, cx);
            select.set_selected_index(selected.map(IndexPath::new), window, cx);
        });
        self.module = selected.map(|index| self.translation_options[index].id.clone());

        if let Some(date) = self.plan_date {
            self.load_reading_plan(date, window, cx);
        } else {
            self.chapters_cache = None;
            self.reopen_position(window, cx);
        }
    }

    /// Перевод выбран в шапке: если книга открыта — переоткрываем её в новом
    /// модуле, сохраняя текущее место (стих у верхней кромки viewport).
    fn switch_module(&mut self, module: ModuleId, window: &mut Window, cx: &mut Context<Self>) {
        self.module = Some(module.clone());
        if let Some(date) = self.plan_date {
            let mut plan = shell::reading_plan::load();
            plan.module = Some(module.0.clone());
            if let Err(error) = shell::reading_plan::save(&plan) {
                self.error = Some(crate::i18n::message(
                    "Не удалось сохранить модуль плана: {}",
                    format_args!("{error:#}"),
                ));
                cx.notify();
                return;
            }
            crate::sync::local_edit(cx);
            self.load_reading_plan(date, window, cx);
        } else {
            self.reopen_position(window, cx);
        }
    }

    fn reopen_position(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(module), Some(book)) = (self.module.clone(), self.book) {
            let (chapter, verse) = self.current_position();
            self.open_book(&OpenBook::at(module, book, chapter, verse), window, cx);
        } else {
            cx.notify();
        }
    }

    /// Координаты стиха у верхней кромки списка (для сохранения места).
    fn current_position(&self) -> (u16, u16) {
        if self.interlinear.continuous() {
            return self.position;
        }
        let ix = self
            .list_state
            .logical_scroll_top()
            .item_ix
            .min(self.rows.len().saturating_sub(1));
        match self.rows.get(ix) {
            Some(Row::Verse { chapter, verse, .. }) => (*chapter, *verse),
            Some(Row::ChapterHeading { chapter, .. }) => (*chapter, 1),
            Some(Row::PlanCompletion) => self.position,
            None => (1, 1),
        }
    }

    pub(crate) fn scroll_from_hotkey(
        &mut self,
        down: bool,
        mode: shell::settings::HotkeyScrollMode,
        cx: &mut Context<Self>,
    ) {
        match mode {
            shell::settings::HotkeyScrollMode::Page => {
                let viewport = self.list_state.viewport_bounds();
                let lines = cx.global::<ReaderLineBounds>().0.borrow();
                let target = lines
                    .get(&self.tab_id)
                    .into_iter()
                    .flat_map(|rows| rows.iter())
                    .filter(|((row, _), _)| self.list_state.bounds_for_item(*row).is_some())
                    .map(|(_, bounds)| bounds)
                    .filter(|bounds| {
                        bounds.bottom() > viewport.top() && bounds.top() < viewport.bottom()
                    })
                    .map(|bounds| bounds.top())
                    .reduce(|a, b| if down { a.max(b) } else { a.min(b) });
                let height = target
                    .map(|y| {
                        if down {
                            (y - viewport.top() - px(6.)).max(px(1.))
                        } else {
                            let line = lines
                                .get(&self.tab_id)
                                .into_iter()
                                .flat_map(|rows| rows.values())
                                .find(|bounds| bounds.top() == y)
                                .map_or(px(24.), |bounds| bounds.size.height);
                            (viewport.size.height - line - px(6.)).max(px(1.))
                        }
                    })
                    .unwrap_or(viewport.size.height * 0.9);
                self.list_state
                    .scroll_by(if down { height } else { -height });
            }
            shell::settings::HotkeyScrollMode::Verse => {
                let current = if self.interlinear.continuous() {
                    self.rows
                        .iter()
                        .position(|row| {
                            matches!(row, Row::Verse { book, chapter, verse, .. }
                            if Some(*book) == self.book && (*chapter, *verse) == self.position)
                        })
                        .unwrap_or(0)
                } else {
                    self.list_state
                        .logical_scroll_top()
                        .item_ix
                        .min(self.rows.len().saturating_sub(1))
                };
                let target = if down {
                    ((current + 1)..self.rows.len())
                        .find(|&ix| matches!(self.rows[ix], Row::Verse { .. }))
                } else {
                    (0..current)
                        .rev()
                        .find(|&ix| matches!(self.rows[ix], Row::Verse { .. }))
                };
                if let Some(item_ix) = target {
                    if self.interlinear.continuous() {
                        self.interlinear.anchor = item_ix;
                        self.list_state.reset(self.rows.len());
                    }
                    self.list_state.scroll_to(ListOffset {
                        item_ix,
                        offset_in_item: px(0.),
                    });
                }
            }
        }
        cx.notify();
    }

    /// Открыть книгу в ЭТОЙ вкладке. Вызывает WorkspaceView-роутер
    /// (ссылки, палитра, история) — прямой подписки на OpenBook у вкладок
    /// нет, иначе все вкладки открывали бы одно и то же место.
    pub(crate) fn open_book(
        &mut self,
        request: &OpenBook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restore_notice = None;
        self.plan_date = None;
        self.plan_readings.clear();
        self.plan_completed = false;
        self.open_book_impl(request, true, window, cx);
    }

    /// Открытие места из истории ←/→: НЕ записывается в стек (курсор уже
    /// сдвинут вызывающим, architecture.md §5.5 — «курсор не гоняется
    /// за самим собой»).
    fn open_book_from_history(
        &mut self,
        entry: &shell::navigation::NavEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = OpenBook::at(entry.module.clone(), entry.book, entry.chapter, entry.verse);
        self.open_book_impl(&request, false, window, cx);
    }

    fn open_book_impl(
        &mut self,
        request: &OpenBook,
        record: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._position_publish_task = None;
        let reuse = self.error.is_none()
            && self.book == Some(request.book)
            && !matches!(self.rows.last(), Some(Row::PlanCompletion))
            && self
                .chapters_cache
                .as_ref()
                .is_some_and(|cache| cache.module() == &request.module);
        if reuse {
            self.jump_to(request, cx);
        } else {
            self.chapters_cache = None;
            match shell::services::book_index(app_services(cx), &request.module, request.book) {
                Ok(model) => self.apply_model(model, request, window, cx),
                Err(error) => {
                    log::error!("open_book failed: {error:#}");
                    self.error = Some(format!("{error:#}"));
                    cx.notify();
                    return;
                }
            }
        }
        if record {
            navigation::history_push(
                cx,
                self.tab_id,
                shell::navigation::NavEntry {
                    module: request.module.clone(),
                    book: request.book,
                    chapter: request.chapter.unwrap_or(1),
                    verse: request.verse,
                },
            );
        }
    }

    fn jump_to(&mut self, request: &OpenBook, cx: &mut Context<Self>) {
        let (start, target) = shell::reading_rows::locate(
            &self.rows,
            &self.chapter_rows,
            request.chapter,
            request.verse,
        );
        let (item_ix, chapter, verse) = target.unwrap_or((
            start,
            request.chapter.unwrap_or(1),
            request.verse.unwrap_or(1),
        ));
        if self.interlinear.continuous() {
            self.interlinear.anchor = item_ix;
            self.list_state.reset(self.rows.len());
        }
        self.position = (chapter, verse);
        self.word_preview = None;
        self.reset_blink();
        let highlight = request
            .highlight_word
            .filter(|_| request.chapter == Some(chapter) && request.verse == Some(verse));
        self.reading_cursor = target.map(|_| ReadingCursor {
            module: request.module.clone(),
            book: request.book,
            chapter,
            verse,
            word_index: highlight.unwrap_or(0),
            token_start: None,
            offset: 0,
            line: 0,
        });
        self.history_highlight = self
            .reading_cursor
            .clone()
            .filter(|_| highlight.is_some())
            .map(|target| {
                Rc::new(HistoryHighlight {
                    target,
                    reader: cx.weak_entity(),
                    pending: Cell::new(true),
                })
            });
        self.list_state.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(0.),
        });
        if self.active
            && let Some(cache) = &self.chapters_cache
        {
            cache.prioritize(item_ix, cx);
        }
        self.publish_location(cx);
        cx.notify();
    }

    fn install_rows(&mut self, module: &ModuleId, rows: Vec<Row>, cx: &mut Context<Self>) {
        let options = app_services(cx).parse_options();
        self.interlinear.load(module, cx);
        let layout = self.interlinear.layout;
        self.chapters_cache = Some(ChapterCache::new(
            module.clone(),
            cx.entity_id(),
            &self.list_state,
            rows.iter().map(|row| match row {
                Row::Verse { book, chapter, .. } => Some((*book, *chapter)),
                _ => None,
            }),
            move |chapter, verse, raw| {
                let columns = layout
                    .map(|layout| bible_domain::interlinear::parse(&raw, layout))
                    .unwrap_or_default();
                let item = RawVerseItem::new(chapter, verse, raw, options).parse();
                let mut prepared = PreparedVerse::new(verse, item.clean);
                prepared.columns = columns;
                prepared.has_critical = item.has_critical;
                prepared
            },
        ));
        self.rows = Rc::new(rows);
    }

    fn apply_model(
        &mut self,
        model: BookViewModel<(u16, u16)>,
        request: &OpenBook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (rows, chapter_rows) = shell::reading_rows::book_rows(&model);
        self.module = Some(model.module.clone());
        self.book = Some(model.book);
        self.book_title = model.title.clone();
        self.book_short = model.book_short.clone();
        self.error = None;
        let chapters = chapter_rows.iter().map(|(chapter, _)| *chapter).collect();
        self.chapter_rows = chapter_rows;
        self.install_rows(&model.module, rows, cx);
        self.annotations = Rc::new(shell::book_annotations(
            app_services(cx),
            &model.module,
            model.book,
        ));
        self.chain_marks = Rc::new(shell::chains::verses_with_chains_in_book(
            app_services(cx),
            model.book.0,
            &chapters,
        ));
        self.tag_marks = Rc::new(shell::tags::book_tag_marks(app_services(cx), model.book));
        self.cross_ref_marks = Rc::new(shell::cross_ref_marks(app_services(cx), model.book));
        self.question_marks = Rc::new(shell::questions::marks(app_services(cx), model.book));
        self.plan_annotations = Rc::new(HashMap::new());
        self.plan_chain_marks = Rc::new(HashMap::new());
        self.plan_tag_marks = Rc::new(HashMap::new());
        self.plan_cross_ref_marks = Rc::new(HashMap::new());
        self.plan_question_marks = Rc::new(HashMap::new());
        self.sync_module_select(window, cx);
        self.list_state
            .reset_with_uniform_height(self.rows.len(), px(56.));
        self.jump_to(request, cx);
    }

    fn load_reading_plan(
        &mut self,
        date: chrono::NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_offset =
            (self.plan_date == Some(date)).then(|| self.list_state.logical_scroll_top());
        use shell::reading_rows::{PlanDay, PlanError};
        let PlanDay {
            module,
            readings,
            completed,
            rows,
            chapter_rows,
            first_cursor,
            annotations,
            chain_marks,
            tag_marks,
            cross_ref_marks,
            question_marks,
        } = match shell::reading_rows::plan_day(app_services(cx), date, |id, name| {
            crate::i18n::plan_section(id, name, cx)
        }) {
            Ok(day) => day,
            Err(error) => {
                self.error = Some(match error {
                    PlanError::MissingModule => {
                        crate::i18n::tr_static("Для плана чтения не найден модуль Библии")
                            .to_owned()
                    }
                    PlanError::Schedule(e) => crate::i18n::message(
                        "Не удалось сформировать план: {}",
                        format_args!("{e:#}"),
                    ),
                    PlanError::Section(section, e) => crate::i18n::pair(
                        "Не удалось открыть секцию «{}»: {}",
                        section,
                        format_args!("{e:#}"),
                    ),
                });
                self.chapters_cache = None;
                self.rows = Rc::new(Vec::new());
                cx.notify();
                return;
            }
        };
        let (first_book, first_title, first_short) = match rows.first() {
            Some(Row::ChapterHeading {
                book,
                book_title,
                book_short,
                ..
            }) => (Some(*book), book_title.clone(), book_short.clone()),
            _ => Default::default(),
        };
        let first_cursor = first_cursor.map(|(book, chapter, verse)| ReadingCursor {
            module: module.clone(),
            book,
            chapter,
            verse,
            word_index: 0,
            token_start: None,
            offset: 0,
            line: 0,
        });
        self.install_rows(&module, rows, cx);

        self.module = Some(module);
        self.book = first_book;
        self.book_title = first_title;
        self.book_short = first_short;
        self.position = readings
            .first()
            .map_or((1, 1), |reading| (reading.chapter, 1));
        self.error = None;
        self.word_preview = None;
        self.history_highlight = None;
        self.reading_cursor = first_cursor;
        self.chapter_rows = chapter_rows;
        self.plan_annotations = Rc::new(annotations);
        self.plan_chain_marks = Rc::new(chain_marks);
        self.plan_tag_marks = Rc::new(tag_marks);
        self.plan_cross_ref_marks = Rc::new(cross_ref_marks);
        self.plan_question_marks = Rc::new(question_marks);
        self.plan_date = Some(date);
        self.plan_readings = readings;
        self.plan_completed = completed;
        self.annotations = Rc::new(shell::BookAnnotations::default());
        self.chain_marks = Rc::new(HashMap::new());
        self.tag_marks = Rc::new(BTreeMap::new());
        self.cross_ref_marks = Rc::default();
        self.question_marks = Rc::default();
        self.sync_module_select(window, cx);
        self.list_state
            .reset_with_uniform_height(self.rows.len(), px(56.));
        self.list_state
            .scroll_to(previous_offset.unwrap_or(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            }));
        self.publish_location(cx);
        cx.notify();
    }

    fn toggle_plan_completed(&mut self, cx: &mut Context<Self>) {
        let Some(date) = self.plan_date else {
            return;
        };
        let mut plan = shell::reading_plan::load();
        let completed = !self.plan_completed;
        match shell::reading_plan::set_completed(
            &mut plan,
            date,
            self.plan_readings.clone(),
            completed,
        ) {
            Ok(()) => {
                self.plan_completed = completed;
                self.error = None;
                navigation::bus(cx).update(cx, |_, cx| cx.emit(navigation::ReadingPlanChanged));
            }
            Err(error) => {
                self.error = Some(crate::i18n::message(
                    "Не удалось сохранить выполнение плана: {}",
                    format_args!("{error:#}"),
                ));
            }
        }
        cx.notify();
    }

    /// Перечитывает аннотации открытой книги (после изменений из
    /// контекстного меню стиха или панели «Контекст»).
    fn reload_annotations(&mut self, cx: &mut Context<Self>) {
        let (Some(module), Some(book)) = (&self.module, self.book) else {
            return;
        };
        if self.plan_date.is_some() {
            let books = self
                .plan_readings
                .iter()
                .map(|reading| BookNumber(reading.book))
                .collect::<BTreeSet<_>>();
            self.plan_annotations = Rc::new(
                books
                    .into_iter()
                    .map(|book| {
                        (
                            book,
                            shell::book_annotations(app_services(cx), module, book),
                        )
                    })
                    .collect(),
            );
            cx.notify();
            return;
        }
        self.annotations = Rc::new(shell::book_annotations(app_services(cx), module, book));
        cx.notify();
    }

    /// Перечитывает маркеры цепочек открытой книги (панель «Цепочки»
    /// изменила данные). Главы — из уже собранных строк.
    fn reload_chain_marks(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book else {
            return;
        };
        let chapters: HashSet<u16> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::ChapterHeading { chapter, .. } => Some(*chapter),
                _ => None,
            })
            .collect();
        if self.plan_date.is_some() {
            let mut by_book = HashMap::<BookNumber, HashSet<u16>>::new();
            for reading in &self.plan_readings {
                by_book
                    .entry(BookNumber(reading.book))
                    .or_default()
                    .insert(reading.chapter);
            }
            self.plan_chain_marks = Rc::new(
                by_book
                    .into_iter()
                    .map(|(book, chapters)| {
                        (
                            book,
                            shell::chains::verses_with_chains_in_book(
                                app_services(cx),
                                book.0,
                                &chapters,
                            ),
                        )
                    })
                    .collect(),
            );
            cx.notify();
            return;
        }
        self.chain_marks = Rc::new(shell::chains::verses_with_chains_in_book(
            app_services(cx),
            book.0,
            &chapters,
        ));
        cx.notify();
    }

    /// Перечитывает маркеры тегов открытой книги (пикер, список тегов
    /// в менюшке изменили данные).
    fn reload_tag_marks(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book else {
            return;
        };
        if self.plan_date.is_some() {
            self.plan_tag_marks = Rc::new(
                self.plan_readings
                    .iter()
                    .map(|reading| BookNumber(reading.book))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(|book| (book, shell::tags::book_tag_marks(app_services(cx), book)))
                    .collect(),
            );
        } else {
            self.tag_marks = Rc::new(shell::tags::book_tag_marks(app_services(cx), book));
        }
        cx.notify();
    }

    fn reload_cross_ref_marks(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book else { return };
        if self.plan_date.is_some() {
            self.plan_cross_ref_marks = Rc::new(
                self.plan_readings
                    .iter()
                    .map(|reading| BookNumber(reading.book))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(|book| (book, shell::cross_ref_marks(app_services(cx), book)))
                    .collect(),
            );
        } else {
            self.cross_ref_marks = Rc::new(shell::cross_ref_marks(app_services(cx), book));
        }
        cx.notify();
    }

    fn reload_question_marks(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.book else { return };
        if self.plan_date.is_some() {
            self.plan_question_marks = Rc::new(
                self.plan_readings
                    .iter()
                    .map(|reading| BookNumber(reading.book))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(|book| (book, shell::questions::marks(app_services(cx), book)))
                    .collect(),
            );
        } else {
            self.question_marks = Rc::new(shell::questions::marks(app_services(cx), book));
        }
        cx.notify();
    }

    /// Каноническая ссылка на стих у верхней кромки списка (для пикера
    /// тегов из Status bar).
    fn current_reference(&self) -> Option<VerseRef> {
        self.book
            .map(|book| VerseRef::single(book, self.position.0, self.position.1))
    }

    // --- Пикер тегов стиха (этап 21) --------------------------------------

    fn open_tag_picker(
        &mut self,
        reference: VerseRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (filter_input, filter_subscription) =
            self.picker_filter(crate::i18n::tr_static("Фильтр или новый тег…"), window, cx);
        let color = palette::base(bible_domain::tags::DEFAULT_COLOR, cx);
        let new_color = cx.new(|cx| ColorPickerState::new(window, cx).default_value(color));
        let services = app_services(cx);
        let references: Vec<_> = reference.singles().collect();
        self.tag_picker = Some(TagPicker {
            tags: shell::tags::list_tags(services),
            selected: shell::tags::common_tags(services, &references),
            references,
            filter_input,
            _filter_subscription: filter_subscription,
            new_color,
            error: None,
        });
        cx.notify();
    }

    fn close_tag_picker(&mut self, cx: &mut Context<Self>) {
        self.tag_picker = None;
        cx.notify();
    }

    /// Тогл тега на стихе: хранилище, локальное состояние, шина
    /// (чтение само перечитает маркеры по TagsChanged).
    fn tag_picker_toggle(&mut self, tag_id: i64, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.tag_picker else {
            return;
        };
        let now_selected = !picker.selected.contains(&tag_id);
        match shell::tags::set_tag_for_verses(
            app_services(cx),
            tag_id,
            &picker.references,
            now_selected,
        ) {
            Ok(()) => {
                navigation::verse_action_done(cx);
                if now_selected {
                    picker.selected.insert(tag_id);
                } else {
                    picker.selected.remove(&tag_id);
                }
                picker.error = None;
            }
            Err(error) => {
                log::error!("toggle verse tag failed: {error:#}");
                picker.error = Some(crate::i18n::message(
                    "Не удалось изменить тег: {}",
                    format_args!("{error:#}"),
                ));
            }
        }
        navigation::notify_tags_changed(cx);
        cx.notify();
    }

    /// Создать тег по тексту фильтра и сразу поставить его на стих
    /// (схема create_and_apply форка).
    fn tag_picker_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.tag_picker else {
            return;
        };
        let name = picker.filter_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let new_color = picker
            .new_color
            .read(cx)
            .value()
            .map(palette::to_hex)
            .unwrap_or_else(|| bible_domain::tags::DEFAULT_COLOR.to_owned());
        let references = picker.references.clone();
        let services = app_services(cx);
        match shell::tags::create_tag(services, &name, &new_color) {
            Ok(tag) => match shell::tags::set_tag_for_verses(services, tag.id, &references, true) {
                Ok(()) => {
                    picker.selected.insert(tag.id);
                    picker.error = None;
                    picker.tags = shell::tags::list_tags(services);
                    navigation::verse_action_done(cx);
                    picker.filter_input.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                    });
                }
                Err(error) => {
                    log::error!("tag verse failed: {error:#}");
                    picker.error = Some(crate::i18n::message(
                        "Не удалось поставить тег: {}",
                        format_args!("{error:#}"),
                    ));
                }
            },
            Err(error) => {
                log::error!("create tag failed: {error:#}");
                picker.error = Some(crate::i18n::message(
                    "Не удалось создать тег: {}",
                    format_args!("{error:#}"),
                ));
            }
        }
        navigation::notify_tags_changed(cx);
        cx.notify();
    }

    // --- Пикер «стих → цепочка» (этап 23) ----------------------------------

    fn open_chain_picker(
        &mut self,
        reference: VerseRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (filter_input, filter_subscription) = self.picker_filter(
            crate::i18n::tr_static("Фильтр или новая цепочка…"),
            window,
            cx,
        );
        // Refs предзаполнены местом стиха — тот же текстовый формат, что
        // разбирает parse_refs_input (короткое имя книги реестра).
        let book = self.short_book(reference, cx);
        let refs_value = format!(
            "{book} {}:{}{}",
            reference.chapter,
            reference.verse,
            reference
                .end_verse
                .filter(|end| *end > reference.verse)
                .map(|end| format!("-{end}"))
                .unwrap_or_default()
        );
        let (refs_input, assertion_input) = crate::chains::form_inputs(refs_value, window, cx);
        self.chain_picker = Some(ChainPicker {
            chosen: None,
            insertion: None,
            reference,
            chains: shell::chains::list_chains(app_services(cx)),
            filter_input,
            _filter_subscription: filter_subscription,
            refs_input,
            assertion_input,
            error: None,
        });
        cx.notify();
    }

    fn close_chain_picker(&mut self, cx: &mut Context<Self>) {
        self.chain_picker = None;
        cx.notify();
    }

    /// Сохранить стих в выбранном месте графа.
    fn chain_picker_save(&mut self, chain_id: String, cx: &mut Context<Self>) {
        let Some(picker) = &self.chain_picker else {
            return;
        };
        let (refs, assertion) =
            match crate::chains::form_values(&picker.refs_input, &picker.assertion_input, cx) {
                Ok(values) => values,
                Err(message) => {
                    if let Some(picker) = &mut self.chain_picker {
                        picker.error = Some(message);
                    }
                    cx.notify();
                    return;
                }
            };
        let services = app_services(cx);
        let result = picker
            .insertion
            .as_ref()
            .unwrap_or(&crate::chains::Placement::Root)
            .save(services, &chain_id, refs, assertion);
        match result {
            Ok(_) => {
                navigation::verse_action_done(cx);
                navigation::notify_chains_changed(cx);
                self.close_chain_picker(cx);
            }
            Err(error) => {
                log::error!("append to chain failed: {error:#}");
                if let Some(picker) = &mut self.chain_picker {
                    picker.error = Some(crate::i18n::message(
                        "Не удалось сохранить узел: {}",
                        format_args!("{error:#}"),
                    ));
                }
                cx.notify();
            }
        }
    }

    /// Создать цепочку по тексту фильтра и сразу дописать в неё узел.
    fn chain_picker_choose(&mut self, chain_id: String, cx: &mut Context<Self>) {
        let result = shell::chains::load_chain(app_services(cx), &chain_id);
        if let Some(picker) = &mut self.chain_picker {
            match result {
                Ok(chain) => {
                    picker.chosen = chain;
                    picker.insertion = None;
                }
                Err(error) => picker.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }

    fn chain_picker_create_and_save(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.chain_picker else {
            return;
        };
        let title = picker.filter_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            return;
        }
        match shell::chains::create_chain(app_services(cx), &title) {
            Ok(chain) => self.chain_picker_save(chain.id, cx),
            Err(error) => {
                log::error!("create chain failed: {error:#}");
                if let Some(picker) = &mut self.chain_picker {
                    picker.error = Some(crate::i18n::message(
                        "Не удалось создать цепочку: {}",
                        format_args!("{error:#}"),
                    ));
                }
                cx.notify();
            }
        }
    }

    fn open_question_composer(
        &mut self,
        module: ModuleId,
        reference: VerseRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .placeholder(crate::i18n::tr_static(
                    "Новый вопрос или поиск существующего…",
                ))
        });
        self._subscriptions
            .push(cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()));
        if crate::mobile::is_mobile_layout() {
            window.focus(&self.focus_handle, cx);
        } else {
            input.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.question_composer = Some(QuestionComposer {
            module,
            reference,
            input,
            error: None,
        });
        self.word_preview = None;
        cx.notify();
    }

    fn close_question_composer(&mut self, cx: &mut Context<Self>) {
        self.question_composer = None;
        cx.notify();
    }

    fn save_question_composer(&mut self, cx: &mut Context<Self>) {
        let Some(composer) = &mut self.question_composer else {
            return;
        };
        let question = composer.input.read(cx).value().trim().to_string();
        if question.is_empty() {
            composer.error = Some(crate::i18n::tr_static("Введите вопрос.").to_string());
            cx.notify();
            return;
        }
        match shell::questions::create_with_reference(
            app_services(cx),
            &question,
            composer.module.clone(),
            composer.reference,
        ) {
            Ok(()) => {
                self.question_composer = None;
                navigation::verse_action_done(cx);
                navigation::notify_questions_changed(cx);
            }
            Err(error) => {
                if let Some(composer) = &mut self.question_composer {
                    composer.error = Some(crate::i18n::message(
                        "Не удалось сохранить вопрос: {}",
                        format_args!("{error:#}"),
                    ));
                }
            }
        }
        cx.notify();
    }

    /// Синхронизирует выпадающий список переводов с активным модулем
    /// (модуль мог быть установлен событием навигации, а не списком).
    fn sync_module_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(module) = &self.module else {
            return;
        };
        let index = self
            .translation_options
            .iter()
            .position(|option| &option.id == module);
        if let Some(index) = index {
            let selected = self.module_select.read(cx).selected_index(cx);
            if selected != Some(IndexPath::new(index)) {
                self.module_select.update(cx, |select, cx| {
                    select.set_selected_index(Some(IndexPath::new(index)), window, cx);
                });
            }
        }
    }

    /// Подпись места в шапке: «Бытие 3:16» (без имени модуля).
    fn location_label(&self) -> String {
        if self.book_title.is_empty() {
            crate::i18n::tr_static("Чтение").to_string()
        } else {
            // Короткое имя книги — компактный бегунок места (этап 20).
            let book = if self.book_short.is_empty() {
                &self.book_title
            } else {
                &self.book_short
            };
            format!("{} {}:{}", book, self.position.0, self.position.1)
        }
    }

    /// Публикует текущее место чтения для панелей словаря/комментариев
    /// (общий снимок в AppServices) и для бегунка места в Title bar
    /// (событие шины, architecture.md §6.6). Публикует только АКТИВНАЯ
    /// вкладка — место одно на приложение, иначе фоновые вкладки при
    /// восстановлении затирали бы место открытой.
    fn publish_location(&self, cx: &mut App) {
        if !self.active {
            return;
        }
        if let (Some(module), Some(book)) = (&self.module, self.book) {
            let location = shell::CurrentLocation {
                module: module.clone(),
                book,
                book_title: self.book_title.clone(),
                book_short: self.book_short.clone(),
                chapter: self.position.0,
                verse: self.position.1,
            };
            app_services(cx).set_location(location.clone());
            navigation::notify_location_changed(cx, location);
        }
    }

    /// Верхний видимый элемент списка управляет подписью места и
    /// разделяемым текущим местом чтения. Вызывается из scroll-обработчика
    /// списка — `list_state` здесь трогать нельзя (RefCell уже занят).
    fn sync_position_to(&mut self, top_ix: usize, _window: &mut Window, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let ix = top_ix.min(self.rows.len() - 1);
        let (book, book_title, book_short, position) = match &self.rows[ix] {
            Row::Verse {
                book,
                book_title,
                book_short,
                chapter,
                verse,
                ..
            } => (
                *book,
                book_title.clone(),
                book_short.clone(),
                (*chapter, *verse),
            ),
            Row::ChapterHeading {
                book,
                book_title,
                book_short,
                chapter,
                ..
            } => (*book, book_title.clone(), book_short.clone(), (*chapter, 1)),
            Row::PlanCompletion => return,
        };
        if position == self.position && self.book == Some(book) {
            return;
        }
        self.book = Some(book);
        self.book_title = book_title;
        self.book_short = book_short;
        self.position = position;
        // Publish the newest position once per interval, including a final
        // update after a fling. Never leave a second timer queued.
        let interval = Duration::from_millis(if crate::mobile::is_mobile_layout() {
            120
        } else {
            50
        });
        let remaining = interval.saturating_sub(self.last_position_publish.elapsed());
        if remaining.is_zero() {
            self._position_publish_task = None;
            self.last_position_publish = Instant::now();
            self.publish_location(cx);
            cx.notify();
            return;
        }
        if self._position_publish_task.is_some() {
            return;
        }
        self._position_publish_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            let _ = this.update(cx, |this, cx| {
                this._position_publish_task = None;
                this.last_position_publish = Instant::now();
                this.publish_location(cx);
                cx.notify();
            });
        }));
    }

    // --- Навигатор «книга → глава → стих» ---------------------------------

    pub(crate) fn open_navigator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.module.is_none() && crate::mobile::is_mobile_layout() {
            if let Some(option) = self.translation_options.first() {
                self.switch_module(option.id.clone(), window, cx);
            } else {
                navigation::request_open_mobile_settings(cx);
                return;
            }
        }
        let Some(module) = &self.module else {
            return;
        };
        let books = app_services(cx).books_of(module);
        if books.is_empty() {
            return;
        }
        let reference_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Перейти: Рим 5 7, Rom 4 6, Ρωμ 4 6"))
        });
        let text_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr_static(
                "Поиск по тексту всех переводов Библии",
            ))
        });
        self._subscriptions.push(cx.subscribe_in(
            &reference_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.navigator_jump(window, cx);
                }
            },
        ));
        self._subscriptions.push(cx.subscribe_in(
            &text_search_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.navigator_search_text(cx);
                } else if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        self.navigator = Some(Navigator {
            stage: NavStage::Book,
            books: Rc::new(books),
            picked_book: None,
            picked_chapter: None,
            chapter_count: 0,
            verse_count: 0,
            reference_input,
            text_search_input,
        });
        cx.notify();
    }

    fn navigator_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(navigator) = &self.navigator else {
            return;
        };
        let value = navigator.reference_input.read(cx).value().to_string();
        let Some(target) = shell::navigation::parse_jump(app_services(cx), &value) else {
            return;
        };
        self.navigator = None;
        self.open_book(
            &OpenBook::at(target.module, target.book, target.chapter, target.verse),
            window,
            cx,
        );
    }

    fn navigator_search_text(&mut self, cx: &mut Context<Self>) {
        let Some(navigator) = &self.navigator else {
            return;
        };
        let query = navigator
            .text_search_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if query.is_empty() {
            return;
        }
        self.navigator = None;
        cx.notify();
        // Do not maintain a second search implementation in the location
        // picker. The raw query is handed to the left SearchPanel, including
        // its selected match mode, source filters and result rendering.
        navigation::request_bible_search(cx, query);
    }

    fn close_navigator(&mut self, cx: &mut Context<Self>) {
        self.navigator = None;
        cx.notify();
    }

    fn navigator_back(&mut self, cx: &mut Context<Self>) {
        let Some(navigator) = &mut self.navigator else {
            return;
        };
        match navigator.stage {
            NavStage::Book => {
                self.navigator = None;
            }
            NavStage::Chapter => {
                navigator.stage = NavStage::Book;
                navigator.picked_book = None;
                navigator.chapter_count = 0;
            }
            NavStage::Verse => {
                navigator.stage = NavStage::Chapter;
                navigator.picked_chapter = None;
                navigator.verse_count = 0;
            }
        }
        cx.notify();
    }

    fn navigator_pick_book(&mut self, book: BookEntry, cx: &mut Context<Self>) {
        let (Some(module), Some(navigator)) = (&self.module, &mut self.navigator) else {
            return;
        };
        let count = app_services(cx).chapter_count_of(module, BookNumber(book.book_number));
        navigator.picked_book = Some(book);
        navigator.chapter_count = count.max(1);
        navigator.stage = NavStage::Chapter;
        cx.notify();
    }

    fn navigator_pick_chapter(&mut self, chapter: u16, cx: &mut Context<Self>) {
        let (Some(module), Some(navigator)) = (&self.module, &mut self.navigator) else {
            return;
        };
        let Some(book) = &navigator.picked_book else {
            return;
        };
        let count = app_services(cx).verse_count_of(module, BookNumber(book.book_number), chapter);
        navigator.picked_chapter = Some(chapter);
        navigator.verse_count = count.max(1);
        navigator.stage = NavStage::Verse;
        cx.notify();
    }

    fn navigator_pick_verse(&mut self, verse: u16, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(module), Some(navigator)) = (&self.module, &self.navigator) else {
            return;
        };
        let (Some(book), Some(chapter)) = (&navigator.picked_book, navigator.picked_chapter) else {
            return;
        };
        let request = OpenBook::at(module.clone(), BookNumber(book.book_number), chapter, verse);
        self.navigator = None;
        self.open_book(&request, window, cx);
    }

    fn begin_mobile_verse_selection(
        &mut self,
        book: BookNumber,
        chapter: u16,
        verse: u16,
        cx: &mut Context<Self>,
    ) {
        self.interlinear.open = false;
        self.mobile_selected_verses.clear();
        self.mobile_selected_verses.insert((book, chapter, verse));
        self.word_preview = None;
        navigation::clear_selected_word(cx);
        cx.notify();
    }

    /// Returns true while Android verse-selection mode consumed the tap.
    /// A tap toggles exactly one verse; an empty set exits the mode.
    fn extend_mobile_verse_selection(
        &mut self,
        book: BookNumber,
        chapter: u16,
        verse: u16,
        cx: &mut Context<Self>,
    ) -> bool {
        if !crate::mobile::is_mobile_layout() || self.mobile_selected_verses.is_empty() {
            return false;
        }
        shell::passages::toggle_selection(&mut self.mobile_selected_verses, (book, chapter, verse));
        self.word_preview = None;
        navigation::clear_selected_word(cx);
        cx.notify();
        true
    }

    pub(crate) fn is_active_reader(&self) -> bool {
        self.active
    }

    pub(crate) fn focus_reading(&self, window: &mut Window, cx: &mut App) {
        if self.active {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub(crate) fn back_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.active {
            return false;
        }
        // Usage replaces the entire reader, including its existing overlays.
        if self.usage.is_some() {
            self.close_usage(window, cx);
        } else if self.question_composer.is_some() {
            self.close_question_composer(cx);
        } else if let Some(picker) = &mut self.chain_picker {
            if picker.chosen.take().is_some() {
                picker.insertion = None;
                picker.error = None;
                cx.notify();
            } else {
                self.close_chain_picker(cx);
            }
        } else if self.tag_picker.is_some() {
            self.close_tag_picker(cx);
        } else if self.navigator.is_some() {
            self.navigator_back(cx);
        } else if self.word_preview.take().is_some() {
            navigation::clear_selected_word(cx);
            cx.notify();
        } else if self.interlinear.open {
            self.interlinear.open = false;
            cx.notify();
        } else {
            return false;
        }
        true
    }

    pub(crate) fn back_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.active || self.mobile_selected_verses.is_empty() {
            return false;
        }
        self.clear_mobile_verse_selection(cx);
        true
    }

    fn clear_mobile_verse_selection(&mut self, cx: &mut Context<Self>) {
        self.mobile_selected_verses.clear();
        cx.notify();
    }

    pub(crate) fn open_usage(
        &mut self,
        description: shell::WordDescription,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.usage = Some(cx.new(|cx| crate::usage::UsageWindow::new(description, window, cx)));
        self.acquire_usage_zoom(window, cx);
        cx.notify();
    }

    pub(crate) fn close_usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.usage = None;
        self.release_usage_zoom(window, cx);
        cx.notify();
    }

    fn acquire_usage_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active || self.usage.is_none() || self.usage_owns_zoom {
            return;
        }
        let Some(group) = self.tab_group.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        if group.read(cx).is_zoomed() {
            return;
        }
        // TabGroup::toggle_zoom asks its active panel whether it is visible.
        // Calling it while ReaderPanel itself is inside Entity::update causes
        // GPUI's double-lease panic. Defer until this update is fully released.
        self.usage_owns_zoom = true;
        self.usage_zoom_generation = self.usage_zoom_generation.wrapping_add(1);
        let generation = self.usage_zoom_generation;
        let reader = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let should_zoom = reader.upgrade().is_some_and(|reader| {
                let reader = reader.read(cx);
                reader.usage_zoom_generation == generation
                    && reader.usage_owns_zoom
                    && reader.active
                    && reader.usage.is_some()
            });
            if !should_zoom {
                return;
            }
            if !group.read(cx).is_zoomed() {
                group.update(cx, |group, cx| group.toggle_zoom(window, cx));
            }
        });
    }

    fn release_usage_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.usage_owns_zoom {
            return;
        }
        self.usage_owns_zoom = false;
        self.usage_zoom_generation = self.usage_zoom_generation.wrapping_add(1);
        let generation = self.usage_zoom_generation;
        let reader = cx.weak_entity();
        let Some(group) = self.tab_group.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        // Symmetric with acquire: unzooming also queries the active panel.
        window.defer(cx, move |window, cx| {
            let should_unzoom = reader.upgrade().is_none_or(|reader| {
                let reader = reader.read(cx);
                reader.usage_zoom_generation == generation && !reader.usage_owns_zoom
            });
            if should_unzoom && group.read(cx).is_zoomed() {
                group.update(cx, |group, cx| group.toggle_zoom(window, cx));
            }
        });
    }

    fn mobile_selected_range(&self) -> Option<VerseRef> {
        shell::passages::range(
            *self.mobile_selected_verses.first()?,
            *self.mobile_selected_verses.last()?,
        )
    }

    // --- Рендер ------------------------------------------------------------

    fn render_row(
        ix: usize,
        tab_id: u64,
        row: &Row,
        frame: &Frame<PreparedVerse>,
        module: &Option<ModuleId>,
        _current_book: Option<BookNumber>,
        _current_book_title: &str,
        _current_book_short: &str,
        reading_font: &str,
        reading_size: f32,
        verse_number_offset: Pixels,
        number_layout: Option<(Pixels, Pixels)>,
        reading_line_spacing: f32,
        line_height: DefiniteLength,
        reading_column_width: f32,
        module_is_hebrew: bool,
        reader_target: Option<&WeakEntity<Self>>,
        word_preview_enabled: bool,
        mobile_selected_verses: &BTreeSet<(BookNumber, u16, u16)>,
        reading_cursor: Option<&ReadingCursor>,
        show_reading_cursor: bool,
        history_highlight: Option<&Rc<HistoryHighlight>>,
        annotations: &shell::BookAnnotations,
        chain_marks: &HashMap<u16, HashSet<u16>>,
        tag_marks: &BTreeMap<(u16, u16), Vec<Tag>>,
        cross_ref_marks: &std::collections::BTreeSet<(u16, u16)>,
        question_marks: &std::collections::BTreeSet<(u16, u16)>,
        cx: &App,
    ) -> AnyElement {
        match row {
            Row::ChapterHeading {
                book_title,
                book_short,
                chapter,
                section_name,
                ..
            } => div()
                .w_full()
                .px_3()
                .pt_3()
                .pb_1()
                .child(
                    v_flex()
                        .when_some(section_name.clone(), |heading, section| {
                            heading.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(section),
                            )
                        })
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(format!(
                                    "{} {chapter}",
                                    if book_short.is_empty() {
                                        book_title
                                    } else {
                                        book_short
                                    }
                                )),
                        ),
                )
                .into_any_element(),
            Row::Verse {
                book,
                book_title,
                book_short,
                chapter,
                verse,
            } => {
                let clean = match frame.verse(ix, *verse) {
                    Lookup::Ready(text) => text,
                    Lookup::Pending => {
                        return div()
                            .w_full()
                            .h(px(56.))
                            .px_2()
                            .child(format!("{verse} …"))
                            .into_any_element();
                    }
                    Lookup::Missing => {
                        return div()
                            .w_full()
                            .p_2()
                            .child(crate::i18n::message("{} — текст недоступен", &verse))
                            .into_any_element();
                    }
                };
                let has_critical = clean.has_critical;
                let book_number = *book;
                let book = Some(book_number);
                let marks = annotations.marks_of(*chapter, *verse);
                let (chapter, verse) = (*chapter, *verse);

                let mut row = h_flex()
                    .id(("verse-row", ix))
                    .w_full()
                    .px(if crate::mobile::is_mobile_layout() {
                        px(crate::design::SCREEN_INSET)
                    } else {
                        px(12.)
                    })
                    .py(px(2.0 * reading_line_spacing.clamp(0.6, 1.8)))
                    .gap(if crate::mobile::is_mobile_layout() {
                        px(4.)
                    } else {
                        px(8.)
                    })
                    .items_start()
                    .rounded_sm()
                    // Клик вне слова снимает его выбор и активирует стих.
                    .on_click({
                        let target = reader_target.cloned();
                        let (module, book_title, book_short) = (
                            module.clone(),
                            book_title.to_string(),
                            book_short.to_string(),
                        );
                        move |_, _, cx| {
                            if let Some(target) = &target
                                && target
                                    .update(cx, |reader, cx| {
                                        reader.extend_mobile_verse_selection(
                                            book_number,
                                            chapter,
                                            verse,
                                            cx,
                                        )
                                    })
                                    .unwrap_or(false)
                            {
                                cx.stop_propagation();
                                return;
                            }
                            let (Some(module), Some(book)) = (&module, book) else {
                                return;
                            };
                            activate_verse(
                                cx,
                                &module,
                                book,
                                &book_title,
                                &book_short,
                                chapter,
                                verse,
                            );
                        }
                    })
                    .context_menu({
                        let source = VerseMenu {
                            target: reader_target.cloned(),
                            module: module.clone(),
                            book,
                            chapter,
                            verse,
                            title: book_title.to_string(),
                            short: book_short.to_string(),
                        };
                        move |menu, window, cx| {
                            if source.mobile_selection(cx) {
                                return menu;
                            }
                            source.menu(menu, tab_id, None, Self::selected_verse_range(window, cx))
                        }
                    });

                // Своя аннотация-выделение — фон всей строки (§3.6).
                if let Some(color) = marks.and_then(|marks| marks.highlight.as_deref()) {
                    row = row.bg(palette::highlight_bg(color, cx));
                }
                if crate::mobile::is_mobile_layout()
                    && mobile_selected_verses.contains(&(book_number, chapter, verse))
                {
                    row = row
                        .bg(cx.theme().list_active)
                        .border_1()
                        .border_color(cx.theme().accent);
                }

                let mut text_cell = div()
                    .flex_1()
                    .min_w_0()
                    .text_color(cx.theme().foreground)
                    .line_height(line_height);
                // Снимок настроек шрифта передаётся в render_row из render():
                // не блокируем Settings отдельно для каждой строки списка.
                if reading_size > 0.0 {
                    text_cell = text_cell.text_size(px(reading_size));
                } else {
                    text_cell = text_cell.text_sm();
                }
                if !reading_font.is_empty() {
                    text_cell = text_cell.font_family(reading_font.to_string());
                }
                if reading_column_width > 0.0 {
                    text_cell = text_cell.max_w(px(reading_column_width));
                }
                // Подчёркивание стиха — цветная полоса снизу текста
                // (SelectablеText underline не умеет; v1-оформление).
                if let Some(color) = marks.and_then(|marks| marks.underline.as_deref()) {
                    text_cell = text_cell
                        .border_b_2()
                        .border_color(palette::underline_fg(color, cx));
                }
                // Цвет текста всего стиха (меню «Оформление стиха» панели Verse).
                if let Some(color) = marks.and_then(|marks| marks.text_color.as_deref()) {
                    text_cell = text_cell.text_color(palette::word_fg(color, cx));
                }
                let has_chain = chain_marks
                    .get(&chapter)
                    .is_some_and(|verses| verses.contains(&verse));
                let has_parallel = cross_ref_marks.contains(&(chapter, verse));
                let tags = tag_marks
                    .get(&(chapter, verse))
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let cursor_here = show_reading_cursor
                    && reading_cursor
                        .is_some_and(|c| c.matches(module, book, chapter, verse, c.word_index));
                let location = VerseLocation {
                    row_ix: ix,
                    tab_id,
                    chapter,
                    verse,
                    module,
                    book,
                    book_title,
                    book_short,
                };
                let target_word = history_highlight.filter(|h| {
                    h.target
                        .matches(module, book, chapter, verse, h.target.word_index)
                });
                let content = if let Some((number_size, number_top)) = number_layout
                    && !module_is_hebrew
                    && !has_chain
                    && !has_parallel
                    && !has_critical
                    && tags.is_empty()
                    && target_word.is_none()
                    && marks.is_none_or(|m| m.words.is_empty())
                    && !clean.rtl
                {
                    Self::mobile_paragraph(
                        location,
                        &clean,
                        reader_target,
                        word_preview_enabled,
                        number_size,
                        number_top,
                        reading_cursor.filter(|_| cursor_here),
                        marks,
                        cx,
                    )
                } else {
                    Self::render_verse_text(
                        location,
                        &clean,
                        reader_target,
                        word_preview_enabled,
                        reading_cursor,
                        show_reading_cursor,
                        target_word,
                        has_critical,
                        has_chain,
                        has_parallel,
                        verse_number_offset,
                        tags,
                        marks,
                        cx,
                    )
                };
                text_cell = text_cell.child(content);

                // Маркеры справа: ✎ — мой комментарий, • — аннотации или
                // комментарии в других модулях (только индикатор, §3.6),
                // ⛓ — стих используется в цепочке (§6.8).
                let mut markers = h_flex().flex_shrink_0().gap_1().text_xs();
                if marks.is_some_and(|marks| marks.own_comment) {
                    markers = markers.child(
                        Icon::new(gpui_kit::assets::IconName::MessageSquare)
                            .xsmall()
                            .text_color(cx.theme().list_highlight_foreground),
                    );
                }
                if marks.is_some_and(|marks| marks.foreign) {
                    markers = markers.child(
                        Icon::new(gpui_kit::assets::IconName::Dot)
                            .size(crate::ui_scale::icon_size(cx))
                            .text_color(cx.theme().muted_foreground),
                    );
                }
                if question_marks.contains(&(chapter, verse)) {
                    markers = markers.child(
                        Icon::new(gpui_kit::assets::IconName::CircleQuestionMark)
                            .size(crate::ui_scale::icon_size(cx))
                            .text_color(cx.theme().accent),
                    );
                }
                let text_cell: AnyElement = if reading_column_width > 0.0 {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_center()
                        .child(text_cell)
                        .into_any_element()
                } else {
                    text_cell.into_any_element()
                };

                if module_is_hebrew {
                    row.child(markers).child(text_cell).into_any_element()
                } else {
                    row.child(text_cell).child(markers).into_any_element()
                }
            }
            Row::PlanCompletion => div().into_any_element(),
        }
    }

    fn render_plan_completion(
        completed: bool,
        date: chrono::NaiveDate,
        reader: WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        v_flex()
            .w_full()
            .items_center()
            .gap_2()
            .px_3()
            .py_6()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::message(
                        "План на {} прочитан",
                        date.format("%d.%m.%Y"),
                    )),
            )
            .child(
                Button::new("finish-reading-plan")
                    .large()
                    .when(completed, |button| {
                        button.primary().icon(gpui_kit::assets::IconName::Check)
                    })
                    .label(if completed {
                        crate::i18n::tr_static("Чтение закончено — снять отметку")
                    } else {
                        crate::i18n::tr_static("Закончил чтение")
                    })
                    .on_click(move |_, _, cx| {
                        let _ = reader.update(cx, |reader, cx| reader.toggle_plan_completed(cx));
                    }),
            )
            .into_any_element()
    }

    fn finish_style_change(result: anyhow::Result<()>, cx: &mut App) {
        if let Err(error) = result {
            log::error!("change local annotation: {error:#}");
            return;
        }
        navigation::notify_annotations_changed(cx);
        navigation::verse_action_done(cx);
    }

    fn word_style_menu(
        menu: gpui_kit::component::menu::PopupMenu,
        anchor: AnchoredRef,
    ) -> gpui_kit::component::menu::PopupMenu {
        let reference = &anchor.reference;
        let id = format!(
            "word-{}-{}-{}-{}-{:?}",
            anchor.module, reference.book.0, reference.chapter, reference.verse, anchor.word_index,
        );
        menu.item(Self::local_style_item("Цвет слова", id, anchor.clone()))
            .item(
                crate::mobile::menu_item(crate::i18n::tr_static("Сбросить фон и цвет слова"))
                    .on_click(move |_, _, cx| {
                        Self::finish_style_change(
                            shell::clear_word_colors(app_services(cx), &anchor),
                            cx,
                        );
                    }),
            )
    }

    /// Вложенная палитра контекстного меню. Popover привязан к строке меню,
    /// поэтому раскрывается сбоку от места клика и не перекрывает выбранное
    /// слово/стих. В правую панель этот сценарий больше не маршрутизируется.
    fn local_style_item(label: &'static str, id: String, anchor: AnchoredRef) -> PopupMenuItem {
        PopupMenuItem::element(move |_, cx| {
            let anchor_for_content = anchor.clone();
            let content_id = id.clone();
            Popover::new(SharedString::from(format!("local-style-{id}")))
                .trigger(
                    Button::new(SharedString::from(format!("local-style-trigger-{id}")))
                        .ghost()
                        .xsmall()
                        .w_full()
                        // Keep the item typography identical to ordinary
                        // context-menu entries; the colour palette opens on
                        // click without a nested-menu chevron.
                        .label(crate::i18n::tr(cx, label)),
                )
                .content(move |_, window, cx| {
                    let width = (window.viewport_size().width - px(56.)).clamp(px(160.), px(264.));
                    let mobile = crate::mobile::is_mobile_layout();
                    let mut panel = v_flex().w(width).gap_2();
                    for (row_label, kind) in [
                        ("Фон", AnnotationKind::Highlight),
                        ("Цвет шрифта", AnnotationKind::WordColor),
                        ("Подчёркивание", AnnotationKind::Underline),
                    ] {
                        // Use the same pointer handling for a swatch and its reset.
                        // A nested Button handles mouse-down separately in the popup.
                        let action = |color: Option<&'static str>| {
                            let anchor = anchor_for_content.clone();
                            let popover = cx.weak_entity();
                            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                cx.stop_propagation();
                                let result = match color {
                                    Some(name) => shell::set_annotation(
                                        app_services(cx),
                                        anchor.clone(),
                                        kind,
                                        name,
                                    ),
                                    None => {
                                        shell::clear_annotation(app_services(cx), &anchor, kind)
                                    }
                                };
                                if result.is_ok() {
                                    let _ =
                                        popover.update(cx, |state, cx| state.dismiss(window, cx));
                                }
                                Self::finish_style_change(result, cx);
                            }
                        };
                        let mut swatches = h_flex().w_full().gap_1().items_center();
                        for name in ["yellow", "green", "blue", "pink", "orange", "purple"] {
                            let color = palette::base(name, cx);
                            swatches = swatches.child(
                                div()
                                    .id(ElementId::Name(
                                        format!("local-style-{content_id}-{kind:?}-{name}").into(),
                                    ))
                                    .flex_1()
                                    .h(px(if mobile { 36. } else { 24. }))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(color)
                                    .cursor_pointer()
                                    .hover(|style| style.border_color(cx.theme().foreground))
                                    .when(!crate::mobile::is_mobile_layout(), |item| {
                                        item.tooltip({
                                            let label = crate::i18n::tr(cx, palette::label(name));
                                            move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    label.clone(),
                                                )
                                                .build(window, cx)
                                            }
                                        })
                                    })
                                    .on_click(action(Some(name))),
                            );
                        }
                        let reset = h_flex()
                            .id(SharedString::from(format!(
                                "local-style-clear-{content_id}-{kind:?}"
                            )))
                            .h(px(if mobile { 40. } else { 28. }))
                            .px_2()
                            .gap_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(cx.theme().muted))
                            .child(Icon::new(gpui_kit::assets::IconName::X).xsmall())
                            .child(div().text_sm().child(crate::i18n::tr(cx, "Сбросить")))
                            .on_click(action(None));
                        panel = panel.child(
                            v_flex()
                                .w_full()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .min_w_0()
                                                .text_size(px(crate::ui_scale::panel_font_size(
                                                    cx, 12.0,
                                                )))
                                                .text_color(cx.theme().muted_foreground)
                                                .child(crate::i18n::tr(cx, row_label)),
                                        )
                                        .child(reset),
                                )
                                .child(swatches),
                        );
                    }
                    panel
                })
        })
    }

    /// Контекстное меню строки стиха. Мутации — через shell; о результате
    /// панели узнают событием AnnotationsChanged.
    fn verse_context_menu(
        menu: gpui_kit::component::menu::PopupMenu,
        target_tab: u64,
        module: &Option<ModuleId>,
        book: Option<BookNumber>,
        chapter: u16,
        verse: u16,
        book_title: &str,
        book_short: &str,
        word: Option<bible_domain::verse::VerseToken>,
        selected_range: Option<VerseRef>,
        selected_verses: Option<Vec<(u16, u16)>>,
    ) -> gpui_kit::component::menu::PopupMenu {
        let (Some(module), Some(book)) = (module.clone(), book) else {
            return menu;
        };
        let copy_references = selected_verses.unwrap_or_else(|| {
            let range = selected_range.unwrap_or_else(|| VerseRef::single(book, chapter, verse));
            range.singles().map(|r| (r.chapter, r.verse)).collect()
        });
        let copy_module = module.clone();
        let copy_short = if book_short.is_empty() {
            book_title
        } else {
            book_short
        }
        .to_owned();
        let menu = if crate::mobile::is_mobile_layout() {
            let last = copy_references.last().copied().unwrap_or((chapter, verse));
            let address = if copy_references.len() > 1 {
                format!("{copy_short} {chapter}:{verse}–{}:{}", last.0, last.1)
            } else {
                format!("{copy_short} {chapter}:{verse}")
            };
            menu.scrollable(true).label(address)
        } else {
            menu
        };
        let mut menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Копировать")).on_click(
                move |_, _, cx| {
                    if let Some(text) = copy_numbered_verses(
                        app_services(cx),
                        &copy_module,
                        book,
                        &copy_short,
                        &copy_references,
                    ) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        navigation::verse_action_done(cx);
                    }
                },
            ),
        );
        if let Some(source) = selected_range {
            let preferred = module.clone();
            let tag_range = source;
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Тег выделенных стихов…"))
                    .on_click(move |_, _, cx| {
                        navigation::request_open_tag_picker_for_tab(cx, tag_range, target_tab);
                    }),
            );
        }
        if selected_range.is_none() || !crate::mobile::is_mobile_layout() {
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Тег стиха…")).on_click({
                    let reference = VerseRef::single(book, chapter, verse);
                    move |_, _, cx| {
                        navigation::request_open_tag_picker_for_tab(cx, reference, target_tab);
                    }
                }),
            );
        }
        let question_reference =
            selected_range.unwrap_or_else(|| VerseRef::single(book, chapter, verse));
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Добавить вопрос…")).on_click({
                let module = module.clone();
                move |_, _, cx| {
                    navigation::request_open_question_composer(
                        cx,
                        module.clone(),
                        question_reference,
                        target_tab,
                    );
                }
            }),
        );
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Добавить в цепочку…")).on_click({
                let reference = VerseRef::single(book, chapter, verse);
                move |_, _, cx| {
                    navigation::request_open_chain_picker_for_tab(cx, reference, target_tab);
                }
            }),
        );
        if let Some(source) = selected_range {
            let preferred = module.clone();
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static(
                    "Добавить параллельное место для выделенных стихов",
                ))
                .on_click(move |_, window, cx| {
                    crate::verse_picker::open_for_personal_cross_ref(
                        source,
                        Some(preferred.clone()),
                        window,
                        cx,
                    );
                }),
            );
        }
        menu = menu.separator();
        let tag_query = word
            .as_ref()
            .map(|token| token.text.clone())
            .unwrap_or_default();
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Искать по тегам…")).on_click(
                move |_, _, cx| {
                    navigation::verse_action_done(cx);
                    navigation::request_open_tag_search(cx, tag_query.clone());
                },
            ),
        );
        if let Some(token) = &word {
            menu = Self::word_style_menu(
                menu,
                AnchoredRef {
                    module: module.clone(),
                    reference: VerseRef::single(book, chapter, verse),
                    word_index: Some(token.word_index_in_verse),
                },
            );
        }
        menu = menu.item(Self::local_style_item(
            crate::i18n::tr_static("Цвет стиха"),
            format!("verse-{}-{}-{}", book.0, chapter, verse),
            AnchoredRef {
                module: module.clone(),
                reference: VerseRef::single(book, chapter, verse),
                word_index: None,
            },
        ));

        // For a range show only the range action above. Offering an extra
        // single-verse action in the same menu made it easy to save a
        // different source than the user had selected.
        if selected_range.is_none() {
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Добавить параллельный стих"))
                    .on_click({
                        let module = module.clone();
                        move |_, window, cx| {
                            crate::verse_picker::open_for_personal_cross_ref(
                                VerseRef::single(book, chapter, verse),
                                Some(module.clone()),
                                window,
                                cx,
                            );
                        }
                    }),
            );
        }

        // Комментарий к стиху (этап 24): стих становится активным для
        // панели «Verse», раскрывается её секция Notes с редактором.
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Комментарий к стиху")).on_click({
                let (module, book_title, book_short) = (
                    module.clone(),
                    book_title.to_string(),
                    book_short.to_string(),
                );
                move |_, _, cx| {
                    navigation::verse_action_done(cx);
                    navigation::history_set_active(cx, target_tab);
                    activate_verse(cx, &module, book, &book_title, &book_short, chapter, verse);
                    navigation::request_open_verse_section(cx, navigation::VerseSection::Notes);
                }
            }),
        );

        menu
    }

    fn selected_verse_range(window: &mut Window, cx: &mut App) -> Option<VerseRef> {
        shell::passages::selected_range(&TextSelection::selected_copy(window, cx).groups)
    }

    fn activate_word(
        event: &ClickEvent,
        (offset, line): (usize, usize),
        token: &bible_domain::verse::VerseToken,
        module: &Option<ModuleId>,
        book: Option<BookNumber>,
        book_title: &str,
        book_short: &str,
        chapter: u16,
        verse: u16,
        tap_target: Option<&WeakEntity<Self>>,
        word_preview_enabled: bool,
        cx: &mut App,
    ) {
        let preview = tap_target.filter(|target| {
            word_preview_enabled
                && (token.strong.is_some()
                    || token.morph.is_some()
                    || target
                        .upgrade()
                        .is_some_and(|reader| reader.read(cx).interlinear.layout.is_some()))
        });
        // An open word card is modal for the next word tap:
        // that tap only dismisses the existing card. Check it
        // before every other word action, including mobile
        // verse selection, so "any word" behaves identically.
        if let Some(target) = tap_target
            && target
                .update(cx, |reader, cx| {
                    let closed = reader.word_preview.take().is_some();
                    if closed {
                        cx.notify();
                    }
                    closed
                })
                .unwrap_or(false)
        {
            cx.stop_propagation();
            return;
        }
        if let Some(target) = tap_target
            && let Some(book) = book
            && target
                .update(cx, |reader, cx| {
                    reader.extend_mobile_verse_selection(book, chapter, verse, cx)
                })
                .unwrap_or(false)
        {
            cx.stop_propagation();
            return;
        }
        // ClickEvent is emitted only for a completed tap, not
        // for a drag selection.  Do not reject it merely
        // because a previous text selection still exists:
        // that made the first click after selecting text look
        // like it had been lost.
        let (Some(module), Some(book)) = (module, book) else {
            return;
        };
        let description = shell::describe_word(
            app_services(cx),
            module,
            book,
            book_title,
            chapter,
            verse,
            token,
        );
        if let (Some(reader), ClickEvent::Mouse(click)) = (preview, event) {
            let position = click.up.position + point(px(4.), px(8.));
            let _ = reader.update(cx, |this, cx| {
                this.word_preview = Some((position, description.clone()));
                cx.notify();
            });
        }
        // Клик по слову — тоже активация стиха (этап 14):
        // SelectableText внутри перехватывает mouse down,
        // поэтому событие строки может не дойти — шлём
        // явно, чтобы секции панели «Verse» перечитали стих.
        activate_verse(cx, &module, book, &book_title, &book_short, chapter, verse);
        navigation::select_word_at(cx, description, offset, line);
        cx.stop_propagation();
    }

    // One shaped paragraph and one tap handler for the common mobile path.
    // The row already handles long presses. Inline controls, RTL and custom
    // word decorations continue to use the full element layout.
    fn mobile_paragraph(
        location: VerseLocation<'_>,
        paragraph: &Rc<PreparedVerse>,
        reader_target: Option<&WeakEntity<Self>>,
        word_preview_enabled: bool,
        number_size: Pixels,
        number_top: Pixels,
        cursor_word: Option<&ReadingCursor>,
        marks: Option<&shell::VerseMarks>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let mut highlights = vec![(
            0..paragraph.prefix,
            HighlightStyle {
                // Highlight colors blend over the foreground, so a clear
                // color alone would leave the full-size number visible.
                fade_out: Some(1.0),
                ..Default::default()
            },
        )];
        {
            let settings = app_services(cx).settings();
            if settings.morphology_color_scheme
                == shell::settings::MorphologyColorScheme::PartsOfSpeech
                && marks.is_none_or(|marks| marks.text_color.is_none())
            {
                let bg = marks
                    .and_then(|m| m.highlight.as_deref())
                    .map(|color| theme.background.blend(palette::highlight_bg(color, cx)))
                    .unwrap_or(theme.background);
                for token in &paragraph.tokens {
                    let range =
                        token.range.start + paragraph.prefix..token.range.end + paragraph.prefix;
                    if !range.is_empty()
                        && let Some(morph) = token.morph.as_deref()
                        && let Some(color) = crate::morphology_colors::color(
                            morph,
                            &settings.morphology_colors,
                            bg,
                            settings.morphology_color_contrast.clamp(0.6, 1.4),
                        )
                    {
                        highlights.push((
                            range.clone(),
                            HighlightStyle {
                                color: Some(color),
                                ..Default::default()
                            },
                        ));
                    }
                }
            }
        }
        let text = StyledText::new(paragraph.text.clone()).with_highlights(highlights);
        let layout = text.layout().clone();
        let lines = layout.clone();
        let caret = cursor_word.and_then(|cursor| {
            let token = paragraph.tokens.iter().find(|t| cursor.matches_token(t))?;
            let index = paragraph.prefix + token.range.start + cursor.offset.min(token.range.len());
            Some(caret::overlay(cx, layout.clone(), index))
        });
        let paragraph = paragraph.clone();
        let target = reader_target.cloned();
        let module = location.module.clone();
        let book_title = location.book_title.to_owned();
        let book_short = location.book_short.to_owned();
        div()
            .id(("verse-paragraph", location.row_ix))
            .relative()
            .w_full()
            .child(text)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(number_top)
                    .text_size(number_size)
                    .text_color(theme.muted_foreground)
                    .child(location.verse.to_string()),
            )
            .children(caret)
            .on_prepaint(move |bounds, _, cx| {
                let height = lines.line_height();
                if height <= px(0.) {
                    return;
                }
                let mut all = cx.global::<ReaderLineBounds>().0.borrow_mut();
                let rows = all.entry(location.tab_id).or_default();
                let count = (bounds.size.height / height).round() as usize;
                for line in 0..count {
                    rows.insert(
                        (location.row_ix, line),
                        Bounds::new(
                            point(bounds.left(), bounds.top() + height * line as f32),
                            size(bounds.size.width, height),
                        ),
                    );
                }
            })
            .on_click(move |event, _, cx| {
                if let Ok(index) = layout.index_for_position(event.position())
                    && let Some(token) = paragraph.token_at(index)
                {
                    Self::activate_word(
                        event,
                        (index - paragraph.prefix - token.range.start, 0),
                        token,
                        &module,
                        location.book,
                        &book_title,
                        &book_short,
                        location.chapter,
                        location.verse,
                        target.as_ref(),
                        word_preview_enabled,
                        cx,
                    );
                }
            })
            .into_any_element()
    }

    /// Текст стиха: самостоятельный SelectableText для слова и отдельный
    /// участок для пробелов/пунктуации. Подчёркивание не захватывает пробел.
    /// Слова — кликабельные
    /// (hover-подсветка, клик → панель «Слово»; hover-карточка Strong's,
    /// когда панель «Слово» закрыта). Каждый участок — самостоятельный
    /// SelectableText (общий handle на книгу не работает — update_runs
    /// затирает runs при каждом paint); сквозное выделение собирает
    /// оконный слой по document_order (architecture.md §6.3.2).
    fn render_verse_text(
        location: VerseLocation<'_>,
        clean: &PreparedVerse,
        reader_target: Option<&WeakEntity<Self>>,
        word_preview_enabled: bool,
        reading_cursor: Option<&ReadingCursor>,
        show_reading_cursor: bool,
        target_word: Option<&Rc<HistoryHighlight>>,
        has_critical: bool,
        has_chain: bool,
        has_personal_cross_ref: bool,
        verse_number_offset: Pixels,
        tags: &[Tag],
        marks: Option<&shell::VerseMarks>,
        cx: &App,
    ) -> AnyElement {
        let VerseLocation {
            row_ix,
            tab_id,
            chapter,
            verse,
            module,
            book,
            book_title,
            book_short,
        } = location;
        // Бюджет участков на стих — для уникальных id и document_order.
        const CHUNK_BUDGET: usize = 4096;

        let is_hebrew = clean.rtl;

        let (morphology_colors, morphology_contrast) = {
            let settings = app_services(cx).settings();
            (
                (settings.morphology_color_scheme
                    == shell::settings::MorphologyColorScheme::PartsOfSpeech)
                    .then(|| settings.morphology_colors.clone()),
                settings.morphology_color_contrast.clamp(0.6, 1.4),
            )
        };
        let morphology_background = marks
            .and_then(|marks| marks.highlight.as_deref())
            .map(|color| {
                cx.theme()
                    .background
                    .blend(palette::highlight_bg(color, cx))
            })
            .unwrap_or_else(|| cx.theme().background);
        let tokens = &clean.tokens;
        let mut spans: Vec<AnyElement> = Vec::with_capacity(tokens.len() * 2 + 2);
        spans.push(
            div()
                .mr_1()
                .relative()
                .top(-verse_number_offset)
                .text_size(px({
                    let settings = app_services(cx).settings();
                    if settings.verse_number_font_size > 0.0 {
                        settings.verse_number_font_size * settings.interface_scale
                    } else {
                        12.0 * settings.interface_scale
                    }
                }))
                .text_color(cx.theme().muted_foreground)
                .child(verse.to_string())
                .into_any_element(),
        );
        let copy_group = bible_copy_group(book.unwrap_or(BookNumber(0)), chapter, verse);
        let group = linked::selection_group(tab_id, cx);
        let mut cursor = 0usize;
        // Обход через peekable даёт следующий диапазон за O(1), без
        // повторного поиска по оставшейся части токенов для каждого слова.
        let mut token_iter = tokens
            .iter()
            .filter(|token| token.range.end > token.range.start)
            .peekable();

        while let Some(token) = token_iter.next() {
            // Ведущий разделитель стиха (открывающая кавычка и т.п.) —
            // отдельным некликабельным участком.
            if token.range.start > cursor {
                let id = row_ix * CHUNK_BUDGET + spans.len();
                let text = clean.body()[cursor..token.range.start].to_string();
                spans.push(verse_chunk(id, text, copy_group, tab_id, group));
            }
            // Слово и хвостовые разделители — разные участки, чтобы
            // border-bottom подчёркивал только буквы, а не следующий пробел.
            let span_end = token_iter
                .peek()
                .map(|next| next.range.start)
                .unwrap_or(clean.body().len());
            let span_text = clean.body()[token.range.clone()].to_string();
            let trailing_text = clean.body()[token.range.end..span_end].to_string();
            cursor = span_end;

            let id = row_ix * CHUNK_BUDGET + spans.len();
            let part = token.word_index_in_verse * 2 + 1;
            let (word_text, layout) = caret::word_text(
                ("verse-chunk", id),
                span_text,
                tab_id,
                group,
                copy_group,
                part,
                id,
            );
            let hit_layout = layout.clone();

            let tap_target = reader_target.cloned();
            let mut word_span = div()
                .id(("verse-word", id))
                .rounded_sm()
                .child(word_text)
                .on_click({
                    let (module, book_title, book_short, token) = (
                        module.clone(),
                        book_title.to_string(),
                        book_short.to_string(),
                        token.clone(),
                    );
                    move |event: &ClickEvent, _window, cx| {
                        Self::activate_word(
                            event,
                            (caret::hit(&hit_layout, event.position()), 0),
                            &token,
                            &module,
                            book,
                            &book_title,
                            &book_short,
                            chapter,
                            verse,
                            tap_target.as_ref(),
                            word_preview_enabled,
                            cx,
                        );
                    }
                });
            // Mobile long presses are already handled by the verse row.
            // Build the per-word menu wrapper only on desktop.
            let with_menu = |word_span: Stateful<Div>| {
                word_span.context_menu({
                    let source = VerseMenu {
                        target: reader_target.cloned(),
                        module: module.clone(),
                        book,
                        chapter,
                        verse,
                        title: book_title.to_string(),
                        short: book_short.to_string(),
                    };
                    let token = token.clone();
                    let verse_text = clean.body().to_owned();
                    move |menu, window, cx| {
                        if source.mobile_selection(cx) {
                            return menu;
                        }
                        let module = source.module.clone();
                        let book_short = source.short.clone();
                        let book_title = source.title.clone();
                        let selected_text = TextSelection::selected_text(window, cx);
                        let selected_range = Self::selected_verse_range(window, cx);
                        let mut menu = menu
                            .item(source.copy_item(
                                crate::i18n::tr_static("Копировать слово"),
                                token.text.clone(),
                                String::new(),
                            ))
                            .item(source.copy_item(
                                crate::i18n::tr_static("Копировать стих"),
                                verse_text.clone(),
                                selected_text.clone(),
                            ));
                        if let Some(source) = selected_range {
                            let module = module.clone();
                            menu = menu.item(
                                crate::mobile::menu_item(crate::i18n::tr_static(
                                    "Тег выделенных стихов…",
                                ))
                                .on_click(move |_, _, cx| {
                                    navigation::request_open_tag_picker_for_tab(cx, source, tab_id);
                                }),
                            );
                            menu = menu.item(
                                crate::mobile::menu_item(crate::i18n::tr_static(
                                    "Добавить параллельное место для выделенных стихов",
                                ))
                                .on_click(move |_, window, cx| {
                                    crate::verse_picker::open_for_personal_cross_ref(
                                        source,
                                        module.clone(),
                                        window,
                                        cx,
                                    );
                                }),
                            );
                        }
                        menu = menu.separator().item(
                            crate::mobile::menu_item(crate::i18n::tr_static(
                                "Подробнее — панель «Слово»",
                            ))
                            .on_click({
                                let (module, book_title, token) =
                                    (module.clone(), book_title.clone(), token.clone());
                                let book_short = book_short.clone();
                                move |_, _, cx| {
                                    let (Some(module), Some(book)) = (&module, book) else {
                                        return;
                                    };
                                    let description = shell::describe_word(
                                        app_services(cx),
                                        module,
                                        book,
                                        &book_title,
                                        chapter,
                                        verse,
                                        &token,
                                    );
                                    navigation::verse_action_done(cx);
                                    navigation::request_activate_verse(
                                        cx,
                                        navigation::VerseActivated {
                                            module: module.clone(),
                                            book,
                                            chapter,
                                            verse,
                                            book_title: book_title.clone(),
                                            book_short: book_short.clone(),
                                        },
                                    );
                                    navigation::request_open_verse_section(
                                        cx,
                                        navigation::VerseSection::Word,
                                    );
                                    navigation::request_select_word(cx, description);
                                }
                            }),
                        );
                        // Статья Strong's — запрос в словарь при открытии меню.
                        if let (Some(module), Some(book)) = (module.clone(), book) {
                            let description = shell::describe_word(
                                app_services(cx),
                                &module,
                                book,
                                &book_title,
                                chapter,
                                verse,
                                &token,
                            );
                            let usage_description = description.clone();
                            menu = menu.item(
                                crate::mobile::menu_item(crate::i18n::tr_static(
                                    "График употребляемости",
                                ))
                                .on_click(move |_, _, cx| {
                                    navigation::verse_action_done(cx);
                                    crate::usage::open_word_usage(usage_description.clone(), cx);
                                }),
                            );
                            if description.strong_entry.is_some() {
                                if let (Some(strong), Some(dict)) =
                                    (&description.strong, &description.strongs_dict)
                                {
                                    let label =
                                        crate::i18n::message("Strong's {} — в словаре", &strong);
                                    let (dict, topic) = (dict.clone(), strong.clone());
                                    menu = menu.item(crate::mobile::menu_item(label).on_click(
                                        move |_, _, cx| {
                                            navigation::verse_action_done(cx);
                                            navigation::request_open_topic(
                                                cx,
                                                dict.clone(),
                                                topic.clone(),
                                            );
                                        },
                                    ));
                                }
                            }
                        }
                        source.menu(menu.separator(), tab_id, Some(token.clone()), None)
                    }
                })
            };

            // Пословные аннотации (этап 6, §3.6): фон слова, цвет текста,
            // подчёркивание. word_index — из парсера стиха.
            let word_has_text_color = marks.is_some_and(|marks| {
                marks.words.iter().any(|(word_ix, kind, _)| {
                    *word_ix == token.word_index_in_verse && *kind == AnnotationKind::WordColor
                })
            });
            let word_morphology_background = marks
                .and_then(|marks| {
                    marks.words.iter().find_map(|(word_ix, kind, color)| {
                        (*word_ix == token.word_index_in_verse
                            && *kind == AnnotationKind::Highlight)
                            .then(|| morphology_background.blend(palette::highlight_bg(color, cx)))
                    })
                })
                .unwrap_or(morphology_background);
            if !word_has_text_color
                && marks.is_none_or(|marks| marks.text_color.is_none())
                && let (Some(colors), Some(morph)) = (&morphology_colors, token.morph.as_deref())
                && let Some(color) = crate::morphology_colors::color(
                    morph,
                    colors,
                    word_morphology_background,
                    morphology_contrast,
                )
            {
                word_span = word_span.text_color(color);
            }
            let active_cursor = reading_cursor.filter(|cursor| {
                show_reading_cursor
                    && cursor.matches_token(token)
                    && cursor.matches(module, book, chapter, verse, token.word_index_in_verse)
            });
            if let Some(marks) = marks {
                for (word_ix, kind, color) in &marks.words {
                    if *word_ix != token.word_index_in_verse {
                        continue;
                    }
                    word_span = match kind {
                        AnnotationKind::Highlight => word_span.bg(palette::highlight_bg(color, cx)),
                        AnnotationKind::WordColor => {
                            word_span.text_color(palette::word_fg(color, cx))
                        }
                        AnnotationKind::Underline => word_span
                            .border_b_1()
                            .border_color(palette::underline_fg(color, cx)),
                    };
                }
            }
            let highlight = target_word
                .filter(|h| h.target.matches_token(token))
                .cloned();
            if highlight.is_some() {
                word_span = word_span
                    .bg(cx.theme().primary)
                    .text_color(cx.theme().primary_foreground)
                    .border_1()
                    .border_color(cx.theme().accent)
                    .rounded_sm();
            }
            if let Some(cursor) = active_cursor {
                // The caret is an overlay, so it has no effect on the word's
                // dimensions, wrapping, highlighting, or bottom underline.
                word_span = word_span
                    .relative()
                    .child(caret::overlay(cx, layout, cursor.offset));
            }

            let word_span = word_span.on_prepaint(move |bounds, window, cx| {
                if let Some(h) = &highlight {
                    h.reveal(bounds, window);
                }
                cx.global::<ReaderLineBounds>()
                    .0
                    .borrow_mut()
                    .entry(tab_id)
                    .or_default()
                    .insert((row_ix, id), bounds);
            });
            spans.push(if crate::mobile::is_mobile_layout() {
                word_span.into_any_element()
            } else {
                with_menu(word_span).into_any_element()
            });

            if !trailing_text.is_empty() {
                let trailing_id = row_ix * CHUNK_BUDGET + spans.len();
                let trailing = if crate::mobile::is_mobile_layout() {
                    div().child(trailing_text).into_any_element()
                } else {
                    SelectableText::new(("verse-chunk", trailing_id), trailing_text)
                        .document_location(tab_id, group, copy_group, part + 1)
                        .flow_selection()
                        .copy_group(copy_group)
                        .document_order(trailing_id as u64)
                        .into_any_element()
                };
                spans.push(trailing);
            }
        }
        if cursor < clean.body().len() {
            let chunk_ix = spans.len();
            let text = clean.body()[cursor..].to_string();
            let id = row_ix * CHUNK_BUDGET + chunk_ix;
            spans.push(verse_chunk(id, text, copy_group, tab_id, group));
        }

        if has_critical && let (Some(module), Some(book)) = (module.clone(), book) {
            let reference = VerseRef::single(book, chapter, verse);
            let label = format!(
                "{book_short} {chapter}:{verse} · {}",
                crate::i18n::tr_static("Критический аппарат")
            );
            spans.push(
                HoverCard::new(("verse-critical", row_ix))
                    .open_delay(Duration::from_millis(250))
                    .trigger(
                        div().id(("verse-critical-icon", row_ix)).px_1().child(
                            Icon::new(gpui_kit::assets::IconName::FileText)
                                .size(crate::ui_scale::icon_size(cx))
                                .text_color(cx.theme().muted_foreground),
                        ),
                    )
                    .content(move |_, _, cx| {
                        let text = app_services(cx)
                            .verse_range(&module, &reference)
                            .map(|raw| crate::verse_preview::display_text(&raw, true))
                            .unwrap_or_else(|error| {
                                crate::i18n::message("Не удалось прочитать стих: {}", &error)
                            });
                        v_flex()
                            .w(px(560.))
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .id("verse-critical-text")
                                    .max_h(px(400.))
                                    .when(crate::bidi::is_hebrew_paragraph(&text), |text| {
                                        text.text_right()
                                    })
                                    .text_size(px(crate::ui_scale::panel_font_size(cx, 16.)))
                                    .child(SelectableText::new("critical-verse", text))
                                    .overflow_y_scrollbar(),
                            )
                    })
                    .into_any_element(),
            );
        }
        if let Some(book) = book
            && !tags.is_empty()
        {
            let tags = tags.to_vec();
            let reference = VerseRef::single(book, chapter, verse);
            spans.push(
                Button::new(("verse-tags", row_ix))
                    .ghost()
                    .xsmall()
                    .child(
                        Icon::new(gpui_kit::assets::IconName::Tag)
                            .size(crate::ui_scale::icon_size(cx)),
                    )
                    .accessibility_label(crate::i18n::tr_static("Теги стиха"))
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.scrollable(true);
                        for tag in &tags {
                            menu = menu.item(PopupMenuItem::element({
                                let (name, color) = (tag.name.clone(), tag.color.clone());
                                move |_, cx| {
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .size(px(9.))
                                                .rounded_full()
                                                .bg(palette::word_fg(&color, cx)),
                                        )
                                        .child(name.clone())
                                }
                            }));
                        }
                        menu.separator().item(
                            crate::mobile::menu_item(crate::i18n::tr_static("Изменить теги…"))
                                .on_click(move |_, _, cx| {
                                    navigation::request_open_tag_picker_for_tab(
                                        cx, reference, tab_id,
                                    )
                                }),
                        )
                    })
                    .into_any_element(),
            );
        }

        if has_chain {
            spans.push(
                Icon::new(gpui_kit::assets::IconName::Link)
                    .size(crate::ui_scale::icon_size(cx))
                    .text_color(cx.theme().accent)
                    .into_any_element(),
            );
        }
        if has_personal_cross_ref && let (Some(module), Some(book)) = (module.clone(), book) {
            spans.push(crate::verse_preview::parallel_button(
                ("verse-parallels", row_ix),
                module,
                VerseRef::single(book, chapter, verse),
                cx,
            ));
        }
        let mut text_flow = h_flex().w_full().min_w_0().flex_wrap().items_baseline();
        if is_hebrew {
            text_flow = text_flow.flex_row_reverse().text_right();
        }
        text_flow.children(spans).into_any_element()
    }

    pub(crate) fn word_preview_menu(
        mut menu: gpui_kit::component::menu::PopupMenu,
        description: shell::services::WordDescription,
    ) -> gpui_kit::component::menu::PopupMenu {
        menu = Self::word_style_menu(
            menu,
            AnchoredRef {
                module: description.module.clone(),
                reference: VerseRef::single(
                    description.book,
                    description.chapter,
                    description.verse,
                ),
                word_index: Some(description.token.word_index_in_verse),
            },
        );
        let copied_word = description.word.clone();
        let module = description.module.clone();
        let book = description.book;
        let title = description.book_title.clone();
        let chapter = description.chapter;
        let verse = description.verse;
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Копировать слово")).on_click(
                move |_, _, cx| {
                    let text = if crate::mobile::is_mobile_layout() {
                        let short = app_services(cx)
                            .books_of(&module)
                            .into_iter()
                            .find(|b| b.book_number == book.0 && !b.short_name.is_empty())
                            .map(|b| b.short_name)
                            .unwrap_or_else(|| title.clone());
                        bible_copy_text(
                            app_services(cx),
                            &copied_word,
                            Some(&module),
                            &short,
                            chapter,
                            verse,
                            None,
                        )
                    } else {
                        copied_word.clone()
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                },
            ),
        );
        if let (Some(dict), Some(topic)) = (&description.strongs_dict, &description.strong_topic) {
            let (dict, topic) = (dict.clone(), topic.clone());
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Открыть в словаре")).on_click(
                    move |_, _, cx| {
                        navigation::request_open_topic(cx, dict.clone(), topic.clone());
                    },
                ),
            );
        }
        let query = description.word.clone();
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Искать слово"))
                .on_click(move |_, _, cx| navigation::request_search(cx, query.clone())),
        );
        let tag_query = description.word.clone();
        menu = menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("Искать по тегам…")).on_click(
                move |_, _, cx| {
                    navigation::request_open_tag_search(cx, tag_query.clone());
                },
            ),
        );
        if let Some(strong) = &description.strong {
            let query = strong.clone();
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::message("Искать {}", &strong))
                    .on_click(move |_, _, cx| navigation::request_search(cx, query.clone())),
            );
        }
        let usage = description.clone();
        menu.item(
            crate::mobile::menu_item(crate::i18n::tr_static("График употребляемости"))
                .on_click(move |_, _, cx| crate::usage::open_word_usage(usage.clone(), cx)),
        )
    }

    fn render_word_preview(
        description: &shell::services::WordDescription,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let mut card = v_flex().w(px(320.)).p_3().gap_2();

        // Заголовок как в форке: «лексема транслитерация [чтение] — G25».
        let headline = description
            .lexeme
            .clone()
            .filter(|lexeme| !lexeme.is_empty())
            .unwrap_or_else(|| description.word.clone());
        let mut headline_content = h_flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .gap_2()
            .items_baseline()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(headline),
            );
        if let Some(transliteration) = &description.transliteration {
            headline_content = headline_content.child(
                div()
                    .italic()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(transliteration.clone()),
            );
        }
        if let Some(strong) = &description.strong {
            headline_content = headline_content.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().accent)
                    .child(strong.clone()),
            );
        }
        let menu_description = description.clone();
        let close_weak = weak;
        let head = h_flex()
            .w_full()
            .gap_2()
            .items_start()
            .child(headline_content)
            .child(
                Button::new("mobile-word-preview-menu")
                    .primary()
                    .xsmall()
                    .compact()
                    .w(px(48.))
                    .h(px(48.))
                    .px_0()
                    .icon(gpui_kit::assets::IconName::Ellipsis)
                    .accessibility_label(crate::i18n::tr_static("Контекстное меню слова"))
                    .dropdown_menu(move |menu, _, _| {
                        Self::word_preview_menu(menu, menu_description.clone())
                    }),
            )
            .child(
                Button::new("close-word-preview")
                    .ghost()
                    .small()
                    .w(px(44.))
                    .h(px(48.))
                    .icon(gpui_kit::assets::IconName::X)
                    .accessibility_label(crate::i18n::tr_static("Закрыть"))
                    .on_click(move |_, _, cx| {
                        let _ = close_weak.update(cx, |reader, cx| {
                            reader.word_preview = None;
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }),
            );
        card = card.child(head);

        // Краткое определение (колонка short_definition) читается лучше
        // обрезанной разметки; без неё — выдержка полной статьи.
        let body_text = description
            .short_definition
            .clone()
            .filter(|short| !short.is_empty())
            .or_else(|| {
                description
                    .strong_entry
                    .as_ref()
                    .map(|entry| excerpt(&strip_markup(entry), 400))
            });
        match body_text {
            Some(text) => {
                card = card.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .text_color(cx.theme().foreground)
                        .child(text),
                );
            }
            None if description.strong.is_some() => {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::i18n::tr_static(
                            "Статья не найдена в Strong's-словаре.",
                        )),
                );
            }
            None => {}
        }
        if let Some(gloss) = &description.morph_gloss {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(gloss.clone()),
            );
        }

        card.into_any_element()
    }

    /// Содержимое hover-карточки маркера комментария: текст комментария
    /// именно к этому стиху. Запрос — при открытии карточки.
    fn render_header(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mobile = crate::mobile::is_mobile_layout();
        let control_height = if mobile {
            px(crate::design::TOUCH_TARGET)
        } else {
            window.rem_size() * 0.875 + px(12.)
        };
        let control = |id| {
            h_flex()
                .id(id)
                .when(mobile, |d| d.flex_1().max_w(px(144.)))
                .when(!mobile, |d| d.w(px(156.)).flex_shrink_0())
                .h(control_height)
                .px_2()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
        };
        let translation = if mobile {
            let current = self
                .module
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| crate::i18n::tr_static("Выбор модуля").to_string());
            let mut options = self.translation_options.clone();
            options.sort_by_key(|o| self.module.as_ref() != Some(&o.id));
            let selected = self.module.clone();
            let weak = cx.weak_entity();
            control("reader-module")
                // Stretch the dropdown's trigger wrapper across the control.
                // Padding belongs inside the hit target, not on its parent.
                .flex_col()
                .items_stretch()
                .justify_center()
                .px_0()
                .child(
                    Button::new("reader-mobile-module")
                        .ghost()
                        .small()
                        .h(control_height)
                        .w_full()
                        .min_w_0()
                        .px_2()
                        .child(div().w_full().truncate().child(current.clone()))
                        .accessibility_label(current)
                        .dropdown_caret(false)
                        .dropdown_menu(move |mut menu, _, cx| {
                            menu = menu.scrollable(true);
                            for option in options.iter().cloned() {
                                let module = option.id.clone();
                                let checked = selected.as_ref() == Some(&module);
                                let weak = weak.clone();
                                menu = menu.item(
                                    crate::mobile::menu_item({
                                        let lang = app_services(cx)
                                            .module(&module)
                                            .and_then(|m| m.language.clone())
                                            .unwrap_or_default();
                                        format!(
                                            "{module} · {lang} {}",
                                            option.description.as_deref().unwrap_or_default()
                                        )
                                        .trim()
                                        .to_owned()
                                    })
                                    .checked(checked)
                                    .on_click(
                                        move |_, window, cx| {
                                            let _ = weak.update(cx, |reader, cx| {
                                                reader.switch_module(module.clone(), window, cx);
                                            });
                                        },
                                    ),
                                );
                            }
                            menu.separator().item(
                                crate::mobile::menu_item(crate::mobile::text(
                                    "Добавить перевод",
                                    "Add translation",
                                ))
                                .on_click(|_, _, cx| navigation::request_open_mobile_settings(cx)),
                            )
                        }),
                )
                .into_any_element()
        } else {
            control("reader-module")
                .child(
                    Select::new(&self.module_select)
                        .small()
                        .h(control_height)
                        .appearance(false)
                        .w_full(),
                )
                .into_any_element()
        };
        let place = control("open-navigator")
            .gap_1()
            .cursor_pointer()
            .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .child(self.location_label()),
            )
            .children(Some(
                Icon::new(gpui_kit::component::IconName::ChevronDown).xsmall(),
            ))
            .on_click(cx.listener(|this, _, window, cx| this.open_navigator(window, cx)));
        let back = Button::new("reader-history-back")
            .h(control_height)
            .when(mobile, |item| {
                item.small()
                    .w(px(crate::design::TOUCH_TARGET))
                    .h(control_height)
            })
            .when(!crate::mobile::is_mobile_layout(), |item| {
                item.xsmall().tooltip(crate::i18n::tr_static("Назад"))
            })
            .disabled(!navigation::history_can_back(cx))
            .on_click(|_, _, cx| navigation::history_go_back(cx));
        let back = back.icon(gpui_kit::component::IconName::ChevronLeft);
        let forward = Button::new("reader-history-forward")
            .h(control_height)
            .when(mobile, |item| {
                item.small()
                    .w(px(crate::design::TOUCH_TARGET))
                    .h(control_height)
            })
            .when(!crate::mobile::is_mobile_layout(), |item| {
                item.xsmall().tooltip(crate::i18n::tr_static("Вперёд"))
            })
            .disabled(!navigation::history_can_forward(cx))
            .on_click(|_, _, cx| navigation::history_go_forward(cx));
        let forward = forward.icon(gpui_kit::component::IconName::ChevronRight);
        let verse_actions = (mobile && !self.mobile_selected_verses.is_empty())
            .then(|| self.mobile_selected_range())
            .flatten()
            .map(|selected_range| {
                let count = self.mobile_selected_verses.len();
                let target_tab = self.tab_id;
                let module = self.module.clone();
                let book = Some(selected_range.book);
                let (book_title, book_short) = self
                    .rows
                    .iter()
                    .find_map(|row| match row {
                        Row::Verse {
                            book,
                            book_title,
                            book_short,
                            ..
                        } if *book == selected_range.book => {
                            Some((book_title.clone(), book_short.clone()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| (self.book_title.clone(), self.book_short.clone()));
                let selected_verses: Vec<(u16, u16)> = self
                    .mobile_selected_verses
                    .iter()
                    .map(|(_, chapter, verse)| (*chapter, *verse))
                    .collect();
                let weak = cx.weak_entity();
                Button::new("mobile-selected-verse-menu")
                    .ghost()
                    .xsmall()
                    .icon(gpui_kit::assets::IconName::Ellipsis)
                    .h(control_height)
                    .label(format!(
                        "{}:{}–{}:{} · {}",
                        selected_verses[0].0,
                        selected_verses[0].1,
                        selected_verses[count - 1].0,
                        selected_verses[count - 1].1,
                        count
                    ))
                    .accessibility_label(crate::i18n::tr_static("Меню выбранных стихов"))
                    .dropdown_menu(move |menu, _, _| {
                        let menu = Self::verse_context_menu(
                            menu,
                            target_tab,
                            &module,
                            book,
                            selected_range.chapter,
                            selected_range.verse,
                            &book_title,
                            &book_short,
                            None,
                            Some(selected_range),
                            Some(selected_verses.clone()),
                        );
                        menu.separator().item(
                            crate::mobile::menu_item(crate::i18n::tr_static("Снять выделение"))
                                .on_click({
                                    let weak = weak.clone();
                                    move |_, _, cx| {
                                        let _ = weak.update(cx, |reader, cx| {
                                            reader.clear_mobile_verse_selection(cx);
                                        });
                                    }
                                }),
                        )
                    })
            });
        h_flex()
            .w_full()
            .px(if mobile { px(4.) } else { px(12.) })
            .py(px(3.))
            .gap(if mobile { px(4.) } else { px(8.) })
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(!mobile || self.mobile_selected_verses.is_empty(), |row| {
                row.child(translation).child(place)
            })
            .when(mobile && !self.mobile_selected_verses.is_empty(), |row| {
                row.child(
                    Button::new("clear-reading-selection")
                        .ghost()
                        .w(px(48.))
                        .h(px(48.))
                        .icon(gpui_kit::assets::IconName::X)
                        .accessibility_label(crate::i18n::tr(cx, "Снять выделение"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.clear_mobile_verse_selection(cx)),
                        ),
                )
            })
            .when(
                (!mobile || self.mobile_selected_verses.is_empty())
                    && self.module.is_some()
                    && self.book.is_some(),
                |header| header.child(self.interlinear_button(cx)),
            )
            .children(verse_actions)
            .when(
                !mobile || self.mobile_selected_verses.is_empty(),
                |header| {
                    header
                        .when(!mobile || navigation::history_can_back(cx), |h| {
                            h.child(back)
                        })
                        .when(!mobile || navigation::history_can_forward(cx), |h| {
                            h.child(forward)
                        })
                },
            )
    }

    fn render_navigator(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let stage = self.navigator.as_ref().map(|nav| nav.stage);
        let grid_width = (window.viewport_size().width - px(48.)).min(px(632.));
        let content = match stage {
            Some(NavStage::Book) => self.render_book_stage(grid_width, cx),
            Some(NavStage::Chapter) => self.render_chapter_stage(grid_width, cx),
            Some(NavStage::Verse) => self.render_verse_stage(grid_width, cx),
            None => div().into_any_element(),
        };

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.4))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_navigator(cx);
                }),
            )
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(680.))
                    .mx_3()
                    .max_h(px(560.))
                    .when(crate::mobile::is_mobile_layout(), |dialog| {
                        let rows = self.navigator.as_ref().map_or(0, |nav| match nav.stage {
                            NavStage::Book => nav.books.len() + 6,
                            NavStage::Chapter => nav.chapter_count as usize,
                            NavStage::Verse => nav.verse_count as usize,
                        });
                        let (columns, cell) = Self::mobile_grid_metrics(grid_width);
                        let chrome = if stage == Some(NavStage::Book) {
                            310.
                        } else {
                            96.
                        };
                        let desired = px(chrome) + (cell + px(4.)) * rows.div_ceil(columns) as f32;
                        dialog.h(desired.min(window.viewport_size().height * 0.82))
                    })
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
            .into_any_element()
    }

    /// Модальный пикер тегов стиха (этап 21): чипы-тоглы, фильтр с
    /// созданием, палитра цвета нового тега. Мутации — через shell,
    /// обновление видно сразу (TagsChanged → маркеры перечитываются).
    fn picker_header(
        id: &'static str,
        title: String,
        close: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(title),
            )
            .child(
                div()
                    .id(id)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .child(Icon::new(gpui_kit::assets::IconName::X).xsmall())
                    .on_click(cx.listener(move |this, _, _, cx| close(this, cx))),
            )
    }
    fn render_tag_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = &self.tag_picker else {
            return div().into_any_element();
        };
        let reference = picker.references[0];
        let end_verse = picker.references.last().map(|reference| reference.verse);
        let book = self.short_book(reference, cx);
        let filter = picker.filter_input.read(cx).value().trim().to_string();
        let exact_match = picker
            .tags
            .iter()
            .any(|tag| tag.name.eq_ignore_ascii_case(&filter));
        let can_create = !filter.is_empty() && !exact_match;
        let visible = shell::search::ranked(&picker.tags, &filter, |t| &t.name);

        let swatches = div()
            .w(px(104.))
            .child(ColorSelect::new(&picker.new_color).xsmall().w_full());

        // Чипы тегов: клик — тогл на стихе.
        let mut chips = h_flex().w_full().flex_wrap().gap_1();
        for tag in visible.into_iter().cloned() {
            let active = picker.selected.contains(&tag.id);
            let tag_id = tag.id;
            let active_bg = cx.theme().primary;
            let active_fg = cx.theme().primary_foreground;
            let foreground = if active {
                active_fg
            } else {
                cx.theme().foreground
            };
            chips = chips.child(
                h_flex()
                    .id(ElementId::Name(format!("tag-chip-{tag_id}").into()))
                    .px_2()
                    .py(px(2.))
                    .gap_1()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { active_bg } else { cx.theme().border })
                    .when(active, |this| {
                        this.bg(active_bg).font_weight(FontWeight::SEMIBOLD)
                    })
                    .cursor_pointer()
                    .hover(|style| {
                        style.bg(if active {
                            active_bg
                        } else {
                            cx.theme().accent.opacity(0.15)
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tag_picker_toggle(tag_id, cx);
                    }))
                    .children(active.then(|| {
                        Icon::new(gpui_kit::assets::IconName::Check)
                            .xsmall()
                            .text_color(active_fg)
                    }))
                    .child(
                        div()
                            .w(px(10.))
                            .h(px(10.))
                            .rounded_full()
                            .bg(palette::word_fg(&tag.color, cx)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(foreground)
                            .child(tag.name.clone()),
                    ),
            );
        }

        let header = Self::picker_header(
            "tag-picker-close",
            format!(
                "{} — {book} {}:{}{}",
                crate::i18n::tr_static("Теги"),
                reference.chapter,
                reference.verse,
                end_verse
                    .filter(|end| *end != reference.verse)
                    .map(|end| format!("–{end}"))
                    .unwrap_or_default(),
            ),
            Self::close_tag_picker,
            cx,
        );

        let mut body = v_flex()
            .w(px(440.))
            .max_h(px(480.))
            .when(crate::mobile::is_mobile_layout(), |body| {
                body.w_full()
                    .max_w(px(440.))
                    .max_h((window.viewport_size().height - px(180.)).clamp(px(160.), px(480.)))
            })
            .map(|body| picker_body(body, header, cx))
            .child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .child(Input::new(&picker.filter_input))
                    .child(swatches),
            );

        body = picker_error(body, picker.error.as_deref(), cx);
        if can_create {
            let label = crate::i18n::message("Создать тег «{}»", &filter);
            body = body.child(
                div().px_3().child(
                    Button::new("tag-picker-create")
                        .small()
                        .label(label)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.tag_picker_create(window, cx);
                        })),
                ),
            );
        }
        body = body.child(
            div()
                .id("tag-picker-chips")
                .w_full()
                .flex_1()
                .min_h_0()
                .p_3()
                .child(chips)
                .overflow_y_scrollbar(),
        );

        picker_overlay()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_tag_picker(cx);
                }),
            )
            .child(body)
            .into_any_element()
    }

    /// Добавление из читалки с явным выбором роли стиха и места в графе.
    fn render_chain_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = &self.chain_picker else {
            return div().into_any_element();
        };
        let reference = picker.reference;
        let book = self.short_book(reference, cx);
        let filter = picker.filter_input.read(cx).value().trim().to_string();
        let exact_match = picker
            .chains
            .iter()
            .any(|chain| chain.title.eq_ignore_ascii_case(&filter));
        let can_create = !filter.is_empty() && !exact_match && picker.chosen.is_none();
        let visible = shell::search::ranked(&picker.chains, &filter, |c| &c.title);

        // Список цепочек: клик — сохранить узел в конец этой цепочки.
        let mut rows = v_flex().w_full().gap_1();
        for chain in visible.into_iter().cloned() {
            let chain_id = chain.id.clone();
            rows = rows.child(
                h_flex()
                    .id(ElementId::Name(format!("chain-pick-{chain_id}").into()))
                    .w_full()
                    .px_2()
                    .py_1()
                    .items_center()
                    .justify_between()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.chain_picker_choose(chain_id.clone(), cx);
                    }))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().foreground)
                            .child(chain.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::i18n::message("узлов: {}", chain.node_count)),
                    ),
            );
        }

        if let Some(chain) = &picker.chosen {
            let chain_id = chain.id.clone();
            rows = v_flex()
                .w_full()
                .gap_2()
                .child(
                    Button::new("chain-pick-back")
                        .ghost()
                        .small()
                        .label(crate::i18n::tr_static("Выбрать другую цепочку"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(picker) = &mut this.chain_picker {
                                picker.chosen = None;
                                picker.insertion = None;
                            }
                            cx.notify();
                        })),
                )
                .child(div().text_sm().child(crate::i18n::message(
                    "{} — выберите место вставки",
                    &chain.title,
                )))
                .child(
                    Button::new("chain-append")
                        .small()
                        .label(crate::i18n::tr_static("Отдельный узел"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(picker) = &mut this.chain_picker {
                                picker.insertion = None;
                            }
                            this.chain_picker_save(chain_id.clone(), cx);
                        })),
                );
            use crate::chains::Placement;
            for (index, node) in chain.nodes.iter().enumerate() {
                let id = &node.node.id;
                let group = &chain.reasoning.group[id];
                let labels = node
                    .labels
                    .iter()
                    .map(|r| r.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut actions = h_flex().flex_wrap().gap_1();
                for (kind, label, placement) in [
                    (
                        "parallel",
                        crate::i18n::tr_static("= Параллель"),
                        Placement::Parallel { anchor: id.clone() },
                    ),
                    (
                        "part",
                        if chain.reasoning.graph.parents.contains_key(group) {
                            crate::i18n::tr_static("+ Часть вывода")
                        } else {
                            crate::i18n::tr_static("↑ Основание")
                        },
                        Placement::Before { target: id.clone() },
                    ),
                    (
                        "next",
                        crate::i18n::tr_static("↓ Следствие"),
                        Placement::Conclusion { parent: id.clone() },
                    ),
                ] {
                    let chain_id = chain.id.clone();
                    actions =
                        actions.child(Button::new((kind, index)).small().label(label).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(picker) = &mut this.chain_picker {
                                    picker.insertion = Some(placement.clone());
                                }
                                this.chain_picker_save(chain_id.clone(), cx);
                            }),
                        ));
                }
                for edge in chain.edges.iter().filter(|e| e.source_node_id == *id) {
                    let target = &edge.target_node_id;
                    let Some(to) = chain.nodes.iter().find(|v| v.node.id == *target) else {
                        continue;
                    };
                    let name = to
                        .labels
                        .first()
                        .map(|r| r.label.as_str())
                        .unwrap_or(to.node.assertion.as_str());
                    let placement = Placement::Between {
                        source: id.clone(),
                        target: target.clone(),
                    };
                    let chain_id = chain.id.clone();
                    actions = actions.child(
                        Button::new(SharedString::from(format!("between-{id}-{target}")))
                            .small()
                            .label(crate::i18n::message(
                                "Вставить перед {}",
                                name.chars().take(24).collect::<String>(),
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(picker) = &mut this.chain_picker {
                                    picker.insertion = Some(placement.clone());
                                }
                                this.chain_picker_save(chain_id.clone(), cx);
                            })),
                    );
                }
                rows = rows.child(
                    v_flex()
                        .id(("chain-position", index))
                        .p_2()
                        .gap_1()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded_md()
                        .child(div().text_sm().child(format!(
                            "{}. {} {}",
                            index + 1,
                            labels,
                            node.node.assertion
                        )))
                        .child(actions),
                );
            }
        }

        let header = Self::picker_header(
            "chain-picker-close",
            format!(
                "{} — {book} {}:{}",
                crate::i18n::tr_static("В цепочку"),
                reference.chapter,
                reference.verse
            ),
            Self::close_chain_picker,
            cx,
        );

        let mut body = v_flex()
            .w(px(460.))
            .when(crate::mobile::is_mobile_layout(), |body| {
                body.w_full().max_w(px(460.))
            })
            .max_h((window.viewport_size().height - px(180.)).clamp(px(160.), px(560.)))
            .map(|body| picker_body(body, header, cx))
            .child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .when(picker.chosen.is_none(), |el| {
                        el.child(Input::new(&picker.filter_input))
                    })
                    .child(Input::new(&picker.refs_input))
                    .child(crate::chains::add_reference_button(
                        "chain-picker-add-verse",
                        &picker.refs_input,
                    ))
                    .child(Textarea::new(&picker.assertion_input).h(px(70.))),
            );

        body = picker_error(body, picker.error.as_deref(), cx);
        if can_create {
            let label = crate::i18n::message("Создать цепочку «{}» и добавить", &filter);
            body = body.child(
                div().px_3().child(
                    Button::new("chain-picker-create")
                        .small()
                        .label(label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.chain_picker_create_and_save(cx);
                        })),
                ),
            );
        }
        body = body.child(
            div()
                .id("chain-picker-list")
                .w_full()
                .flex_1()
                .min_h_0()
                .p_3()
                .child(rows)
                .overflow_y_scrollbar(),
        );

        picker_overlay()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_chain_picker(cx);
                }),
            )
            .child(body)
            .into_any_element()
    }

    fn render_question_composer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(composer) = &self.question_composer else {
            return div().into_any_element();
        };
        let place = shell::passages::label(
            app_services(cx),
            &composer.module,
            &composer.reference,
            crate::i18n::tr_static("Неизвестная книга"),
        );
        let mut card = v_flex()
            .w_full()
            .max_w(px(520.))
            .max_h((window.viewport_size().height - px(180.)).max(px(160.)))
            .overflow_y_scrollbar()
            .mx_3()
            .gap_3()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::i18n::tr_static("Добавить вопрос")),
                    )
                    .child(
                        Button::new("close-question-composer")
                            .ghost()
                            .small()
                            .icon(gpui_kit::assets::IconName::X)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.close_question_composer(cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(cx.theme().secondary)
                    .text_sm()
                    .child(place),
            )
            .child(Textarea::new(&composer.input).h(px(96.)));
        let existing =
            shell::questions::search(app_services(cx), composer.input.read(cx).value().as_ref())
                .unwrap_or_default();
        let source_module = composer.module.clone();
        let source_reference = composer.reference;
        card = card
            .child(div().text_sm().child(crate::i18n::tr_static(
                "Или добавить стих к существующему вопросу:",
            )))
            .child(
                v_flex()
                    .id("question-existing-list")
                    .max_h(px(150.))
                    .gap_1()
                    .children(existing.into_iter().map(|question| {
                        let module = source_module.clone();
                        Button::new(SharedString::from(format!(
                            "attach-question-{}",
                            question.id
                        )))
                        .ghost()
                        .small()
                        .label(question.question)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            match shell::questions::attach_verses(
                                app_services(cx),
                                &question.id,
                                module.clone(),
                                source_reference,
                            ) {
                                Ok(()) => {
                                    this.close_question_composer(cx);
                                    navigation::verse_action_done(cx);
                                    navigation::notify_questions_changed(cx);
                                }
                                Err(error) => {
                                    if let Some(form) = &mut this.question_composer {
                                        form.error = Some(error.to_string());
                                    }
                                    cx.notify();
                                }
                            }
                        }))
                    }))
                    .overflow_y_scrollbar(),
            );
        if let Some(error) = &composer.error {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(crate::i18n::error_message(error)),
            );
        }
        card = card.child(
            h_flex()
                .w_full()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("cancel-question-composer")
                        .small()
                        .label(crate::i18n::tr_static("Отмена"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_question_composer(cx))),
                )
                .child(
                    Button::new("save-question-composer")
                        .primary()
                        .small()
                        .label("OK")
                        .on_click(cx.listener(|this, _, _, cx| this.save_question_composer(cx))),
                ),
        );
        picker_overlay()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_question_composer(cx)),
            )
            .child(card)
            .into_any_element()
    }

    fn render_nav_header(&self, title: String, show_back: bool, cx: &mut Context<Self>) -> Div {
        h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(show_back, |this| {
                this.child(
                    div()
                        .id("nav-back")
                        .when(crate::mobile::is_mobile_layout(), |b| {
                            b.flex().items_center().justify_center().size(px(48.))
                        })
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                        .child(Icon::new(gpui_kit::assets::IconName::ArrowLeft).xsmall())
                        .when(!crate::mobile::is_mobile_layout(), |b| {
                            b.child(crate::i18n::tr_static("← Назад").trim_start_matches("← "))
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.navigator_back(cx))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(title),
            )
            .child(
                div()
                    .id("nav-close")
                    .when(crate::mobile::is_mobile_layout(), |b| {
                        b.flex().items_center().justify_center().size(px(48.))
                    })
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .child(Icon::new(gpui_kit::assets::IconName::X).xsmall())
                    .on_click(cx.listener(|this, _, _, cx| this.close_navigator(cx))),
            )
    }

    fn render_book_stage(&self, grid_width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Some(navigator) = &self.navigator else {
            return div().into_any_element();
        };
        let books = navigator.books.clone();
        let old_testament: Vec<BookEntry> = books
            .iter()
            .filter(|book| book.book_number < OLD_TESTAMENT_BOUNDARY)
            .cloned()
            .collect();
        let new_testament: Vec<BookEntry> = books
            .iter()
            .filter(|book| book.book_number >= OLD_TESTAMENT_BOUNDARY)
            .cloned()
            .collect();

        let mut sections = v_flex().w_full().gap_2().p_3();
        for (label, books) in [
            ("Ветхий Завет", old_testament),
            ("Новый Завет", new_testament),
        ] {
            if books.is_empty() {
                continue;
            }
            sections = sections
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::i18n::tr(cx, label)),
                )
                .child(self.render_book_grid(books, grid_width, cx));
        }

        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_nav_header(
                crate::i18n::tr_static("Выбор книги").to_string(),
                false,
                cx,
            ))
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .when(crate::mobile::is_mobile_layout(), |field| {
                        field
                            .text_sm()
                            .child(crate::mobile::text("По адресу", "By reference"))
                    })
                    .child(Input::new(&navigator.reference_input)),
            )
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .when(crate::mobile::is_mobile_layout(), |field| {
                        field
                            .text_sm()
                            .child(crate::mobile::text("По тексту", "By text"))
                    })
                    .child(Input::new(&navigator.text_search_input))
                    .children(crate::search::history_rows(
                        &navigator.text_search_input,
                        cx,
                        |this, _, cx| this.navigator_search_text(cx),
                    )),
            )
            .child(
                div()
                    .id("nav-book-grid")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(sections)
                    .overflow_y_scrollbar(),
            )
            .into_any_element()
    }

    fn render_book_grid(
        &self,
        books: Vec<BookEntry>,
        grid_width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if crate::mobile::is_mobile_layout() {
            let (columns, cell_size) = Self::mobile_grid_metrics(grid_width);
            return crate::verse_picker::grid(
                columns,
                books.into_iter().map(|book| {
                    let tint = crate::verse_picker::book_tint(BookNumber(book.book_number), cx);
                    crate::verse_picker::grid_cell(
                        book.book_number as usize,
                        crate::i18n::short_book(book.book_number, cx)
                            .unwrap_or(&book.short_name)
                            .to_owned(),
                        tint,
                        cell_size,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigator_pick_book(book.clone(), cx);
                    }))
                    .into_any_element()
                }),
            );
        }
        crate::verse_picker::responsive_grid(books.into_iter().map(|book| {
            crate::verse_picker::responsive_book_cell(&book, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigator_pick_book(book.clone(), cx);
                }))
                .into_any_element()
        }))
    }

    fn render_chapter_stage(&self, grid_width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Some(navigator) = &self.navigator else {
            return div().into_any_element();
        };
        let title = match &navigator.picked_book {
            Some(book) => crate::i18n::message(
                "{} · выбор главы",
                bible_domain::book_aliases::display_names(
                    book.book_number,
                    crate::i18n::is_english(cx),
                )
                .map(|n| n.0)
                .unwrap_or(&book.long_name),
            ),
            None => crate::i18n::tr_static("Выбор главы").to_string(),
        };
        let grid = self.render_number_grid(
            1..=navigator.chapter_count,
            navigator.picked_book.as_ref(),
            grid_width,
            cx,
            |this, n, _, cx| {
                this.navigator_pick_chapter(n, cx);
            },
        );
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_nav_header(title, true, cx))
            .child(
                div()
                    .id("nav-chapter-grid")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .child(grid)
                    .overflow_y_scrollbar(),
            )
            .into_any_element()
    }

    fn render_verse_stage(&self, grid_width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Some(navigator) = &self.navigator else {
            return div().into_any_element();
        };
        let title = match (&navigator.picked_book, navigator.picked_chapter) {
            (Some(book), Some(chapter)) => {
                format!(
                    "{} {chapter} · {}",
                    bible_domain::book_aliases::display_names(
                        book.book_number,
                        crate::i18n::is_english(cx)
                    )
                    .map(|n| n.0)
                    .unwrap_or(&book.long_name),
                    crate::i18n::tr_static("Выбор стиха")
                )
            }
            _ => crate::i18n::tr_static("Выбор стиха").to_string(),
        };
        let grid = self.render_number_grid(
            1..=navigator.verse_count,
            navigator.picked_book.as_ref(),
            grid_width,
            cx,
            |this, n, window, cx| {
                this.navigator_pick_verse(n, window, cx);
            },
        );
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_nav_header(title, true, cx))
            .child(
                div()
                    .id("nav-verse-grid")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .child(grid)
                    .overflow_y_scrollbar(),
            )
            .into_any_element()
    }

    /// Числовая сетка 8 колонок для глав и стихов (как в форке).
    fn render_number_grid(
        &self,
        range: std::ops::RangeInclusive<u16>,
        book: Option<&BookEntry>,
        grid_width: Pixels,
        cx: &mut Context<Self>,
        on_select: impl Fn(&mut Self, u16, &mut Window, &mut Context<Self>) + 'static + Clone,
    ) -> AnyElement {
        let tint =
            crate::verse_picker::book_tint(BookNumber(book.map_or(0, |book| book.book_number)), cx);
        let (columns, cell_size) = if crate::mobile::is_mobile_layout() {
            Self::mobile_grid_metrics(grid_width)
        } else {
            (8, px(44.))
        };
        crate::verse_picker::grid(
            columns,
            range.map(|n| {
                let on_select = on_select.clone();
                crate::verse_picker::grid_cell(n as usize, n.to_string(), tint, cell_size)
                    .when(
                        crate::mobile::is_mobile_layout()
                            && self.navigator.as_ref().is_some_and(|nav| {
                                book.is_some_and(|b| self.book == Some(BookNumber(b.book_number)))
                                    && match nav.stage {
                                        NavStage::Chapter => self.position.0 == n,
                                        NavStage::Verse => {
                                            nav.picked_chapter == Some(self.position.0)
                                                && self.position.1 == n
                                        }
                                        _ => false,
                                    }
                            }),
                        |cell| cell.border_2().border_color(cx.theme().foreground),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| on_select(this, n, window, cx)),
                    )
                    .into_any_element()
            }),
        )
    }

    fn mobile_grid_metrics(width: Pixels) -> (usize, Pixels) {
        let width = (width / px(1.)).max(1.);
        let gap = 4.;
        let columns = (((width + gap) / (52. + gap)).floor() as usize).clamp(4, 8);
        let cell = ((width - gap * (columns.saturating_sub(1) as f32)) / columns as f32)
            .floor()
            .max(40.);
        (columns, px(cell))
    }
}

/// Первые `limit` символов текста (по границе char) с многоточием —
/// краткая выдержка статьи для hover-карточки.
fn excerpt(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let cut = trimmed
        .char_indices()
        .nth(limit)
        .map(|(ix, _)| ix)
        .unwrap_or(trimmed.len());
    format!("{}…", trimmed[..cut].trim_end())
}

impl EventEmitter<PanelEvent> for ReaderPanel {}

impl Focusable for ReaderPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for ReaderPanel {
    fn panel_name(&self) -> &'static str {
        Self::NAME
    }

    /// Док сообщает, что вкладка стала отображаемой (или перестала).
    /// Активная вкладка — владелица «текущего места» приложения: её стек
    /// истории обслуживают кнопки ←/→, её место видят бегунок в заголовке
    /// и контекстные панели, на неё роутятся ссылки (§5.4, §5.5, §6.6).
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        if !active {
            if let Some(cache) = &self.chapters_cache {
                cache.pause();
            }
            self.release_usage_zoom(window, cx);
        }
        self.active = active;
        self.reset_blink();
        self.word_preview = None;
        if active {
            self.acquire_usage_zoom(window, cx);
            navigation::history_set_active(cx, self.tab_id);
            let weak = cx.entity().downgrade();
            navigation::notify_reader_activated(cx, weak);
            // Публикуем своё место: бегунок и панели переключаются на
            // свежеоткрытую вкладку, даже если она ещё не скроллилась.
            self.publish_location(cx);
        }
    }

    /// Вкладка закрыта навсегда: её стек истории умирает вместе с ней.
    fn on_removed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.release_usage_zoom(window, cx);
        navigation::history_drop_tab(cx, self.tab_id);
    }

    fn on_added_to(
        &mut self,
        group: WeakEntity<TabGroup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tab_group = Some(group);
        self.acquire_usage_zoom(window, cx);
    }

    /// Персистентное состояние вкладки (§7.2): место (верхний видимый
    /// стих) + её стек истории. Восстановление — ReaderPanel::new_restored
    /// через PanelRegistry, обычным путём открытия.
    fn dump(&self, cx: &App) -> PanelState {
        let payload = ReaderTabPayload {
            v: 1,
            module: self
                .module
                .as_ref()
                .map(|module| module.0.clone())
                .unwrap_or_default(),
            book: self.book.map(|book| book.0).unwrap_or(0),
            chapter: self.position.0,
            verse: self.position.1,
            history: navigation::history_dump_stack(cx, self.tab_id),
            plan_date: self.plan_date.map(|date| date.to_string()),
        };
        let mut state = PanelState::new(Self::NAME);
        state.info = PanelInfo::panel(serde_json::to_value(payload).unwrap_or_default());
        state
    }
}

impl Panel for ReaderPanel {
    fn dropdown_menu(
        &mut self,
        menu: gpui_kit::component::menu::PopupMenu,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::menu::PopupMenu {
        let settings = app_services(cx).settings();
        let cursor = settings.show_reading_cursor;
        let sync = settings.sync_tab_selection;
        menu.item(
            crate::mobile::menu_item(crate::i18n::tr(cx, "Курсор"))
                .checked(cursor)
                .on_click(move |_, _, cx| {
                    if crate::settings::SettingsPanel::persist_settings(cx, |s| {
                        s.show_reading_cursor = !cursor
                    }) {
                        navigation::notify_settings_changed(cx);
                    }
                }),
        )
        .item(
            crate::mobile::menu_item(crate::i18n::tr(
                cx,
                "Синхронизировать выделение во вкладках",
            ))
            .checked(sync)
            .on_click(move |_, _, cx| {
                if crate::settings::SettingsPanel::persist_settings(cx, |s| {
                    s.sync_tab_selection = !sync
                }) {
                    navigation::notify_settings_changed(cx);
                }
            }),
        )
    }

    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(date) = self.plan_date {
            format!(
                "{} {}",
                crate::i18n::tr_static("План"),
                date.format("%d.%m")
            )
        } else {
            self.location_label()
        }
    }
}

impl Render for ReaderPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        cx.global::<ReaderLineBounds>()
            .0
            .borrow_mut()
            .entry(self.tab_id)
            .or_default()
            .clear();
        if let Some(usage) = self.usage.clone() {
            // Do not keep the reader header or Bible body behind the graph.
            // The owning tab group is zoomed while active, so this opaque
            // hit-test surface fills the complete DockArea, including the
            // context dock, and leaves no interactive lower layer.
            return v_flex()
                .id("reader-usage-surface")
                .size_full()
                .min_h_0()
                .occlude()
                .bg(cx.theme().background)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(usage)
                .into_any_element();
        }
        let body: AnyElement = if let Some(error) = &self.error {
            div()
                .size_full()
                .p_4()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(crate::i18n::error_message(error))
                .into_any_element()
        } else if self.rows.is_empty() && crate::mobile::is_mobile_layout() {
            let mut start = v_flex()
                .size_full()
                .px_4()
                .pt(relative(0.23))
                .gap_3()
                .items_center();
            if self.translation_options.is_empty() {
                start = start.child(crate::mobile::module_action(
                    "get-bible",
                    crate::mobile::text("Добавить перевод", "Add translation"),
                ));
            } else {
                start = start
                    .child(
                        Button::new("choose-first-book")
                            .primary()
                            .h(px(48.))
                            .w_full()
                            .label(crate::mobile::text("Выбрать книгу", "Choose book"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_navigator(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("jump-first")
                            .ghost()
                            .h(px(48.))
                            .label(crate::mobile::text(
                                "Перейти по адресу · Ин 3:16",
                                "Go to reference · John 3:16",
                            ))
                            .on_click(|_, window, cx| crate::jump::open_verse_jump(window, cx)),
                    );
            }
            start.into_any_element()
        } else if self.rows.is_empty() {
            div()
                .size_full()
                .p_4()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(crate::i18n::tr_static(
                    "Нажмите на заголовок выше, чтобы выбрать книгу.",
                ))
                .into_any_element()
        } else {
            let rows = self.rows.clone();
            let module = self.module.clone();
            let module_is_hebrew = module
                .as_ref()
                .and_then(|module| app_services(cx).module(module))
                .is_some_and(|meta| module_language_is_hebrew(meta.language.as_deref()));
            let book = self.book;
            let book_title = self.book_title.clone();
            let book_short = self.book_short.clone();
            let reader = (crate::mobile::is_mobile_layout() || !self.word_panel_visible)
                .then(|| cx.weak_entity());
            let tab_id = self.tab_id;
            let annotations = self.annotations.clone();
            let chain_marks = self.chain_marks.clone();
            let tag_marks = self.tag_marks.clone();
            let cross_ref_marks = self.cross_ref_marks.clone();
            let question_marks = self.question_marks.clone();
            let plan_annotations = self.plan_annotations.clone();
            let plan_chain_marks = self.plan_chain_marks.clone();
            let plan_tag_marks = self.plan_tag_marks.clone();
            let plan_cross_ref_marks = self.plan_cross_ref_marks.clone();
            let plan_question_marks = self.plan_question_marks.clone();
            let plan_date = self.plan_date;
            let plan_completed = self.plan_completed;
            let completion_reader = cx.weak_entity();
            self.update_blink(cx);
            let history_highlight = self.history_highlight.clone();
            let reading_cursor = self.reading_cursor.clone().filter(|_| !self.cursor_hidden);
            let word_preview_enabled = !self.word_panel_visible;
            let mobile_selected_verses = self.mobile_selected_verses.clone();
            let (
                reading_font,
                reading_size,
                reading_line_spacing,
                line_height,
                reading_column_width,
                show_reading_cursor,
            ) = {
                let settings = app_services(cx).settings();
                let interface_scale = if settings.interface_scale.is_finite() {
                    settings.interface_scale.clamp(0.8, 1.6)
                } else {
                    1.0
                };
                let reading_line_spacing = if settings.reading_line_spacing.is_finite() {
                    settings.reading_line_spacing.clamp(0.6, 1.8)
                } else {
                    1.0
                };
                let reading_column_width = if settings.reading_column_width.is_finite() {
                    settings.reading_column_width.clamp(0.0, 1600.0)
                } else {
                    0.0
                };
                let hebrew_font_scale = if settings.hebrew_font_scale.is_finite() {
                    settings.hebrew_font_scale.clamp(1.0, 2.0)
                } else {
                    1.15
                };
                let reading_size = if settings.reading_font_size > 0.0 {
                    settings.reading_font_size
                        * interface_scale
                        * if module_is_hebrew {
                            hebrew_font_scale
                        } else {
                            1.0
                        }
                } else if module_is_hebrew {
                    // text_sm is 14 px at the base rem; spell it out here so
                    // the Hebrew coefficient also works with the default size.
                    14.0 * interface_scale * hebrew_font_scale
                } else {
                    0.0
                };
                (
                    settings.reading_font_family.clone(),
                    reading_size,
                    reading_line_spacing,
                    crate::ui_scale::line_height(settings.reading_line_scale),
                    reading_column_width,
                    settings.show_reading_cursor,
                )
            };
            let mut reading_text_style = window.text_style();
            reading_text_style.line_height = line_height;
            if reading_size > 0.0 {
                reading_text_style.font_size = px(reading_size).into();
            } else {
                reading_text_style.font_size =
                    px(14.0 * app_services(cx).settings().interface_scale).into();
            }
            if !reading_font.is_empty() {
                reading_text_style.font_family = reading_font.clone().into();
            }
            let mut number_style = reading_text_style.clone();
            {
                let settings = app_services(cx).settings();
                let size = if settings.verse_number_font_size > 0.0 {
                    settings.verse_number_font_size
                } else {
                    12.0
                };
                number_style.font_size = px(size * settings.interface_scale).into();
            }
            let font_id = window
                .text_system()
                .resolve_font(&reading_text_style.font());
            let main_height = reading_text_style.line_height_in_pixels(window.rem_size());
            let number_height = number_style.line_height_in_pixels(window.rem_size());
            let main_baseline = window.text_system().baseline_offset(
                font_id,
                reading_text_style.font_size.to_pixels(window.rem_size()),
                main_height,
            );
            let number_baseline = window.text_system().baseline_offset(
                font_id,
                number_style.font_size.to_pixels(window.rem_size()),
                number_height,
            );
            let verse_number_offset =
                (main_height - main_baseline) - (number_height - number_baseline);
            let number_size = number_style.font_size.to_pixels(window.rem_size());
            let number_layout = (crate::mobile::is_mobile_layout()
                && number_size <= reading_text_style.font_size.to_pixels(window.rem_size()))
            .then_some((number_size, main_baseline - number_baseline));
            #[cfg(target_os = "android")]
            self.list_state
                .set_overdraw(if self.interlinear.layout.is_none() {
                    window.viewport_size().height * 2.
                } else {
                    px(128.)
                });
            self.list_state.set_last_line_at_top(Some(
                reading_text_style.line_height_in_pixels(window.rem_size()),
            ));
            let frame = self
                .chapters_cache
                .as_ref()
                .expect("installed reader rows")
                .frame(cx);
            let interlinear = self.interlinear.clone();
            let panel = cx.weak_entity();
            let verses = list(self.list_state.clone(), move |ix, _, cx| {
                if matches!(&rows[ix], Row::PlanCompletion) {
                    return plan_date.map_or_else(
                        || div().into_any_element(),
                        |date| {
                            Self::render_plan_completion(
                                plan_completed,
                                date,
                                completion_reader.clone(),
                                cx,
                            )
                        },
                    );
                }
                let row_book = match &rows[ix] {
                    Row::ChapterHeading { book, .. } | Row::Verse { book, .. } => Some(*book),
                    Row::PlanCompletion => None,
                };
                let row_annotations = row_book
                    .and_then(|book| plan_annotations.get(&book))
                    .unwrap_or(annotations.as_ref());
                let row_chain_marks = row_book
                    .and_then(|book| plan_chain_marks.get(&book))
                    .unwrap_or(chain_marks.as_ref());
                let row_tag_marks = row_book
                    .and_then(|book| plan_tag_marks.get(&book))
                    .unwrap_or(tag_marks.as_ref());
                let row_cross_ref_marks = row_book
                    .and_then(|book| plan_cross_ref_marks.get(&book))
                    .unwrap_or(cross_ref_marks.as_ref());
                let row_question_marks = row_book
                    .and_then(|book| plan_question_marks.get(&book))
                    .unwrap_or(question_marks.as_ref());
                if interlinear.layout.is_some()
                    && let Some(content) = interlinear.render(
                        ix,
                        tab_id,
                        &rows,
                        &frame,
                        &module,
                        &panel,
                        row_annotations,
                        &mobile_selected_verses,
                        reading_column_width,
                        reading_cursor.as_ref().filter(|_| show_reading_cursor),
                        history_highlight.as_ref(),
                        cx,
                    )
                {
                    return content;
                }
                Self::render_row(
                    ix,
                    tab_id,
                    &rows[ix],
                    &frame,
                    &module,
                    book,
                    &book_title,
                    &book_short,
                    &reading_font,
                    reading_size,
                    verse_number_offset,
                    number_layout,
                    reading_line_spacing,
                    line_height,
                    reading_column_width,
                    module_is_hebrew,
                    reader.as_ref(),
                    word_preview_enabled,
                    &mobile_selected_verses,
                    reading_cursor.as_ref(),
                    show_reading_cursor,
                    history_highlight.as_ref(),
                    row_annotations,
                    row_chain_marks,
                    row_tag_marks,
                    row_cross_ref_marks,
                    row_question_marks,
                    cx,
                )
            })
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .pt(px(6.))
            .size_full();
            let continuous = self.interlinear.continuous();
            let linked = self.group_color(cx).is_some();
            let following = self.following.clone();
            let position_reader = cx.weak_entity();
            let position_list = self.list_state.clone();
            let position_rows = self.rows.clone();
            let observed_top =
                window.use_keyed_state(("reader-observed-scroll-top", self.tab_id), cx, |_, _| {
                    Cell::new(None)
                });
            div()
                .relative()
                .size_full()
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    if !event.modifiers.secondary(cx) {
                        return;
                    }
                    let delta = event.delta.pixel_delta(px(16.)).y;
                    // Ignore tiny high-frequency trackpad deltas. A wheel
                    // notch still changes exactly one pixel, while settings
                    // are not rewritten dozens of times per gesture.
                    if delta.abs() < px(12.) {
                        return;
                    }
                    let step = if delta > px(0.) { 1.0 } else { -1.0 };
                    if this.interlinear.layout.is_some() {
                        this.interlinear.change(cx, |s| {
                            for line in &mut s.lines {
                                line.size = (line.size + step).clamp(9., 72.)
                            }
                        });
                        cx.stop_propagation();
                        return;
                    }
                    let current = app_services(cx).settings().reading_font_size;
                    if crate::settings::SettingsPanel::persist_settings(cx, |settings| {
                        settings.reading_font_size = (current + step).clamp(10.0, 48.0);
                    }) {
                        navigation::notify_settings_changed(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(verses)
                .child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&self.list_state)
                        .mode(if crate::mobile::is_mobile_layout() {
                            gpui_kit::component::scroll::ScrollbarMode::Scrolling
                        } else {
                            gpui_kit::component::scroll::ScrollbarMode::Hover
                        })
                        .styles(|styles| {
                            styles
                                .track(|style| {
                                    style
                                        .bg(transparent_black())
                                        .border_color(transparent_black())
                                })
                                .track_hover(|style| {
                                    style
                                        .bg(transparent_black())
                                        .border_color(transparent_black())
                                })
                                .track_active(|style| {
                                    style
                                        .bg(transparent_black())
                                        .border_color(transparent_black())
                                })
                                .thumb(|style| style.bg(cx.theme().foreground.opacity(0.35)))
                                .thumb_hover(|style| style.bg(cx.theme().foreground.opacity(0.5)))
                                .thumb_active(|style| style.bg(cx.theme().foreground.opacity(0.6)))
                        }),
                )
                // Hardware keys and scrollbar dragging can move ListState
                // without the wheel handler. Read the settled layout, rather
                // than relying on a particular input event or device backend.
                .on_prepaint(move |_, window, cx| {
                    let top = position_list.logical_scroll_top().item_ix;
                    let visible = if continuous {
                        let viewport = position_list.viewport_bounds();
                        cx.global::<ReaderLineBounds>()
                            .0
                            .borrow()
                            .get(&tab_id)
                            .and_then(|bounds| {
                                bounds
                                    .iter()
                                    .find(|(_, b)| {
                                        b.bottom() > viewport.top() && b.top() < viewport.bottom()
                                    })
                                    .map(|((row, _), _)| *row)
                            })
                            .unwrap_or(top)
                    } else {
                        top
                    };
                    let received = following.replace(false);
                    let offset = position_list.logical_scroll_top().offset_in_item;
                    let snapshot = (
                        visible,
                        Rc::as_ptr(&position_rows) as usize,
                        if linked { offset } else { px(0.) },
                    );
                    if observed_top.read(cx).replace(Some(snapshot)) == Some(snapshot) {
                        return;
                    }
                    window.defer(cx, move |window, cx| {
                        let _ = position_reader.update(cx, |reader, cx| {
                            if reader.list_state.logical_scroll_top().item_ix == top
                                && Rc::as_ptr(&reader.rows) as usize == snapshot.1
                            {
                                reader.sync_position_to(visible, window, cx);
                                if linked && !received && !reader.following.get() && reader.active {
                                    reader.send_position(window, cx);
                                }
                            }
                        });
                    });
                })
                .into_any_element()
        };

        v_flex()
            .size_full()
            .relative()
            .child(self.render_header(window, cx))
            .when(self.interlinear.open, |root| {
                let settings = self.interlinear_settings(cx);
                if crate::mobile::is_mobile_layout() {
                    root.child(
                        div()
                            .id("il-mobile-panel")
                            .w_full()
                            .flex_shrink_0()
                            .max_h(window.viewport_size().height * 0.42)
                            .overflow_y_scroll()
                            .child(settings),
                    )
                } else {
                    root.child(settings)
                }
            })
            .children(self.restore_notice.as_ref().map(|notice| {
                div()
                    .w_full()
                    .flex_shrink_0()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().warning.opacity(0.12))
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(notice.clone())
            }))
            .child(
                div()
                    .id("reader-text-area")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(body)
                    .on_click(cx.listener(|this, _, _, cx| {
                        // Dismiss on the completed outside click. Closing on
                        // mouse-down-out runs before a word's click handler,
                        // so that handler used to see an empty preview and
                        // immediately open the newly tapped word instead.
                        if this.word_preview.take().is_some() {
                            cx.notify();
                        }
                        navigation::clear_selected_word(cx);
                    })),
            )
            .children(self.word_preview.as_ref().map(|(position, description)| {
                deferred(
                    anchored().position(*position).snap_to_window().child(
                        div()
                            .id("reader-word-preview")
                            .occlude()
                            .bg(cx.theme().popover)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .shadow_md()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some((_, description)) = this.word_preview.take() {
                                    navigation::request_select_word(cx, description);
                                    navigation::request_open_verse_section(
                                        cx,
                                        navigation::VerseSection::Word,
                                    );
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            }))
                            .child(Self::render_word_preview(description, cx.weak_entity(), cx)),
                    ),
                )
                .with_priority(2)
            }))
            .children(
                self.navigator
                    .is_some()
                    .then(|| self.render_navigator(window, cx)),
            )
            .children(
                self.tag_picker
                    .is_some()
                    .then(|| self.render_tag_picker(window, cx)),
            )
            .children(
                self.chain_picker
                    .is_some()
                    .then(|| self.render_chain_picker(window, cx)),
            )
            .children(
                self.question_composer
                    .is_some()
                    .then(|| self.render_question_composer(window, cx)),
            )
            .into_any_element()
    }
}

fn verse_chunk(
    id: usize,
    text: String,
    copy_group: u64,
    tab: u64,
    group: Option<u32>,
) -> AnyElement {
    if crate::mobile::is_mobile_layout() {
        div().child(text).into_any_element()
    } else {
        SelectableText::new(("verse-chunk", id), text)
            .document_location(tab, group, copy_group, 0)
            .flow_selection()
            .copy_group(copy_group)
            .document_order(id as u64)
            .into_any_element()
    }
}
fn activate_verse(
    cx: &mut App,
    module: &ModuleId,
    book: BookNumber,
    book_title: &str,
    book_short: &str,
    chapter: u16,
    verse: u16,
) {
    navigation::request_activate_verse(
        cx,
        navigation::VerseActivated {
            module: module.clone(),
            book,
            book_title: book_title.to_owned(),
            book_short: book_short.to_owned(),
            chapter,
            verse,
        },
    );
}

fn picker_body(body: Div, header: impl IntoElement, cx: &App) -> Div {
    body.rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            h_flex()
                .w_full()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(header),
        )
}
fn picker_overlay() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .when(crate::mobile::is_mobile_layout(), |overlay| {
            overlay.items_start().pt(px(8.)).px(px(8.))
        })
        .bg(black().opacity(0.4))
}

fn picker_error(mut body: Div, error: Option<&str>, cx: &App) -> Div {
    if let Some(error) = error {
        body = body.child(
            div()
                .px_3()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(crate::i18n::error_message(error)),
        );
    }
    body
}

impl ReaderPanel {
    fn short_book<'a>(&'a self, reference: VerseRef, cx: &App) -> &'a str {
        crate::i18n::short_book(reference.book.0, cx).unwrap_or(if self.book_short.is_empty() {
            &self.book_title
        } else {
            &self.book_short
        })
    }
    fn picker_filter(
        &self,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription =
            cx.subscribe_in(&filter_input, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
        if crate::mobile::is_mobile_layout() {
            // Opening the picker must not summon the software keyboard.
            window.focus(&self.focus_handle, cx);
        } else {
            window.focus(&filter_input.read(cx).focus_handle(cx), cx);
        }
        (filter_input, subscription)
    }
}
struct VerseMenu {
    target: Option<WeakEntity<ReaderPanel>>,
    module: Option<ModuleId>,
    book: Option<BookNumber>,
    chapter: u16,
    verse: u16,
    title: String,
    short: String,
}
impl VerseMenu {
    fn menu(
        &self,
        menu: gpui_kit::component::menu::PopupMenu,
        tab: u64,
        word: Option<bible_domain::verse::VerseToken>,
        selected: Option<VerseRef>,
    ) -> gpui_kit::component::menu::PopupMenu {
        ReaderPanel::verse_context_menu(
            menu,
            tab,
            &self.module,
            self.book,
            self.chapter,
            self.verse,
            &self.title,
            &self.short,
            word,
            selected,
            None,
        )
    }
    fn copy_item(&self, label: &'static str, text: String, selection: String) -> PopupMenuItem {
        let module = self.module.clone();
        let short = self.short.clone();
        let (chapter, verse) = (self.chapter, self.verse);
        crate::mobile::menu_item(label).on_click(move |_, _, cx| {
            let copied = if selection.is_empty() {
                bible_copy_text(
                    app_services(cx),
                    &text,
                    module.as_ref(),
                    &short,
                    chapter,
                    verse,
                    None,
                )
            } else {
                selection.clone()
            };
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
            navigation::verse_action_done(cx);
        })
    }
    fn mobile_selection(&self, cx: &mut App) -> bool {
        if !crate::mobile::is_mobile_layout() {
            return false;
        }
        let (target, module, book, chapter, verse) = (
            self.target.as_ref(),
            self.module.as_ref(),
            self.book,
            self.chapter,
            self.verse,
        );
        let (book_title, book_short) = (&self.title, &self.short);
        if let (Some(target), Some(book)) = (target, book) {
            let _ = target.update(cx, |reader, cx| {
                reader.begin_mobile_verse_selection(book, chapter, verse, cx);
            });
        }
        if let (Some(module), Some(book)) = (module, book) {
            activate_verse(cx, module, book, book_title, book_short, chapter, verse);
        }
        navigation::clear_selected_word(cx);
        true
    }
}

struct VerseLocation<'a> {
    row_ix: usize,
    tab_id: u64,
    chapter: u16,
    verse: u16,
    module: &'a Option<ModuleId>,
    book: Option<BookNumber>,
    book_title: &'a str,
    book_short: &'a str,
}
