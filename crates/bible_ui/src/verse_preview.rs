//! Plain-text previews for Scripture links in rich text.

use bible_domain::content::{ContentBlock, ContentInline};
use bible_domain::ids::{ModuleId, VerseRef};
use bible_domain::link::LinkTarget;
use bible_domain::ports::VerseSource as _;
use bible_domain::ports::{ModuleCatalog as _, ModuleKind};
use gpui_kit::base::{TextView, h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::{article, bidi, services::app_services};

/// Click-to-preview link used by every parallel-reference surface. Unlike
/// generic Scripture previews, it never falls back to another translation.
pub(crate) fn parallel_link(
    id: impl Into<ElementId>,
    label: String,
    reference: VerseRef,
    module: ModuleId,
    cx: &App,
) -> AnyElement {
    gpui_kit::component::popover::Popover::new(id)
        .trigger(
            Button::new("parallel-link")
                .ghost()
                .xsmall()
                .label(label.clone())
                .text_color(cx.theme().link),
        )
        .content(move |_, window, cx| {
            let text = app_services(cx)
                .registry
                .verse_range(&module, &reference)
                .ok()
                .map(|raw| plain_text(&raw))
                .filter(|text| !text.is_empty());
            let available = text.is_some();
            let module = module.clone();
            let popup = cx.weak_entity();
            v_flex()
                .id("parallel-verse-preview")
                .gap_2()
                .p_2()
                .w((window.viewport_size().width - px(32.))
                    .min(px(420.))
                    .max(px(120.)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} · {}", label, module)),
                )
                .child(
                    div()
                        .id("parallel-preview-text")
                        .max_h(px(240.))
                        .when(
                            text.as_ref()
                                .is_some_and(|text| bidi::is_hebrew_paragraph(text)),
                            |el| el.text_right(),
                        )
                        .child(text.unwrap_or_else(|| "В текущем модуле стих отсутствует.".into()))
                        .overflow_y_scrollbar(),
                )
                .when(available, |el| el.cursor_pointer())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if available {
                        crate::navigation::request_open_book(
                            cx,
                            crate::navigation::OpenBook {
                                module: module.clone(),
                                book: reference.book,
                                chapter: Some(reference.chapter),
                                verse: Some(reference.verse),
                            },
                        );
                        let _ = popup.update(cx, |state, cx| state.dismiss(window, cx));
                    }
                })
        })
        .into_any_element()
}

pub(crate) fn parallel_group(
    group: &shell::verse_context::CrossRefGroup,
    module: &ModuleId,
    cx: &App,
) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(group.label.clone()),
        )
        .children(group.targets.iter().enumerate().map(|(index, target)| {
            h_flex()
                .id(("parallel-target-row", index))
                .gap_1()
                .items_center()
                .child(parallel_link(
                    ("parallel-target", index),
                    target.label.clone(),
                    target.reference,
                    module.clone(),
                    cx,
                ))
                .when(target.votes > 0, |row| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("({})", target.votes)),
                    )
                })
        }))
        .into_any_element()
}

pub(crate) fn parallel_button(
    id: impl Into<ElementId>,
    module: ModuleId,
    source: VerseRef,
    cx: &App,
) -> AnyElement {
    gpui_kit::component::popover::Popover::new(id)
        .trigger(
            Button::new("verse-parallels")
                .ghost()
                .xsmall()
                .child(
                    gpui_kit::component::Icon::new(gpui_kit::assets::IconName::Link2)
                        .size(crate::ui_scale::icon_size(cx)),
                )
                .accessibility_label(crate::i18n::tr_static("Параллельные места")),
        )
        .content(move |_, window, cx| {
            let location = shell::CurrentLocation {
                module: module.clone(),
                book: source.book,
                chapter: source.chapter,
                verse: source.verse,
                book_title: String::new(),
                book_short: String::new(),
            };
            let mut groups = shell::verse_context::module_cross_refs(app_services(cx), &location);
            let personal = shell::verse_context::user_cross_refs(app_services(cx), &location);
            if !personal.is_empty() {
                groups.insert(
                    0,
                    shell::verse_context::CrossRefGroup {
                        module: ModuleId("personal".into()),
                        label: "Мои параллельные места".into(),
                        targets: personal,
                    },
                );
            }
            let add_module = module.clone();
            let popup = cx.weak_entity();
            v_flex()
                .id("parallel-reference-list")
                .child(
                    Button::new("parallel-add")
                        .xsmall()
                        .ghost()
                        .icon(gpui_kit::assets::IconName::Plus)
                        .label("Добавить параллельный стих")
                        .on_click(move |_, window, cx| {
                            let _ = popup.update(cx, |state, cx| state.dismiss(window, cx));
                            crate::verse_picker::open_for_personal_cross_ref(
                                source,
                                Some(add_module.clone()),
                                window,
                                cx,
                            );
                        }),
                )
                .gap_2()
                .p_2()
                .w((window.viewport_size().width - px(32.))
                    .min(px(420.))
                    .max(px(120.)))
                .max_h((window.viewport_size().height * 0.6).min(px(480.)))
                .when(groups.is_empty(), |el| {
                    el.child("Нет параллельных мест для этого стиха.")
                })
                .children(groups.iter().enumerate().map(|(index, group)| {
                    div()
                        .id(("parallel-source", index))
                        .child(parallel_group(group, &module, cx))
                }))
                .overflow_y_scrollbar()
        })
        .into_any_element()
}

