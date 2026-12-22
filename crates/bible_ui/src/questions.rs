use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::ContextMenuExt as _,
    scroll::ScrollableElement as _,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shell::questions::QuestionSummary;

use crate::{services::app_services, verse_picker, verse_preview};

struct Draft {
    data: shell::questions::Draft,
    editing_comment: Option<usize>,
    editing_question: bool,
    editing_answer: bool,
}

pub(crate) struct QuestionsPanel {
    filter: Entity<InputState>,
    available: bool,
    questions: Vec<QuestionSummary>,
    draft: Option<Draft>,
    question: Entity<TextareaState>,
    answer: Entity<TextareaState>,
    comment: Entity<TextareaState>,
    error: Option<String>,
    autosave: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl QuestionsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::tr_static("Поиск по вопросам и ответам…"))
        });
        crate::search::track_live(&filter, cx);
        let filter_subscription = cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify());
        let services = app_services(cx);
        let available = shell::questions::available(services);
        let (questions, error) = match shell::questions::list(services) {
            Ok(questions) => (questions, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        let sync_subscription = cx.subscribe(
            &crate::navigation::bus(cx),
            |this, _, _: &crate::navigation::UserDataSynced, cx| {
                match shell::questions::list(app_services(cx)) {
                    Ok(questions) => this.questions = questions,
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            },
        );
        let changed_subscription = cx.subscribe(
            &crate::navigation::bus(cx),
            |this, _, _: &crate::navigation::QuestionsChanged, cx| {
                match shell::questions::list(app_services(cx)) {
                    Ok(questions) => this.questions = questions,
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            },
        );
        let question = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, usize::MAX)
                .placeholder(crate::i18n::tr_static("Введите вопрос"))
        });
        let answer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, usize::MAX)
                .placeholder(crate::i18n::tr_static("Введите ответ"))
        });
        let comment = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, usize::MAX)
                .placeholder(crate::i18n::tr_static("Комментарий к стиху"))
        });
        let question_subscription = cx.subscribe_in(
            &question,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.schedule_autosave(window, cx);
                }
            },
        );
        let answer_subscription = cx.subscribe_in(
            &answer,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.schedule_autosave(window, cx);
                }
            },
        );
        Self {
            filter,
            available,
            questions,
            draft: None,
            error,
            question,
            answer,
            comment,
            autosave: None,
            _subscriptions: vec![
                filter_subscription,
                sync_subscription,
                changed_subscription,
                question_subscription,
                answer_subscription,
            ],
        }
    }

    fn schedule_autosave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.autosave = Some(cx.spawn_in(window, async move |this, window| {
            window
                .background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = this.update_in(window, |this, _, cx| {
                if this.draft.is_none() || this.question.read(cx).value().trim().is_empty() {
                    return;
                }
                if let Err(error) = this.save_in_place(cx) {
                    this.error = Some(error.to_string());
                    cx.notify();
                }
            });
        }));
    }

    pub(crate) fn open_from_history(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.draft.as_ref().is_some_and(|draft| draft.data.id == id) {
            return Ok(());
        }
        self.autosave = None;
        self.back_to_list(cx)?;
        self.open(Some(id), window, cx)
    }

    fn open(
        &mut self,
        id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let existing = id
            .map(|id| {
                shell::questions::get(app_services(cx), id)?
                    .ok_or_else(|| anyhow::anyhow!(crate::i18n::tr_static("Вопрос не найден.")))
            })
            .transpose()?;
        let editing_question = existing.is_none();
        let (question, answer, data) = shell::questions::Draft::open(existing);
        let draft = Draft {
            data,
            editing_question,
            editing_comment: None,
            editing_answer: true,
        };
        self.question
            .update(cx, |input, cx| input.set_value(question, window, cx));
        self.answer
            .update(cx, |input, cx| input.set_value(answer, window, cx));
        if draft.editing_question {
            self.question.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.draft = Some(draft);
        self.error = None;
        cx.notify();
        Ok(())
    }

    /// Persist the open question without leaving it. Completed edits and link
    /// mutations use this path, so the detail screen is no longer an unsaved
    /// form that needs separate Save/Cancel buttons.
    fn save_in_place(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.finish_comment(cx);
        let Some(draft) = &mut self.draft else {
            return Ok(());
        };
        if !draft.data.save(
            app_services(cx),
            &self.question.read(cx).value(),
            &self.answer.read(cx).value(),
        )? {
            anyhow::bail!(crate::i18n::tr_static("Сохранённый вопрос не найден."));
        }
        self.questions = shell::questions::list(app_services(cx))?;
        crate::navigation::notify_questions_changed(cx);
        self.error = None;
        cx.notify();
        Ok(())
    }

    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.draft.is_none() {
            return false;
        }
        if crate::mobile::is_mobile_layout()
            && self.draft.as_ref().is_some_and(|d| {
                d.data.version.is_none()
                    && (!d.data.links.is_empty() || !self.answer.read(cx).value().trim().is_empty())
            })
            && self.question.read(cx).value().trim().is_empty()
        {
            let result = window.prompt(
                PromptLevel::Warning,
                crate::mobile::text("Выйти без сохранения?", "Discard draft?"),
                Some(crate::mobile::text(
                    "Чтобы сохранить ответ и ссылки, введите вопрос.",
                    "Enter a question to save the answer and links.",
                )),
                &[
                    PromptButton::cancel(crate::mobile::text("Продолжить", "Keep editing")),
                    PromptButton::new(crate::mobile::text("Выйти без сохранения", "Discard")),
                ],
                cx,
            );
            cx.spawn_in(window, async move |this, window| {
                if result.await == Ok(1) {
                    let _ = this.update_in(window, |this, _, cx| {
                        this.draft = None;
                        this.error = None;
                        cx.notify();
                    });
                }
            })
            .detach();
            return true;
        }
        if let Err(error) = self.back_to_list(cx) {
            self.error = Some(error.to_string());
            cx.notify();
        }
        true
    }

    fn back_to_list(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let is_unsaved_empty = self.draft.as_ref().is_some_and(|draft| {
            draft.data.version.is_none() && self.question.read(cx).value().trim().is_empty()
        });
        if is_unsaved_empty
            && crate::mobile::is_mobile_layout()
            && (!self.answer.read(cx).value().trim().is_empty()
                || self
                    .draft
                    .as_ref()
                    .is_some_and(|d| !d.data.links.is_empty()))
        {
            anyhow::bail!(crate::mobile::text(
                "Введите вопрос, чтобы сохранить ответ и ссылки.",
                "Enter a question to keep your answer and links."
            ));
        }
        if !is_unsaved_empty {
            self.save_in_place(cx)?;
        }
        self.draft = None;
        self.error = None;
        cx.notify();
        Ok(())
    }

    fn finish_comment(&mut self, cx: &App) {
        if let Some(draft) = &mut self.draft
            && let Some(index) = draft.editing_comment.take()
            && let Some(link) = draft.data.links.get_mut(index)
        {
            link.comment = self.comment.read(cx).value().trim().to_owned();
        }
    }

    fn edit_comment(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_comment(cx);
        if let Some(draft) = &mut self.draft {
            let value = draft.data.links[index].comment.clone();
            draft.editing_comment = Some(index);
            self.comment.update(cx, |input, cx| {
                input.set_value(value, window, cx);
                input.focus_handle(cx).focus(window, cx);
            });
            cx.notify();
        }
    }

    fn add_verse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_comment(cx);
        let Some(draft) = &self.draft else { return };
        let id = draft.data.id.clone();
        let owner = cx.weak_entity();
        verse_picker::open(
            crate::i18n::tr_static("Добавить ссылку на стих"),
            None,
            move |picked, _, cx| {
                owner.update(cx, |this, cx| {
                    let Some(draft) = this.draft.as_mut().filter(|draft| draft.data.id == id)
                    else {
                        anyhow::bail!(crate::i18n::tr_static("Этот вопрос уже закрыт."));
                    };
                    draft.data.attach(picked.module, picked.reference);
                    this.save_in_place(cx)?;
                    Ok(())
                })?
            },
            window,
            cx,
        );
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let filtered =
            shell::questions::search(app_services(cx), self.filter.read(cx).value().as_ref())
                .unwrap_or_default();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent.opacity(0.12);
        let panel = cx.weak_entity();
        v_flex()
            .gap_2()
            .when(
                !crate::mobile::is_mobile_layout() || !self.questions.is_empty(),
                |v| v.child(Input::new(&self.filter)),
            )
            .children(crate::search::history_rows(&self.filter, cx, |_, _, cx| {
                cx.notify()
            }))
            .child(
                Button::new("new-question")
                    .small()
                    .when(crate::mobile::is_mobile_layout(), |b| {
                        b.primary().h(px(48.))
                    })
                    .icon(gpui_kit::assets::IconName::Plus)
                    .label(crate::i18n::tr_static("+ Новый вопрос").trim_start_matches("+ "))
                    .disabled(!self.available)
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Err(error) = this.open(None, window, cx) {
                            this.error = Some(error.to_string());
                            cx.notify();
                        }
                    })),
            )
            .children((filtered.is_empty() && self.error.is_none()).then(|| {
                div()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                    .text_color(muted)
                    .child(if self.filter.read(cx).value().trim().is_empty() {
                        if crate::mobile::is_mobile_layout() {
                            crate::mobile::text(
                                "Например, что означает слово «свет» в Быт 1:3?",
                                "For example, what does light mean in Genesis 1:3?",
                            )
                        } else {
                            crate::i18n::tr_static("Вопросов пока нет.")
                        }
                    } else {
                        crate::i18n::tr_static("Ничего не найдено.")
                    })
            }))
            .children(filtered.iter().enumerate().map(|(index, summary)| {
                let id = summary.id.clone();
                let delete_id = id.clone();
                let delete_panel = panel.clone();
                v_flex()
                    .id(("study-question", index))
                    .p_2()
                    .rounded_md()
                    .bg(crate::ui_scale::row_background(index, cx))
                    .gap_1()
                    .cursor_pointer()
                    .hover(|style| style.bg(hover))
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if summary.answered.is_some() {
                                cx.theme().success
                            } else {
                                cx.theme().foreground
                            })
                            .child(summary.question.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(crate::ui_scale::left_font_size(cx, 12.)))
                            .text_color(muted)
                            .child(summary.created.clone()),
                    )
                    .children(summary.answered.as_ref().map(|date| {
                        div()
                            .text_size(px(crate::ui_scale::left_font_size(cx, 12.)))
                            .text_color(cx.theme().success)
                            .child(crate::i18n::message("Ответ получен {}", &date))
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Err(error) = this.open(Some(&id), window, cx) {
                            this.error = Some(error.to_string());
                            cx.notify();
                        }
                    }))
                    .context_menu(move |menu, _window, _cx| {
                        let id = delete_id.clone();
                        let panel = delete_panel.clone();
                        menu.item(
                            crate::mobile::menu_item(crate::i18n::tr_static("Удалить вопрос…"))
                                .on_click(move |_, window, cx| {
                                    let receiver = window.prompt(
                                        PromptLevel::Critical,
                                        crate::i18n::tr_static("Удалить вопрос?"),
                                        Some(crate::i18n::tr_static(
                                            "Вопрос, ответ и ссылки на стихи будут удалены.",
                                        )),
                                        &[
                                            PromptButton::new(crate::i18n::tr_static("Удалить")),
                                            PromptButton::cancel(crate::i18n::tr_static("Отмена")),
                                        ],
                                        cx,
                                    );
                                    let id = id.clone();
                                    let panel = panel.clone();
                                    cx.spawn(async move |cx| {
                                        if receiver.await != Ok(0) {
                                            return;
                                        }
                                        let _ = cx.update(|cx| {
                                            let _ = panel.update(cx, |this, cx| {
                                                match shell::questions::delete(
                                                    app_services(cx),
                                                    &id,
                                                ) {
                                                    Ok(_) => {
                                                        this.questions = shell::questions::list(
                                                            app_services(cx),
                                                        )?;
                                                        if this.draft.as_ref().is_some_and(
                                                            |draft| draft.data.id == id,
                                                        ) {
                                                            this.draft = None;
                                                        }
                                                        this.error = None;
                                                        crate::navigation::notify_questions_changed(
                                                            cx,
                                                        );
                                                    }
                                                    Err(error) => {
                                                        this.error = Some(error.to_string());
                                                    }
                                                }
                                                cx.notify();
                                                Ok::<_, anyhow::Error>(())
                                            });
                                        });
                                    })
                                    .detach();
                                }),
                        )
                    })
            }))
            .into_any_element()
    }

    fn render_field(&self, question: bool, editing: bool, cx: &mut Context<Self>) -> AnyElement {
        let (id, label, input) = if question {
            ("question", crate::i18n::tr_static("Вопрос"), &self.question)
        } else {
            ("answer", crate::i18n::tr_static("Ответ"), &self.answer)
        };
        let input_to_focus = input.clone();
        let value = input.read(cx).value();
        let color = if question
            && self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.data.answered_at.is_some())
        {
            cx.theme().success
        } else {
            cx.theme().foreground
        };
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(
                        Button::new(id)
                            .xsmall()
                            .when(crate::mobile::is_mobile_layout(), |b| {
                                b.min_w(px(48.)).h(px(48.))
                            })
                            .ghost()
                            .when(editing, |button| {
                                button.label(if crate::mobile::is_mobile_layout() {
                                    if question {
                                        crate::mobile::text("Сохранить вопрос", "Save question")
                                    } else {
                                        crate::mobile::text("Сохранить ответ", "Save answer")
                                    }
                                } else {
                                    crate::i18n::tr_static("Готово")
                                })
                            })
                            .when(!editing, |button| {
                                button
                                    .icon(IconName::Pencil)
                                    .when(!crate::mobile::is_mobile_layout(), |item| {
                                        item.tooltip(crate::i18n::tr_static("Редактировать"))
                                    })
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(draft) = &mut this.draft {
                                    if question {
                                        draft.editing_question = !editing;
                                    } else {
                                        draft.editing_answer = !editing;
                                    }
                                }
                                if !editing {
                                    input_to_focus.read(cx).focus_handle(cx).focus(window, cx);
                                } else if let Err(error) = this.save_in_place(cx) {
                                    this.error = Some(error.to_string());
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(if editing {
                Textarea::new(input).flex_shrink_0().into_any_element()
            } else {
                div()
                    .min_w_0()
                    .whitespace_normal()
                    .text_color(color)
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                    .child(if value.is_empty() {
                        "—".into()
                    } else {
                        value
                    })
                    .into_any_element()
            })
            .into_any_element()
    }

    fn render_draft(&self, draft: &Draft, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .gap_2()
            .child(
                h_flex().items_center().child(
                    Button::new("questions-back")
                        .xsmall()
                        .ghost()
                        .icon(gpui_kit::assets::IconName::ArrowLeft)
                        .label(crate::i18n::tr_static("← Назад").trim_start_matches("← "))
                        .when(!crate::mobile::is_mobile_layout(), |item| {
                            item.tooltip(crate::i18n::tr_static("Вернуться к списку вопросов"))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.back(window, cx);
                        })),
                ),
            )
            .children(draft.data.created.as_ref().map(|date| {
                div()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 12.)))
                    .text_color(muted)
                    .child(crate::i18n::message("Создан {}", &date))
            }))
            .child(self.render_field(true, draft.editing_question, cx))
            .child(self.render_field(false, draft.editing_answer, cx))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                    .child(
                        Switch::new("question-answered")
                            .checked(draft.data.answered_at.is_some())
                            .accessibility_label(crate::i18n::tr_static("Ответ получен"))
                            .on_click(cx.listener(|this, value: &bool, _, cx| {
                                if let Some(draft) = &mut this.draft {
                                    draft.data.set_answered(*value);
                                }
                                if let Err(error) = this.save_in_place(cx) {
                                    this.error = Some(error.to_string());
                                }
                                cx.notify();
                            })),
                    )
                    .child(crate::i18n::tr_static("Ответ получен")),
            )
            .children(draft.data.answered.as_ref().map(|date| {
                div()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 12.)))
                    .text_color(muted)
                    .child(crate::i18n::message("Отмечен {}", &date))
            }))
            .child(
                Button::new("add-question-verse")
                    .xsmall()
                    .when(crate::mobile::is_mobile_layout(), |b| b.h(px(48.)).w_full())
                    .icon(gpui_kit::assets::IconName::Plus)
                    .label(
                        crate::i18n::tr_static("+ Добавить ссылку на стих")
                            .trim_start_matches("+ "),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.add_verse(window, cx))),
            );
        let book_labels = if draft.data.links.is_empty() {
            std::collections::HashMap::new()
        } else {
            shell::services::book_labels(app_services(cx))
        };
        for (index, link) in draft.data.links.iter().enumerate() {
            let reference = link.reference;
            let label = crate::i18n::short_book(reference.book.0, cx)
                .map(str::to_owned)
                .or_else(|| book_labels.get(&reference.book.0).cloned())
                .unwrap_or_else(|| crate::i18n::message("Кн. {}", reference.book.0));
            let label = format!("{label} {}:{}", reference.chapter, reference.verse);
            let row = h_flex()
                .gap_1()
                .items_center()
                .child(div().flex_1().min_w_0().child(verse_preview::text_link(
                    ("question-verse", index),
                    label,
                    reference,
                    Some(link.module.clone()),
                    cx,
                )))
                .child(
                    Button::new(("question-verse-comment", index))
                        .xsmall()
                        .ghost()
                        .icon(IconName::Pencil)
                        .when(!crate::mobile::is_mobile_layout(), |item| {
                            item.tooltip(crate::i18n::tr_static("Комментарий к стиху"))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.edit_comment(index, window, cx)
                        })),
                )
                .child(
                    Button::new(("question-verse-remove", index))
                        .xsmall()
                        .ghost()
                        .icon(IconName::X)
                        .when(!crate::mobile::is_mobile_layout(), |item| {
                            item.tooltip(crate::i18n::tr_static("Убрать ссылку"))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.finish_comment(cx);
                            if let Some(draft) = &mut this.draft {
                                draft.data.links.remove(index);
                            }
                            if let Err(error) = this.save_in_place(cx) {
                                this.error = Some(error.to_string());
                            }
                            cx.notify();
                        })),
                );
            let mut item = v_flex()
                .px_2()
                .py_1()
                .border_l_1()
                .border_color(cx.theme().border)
                .child(row);
            if draft.editing_comment == Some(index) {
                item = item.child(Textarea::new(&self.comment)).child(
                    Button::new(("question-verse-comment-done", index))
                        .xsmall()
                        .label(crate::i18n::tr_static("Готово"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.finish_comment(cx);
                            if let Err(error) = this.save_in_place(cx) {
                                this.error = Some(error.to_string());
                            }
                            cx.notify();
                        })),
                );
            } else if !link.comment.is_empty() {
                item = item.child(
                    div()
                        .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                        .text_color(muted)
                        .child(link.comment.clone()),
                );
            }
            body = body.child(item);
        }
        body.into_any_element()
    }
}

impl Render for QuestionsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("questions-panel")
            .size_full()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .p_3()
            .when(!crate::mobile::is_mobile_layout(), |v| {
                v.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::tr_static("Вопросы")),
                )
            })
            .when(
                crate::mobile::is_mobile_layout() && self.draft.is_some() && self.error.is_none(),
                |v| {
                    v.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(if self.question.read(cx).value().trim().is_empty() {
                                crate::mobile::text(
                                    "Для сохранения введите вопрос",
                                    "Enter a question to save",
                                )
                            } else {
                                crate::mobile::text("Автосохранение включено", "Autosave enabled")
                            }),
                    )
                },
            )
            .children(self.error.as_ref().map(|error| {
                div()
                    .text_size(px(crate::ui_scale::left_font_size(cx, 14.)))
                    .text_color(cx.theme().danger)
                    .child(crate::i18n::error_message(error))
            }))
            .child(match &self.draft {
                Some(draft) => self.render_draft(draft, cx),
                None => self.render_list(cx),
            })
            .overflow_y_scrollbar()
    }
}
