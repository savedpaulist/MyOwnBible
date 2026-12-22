use std::{cell::Cell, rc::Rc, sync::Arc};

use shell::settings::TabSize;

use gpui_kit::base::{ResizeHandleContext, h_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dock::{
    AnyDrag, BasePanelView, DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin,
    DragPanel, DropIndicator, InsertTarget, NodeId, PaneRef, PanelHandle, PanelState,
    TabGroupContext, TabGroupRenderer,
};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Selectable as _, Sizable as _, Size as ControlSize,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::{
    context::ContextPanel, reader::ReaderPanel, services::app_services, workspace::WorkspaceView,
};

#[derive(Clone, Copy)]
pub(crate) enum NewTab {
    Bible,
    Dictionary,
    Note,
}

pub(crate) fn dock_area(
    id: &'static str,
    version: usize,
    window: &mut Window,
    cx: &mut Context<WorkspaceView>,
) -> (Entity<DockArea>, Rc<DockSkin>) {
    let workspace = cx.weak_entity();
    let mut skin = None;
    let area = cx.new(|cx| {
        let base = DockSkin::new(cx);
        skin = Some(base.clone());
        let area = cx.weak_entity();
        let tabs = Rc::new(WorkspaceTabBar {
            base: base.tab_group_renderer(),
            area: area.clone(),
            workspace,
        });
        DockArea::new(id, Some(version), window, cx).with_renderer(Rc::new(WorkspaceDock {
            base,
            tabs,
            area,
        }))
    });
    (area, skin.expect("dock skin initialized"))
}

struct WorkspaceDock {
    base: Rc<DockSkin>,
    tabs: Rc<WorkspaceTabBar>,
    area: WeakEntity<DockArea>,
}

impl DockAreaRenderer for WorkspaceDock {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.base.frame(window, cx)
    }
    fn split_frame(
        &self,
        node: NodeId,
        axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.base.split_frame(node, axis, window, cx)
    }
    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.base.center_frame(window, cx)
    }
    fn render_split_handle(
        &self,
        handle: &ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.base.render_split_handle(handle, window, cx)
    }
    fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
        self.base.closed_dock_extent(placement)
    }
    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let rendered = self.base.render_dock(dock, content, window, cx);
        if !crate::mobile::is_mobile_layout()
            || dock.placement() != DockPlacement::Bottom
            || !dock.is_open()
        {
            return rendered;
        }

        let dock = dock.clone();
        let area = self.area.clone();
        let touch_layer = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let dock = dock.clone();
                let area = area.clone();
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    if event.phase == TouchPhase::Started {
                        if !hitbox.is_hovered_at(event.start_position, window) {
                            return;
                        }
                        let Some(area) = area.upgrade() else {
                            return;
                        };
                        window.prevent_default();
                        window.capture_long_press(&area);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    match event.phase {
                        TouchPhase::Started | TouchPhase::Moved => {
                            // DockArea expects an absolute pointer position and
                            // performs all min/max clamping itself. Feeding it
                            // a synthetic viewport-relative height made the
                            // bottom panel appear immovable below the title bar.
                            dock.resize_to(event.position, window, cx);
                        }
                        TouchPhase::Ended | TouchPhase::Cancelled => {
                            dock.end_resize(window, cx);
                        }
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        // Keep the two header buttons clickable; the remaining wide blank
        // part of the top edge is the long-press resize handle.
        .right(px(100.))
        .h(px(crate::design::TOOLBAR_HEIGHT));
        div()
            .relative()
            .size_full()
            .child(rendered)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(8.))
                    .bg(cx.theme().border),
            )
            .child(touch_layer)
            .into_any_element()
    }
    fn build_placeholder(
        &self,
        state: &PanelState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<dyn BasePanelView>> {
        self.base.build_placeholder(state, window, cx)
    }
    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        self.tabs.clone()
    }
}

struct WorkspaceTabBar {
    base: Rc<dyn TabGroupRenderer>,
    area: WeakEntity<DockArea>,
    workspace: WeakEntity<WorkspaceView>,
}

