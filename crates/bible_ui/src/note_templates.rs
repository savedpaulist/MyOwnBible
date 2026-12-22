//! Editor for persisted note templates. Templates live next to the Markdown
//! vault, so they follow the user's notes instead of a particular machine.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use shell::notes::{NoteTemplate, NotesHandle};

use crate::services::app_services;

pub struct NoteTemplatesWindow {
    editing: bool,
    templates: Vec<NoteTemplate>,
    selected: Option<usize>,
    entered: Entity<InputState>,
    name: Entity<InputState>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    folder: Entity<InputState>,
    status: Option<String>,
    notes: NotesHandle,
}

impl NoteTemplatesWindow {
    fn new(notes: NotesHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let templates = shell::notes::load_templates(&notes).unwrap_or_default();
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr_static("Название шаблона"))
        });
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr_static(
                "Шаблон названия, например {date} {title}",
            ))
        });
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Текст новой заметки в Markdown"))
        });
        let folder = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Папка, например Дневник/2026"))
        });
        let mut this = Self {
            editing: templates.is_empty(),
            entered: cx.new(|cx| {
                InputState::new(window, cx).placeholder(crate::i18n::tr_static("Новая заметка"))
            }),
            templates,
            selected: None,
            name,
            title,
            body,
            folder,
            status: None,
            notes,
        };
        if !this.templates.is_empty() {
            this.select(0, window, cx);
        }
        this
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(template) = self.templates.get(index).cloned() else {
            return;
        };
        self.load_template(Some(index), template, window, cx);
    }

    fn new_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        self.load_template(
            None,
            NoteTemplate::blank(crate::i18n::tr_static("Новый шаблон")),
            window,
            cx,
        );
    }

    fn load_template(
        &mut self,
        index: Option<usize>,
        template: NoteTemplate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = index;
        self.name
            .update(cx, |input, cx| input.set_value(template.name, window, cx));
        self.title.update(cx, |input, cx| {
            input.set_value(template.title_pattern, window, cx)
        });
        self.body.update(cx, |input, cx| {
            input.set_value(template.body_pattern, window, cx)
        });
        self.folder
            .update(cx, |input, cx| input.set_value(template.folder, window, cx));
        self.status = None;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let title_pattern = self.title.read(cx).value().trim().to_owned();
        if name.is_empty() || title_pattern.is_empty() {
            self.status =
                Some(crate::i18n::tr_static("Укажите имя шаблона и шаблон названия.").to_owned());
            cx.notify();
            return;
        }
        let mut template = NoteTemplate::blank(&name);
        template.title_pattern = title_pattern;
        template.body_pattern = self.body.read(cx).value().to_string();
        template.folder = self.folder.read(cx).value().trim().to_owned();
        match shell::notes::change_template(
            &self.notes,
            &mut self.templates,
            self.selected,
            Some(template),
        ) {
            Ok(index) => {
                self.selected = index;
                self.editing = false;
                self.status = Some(crate::i18n::tr_static("Шаблоны сохранены.").to_owned());
                crate::navigation::notify_settings_changed(cx);
            }
            Err(error) => {
                self.status = Some(crate::i18n::message(
                    "Не удалось сохранить: {}",
                    format_args!("{error:#}"),
                ))
            }
        }
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected else { return };
        match shell::notes::change_template(&self.notes, &mut self.templates, Some(index), None) {
            Ok(next) => {
                crate::navigation::notify_settings_changed(cx);
                if let Some(index) = next {
                    self.select(index, window, cx)
                } else {
                    self.new_template(window, cx)
                }
            }
            Err(error) => {
                self.status = Some(crate::i18n::message(
                    "Не удалось удалить: {}",
                    format_args!("{error:#}"),
                ));
                cx.notify();
            }
        }
    }

    fn token_row<T: gpui_kit::base::input::InputModeKind>(
        &self,
        label: &'static str,
        input: Entity<gpui_kit::base::input::InputBaseState<T>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mobile = crate::mobile::is_mobile_layout();
        let mut row = h_flex().flex_wrap().gap_1().items_center().child(
            div()
                .when(mobile, |label| label.w_full())
                .when(!mobile, |label| label.w(px(100.)))
                .text_color(cx.theme().muted_foreground)
                .child(label),
        );
        for token in ["{title}", "{date}", "{time}", "{datetime}"] {
            row = row.child(
                Button::new(SharedString::from(format!("{label}-{token}")))
                    .xsmall()
                    .ghost()
                    .label(token)
                    .on_click({
                        let input = input.clone();
                        move |_, window, cx| {
                            input.update(cx, |field, cx| {
                                let mut value = field.value().to_string();
                                value.push_str(token);
                                field.set_value(value, window, cx);
                            })
                        }
                    }),
            );
        }
        row.into_any_element()
    }
}

