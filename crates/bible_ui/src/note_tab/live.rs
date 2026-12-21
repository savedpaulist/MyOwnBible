//! Source byte offsets are shared by Markdown, GPUI selection and the undo manager.
use super::*;
use gpui_kit::base::input::TextDecoration;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::BTreeMap;

#[derive(Default)]
struct Layout {
    hidden: Vec<Range<usize>>,
    styles: Vec<TextDecoration>,
    links: Vec<(Range<usize>, String)>,
    images: Vec<(Range<usize>, String)>,
    code: Vec<Range<usize>>,
}

impl Layout {
    fn wrap(&mut self, r: Range<usize>, n: usize, style: HighlightStyle) {
        if r.len() <= 2 * n {
            return;
        }
        self.hidden.extend([r.start..r.start + n, r.end - n..r.end]);
        self.styles
            .push(TextDecoration::new(r.start + n..r.end - n, style));
    }
}

fn parse(text: &str, accent: Hsla, muted: Hsla) -> Layout {
    let mut out = Layout::default();
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let italic = HighlightStyle {
        font_style: Some(FontStyle::Italic),
        ..Default::default()
    };
    let underline = HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    let link = HighlightStyle {
        color: Some(accent),
        ..underline
    };
    let mut html = Vec::new();
    for (event, r) in Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
    {
        let src = &text[r.clone()];
        match event {
            Event::Start(Tag::Strong) => out.wrap(r, 2, bold),
            Event::Start(Tag::Emphasis) => out.wrap(r, 1, italic),
            Event::Start(Tag::Strikethrough) => out.wrap(
                r,
                if src.starts_with("~~") { 2 } else { 1 },
                HighlightStyle {
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ),
            Event::Start(Tag::Heading { .. }) => {
                let n = src.bytes().take_while(|c| *c == b'#').count();
                if n > 0 && src[n..].starts_with(' ') {
                    out.hidden.push(r.start..r.start + n + 1);
                }
                out.styles.push(TextDecoration::new(r, bold));
            }
            Event::Start(Tag::BlockQuote(_)) => out.styles.push(TextDecoration::new(
                r,
                HighlightStyle {
                    color: Some(muted),
                    ..italic
                },
            )),
            Event::Start(Tag::CodeBlock(_)) => out.code.push(r),
            Event::Code(_) => {
                out.code.push(r.clone());
                let n = src.bytes().take_while(|c| *c == b'`').count();
                out.wrap(
                    r,
                    n,
                    HighlightStyle {
                        background_color: Some(muted.opacity(0.18)),
                        ..Default::default()
                    },
                );
            }
            Event::InlineHtml(_) if matches!(src, "<u>" | "<mark>") => html.push((src, r)),
            Event::InlineHtml(_) if matches!(src, "</u>" | "</mark>") => {
                if let Some((tag, start)) = html.pop()
                    && tag[1..] == src[2..]
                {
                    let style = if tag == "<u>" {
                        underline
                    } else {
                        HighlightStyle {
                            background_color: Some(rgb(0xe4b533).opacity(0.38).into()),
                            ..Default::default()
                        }
                    };
                    out.styles
                        .push(TextDecoration::new(start.end..r.start, style));
                    out.hidden.extend([start, r]);
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                if let Some(end) = src.rfind("](") {
                    out.hidden
                        .extend([r.start..r.start + 2, r.start + end..r.end]);
                    out.images.push((r, dest_url.to_string()));
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if let Some(end) = src.rfind("](")
                    && src.starts_with('[')
                    && end > 1
                {
                    out.hidden
                        .extend([r.start..r.start + 1, r.start + end..r.end]);
                }
                out.styles.push(TextDecoration::new(r.clone(), link));
                if dest_url.starts_with("https://") || dest_url.starts_with("http://") {
                    out.links.push((r, dest_url.to_string()));
                }
            }
            Event::End(TagEnd::Paragraph) => html.clear(),
            _ => {}
        }
    }
    for wiki in shell::notes::wikilink::scan(text) {
        let r = wiki.raw_range;
        if out.code.iter().any(|c| c.contains(&r.start)) {
            continue;
        }
        let alias = text[r.clone()].find('|').map_or(2, |i| i + 1);
        out.hidden
            .extend([r.start..r.start + alias, r.end - 2..r.end]);
        out.styles.push(TextDecoration::new(r.clone(), link));
        out.links.push((r, String::new()));
    }
    out
}

impl NoteTab {
    pub(super) fn refresh_markup(
        &mut self,
        editor: &Entity<EditorState>,
        dir: &std::path::Path,
        size: f32,
        spacing: f32,
        cx: &mut Context<Self>,
    ) {
        let accent = cx.theme().link;
        let muted = cx.theme().muted_foreground;
        let key = (size, spacing, accent, muted, self.source);
        if self.styled == Some(key) {
            return;
        }
        self.styled = Some(key);
        let Some(styles) = &self.styles else { return };
        if self.source {
            self.links.clear();
            styles.clear(cx);
            editor.update(cx, |field, cx| field.clear_live_markup(cx));
            return;
        }
        let text = editor.read(cx).value();
        let layout = parse(&text, accent, muted);
        self.links = layout.links;
        styles.set(layout.styles, cx);
        let mut rows = BTreeMap::new();
        let mut media = BTreeMap::new();
        let line_height = size * 1.5 * spacing;
        for (r, url) in layout.images {
            let Some((path, width)) = note_media::resolve(dir, &url) else {
                continue;
            };
            let source = &text[r];
            let (w, h) = *self
                .media_sizes
                .entry(path.clone())
                .or_insert_with(|| image::image_dimensions(&path).unwrap_or((1, 1)));
            let height = (width as f32 * h as f32 / w.max(1) as f32).clamp(48., 640.);
            rows.insert(
                source.to_owned(),
                ((height + 40.) / line_height).ceil() as usize,
            );
            media.insert(source.to_owned(), (path, width));
        }
        let weak = editor.downgrade();
        editor.update(cx, move |field, cx| {
            field.set_live_markup(
                layout.hidden,
                rows,
                move |source, start, bounds| {
                    let (path, width) = &media[source];
                    let mut controls = h_flex().gap_1();
                    for (label, delta) in [("−", -80), ("+", 80)] {
                        let weak = weak.clone();
                        let old = source.to_owned();
                        let next = (*width as i32 + delta).clamp(80, 1600);
                        let replacement =
                            source.replace(&format!("#width={width}"), &format!("#width={next}"));
                        controls = controls.child(
                            Button::new((label, start)).small().label(label).on_click(
                                move |_, window, cx| {
                                    _ = weak.update(cx, |field, cx| {
                                        let range = start..start + old.len();
                                        if field.value().get(range.clone()) == Some(&old) {
                                            field.set_selected_range(range, cx);
                                            field.replace(replacement.clone(), window, cx);
                                            field.focus(window, cx);
                                        }
                                    });
                                },
                            ),
                        );
                    }
                    v_flex()
                        .w(bounds.width)
                        .h(bounds.height)
                        .overflow_hidden()
                        .child(
                            img(path.clone())
                                .w(px(*width as f32).min(bounds.width))
                                .h(bounds.height - px(38.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            controls.child(div().text_size(px(11.)).child(format!("{width} px"))),
                        )
                        .into_any_element()
                },
                cx,
            )
        });
    }
}

#[::core::prelude::v1::test]
fn utf8_delimiters_preserve_content_and_code() {
    let text = "## Ἀρχή\n**Мысль** и [[путь/тема|тема]] и *слово*\n\n`[[код]]`";
    let mut layout = parse(text, black(), white());
    layout.hidden.sort_by_key(|r| r.start);
    let mut display = text.to_string();
    for range in layout.hidden.into_iter().rev() {
        display.replace_range(range, "");
    }
    assert_eq!(display, "Ἀρχή\nМысль и тема и слово\n\n[[код]]");
    assert_eq!(layout.links.len(), 1);
}
