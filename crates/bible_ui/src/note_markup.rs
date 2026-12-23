use crate::{article, services::app_services};
use gpui_kit::base::{TextView, h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{EditorState, Input, InputEvent, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shell::note_markup::{Format, LinkError, format_edit, wiki_alias};
use std::{cell::Cell, ops::Range};

pub(crate) fn toolbar(editor: &Entity<EditorState>, relpath: &str, cx: &App) -> impl IntoElement {
    let mobile = crate::mobile::is_mobile_layout();
    let mut bar = h_flex()
        .w_full()
        .items_center()
        .when(!mobile, |bar| bar.flex_wrap())
        .gap_1()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border);
    let mut extra = Vec::new();
    for (id, label, hint, action) in [
        (
            "bold",
            gpui_kit::assets::IconName::Bold,
            crate::i18n::tr_static("Полужирный"),
            Format::Wrap("**", "**"),
        ),
        (
            "italic",
            gpui_kit::assets::IconName::Italic,
            crate::i18n::tr_static("Курсив"),
            Format::Wrap("*", "*"),
        ),
        (
            "underline",
            gpui_kit::assets::IconName::Underline,
            crate::i18n::tr_static("Подчёркивание"),
            Format::Wrap("<u>", "</u>"),
        ),
        (
            "strike",
            gpui_kit::assets::IconName::Strikethrough,
            crate::i18n::tr_static("Зачёркивание"),
            Format::Wrap("~~", "~~"),
        ),
        (
            "highlight",
            gpui_kit::assets::IconName::Highlighter,
            crate::i18n::tr_static("Выделение цветом"),
            Format::Wrap("<mark>", "</mark>"),
        ),
        (
            "heading",
            gpui_kit::assets::IconName::Heading2,
            crate::i18n::tr_static("Заголовок"),
            Format::Prefix("## "),
        ),
        (
            "list",
            gpui_kit::assets::IconName::List,
            crate::i18n::tr_static("Список"),
            Format::Prefix("- "),
        ),
        (
            "quote",
            gpui_kit::assets::IconName::Quote,
            crate::i18n::tr_static("Цитата"),
            Format::Prefix("> "),
        ),
        (
            "code",
            gpui_kit::assets::IconName::Code,
            crate::i18n::tr_static("Код"),
            Format::Wrap("`", "`"),
        ),
    ] {
        if mobile && !matches!(id, "bold" | "italic") {
            extra.push((hint, action));
            continue;
        }
        let editor = editor.clone();
        bar = bar.child(
            Button::new(id)
                .ghost()
                .xsmall()
                .when(mobile, |b| {
                    b.small().min_w(px(48.)).h(px(48.)).flex_shrink_0()
                })
                .icon(label)
                .accessibility_label(hint)
                .when(!crate::mobile::is_mobile_layout(), |item| {
                    item.tooltip(hint)
                })
                .on_click(move |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        let text = editor.value();
                        let (range, replacement, selection) =
                            format_edit(&text, editor.selected_range(), action);
                        editor.set_selected_range(range, cx);
                        editor.replace(replacement, window, cx);
                        editor.set_selected_range(selection, cx);
                        editor.focus(window, cx);
                    });
                }),
        );
    }
    if mobile {
        let field = editor.clone();
        bar = bar.child(
            Button::new("other-format")
                .ghost()
                .w(px(48.))
                .h(px(48.))
                .icon(gpui_kit::assets::IconName::Ellipsis)
                .accessibility_label(crate::mobile::text("Ещё", "More"))
                .dropdown_menu(move |mut menu, _, _| {
                    for &(hint, action) in &extra {
                        let field = field.clone();
                        menu = menu.item(crate::mobile::menu_item(hint).on_click(
                            move |_, window, cx| {
                                field.update(cx, |field, cx| {
                                    let (range, replacement, selection) =
                                        format_edit(&field.value(), field.selected_range(), action);
                                    field.set_selected_range(range, cx);
                                    field.replace(replacement, window, cx);
                                    field.set_selected_range(selection, cx);
                                    field.focus(window, cx);
                                });
                            },
                        ));
                    }
                    for symbol in ["[[", "/"] {
                        let field = field.clone();
                        menu = menu.item(
                            crate::mobile::menu_item(if symbol == "/" {
                                crate::mobile::text("Команды /", "Commands /")
                            } else {
                                crate::mobile::text("Ссылки [[", "Links [[")
                            })
                            .on_click(move |_, window, cx| {
                                field.update(cx, |f, cx| {
                                    let prefix = if symbol == "/"
                                        && f.value()[..f.selected_range().start]
                                            .chars()
                                            .next_back()
                                            .is_some_and(|c| !c.is_whitespace())
                                    {
                                        " /"
                                    } else {
                                        symbol
                                    };
                                    f.replace(prefix, window, cx);
                                    f.focus(window, cx);
                                });
                            }),
                        );
                    }
                    menu.scrollable(true)
                }),
        );
    }
    let editor = editor.clone();
    let relpath = relpath.to_owned();
    let bar = bar.child(
        Button::new("insert-wikilink")
            .ghost()
            .xsmall()
            .icon(gpui_kit::assets::IconName::Link)
            .when(!mobile, |b| b.label(crate::i18n::tr_static("Ссылка")))
            .when(mobile, |b| {
                b.w(px(48.))
                    .h(px(48.))
                    .accessibility_label(crate::i18n::tr_static("Ссылка"))
            })
            .dropdown_menu(move |mut menu, _, _| {
                for kind in [
                    LinkKind::Bible,
                    LinkKind::BibleText,
                    LinkKind::Dictionary,
                    LinkKind::Commentary,
                    LinkKind::Note,
                    LinkKind::Web,
                ] {
                    let editor = editor.downgrade();
                    let relpath = relpath.clone();
                    menu = menu.item(crate::mobile::menu_item(kind.title()).on_click(
                        move |_, window, cx| {
                            open_link_dialog(editor.clone(), relpath.clone(), kind, window, cx);
                        },
                    ));
                }
                menu
            }),
    );
    div()
        .id("formatting")
        .w_full()
        .when(mobile, |d| d.overflow_x_scroll())
        .child(bar.when(mobile, |b| b.w(px(220.))))
}

