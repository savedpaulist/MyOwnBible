use super::*;
use crate::i18n::tr_static as tr;
use bible_domain::interlinear::Layout;
use shell::settings::{InterlinearMode as Mode, InterlinearSettings as Profile};

#[derive(Default, Clone)]
pub(super) struct Interlinear {
    module: Option<ModuleId>,
    pub(super) layout: Option<Layout>,
    profile: Profile,
    pub(super) open: bool,
    pub(super) anchor: usize,
    editing: Option<usize>,
    scale: f32,
}

fn profile(module: &ModuleId, cx: &App) -> (Option<Layout>, Profile) {
    let mut profile = app_services(cx)
        .settings
        .read()
        .interlinear
        .get(&module.0)
        .cloned()
        .unwrap_or_default();
    let mut sorted = profile.order;
    sorted.sort();
    if sorted != [0, 1, 2] {
        profile.order = [0, 1, 2];
    }
    let layout = match profile.mode {
        Mode::Auto => app_services(cx).registry.lock().interlinear_layout(module),
        Mode::Plain => None,
        Mode::OriginalFirst => Some(
            match app_services(cx).registry.lock().interlinear_layout(module) {
                Some(Layout::TranscriptionInNote) => Layout::TranscriptionInNote,
                _ => Layout::OriginalFirst,
            },
        ),
        Mode::OriginalInNote => Some(Layout::OriginalInNote),
    };
    (layout, profile)
}

pub(super) fn copy_profile(module: &ModuleId, cx: &App) -> Option<(Layout, Profile)> {
    let (layout, s) = profile(module, cx);
    layout.map(|l| (l, s))
}

