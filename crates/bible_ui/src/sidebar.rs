//! Левая панель с раскрываемой полосой разделов.

use gpui_kit::base::{HandleEdge, h_flex, resize_handle, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tree::{Tree, TreeEvent, TreeItem, TreeState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::note_events::{PendingNotes, VaultListener, notes_index};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use bible_domain::ids::{BookNumber, ModuleId, VerseRef};
use bible_domain::ports::{ModuleCatalog as _, ModuleKind};
use bible_domain::tags::Tag;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};

use crate::annotations as palette;
use crate::dictionary::DictionaryBrowser;
use crate::navigation;
use crate::panels::SearchPanel;
use crate::services::app_services;

fn change_summary(row: &shell::services::Change, english: bool) -> String {
    let action = match row.action.as_str() {
        "insert" => ("Добавление", "Added"),
        "delete" => ("Удаление", "Deleted"),
        "move" => ("Перемещение", "Moved"),
        _ => ("Изменение", "Edited"),
    };
    let action = if english { action.1 } else { action.0 };
    if row.entity != "annotations" {
        return action.to_owned();
    }
    let style = match row.style.as_deref() {
        Some("word_color") => crate::i18n::tr_static("Цвет шрифта"),
        Some("highlight") => crate::i18n::tr_static("Фон"),
        Some("underline") => crate::i18n::tr_static("Подчёркивание"),
        _ => "",
    };
    [action, style, palette::label(&row.detail)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Пункт менюшки.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Search,
    ReadingPlan,
    Dictionaries,
    Notes,
    Comments,
    Tags,
    Chains,
    Questions,
    Changes,
}

#[derive(Clone)]
struct ResizeSidebar {
    previous_x: Rc<Cell<Option<Pixels>>>,
}

impl Render for ResizeSidebar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Clone)]
struct SidebarCommentaryRow {
    book: BookNumber,
    book_label: String,
    reference: VerseRef,
    label: String,
}

fn commentary_tree_items(
    rows: &[SidebarCommentaryRow],
    expanded_books: &HashSet<String>,
) -> Vec<TreeItem> {
    let mut books = BTreeMap::<BookNumber, (String, Vec<TreeItem>)>::new();
    for (index, row) in rows.iter().enumerate() {
        let (_, entries) = books
            .entry(row.book)
            .or_insert_with(|| (row.book_label.clone(), Vec::new()));
        entries.push(TreeItem::new(
            format!("commentary-entry:{index}"),
            row.label.clone(),
        ));
    }

    books
        .into_iter()
        .map(|(book, (label, entries))| {
            let id = format!("commentary-book:{}", book.0);
            TreeItem::new(id.clone(), label)
                .children(entries)
                .expanded(expanded_books.contains(&id))
        })
        .collect()
}

#[derive(Clone)]
struct NoteDrag {
    relpath: String,
    title: String,
}

struct NoteDragPreview(NoteDrag);

impl Render for NoteDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px_3()
            .py_2()
            .rounded_md()
            .shadow_lg()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .child(self.0.title.clone())
    }
}

#[derive(Default)]
struct NoteTreeDirectory {
    directories: BTreeMap<String, NoteTreeDirectory>,
    notes: Vec<shell::notes::NoteSummary>,
}

fn note_tree_items(
    folders: &[shell::notes::NoteFolder],
    notes: &[shell::notes::NoteSummary],
    expanded: &HashSet<String>,
) -> Vec<TreeItem> {
    fn directory_mut<'a>(
        mut directory: &'a mut NoteTreeDirectory,
        components: impl Iterator<Item = &'a str>,
    ) -> &'a mut NoteTreeDirectory {
        for component in components {
            directory = directory
                .directories
                .entry(component.to_owned())
                .or_default();
        }
        directory
    }

    fn build(
        directory: NoteTreeDirectory,
        parent: &str,
        expanded: &HashSet<String>,
    ) -> Vec<TreeItem> {
        let mut items = Vec::new();
        for (name, child) in directory.directories {
            let relpath = if parent.is_empty() {
                name.clone()
            } else {
                format!("{parent}/{name}")
            };
            let id = format!("folder:{relpath}");
            let mut children = build(child, &relpath, expanded);
            if children.is_empty() {
                children.push(
                    TreeItem::new(
                        format!("empty:{relpath}"),
                        crate::i18n::tr_static("Пустая папка"),
                    )
                    .disabled(true),
                );
            }
            items.push(
                TreeItem::new(id.clone(), name)
                    .children(children)
                    .expanded(expanded.contains(&id)),
            );
        }
        let mut notes = directory.notes;
        notes.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.relpath.cmp(&b.relpath))
        });
        items.extend(
            notes
                .into_iter()
                .map(|note| TreeItem::new(format!("note:{}", note.relpath), note.title)),
        );
        items
    }

    let mut root = NoteTreeDirectory::default();
    for folder in folders {
        directory_mut(&mut root, folder.relpath.split('/'));
    }
    for note in notes {
        let mut components = note.relpath.split('/').collect::<Vec<_>>();
        components.pop();
        directory_mut(&mut root, components.into_iter())
            .notes
            .push(note.clone());
    }
    build(root, "", expanded)
}

impl Section {
    fn from_settings(value: &str) -> Self {
        match value {
            "search" => Self::Search,
            "reading_plan" => Self::ReadingPlan,
            "notes" => Self::Notes,
            "comments" => Self::Comments,
            "tags" => Self::Tags,
            "chains" => Self::Chains,
            "questions" => Self::Questions,
            "changes" => Self::Changes,
            _ => Self::Dictionaries,
        }
    }

    fn as_settings(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::ReadingPlan => "reading_plan",
            Self::Dictionaries => "dictionaries",
            Self::Notes => "notes",
            Self::Comments => "comments",
            Self::Tags => "tags",
            Self::Chains => "chains",
            Self::Questions => "questions",
            Self::Changes => "changes",
        }
    }

    fn label(self, cx: &App) -> SharedString {
        crate::i18n::tr(
            cx,
            match self {
                Self::Search => "Поиск",
                Self::ReadingPlan => crate::i18n::tr_static("План чтения"),
                Self::Dictionaries => "Словари",
                Self::Notes => "Заметки",
                Self::Comments => "Комментарии",
                Self::Tags => "Теги",
                Self::Chains => "Цепочки",
                Self::Questions => "Вопросы",
                Self::Changes => "Последние изменения",
            },
        )
    }

    fn icon(self) -> gpui_kit::assets::IconName {
        match self {
            Self::Search => gpui_kit::assets::IconName::Search,
            Self::ReadingPlan => gpui_kit::assets::IconName::BookOpen,
            Self::Dictionaries => gpui_kit::assets::IconName::BookA,
            Self::Notes => gpui_kit::assets::IconName::NotebookPen,
            Self::Comments => gpui_kit::assets::IconName::MessageSquare,
            Self::Tags => gpui_kit::assets::IconName::Tags,
            Self::Chains => gpui_kit::assets::IconName::Link,
            Self::Questions => gpui_kit::assets::IconName::CircleQuestionMark,
            Self::Changes => gpui_kit::assets::IconName::Clock,
        }
    }
}

pub struct SidebarView {
    section: Section,
    change_pages: Vec<i64>,
    change_words: HashMap<String, Option<String>>,
    expanded_change: Option<(String, Vec<i64>)>,
    change_error: Option<i64>,
    collapsed: bool,
    /// Контент выбранного раздела; при скрытии остаётся только полоса иконок.
    content_visible: bool,
    content_width: Pixels,
    search: Entity<SearchPanel>,
    reading_plan: Entity<crate::reading_plan::ReadingPlanPanel>,
    dictionaries: Entity<DictionaryBrowser>,
    chains: Entity<crate::chains::ChainsPanel>,
    questions: Entity<crate::questions::QuestionsPanel>,
    /// Заметки (этап 15.2): список хранилища; клик открывает заметку
    /// вкладкой в центре (note_tab.rs). Создание — действиями над списком.
    notes_list: Vec<shell::notes::NoteSummary>,
    note_folders: Vec<shell::notes::NoteFolder>,
    notes_tree: Entity<TreeState>,
    expanded_note_folders: HashSet<String>,
    new_tag_input: Entity<InputState>,
    tag_search_input: Entity<InputState>,
    commentary_module: Option<ModuleId>,
    commentary_rows: Arc<Vec<SidebarCommentaryRow>>,
    commentary_tree: Entity<TreeState>,
    expanded_commentary_books: HashSet<String>,
    /// События индекса с потока наблюдателя.
    vault: VaultListener,
    /// Теги (этап 21): список со счётчиками, drill-down в стихи тега.
    tags: Vec<Tag>,
    tag_counts: HashMap<i64, i64>,
    open_tag: Option<Tag>,
    tag_verses: Vec<VerseRef>,
    tag_rename_input: Entity<InputState>,
    tag_color: Entity<ColorPickerState>,
    /// Список тегов уже загружался (ленивая первая загрузка при
    /// выборе раздела; дальше — по TagsChanged).
    tags_loaded: bool,
    _subscriptions: Vec<Subscription>,
}

