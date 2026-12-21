//! Центральная вкладка заметки (этап 15.2, polish-plan.md): выбранная в
//! менюшке заметка открывается вкладкой в центре, как в форке.
//!
//! Механика перенесена из панели «Заметки» (notes.rs), минус список
//! хранилища (он остался в менюшке): редактор (component::input::Editor,
//! markdown) / предпросмотр (TextView::markdown), debounce-запись 500 мс,
//! внешние изменения файла (watcher notes_core) — чистый буфер
//! перезагружается молча, «грязный» получает баннер конфликта
//! «[перезагрузить] [оставить мои]» (решение №6 архдокумента).
//!
//! События индекса передаются в UI через асинхронный канал.
//!
//! Персистентность (§7.2): payload `NoteTabPayload { relpath }` в
//! layout.json, восстановление — `new_restored` через PanelRegistry.

use crate::note_events::{NoteHost, NoteMode, VaultListener, notes_index};
use shell::note_buffer::Buffer;

use gpui_kit::base::{TextView, TextViewState, v_flex};
use gpui_kit::component::ActiveTheme as _;

use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use shell::notes::{IndexEvent, LinkHit};

use crate::services::app_services;

/// Режим вкладки (переключатель в шапке).
/// Состояние вкладки в payload layout.json (§7.2): путь внутри хранилища
/// заметок — этого достаточно, чтобы перечитать файл при восстановлении.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NoteTabPayload {
    /// Версия схемы payload — мягкое чтение старых записей.
    pub v: u32,
    pub relpath: String,
}

pub struct NoteTab {
    focus_handle: FocusHandle,
    relpath: String,
    title: String,
    editor: Option<Entity<EditorState>>,
    preview_text: Entity<TextViewState>,
    mode: NoteMode,
    buffer: Buffer,
    backlinks: Vec<LinkHit>,
    /// Хранилище заметок отключено (notes_dir не задан) или файла нет.
    error: Option<String>,
    /// События индекса с потока наблюдателя.
    vault: VaultListener,
    _save_task: Option<Task<()>>,
    _editor_sub: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl NoteTab {
    pub const NAME: &'static str = "note";

    /// Открыть заметку хранилища (клик в менюшке, ссылка в статье).
    pub fn open(window: &mut Window, cx: &mut Context<Self>, relpath: String) -> Self {
        let mut this = Self::new(window, cx);
        this.relpath = relpath;
        this.load(window, cx);
        this
    }

    /// Вкладка из payload layout.json (§7.2).
    pub fn new_restored(
        window: &mut Window,
        cx: &mut Context<Self>,
        payload: NoteTabPayload,
    ) -> Self {
        Self::open(window, cx, payload.relpath)
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        // Хранилище заметок переинициализировано из настроек — вкладка
        // из прежнего хранилища закрывается (буфер отбрасывается).
        let (subscription, vault) =
            crate::note_events::listen(window, cx, Self::on_settings_changed, Self::on_index_event);
        subscriptions.push(subscription);

        let preview_text = cx.new(|cx| TextViewState::markdown("", cx).scrollable(true));
        let this = Self {
            focus_handle: cx.focus_handle(),
            relpath: String::new(),
            title: "Заметка".to_string(),
            editor: None,
            preview_text,
            mode: NoteMode::Edit,
            buffer: Buffer::default(),
            backlinks: Vec::new(),
            error: None,
            vault,
            _save_task: None,
            _editor_sub: None,
            _subscriptions: subscriptions,
        };
        this
    }

    pub(crate) fn scroll_from_hotkey(
        &mut self,
        down: bool,
        mode: shell::settings::HotkeyScrollMode,
        cx: &mut Context<Self>,
    ) {
        if self.mode != NoteMode::Preview {
            return;
        }
        let state = self.preview_text.read(cx);
        let height = state.list_state().viewport_bounds().size.height;
        let distance = match mode {
            shell::settings::HotkeyScrollMode::Verse => height / 2.,
            shell::settings::HotkeyScrollMode::Page => height,
        };
        state
            .list_state()
            .scroll_by(if down { distance } else { -distance });
        cx.notify();
    }

    fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.vault.refresh(cx) {
            self.editor = None;
            self.error = Some(
                crate::i18n::tr_static(
                    "Хранилище заметок сменилось — вкладка относится к прежнему.",
                )
                .to_string(),
            );
        }
        cx.notify();
    }