fn panel_title(panel: &Arc<dyn BasePanelView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let color = panel
        .view()
        .downcast::<ReaderPanel>()
        .ok()
        .and_then(|r| r.read(cx).group_color(cx));
    let title = match PanelHandle::of(panel) {
        Some(handle) => match handle.tab_name(cx) {
            Some(name) => name.into_any_element(),
            None => handle.title(window, cx),
        },
        None => panel.panel_name(cx).into_any_element(),
    };
    if let Some(color) = color {
        h_flex()
            .min_w_0()
            .gap_1()
            .child(div().flex_none().size(px(9.)).rounded_full().bg(color))
            .child(div().min_w_0().truncate().child(title))
            .into_any_element()
    } else {
        title
    }
}

fn center_tab_group_count(area: &DockArea) -> usize {
    area.layout(DockPlacement::Center)
        .map(|tree| {
            tree.node_ids()
                .into_iter()
                .filter(|node| {
                    tree.find_node(*node)
                        .is_some_and(|node| matches!(node.kind(), PaneRef::Tabs { .. }))
                })
                .count()
        })
        .unwrap_or_default()
}

/// Collapse the centre split into the selected tab group without removing
/// any panels. Moving panels through the dock API preserves their entities,
/// navigation history, editor state, and persisted tab order.
fn merge_center_into(
    area: &WeakEntity<DockArea>,
    target: NodeId,
    window: &mut Window,
    cx: &mut App,
) {
    let _ = area.update(cx, |area, cx| {
        let moving = area
            .layout(DockPlacement::Center)
            .map(|tree| {
                tree.panels()
                    .filter(|panel| tree.find_panel_node(*panel) != Some(target))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        for panel in moving {
            area.move_panel(
                panel,
                InsertTarget::Tabs {
                    node: target,
                    ix: None,
                    activate: false,
                },
                window,
                cx,
            );
        }
    });
}

struct TabDragPreview(Arc<dyn BasePanelView>);

impl Render for TabDragPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .max_w(px(200.))
            .truncate()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_active)
            .child(panel_title(&self.0, window, cx))
    }
}