impl SidebarView {
    pub fn new(search: Entity<SearchPanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dictionaries = cx.new(|cx| DictionaryBrowser::new(window, cx));
        let reading_plan = cx.new(|cx| crate::reading_plan::ReadingPlanPanel::new(window, cx));
        let chains = cx.new(|cx| crate::chains::ChainsPanel::new(window, cx));
        let questions = cx.new(|cx| crate::questions::QuestionsPanel::new(window, cx));
        let notes_tree = cx.new(|cx| TreeState::new(cx));
        let commentary_tree = cx.new(|cx| TreeState::new(cx));
        let tag_color = cx.new(|cx| ColorPickerState::new(window, cx));
        let color_subscription =
            cx.subscribe(&tag_color, |this, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    this.set_open_tag_color(*color, cx);
                }
            });
        let tag_rename_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(crate::i18n::tr_static("Имя тега…")));
        let new_tag_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr_static("Имя нового тега…"))
        });
        let tag_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr_static("Поиск по тегам…"))
        });
        crate::search::track_live(&tag_search_input, cx);
        let subscriptions = vec![
            cx.subscribe(&notes_tree, |this, _, event: &TreeEvent, cx| {
                let (id, expanded) = match event {
                    TreeEvent::Expanded(id) => (id.to_string(), true),
                    TreeEvent::Collapsed(id) => (id.to_string(), false),
                };
                if id.starts_with("folder:") {
                    if expanded {
                        this.expanded_note_folders.insert(id);
                    } else {
                        this.expanded_note_folders.remove(&id);
                    }
                }
                cx.notify();
            }),
            cx.subscribe(&commentary_tree, |this, _, event: &TreeEvent, cx| {
                let (id, expanded) = match event {
                    TreeEvent::Expanded(id) => (id.to_string(), true),
                    TreeEvent::Collapsed(id) => (id.to_string(), false),
                };
                if id.starts_with("commentary-book:") {
                    if expanded {
                        this.expanded_commentary_books.insert(id);
                    } else {
                        this.expanded_commentary_books.remove(&id);
                    }
                }
                cx.notify();
            }),
            // Enter в поле имени тега — переименование открытого тега.
            cx.subscribe_in(
                &tag_rename_input,
                window,
                |this, tag_rename_input, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        let name = tag_rename_input.read(cx).value().to_string();
                        this.rename_open_tag(&name, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &new_tag_input,
                window,
                |this, input, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.create_tag(input.read(cx).value().to_string(), window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &tag_search_input,
                window,
                |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &navigation::bus(cx),
                window,
                |this, _, _: &navigation::OpenChain, _, cx| this.show_section(Section::Chains, cx),
            ),
            cx.subscribe_in(
                &navigation::bus(cx),
                window,
                |this, _, event: &navigation::OpenTagSearch, window, cx| {
                    this.show_section(Section::Tags, cx);
                    this.open_tag = None;
                    this.tag_search_input.update(cx, |input, cx| {
                        input.set_value(event.query.clone(), window, cx);
                        input.focus_handle(cx).focus(window, cx);
                    });
                    cx.notify();
                },
            ),
            cx.subscribe(
                &navigation::bus(cx),
                |this, _, _: &navigation::AnnotationsChanged, cx| {
                    if this.section == Section::Changes {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &navigation::bus(cx),
                |this, _, _: &navigation::ChainsChanged, cx| {
                    if this.section == Section::Changes {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &navigation::bus(cx),
                |this, _, _: &navigation::QuestionsChanged, cx| {
                    if this.section == Section::Changes {
                        cx.notify();
                    }
                },
            ),
            // Теги изменились (пикер в чтении, действия здесь) —
            // перечитываем список и открытый тег.
            cx.subscribe_in(
                &navigation::bus(cx),
                window,
                |this, _, _: &navigation::TagsChanged, _, cx| {
                    this.reload_tags(cx);
                },
            ),
            // Запрос раскрыть менюшку на разделе (кнопка «Словари» в
            // Status bar, словарь без темы из других панелей — этап 15.2).
            cx.subscribe_in(
                &navigation::bus(cx),
                window,
                |this, _, event: &navigation::OpenSidebarModule, window, cx| {
                    let section = match event.section {
                        navigation::SidebarSectionKind::Dictionaries => Section::Dictionaries,
                        navigation::SidebarSectionKind::Notes => Section::Notes,
                        navigation::SidebarSectionKind::Tags => Section::Tags,
                    };
                    this.show_section(section, cx);
                    // Словарь указан явно — сразу drill-down в его темы.
                    if let (Section::Dictionaries, Some(module)) = (section, &event.module) {
                        this.dictionaries.update(cx, |dictionary, cx| {
                            dictionary.select_module(Some(module.clone()), window, cx);
                        });
                    }
                },
            ),
            // Хранилище заметок переинициализировано из настроек —
            // переподписаться на новый индекс и перечитать список.
            cx.subscribe_in(
                &navigation::bus(cx),
                window,
                |this, _, _: &navigation::SettingsChanged, _, cx| {
                    this.on_settings_changed(cx);
                },
            ),
        ];

        let (pending_events, listener) = PendingNotes::channel();
        cx.spawn_in(window, async move |this, window| {
            while let Some(events) = listener.next().await {
                let alive = this
                    .update_in(window, |this, _, cx| {
                        if !events.is_empty() {
                            this.reload_notes(cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        let settings = shell::settings::current(app_services(cx));
        let mut this = Self {
            section: Section::from_settings(&settings.sidebar_section),
            change_pages: Vec::new(),
            change_words: HashMap::new(),
            expanded_change: None,
            change_error: None,
            collapsed: settings.sidebar_collapsed,
            content_visible: settings.sidebar_visible,
            content_width: px(settings.sidebar_content_width.max(120.)),
            search,
            reading_plan,
            dictionaries,
            chains,
            questions,
            notes_list: Vec::new(),
            note_folders: Vec::new(),
            notes_tree,
            expanded_note_folders: HashSet::new(),
            new_tag_input,
            tag_search_input,
            commentary_module: None,
            commentary_rows: Arc::new(Vec::new()),
            commentary_tree,
            expanded_commentary_books: HashSet::new(),
            vault: VaultListener::new(pending_events, cx),
            tags: Vec::new(),
            tag_counts: HashMap::new(),
            open_tag: None,
            tag_verses: Vec::new(),
            tag_rename_input,
            tag_color,
            tags_loaded: false,
            _subscriptions: subscriptions
                .into_iter()
                .chain([color_subscription])
                .collect(),
        };
        this.reload_notes(cx);
        // Восстановленный раздел «Теги» грузим сразу (ленивая загрузка
        // срабатывает только при смене раздела).
        if this.section == Section::Tags {
            this.reload_tags(cx);
        }
        this
    }

    pub fn show_search(&mut self, cx: &mut Context<Self>) {
        self.show_section(Section::Search, cx);
    }

    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.content_visible {
            return false;
        }
        match self.section {
            Section::ReadingPlan => {
                return self.reading_plan.update(cx, |p, cx| p.back(window, cx));
            }
            Section::Questions => return self.questions.update(cx, |p, cx| p.back(window, cx)),
            Section::Chains => return self.chains.update(cx, |p, cx| p.back(cx)),
            Section::Search => {
                return self
                    .search
                    .update(cx, |search, cx| search.close_mobile_sources(cx));
            }
            Section::Comments if self.commentary_module.is_some() => {
                self.close_commentary_module(cx)
            }
            Section::Changes if self.expanded_change.is_some() => {
                self.expanded_change = None;
                cx.notify();
            }
            Section::Tags if self.open_tag.is_some() => self.close_tag(cx),
            Section::Dictionaries => {
                return self
                    .dictionaries
                    .update(cx, |this, cx| this.back(window, cx));
            }
            _ => return false,
        }
        true
    }

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.change_pages.clear();
        self.change_words.clear();
        self.expanded_change = None;
        if self.section == section {
            // Повторный клик по той же иконке прячет только контент.
            self.content_visible = !self.content_visible;
        } else {
            self.section = section;
            self.content_visible = true;
        }
        if self.content_visible && section == Section::Tags && !self.tags_loaded {
            self.reload_tags(cx);
        }
        let selected = self.section.as_settings().to_string();
        let visible = self.content_visible;
        if !visible {
            navigation::sidebar_closed(cx);
        }
        if let Err(error) = shell::settings::update(app_services(cx), |settings| {
            settings.sidebar_section = selected;
            settings.sidebar_visible = visible;
        }) {
            log::error!("save sidebar section visibility: {error:#}");
        }
        cx.notify();
    }

    /// Показать выбранный раздел независимо от того, какая иконка нажата.
    /// Используется программной навигацией из других панелей.
    fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.change_pages.clear();
        self.change_words.clear();
        self.expanded_change = None;
        self.section = section;
        self.content_visible = true;
        if section == Section::Tags && !self.tags_loaded {
            self.reload_tags(cx);
        }
        let selected = section.as_settings().to_string();
        if let Err(error) = shell::settings::update(app_services(cx), |settings| {
            settings.sidebar_section = selected;
            settings.sidebar_visible = true;
        }) {
            log::error!("save sidebar section: {error:#}");
        }
        cx.notify();
    }

    pub fn show_content(&mut self, cx: &mut Context<Self>) {
        if self.content_visible {
            return;
        }
        self.content_visible = true;
        if let Err(error) =
            shell::settings::update(app_services(cx), |settings| settings.sidebar_visible = true)
        {
            log::error!("save sidebar content visibility: {error:#}");
        }
        cx.notify();
    }

    pub fn toggle_content(&mut self, cx: &mut Context<Self>) {
        self.content_visible = !self.content_visible;
        let visible = self.content_visible;
        if !visible {
            navigation::sidebar_closed(cx);
        }
        if let Err(error) = shell::settings::update(app_services(cx), |settings| {
            settings.sidebar_visible = visible
        }) {
            log::error!("save sidebar content visibility: {error:#}");
        }
        cx.notify();
    }

    fn toggle_collapsed(&mut self, cx: &mut Context<Self>) {
        self.collapsed = !self.collapsed;
        let collapsed = self.collapsed;
        if let Err(error) = shell::settings::update(app_services(cx), |settings| {
            settings.sidebar_collapsed = collapsed;
        }) {
            log::error!("save sidebar collapsed: {error:#}");
        }
        cx.notify();
    }

    // --- Заметки (этап 15.2: список, открытие — вкладкой в центре) -------

    fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        self.change_words.clear();
        if self.vault.refresh(cx) {
            self.reload_notes(cx);
        }
        cx.notify();
    }

    fn reload_notes(&mut self, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else {
            self.notes_list = Vec::new();
            self.note_folders = Vec::new();
            self.notes_tree
                .update(cx, |tree, cx| tree.set_items(Vec::new(), cx));
            cx.notify();
            return;
        };
        self.notes_list = shell::notes::list_notes(&index).unwrap_or_default();
        self.note_folders = shell::notes::list_folders(&index).unwrap_or_default();
        let tree_items = note_tree_items(
            &self.note_folders,
            &self.notes_list,
            &self.expanded_note_folders,
        );
        self.notes_tree
            .update(cx, |tree, cx| tree.set_items(tree_items, cx));
        cx.notify();
    }

    fn open_commentary_module(&mut self, module: ModuleId, cx: &mut Context<Self>) {
        let entries = app_services(cx).commentary_entries(&module);
        let mut book_labels = std::collections::HashMap::new();
        let rows = entries
            .into_iter()
            .map(|entry| {
                let book = book_labels
                    .entry(entry.book)
                    .or_insert_with(|| self.book_label(entry.book, cx))
                    .clone();
                let label = shell::article::commentary_range(&entry);
                SidebarCommentaryRow {
                    book: entry.book,
                    book_label: book,
                    reference: VerseRef {
                        book: entry.book,
                        chapter: entry.chapter_from,
                        verse: entry.verse_from,
                        end_verse: (entry.chapter_to == entry.chapter_from
                            && entry.verse_to != entry.verse_from)
                            .then_some(entry.verse_to),
                    },
                    label,
                }
            })
            .collect::<Vec<_>>();
        let first_reference = rows.first().map(|row| row.reference);
        self.expanded_commentary_books.clear();
        if let Some(first) = rows.first() {
            self.expanded_commentary_books
                .insert(format!("commentary-book:{}", first.book.0));
        }
        let tree_items = commentary_tree_items(&rows, &self.expanded_commentary_books);
        self.commentary_tree
            .update(cx, |tree, cx| tree.set_items(tree_items, cx));
        self.commentary_module = Some(module.clone());
        self.commentary_rows = Arc::new(rows);
        if let Some(reference) = first_reference {
            navigation::request_open_commentary(cx, module, reference);
        }
        cx.notify();
    }

    fn close_commentary_module(&mut self, cx: &mut Context<Self>) {
        self.commentary_module = None;
        self.commentary_rows = Arc::new(Vec::new());
        self.expanded_commentary_books.clear();
        self.commentary_tree
            .update(cx, |tree, cx| tree.set_items(Vec::new(), cx));
        cx.notify();
    }

    /// Создать заметку и открыть её вкладкой в центре.
    // --- Теги (этап 21) ---------------------------------------------------

    fn create_tag(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let entered = name.trim();
        let name = if entered.is_empty() {
            crate::i18n::tr_static("Новый тег").as_ref()
        } else {
            entered
        };
        match shell::tags::create_tag(app_services(cx), name, "green") {
            Ok(_) => {
                self.new_tag_input.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                });
                navigation::notify_tags_changed(cx);
            }
            Err(error) => log::error!("create tag {name}: {error:#}"),
        }
    }

    /// Перечитать список тегов и стихи открытого тега (если есть).
    /// Открытый тег мог быть переименован/удалён — синхронизируем его
    /// копию со свежим списком.
    fn reload_tags(&mut self, cx: &mut Context<Self>) {
        let services = app_services(cx);
        self.tags = shell::tags::list_tags(services);
        self.tag_counts = shell::tags::tag_verse_counts(services);
        self.tags_loaded = true;
        if let Some(open) = &self.open_tag {
            match self.tags.iter().find(|tag| tag.id == open.id) {
                Some(fresh) => {
                    let fresh = fresh.clone();
                    self.tag_verses = shell::tags::grouped_verses_of_tag(services, fresh.id);
                    self.open_tag = Some(fresh);
                }
                None => {
                    self.open_tag = None;
                    self.tag_verses = Vec::new();
                }
            }
        }
        cx.notify();
    }

    /// Drill-down в тег: стихи + поле переименования с текущим именем.
    fn open_tag_drilldown(&mut self, tag: Tag, window: &mut Window, cx: &mut Context<Self>) {
        self.tag_verses = shell::tags::grouped_verses_of_tag(app_services(cx), tag.id);
        let name = tag.name.clone();
        self.tag_rename_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
        });
        let color = palette::base(&tag.color, cx);
        self.tag_color
            .update(cx, |state, cx| state.set_value(color, window, cx));
        self.open_tag = Some(tag);
        cx.notify();
    }

    fn close_tag(&mut self, cx: &mut Context<Self>) {
        self.open_tag = None;
        self.tag_verses = Vec::new();
        cx.notify();
    }

    fn rename_open_tag(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(tag) = &self.open_tag else {
            return;
        };
        let name = name.trim();
        if name.is_empty() || name == tag.name {
            return;
        }
        if let Err(error) = shell::tags::rename_tag(app_services(cx), tag.id, name) {
            log::error!("rename tag failed: {error:#}");
            return;
        }
        navigation::notify_tags_changed(cx);
    }

    fn set_open_tag_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        let Some(tag) = &self.open_tag else { return };
        if let Err(error) =
            shell::tags::set_tag_color(app_services(cx), tag.id, &palette::to_hex(color))
        {
            log::error!("set tag color failed: {error:#}");
            return;
        }
        navigation::notify_tags_changed(cx);
    }

    fn confirm_delete_open_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tag) = &self.open_tag else {
            return;
        };
        let tag_id = tag.id;
        crate::panel_window::confirm_delete(
            crate::i18n::tr_static("Удалить тег?"),
            window,
            cx,
            move |this, cx| {
                if let Err(error) = shell::tags::delete_tag(app_services(cx), tag_id) {
                    log::error!("delete tag failed: {error:#}");
                    return;
                }
                this.open_tag = None;
                navigation::notify_tags_changed(cx);
                cx.notify();
            },
        );
    }

    /// Подпись книги для строки стиха тега: короткое имя из перевода
    /// по умолчанию; без него — русский алиас из статической таблицы.
    /// Модуль для показа тегированных мест: теги модуль-независимы,
    /// поэтому показываем и открываем их в том переводе, который сейчас
    /// открыт в чтении; если чтение пусто — в переводе по умолчанию.
    fn preferred_bible_module(cx: &App) -> Option<ModuleId> {
        let services = app_services(cx);
        if let Some(location) = services.location().as_ref() {
            return Some(location.module.clone());
        }
        services.default_translation()
    }

    fn book_label(&self, book: BookNumber, cx: &App) -> String {
        if let Some(short) = crate::i18n::short_book(book.0, cx) {
            return short.to_owned();
        }
        let services = app_services(cx);
        if let Some(module) = Self::preferred_bible_module(cx) {
            let entry = services
                .books_of(&module)
                .into_iter()
                .find(|entry| entry.book_number == book.0);
            if let Some(entry) = entry {
                return entry.short_name;
            }
        }
        bible_domain::book_aliases::BOOK_ALIASES
            .iter()
            .find(|(number, _)| *number == book.0)
            .and_then(|(_, names)| {
                names
                    .iter()
                    .find(|name| name.chars().any(|c| c.is_alphabetic() && !c.is_ascii()))
                    .or_else(|| names.first())
            })
            .map(|name| (*name).to_string())
            .unwrap_or_else(|| crate::i18n::message("Кн.{}", book.0))
    }

    /// Список тегов со счётчиками стихов (drill-down — render_tag_verses).
    fn render_tags(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = bible_domain::normalize::normalize(&self.tag_search_input.read(cx).value());
        let mut list = v_flex()
            .id("sidebar-tags")
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .p_1()
            .gap(px(1.));
        if self.tags.is_empty() {
            list = list.child(
                div()
                    .p_2()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.0)))
                    .text_color(cx.theme().muted_foreground)
                    .child(if crate::mobile::is_mobile_layout() {
                        crate::mobile::text(
                            "Создайте тег здесь. Назначить его можно через меню стиха.",
                            "Create a tag here, then apply it from the verse menu.",
                        )
                    } else {
                        crate::i18n::tr_static(
                            "Тегов пока нет — поставьте первый из меню стиха («Теги стиха…»).",
                        )
                    }),
            );
        }
        for tag in &self.tags {
            if !query.is_empty() && !bible_domain::normalize::normalize(&tag.name).contains(&query)
            {
                continue;
            }
            let tag = tag.clone();
            let count = self.tag_counts.get(&tag.id).copied().unwrap_or(0);
            let tag_for_click = tag.clone();
            list = list.child(
                h_flex()
                    .id(ElementId::Name(format!("sidebar-tag-{}", tag.id).into()))
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py(px(2.))
                    .gap_2()
                    .items_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_tag_drilldown(tag_for_click.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .w(px(10.))
                            .h(px(10.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(palette::word_fg(&tag.color, cx)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(crate::ui_scale::left_font_size(cx, 14.0)))
                            .text_color(cx.theme().foreground)
                            .child(tag.name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(crate::ui_scale::left_font_size(cx, 12.0)))
                            .text_color(cx.theme().muted_foreground)
                            .child(count.to_string()),
                    ),
            );
        }
        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(
                section_actions(cx)
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .child(Input::new(&self.tag_search_input).small())
                            .children(crate::search::history_rows(
                                &self.tag_search_input,
                                cx,
                                |_, _, cx| cx.notify(),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .child(Input::new(&self.new_tag_input).small()),
                    )
                    .child(
                        Button::new("sidebar-tag-create")
                            .small()
                            .when(crate::mobile::is_mobile_layout(), |b| {
                                b.primary().h(px(48.)).w_full()
                            })
                            .icon(gpui_kit::assets::IconName::Plus)
                            .label(
                                crate::i18n::tr(cx, "+ Новый тег")
                                    .trim_start_matches("+ ")
                                    .to_string(),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                let name = this.new_tag_input.read(cx).value().to_string();
                                this.create_tag(name, window, cx);
                            })),
                    ),
            )
            .child(list.overflow_y_scrollbar())
            .into_any_element()
    }

    fn render_comments(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(module) = self.commentary_module.clone() else {
            let modules = app_services(cx)
                .modules()
                .into_iter()
                .filter(|module| module.kind == ModuleKind::Commentary)
                .collect::<Vec<_>>();
            if modules.is_empty() {
                if crate::mobile::is_mobile_layout() {
                    return v_flex().p_4().gap_3()
.child(crate::i18n::tr(cx,"Модули комментариев не найдены."))
.child(crate::mobile::module_action("get-comments",crate::mobile::text("Добавить модуль комментариев","Add commentary module")))
.child(crate::mobile::text("В общих настройках выберите ZIP или SQLite3. Личные записи доступны в контексте стиха.","Choose a ZIP or SQLite3 file in General. Personal notes are in the verse context.")).into_any_element();
                }
                return div()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::tr(cx, "Модули комментариев не найдены."))
                    .into_any_element();
            }
            return v_flex()
                .id("sidebar-commentary-modules")
                .size_full()
                .min_h_0()
                .p_1()
                .gap_1()
                .children(modules.into_iter().enumerate().map(|(index, meta)| {
                    let module = meta.id.clone();
                    let label = match meta.description {
                        Some(description) if description != meta.id.to_string() => {
                            format!("{} — {description}", meta.id)
                        }
                        _ => meta.id.to_string(),
                    };
                    div()
                        .id(("sidebar-commentary-module", index))
                        .w_full()
                        .min_w_0()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(crate::ui_scale::row_background(index, cx))
                        .cursor_pointer()
                        .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_commentary_module(module.clone(), cx);
                        }))
                }))
                .overflow_y_scrollbar()
                .into_any_element();
        };

        let module_title = app_services(cx)
            .module(&module)
            .map(|meta| match meta.description {
                Some(description) if description != meta.id.to_string() => {
                    format!("{} — {description}", meta.id)
                }
                _ => meta.id.to_string(),
            })
            .unwrap_or_else(|| module.to_string());
        let rows = self.commentary_rows.clone();
        let module_for_rows = module.clone();
        let tree = Tree::new(&self.commentary_tree, move |index, entry, _, _, cx| {
            let id = entry.item().id.to_string();
            let label = entry.item().label.clone();
            let depth = entry.depth();
            let is_book = id.starts_with("commentary-book:");
            let mut row = h_flex()
                .id(("sidebar-commentary-tree-row", index))
                .w_full()
                .h(px(28.))
                .min_w_0()
                .pl(px(4. + depth as f32 * 16.))
                .pr_1()
                .gap_1()
                .items_center()
                .rounded_md()
                .bg(crate::ui_scale::row_background(index, cx))
                .cursor_pointer()
                .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                .child(div().w(px(14.)).flex_shrink_0().children(is_book.then(|| {
                    Icon::new(if entry.is_expanded() {
                        gpui_kit::assets::IconName::ChevronDown
                    } else {
                        gpui_kit::assets::IconName::ChevronRight
                    })
                    .xsmall()
                })))
                .child(tree_icon(is_book, gpui_kit::assets::IconName::BookOpen, cx))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(crate::ui_scale::left_font_size(cx, 13.0)))
                        .font_weight(if is_book {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .child(label),
                );
            if let Some(row_index) = id
                .strip_prefix("commentary-entry:")
                .and_then(|value| value.parse::<usize>().ok())
            {
                if let Some(reference) = rows.get(row_index).map(|row| row.reference) {
                    let module = module_for_rows.clone();
                    row = row.on_click(move |_, _, cx| {
                        navigation::request_open_commentary(cx, module.clone(), reference);
                    });
                }
            }
            ListItem::new(("sidebar-commentary-tree-item", index)).child(row)
        });
        v_flex()
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .id("sidebar-commentary-back")
                            .p_1()
                            .rounded_md()
                            .cursor_pointer()
                            .child(Icon::new(gpui_kit::assets::IconName::ArrowLeft).xsmall())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.close_commentary_module(cx)),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(module_title),
                    ),
            )
            .child(div().flex_1().min_h_0().child(tree))
            .into_any_element()
    }

    /// Drill-down тега: назад, точка-переключатель цвета, имя
    /// (редактируемое, Enter — сохранить), удаление; стихи тега.
    fn render_tag_verses(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut list = v_flex()
            .id("sidebar-tag-verses")
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .p_1()
            .gap(px(1.));
        if self.tag_verses.is_empty() {
            list = list.child(
                div()
                    .p_2()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.0)))
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::tr_static("С этим тегом пока нет стихов.")),
            );
        }
        for reference in &self.tag_verses {
            let reference = *reference;
            let range = reference
                .end_verse
                .filter(|end| *end != reference.verse)
                .map_or_else(String::new, |end| format!("–{end}"));
            let label = format!(
                "{} {}:{}{}",
                self.book_label(reference.book, cx),
                reference.chapter,
                reference.verse,
                range
            );
            list = list.child(
                div()
                    .id(ElementId::Name(
                        format!(
                            "sidebar-tag-verse-{}-{}-{}",
                            reference.book.0, reference.chapter, reference.verse
                        )
                        .into(),
                    ))
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py(px(2.))
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.0)))
                    .text_color(cx.theme().foreground)
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        // Теги модуль-независимы: открываем место в модуле,
                        // который сейчас в чтении (иначе — перевод по умолчанию).
                        let Some(module) = Self::preferred_bible_module(cx) else {
                            return;
                        };
                        navigation::request_open_book(
                            cx,
                            navigation::OpenBook::at(
                                module,
                                reference.book,
                                reference.chapter,
                                reference.verse,
                            ),
                        );
                    })),
            );
        }

        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(
                h_flex()
                    .w_full()
                    .p_1()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .id("sidebar-tag-back")
                            .p_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                            .child(
                                Icon::new(gpui_kit::assets::IconName::ArrowLeft)
                                    .xsmall()
                                    .text_color(cx.theme().foreground),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_tag(cx);
                            })),
                    )
                    .child(
                        div()
                            .w(px(72.))
                            .child(ColorSelect::new(&self.tag_color).xsmall().w_full()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&self.tag_rename_input).small()),
                    )
                    .child(
                        div()
                            .id("sidebar-tag-delete")
                            .p_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(cx.theme().danger.opacity(0.15)))
                            .child(
                                Icon::new(gpui_kit::assets::IconName::Trash)
                                    .xsmall()
                                    .text_color(cx.theme().danger),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_delete_open_tag(window, cx);
                            })),
                    ),
            )
            .child(list.overflow_y_scrollbar())
            .into_any_element()
    }

    /// Список заметок хранилища: действия создания сверху, затем реальные
    /// папки (алфавитно), затем Markdown-файлы.
    fn create_folder(&mut self, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else { return };
        match shell::notes::create_untitled_folder(&index, crate::i18n::tr_static("Новая папка"))
        {
            Ok(()) => self.reload_notes(cx),
            Err(error) => log::error!("create folder: {error:#}"),
        }
    }
    fn render_notes(&self, cx: &mut Context<Self>) -> AnyElement {
        if notes_index(cx).is_none() {
            return v_flex()
                .w_full()
                .h_full()
                .p_3()
                .child(
                    div()
                        .text_size(px(crate::ui_scale::left_font_size(cx, 14.0)))
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::i18n::tr_static(
                            "Заметки отключены: укажите папку заметок в настройках.",
                        )),
                )
                .into_any_element();
        }
        let folders = self.note_folders.clone();
        let tree = Tree::new(&self.notes_tree, move |index, entry, _, _, cx| {
            let id = entry.item().id.to_string();
            let label = entry.item().label.clone();
            let depth = entry.depth();
            let is_folder = id.starts_with("folder:");
            let is_note = id.starts_with("note:");
            let is_empty = id.starts_with("empty:");
            let mut row = h_flex()
                .id(("note-tree-row", index))
                .w_full()
                .h(px(26.))
                .min_w_0()
                .pl(px(4. + depth as f32 * 14.))
                .pr_1()
                .gap_1()
                .items_center()
                .cursor_pointer()
                .child(
                    div()
                        .w(px(14.))
                        .flex_shrink_0()
                        .children(is_folder.then(|| {
                            Icon::new(if entry.is_expanded() {
                                gpui_kit::assets::IconName::ChevronDown
                            } else {
                                gpui_kit::assets::IconName::ChevronRight
                            })
                            .xsmall()
                        })),
                )
                .child(tree_icon(is_folder, gpui_kit::assets::IconName::Folder, cx))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(crate::ui_scale::left_font_size(cx, 13.0)))
                        .text_color(if is_empty {
                            cx.theme().muted_foreground
                        } else {
                            cx.theme().foreground
                        })
                        .child(label.clone()),
                );
            if is_folder {
                let target = id.trim_start_matches("folder:").to_owned();
                row = row
                    .drag_over::<NoteDrag>(|row, _, _, cx| row.bg(cx.theme().tokens.drop_target))
                    .on_drop(move |note: &NoteDrag, _, cx| {
                        let Some(notes) = shell::notes::current(app_services(cx)) else {
                            return;
                        };
                        match shell::notes::move_note(&notes, &note.relpath, &target) {
                            Ok(note) => navigation::request_open_note(cx, note.relpath),
                            Err(error) => log::error!("move note by drag: {error:#}"),
                        }
                    });
            } else if is_note {
                let relpath = id.trim_start_matches("note:").to_owned();
                let drag = NoteDrag {
                    relpath: relpath.clone(),
                    title: label.to_string(),
                };
                row = row
                    .on_drag(drag, |note, _, _, cx| {
                        cx.new(|_| NoteDragPreview(note.clone()))
                    })
                    .on_click(move |_, _, cx| {
                        navigation::request_open_note(cx, relpath.clone());
                    });
            }
            ListItem::new(("note-tree-item", index)).child(row)
        })
        .context_menu(move |_, entry, mut menu, _, _| {
            let id = entry.item().id.to_string();
            if !id.starts_with("note:") {
                return menu;
            }
            let relpath = id.trim_start_matches("note:").to_owned();
            let folders = folders.clone();
            menu = menu.scrollable(true);
            let root_note = relpath.clone();
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Перенести в корень")).on_click(
                    move |_, _, cx| {
                        let Some(notes) = shell::notes::current(app_services(cx)) else {
                            return;
                        };
                        if let Err(error) = shell::notes::move_note(&notes, &root_note, "") {
                            log::error!("move note to root: {error:#}");
                        }
                    },
                ),
            );
            if !folders.is_empty() {
                menu = menu.separator();
            }
            for folder in &folders {
                let note = relpath.clone();
                let target = folder.relpath.clone();
                menu = menu.item(
                    crate::mobile::menu_item(crate::i18n::message(
                        "Перенести в {}",
                        &folder.relpath,
                    ))
                    .on_click(move |_, _, cx| {
                        let Some(notes) = shell::notes::current(app_services(cx)) else {
                            return;
                        };
                        if let Err(error) = shell::notes::move_note(&notes, &note, &target) {
                            log::error!("move note from menu: {error:#}");
                        }
                    }),
                );
            }
            menu = menu.separator();
            let note_to_delete = relpath.clone();
            menu = menu.item(
                crate::mobile::menu_item(crate::i18n::tr_static("Удалить заметку…")).on_click(
                    move |_, window, cx| {
                        let receiver = window.prompt(
                            PromptLevel::Critical,
                            crate::i18n::tr_static("Удалить заметку?"),
                            Some(crate::i18n::tr_static("Эту операцию нельзя отменить")),
                            &[
                                PromptButton::new(crate::i18n::tr_static("Удалить")),
                                PromptButton::cancel(crate::i18n::tr_static("Отмена")),
                            ],
                            cx,
                        );
                        let relpath = note_to_delete.clone();
                        cx.spawn(async move |cx| {
                            if receiver.await != Ok(0) {
                                return;
                            }
                            cx.update(|cx| {
                                let Some(notes) = shell::notes::current(app_services(cx)) else {
                                    return;
                                };
                                if let Err(error) = shell::notes::delete_note(&notes, &relpath) {
                                    log::error!("delete note: {error:#}");
                                }
                            });
                        })
                        .detach();
                    },
                ),
            );
            menu
        });
        let explorer: AnyElement = if self.notes_list.is_empty() && self.note_folders.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .p_2()
                .text_size(px(crate::ui_scale::left_font_size(cx, 13.0)))
                .text_color(cx.theme().muted_foreground)
                .child(crate::i18n::tr_static(
                    "Заметок пока нет — создайте первую выше.",
                ))
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(tree)
                .into_any_element()
        };
        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .py_1()
                    .child(
                        Button::new("sidebar-note-create")
                            .xsmall()
                            .flex_1()
                            .when(crate::mobile::is_mobile_layout(), |b| {
                                b.primary().h(px(48.))
                            })
                            .label(crate::i18n::tr_static("+ Заметка"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let Some(index) = notes_index(cx) else { return };
                                match shell::notes::create_untitled_note(
                                    &index,
                                    crate::i18n::tr_static("Новая заметка"),
                                ) {
                                    Ok(doc) => {
                                        this.reload_notes(cx);
                                        navigation::request_open_note(cx, doc.relpath);
                                    }
                                    Err(error) => log::error!("create note: {error:#}"),
                                }
                            })),
                    )
                    .when(crate::mobile::is_mobile_layout(), |row| {
                        row.child(
                            Button::new("notes-more")
                                .h(px(48.))
                                .label(crate::mobile::text("Ещё", "More"))
                                .dropdown_menu({
                                    let weak = cx.weak_entity();
                                    move |menu, _, _| {
                                        let weak = weak.clone();
                                        menu.item(
                                            crate::mobile::menu_item(crate::i18n::tr_static(
                                                "+ Из шаблона",
                                            ))
                                            .on_click(|_, window, cx| {
                                                crate::note_templates::open(window, cx)
                                            }),
                                        )
                                        .item(
                                            crate::mobile::menu_item(crate::i18n::tr_static(
                                                "+ Папка",
                                            ))
                                            .on_click(move |_, _, cx| {
                                                let _ = weak
                                                    .update(cx, |this, cx| this.create_folder(cx));
                                            }),
                                        )
                                    }
                                }),
                        )
                    })
                    .when(!crate::mobile::is_mobile_layout(), |row| {
                        row.child(
                            Button::new("sidebar-note-template")
                                .xsmall()
                                .flex_1()
                                .label(crate::i18n::tr_static("+ Из шаблона"))
                                .on_click(|_, window, cx| crate::note_templates::open(window, cx)),
                        )
                        .child(
                            Button::new("sidebar-folder-create")
                                .xsmall()
                                .flex_1()
                                .label(crate::i18n::tr_static("+ Папка"))
                                .on_click(cx.listener(|this, _, _, cx| this.create_folder(cx))),
                        )
                    }),
            )
            .child(explorer)
            .into_any_element()
    }

    fn open_change(
        &mut self,
        row: &shell::services::Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        use shell::services::ChangeTarget::*;
        let services = app_services(cx);
        let Some(target) = services
            .history()
            .ok_or_else(|| anyhow::anyhow!("no history"))?
            .change_target(row)?
        else {
            anyhow::bail!("missing history target");
        };
        match target {
            Passage {
                module,
                reference,
                word,
                comment,
            } => {
                let module = module
                    .map(ModuleId)
                    .or_else(|| Self::preferred_bible_module(cx))
                    .ok_or_else(|| anyhow::anyhow!("no translation"))?;
                let (book, chapter, verse) = (reference.book, reference.chapter, reference.verse);
                anyhow::ensure!(
                    services
                        .verse_numbers_of(&module, book, chapter)
                        .contains(&verse),
                    "verse unavailable"
                );
                let focus = comment.map(|id| {
                    let entry = services
                        .books_of(&module)
                        .into_iter()
                        .find(|b| b.book_number == book.0);
                    let short = self.book_label(book, cx);
                    navigation::FocusComment {
                        verse: navigation::VerseActivated {
                            module: module.clone(),
                            book,
                            chapter,
                            verse,
                            book_title: entry.map(|b| b.long_name).unwrap_or_else(|| short.clone()),
                            book_short: short,
                        },
                        word,
                        id,
                    }
                });
                let mut request = navigation::OpenBook::at(module, book, chapter, verse);
                request.highlight_word = word;
                if crate::mobile::is_mobile_layout() {
                    navigation::sidebar_closed(cx);
                }
                navigation::request_open_book(cx, request);
                if let Some(focus) = focus {
                    navigation::focus_comment(cx, focus);
                }
            }
            Note(path) => {
                let vault = notes_index(cx).ok_or_else(|| anyhow::anyhow!("notes unavailable"))?;
                anyhow::ensure!(
                    shell::notes::absolute_path(&vault, &path).is_file(),
                    "missing note"
                );
                if crate::mobile::is_mobile_layout() {
                    navigation::sidebar_closed(cx);
                }
                navigation::request_open_note(cx, path);
            }
            Tag(id) => {
                self.reload_tags(cx);
                let tag = self
                    .tags
                    .iter()
                    .find(|tag| tag.id == id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("missing tag"))?;
                self.open_tag_drilldown(tag, window, cx);
                self.show_section(Section::Tags, cx);
            }
            Question(id) => {
                self.questions.update(cx, |questions, cx| {
                    questions.open_from_history(&id, window, cx)
                })?;
                self.show_section(Section::Questions, cx);
            }
            Chain { id, node } => {
                anyhow::ensure!(
                    self.chains
                        .update(cx, |chains, cx| chains.open_from_history(&id, node, cx)),
                    "chain unavailable"
                );
                self.show_section(Section::Chains, cx);
            }
        }
        Ok(())
    }

    fn change_title(&mut self, row: &shell::services::Change, cx: &App) -> String {
        let english = crate::i18n::is_english(cx);
        let address = row
            .address
            .map(|(b, c, v)| format!("{} {c}:{v}", self.book_label(BookNumber(b), cx)));
        let name = match row.entity.as_str() {
            "tags" => ("Тег", "Tag"),
            "verse_tags" => ("Тег стиха", "Verse tag"),
            "verse_comments" => ("Комментарий", "Comment"),
            "annotations" => ("Оформление", "Formatting"),
            "study_questions" => ("Вопрос", "Question"),
            "chains" => ("Цепочка", "Chain"),
            "notes" => ("Заметка", "Note"),
            _ => ("Звено цепочки", "Chain node"),
        };
        let name = if english { name.1 } else { name.0 };
        if row.archived {
            let archive = if english { "Archive" } else { "Архив" };
            let label = address.unwrap_or_else(|| row.detail.clone());
            return format!("{archive} · {name} · {label}");
        }
        if let Some(module) = &row.module {
            let address = address.unwrap_or_default();
            if let Some(index) = row.word_index {
                let word = self
                    .change_words
                    .entry(row.key.clone())
                    .or_insert_with(|| app_services(cx).history_word(row))
                    .as_ref()
                    .map(|w| format!("«{w}»"))
                    .unwrap_or_else(|| {
                        if english {
                            "Word".into()
                        } else {
                            "Слово".into()
                        }
                    });
                return format!("{word} · {address} · №{} · {module}", index + 1);
            }
            return format!("{name} · {address} · {module}");
        }
        let label = address
            .map(|a| format!("{name} · {a}"))
            .unwrap_or_else(|| name.to_owned());
        format!("{label} · {}", row.detail)
    }

    fn change_pager(
        &self,
        inside: bool,
        has_newer: bool,
        older: Option<i64>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !has_newer && older.is_none() {
            return None;
        }
        let mut controls = h_flex().gap_2().p_1();
        for (label, cursor) in has_newer
            .then_some(("Новее", None))
            .into_iter()
            .chain(older.map(|id| ("Ранее", Some(id))))
        {
            let id = SharedString::from(format!("activity-{inside}-{label}"));
            controls = controls.child(
                Button::new(id)
                    .small()
                    .label(crate::i18n::tr(cx, label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let pages = if inside {
                            let Some((_, pages)) = &mut this.expanded_change else {
                                return;
                            };
                            pages
                        } else {
                            this.expanded_change = None;
                            &mut this.change_pages
                        };
                        if let Some(id) = cursor {
                            pages.push(id);
                        } else {
                            pages.pop();
                        }
                        cx.notify();
                    })),
            );
        }
        Some(controls)
    }

    fn change_details(&self, key: &str, pages: &[i64], cx: &Context<Self>) -> AnyElement {
        let before = pages.last().copied().unwrap_or(i64::MAX);
        let english = crate::i18n::is_english(cx);
        let Some(mut rows) = app_services(cx)
            .history()
            .and_then(|db| db.item_changes_before(key, before).ok())
        else {
            return div()
                .child(if english {
                    "History unavailable"
                } else {
                    "История недоступна"
                })
                .into_any_element();
        };
        let more = rows.len() > 50;
        rows.truncate(50);
        let last = rows.last().map(|r| r.id).unwrap_or_default();
        let details = v_flex().pl_3().pb_2().gap_1().children(self.change_pager(
            true,
            !pages.is_empty(),
            more.then_some(last),
            cx,
        ));
        let mut events = v_flex()
            .id(("activity-events", last as usize))
            .w_full()
            .max_h(px(280.))
            .gap_2();
        for row in rows {
            let mut item = v_flex()
                .w_full()
                .flex_shrink_0()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(row.time.clone()),
                )
                .child(div().text_sm().child(change_summary(&row, english)));
            if row.entity != "annotations" {
                item = item.child(div().text_sm().child(row.detail));
            }
            events = events.child(item);
        }
        details
            .child(events.overflow_y_scrollbar())
            .into_any_element()
    }

    fn render_changes(&mut self, cx: &Context<Self>) -> AnyElement {
        let before = self.change_pages.last().copied().unwrap_or(i64::MAX);
        let english = crate::i18n::is_english(cx);
        let Some(mut rows) = app_services(cx)
            .history()
            .and_then(|db| db.change_groups_before(before).ok())
        else {
            return div()
                .p_3()
                .child(if english {
                    "History unavailable"
                } else {
                    "История недоступна"
                })
                .into_any_element();
        };
        let more = rows.len() > 50;
        rows.truncate(50);
        let last = rows.last().map(|r| r.id).unwrap_or_default();
        let controls = self.change_pager(
            false,
            !self.change_pages.is_empty(),
            more.then_some(last),
            cx,
        );
        let mut list = v_flex()
            .id(("activity", self.change_pages.len()))
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2();
        if rows.is_empty() {
            list = list.child(crate::i18n::tr(cx, "Изменений пока нет"));
        }
        // Avoid opening the verse database again on every hover or expansion.
        let visible: HashSet<_> = rows.iter().map(|r| r.key.as_str()).collect();
        self.change_words
            .retain(|key, _| visible.contains(key.as_str()));
        for row in rows {
            let title = self.change_title(&row, cx);
            let expanded = self
                .expanded_change
                .as_ref()
                .filter(|(key, _)| key == &row.key);
            let key = row.key.clone();
            let icon = if expanded.is_some() {
                gpui_kit::assets::IconName::ChevronDown
            } else {
                gpui_kit::assets::IconName::ChevronRight
            };
            let header = h_flex()
                .id(("activity-group", row.id as usize))
                .w_full()
                .gap_1()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                .child(Icon::new(icon).small())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().truncate().child(title))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .truncate()
                                .child(format!(
                                    "{} · {}",
                                    if crate::mobile::is_mobile_layout()
                                        && row.time.starts_with(
                                            &chrono::Local::now().format("%Y-%m-%d").to_string()
                                        )
                                    {
                                        format!(
                                            "{}, {}",
                                            crate::mobile::text("Сегодня", "Today"),
                                            row.time.get(11..16).unwrap_or_default()
                                        )
                                    } else {
                                        row.time.clone()
                                    },
                                    change_summary(&row, english)
                                )),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .text_xs()
                        .px_2()
                        .py_1()
                        .child(row.total.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.expanded_change = if this
                        .expanded_change
                        .as_ref()
                        .is_some_and(|(active, _)| active == &key)
                    {
                        None
                    } else {
                        Some((key.clone(), Vec::new()))
                    };
                    cx.notify();
                }));
            let mut line = h_flex()
                .w_full()
                .gap_1()
                .child(div().flex_1().min_w_0().child(header));
            let failed = self.change_error == Some(row.id);
            if row.has_destination() {
                let label = crate::i18n::tr(cx, "Перейти к элементу");
                line = line.child(
                    Button::new(("activity-open", row.id as usize))
                        .ghost()
                        .small()
                        .flex_shrink_0()
                        .when(crate::mobile::is_mobile_layout(), |button| {
                            button
                                .h(px(48.))
                                .label(crate::mobile::text("Открыть", "Open"))
                        })
                        .when(!crate::mobile::is_mobile_layout(), |b| {
                            b.icon(gpui_kit::assets::IconName::ArrowRight)
                        })
                        .accessibility_label(label.clone())
                        .when(!crate::mobile::is_mobile_layout(), |button| {
                            button.tooltip(label)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.change_error = None;
                            if let Err(error) = this.open_change(&row, window, cx) {
                                log::warn!("open history item: {error:#}");
                                this.change_error = Some(row.id);
                            }
                            cx.notify();
                        })),
                );
            }
            let mut group = v_flex()
                .w_full()
                .flex_shrink_0()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(line)
                .children(failed.then(|| {
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(crate::i18n::tr(cx, "Не удалось открыть элемент"))
                }));
            if let Some((key, pages)) = expanded {
                group = group.child(self.change_details(key, pages, cx));
            }
            list = list.child(group);
        }
        v_flex()
            .size_full()
            .min_h_0()
            .children(controls)
            .child(list.overflow_y_scrollbar())
            .into_any_element()
    }

    fn render_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.section {
            Section::Search => self.search.clone().into_any_element(),
            Section::ReadingPlan => self.reading_plan.clone().into_any_element(),
            Section::Dictionaries => self.dictionaries.clone().into_any_element(),
            Section::Notes => self.render_notes(cx),
            Section::Comments => self.render_comments(cx),
            Section::Chains => self.chains.clone().into_any_element(),
            Section::Questions => self.questions.clone().into_any_element(),
            Section::Changes => self.render_changes(cx),
            Section::Tags => match &self.open_tag {
                Some(_) => self.render_tag_verses(cx),
                None => self.render_tags(cx),
            },
        }
    }
}