    /// Прочитать файл заметки в редактор (открытие и восстановление —
    /// одним путём).
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else {
            self.error = Some(
                crate::i18n::tr_static("Заметки отключены: укажите notes_dir в настройках.")
                    .to_string(),
            );
            return;
        };
        match shell::notes::open_note(&index, &self.relpath) {
            Ok(doc) => {
                let editor = cx.new(|cx| EditorState::new(window, cx).language("markdown"));
                editor.update(cx, |editor, cx| {
                    editor.set_value(doc.body.clone(), window, cx);
                });
                // Правки буфера: «грязный» + debounce-запись (500 мс, §6.3.4).
                let editor_sub = cx.subscribe(&editor, |this, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        this.buffer.dirty = true;
                        this.schedule_save(cx);
                    }
                });
                self.backlinks =
                    shell::notes::note_backlinks(&index, &doc.relpath).unwrap_or_default();
                self.title = doc.title;
                self.buffer = Buffer::new(doc.body);
                self.editor = Some(editor);
                self._editor_sub = Some(editor_sub);
                self.buffer.dirty = false;
                self.buffer.external_conflict = false;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    /// Перезагрузить заметку с диска (кнопка «перезагрузить» на баннере).
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None; // форсируем полное переоткрытие
        self.load(window, cx);
    }

    /// События индекса: реакция на внешние правки ЭТОЙ заметки.
    fn on_index_event(&mut self, event: IndexEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.should_reload(&event, &self.relpath)
            && let Some(index) = notes_index(cx)
            && let Some(editor) = self.editor.clone()
            && let Ok(doc) = shell::notes::open_note(&index, &self.relpath)
        {
            self.title = doc.title;
            self.buffer = Buffer::new(doc.body.clone());
            editor.update(cx, |editor, cx| editor.set_value(doc.body, window, cx));
        }
        // Обратные ссылки могли измениться от любой правки хранилища.
        if let Some(index) = notes_index(cx) {
            self.backlinks =
                shell::notes::note_backlinks(&index, &self.relpath).unwrap_or_default();
        }
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for NoteTab {}

impl Focusable for NoteTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for NoteTab {
    fn panel_name(&self) -> &'static str {
        Self::NAME
    }

    /// Персистентное состояние вкладки (§7.2): relpath заметки.
    fn dump(&self, _: &App) -> PanelState {
        let payload = NoteTabPayload {
            v: 1,
            relpath: self.relpath.clone(),
        };
        let mut state = PanelState::new(Self::NAME);
        state.info = PanelInfo::panel(serde_json::to_value(payload).unwrap_or_default());
        state
    }

    /// Вкладка закрывается — сохранить «грязный» буфер (та же политика,
    /// что у панели «Заметки» при переключении заметок).
    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.dirty {
            self.save_now(false, cx);
        }
    }
}

impl Panel for NoteTab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }
}

impl Render for NoteTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(error) = &self.error {
            return v_flex().size_full().p_4().child(
                div()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                    .text_color(cx.theme().danger)
                    .child(crate::i18n::error_message(error)),
            );
        }
        let Some(editor) = &self.editor else {
            return v_flex().size_full().p_4().child(
                div()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 14.0)))
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::tr_static("Загрузка…")),
            );
        };

        let theme = cx.theme();
        let header = crate::notes::note_header(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(crate::ui_scale::panel_font_size(cx, 12.0)))
                .text_color(theme.muted_foreground)
                .overflow_hidden()
                .text_ellipsis()
                .child(self.relpath.clone()),
            self.mode,
            self.buffer.dirty,
            cx,
            |this, cx| {
                this.mode.toggle();
                cx.notify();
            },
        );
        let conflict = self
            .buffer
            .external_conflict
            .then(|| crate::notes::conflict_banner(cx, Self::reload));

        let note_typography = app_services(cx).settings();
        let configured_font_family = note_typography.notes_font_family.clone();
        let editor_font_family = if configured_font_family.is_empty() {
            cx.theme().font_family.clone()
        } else {
            configured_font_family.clone().into()
        };
        let font_size = note_typography.notes_font_size.clamp(10.0, 40.0);
        let spacing = crate::ui_scale::line_scale(note_typography.notes_line_scale);
        drop(note_typography);

        let body: AnyElement = match self.mode {
            NoteMode::Edit => v_flex()
                .size_full()
                .child(crate::note_markup::toolbar(editor, &self.relpath, cx))
                .child(
                    div().flex_1().min_h_0().child(
                        Editor::new(editor)
                            .h(relative(1.))
                            .bordered(false)
                            .font_family(editor_font_family)
                            .line_height(relative(1.5 * spacing))
                            .text_size(px(font_size)),
                    ),
                )
                .into_any_element(),
            NoteMode::Preview => {
                let markdown = editor.read(cx).value().to_string();
                let markdown = crate::note_markup::preview_source(&markdown, &self.relpath, cx);
                self.preview_text
                    .update(cx, |state, cx| state.set_text(&markdown, cx));
                crate::article::linked_text_view(TextView::new(&self.preview_text), cx)
                    .text_size(px(font_size))
                    .line_height(crate::ui_scale::line_height(spacing))
                    .scrollable(true)
                    .size_full()
                    .p_3()
                    .into_any_element()
            }
        };

        v_flex()
            .size_full()
            .min_h_0()
            .text_size(px(font_size))
            .when(!configured_font_family.is_empty(), |root| {
                root.font_family(configured_font_family)
            })
            .child(header)
            .when_some(conflict, |this, banner| this.child(banner))
            .child(div().flex_1().min_h_0().child(body))
            .child(crate::notes::backlinks(
                &self.backlinks,
                cx,
                |_, path, _, cx| crate::navigation::request_open_note(cx, path.to_owned()),
            ))
    }
}

impl NoteHost for NoteTab {
    fn active(&mut self) -> Option<(&mut Buffer, &str, &Entity<EditorState>)> {
        Some((&mut self.buffer, &self.relpath, self.editor.as_ref()?))
    }
    fn error(&mut self) -> &mut Option<String> {
        &mut self.error
    }
    fn timer(&mut self) -> &mut Option<Task<()>> {
        &mut self._save_task
    }
}
