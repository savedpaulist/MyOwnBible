//! Панель «Заметки» (architecture.md §6.3.4, этап 8).
//!
//! Слева — список заметок хранилища + создание новой; справа — открытая
//! заметка в двух режимах: Edit (component::input::Editor, line numbers,
//! многострочный) и Preview (TextView::markdown). Источник истины — файл:
//! сохранение debounce 500 мс после правки; внешнее изменение (watcher
//! notes_core, например правка в Obsidian) — чистый буфер перезагружается
//! молча, «грязный» получает баннер конфликта «[перезагрузить] [оставить
//! мои]» (решение №6 архдокумента: никаких слияний).
//!
//! События индекса передаются в UI через асинхронный канал.

use crate::note_events::{NoteHost, NoteMode, VaultListener, notes_index};
use shell::note_buffer::Buffer;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use shell::notes::{IndexEvent, LinkHit, LinkSourceRef};

/// Режим открытой заметки (переключатель в шапке).
/// Открытая заметка: буфер редактора + признаки состояния.
struct OpenNote {
    relpath: String,
    title: String,
    editor: Entity<EditorState>,
    mode: NoteMode,
    buffer: Buffer,
    backlinks: Vec<LinkHit>,
    /// Подписка на правки буфера; живёт ровно столько, сколько заметка.
    _editor_sub: Subscription,
}