impl Render for NoteTemplatesWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mobile = crate::mobile::is_mobile_layout();
        let folders = shell::notes::list_folders(&self.notes).unwrap_or_default();
        let create = Button::new("use-template")
            .primary()
            .label(crate::i18n::tr_static("Создать по шаблону"))
            .on_click(cx.listener(|this, _, window, cx| {
                let mut template = NoteTemplate::blank("");
                template.title_pattern = this.title.read(cx).value().to_string();
                template.folder = this.folder.read(cx).value().to_string();
                template.body_pattern = this.body.read(cx).value().to_string();
                let entered = this.entered.read(cx).value();
                let title = if entered.trim().is_empty() {
                    crate::i18n::tr_static("Новая заметка")
                } else {
                    entered.trim()
                };
                match shell::notes::create_note_from_template(&this.notes, &template, title) {
                    Ok(note) => {
                        crate::navigation::request_open_note(cx, note.relpath);
                        if crate::mobile::is_mobile_layout() {
                            window.close_dialog(cx);
                        } else {
                            window.remove_window();
                        }
                    }
                    Err(e) => {
                        this.status = Some(e.to_string());
                        cx.notify();
                    }
                }
            }));
        let list = v_flex()
            .id("note-templates-list")
            .when(mobile, |list| list.w_full().max_h(px(180.)).border_b_1())
            .when(!mobile, |list| list.w(px(220.)).h_full().border_r_1())
            .p_2()
            .gap_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("template-new")
                    .small()
                    .icon(gpui_kit::assets::IconName::Plus)
                    .label(crate::i18n::tr_static("Новый шаблон"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_template(window, cx))),
            )
            .children(self.templates.iter().enumerate().map(|(index, template)| {
                Button::new(SharedString::from(format!("template-{index}")))
                    .small()
                    .ghost()
                    .selected(self.selected == Some(index))
                    .label(template.name.clone())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.select(index, window, cx)),
                    )
            }))
            .overflow_y_scrollbar();
        let folder_input = self.folder.clone();
        let form = v_flex()
            .id("note-template-form")
            .flex_1()
            .min_w_0()