pub(super) fn copy_text(raw: &str, profile: Option<&(Layout, Profile)>) -> Option<String> {
    let (layout, s) = profile?;
    let words = bible_domain::interlinear::parse(raw, *layout);
    let text = words
        .iter()
        .flat_map(|w| {
            s.order.iter().filter_map(|&i| {
                (!s.lines[i].hidden && !w.lines[i].is_empty()).then_some(w.lines[i].as_str())
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

impl Interlinear {
    pub(super) fn load(&mut self, module: &ModuleId, cx: &App) {
        if self.module.as_ref() != Some(module) {
            self.open = false;
            self.editing = None;
        }
        self.module = Some(module.clone());
        (self.layout, self.profile) = profile(module, cx);
        self.scale = app_services(cx)
            .settings
            .read()
            .interface_scale
            .clamp(0.8, 1.6);
        self.anchor = 0;
    }

    pub(super) fn continuous(&self) -> bool {
        self.layout.is_some() && self.profile.continuous
    }

    pub(super) fn change(&self, cx: &mut App, patch: impl FnOnce(&mut Profile)) {
        if let Some(module) = &self.module
            && crate::settings::SettingsPanel::persist_settings(cx, |s| {
                patch(s.interlinear.entry(module.0.clone()).or_default());
            })
        {
            navigation::notify_settings_changed(cx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &self,
        ix: usize,
        tab: u64,
        rows: &[Row],
        frame: &Frame<PreparedVerse>,
        module: &Option<ModuleId>,
        panel: &WeakEntity<ReaderPanel>,
        annotations: &shell::BookAnnotations,
        selected: &BTreeSet<(BookNumber, u16, u16)>,
        width: f32,
        cursor: Option<&ReadingCursor>,
        cx: &App,
    ) -> Option<AnyElement> {
        let Row::Verse {
            book,
            chapter,
            verse,
            book_title,
            book_short,
        } = &rows[ix]
        else {
            return None;
        };
        let mobile = crate::mobile::is_mobile_layout();
        let same =
            |row: &Row| matches!(row,Row::Verse{book:b,chapter:c,..} if b==book && c==chapter);
        // Keep list indices stable for the navigator and chapter cache. A
        // jump splits the paragraph at its destination so it can be anchored.
        if self.continuous() && ix != self.anchor && ix > 0 && same(&rows[ix - 1]) {
            return Some(div().h(px(0.)).into_any_element());
        }
        let Lookup::Ready(first) = frame.verse(ix, *verse) else {
            return None;
        };
        if first.columns.is_empty() && !self.continuous() {
            return None;
        }
        let rtl = first
            .columns
            .iter()
            .any(|w| w.lines[0].chars().any(|c| matches!(c, 'א'..='ת')));
        let s = &self.profile;
        let spacing = crate::ui_scale::line_scale(s.line_spacing);
        let mut flow = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .w_full()
            .min_w_0()
            .gap_x(px(s.gap.clamp(0., 80.) * self.scale))
            .gap_y(px(10. * self.scale * spacing))
            .when(rtl, |d| d.flex_row_reverse());
        flow = match s.row_align {
            1 => flow.justify_center(),
            2 => flow.justify_between(),
            _ => flow,
        };
        for (row_ix, row) in rows.iter().enumerate().skip(ix) {
            if row_ix != ix && (!self.continuous() || row_ix == self.anchor || !same(row)) {
                break;
            }
            let Row::Verse { verse, .. } = row else { break };
            let verse = *verse;
            let (book, chapter) = (*book, *chapter);
            let Lookup::Ready(data) = frame.verse(row_ix, verse) else {
                continue;
            };
            let marks = annotations.marks_of(chapter, verse);
            let group = bible_copy_group(book, chapter, verse);
            let menu_module = module.clone();
            let number_panel = panel.clone();
            let highlighted = mobile && selected.contains(&(book, chapter, verse));
            let title = book_title.clone();
            let short = book_short.clone();
            let number = div()
                .id(("interlinear-verse", row_ix))
                .text_xs()
                .when(mobile, |d| d.px_1().py_2())
                .text_color(cx.theme().muted_foreground)
                .child(verse.to_string())
                .context_menu(move |menu, window, cx| {
                    if mobile {
                        ReaderPanel::select_interlinear_verse(
                            &number_panel,
                            &menu_module,
                            book,
                            chapter,
                            verse,
                            &title,
                            &short,
                            cx,
                        );
                        return menu;
                    }
                    ReaderPanel::verse_context_menu(
                        menu,
                        tab,
                        &menu_module,
                        Some(book),
                        chapter,
                        verse,
                        &title,
                        &short,
                        None,
                        ReaderPanel::selected_verse_range(window, cx),
                        None,
                    )
                });
            if data.columns.is_empty() {
                flow = flow.child(number).child(data.body().to_owned());
                continue;
            }
            let mut number = Some(number);
            let has_pronunciation = data.columns.iter().any(|w| !w.lines[1].is_empty());
            let has_translation = data.columns.iter().any(|w| !w.lines[2].is_empty());
            for (i, word) in data.columns.iter().enumerate() {
                let id = row_ix * 4096 + i * 4;
                let token = word.token(i);
                let mut column = div()
                    .id(("interlinear-word", id))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .max_w(px(if mobile {
                        (210. * self.scale).min(250.)
                    } else {
                        230. * self.scale
                    }))
                    .when(mobile, |d| {
                        d.min_w(px(24.))
                            .min_h(px(crate::design::TOUCH_TARGET))
                            .py(px(2.))
                    })
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)));
                let mut color = None;
                if let Some(marks) = marks {
                    if let Some(c) = &marks.highlight {
                        column = column.bg(palette::highlight_bg(c, cx));
                    }
                    if let Some(c) = &marks.underline {
                        column = column
                            .border_b_1()
                            .border_color(palette::underline_fg(c, cx));
                    }
                    color = marks.text_color.as_deref().map(|c| palette::word_fg(c, cx));
                    for (_, kind, c) in marks
                        .words
                        .iter()
                        .filter(|(index, _, _)| *index == i as u32)
                    {
                        match kind {
                            AnnotationKind::WordColor => color = Some(palette::word_fg(c, cx)),
                            AnnotationKind::Highlight => {
                                column = column.bg(palette::highlight_bg(c, cx))
                            }
                            AnnotationKind::Underline => {
                                column = column
                                    .border_b_1()
                                    .border_color(palette::underline_fg(c, cx))
                            }
                        }
                    }
                }
                if highlighted {
                    column = column
                        .bg(cx.theme().list_active)
                        .border_1()
                        .border_color(cx.theme().accent);
                }
                if cursor.is_some_and(|c| c.matches(module, Some(book), chapter, verse, i as u32)) {
                    column = column.relative().child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(px(2.))
                            .bg(cx.theme().accent),
                    );
                }
                let empty = word
                    .lines
                    .iter()
                    .enumerate()
                    .all(|(index, t)| t.is_empty() || s.lines[index].hidden);
                for (pos, line) in s.order.iter().copied().enumerate() {
                    let style = &s.lines[line];
                    let text = &word.lines[line];
                    if style.hidden && !(line == 0 && empty)
                        || line == 1 && !has_pronunciation
                        || line == 2 && !has_translation
                    {
                        continue;
                    }
                    let size = style.size.clamp(9., 72.) * self.scale;
                    let height = px(size * spacing * if line == 0 && rtl { 1.65 } else { 1.38 });
                    if text.is_empty() {
                        // Keep baselines aligned if e.g. the article lacks a translation.
                        column = column.child(div().h(height));
                        continue;
                    }
                    let font = if style.font.is_empty() {
                        if line == 0 && rtl {
                            "Noto Serif Hebrew"
                        } else if line == 1
                            && (self.layout == Some(Layout::TranscriptionInNote)
                                || self.module.as_ref().is_some_and(|id| id.0 == "HebUNLi+"))
                        {
                            "Arial"
                        } else {
                            "Gentium Plus"
                        }
                    } else {
                        &style.font
                    };
                    let fg = color.unwrap_or_else(|| match style.color.as_str() {
                        "" => cx.theme().foreground,
                        "muted" => cx.theme().muted_foreground,
                        c => palette::word_fg(c, cx),
                    });
                    let label = div()
                        .min_w_0()
                        .text_size(px(size))
                        .line_height(height)
                        .font_family(font.to_owned())
                        .text_color(fg)
                        .when(style.bold, |d| d.font_weight(FontWeight::BOLD))
                        .when(style.italic, |d| d.italic())
                        .when(s.column_align == 1, |d| d.text_center())
                        .when(s.column_align == 2, |d| d.text_right())
                        .when(mobile, |d| d.child(text.clone()))
                        .when(!mobile, |d| {
                            d.child(
                                SelectableText::new(
                                    ("interlinear-line", id + pos),
                                    format!("{text} "),
                                )
                                .flow_selection()
                                .copy_group(group)
                                .document_order((id + pos) as u64),
                            )
                        });
                    column = column.child(label);
                }
                let target = panel.clone();
                let m = module.clone();
                let title = book_title.clone();
                let short = book_short.clone();
                let clicked = token.clone();
                let column = column.on_click(move |event, _, cx| {
                    ReaderPanel::activate_word(
                        event,
                        &clicked,
                        &m,
                        Some(book),
                        &title,
                        &short,
                        chapter,
                        verse,
                        Some(&target),
                        true,
                        cx,
                    );
                });
                let m = module.clone();
                let title = book_title.clone();
                let short = book_short.clone();
                let selection_panel = panel.clone();
                let secondary = word.strongs.iter().skip(1).cloned().collect::<Vec<_>>();
                let column = column
                    .context_menu(move |mut menu, window, cx| {
                        if mobile {
                            ReaderPanel::select_interlinear_verse(
                                &selection_panel,
                                &m,
                                book,
                                chapter,
                                verse,
                                &title,
                                &short,
                                cx,
                            );
                            return menu;
                        }
                        if let Some(module) = &m {
                            for strong in &secondary {
                                let mut extra = token.clone();
                                extra.strong = Some(strong.clone());
                                let module = module.clone();
                                let title = title.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!("Strong’s · {strong}")).on_click(
                                        move |_, _, cx| {
                                            let description = shell::describe_word(
                                                app_services(cx),
                                                &module,
                                                book,
                                                &title,
                                                chapter,
                                                verse,
                                                &extra,
                                            );
                                            navigation::request_select_word(cx, description);
                                            navigation::request_open_verse_section(
                                                cx,
                                                navigation::VerseSection::Word,
                                            );
                                        },
                                    ),
                                );
                            }
                        }
                        ReaderPanel::verse_context_menu(
                            menu,
                            tab,
                            &m,
                            Some(book),
                            chapter,
                            verse,
                            &title,
                            &short,
                            Some(token.clone()),
                            ReaderPanel::selected_verse_range(window, cx),
                            None,
                        )
                    })
                    .on_prepaint(move |bounds, _, cx| {
                        cx.global::<ReaderLineBounds>()
                            .0
                            .borrow_mut()
                            .entry(tab)
                            .or_default()
                            .insert((row_ix, id), bounds);
                    });
                if let Some(number) = number.take() {
                    flow = flow.child(
                        div()
                            .flex()
                            .flex_row()
                            .when(rtl, |d| d.flex_row_reverse())
                            .items_start()
                            .gap_1()
                            .child(number)
                            .child(column),
                    );
                } else {
                    flow = flow.child(column);
                }
            }
        }
        Some(
            div()
                .w_full()
                .px(px(if mobile { 6. } else { 12. }))
                .py_2()
                .child(flow.when(width > 0., |d| d.max_w(px(width))))
                .into_any_element(),
        )
    }
}

impl ReaderPanel {
    // Android routes a held touch through the context-menu builder. Keep
    // the standard selection toolbar, including multi-verse actions.
    #[allow(clippy::too_many_arguments)]
    fn select_interlinear_verse(
        panel: &WeakEntity<Self>,
        module: &Option<ModuleId>,
        book: BookNumber,
        chapter: u16,
        verse: u16,
        title: &str,
        short: &str,
        cx: &mut App,
    ) {
        let _ = panel.update(cx, |reader, cx| {
            reader.begin_mobile_verse_selection(book, chapter, verse, cx)
        });
        if let Some(module) = module {
            navigation::request_activate_verse(
                cx,
                navigation::VerseActivated {
                    module: module.clone(),
                    book,
                    book_title: title.into(),
                    book_short: short.into(),
                    chapter,
                    verse,
                },
            );
        }
    }

    pub(super) fn interlinear_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("interlinear-settings")
            .ghost()
            .small()
            .icon(gpui_kit::component::IconName::Settings)
            .accessibility_label(tr("Подстрочник"))
            .when(crate::mobile::is_mobile_layout(), |b| {
                b.w(px(crate::design::TOUCH_TARGET))
                    .h(px(crate::design::TOUCH_TARGET))
            })
            .when(!crate::mobile::is_mobile_layout(), |b| {
                b.tooltip(tr("Подстрочник"))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.word_preview = None;
                this.interlinear.open = !this.interlinear.open;
                cx.notify();
            }))
    }

    fn option(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        patch: impl Fn(&mut Profile) + 'static,
    ) -> Button {
        let state = self.interlinear.clone();
        Button::new(id)
            .small()
            .when(crate::mobile::is_mobile_layout(), |b| {
                b.min_w(px(crate::design::TOUCH_TARGET))
                    .h(px(crate::design::TOUCH_TARGET))
            })
            .label(label)
            .on_click(move |_, _, cx| state.change(cx, &patch))
    }

    fn choices(
        &self,
        id: &'static str,
        label: String,
        items: Vec<String>,
        selected: usize,
        apply: impl Fn(&mut Profile, usize) + 'static,
    ) -> AnyElement {
        let state = self.interlinear.clone();
        let apply = Rc::new(apply);
        Button::new(id)
            .small()
            .when(crate::mobile::is_mobile_layout(), |b| {
                b.h(px(crate::design::TOUCH_TARGET))
            })
            .when(id == "il-font", |b| b.w(px(134.)).overflow_hidden())
            .label(label)
            .dropdown_menu(move |mut menu, _, _| {
                if items.len() > 10 {
                    menu = menu.scrollable(true).max_h(px(320.));
                }
                for (i, name) in items.iter().enumerate() {
                    let state = state.clone();
                    let apply = apply.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(i == selected)
                            .on_click(move |_, _, cx| state.change(cx, |s| apply(s, i))),
                    );
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn interlinear_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let mobile = crate::mobile::is_mobile_layout();
        let s = &self.interlinear.profile;
        let names = |items: &[&'static str]| {
            items
                .iter()
                .map(|name| tr(name).to_string())
                .collect::<Vec<_>>()
        };
        let modes = [
            Mode::Auto,
            Mode::Plain,
            Mode::OriginalFirst,
            Mode::OriginalInNote,
        ];
        let mode = modes.iter().position(|m| *m == s.mode).unwrap_or_default();
        let labels = names(&[
            "Авто",
            "Обычный текст",
            "Оригинал в тексте",
            "Оригинал в примечании",
        ]);
        let row = || h_flex().flex_wrap().items_center().gap_1().w_full();
        let mut panel = v_flex()
            .w_full()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .gap_1()
            .text_xs()
            .bg(cx.theme().secondary)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                row()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                            "{} · {}",
                            tr("Подстрочник"),
                            self.module
                                .as_ref()
                                .map(ToString::to_string)
                                .unwrap_or_default()
                        )))
                    .child(self.choices(
                        "il-mode",
                        labels[mode].clone(),
                        labels,
                        mode,
                        move |s, i| s.mode = modes[i],
                    ))
                    .child(self.option("il-reset", tr("Сбросить"), |s| {
                        *s = Profile::default()
                    })),
            );
        if self.interlinear.layout.is_none() {
            return panel.into_any_element();
        }
        let labels = names(&["Оригинал", "Произношение", "Перевод"]);
        if mobile {
            let mut tabs = row();
            for index in std::iter::once(None).chain(s.order.into_iter().map(Some)) {
                let title = index
                    .map(|i| labels[i].clone())
                    .unwrap_or_else(|| tr("Общие").to_owned());
                tabs = tabs.child(
                    Button::new(("il-tab", index.unwrap_or(3)))
                        .small()
                        .px_1()
                        .h(px(crate::design::TOUCH_TARGET))
                        .label(title)
                        .when(self.interlinear.editing != index, |b| b.ghost())
                        .on_click(cx.listener(move |reader, _, _, cx| {
                            reader.interlinear.editing = index;
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(tabs);
        }
        let align = names(&["Слева", "По центру", "Справа"]);
        let flow = names(&["По направлению текста", "По центру", "По ширине"]);
        if !mobile || self.interlinear.editing.is_none() {
            panel = panel.child(
                row()
                    .child(self.choices(
                        "il-align",
                        format!("{} · {}", tr("Столбик"), align[s.column_align.min(2)]),
                        align,
                        s.column_align,
                        |s, i| s.column_align = i,
                    ))
                    .child(self.choices(
                        "il-flow",
                        format!("{} · {}", tr("Строка"), flow[s.row_align.min(2)]),
                        flow,
                        s.row_align,
                        |s, i| s.row_align = i,
                    ))
                    .child(self.option(
                        "il-cont",
                        tr(if s.continuous {
                            "Сплошной текст"
                        } else {
                            "Стихи с новой строки"
                        }),
                        |s| s.continuous = !s.continuous,
                    ))
                    .child(
                        self.choices(
                            "il-spacing",
                            format!(
                                "{} · {:.0}%",
                                tr("Межстрочное расстояние"),
                                s.line_spacing * 100.
                            ),
                            crate::ui_scale::LINE_SCALES
                                .iter()
                                .map(|n| format!("{n}%"))
                                .collect(),
                            crate::ui_scale::LINE_SCALES
                                .iter()
                                .position(|&n| n == (s.line_spacing * 100.).round() as u16)
                                .unwrap_or(2),
                            |s, i| s.line_spacing = crate::ui_scale::LINE_SCALES[i] as f32 / 100.,
                        ),
                    )
                    .child(tr("Между столбиками"))
                    .child(self.option("il-gap-minus", "−", |s| s.gap = (s.gap - 2.).max(0.)))
                    .child(format!("{:.0}", s.gap))
                    .child(self.option("il-gap-plus", "+", |s| s.gap = (s.gap + 2.).min(80.))),
            );
            if mobile {
                return panel.into_any_element();
            }
        }
        let mut fonts = cx.text_system().all_font_names();
        fonts.sort();
        fonts.dedup();
        fonts.insert(0, tr("Авто").to_owned());
        let keys = [
            "", "muted", "blue", "green", "orange", "purple", "pink", "yellow",
        ];
        for (pos, i) in s.order.iter().copied().enumerate() {
            if mobile && self.interlinear.editing != Some(i) {
                continue;
            }
            let line = &s.lines[i];
            let colors = names(&[
                "Цвет темы",
                "Приглушённый",
                "Синий",
                "Зелёный",
                "Оранжевый",
                "Фиолетовый",
                "Розовый",
                "Жёлтый",
            ]);
            let index = keys.iter().position(|k| *k == line.color).unwrap_or(0);
            let font_index = fonts.iter().position(|f| *f == line.font).unwrap_or(0);
            let choices = fonts.clone();
            let style = row()
                .id(("il-style", i))
                .child(div().w(px(100.)).child(labels[i].clone()))
                .child(
                    self.option("il-up", "↑", move |s| {
                        s.order.swap(pos, pos.saturating_sub(1))
                    })
                    .disabled(pos == 0),
                )
                .child(
                    self.option("il-down", "↓", move |s| {
                        s.order.swap(pos, (pos + 1).min(2))
                    })
                    .disabled(pos == 2),
                )
                .child(
                    self.option(
                        "il-visible",
                        tr(if line.hidden {
                            "Показать"
                        } else {
                            "Скрыть"
                        }),
                        move |s| s.lines[i].hidden = !s.lines[i].hidden,
                    )
                    .disabled(!line.hidden && s.lines.iter().filter(|l| !l.hidden).count() == 1),
                )
                .child(self.choices(
                    "il-font",
                    fonts[font_index].clone(),
                    fonts.clone(),
                    font_index,
                    move |s, n| {
                        s.lines[i].font = if n == 0 {
                            String::new()
                        } else {
                            choices[n].clone()
                        }
                    },
                ))
                .child(self.option("il-minus", "−", move |s| {
                    s.lines[i].size = (s.lines[i].size - 1.).max(9.)
                }))
                .child(format!("{:.0}", line.size))
                .child(self.option("il-plus", "+", move |s| {
                    s.lines[i].size = (s.lines[i].size + 1.).min(72.)
                }))
                .child(
                    self.option("il-bold", "B", move |s| s.lines[i].bold = !s.lines[i].bold)
                        .when(!line.bold, |b| b.ghost())
                        .tooltip(tr("Жирный")),
                )
                .child(
                    self.option("il-italic", "I", move |s| {
                        s.lines[i].italic = !s.lines[i].italic
                    })
                    .when(!line.italic, |b| b.ghost())
                    .tooltip(tr("Курсив")),
                )
                .child(self.choices(
                    "il-color",
                    colors[index].clone(),
                    colors,
                    index,
                    move |s, n| s.lines[i].color = keys[n].into(),
                ));
            panel = panel.child(style);
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, Profile, copy_text};
    #[test]
    fn copy_uses_visible_rows_in_module_order() {
        let raw = "אָב <S>1</S> <n>{ав} <e>отец</e></n> אֵת <S>853</S> <n>{эт} <e>»</e></n>";
        let mut profile = Profile {
            order: [2, 0, 1],
            ..Default::default()
        };
        profile.lines[1].hidden = true;
        assert_eq!(
            copy_text(raw, Some(&(Layout::OriginalFirst, profile))).as_deref(),
            Some("отец אָב » אֵת")
        );
        assert_eq!(copy_text(raw, None), None);
    }
}