pub struct NotesPanel {
    focus_handle: FocusHandle,
    /// Список хранилища (relpath + заголовок); обновляется по событиям.
    list: Vec<shell::notes::NoteSummary>,
    new_note_input: Entity<InputState>,
    open: Option<OpenNote>,
    error: Option<String>,
    /// События индекса с потока наблюдателя.
    /// Живёт весь срок панели: переподписка на другой индекс (смена
    /// notes_dir в настройках) использует ту же очередь.
    vault: VaultListener,
    _save_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl NotesPanel {
    pub const NAME: &'static str = "notes";

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new_note_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Папка/Название новой заметки"))
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &new_note_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let name = input.read(cx).value().to_string();
                    this.create_note(name, window, cx);
                }
            },
        ));

        // Хранилище заметок переинициализировано из настроек —
        // переподписаться на новый индекс.
        let (subscription, vault) =
            crate::note_events::listen(window, cx, Self::on_settings_changed, Self::on_index_event);
        subscriptions.push(subscription);

        let mut this = Self {
            focus_handle: cx.focus_handle(),
            list: Vec::new(),
            new_note_input,
            open: None,
            error: None,
            vault,
            _save_task: None,
            _subscriptions: subscriptions,
        };
        this.reload_list(cx);
        this
    }

    fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.vault.refresh(cx) {
            self.open = None;
        }
        self.reload_list(cx);
    }

    fn reload_list(&mut self, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else {
            self.list = Vec::new();
            return;
        };
        match shell::notes::list_notes(&index) {
            Ok(list) => self.list = list,
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    /// Сохранить открытую заметку, если «грязная» (перед переключением).
    fn save_if_dirty(&mut self, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|open| open.buffer.dirty) {
            self.save_now(false, cx);
        }
    }

    /// Открыть заметку из списка.
    fn open_note(&mut self, relpath: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .open
            .as_ref()
            .is_some_and(|open| open.relpath == relpath)
        {
            return;
        }
        self.save_if_dirty(cx);
        let Some(index) = notes_index(cx) else {
            return;
        };
        match shell::notes::open_note(&index, relpath) {
            Ok(doc) => {
                let editor = cx.new(|cx| EditorState::new(window, cx).language("markdown"));
                editor.update(cx, |editor, cx| {
                    editor.set_value(doc.body.clone(), window, cx);
                });
                // Правки буфера: «грязный» + debounce-запись (500 мс, §6.3.4).
                let editor_sub = cx.subscribe(&editor, |this, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        if let Some(open) = &mut this.open {
                            open.buffer.dirty = true;
                        }
                        this.schedule_save(cx);
                    }
                });
                let backlinks =
                    shell::notes::note_backlinks(&index, &doc.relpath).unwrap_or_default();
                self.open = Some(OpenNote {
                    relpath: doc.relpath,
                    title: doc.title,
                    editor,
                    mode: NoteMode::Edit,
                    buffer: Buffer::new(doc.body),
                    backlinks,
                    _editor_sub: editor_sub,
                });
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    /// Создать заметку и открыть её.
    fn create_note(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(index) = notes_index(cx) else {
            return;
        };
        match shell::notes::create_note(&index, &name) {
            Ok(doc) => {
                self.new_note_input.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                });
                self.reload_list(cx);
                self.open_note(&doc.relpath, window, cx);
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    /// Перезагрузить открытую заметку с диска (внешнее изменение, чистый
    /// буфер, либо кнопка «перезагрузить» на баннере конфликта).
    fn reload_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let relpath = open.relpath.clone();
        self.open = None; // форсируем полное переоткрытие
        self.open_note(&relpath, window, cx);
    }

    /// События индекса: обновление списка + реакция открытой заметки.
    fn on_index_event(&mut self, event: IndexEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_list(cx);
        if let Some(open) = &mut self.open
            && open.buffer.should_reload(&event, &open.relpath)
            && let Some(index) = notes_index(cx)
            && let Ok(doc) = shell::notes::open_note(&index, &open.relpath)
        {
            open.title = doc.title;
            open.buffer = Buffer::new(doc.body.clone());
            let editor = open.editor.clone();
            editor.update(cx, |editor, cx| editor.set_value(doc.body, window, cx));
        }
        // Обратные ссылки могли измениться от любой правки хранилища.
        if let Some(open) = &mut self.open {
            if let Some(index) = notes_index(cx) {
                open.backlinks =
                    shell::notes::note_backlinks(&index, &open.relpath).unwrap_or_default();
            }
        }
        cx.notify();
    }

    fn render_note_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut list = v_flex().w_full().gap_1();
        if self.list.is_empty() {
            list = list.child(
                div()
                    .p_2()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                    .text_color(theme.muted_foreground)
                    .child(crate::i18n::tr_static(
                        "Заметок пока нет — создайте первую.",
                    )),
            );
        }
        for (index, summary) in self.list.iter().enumerate() {
            let active = self
                .open
                .as_ref()
                .is_some_and(|open| open.relpath == summary.relpath);
            let relpath = summary.relpath.clone();
            list = list.child(
                div()
                    .id(ElementId::Name(format!("note-{}", summary.relpath).into()))
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(crate::ui_scale::row_background(index, cx))
                    .cursor_pointer()
                    .when(active, |style| style.bg(theme.accent.opacity(0.18)))
                    .when(!active, |style| {
                        style.hover(|style| style.bg(theme.list_hover))
                    })
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                            .text_color(theme.foreground)
                            .child(summary.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                            .text_color(theme.muted_foreground)
                            .child(summary.relpath.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_note(&relpath, window, cx);
                    })),
            );
        }
        v_flex()
            .id("notes-list-scroll")
            .size_full()
            .min_h_0()
            .p_2()
            .child(list)
            .overflow_y_scrollbar()
            .into_any_element()
    }

    fn render_open_note(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(open) = &self.open else {
            return div()
                .size_full()
                .p_4()
                .text_color(theme.muted_foreground)
                .child(crate::i18n::tr_static(
                    "Выберите заметку слева или создайте новую.",
                ))
                .into_any_element();
        };

        // Шапка: имя + переключатель режима + состояние сохранения.
        let header = note_header(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(open.title.clone()),
            open.mode,
            open.buffer.dirty,
            cx,
            |this, cx| {
                if let Some(open) = &mut this.open {
                    open.mode.toggle();
                }
                cx.notify();
            },
        );
        let conflict = open
            .buffer
            .external_conflict
            .then(|| conflict_banner(cx, Self::reload_open));

        let body: AnyElement = match open.mode {
            NoteMode::Edit => v_flex()
                .size_full()
                .child(crate::note_markup::toolbar(&open.editor, &open.relpath, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(Editor::new(&open.editor).h(relative(1.)).bordered(false)),
                )
                .into_any_element(),
            NoteMode::Preview => {
                let markdown = open.editor.read(cx).value().to_string();
                crate::note_markup::preview("note-preview", &markdown, &open.relpath, cx)
                    .into_any_element()
            }
        };

        v_flex()
            .size_full()
            .min_h_0()
            .child(header)
            .when_some(conflict, |this, banner| this.child(banner))
            .child(div().flex_1().min_h_0().child(body))
            .child(backlinks(&open.backlinks, cx, Self::open_note))
            .into_any_element()
    }
}

impl EventEmitter<PanelEvent> for NotesPanel {}

impl Focusable for NotesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for NotesPanel {
    fn panel_name(&self) -> &'static str {
        Self::NAME
    }
}

impl Panel for NotesPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::i18n::tr_static("Заметки")
    }
}