.when(mobile,|form|form.w_full().min_h_0().p_2().gap_3())
            .when(!mobile, |form| form.h_full().p_4().gap_3())
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Имя шаблона")))
            .child(Input::new(&self.name))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Название новой заметки")))
            .child(Input::new(&self.title))
            .child(self.token_row(crate::i18n::tr_static("В название"), self.title.clone(), cx))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Папка по умолчанию")))
            .child(Input::new(&self.folder))
            .child(
                Button::new("template-folder-picker")
                    .small()
                    .ghost()
                    .label(crate::i18n::tr_static("Выбрать папку…"))
                    .dropdown_menu(move |mut menu, _, _| {
                        let input = folder_input.clone();
                        menu = menu.item(crate::mobile::menu_item(crate::i18n::tr_static("Корень хранилища")).on_click(
                            move |_, window, cx| {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            },
                        ));
                        for folder in &folders {
                            let input = folder_input.clone();
                            let relpath = folder.relpath.clone();
                            menu = menu.item(crate::mobile::menu_item(folder.relpath.clone()).on_click(
                                move |_, window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.set_value(relpath.clone(), window, cx)
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::tr_static("Текст заметки")))
            .child(Textarea::new(&self.body).h(px(190.)))
            .child(self.token_row(crate::i18n::tr_static("В текст"), self.body.clone(), cx))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::tr_static("Дата: ГГГГ-ММ-ДД; время в имени использует ЧЧ-ММ, чтобы путь оставался допустимым.")),
            )
 .when(!mobile,|form|form.child(Input::new(&self.entered)))
.children(self.status.clone().map(|status| div().child(status)))
.when(!mobile,|form|form.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("template-save")
                            .label(crate::i18n::tr_static("Сохранить"))
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        Button::new("template-delete")
                            .danger()
                            .label(crate::i18n::tr_static("Удалить"))
                            .disabled(self.selected.is_none())
                            .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                    ),
))
            .overflow_y_scrollbar();
        if mobile {
            let names = self
                .templates
                .iter()
                .map(|t| t.name.clone())
                .collect::<Vec<_>>();
            let selected = self.selected;
            let label = selected
                .and_then(|i| names.get(i).cloned())
                .unwrap_or_else(|| crate::i18n::tr_static("Новый шаблон").to_owned());
            let weak = cx.weak_entity();
            let pick = Button::new("pick-template")
                .h(px(48.))
                .w_full()
                .label(label)
                .icon(gpui_kit::assets::IconName::ChevronDown)
                .dropdown_menu(move |mut menu, _, _| {
                    for (i, name) in names.iter().enumerate() {
                        let weak = weak.clone();
                        menu = menu.item(
                            crate::mobile::menu_item(name.clone())
                                .checked(Some(i) == selected)
                                .on_click(move |_, window, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.editing = false;
                                        this.select(i, window, cx);
                                    });
                                }),
                        );
                    }
                    let weak = weak.clone();
                    menu.separator()
                        .item(
                            crate::mobile::menu_item(crate::i18n::tr_static("Новый шаблон"))
                                .on_click(move |_, window, cx| {
                                    let _ =
                                        weak.update(cx, |this, cx| this.new_template(window, cx));
                                }),
                        )
                        .scrollable(true)
                });
            let body = v_flex().h(_window.viewport_size().height * 0.68).gap_2();
            if self.editing {
                return body.child(form).child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("discard-template")
                                .ghost()
                                .h(px(48.))
                                .label(crate::i18n::tr_static("Отмена"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if !this.templates.is_empty() {
                                        this.select(this.selected.unwrap_or(0), window, cx);
                                        this.editing = false;
                                        cx.notify();
                                    } else {
                                        window.close_dialog(cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("save-template")
                                .primary()
                                .flex_1()
                                .h(px(48.))
                                .label(crate::i18n::tr_static("Сохранить"))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        ),
                );
            }
            return body
                .child(pick)
                .child(
                    div()
                        .id("template-use-content")
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .gap_2()
                                .child(crate::i18n::tr_static("Название новой заметки"))
                                .child(Input::new(&self.entered))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(self.folder.read(cx).value()),
                                )
                                .child(
                                    div()
                                        .p_3()
                                        .bg(cx.theme().secondary)
                                        .rounded_md()
                                        .child(self.body.read(cx).value()),
                                )
                                .children(self.status.clone())
                                .child(
                                    Button::new("edit-template")
                                        .h(px(48.))
                                        .label(crate::mobile::text(
                                            "Изменить шаблон",
                                            "Edit template",
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.editing = true;
                                            cx.notify();
                                        })),
                                )
                                .when(selected.is_some(), |v| {
                                    v.child(
                                        Button::new("remove-template")
                                            .ghost()
                                            .h(px(48.))
                                            .label(crate::mobile::text(
                                                "Удалить шаблон…",
                                                "Delete template…",
                                            ))
                                            .on_click(cx.listener(|_, _, window, cx| {
                                                let result = window.prompt(
                                                    PromptLevel::Critical,
                                                    crate::mobile::text(
                                                        "Удалить этот шаблон?",
                                                        "Delete this template?",
                                                    ),
                                                    None,
                                                    &[
                                                        PromptButton::cancel(
                                                            crate::i18n::tr_static("Отмена"),
                                                        ),
                                                        PromptButton::new(crate::i18n::tr_static(
                                                            "Удалить",
                                                        )),
                                                    ],
                                                    cx,
                                                );
                                                cx.spawn_in(window, async move |this, window| {
                                                    if result.await == Ok(1) {
                                                        let _ = this.update_in(
                                                            window,
                                                            |this, window, cx| {
                                                                this.delete(window, cx)
                                                            },
                                                        );
                                                    }
                                                })
                                                .detach();
                                            })),
                                    )
                                }),
                        ),
                )
                .child(create.h(px(48.)).w_full());
        }
        let body = {
            h_flex()
                .flex_1()
                .min_h_0()
                .child(list)
                .child(form)
                .into_any_element()
        };

        crate::panel_window::frame("Шаблоны заметок", "close-mobile-note-templates", cx)
            .child(body)
            .child(create)
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    let Some(notes) = shell::notes::current(app_services(cx)) else {
        return;
    };
    if crate::mobile::is_mobile_layout() {
        let editor = cx.new(|cx| NoteTemplatesWindow::new(notes, window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .margin_top(px(36.))
                .title(crate::i18n::tr_static("Шаблоны заметок"))
                .child(editor.clone())
        });
        return;
    }
    if let Some(existing) = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<NoteTemplatesWindow>())
    {
        let _ = existing.update(cx, |_, window, _| window.activate_window());
        return;
    }
    cx.defer(move |cx| {
        let options = crate::panel_window::options(
            cx,
            size(px(860.), px(650.)),
            size(px(700.), px(520.)),
            0.96,
        );
        if let Err(error) = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| NoteTemplatesWindow::new(notes.clone(), window, cx))
        }) {
            log::error!("open note templates: {error:#}");
        }
    });
}
