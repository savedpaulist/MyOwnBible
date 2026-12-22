use super::*;
use gpui_kit::component::Disableable as _;
use shell::notes::{Version, read_version, versions};

pub(super) struct History {
    items: Vec<Version>,
    index: usize,
    text: String,
}
impl NoteTab {
    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.history.take().is_none() && !self.renaming {
            return false;
        }
        self.renaming = false;
        if let Some(editor) = &self.editor {
            editor.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
        true
    }

    pub(super) fn show_history(&mut self, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else { return };
        match versions(&index, &self.relpath) {
            Ok(items) if items.is_empty() => {
                self.message = Some(
                    if crate::mobile::is_mobile_layout() {
                        crate::mobile::text(
                            "Версий пока нет. Они появятся после сохранения правок.",
                            "Versions appear after edits are saved.",
                        )
                    } else {
                        crate::i18n::tr_static("Нет сохранённых версий")
                    }
                    .into(),
                )
            }
            Ok(items) => {
                self.history = Some(History {
                    items,
                    index: 0,
                    text: String::new(),
                });
                self.select_version(0, cx);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
        cx.notify();
    }
    fn select_version(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(index) = notes_index(cx) else { return };
        let Some(history) = &mut self.history else {
            return;
        };
        let Some(version) = history.items.get(i) else {
            return;
        };
        match read_version(&index, &self.relpath, version) {
            Ok(text) => {
                history.index = i;
                history.text = text;
            }
            Err(e) => {
                self.message = Some(e.to_string());
                self.history = None;
            }
        }
        cx.notify();
    }
    pub(super) fn history_view(
        &self,
        history: &History,
        size: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let i = history.index;
        let n = history.items.len();
        let date = chrono::DateTime::from_timestamp_millis(history.items[i].timestamp_ms)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%d.%m.%Y %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default();
        let mut changes = None;
        if crate::mobile::is_mobile_layout()
            && let Some(editor) = &self.editor
        {
            let current = editor.read(cx).value();
            let before = history.text.lines().collect::<Vec<_>>();
            let after = current.lines().collect::<Vec<_>>();
            let first = (0..before.len().max(after.len())).find(|&i| before.get(i) != after.get(i));
            changes = Some(if let Some(i) = first {
                format!(
                    "{} {} · {} → {}",
                    crate::mobile::text("Строка", "Line"),
                    i + 1,
                    after.get(i).unwrap_or(&"—"),
                    before.get(i).unwrap_or(&"—")
                )
            } else {
                crate::mobile::text("Текст совпадает", "Same text").to_owned()
            });
        }
        v_flex()
            .children(changes.map(|s| div().text_sm().truncate().child(s)))
            .when(
                crate::mobile::is_mobile_layout()
                    && (self.buffer.dirty || self.buffer.external_conflict),
                |v| {
                    v.child(crate::mobile::text(
                        "Сначала сохраните изменения и разрешите конфликт версий.",
                        "Save edits and resolve version conflicts before restoring.",
                    ))
                },
            )
            .size_full()
            .gap_1()
            .p_2()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("newer")
                            .label("‹")
                            .disabled(i == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_version(i.saturating_sub(1), cx)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.))
                            .child(format!("{date} · {} / {n}", i + 1)),
                    )
                    .child(
                        Button::new("older")
                            .label("›")
                            .disabled(i + 1 == n)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_version(i + 1, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .id(("version", i))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_size(px(size))
                    .child(if history.text.is_empty() {
                        crate::i18n::tr_static("Пустая заметка").to_owned()
                    } else {
                        history.text.clone()
                    }),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("close-history")
                            .label(crate::i18n::tr_static("Назад"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.back(window, cx);
                            })),
                    )
                    .child(
                        Button::new("restore-version")
                            .primary()
                            .label(crate::i18n::tr_static("Восстановить"))
                            .disabled(self.buffer.dirty || self.buffer.external_conflict)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.buffer.dirty || this.buffer.external_conflict {
                                    return;
                                }
                                let Some(history) = this.history.take() else {
                                    return;
                                };
                                if let Some(editor) = &this.editor {
                                    editor.update(cx, |field, cx| {
                                        field.replace_all(history.text, window, cx);
                                        field.focus(window, cx);
                                    });
                                }
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}