impl Render for NotesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Цвета извлекаем сразу: ссылка на тему держит заимствование cx,
        // а ниже нужны &mut-вызовы (render_note_list / render_open_note).
        let (muted_foreground, border, danger) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.border, theme.danger)
        };
        if notes_index(cx).is_none() {
            let font_family = crate::ui_scale::panel_font_family(cx);
            return v_flex()
                .size_full()
                .p_4()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                .when(!font_family.is_empty(), |root| {
                    root.font_family(font_family)
                })
                .child(
                    div()
                        .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                        .text_color(muted_foreground)
                        .child(crate::i18n::tr_static(
                            "Заметки отключены: укажите notes_dir в settings.json.",
                        )),
                );
        }

        let mut left = v_flex()
            .h_full()
            .w(px(240.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(border)
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .p_2()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.new_note_input)),
                    )
                    .child(
                        Button::new("note-create")
                            .xsmall()
                            .icon(gpui_kit::assets::IconName::Plus)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let name = this.new_note_input.read(cx).value().to_string();
                                this.create_note(name, window, cx);
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.render_note_list(cx)));
        if let Some(error) = &self.error {
            left = left.child(
                div()
                    .p_2()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                    .text_color(danger)
                    .child(crate::i18n::error_message(error)),
            );
        }

        let font_family = crate::ui_scale::panel_font_family(cx);
        h_flex()
            .size_full()
            .min_w_0()
            .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
            .when(!font_family.is_empty(), |root| {
                root.font_family(font_family)
            })
            .child(left)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_open_note(cx)),
            )
    }
}

pub(crate) fn backlinks<T: 'static>(
    hits: &[LinkHit],
    cx: &mut Context<T>,
    open: fn(&mut T, &str, &mut Window, &mut Context<T>),
) -> AnyElement {
    let theme = cx.theme();
    let mut list = v_flex().w_full().gap_1();
    if hits.is_empty() {
        list = list.child(
            div()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                .text_color(theme.muted_foreground)
                .child(crate::i18n::tr_static("Обратных ссылок нет.")),
        );
    }
    for hit in hits {
        let LinkSourceRef::Note { relpath, title, .. } = &hit.source else {
            continue;
        };
        let relpath = relpath.clone();
        let title = title.clone();
        let snippet = hit.snippet.clone();
        list = list.child(
            div()
                .id(ElementId::Name(
                    format!("note-backlink-{}-{}", relpath, hit.byte_start).into(),
                ))
                .w_full()
                .min_w_0()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(theme.list_hover))
                .child(
                    div()
                        .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                        .text_color(theme.muted_foreground)
                        .child(snippet),
                )
                .on_click(cx.listener(move |this, _, window, cx| open(this, &relpath, window, cx))),
        );
    }
    v_flex()
        .w_full()
        .border_t_1()
        .border_color(theme.border)
        .p_2()
        .child(
            div()
                .pb_1()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(crate::i18n::tr_static("Обратные ссылки")),
        )
        .child(list)
        .into_any_element()
}

impl NoteHost for NotesPanel {
    fn active(&mut self) -> Option<(&mut Buffer, &str, &Entity<EditorState>)> {
        let open = self.open.as_mut()?;
        Some((&mut open.buffer, &open.relpath, &open.editor))
    }
    fn error(&mut self) -> &mut Option<String> {
        &mut self.error
    }
    fn timer(&mut self) -> &mut Option<Task<()>> {
        &mut self._save_task
    }
}

pub(crate) fn note_header<T: 'static>(
    title: Div,
    mode: NoteMode,
    dirty: bool,
    cx: &mut Context<T>,
    toggle: fn(&mut T, &mut Context<T>),
) -> Div {
    let theme = cx.theme();
    let status = if dirty {
        crate::i18n::tr_static("не сохранено…")
    } else {
        crate::i18n::tr_static("сохранено")
    };
    h_flex()
        .w_full()
        .flex_wrap()
        .gap_2()
        .items_center()
        .p_2()
        .border_b_1()
        .border_color(theme.border)
        .child(title.flex_auto())
        .child(
            Button::new("note-mode")
                .xsmall()
                .label(mode.label())
                .on_click(cx.listener(move |this, _, _, cx| toggle(this, cx))),
        )
        .child(
            div()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                .text_color(theme.muted_foreground)
                .child(status),
        )
}
pub(crate) fn conflict_banner<T: NoteHost>(
    cx: &mut Context<T>,
    reload: fn(&mut T, &mut Window, &mut Context<T>),
) -> Div {
    let theme = cx.theme();
    h_flex()
        .w_full()
        .flex_wrap()
        .gap_2()
        .items_center()
        .p_2()
        .bg(theme.danger.opacity(0.15))
        .child(
            div()
                .flex_auto()
                .min_w_0()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                .child(crate::i18n::tr_static(
                    "Файл изменён на диске (внешняя правка).",
                )),
        )
        .child(
            Button::new("note-reload")
                .xsmall()
                .label(crate::i18n::tr_static("Перезагрузить"))
                .on_click(cx.listener(move |this, _, window, cx| reload(this, window, cx))),
        )
        .child(
            Button::new("note-keep-mine")
                .xsmall()
                .label(crate::i18n::tr_static("Оставить мои"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some((buffer, _, _)) = this.active() {
                        buffer.external_conflict = false;
                    }
                    this.save_now(true, cx);
                })),
        )
}