fn sized_tabs(
    group: &TabGroupContext,
    size: ControlSize,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let scroll = window.use_keyed_state(
        ("workspace-tab-scroll", group.node().as_u64()),
        cx,
        |_, _| (ScrollHandle::new(), Cell::new(None)),
    );
    let (handle, previous) = scroll.read(cx);
    let active = group.active_ix();
    let visible_index = group
        .panels()
        .iter()
        .take(active)
        .filter(|panel| panel.visible(cx))
        .count();
    if previous.replace(Some(active)) != Some(active) {
        handle.scroll_to_item(visible_index);
    }
    let handle = handle.clone();
    let active_panel = group.active_panel().cloned();
    let mobile = crate::mobile::is_mobile_layout();
    let selected = active_panel.as_ref().map(|panel| panel.panel_id(cx));
    let visible: Vec<_> = group
        .panels()
        .iter()
        .enumerate()
        .filter(|(_, panel)| panel.visible(cx))
        .collect();
    let tabs = visible
        .into_iter()
        .enumerate()
        .map(|(visible_index, (index, panel))| {
            let id = panel.panel_id(cx);
            let title = panel_title(panel, window, cx);
            let width = if crate::mobile::is_mobile_layout() {
                crate::design::MOBILE_TAB_WIDTH
            } else {
                crate::design::DESKTOP_TAB_WIDTH
            };
            let is_selected = selected == Some(id);
            let tab_font = window.text_style().font();
            let tab_font_id = window.text_system().resolve_font(&tab_font);
            let tab_font_size = window.rem_size() * 0.875;
            let compact_title_width = window
                .text_system()
                .ch_width(tab_font_id, tab_font_size)
                .unwrap_or(tab_font_size * 0.5)
                * 6.;
            let closable = group.is_panel_closable(id, cx);
            let close_button = (closable && !mobile).then(|| {
                let group = group.clone();
                Button::new(("workspace-sized-tab-close", index))
                    .ghost()
                    .xsmall()
                    .when(mobile, |button| button.w(px(28.)).h(px(28.)))
                    .icon(gpui_kit::assets::IconName::X)
                    .accessibility_label(crate::i18n::tr(cx, "Закрыть вкладку"))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        group.close(id, window, cx);
                    })
            });
            let tab_content = h_flex()
                .min_w_0()
                .max_w(px(width))
                .h(if mobile { px(48.) } else { px(30.) })
                .gap(px(2.))
                .pl(if mobile { px(4.) } else { px(8.) })
                .pr(px(2.))
                .border_1()
                .border_color(if is_selected {
                    cx.theme().primary.opacity(0.65)
                } else {
                    cx.theme().border.opacity(0.8)
                })
                .rounded_md()
                .bg(if is_selected {
                    cx.theme().tab_active
                } else {
                    cx.theme().secondary.opacity(0.58)
                })
                .child(
                    div()
                        .min_w_0()
                        .when(mobile, |title| title.min_w(compact_title_width))
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(title),
                )
                .children(close_button);
            Tab::new()
                .min_w_0()
                .max_w(px(width))
                .flex_shrink_0()
                .overflow_hidden()
                .child(tab_content)
                .selected(is_selected)
                // Underline TabBar adds a size-dependent native gap. Cancel
                // it so the actual space between our cards is exactly 1 px.
                .when(visible_index > 0, |tab| {
                    let native_gap = match size {
                        ControlSize::XSmall => 10.,
                        ControlSize::Small => 12.,
                        ControlSize::Large => 20.,
                        _ => 16.,
                    };
                    tab.ml(px(1. - native_gap))
                })
                .when(closable, |tab| {
                    let group = group.clone();
                    tab.on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                        cx.stop_propagation();
                        group.close(id, window, cx);
                    })
                })
                .on_click({
                    let group = group.clone();
                    move |_, window, cx| group.select_tab(index, window, cx)
                })
                .when_some(
                    group
                        .is_draggable()
                        .then(|| group.drag_panel(index, cx))
                        .flatten(),
                    |tab, drag| {
                        let panel = panel.clone();
                        tab.on_drag(drag, move |drag, offset, _, cx| {
                            cx.stop_propagation();
                            drag.set_drag_offset(offset);
                            cx.new(|_| TabDragPreview(panel.clone()))
                        })
                    },
                )
                .when(group.is_droppable(), |tab| {
                    tab.drag_over::<DragPanel>(|tab, _, _, cx| {
                        tab.bg(cx.theme().tokens.drop_target)
                    })
                    .on_drop({
                        let group = group.clone();
                        move |drag: &DragPanel, window, cx| {
                            cx.stop_propagation();
                            group.drop_panel(drag.clone(), Some(index), true, window, cx);
                        }
                    })
                    .drag_over::<AnyDrag>(|tab, _, _, cx| tab.bg(cx.theme().tokens.drop_target))
                    .on_drop({
                        let group = group.clone();
                        move |drag: &AnyDrag, window, cx| {
                            cx.stop_propagation();
                            group.drop_item(drag.clone(), None, window, cx);
                        }
                    })
                })
        })
        .collect::<Vec<_>>();
    let drop_target = div()
        .id("workspace-tab-end")
        .h_full()
        .flex_shrink_0()
        .w(px(2.))
        .when(group.is_droppable(), |target| {
            target
                .drag_over::<DragPanel>(|target, _, _, cx| target.bg(cx.theme().tokens.drop_target))
                .on_drop({
                    let group = group.clone();
                    move |drag: &DragPanel, window, cx| {
                        cx.stop_propagation();
                        let index = (drag.source() == group.node())
                            .then(|| group.panels().len().saturating_sub(1));
                        group.drop_panel(drag.clone(), index, false, window, cx);
                    }
                })
                .drag_over::<AnyDrag>(|target, _, _, cx| target.bg(cx.theme().tokens.drop_target))
                .on_drop({
                    let group = group.clone();
                    move |drag: &AnyDrag, window, cx| {
                        cx.stop_propagation();
                        group.drop_item(drag.clone(), None, window, cx);
                    }
                })
        });
    let suffix = active_panel
        .as_ref()
        .and_then(PanelHandle::of)
        .map(|panel| {
            let panel = panel.panel();
            let zoom = panel.zoomable(cx) && panel.zoom_control(cx).is_some();
            let can_close = group.is_closable();
            let group = group.clone();
            h_flex()
                .gap_1()
                .px_2()
                .items_center()
                .children(panel.title_suffix(window, cx))
                .children(panel.toolbar_buttons(window, cx).into_iter().flatten())
                .children((!crate::mobile::is_mobile_layout()).then(|| {
                    Button::new("workspace-sized-tab-menu")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Ellipsis)
                        .accessibility_label(crate::i18n::tr(cx, "Действия вкладки"))
                        .dropdown_menu(move |mut menu, window, cx| {
                            menu = panel.dropdown_menu(menu, window, cx);
                            if zoom || group.is_zoomed() {
                                let group = group.clone();
                                let label = if group.is_zoomed() {
                                    crate::i18n::tr(cx, "Восстановить размер")
                                } else {
                                    crate::i18n::tr(cx, "Развернуть вкладку")
                                };
                                menu =
                                    menu.item(crate::mobile::menu_item(label).on_click(
                                        move |_, window, cx| group.toggle_zoom(window, cx),
                                    ));
                            }
                            if can_close {
                                let id = panel.panel_id(cx);
                                let group = group.clone();
                                menu = menu.item(
                                    crate::mobile::menu_item(crate::i18n::tr(
                                        cx,
                                        "Закрыть вкладку",
                                    ))
                                    .on_click(move |_, window, cx| group.close(id, window, cx)),
                                );
                            }
                            menu
                        })
                }))
        });
    let bar = TabBar::new("workspace-sized-tabs")
        .underline()
        .with_size(size)
        .track_scroll(&handle)
        .children(tabs)
        .last_empty_space(drop_target)
        .when_some(suffix, |bar, suffix| bar.suffix(suffix));

    // The individual tabs provide exact insertion slots. The full strip is
    // also a drop target so a transfer does not turn into a split merely
    // because the pointer landed in padding, between tabs, or beside the last
    // tab. This is especially important across two existing split groups.
    div()
        .id(("workspace-tab-strip-drop", group.node().as_u64()))
        .min_w_0()
        .h_full()
        .when(!mobile, |strip| strip.w_full())
        .when(group.is_droppable(), |strip| {
            strip
                .drag_over::<DragPanel>(|strip, _, _, cx| strip.bg(cx.theme().tokens.drop_target))
                .on_drop({
                    let group = group.clone();
                    move |drag: &DragPanel, window, cx| {
                        cx.stop_propagation();
                        group.drop_panel(drag.clone(), None, true, window, cx);
                    }
                })
                .drag_over::<AnyDrag>(|strip, _, _, cx| strip.bg(cx.theme().tokens.drop_target))
                .on_drop({
                    let group = group.clone();
                    move |drag: &AnyDrag, window, cx| {
                        cx.stop_propagation();
                        group.drop_item(drag.clone(), None, window, cx);
                    }
                })
        })
        .child(bar)
        .into_any_element()
}

