//! Окно графика употребляемости выбранного слова в текущем переводе.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::services::app_services_arc;

pub fn open_word_usage(description: shell::WordDescription, cx: &mut App) {
    crate::navigation::request_open_mobile_usage(description, cx);
}

pub(crate) struct UsageWindow {
    description: shell::WordDescription,
    result: Option<Result<shell::WordUsageViewModel, String>>,
    selected_book: Option<bible_domain::ids::BookNumber>,
    _task: Task<()>,
    _settings: Subscription,
}

impl UsageWindow {
    pub(crate) fn new(
        description: shell::WordDescription,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let services = app_services_arc(cx);
        let request = description.clone();
        let settings = cx.subscribe_in(
            &crate::navigation::bus(cx),
            window,
            |_, _, _: &crate::navigation::SettingsChanged, _, cx| cx.notify(),
        );
        let task = cx.spawn_in(window, async move |this, window| {
            let result = window
                .background_executor()
                .spawn(async move {
                    shell::word_usage(&services, &request).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update_in(window, |this, _, cx| {
                this.selected_book = result
                    .as_ref()
                    .ok()
                    .and_then(|model| model.books.first())
                    .map(|book| book.book);
                this.result = Some(result);
                cx.notify();
            });
        });
        Self {
            description,
            result: None,
            selected_book: None,
            _task: task,
            _settings: settings,
        }
    }

    fn typography(cx: &App) -> (String, f32, f32) {
        let services = app_services_arc(cx);
        let settings = services.settings();
        let font_size =
            if settings.usage_chart_font_size.is_finite() && settings.usage_chart_font_size > 0.0 {
                settings.usage_chart_font_size.clamp(10.0, 40.0)
            } else {
                settings.ui_font_size.clamp(10.0, 40.0)
            };
        (
            settings.usage_chart_font_family.clone(),
            font_size,
            font_size / 16.0,
        )
    }

    fn chart(
        &self,
        model: &shell::WordUsageViewModel,
        font_scale: f32,
        mobile: bool,
        available: f32,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let maximum = model
            .books
            .iter()
            .map(|book| book.count)
            .max()
            .unwrap_or(0)
            .max(1);
        let chart_height = if mobile {
            (available / 3. - 54.).clamp(72., 220.)
        } else {
            150.
        };
        let mut bars = h_flex()
            .h(px(chart_height + 54.0))
            .items_end()
            .gap_2()
            .px_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for book in &model.books {
            let fraction = book.count as f32 / maximum as f32;
            let bar_height = (fraction * chart_height).max(if book.count > 0 { 3.0 } else { 0.0 });
            let book_number = book.book;
            let selected = self.selected_book == Some(book_number);
            let weak = weak.clone();
            let bar = Button::new(("usage-bar", book.book.0 as usize))
                .ghost()
                .p_0()
                .w(px(if mobile { 36. } else { 30. }))
                .accessibility_label(format!("{} · {}", book.short_name, book.count))
                .h(px(bar_height))
                .min_h(px(4.0))
                .child(
                    div()
                        .size_full()
                        .rounded_t_md()
                        .bg(if selected {
                            cx.theme().primary
                        } else {
                            cx.theme().accent
                        })
                        .hover(|style| style.bg(cx.theme().primary)),
                )
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.selected_book = Some(book_number);
                        cx.notify();
                    });
                });
            bars = bars.child(
                v_flex()
                    .id(ElementId::Name(
                        format!("usage-book-{}", book.book.0).into(),
                    ))
                    .w(px(if mobile { 48. } else { 44. }))
                    .h_full()
                    .flex_shrink_0()
                    .justify_end()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(11.0 * font_scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(if selected && mobile {
                                format!("✓ {}", book.count)
                            } else {
                                book.count.to_string()
                            }),
                    )
                    .child(bar)
                    .child(
                        div()
                            .h(px(34.))
                            .text_size(px(11.0 * font_scale))
                            .text_center()
                            .text_color(cx.theme().muted_foreground)
                            .child(book.short_name.clone()),
                    ),
            );
        }
        h_flex()
            .w_full()
            .min_h_0()
            .child(
                v_flex()
                    .w(px(46.))
                    .h(px(chart_height + 54.0))
                    .flex_shrink_0()
                    .justify_between()
                    .items_end()
                    .pr_2()
                    .pb(px(38.0))
                    .text_size(px(11.0 * font_scale))
                    .text_color(cx.theme().muted_foreground)
                    .child(maximum.to_string())
                    .child((maximum / 2).to_string())
                    .child("0"),
            )
            .child(div().flex_1().min_w_0().overflow_x_scrollbar().child(bars))
            .into_any_element()
    }

    fn selected_hits(
        &self,
        model: &shell::WordUsageViewModel,
        font_scale: f32,
        cx: &App,
    ) -> AnyElement {
        let Some(book) = self
            .selected_book
            .and_then(|selected| model.books.iter().find(|book| book.book == selected))
        else {
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child(crate::i18n::tr_static(
                    "Нажмите на столбик, чтобы показать стихи",
                ))
                .into_any_element();
        };

        let mut list = v_flex()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_baseline()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .child(
                        div()
                            .text_size(px(15.0 * font_scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(book.long_name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0 * font_scale))
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::i18n::message("{} стихов", book.hits.len())),
                    ),
            );
        let mut verses = v_flex().w_full().gap_1().px_1().pb_2();
        for hit in &book.hits {
            let request = crate::navigation::OpenBook::at(
                model.module.clone(),
                book.book,
                hit.chapter,
                hit.verse,
            );
            let label = format!("{} {}:{}", book.short_name, hit.chapter, hit.verse);
            let occurrence_suffix = (hit.occurrences > 1)
                .then(|| format!(" · ×{}", hit.occurrences))
                .unwrap_or_default();
            verses = verses.child(
                v_flex()
                    .id(ElementId::Name(
                        format!("usage-hit-{}-{}-{}", book.book.0, hit.chapter, hit.verse).into(),
                    ))
                    .w_full()
                    .min_w_0()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::ui_scale::hover_background(cx)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{label}{occurrence_suffix}")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0 * font_scale))
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::verse_formatting::format_text(&hit.text)),
                    )
                    .on_click(move |_, _, cx| {
                        crate::navigation::request_open_book_in_new_tab(cx, request.clone());
                    }),
            );
        }
        list = list.child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(verses),
        );
        list.into_any_element()
    }
}