pub(crate) fn with_preview(view: TextView) -> TextView {
    with_preview_in(view, None)
}

fn with_preview_in(view: TextView, preferred: Option<ModuleId>) -> TextView {
    view.optional_link_tooltip(move |url, _, cx| {
        let LinkTarget::Bible(reference) = article::url_to_link_target(url)? else {
            return None;
        };
        Some(
            cx.new(|cx| VersePreview::new(reference, preferred.clone(), cx))
                .into(),
        )
    })
}

pub(crate) fn bible_modules(cx: &App) -> Vec<ModuleId> {
    app_services(cx)
        .registry
        .modules()
        .into_iter()
        .filter(|meta| meta.kind == ModuleKind::BibleTranslation)
        .map(|meta| meta.id)
        .collect()
}

pub(crate) fn read_clean(
    services: &shell::AppServices,
    reference: &VerseRef,
    preferred: Option<ModuleId>,
) -> Option<(ModuleId, String)> {
    candidate_modules(services, preferred)
        .into_iter()
        .find_map(|module| {
            let raw = services.registry.verse_range(&module, reference).ok()?;
            let text = plain_text(&raw);
            (!text.is_empty()).then_some((module, text))
        })
}

pub(crate) fn candidate_modules(
    services: &shell::AppServices,
    preferred: Option<ModuleId>,
) -> Vec<ModuleId> {
    let current = services
        .current_location
        .lock()
        .as_ref()
        .map(|loc| loc.module.clone());
    let mut modules: Vec<_> = preferred
        .into_iter()
        .chain(current)
        .chain(services.default_translation())
        .collect();
    modules.dedup();
    for meta in services.registry.modules() {
        if meta.kind == ModuleKind::BibleTranslation && !modules.contains(&meta.id) {
            modules.push(meta.id);
        }
    }
    modules
}

pub(crate) fn follow(reference: VerseRef, preferred: Option<ModuleId>, cx: &mut App) {
    let services = app_services(cx);
    let module = candidate_modules(services, preferred)
        .into_iter()
        .find(|module| {
            services
                .registry
                .verse_range(module, &reference)
                .is_ok_and(|text| !text.is_empty())
        });
    if let Some(module) = module {
        crate::navigation::request_open_book(
            cx,
            crate::navigation::OpenBook {
                module,
                book: reference.book,
                chapter: Some(reference.chapter),
                verse: Some(reference.verse),
            },
        );
    }
}

pub(crate) fn text_link(
    id: impl Into<ElementId>,
    label: String,
    reference: VerseRef,
    preferred: Option<ModuleId>,
    cx: &App,
) -> AnyElement {
    if crate::mobile::is_mobile_layout() {
        let preview = read_clean(app_services(cx), &reference, preferred.clone())
            .map(|(module, text)| (module.to_string(), text))
            .unwrap_or_else(|| ("Модуль".to_string(), "Стих не найден.".to_string()));
        let follow_preferred = preferred.clone();
        return gpui_kit::component::hover_card::HoverCard::new(id)
            .trigger(
                div()
                    .cursor_pointer()
                    .text_size(px(crate::ui_scale::panel_font_size(cx, 14.)))
                    .text_color(cx.theme().link)
                    .child(label),
            )
            .content(move |_, _, cx| {
                let preferred = follow_preferred.clone();
                v_flex()
                    .w(px(320.))
                    .max_h(px(240.))
                    .gap_2()
                    .p_3()
                    .cursor_pointer()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(preview.0.clone()),
                    )
                    .child(div().text_sm().child(preview.1.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().accent)
                            .child(crate::i18n::tr_static("Нажмите, чтобы перейти")),
                    )
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        follow(reference, preferred.clone(), cx)
                    })
            })
            .into_any_element();
    }
    let html = article::blocks_to_html(&[ContentBlock::Paragraph(vec![ContentInline::Link {
        target: LinkTarget::Bible(reference),
        label,
    }])]);
    with_preview_in(TextView::html(id, html), preferred.clone())
        .text_size(px(crate::ui_scale::panel_font_size(cx, 14.)))
        .on_link_click(move |_, _, _, cx| follow(reference, preferred.clone(), cx))
        .into_any_element()
}

