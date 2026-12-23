//! One native editor owns Markdown, IME composition, selection and undo.
mod commands;
mod history;
mod live;
use crate::note_events::{NoteHost, VaultListener, notes_index};
use gpui_kit::base::input::{self as native_input, TextDecorationCollection};
use shell::note_buffer::Buffer;

use crate::note_media;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    menu::DropdownMenu as _,
};
use std::{ops::Range, path::PathBuf};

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
    media_sizes: std::collections::BTreeMap<PathBuf, (u32, u32)>,
    styles: Option<TextDecorationCollection>,
    styled: Option<(f32, f32, Hsla, Hsla, bool)>,
    links: Vec<(Range<usize>, String)>,
    source: bool,
    suggestions: commands::Suggestions,
    history: Option<history::History>,
    cursor: Option<Range<usize>>,
    _cursor_sub: Option<Subscription>,
    name: Entity<InputState>,
    renaming: bool,
    message: Option<String>,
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
    pub(crate) fn relpath(&self) -> &str {
        &self.relpath
    }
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

        let name = cx.new(|cx| InputState::new(window, cx));
        subscriptions.push(cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
            if this.renaming && matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.rename(cx);
            }
        }));
        let this = Self {
            focus_handle: cx.focus_handle(),
            relpath: String::new(),
            title: "Заметка".to_string(),
            editor: None,
            name,
            renaming: false,
            message: None,
            media_sizes: Default::default(),
            styles: None,
            styled: None,
            links: vec![],
            source: false,
            suggestions: Default::default(),
            history: None,
            cursor: None,
            _cursor_sub: None,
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
        let Some(editor) = &self.editor else { return };
        let height = editor.read(cx).input_bounds().size.height;
        let distance = match mode {
            shell::settings::HotkeyScrollMode::Verse => height / 2.,
            _ => height,
        };
        let mut offset = editor.read(cx).scroll_offset();
        offset.y += if down { -distance } else { distance };
        editor.update(cx, |field, cx| field.set_scroll_offset(offset, cx));
        cx.notify();
    }

    fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.vault.refresh(cx) {
            self.styled = None;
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
                let editor = cx.new(|cx| {
                    EditorState::new(window, cx)
                        .auto_close(false)
                        .folding(false)
                        .soft_wrap(true)
                        .line_number(!crate::mobile::is_mobile_layout())
                });
                editor.update(cx, |editor, cx| {
                    editor.set_value(doc.body.clone(), window, cx);
                });
                self.media_sizes.clear();
                self.styles = Some(editor.update(cx, |field, cx| {
                    field.create_decorations_collection(vec![], cx)
                }));
                self.styled = None;
                self.history = None;
                self.suggestions.invalidate();
                self._cursor_sub = Some(cx.observe(&editor, |this, editor, cx| {
                    let range = editor.read(cx).selected_range();
                    if this.cursor.as_ref() != Some(&range) {
                        this.cursor = Some(range);
                        cx.notify();
                    }
                }));
                // Правки буфера: «грязный» + debounce-запись (500 мс, §6.3.4).
                let editor_sub = cx.subscribe(&editor, |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                        cx.notify();
                    }
                    if let InputEvent::Change = event {
                        this.styled = None;
                        this.buffer.dirty = true;
                        this.schedule_save(cx);
                        cx.notify();
                    }
                });
                self.backlinks =
                    shell::notes::note_backlinks(&index, &doc.relpath).unwrap_or_default();
                self.title = doc.title;
                self.buffer = Buffer::new(doc.body);
                self.editor = Some(editor);
                self._editor_sub = Some(editor_sub);
                if let Some(editor) = &self.editor
                    && editor.read(cx).value().is_empty()
                {
                    editor.update(cx, |field, cx| field.focus(window, cx));
                }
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
        self.styled = None;
        self.editor = None; // форсируем полное переоткрытие
        self.load(window, cx);
    }

    /// События индекса: реакция на внешние правки ЭТОЙ заметки.
    fn on_index_event(&mut self, event: IndexEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.suggestions.invalidate_notes();
        if self.buffer.should_reload(&event, &self.relpath)
            && let Some(index) = notes_index(cx)
            && let Some(editor) = self.editor.clone()
            && let Ok(doc) = shell::notes::open_note(&index, &self.relpath)
        {
            if editor.read(cx).value().as_ref() != doc.body.as_str() {
                self.styled = None;
                self.history = None;
                editor.update(cx, |editor, cx| {
                    editor.set_value(doc.body.clone(), window, cx)
                });
            }
            self.title = doc.title;
            self.buffer = Buffer::new(doc.body);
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

impl NoteTab {
    fn stem(&self) -> &str {
        let file = self.relpath.rsplit('/').next().unwrap_or_default();
        file.strip_suffix(".md").unwrap_or(file)
    }
    fn rename(&mut self, cx: &mut Context<Self>) {
        self.renaming = false;
        let Some(index) = notes_index(cx) else { return };
        let name = self.name.read(cx).value();
        if name.trim() != self.stem() {
            if self.buffer.dirty || self.buffer.external_conflict {
                self.message = Some("Сначала дождитесь сохранения заметки".into());
            } else {
                match shell::notes::rename_note(&index, &self.relpath, &name) {
                    Ok(doc) => {
                        self.relpath = doc.relpath;
                        self.title = self.stem().to_owned();
                        self.message = None;
                    }
                    Err(e) => self.message = Some(e.to_string()),
                }
            }
        }
        cx.notify();
    }
    fn export(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let title = self.stem().to_string();
        let body = crate::note_markup::preview_source(&editor.read(cx).value(), &self.relpath, cx);
        let filename = format!("{title}.pdf");
        #[cfg(not(target_os = "android"))]
        let picker = cx.prompt_for_new_path(&dir, Some(&filename));
        #[cfg(target_os = "android")]
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("PDF".into()),
        });
        cx.spawn(async move |this, cx| {
            #[cfg(not(target_os = "android"))]
            let path = picker.await.ok().and_then(Result::ok).flatten();
            #[cfg(target_os = "android")]
            let path = picker
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|v| v.first().map(|dir| dir.join(filename)));
            let Some(path) = path else { return };
            let path = if path.extension().is_none() {
                path.with_extension("pdf")
            } else {
                path
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let bytes = crate::note_pdf::render(&title, &body, &dir)?;
                    use std::io::Write;
                    let mut path = path;
                    let base = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    for n in 2.. {
                        if !path.exists() {
                            break;
                        }
                        path.set_file_name(format!("{base} {n}.pdf"));
                    }
                    std::fs::File::create_new(&path)?.write_all(&bytes)?;
                    Ok::<_, anyhow::Error>(path)
                })
                .await;
            _ = this.update(cx, |this, cx| {
                this.message = Some(match result {
                    Ok(path) => format!("PDF · {}", path.display()),
                    Err(e) => format!("PDF · {e}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn header(&self, dir: PathBuf, size: f32, cx: &mut Context<Self>) -> AnyElement {
        let name = if self.renaming {
            Input::new(&self.name).small().into_any_element()
        } else {
            div()
                .id("rename-note")
                .cursor_text()
                .text_ellipsis()
                .overflow_hidden()
                .text_size(px(17.))
                .font_weight(FontWeight::MEDIUM)
                .child(self.stem().to_string())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.renaming = true;
                    let name = this.stem().to_owned();
                    this.name.update(cx, |input, cx| {
                        input.set_value(name.clone(), window, cx);
                        input.set_selected_range(0..name.len(), cx);
                        input.focus(window, cx);
                    });
                    cx.notify();
                }))
                .into_any_element()
        };
        let mut header = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .when(crate::mobile::is_mobile_layout(), |r| r.flex_wrap())
            .gap_1()
            .child(div().min_w_0().flex_1().child(name))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.buffer.dirty {
                        "…"
                    } else if crate::mobile::is_mobile_layout() {
                        crate::mobile::text("Сохранено", "Saved")
                    } else {
                        crate::i18n::tr_static("сохранено")
                    }),
            );
        let mobile = crate::mobile::is_mobile_layout();
        if !mobile {
            for (label, delta) in [("A−", -1.), ("A+", 1.)] {
                header = header.child(Button::new(label).small().ghost().label(label).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Err(e) = shell::settings::update(app_services(cx), |s| {
                            s.notes_font_size = (size + delta).clamp(10., 40.)
                        }) {
                            this.message = Some(e.to_string());
                        }
                        crate::navigation::notify_settings_changed(cx);
                        cx.notify();
                    }),
                ));
            }
        }
        header
            .child(
                Button::new("note-font")
                    .when(mobile, |b| b.h(px(48.)))
                    .small()
                    .ghost()
                    .label(format!("Aa {size:.0}"))
                    .dropdown_menu(move |mut menu, _, cx| {
                        menu = menu.scrollable(true);
                        if mobile {
                            for (label, delta) in [("A−", -1.), ("A+", 1.)] {
                                menu = menu.item(crate::mobile::menu_item(label).on_click(
                                    move |_, _, cx| {
                                        if shell::settings::update(app_services(cx), |s| {
                                            s.notes_font_size =
                                                (s.notes_font_size + delta).clamp(10., 40.)
                                        })
                                        .is_ok()
                                        {
                                            crate::navigation::notify_settings_changed(cx);
                                        }
                                    },
                                ));
                            }
                        }
                        let mut fonts = cx.text_system().all_font_names();
                        fonts.sort();
                        fonts.dedup();
                        for name in std::iter::once(String::new()).chain(fonts) {
                            menu = menu.item(
                                crate::mobile::menu_item(if name.is_empty() {
                                    "Aa · Auto".to_string()
                                } else {
                                    name.clone()
                                })
                                .on_click(move |_, _, cx| {
                                    if shell::settings::update(app_services(cx), |s| {
                                        s.notes_font_family = name.clone()
                                    })
                                    .is_ok()
                                    {
                                        crate::navigation::notify_settings_changed(cx);
                                    }
                                }),
                            );
                        }
                        menu
                    }),
            )
            .when(mobile, |h| {
                h.child(
                    Button::new("note-options")
                        .w(px(48.))
                        .h(px(48.))
                        .ghost()
                        .icon(gpui_kit::assets::IconName::Ellipsis)
                        .accessibility_label(crate::mobile::text("Меню заметки", "Note menu"))
                        .dropdown_menu({
                            let weak = cx.weak_entity();
                            let folder = dir.clone();
                            let source = self.source;
                            move |menu, _, _| {
                                let a = weak.clone();
                                let b = weak.clone();
                                let c = weak.clone();
                                let folder = folder.clone();
                                menu.item(
                                    crate::mobile::menu_item(crate::i18n::tr_static(
                                        "История версий",
                                    ))
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = a.update(cx, |this, cx| this.show_history(cx));
                                        },
                                    ),
                                )
                                .item(
                                    crate::mobile::menu_item(crate::mobile::text(
                                        "Исходный текст",
                                        "Source text",
                                    ))
                                    .checked(source)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = b.update(cx, |this, cx| {
                                                this.source = !this.source;
                                                this.styled = None;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .item(
                                    crate::mobile::menu_item(crate::mobile::text(
                                        "Экспорт в PDF",
                                        "Export PDF",
                                    ))
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = c.update(cx, |this, cx| {
                                                this.export(folder.clone(), cx)
                                            });
                                        },
                                    ),
                                )
                            }
                        }),
                )
            })
            .when(!mobile, |h| {
                h.child(
                    Button::new("pdf")
                        .small()
                        .ghost()
                        .label("PDF")
                        .on_click(cx.listener(move |this, _, _, cx| this.export(dir.clone(), cx))),
                )
                .child(
                    Button::new("versions")
                        .small()
                        .ghost()
                        .label(if mobile {
                            "↺"
                        } else {
                            crate::i18n::tr_static("История версий")
                        })
                        .accessibility_label(crate::i18n::tr_static("История версий"))
                        .on_click(cx.listener(|this, _, _, cx| this.show_history(cx))),
                )
                .child(
                    Button::new("source")
                        .small()
                        .ghost()
                        .label(if self.source { "Aa" } else { "</>" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.styled = None;
                            this.source = !this.source;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
    fn pick(
        &mut self,
        dir: PathBuf,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::tr_static("Изображение").into()),
        });
        cx.spawn_in(window, async move |this, window| {
            let Ok(Ok(Some(files))) = picker.await else {
                return;
            };
            let Some(path) = files.first() else { return };
            let data = note_media::read_file(path);
            _ = this.update_in(window, |this, window, cx| {
                if this.editor.as_ref() != Some(&editor) {
                    return;
                }
                if let Err(e) =
                    data.and_then(|bytes| note_media::attach(&dir, &bytes, &editor, window, cx))
                {
                    this.message = Some(e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
impl Render for NoteTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(full) = self.editor.clone().filter(|_| self.error.is_none()) else {
            return div()
                .p_3()
                .child(self.error.clone().unwrap_or_default())
                .into_any_element();
        };
        let Some(index) = notes_index(cx) else {
            return div().into_any_element();
        };
        let dir = shell::notes::absolute_path(&index, &self.relpath)
            .parent()
            .unwrap()
            .to_owned();
        let settings = app_services(cx).settings();
        let size = settings.notes_font_size.clamp(10., 40.);
        let family = if settings.notes_font_family.is_empty() {
            cx.theme().font_family.clone()
        } else {
            settings.notes_font_family.clone().into()
        };
        let spacing = crate::ui_scale::line_scale(settings.notes_line_scale);
        drop(settings);
        let mobile = crate::mobile::is_mobile_layout();
        let editor = full;
        if let Some(history) = &self.history {
            return self.history_view(history, size, cx);
        }
        self.refresh_markup(&editor, &dir, size, spacing, cx);
        self.suggestions.update(editor.read(cx), &self.relpath, cx);

        let mut root = v_flex()
            .size_full()
            .min_h_0()
            .capture_action(
                cx.listener(|this, action: &native_input::Enter, window, cx| {
                    if !action.secondary && !action.shift {
                        this.menu_key("enter", window, cx);
                    }
                }),
            )
            .capture_action(cx.listener(|this, _: &native_input::MoveUp, window, cx| {
                this.menu_key("up", window, cx)
            }))
            .capture_action(cx.listener(|this, _: &native_input::MoveDown, window, cx| {
                this.menu_key("down", window, cx)
            }))
            .capture_action(cx.listener(|this, _: &native_input::Escape, window, cx| {
                this.menu_key("escape", window, cx)
            }))
            .capture_action(
                cx.listener(|this, _: &native_input::IndentInline, window, cx| {
                    this.menu_key("tab", window, cx)
                }),
            )
            .child(self.header(dir.clone(), size, cx));
        if let Some(message) = self.message.clone() {
            root = root.child(
                div()
                    .id("status")
                    .text_size(px(12.))
                    .px_2()
                    .child(format!("{message}  ×"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.message = None;
                        cx.notify();
                    })),
            );
        }
        if self.buffer.external_conflict {
            root = root.child(crate::notes::conflict_banner(cx, Self::reload));
        }
        let mut tools = h_flex()
            .w_full()
            .items_center()
            .child(div().min_w_0().flex_1().child(crate::note_markup::toolbar(
                &editor,
                &self.relpath,
                cx,
            )))
            .child(
                Button::new("picture")
                    .when(mobile, |b| b.w(px(48.)).h(px(48.)))
                    .small()
                    .ghost()
                    .label("＋▧")
                    .accessibility_label(crate::i18n::tr_static("Изображение"))
                    .on_click(cx.listener({
                        let dir = dir.clone();
                        let field = editor.clone();
                        move |this, _, window, cx| this.pick(dir.clone(), field.clone(), window, cx)
                    })),
            )
            .child(
                Button::new("draw")
                    .when(mobile, |b| b.w(px(48.)).h(px(48.)))
                    .small()
                    .ghost()
                    .label("✎")
                    .accessibility_label(crate::i18n::tr_static("Рисунок"))
                    .on_click({
                        let dir = dir.clone();
                        let field = editor.clone();
                        move |_, window, cx| {
                            note_media::draw(field.clone(), dir.clone(), window, cx)
                        }
                    }),
            );
        let caret = editor.read(cx).cursor();
        if let Some((r, url)) = self
            .links
            .iter()
            .find(|(r, _)| r.start <= caret && caret <= r.end)
        {
            let r = r.clone();
            let url = url.clone();
            let path = self.relpath.clone();
            let field = editor.clone();
            tools = tools.child(Button::new("follow").small().label("↗").on_click(
                move |_, _, cx| {
                    let raw = field.read(cx).value();
                    let destination = if url.is_empty() {
                        raw.get(r.clone()).and_then(|wiki| {
                            shell::note_markup::wiki_url(wiki, &path, app_services(cx))
                        })
                    } else {
                        Some(url.clone())
                    };
                    if let Some(url) = destination {
                        crate::article::follow_url(&url.into(), cx);
                    }
                },
            ));
        }

        let bar =
            if self.suggestions.visible() && editor.read(cx).focus_handle(cx).is_focused(window) {
                self.suggestions_bar(cx)
            } else {
                tools.into_any_element()
            };
        let input = Editor::new(&editor)
            .bordered(false)
            .h(relative(1.))
            .font_family(family.clone())
            .text_size(px(size))
            .line_height(relative(1.5 * spacing))
            .on_paste({
                let dir = dir.clone();
                let view = cx.weak_entity();
                let editor = editor.clone();
                move |item, window, cx| {
                    for entry in item.entries() {
                        let result = match entry {
                            ClipboardEntry::Image(img) => {
                                note_media::attach(&dir, &img.bytes, &editor, window, cx)
                            }
                            ClipboardEntry::ExternalPaths(files) if files.paths().len() == 1 => {
                                let path = &files.paths()[0];
                                let ext = path
                                    .extension()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_lowercase();
                                if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                                    continue;
                                }
                                note_media::read_file(path).and_then(|bytes| {
                                    note_media::attach(&dir, &bytes, &editor, window, cx)
                                })
                            }
                            _ => continue,
                        };
                        if let Err(e) = result {
                            _ = view.update(cx, |this, cx| {
                                this.message = Some(e.to_string());
                                cx.notify();
                            });
                        }
                        return true;
                    }
                    false
                }
            });
        let body = div().flex_1().min_h_0().child(input);
        root = if mobile {
            root.child(body).child(bar)
        } else {
            root.child(bar).child(body)
        };
        if !mobile
            || (!self.backlinks.is_empty() && !editor.read(cx).focus_handle(cx).is_focused(window))
        {
            root = root.child(div().id("links").max_h(px(96.)).overflow_y_scroll().child(
                crate::notes::backlinks(&self.backlinks, cx, |_, path, _, cx| {
                    crate::navigation::request_open_note(cx, path.to_owned())
                }),
            ));
        }
        root.into_any_element()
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