impl Render for SidebarView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::assets::IconName;
        let mobile = crate::mobile::is_mobile_layout();
        let collapsed = if mobile { true } else { self.collapsed };
        let rail_background = cx.theme().sidebar;
        let rail_foreground = cx.theme().sidebar_foreground;
        let menu = [
            Section::Search,
            Section::ReadingPlan,
            Section::Dictionaries,
            Section::Notes,
            Section::Comments,
            Section::Tags,
            Section::Chains,
            Section::Questions,
            Section::Changes,
        ];
        if mobile {
            let selected = self.section;
            let weak = cx.weak_entity();
            let labels = menu.map(|item| (item, item.label(cx).to_string()));
            let selector = Button::new("mobile-sidebar-section-menu")
                .w(px(if selected == Section::Changes {
                    222.
                } else {
                    148.
                }))
                .small()
                .h(px(crate::design::TOUCH_TARGET))
                .px_2()
                .justify_between()
                .icon(IconName::ChevronDown)
                .label(selected.label(cx))
                .dropdown_menu(move |mut popup, _, _| {
                    for (section, label) in labels.iter().cloned() {
                        if matches!(section, Section::Notes | Section::Chains) {
                            popup = popup.separator();
                        }
                        let weak = weak.clone();
                        popup = popup.item(
                            crate::mobile::menu_item(label)
                                .checked(selected == section)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |sidebar, cx| {
                                        sidebar.show_section(section, cx)
                                    });
                                }),
                        );
                    }
                    popup
                });
            let content = self.render_content(cx);
            return v_flex()
                .size_full()
                .min_h_0()
                .bg(cx.theme().background)
                .child(
                    div()
                        .p_1()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(selector),
                )
                .child(div().flex_1().min_h_0().child(content))
                .into_any_element();
        }
        let icon_size = crate::ui_scale::icon_size(cx);
        let rail_button =
            |id: &'static str, icon, label: SharedString, show_label: bool, inverted: bool| {
                let tooltip = label.clone();
                h_flex()
                    .id(id)
                    .w_full()
                    .h(px(42.))
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rail_foreground)
                    // Hover is intentionally a full colour inversion, not a
                    // subtle translucent wash: it remains visible in low-contrast
                    // grey themes and to peripheral vision. When a section is
                    // open, its button keeps this exact inverted state.
                    .when(inverted, |button| {
                        button.bg(rail_foreground).text_color(rail_background)
                    })
                    .hover(move |style| style.bg(rail_foreground).text_color(rail_background))
                    .when(!crate::mobile::is_mobile_layout(), |item| {
                        item.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                                .build(window, cx)
                        })
                    })
                    .child(
                        h_flex()
                            .w(px(42.))
                            .flex_shrink_0()
                            .justify_center()
                            .child(Icon::new(icon).size(icon_size)),
                    )
                    .children(show_label.then(|| div().child(label)))
            };
        let rail = v_flex()
            .h_full()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .w(px(if collapsed { 50. } else { 190. }))
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .children(menu.into_iter().map(|item| {
                rail_button(
                    item.as_settings(),
                    item.icon(),
                    item.label(cx),
                    !collapsed,
                    self.content_visible && self.section == item,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.select_section(item, cx)))
            }))
            .child(div().flex_1())
            .child(
                rail_button(
                    "toggle-sidebar-labels",
                    if collapsed {
                        IconName::PanelLeftOpen
                    } else {
                        IconName::PanelLeftClose
                    },
                    crate::i18n::tr(
                        cx,
                        if collapsed {
                            "Развернуть меню"
                        } else {
                            "Свернуть меню"
                        },
                    ),
                    false,
                    false,
                )
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_collapsed(cx))),
            )
            .child(
                rail_button(
                    "toggle-sidebar-content",
                    IconName::PanelLeft,
                    crate::i18n::tr(cx, "Показать или скрыть содержимое"),
                    false,
                    false,
                )
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_content(cx))),
            )
            .children((!mobile).then(|| {
                rail_button(
                    "open-settings",
                    IconName::Settings,
                    crate::i18n::tr(cx, "Настройки"),
                    !collapsed,
                    false,
                )
                .on_click(|_, _, cx| crate::settings::open_settings_window(cx))
            }));
        let section = self.section;
        let content = self.render_content(cx);
        let mut layout = h_flex()
            .h_full()
            .when(mobile, |layout| layout.w_full())
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeSidebar>, _, cx| {
                    let drag = event.drag(cx);
                    let current_x = event.event.position.x;
                    let Some(previous_x) = drag.previous_x.replace(Some(current_x)) else {
                        // The handle's drag-start offset and DragMoveEvent use
                        // different coordinate spaces. Treat the first
                        // absolute move as the origin instead of resizing.
                        return;
                    };
                    let width = (this.content_width + current_x - previous_x).max(px(120.));
                    if this.content_width != width {
                        this.content_width = width;
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(|this, _: &ResizeSidebar, _, cx| {
                let width = this.content_width / px(1.);
                if let Err(error) = shell::settings::update(app_services(cx), |settings| {
                    settings.sidebar_content_width = width;
                }) {
                    log::error!("save sidebar content width: {error:#}");
                }
            }))
            .child(rail);
        if self.content_visible {
            let resize = ResizeSidebar {
                previous_x: Rc::new(Cell::new(None)),
            };
            layout = layout.child(
                div()
                    .relative()
                    .when(!mobile, |content| content.w(self.content_width))
                    .when(mobile, |content| content.flex_1().min_w_0())
                    .flex_shrink_0()
                    .h_full()
                    .min_h_0()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .on_scroll(|event: &ScrollEvent, _, cx| {
                        if !event.modifiers.secondary(cx) {
                            return;
                        }
                        let delta = event.delta.pixel_delta(px(16.)).y;
                        if delta.abs() < px(12.) {
                            return;
                        }
                        let step = if delta > px(0.) { 1.0 } else { -1.0 };
                        let current = app_services(cx).settings().left_panel_font_size;
                        if crate::settings::SettingsPanel::persist_settings(cx, |settings| {
                            settings.left_panel_font_size = (current + step).clamp(10.0, 32.0);
                        }) {
                            navigation::notify_settings_changed(cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(content)
                    .child(
                        resize_handle("sidebar-content-resize", Axis::Horizontal)
                            .inside(HandleEdge::Trailing)
                            .on_drag(resize, |drag, _, _, cx| cx.new(|_| drag.clone())),
                    )
                    .context_menu(move |menu, _, _| match section {
                        Section::Notes => menu.item(
                            crate::mobile::menu_item(crate::i18n::tr_static(
                                "Создать новую заметку",
                            ))
                            .on_click(|_, _, cx| {
                                let Some(index) = shell::notes::current(app_services(cx)) else {
                                    return;
                                };
                                match shell::notes::create_untitled_note(
                                    &index,
                                    crate::i18n::tr_static("Новая заметка"),
                                ) {
                                    Ok(note) => navigation::request_open_note(cx, note.relpath),
                                    Err(error) => log::error!("create note: {error:#}"),
                                }
                            }),
                        ),
                        Section::Tags => menu.item(
                            crate::mobile::menu_item(crate::i18n::tr_static("Создать новый тег"))
                                .on_click(|_, _, cx| {
                                    if let Err(error) = shell::tags::create_tag(
                                        app_services(cx),
                                        crate::i18n::tr_static("Новый тег"),
                                        "green",
                                    ) {
                                        log::error!("create tag: {error:#}");
                                    } else {
                                        navigation::notify_tags_changed(cx);
                                    }
                                }),
                        ),
                        Section::Chains => menu.item(
                            crate::mobile::menu_item(crate::i18n::tr_static(
                                "Создать новую цепочку",
                            ))
                            .on_click(|_, _, cx| {
                                match shell::chains::create_chain(
                                    app_services(cx),
                                    crate::i18n::tr_static("Новая цепочка"),
                                ) {
                                    Ok(chain) => {
                                        navigation::notify_chains_changed(cx);
                                        navigation::request_open_chain(cx, Some(chain.id));
                                    }
                                    Err(error) => log::error!("create chain: {error:#}"),
                                }
                            }),
                        ),
                        _ => menu,
                    }),
            );
        }
        let font_family = crate::ui_scale::left_font_family(cx);
        layout
            .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
            .when(!font_family.is_empty(), |root| {
                root.font_family(font_family)
            })
            .into_any_element()
    }
}

fn tree_icon(is_book: bool, parent: gpui_kit::assets::IconName, cx: &App) -> impl IntoElement {
    Icon::new(if is_book {
        parent
    } else {
        gpui_kit::assets::IconName::FileText
    })
    .xsmall()
    .text_color(if is_book {
        cx.theme().accent
    } else {
        cx.theme().muted_foreground
    })
}
fn section_actions(cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap_1()
        .p_2()
        .border_b_1()
        .border_color(cx.theme().border)
}