impl TabGroupRenderer for WorkspaceTabBar {
    fn frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.base.frame(group, window, cx)
    }
    fn content_frame(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.base.content_frame(group, window, cx)
    }
    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let node = group.node();
        let central = self.area.upgrade().is_some_and(|area| {
            area.read(cx)
                .layout(DockPlacement::Center)
                .is_some_and(|tree| tree.find_node(node).is_some())
        });
        if !central {
            let context_active = group
                .active_panel()
                .and_then(|panel| panel.view().downcast::<ContextPanel>().ok())
                .is_some();
            if context_active {
                if crate::mobile::is_mobile_layout() {
                    // Mobile context controls live beside the section picker;
                    // do not reserve a second toolbar row above the panel.
                    return div().h(px(0.)).min_h_0().p_0().into_any_element();
                }
                let zoomed = group.is_zoomed();
                let zoom_group = group.clone();
                return h_flex()
                    .w_full()
                    .h(px(crate::design::TOOLBAR_HEIGHT))
                    .flex_shrink_0()
                    .items_center()
                    .justify_end()
                    .px_1()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        crate::panel_window::zoom_button(
                            ("context-zoom", node.as_u64()),
                            zoomed,
                            cx,
                        )
                        .on_click(move |_, window, cx| zoom_group.toggle_zoom(window, cx)),
                    )
                    .child(
                        Button::new(("context-close", node.as_u64()))
                            .small()
                            .ghost()
                            .w(px(crate::design::TOUCH_TARGET))
                            .h(px(crate::design::TOUCH_TARGET))
                            .icon(gpui_kit::assets::IconName::X)
                            .accessibility_label(crate::i18n::tr(cx, "Закрыть"))
                            .on_click(|_, _, cx| crate::navigation::request_close_context_dock(cx)),
                    )
                    .into_any_element();
            }
            return self.base.render_tab_bar(group, window, cx);
        }
        let size = if crate::mobile::is_mobile_layout() {
            ControlSize::Medium
        } else {
            match app_services(cx).settings().tab_size {
                TabSize::Compact => ControlSize::Small,
                TabSize::Normal => ControlSize::Medium,
                TabSize::Large => ControlSize::Large,
            }
        };
        let bar = sized_tabs(group, size, window, cx);
        // Обычная вкладка GPUI-kit прозрачна и наследует фон TabBar.
        // Выраженная примесь foreground отделяет неактивные вкладки от
        // остального интерфейса на светлых и тёмных темах, не меняя
        // отдельный цвет активной вкладки (`tab_active`).
        let inactive_tab_background = cx
            .theme()
            .tokens
            .tab_bar
            .blend(cx.theme().foreground.opacity(0.16));

        let has_split = self
            .area
            .upgrade()
            .is_some_and(|area| center_tab_group_count(area.read(cx)) > 1);

        let workspace = self.workspace.clone();
        let origin = group
            .active_panel()
            .and_then(|panel| panel.view().downcast::<ReaderPanel>().ok())
            .map(|reader| reader.downgrade());
        let sync = origin
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .and_then(|reader| {
                let current = reader.read(cx);
                current.sync_label()?;
                let color = current.group_color(cx);
                let area = self.area.clone();
                Some(
                    Button::new(("tab-sync", node.as_u64()))
                        .ghost()
                        .when(crate::mobile::is_mobile_layout(), |b| {
                            b.small().w(px(48.)).h(px(crate::design::TOUCH_TARGET))
                        })
                        .when(!crate::mobile::is_mobile_layout(), |b| {
                            b.xsmall().tooltip(crate::i18n::tr(cx, "Синхронизировать"))
                        })
                        .icon(gpui_kit::assets::IconName::Link2)
                        .accessibility_label(crate::i18n::tr(cx, "Синхронизировать"))
                        .when_some(color, |b, c| b.text_color(c))
                        .dropdown_menu(move |mut menu, _, cx| {
                            let Some(area) = area.upgrade() else {
                                return menu;
                            };
                            let area = area.read(cx);
                            let others = area
                                .layout(DockPlacement::Center)
                                .into_iter()
                                .flat_map(|tree| tree.panels())
                                .filter_map(|id| {
                                    area.panel(id)?.view().downcast::<ReaderPanel>().ok()
                                })
                                .filter(|r| *r != reader)
                                .filter_map(|r| {
                                    let other = r.read(cx);
                                    Some((
                                        other.sync_id(),
                                        other.sync_label()?,
                                        other.group_color(cx),
                                    ))
                                })
                                .collect::<Vec<_>>();
                            menu = menu.scrollable(true);
                            if crate::mobile::is_mobile_layout() {
                                menu = menu.label(if color.is_some() {
                                    crate::mobile::text("Прокрутка связана", "Scrolling linked")
                                } else {
                                    crate::mobile::text("Связать прокрутку", "Link scrolling")
                                });
                            }
                            if color.is_some() {
                                let source = reader.clone();
                                menu = menu.item(
                                    crate::mobile::menu_item(crate::i18n::tr(
                                        cx,
                                        "Убрать из синхронизации",
                                    ))
                                    .on_click(
                                        move |_, window, cx| {
                                            source.update(cx, |r, cx| r.link_tab(None, window, cx))
                                        },
                                    ),
                                );
                            }
                            if others.is_empty() {
                                menu = menu.item(
                                    crate::mobile::menu_item(crate::i18n::tr(
                                        cx,
                                        "Откройте ещё одну вкладку Библии",
                                    ))
                                    .disabled(true),
                                );
                            }
                            for (id, label, other_color) in others {
                                let source = reader.clone();
                                let label = format!(
                                    "{} · {label}",
                                    crate::i18n::tr(cx, "Синхронизировать")
                                );
                                menu = menu.item(
                                    PopupMenuItem::element(move |_, _| {
                                        h_flex()
                                            .gap_1()
                                            .when_some(other_color, |row, c| {
                                                row.child(div().size(px(9.)).rounded_full().bg(c))
                                            })
                                            .child(label.clone())
                                    })
                                    .checked(color.is_some() && color == other_color)
                                    .on_click(
                                        move |_, window, cx| {
                                            source.update(cx, |r, cx| {
                                                r.link_tab(Some(id), window, cx)
                                            })
                                        },
                                    ),
                                );
                            }
                            menu
                        }),
                )
            });
        let plus = Button::new(("workspace-new-tab", node.as_u64()))
            .ghost()
            .when(crate::mobile::is_mobile_layout(), |button| {
                button.small().w(px(48.)).h(px(crate::design::TOUCH_TARGET))
            })
            .when(!crate::mobile::is_mobile_layout(), |button| button.xsmall())
            .icon(IconName::Plus)
            .when(!crate::mobile::is_mobile_layout(), |item| {
                item.tooltip(crate::i18n::tr(cx, "Новая вкладка"))
            })
            .dropdown_menu(move |mut menu, _, cx| {
                for (label, kind) in [
                    (crate::i18n::tr(cx, "Библия"), NewTab::Bible),
                    (crate::i18n::tr(cx, "Словарь"), NewTab::Dictionary),
                    (crate::i18n::tr(cx, "Заметка"), NewTab::Note),
                ] {
                    let workspace = workspace.clone();
                    let origin = origin.clone();
                    menu = menu.item(crate::mobile::menu_item(label).on_click(
                        move |_, window, cx| {
                            let _ = workspace.update(cx, |workspace, cx| {
                                workspace.open_new_tab_in(
                                    kind,
                                    node,
                                    origin.as_ref().and_then(WeakEntity::upgrade),
                                    window,
                                    cx,
                                )
                            });
                        },
                    ));
                }
                menu
            });
        let close_split = has_split.then(|| {
            let area = self.area.clone();
            Button::new(("workspace-close-split", node.as_u64()))
                .ghost()
                .when(crate::mobile::is_mobile_layout(), |button| {
                    button.small().w(px(48.)).h(px(crate::design::TOUCH_TARGET))
                })
                .when(!crate::mobile::is_mobile_layout(), |button| button.xsmall())
                .icon(IconName::PanelLeftClose)
                .when(!crate::mobile::is_mobile_layout(), |item| {
                    item.tooltip(crate::i18n::tr(cx, "Закрыть разделение"))
                })
                .on_click(move |_, window, cx| merge_center_into(&area, node, window, cx))
        });
        let mobile_menu = crate::mobile::is_mobile_layout().then(|| {
            let workspace = self.workspace.clone();
            Button::new(("workspace-mobile-menu", node.as_u64()))
                .ghost()
                .small()
                .w(px(48.))
                .h(px(crate::design::TOUCH_TARGET))
                .icon(IconName::Menu)
                .accessibility_label(crate::mobile::text("Разделы", "Sections"))
                .on_click(move |_, window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.toggle_mobile_sidebar(window, cx)
                    });
                })
        });
        let mobile_context = crate::mobile::is_mobile_layout().then(|| {
            let workspace = self.workspace.clone();
            Button::new(("workspace-mobile-context", node.as_u64()))
                .ghost()
                .small()
                .w(px(48.))
                .h(px(crate::design::TOUCH_TARGET))
                .icon(IconName::PanelBottom)
                .accessibility_label(crate::mobile::text("Контекст", "Context"))
                .on_click(move |_, window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.toggle_mobile_context(window, cx)
                    });
                })
        });
        let mobile_settings = crate::mobile::is_mobile_layout().then(|| {
            Button::new(("workspace-mobile-settings", node.as_u64()))
                .ghost()
                .small()
                .w(px(48.))
                .h(px(crate::design::TOUCH_TARGET))
                .icon(IconName::Settings)
                .accessibility_label(crate::i18n::tr(cx, "Настройки"))
                .on_click(|_, _, cx| crate::navigation::request_open_mobile_settings(cx))
        });
        let tab_list = {
            let group = group.clone();
            let active = group.active_ix();
            let panels = group
                .panels()
                .iter()
                .enumerate()
                .filter(|(_, panel)| panel.visible(cx))
                .map(|(index, panel)| (index, panel.clone()))
                .collect::<Vec<_>>();
            Button::new(("workspace-tabs-list", node.as_u64()))
                .ghost()
                .when(crate::mobile::is_mobile_layout(), |b| {
                    b.small().w(px(48.)).h(px(crate::design::TOUCH_TARGET))
                })
                .when(!crate::mobile::is_mobile_layout(), |b| {
                    b.xsmall().tooltip(crate::i18n::tr(cx, "Список вкладок"))
                })
                .icon(IconName::GalleryVerticalEnd)
                .accessibility_label(crate::i18n::tr(cx, "Список вкладок"))
                .dropdown_menu(move |mut menu, window, cx| {
                    let width = (window.viewport_size().width - px(24.)).min(px(320.));
                    menu = menu.min_w(width).max_w(width).scrollable(true);
                    for (index, panel) in &panels {
                        let index = *index;
                        let title_panel = panel.clone();
                        let select_group = group.clone();
                        let close_group = group.clone();
                        let id = panel.panel_id(cx);
                        let popup = cx.weak_entity();
                        menu = menu.item(
                            PopupMenuItem::element(move |window, cx| {
                                let group = close_group.clone();
                                let popup = popup.clone();
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
 .child(gpui_kit::base::v_flex().flex_1().min_w_0()
.when(crate::mobile::is_mobile_layout(), |v| v.child(div().text_xs().text_color(cx.theme().muted_foreground).child(
if let Ok(r)=title_panel.view().downcast::<ReaderPanel>() {
let reader=r.read(cx);
format!("{} · {}{}",crate::i18n::tr_static("Библия"),reader.module().map(|m|m.to_string()).unwrap_or_default(),if reader.group_color(cx).is_some(){crate::mobile::text(" · Связана"," · Linked")}else{""})
}else if title_panel.view().downcast::<crate::note_tab::NoteTab>().is_ok(){crate::mobile::text("Заметка","Note").to_owned()}
else{crate::mobile::text("Материалы","Study").to_owned()})))
.child(panel_title(&title_panel,window,cx)))
                                    .when(group.is_panel_closable(id, cx), |row| {
                                        row.child(
                                            Button::new(("tab-list-close", index))
                                                .ghost()
                                                .small()
                                                .w(px(crate::design::TOUCH_TARGET))
                                                .h(px(crate::design::TOUCH_TARGET))
                                                .icon(gpui_kit::assets::IconName::X)
                                                .accessibility_label(crate::i18n::tr(
                                                    cx,
                                                    "Закрыть вкладку",
                                                ))
                                                .on_click(move |_, window, cx| {
                                                    cx.stop_propagation();
                                                    let _ = popup
                                                        .update(cx, |_, cx| cx.emit(DismissEvent));
                                                    group.close(id, window, cx);
                                                }),
                                        )
                                    })
                            })
                            .checked(index == active)
                            .on_click(move |_, window, cx| {
                                select_group.select_tab(index, window, cx)
                            }),
                        );
                    }
                    menu
                })
        };
        h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .bg(inactive_tab_background)
            .children(mobile_menu)
            .child(div().flex_1().min_w_0().overflow_hidden().child(bar))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(1.))
                    .px(px(2.))
                    .children(close_split)
                    .children(sync)
                    .child(plus)
                    .children(mobile_context)
                    .child(tab_list)
                    .children(mobile_settings),
            )
            .into_any_element()
    }
    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.base.render_active_panel(panel, group, window, cx)
    }
    fn render_drop_indicator(
        &self,
        indicator: DropIndicator,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.base.render_drop_indicator(indicator, window, cx)
    }
    fn render_empty(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.base.render_empty(group, window, cx)
    }
}
