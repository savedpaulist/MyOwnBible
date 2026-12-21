use super::*;

pub(super) fn style(cx: &App) -> (Pixels, Hsla) {
    use shell::settings::ReadingCursorShape::*;
    let color = cx.theme().primary;
    let settings = app_services(cx).settings();
    let font = if settings.reading_font_size > 0. {
        settings.reading_font_size
    } else {
        14.
    };
    let height = px(font * settings.interface_scale * 1.3);
    match settings.reading_cursor_shape {
        Block => (height * 0.48, color.opacity(0.52)),
        Narrow => (height * 0.23, color.opacity(0.72)),
        Bar => (px(2.), color),
    }
}

pub(super) fn overlay(cx: &App, rtl: bool) -> Div {
    let (width, color) = style(cx);
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .when(rtl, |d| d.right_0())
        .when(!rtl, |d| d.left_0())
        .w(width)
        .max_w_full()
        .bg(color)
}

impl ReaderPanel {
    pub(super) fn reset_blink(&mut self) {
        self.blink_timer = None;
        self.cursor_hidden = false;
    }

    pub(super) fn update_blink(&mut self, cx: &mut Context<Self>) {
        let blink = {
            let settings = app_services(cx).settings();
            settings.show_reading_cursor && settings.reading_cursor_blink
        };
        if !blink || !self.active || self.reading_cursor.is_none() {
            self.reset_blink();
        } else if self.blink_timer.is_none() {
            self.blink_timer = Some(cx.spawn(async move |reader, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let _ = reader.update(cx, |reader, cx| {
                    reader.cursor_hidden = !reader.cursor_hidden;
                    reader.blink_timer = None;
                    cx.notify();
                });
            }));
        }
    }
}
