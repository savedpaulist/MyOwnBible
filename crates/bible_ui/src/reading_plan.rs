//! Professor Horner reading plan in the left navigation.

use std::collections::{BTreeSet, HashMap};

use bible_domain::ids::ModuleId;
use bible_domain::ports::{ModuleCatalog as _, ModuleKind};
use chrono::{Datelike as _, NaiveDate, Weekday};
use gpui_kit::base::{
    Calendar, CalendarEvent, CalendarItemKind, CalendarState, Date, h_flex, v_flex,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shell::reading_plan::{ReadingPlan, ReadingPlanSection};

use crate::navigation;
use crate::services::app_services;

pub struct ReadingPlanPanel {
    plan: ReadingPlan,
    draft: Option<ReadingPlan>,
    section_name_inputs: Vec<Entity<InputState>>,
    day_calendar: Entity<CalendarState>,
    start_calendar: Entity<CalendarState>,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl ReadingPlanPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut plan = shell::reading_plan::load();
        if plan.module.is_none() {
            plan.module =
                shell::reading_plan::resolve_module(app_services(cx), &plan).map(|module| module.0);
        }
        let today = shell::reading_plan::today();
        let day_calendar = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx);
            state.apply_date(Date::Single(Some(today)));
            state
        });
        let start = parse_date(&plan.start_date).unwrap_or(today);
        let start_calendar = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx);
            state.apply_date(Date::Single(Some(start)));
            state
        });
        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe(&day_calendar, |this, _, event: &CalendarEvent, cx| {
                if matches!(event, CalendarEvent::Selected(Date::Single(Some(_)))) {
                    this.error = None;
                    cx.notify();
                }
            }),
        );
        subscriptions.push(
            cx.subscribe(&start_calendar, |this, _, event: &CalendarEvent, cx| {
                if let CalendarEvent::Selected(Date::Single(Some(date))) = event
                    && let Some(draft) = &mut this.draft
                {
                    draft.start_date = date.to_string();
                    this.error = None;
                    cx.notify();
                }
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &crate::navigation::bus(cx),
            window,
            |this, _, _: &crate::navigation::UserDataSynced, _, cx| {
                this.plan = shell::reading_plan::load();
                this.draft = None;
                this.section_name_inputs.clear();
                this.error = None;
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe(
            &navigation::bus(cx),
            |this, _, _: &navigation::ReadingPlanChanged, cx| {
                this.plan = shell::reading_plan::load();
                cx.notify();
            },
        ));
        Self {
            plan,
            draft: None,
            section_name_inputs: Vec::new(),
            day_calendar,
            start_calendar,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn selected_date(&self, cx: &App) -> NaiveDate {
        match self.day_calendar.read(cx).date() {
            Date::Single(Some(date)) => date,
            _ => shell::reading_plan::today(),
        }
    }

    fn module_options(cx: &App) -> Vec<(ModuleId, String)> {
        app_services(cx)
            .registry
            .modules()
            .into_iter()
            .filter(|module| module.kind == ModuleKind::BibleTranslation)
            .map(|module| {
                let label = module
                    .description
                    .filter(|description| !description.trim().is_empty())
                    .map_or_else(
                        || module.id.to_string(),
                        |description| format!("{} · {description}", module.id),
                    );
                (module.id, label)
            })
            .collect()
    }

    fn current_module(plan: &ReadingPlan, cx: &App) -> Option<ModuleId> {
        shell::reading_plan::resolve_module(app_services(cx), plan)
    }

    fn select_module(&mut self, module: ModuleId, editing: bool, cx: &mut Context<Self>) {
        if editing {
            if let Some(draft) = &mut self.draft {
                draft.module = Some(module.0);
            }
        } else {
            self.plan.module = Some(module.0);
            if let Err(error) = shell::reading_plan::save(&self.plan) {
                self.error = Some(format!("Не удалось сохранить модуль: {error:#}"));
            } else {
                crate::sync::local_edit(cx);
            }
        }
        cx.notify();
    }

    fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = Some(self.plan.clone());
        self.section_name_inputs = self
            .plan
            .sections
            .iter()
            .map(|section| {
                let name = section.name.clone();
                cx.new(|cx| InputState::new(window, cx).default_value(name))
            })
            .collect();
        let start = parse_date(&self.plan.start_date).unwrap_or_else(shell::reading_plan::today);
        self.start_calendar.update(cx, |calendar, cx| {
            calendar.set_date(Date::Single(Some(start)), window, cx)
        });
        self.error = None;
        cx.notify();
    }

    fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.draft = None;
        self.section_name_inputs.clear();
        self.error = None;
        cx.notify();
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(mut draft) = self.draft.clone() else {
            return;
        };
        for (section, input) in draft.sections.iter_mut().zip(&self.section_name_inputs) {
            let value = input.read(cx).value().trim().to_string();
            if !value.is_empty() {
                section.name = value;
            }
        }
        match shell::reading_plan::save(&draft) {
            Ok(()) => {
                crate::sync::local_edit(cx);
                self.plan = draft;
                self.draft = None;
                self.section_name_inputs.clear();
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    fn add_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let number = draft.sections.len() + 1;
        draft.sections.push(ReadingPlanSection {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("Секция {number}"),
            books: Vec::new(),
        });
        self.section_name_inputs.push(
            cx.new(|cx| InputState::new(window, cx).default_value(format!("Секция {number}"))),
        );
        self.error = Some("Есть пустые секции или нераспределённые книги".to_string());
        cx.notify();
    }

    fn remove_last_section(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if draft.sections.len() <= 1 {
            return;
        }
        let removed = draft.sections.pop().unwrap();
        draft
            .sections
            .last_mut()
            .unwrap()
            .books
            .extend(removed.books);
        self.section_name_inputs.pop();
        self.error = None;
        cx.notify();
    }

    fn move_book(&mut self, book: i64, target: usize, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        for section in &mut draft.sections {
            section.books.retain(|candidate| *candidate != book);
        }
        if let Some(section) = draft.sections.get_mut(target) {
            section.books.push(book);
        }
        self.error = None;
        cx.notify();
    }

    fn toggle_selected_completed(&mut self, cx: &mut Context<Self>) {
        let date = self.selected_date(cx);
        let Some(module) = Self::current_module(&self.plan, cx) else {
            self.error = Some("Выберите установленный модуль Библии".to_string());
            cx.notify();
            return;
        };
        let completed = self.plan.is_completed(&date.to_string());
        let readings = if completed {
            Vec::new()
        } else {
            match shell::reading_plan::readings_for_date(
                app_services(cx),
                &self.plan,
                &module,
                date,
            ) {
                Ok(readings) => readings,
                Err(error) => {
                    self.error = Some(format!("{error:#}"));
                    cx.notify();
                    return;
                }
            }
        };
        match shell::reading_plan::set_completed(&mut self.plan, date, readings, !completed) {
            Ok(()) => {
                self.error = None;
                navigation::bus(cx).update(cx, |_, cx| cx.emit(navigation::ReadingPlanChanged));
            }
            Err(error) => self.error = Some(format!("Не удалось сохранить отметку: {error:#}")),
        }
        cx.notify();
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let date = self.selected_date(cx);
        if date < parse_date(&self.plan.start_date).unwrap_or(date) {
            self.error = Some("Выбранная дата раньше начала плана".to_string());
            cx.notify();
            return;
        }
        if Self::current_module(&self.plan, cx).is_none() {
            self.error = Some("Выберите установленный модуль Библии".to_string());
            cx.notify();
            return;
        }
        navigation::request_open_reading_plan_day(cx, date);
    }

    fn book_labels(plan: &ReadingPlan, cx: &App) -> HashMap<i64, String> {
        let Some(module) = Self::current_module(plan, cx) else {
            return HashMap::new();
        };
        app_services(cx)
            .registry
            .lock()
            .books_of(&module)
            .into_iter()
            .map(|book| (book.book_number, book.short_name))
            .collect()
    }

    fn render_module_picker(
        &self,
        plan: &ReadingPlan,
        editing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = plan.module.clone();
        let current = selected
            .clone()
            .unwrap_or_else(|| "Выберите модуль".to_string());
        let options = Self::module_options(cx);
        let weak = cx.weak_entity();
        Button::new(if editing {
            "plan-edit-module"
        } else {
            "plan-module"
        })
        .small()
        .w_full()
        .justify_between()
        .label(current)
        .dropdown_menu(move |mut menu, _, _| {
            for (module, label) in options.iter().cloned() {
                let checked = selected.as_deref() == Some(module.0.as_str());
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                    move |_, _, cx| {
                        let _ = weak.update(cx, |panel, cx| {
                            panel.select_module(module.clone(), editing, cx)
                        });
                    },
                ));
            }
            menu
        })
        .into_any_element()
    }

    fn render_calendar(
        state: &Entity<CalendarState>,
        completed: BTreeSet<NaiveDate>,
        id: &'static str,
        _cx: &App,
    ) -> AnyElement {
        let green = hsla(0.34, 0.48, 0.42, 1.0);
        Calendar::new(id, state)
            .first_day_of_week(Weekday::Mon)
            .label(|kind, value| calendar_label(kind, value))
            .item(move |item, item_state, _, cx| {
                let item = match item_state.kind() {
                    CalendarItemKind::Previous => item.child(
                        gpui_kit::component::Icon::new(gpui_kit::assets::IconName::ChevronLeft)
                            .xsmall(),
                    ),
                    CalendarItemKind::Next => item.child(
                        gpui_kit::component::Icon::new(gpui_kit::assets::IconName::ChevronRight)
                            .xsmall(),
                    ),
                    _ => item,
                };
                let is_completed = item_state
                    .date()
                    .is_some_and(|date| completed.contains(&date));
                let mut item = item
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_sm()
                    .when(
                        matches!(
                            item_state.kind(),
                            CalendarItemKind::Day | CalendarItemKind::Weekday
                        ),
                        |item| item.size(px(34.)),
                    )
                    .when(
                        matches!(
                            item_state.kind(),
                            CalendarItemKind::Month | CalendarItemKind::Year
                        ),
                        |item| item.h(px(38.)).px_2(),
                    )
                    .when(is_completed, |item| item.bg(green).text_color(white()))
                    .when(!is_completed && item_state.is_active(), |item| {
                        item.bg(cx.theme().primary)
                            .text_color(cx.theme().primary_foreground)
                    })
                    .when(
                        item_state.is_today() && !item_state.is_active() && !is_completed,
                        |item| item.border_1().border_color(cx.theme().accent),
                    )
                    .when(item_state.is_muted(), |item| {
                        item.text_color(cx.theme().muted_foreground)
                    });
                if !item_state.is_disabled() {
                    item = item.hover(|style| style.bg(crate::ui_scale::hover_background(cx)));
                }
                item.into_any_element()
            })
            .w_full()
            .into_any_element()
    }

    fn render_main(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let date = self.selected_date(cx);
        let completed = self.plan.is_completed(&date.to_string());
        let completed_dates = self
            .plan
            .completed
            .keys()
            .filter_map(|date| parse_date(date))
            .collect::<BTreeSet<_>>();
        let missed = shell::reading_plan::earliest_missed_date(
            &self.plan,
            shell::reading_plan::today()
                .pred_opt()
                .unwrap_or_else(shell::reading_plan::today),
        );
        let plan_start =
            parse_date(&self.plan.start_date).unwrap_or_else(shell::reading_plan::today);
        let before_start = date < plan_start;
        let mut body = v_flex()
            .w_full()
            .gap_3()
            .p_3()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("План профессора Хорнера"),
                    )
                    .child(
                        Button::new("edit-reading-plan")
                            .ghost()
                            .small()
                            .icon(IconName::Settings)
                            .tooltip("Настроить план")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.begin_edit(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} глав в день · начало {}",
                        self.plan.sections.len(),
                        format_date(plan_start)
                    )),
            )
            .child(self.render_module_picker(&self.plan, false, cx))
            .child(Self::render_calendar(
                &self.day_calendar,
                completed_dates,
                "reading-plan-calendar",
                cx,
            ));
        if let Some(missed) = missed
            && missed < date
        {
            body = body.child(
                div()
                    .w_full()
                    .rounded_md()
                    .p_2()
                    .bg(cx.theme().warning.opacity(0.14))
                    .text_sm()
                    .child(format!(
                        "Есть пропущенный день: {}. Сейчас будет выгружен выбранный день {}.",
                        format_date(missed),
                        format_date(date)
                    )),
            );
        }
        body = body.child(
            Button::new("reading-plan-completed-check")
                .small()
                .w_full()
                .when(completed, |button| {
                    button.primary().icon(gpui_kit::assets::IconName::Check)
                })
                .label(if completed {
                    "Прочитано — нажмите, чтобы снять отметку"
                } else {
                    "Отметить выбранный день прочитанным"
                })
                .disabled(before_start)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_selected_completed(cx))),
        );
        body = body.child(
            Button::new("open-reading-plan-day")
                .primary()
                .large()
                .w_full()
                .label(if completed {
                    "Открыть прочитанный день"
                } else {
                    "Выгрузить план в новую вкладку"
                })
                .disabled(before_start)
                .on_click(cx.listener(|this, _, _, cx| this.open_selected(cx))),
        );
        if before_start {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("Выбранная дата раньше начала плана"),
            );
        }
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        div()
            .id("reading-plan-main-scroll")
            .size_full()
            .child(body)
            .overflow_y_scrollbar()
            .into_any_element()
    }

    fn render_editor(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = self.draft.clone() else {
            return div().into_any_element();
        };
        let labels = Self::book_labels(&draft, cx);
        let module = Self::current_module(&draft, cx);
        let mut sections = v_flex().w_full().gap_2();
        for (section_index, section) in draft.sections.iter().enumerate() {
            let chapter_total = module.as_ref().map_or(0, |module| {
                shell::reading_plan::chapter_total(app_services(cx), module, &section.books)
            });
            let section_names = draft
                .sections
                .iter()
                .map(|candidate| candidate.name.clone())
                .collect::<Vec<_>>();
            let mut books = h_flex().w_full().flex_wrap().gap_1();
            for book in &section.books {
                let book_number = *book;
                let section_names = section_names.clone();
                let label = crate::i18n::short_book(*book, cx)
                    .map(str::to_owned)
                    .or_else(|| labels.get(book).cloned())
                    .unwrap_or_else(|| format!("Книга {book}"));
                let weak = cx.weak_entity();
                books = books.child(
                    Button::new(SharedString::from(format!("plan-book-{book_number}")))
                        .xsmall()
                        .label(label)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (target, name) in section_names.iter().cloned().enumerate() {
                                let weak = weak.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!("Переместить в «{name}»"))
                                        .checked(target == section_index)
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |panel, cx| {
                                                panel.move_book(book_number, target, cx)
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                );
            }
            let name_input = self.section_name_inputs.get(section_index).cloned();
            sections = sections.child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .children(name_input.as_ref().map(Input::new)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{chapter_total} гл.")),
                            ),
                    )
                    .child(if section.books.is_empty() {
                        div()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child("Пустая секция — переместите сюда книги")
                            .into_any_element()
                    } else {
                        books.into_any_element()
                    }),
            );
        }

        let completed_dates = BTreeSet::new();
        let mut body = v_flex()
            .w_full()
            .gap_3()
            .p_3()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Настройка плана"),
                    )
                    .child(
                        Button::new("cancel-reading-plan-edit")
                            .ghost()
                            .small()
                            .icon(gpui_kit::assets::IconName::X)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_edit(cx))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Модуль Библии"),
            )
            .child(self.render_module_picker(&draft, true, cx))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Обязательная дата начала"),
            )
            .child(Self::render_calendar(
                &self.start_calendar,
                completed_dates,
                "reading-plan-start-calendar",
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Глав в день"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Одна глава из каждой секции"),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("plan-remove-section")
                                    .small()
                                    .icon(gpui_kit::assets::IconName::Minus)
                                    .disabled(draft.sections.len() <= 1)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.remove_last_section(cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(42.))
                                    .text_center()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(draft.sections.len().to_string()),
                            )
                            .child(
                                Button::new("plan-add-section")
                                    .small()
                                    .icon(gpui_kit::assets::IconName::Plus)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_section(window, cx)
                                    })),
                            ),
                    ),
            )
            .child(sections);
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .w_full()
                    .rounded_md()
                    .p_2()
                    .bg(cx.theme().danger.opacity(0.12))
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body = body.child(
            Button::new("save-reading-plan")
                .primary()
                .large()
                .w_full()
                .label("Сохранить план")
                .on_click(cx.listener(|this, _, _, cx| this.save_edit(cx))),
        );
        div()
            .id("reading-plan-editor-scroll")
            .size_full()
            .child(body)
            .overflow_y_scrollbar()
            .into_any_element()
    }
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

fn format_date(date: NaiveDate) -> String {
    format!("{:02}.{:02}.{}", date.day(), date.month(), date.year())
}

fn calendar_label(kind: CalendarItemKind, value: i32) -> SharedString {
    match kind {
        CalendarItemKind::Previous | CalendarItemKind::Next => "".into(),
        CalendarItemKind::Weekday => ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"]
            .get(value as usize)
            .copied()
            .unwrap_or("")
            .into(),
        CalendarItemKind::MonthToggle | CalendarItemKind::Month => [
            "",
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ]
        .get(value as usize)
        .copied()
        .unwrap_or("")
        .into(),
        _ => value.to_string().into(),
    }
}

impl Render for ReadingPlanPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.draft.is_some() {
            self.render_editor(cx)
        } else {
            self.render_main(cx)
        }
    }
}