impl Render for UsageWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = app_services_arc(cx)
            .settings()
            .interface_scale
            .clamp(0.8, 1.6);
        window.set_rem_size(px(16.0 * scale));
        let (chart_font, chart_font_size, chart_font_scale) = Self::typography(cx);
        let mobile = crate::mobile::is_mobile_layout();
        let title = crate::i18n::message("Употребляемость: {}", &self.description.word);
        let body = match &self.result {
            None => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    gpui_kit::component::progress::ProgressCircle::new("usage-loading")
                        .loading(true),
                )
                .child(crate::i18n::tr_static(
                    "Подсчитываю употребления во всём модуле…",
                ))
                .into_any_element(),
            Some(Err(error)) => div()
                .p_4()
                .text_color(cx.theme().danger)
                .child(crate::i18n::error_message(error))
                .into_any_element(),
            Some(Ok(model)) => v_flex()
                .size_full()
                .min_h_0()
                .when(mobile, |body| body.p_2().gap_2())
                .when(!mobile, |body| body.p_4().gap_3())
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_baseline()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(20.0 * chart_font_scale))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} · {}", model.query, model.module)),
                        )
                        .child(div().text_color(cx.theme().muted_foreground).child(
                            crate::i18n::pair(
                                "Всего: {} · поиск {}",
                                model.total,
                                if model.uses_strong {
                                    crate::i18n::tr_static("по Strong’s")
                                } else {
                                    crate::i18n::tr_static("по точному слову")
                                },
                            ),
                        )),
                )
                .child(self.chart(
                    model,
                    chart_font_scale,
                    mobile,
                    window.viewport_size().height / px(1.),
                    cx.entity().downgrade(),
                    cx,
                ))
                .child(self.selected_hits(model, chart_font_scale, cx))
                .into_any_element(),
        };
        let mut root = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_size(px(chart_font_size))
            .child(
                crate::panel_window::toolbar(title.clone(), cx).child(
                    Button::new("close-mobile-usage")
                        .ghost()
                        .small()
                        .w(px(crate::design::TOUCH_TARGET))
                        .h(px(crate::design::TOUCH_TARGET))
                        .icon(gpui_kit::assets::IconName::X)
                        .accessibility_label(crate::i18n::tr(cx, "Закрыть"))
                        .on_click(|_, _, cx| crate::navigation::request_close_mobile_usage(cx)),
                ),
            )
            .child(body);
        if !chart_font.is_empty() {
            root = root.font_family(chart_font);
        }
        root
    }
}
