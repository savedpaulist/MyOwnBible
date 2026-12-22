//! Common chrome for secondary windows.
use gpui_kit::{
    base::{h_flex, v_flex},
    component::{
        ActiveTheme as _, Sizable as _, TitleBar,
        button::{Button, ButtonVariants as _},
    },
    *,
};
pub(crate) fn frame(title: &'static str, close_id: &'static str, cx: &App) -> Div {
    let mobile = crate::mobile::is_mobile_layout();
    v_flex()
        .size_full()
        .bg(cx.theme().background)
        .children(mobile.then(|| div().h(px(32.)).flex_shrink_0().bg(cx.theme().background)))
        .children((!mobile).then(|| {
            TitleBar::new().child(
                h_flex()
                    .h_full()
                    .px_3()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::i18n::tr(cx, title)),
            )
        }))
        .children(mobile.then(|| {
            toolbar(crate::i18n::tr(cx, title), cx).child(
                Button::new(close_id)
                    .ghost()
                    .small()
                    .w(px(crate::design::TOUCH_TARGET))
                    .h(px(crate::design::TOUCH_TARGET))
                    .icon(gpui_kit::assets::IconName::X)
                    .accessibility_label(crate::i18n::tr(cx, "Закрыть"))
                    .on_click(|_, window, _| window.remove_window()),
            )
        }))
}
pub(crate) fn options(
    cx: &App,
    desktop: Size<Pixels>,
    minimum: Size<Pixels>,
    margin: f32,
) -> WindowOptions {
    let mobile = crate::mobile::is_mobile_layout();
    let mut window_size = if mobile {
        size(px(412.0), px(820.0))
    } else {
        desktop
    };
    if let Some(display) = cx.primary_display() {
        let available = display.bounds().size;
        window_size.width = window_size.width.min(available.width * margin);
        window_size.height = window_size.height.min(available.height * margin);
    }
    let bounds = Bounds::centered(None, window_size, cx);
    if mobile {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        }
    } else {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(minimum),
            ..TitleBar::window_options()
        }
    }
}

pub(crate) fn toolbar(title: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .h(px(crate::design::TOOLBAR_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .items_center()
        .px_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(title),
        )
}
pub(crate) fn zoom_button(id: impl Into<ElementId>, zoomed: bool, cx: &App) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .w(px(crate::design::TOUCH_TARGET))
        .h(px(crate::design::TOUCH_TARGET))
        .icon(if zoomed {
            gpui_kit::assets::IconName::ZoomOut
        } else {
            gpui_kit::assets::IconName::ZoomIn
        })
        .accessibility_label(if zoomed {
            crate::i18n::tr(cx, "Восстановить размер")
        } else {
            crate::i18n::tr(cx, "Развернуть вкладку")
        })
}
pub(crate) fn confirm_delete<T: 'static>(
    title: &'static str,
    window: &mut Window,
    cx: &mut Context<T>,
    action: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) {
    let receiver = window.prompt(
        PromptLevel::Critical,
        title,
        Some(crate::i18n::tr_static("Эту операцию нельзя отменить")),
        &[
            PromptButton::new(crate::i18n::tr_static("Удалить")),
            PromptButton::cancel(crate::i18n::tr_static("Отмена")),
        ],
        cx,
    );
    cx.spawn_in(window, async move |this, window| {
        if receiver.await != Ok(0) {
            return;
        }
        let _ = this.update_in(window, |this, _, cx| action(this, cx));
    })
    .detach();
}