#[derive(Clone, Copy)]
pub(crate) enum LinkKind {
    Bible,
    BibleText,
    Dictionary,
    Commentary,
    Note,
    Web,
}

impl LinkKind {
    fn title(self) -> &'static str {
        match self {
            Self::Bible => crate::i18n::tr_static("Библейский стих"),
            Self::BibleText => crate::i18n::tr_static("Вставить стих с текстом"),
            Self::Dictionary => crate::i18n::tr_static("Статья словаря"),
            Self::Commentary => crate::i18n::tr_static("Комментарий"),
            Self::Web => "https://",
            Self::Note => crate::i18n::tr_static("Другая заметка"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Bible | Self::BibleText => crate::i18n::tr_static("Выберите стих"),
            Self::Dictionary => crate::i18n::tr_static("Модуль/Тема, например Strong/G3056"),
            Self::Commentary => {
                crate::i18n::tr_static("Модуль/Ссылка, например Комментарий/Ин 3:16")
            }
            Self::Web => "https://example.org",
            Self::Note => crate::i18n::tr_static("Название или путь заметки внутри хранилища"),
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Bible | Self::BibleText => "bible:",
            Self::Dictionary => "dict:",
            Self::Commentary => "commentary:",
            Self::Note | Self::Web => "",
        }
    }
}

pub(crate) fn open_link_dialog(
    editor: WeakEntity<EditorState>,
    relpath: String,
    kind: LinkKind,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(edit) = editor.upgrade() else { return };
    let selected = edit.read(cx).selected_text().to_string();
    let range = edit.read(cx).selected_range();
    if matches!(kind, LinkKind::Bible | LinkKind::BibleText) {
        crate::verse_picker::open(
            crate::i18n::tr_static("Вставить ссылку на стих"),
            None,
            move |picked, window, cx| {
                let reference = picked.reference;
                let label = picked.label(cx);
                let alias = wiki_alias(&selected).unwrap_or(&label);
                let address = format!(
                    "@{}/{}:{}{}",
                    reference.book.0,
                    reference.chapter,
                    reference.verse,
                    reference
                        .end_verse
                        .filter(|end| *end > reference.verse)
                        .map(|end| format!("-{end}"))
                        .unwrap_or_default()
                );
                let mut link = format!("[[bible:{address}|{alias}]]");
                if matches!(kind, LinkKind::BibleText) {
                    use bible_domain::ports::VerseSource as _;
                    let raw = app_services(cx).verse_range(&picked.module, &reference)?;
                    link.push_str(": ");
                    link.push_str(&crate::verse_preview::plain_text(&raw));
                }
                insert_wikilink(
                    &editor,
                    range.clone(),
                    &selected,
                    if selected.is_empty() || wiki_alias(&selected).is_some() {
                        link
                    } else {
                        format!("{selected}{link}")
                    },
                    window,
                    cx,
                )
            },
            window,
            cx,
        );
        return;
    }
    let form = cx.new(|cx| LinkDialog::new(editor, relpath, kind, selected, range, window, cx));
    let initial_focus = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            form.read(cx)
                .input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
        dialog
            .title(crate::i18n::message("Вставить ссылку · {}", kind.title()))
            .width(px(480.))
            .child(form.clone())
    });
}

fn insert_wikilink(
    editor: &WeakEntity<EditorState>,
    range: std::ops::Range<usize>,
    selected: &str,
    replacement: String,
    window: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    editor.update(cx, |editor, cx| {
        anyhow::ensure!(
            editor.value().get(range.clone()) == Some(selected),
            crate::i18n::tr_static("Выделенный текст изменился. Откройте окно ссылки заново.")
        );
        editor.set_selected_range(range, cx);
        editor.replace(replacement, window, cx);
        Ok(())
    })?
}

struct LinkDialog {
    editor: WeakEntity<EditorState>,
    relpath: String,
    kind: LinkKind,
    selected: String,
    range: Range<usize>,
    input: Entity<InputState>,
    error: Option<&'static str>,
    _subscription: Subscription,
}