pub(crate) fn plain_text(raw: &str) -> String {
    display_text(raw, false)
}

pub(crate) fn display_text(raw: &str, critical: bool) -> String {
    let raw = raw
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p/>", "\n")
        .replace("</p>", "\n");
    let parsed = bible_domain::verse::parse_verse_full(&raw, false, false, critical);
    let text = crate::verse_formatting::format_text(&parsed.clean_text);
    text.trim().to_owned()
}

struct VersePreview {
    reference: VerseRef,
    module: Option<ModuleId>,
    text: Option<String>,
    choosing: bool,
    error: Option<String>,
    load: Option<Task<()>>,
}

impl VersePreview {
    fn new(reference: VerseRef, preferred: Option<ModuleId>, cx: &mut Context<Self>) -> Self {
        let module = app_services(cx)
            .settings
            .read()
            .verse_preview_module
            .clone()
            .map(ModuleId);
        let mut view = Self {
            reference,
            module: None,
            text: None,
            choosing: false,
            error: None,
            load: None,
        };
        view.load(module.clone().or(preferred), module.is_some(), cx);
        view
    }

    fn load(&mut self, preferred: Option<ModuleId>, exact: bool, cx: &mut Context<Self>) {
        let services = crate::services::app_services_arc(cx);
        let reference = self.reference;
        self.text = None;
        self.module = preferred.clone();
        let job = cx.background_executor().spawn(async move {
            if exact && let Some(module) = preferred {
                let text = services
                    .registry
                    .verse_range(&module, &reference)
                    .ok()
                    .map(|raw| plain_text(&raw))
                    .filter(|text| !text.is_empty());
                return (
                    Some(module),
                    Some(text.unwrap_or_else(|| "В этом модуле стих отсутствует.".into())),
                );
            }
            match read_clean(&services, &reference, preferred) {
                Some((module, text)) => (Some(module), Some(text)),
                None => (None, Some("Стих не найден.".into())),
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let (module, text) = job.await;
            let _ = this.update(cx, |this, cx| {
                this.module = module;
                this.text = text;
                cx.notify();
            });
        }));
    }
}

impl Render for VersePreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text.as_deref().unwrap_or("Загрузка…");
        let reference = self.reference;
        let selected_module = self.module.clone();
        v_flex()
            .id("verse-link-preview")
            .cursor_pointer()
            .on_click(move |_, _, cx| follow(reference, selected_module.clone(), cx))
            .w(px(360.))
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .text_size(px(crate::ui_scale::panel_font_size(cx, 14.)))
            .occlude()
            .child(
                h_flex().child(
                    Button::new("preview-module")
                        .xsmall()
                        .outline()
                        .label(
                            self.module
                                .as_ref()
                                .map_or("Модуль", |module| module.0.as_str())
                                .to_owned(),
                        )
                        .accessibility_label(crate::i18n::tr_static(
                            "Модуль Библии для предпросмотра",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choosing = !this.choosing;
                            cx.notify();
                            cx.stop_propagation();
                        })),
                ),
            )
            .children(self.choosing.then(|| {
                v_flex()
                    .id("preview-modules")
                    .max_h(px(126.))
                    .children(
                        bible_modules(cx)
                            .into_iter()
                            .enumerate()
                            .map(|(index, module)| {
                                Button::new(("preview-module", index))
                                    .xsmall()
                                    .ghost()
                                    .justify_start()
                                    .label(module.0.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let id = module.0.clone();
                                        this.error = shell::settings::update(
                                            app_services(cx),
                                            move |settings| {
                                                settings.verse_preview_module = Some(id);
                                            },
                                        )
                                        .err()
                                        .map(|error| error.to_string());
                                        this.choosing = false;
                                        this.load(Some(module.clone()), true, cx);
                                        cx.notify();
                                        cx.stop_propagation();
                                    }))
                            }),
                    )
                    .overflow_y_scrollbar()
            }))
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_color(cx.theme().danger).child(error)),
            )
            .child(
                div()
                    .id("preview-text")
                    .max_h(px(170.))
                    .when(bidi::is_hebrew_paragraph(text), |card| card.text_right())
                    .child(text.to_owned())
                    .overflow_y_scrollbar(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::plain_text;

    #[test]
    fn preview_contains_only_verse_text() {
        assert_eq!(
            plain_text(
                "<i>В начале</i> было<S>G1510</S><m>V-IAI-3S</m> Слово.<n>сноска</n>{вариант}<br/>И Слово было у Бога."
            ),
            "В начале было Слово.\nИ Слово было у Бога.",
        );
        assert_eq!(
            plain_text("בְּרֵאשִׁית<S>H7225</S><m>N</m> &amp; Ἐν ἀρχῇ"),
            "בְּרֵאשִׁית & Ἐν ἀρχῇ",
        );
    }
}
