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

pub(super) fn word_text(
    id: (&'static str, usize),
    text: String,
    tab: u64,
    group: Option<u32>,
    verse: u64,
    part: u32,
    order: usize,
) -> (AnyElement, TextLayout) {
    if crate::mobile::is_mobile_layout() {
        let text = StyledText::new(text);
        let layout = text.layout().clone();
        (text.into_any_element(), layout)
    } else {
        let text = SelectableText::new(id, text)
            .document_location(tab, group, verse, part)
            .flow_selection()
            .copy_group(verse)
            .document_order(order as u64);
        let layout = text.layout();
        (text.into_any_element(), layout)
    }
}

pub(super) fn hit(layout: &TextLayout, position: Point<Pixels>) -> usize {
    layout
        .index_for_position(position)
        .unwrap_or_else(|edge| edge)
}

pub(super) fn overlay(cx: &App, layout: TextLayout, offset: usize) -> impl IntoElement {
    let (width, color) = style(cx);
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            if let Some(origin) = layout.position_for_index(offset.min(layout.len())) {
                window.paint_quad(fill(
                    Bounds::new(origin, size(width, layout.line_height())),
                    color,
                ));
            }
        },
    )
    .absolute()
    .size_full()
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