impl LinkDialog {
    fn new(
        editor: WeakEntity<EditorState>,
        relpath: String,
        kind: LinkKind,
        selected: String,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(kind.hint()));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.confirm(window, cx),
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        Self {
            editor,
            relpath,
            kind,
            selected,
            range,
            input,
            error: None,
            _subscription: subscription,
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value();
        let link = if matches!(self.kind, LinkKind::Web) {
            let url = value.trim();
            if (url.starts_with("https://") || url.starts_with("http://"))
                && !url.contains(char::is_whitespace)
                && !url.contains(['<', '>'])
            {
                let label = if self.selected.is_empty() {
                    url
                } else {
                    &self.selected
                };
                Ok(format!(
                    "[{}](<{url}>)",
                    label.replace('[', "\\[").replace(']', "\\]")
                ))
            } else {
                Err(LinkError::Invalid)
            }
        } else {
            shell::note_markup::link(
                app_services(cx),
                &self.relpath,
                self.kind.prefix(),
                &self.selected,
                &value,
            )
        };
        let replacement = match link {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(match error {
                    LinkError::Invalid => crate::i18n::tr_static(
                        "Укажите адрес ссылки без квадратных скобок и переноса строки.",
                    ),
                    LinkError::Missing => crate::i18n::tr_static(
                        "Цель не найдена. Проверьте название заметки, модуль или место Писания.",
                    ),
                });
                cx.notify();
                return;
            }
        };
        let inserted = insert_wikilink(
            &self.editor,
            self.range.clone(),
            &self.selected,
            replacement,
            window,
            cx,
        );
        if inserted.is_ok() {
            window.close_dialog(cx);
            let _ = self
                .editor
                .update(cx, |editor, cx| editor.focus(window, cx));
        } else {
            self.error = Some(crate::i18n::tr_static(
                "Выделенный текст изменился. Откройте окно ссылки заново.",
            ));
            cx.notify();
        }
    }
}

impl Render for LinkDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mobile = crate::mobile::is_mobile_layout();
        let mut choices = Vec::new();
        if mobile {
            match self.kind {
                LinkKind::Dictionary | LinkKind::Commentary => {
                    use bible_domain::ports::{ModuleCatalog as _, ModuleKind};
                    let dictionary = matches!(self.kind, LinkKind::Dictionary);
                    for m in app_services(cx)
                        .modules()
                        .into_iter()
                        .filter(|m| match m.kind {
                            ModuleKind::StrongsDictionary | ModuleKind::GeneralDictionary => {
                                dictionary
                            }
                            ModuleKind::Commentary => !dictionary,
                            _ => false,
                        })
                    {
                        choices.push(format!("{}/", m.id));
                    }
                }
                LinkKind::Note => {
                    let filter = self.input.read(cx).value().to_lowercase();
                    if let Some(index) = shell::notes::current(app_services(cx)) {
                        choices.extend(
                            shell::notes::list_notes(&index)
                                .unwrap_or_default()
                                .into_iter()
                                .filter(|n| {
                                    n.relpath != self.relpath
                                        && n.relpath.to_lowercase().contains(&filter)
                                })
                                .take(15)
                                .map(|n| n.relpath.trim_end_matches(".md").to_owned()),
                        );
                    }
                }
                _ => {}
            }
        }
        v_flex()
            .w_full()
            .gap_2()
            .child(Input::new(&self.input))
            .when(!choices.is_empty(), |v| {
                v.child(
                    Button::new("choose-link-target")
                        .h(px(48.))
                        .label(if matches!(self.kind, LinkKind::Note) {
                            crate::mobile::text("Найденные заметки", "Matching notes")
                        } else {
                            crate::mobile::text("Выбрать модуль", "Choose module")
                        })
                        .dropdown_menu({
                            let input = self.input.clone();
                            move |mut menu, _, _| {
                                for choice in &choices {
                                    let choice = choice.clone();
                                    let field = input.clone();
                                    menu = menu.item(
                                        crate::mobile::menu_item(choice.clone()).on_click(
                                            move |_, window, cx| {
                                                field.update(cx, |f, cx| {
                                                    f.set_value(choice.clone(), window, cx);
                                                    f.focus_handle(cx).focus(window, cx);
                                                })
                                            },
                                        ),
                                    );
                                }
                                menu.scrollable(true)
                            }
                        }),
                )
            })
            .children(
                self.error
                    .map(|error| div().text_sm().text_color(cx.theme().danger).child(error)),
            )
            .child(
                Button::new("confirm-wikilink")
                    .primary()
                    .label(crate::i18n::tr_static("Вставить"))
                    .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
            )
    }
}

pub(crate) fn preview(id: &'static str, raw: &str, relpath: &str, cx: &App) -> TextView {
    let markdown = preview_source(raw, relpath, cx);
    article::linked_text_view(TextView::markdown(id, markdown), cx)
        .scrollable(true)
        .size_full()
        .p_3()
}

pub(crate) fn preview_source(raw: &str, relpath: &str, cx: &App) -> String {
    shell::note_markup::preview_source(raw, relpath, app_services(cx))
}
