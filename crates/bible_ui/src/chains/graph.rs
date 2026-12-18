use super::*;
use gpui_kit::base::ElementExt as _;
use shell::chains::ChainNodeView;
use std::cell::Cell;
use std::collections::HashSet;

#[derive(Default, Copy, Clone, PartialEq)]
pub(super) enum Mode {
    #[default]
    Graph,
    Focus,
    Read,
}

#[derive(Default)]
pub(super) struct GraphState {
    pub selected: Option<String>,
    pub expanded: HashSet<String>,
    pub reveal: Cell<bool>,
    mode: Mode,
    hide_details: bool,
    width: f32,
    zoom: i32,
    pinch: f32,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    undo: Option<(shell::chains::Snapshot, shell::chains::Snapshot)>,
    scroll: ScrollHandle,
    linking: Option<String>,
}

impl GraphState {
    pub(super) fn show_selected(&mut self) {
        self.hide_details = false;
        self.linking = None;
        if self.mode == Mode::Read {
            self.mode = Mode::Graph;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BoxAt {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    row: usize,
}
impl BoxAt {
    fn center(self) -> f32 {
        self.x + self.w / 2.
    }
}
struct Layout<'a> {
    boxes: HashMap<&'a str, BoxAt>,
    width: f32,
    height: f32,
    card: f32,
    vertical: bool,
    wires: Vec<(f32, f32, f32, f32)>,
    joins: Vec<(f32, f32, bool)>,
}
impl<'a> Layout<'a> {
    fn new(
        model: &'a bible_domain::reasoning::Reasoning,
        state: &GraphState,
        selected: Option<&str>,
        available: f32,
    ) -> Self {
        let rows = model.levels(if state.mode == Mode::Focus {
            selected
        } else {
            None
        });
        let vertical = available < 520.;
        let card = (if vertical { 116. } else { 146. }) + state.zoom as f32 * 16.;
        let mut layout = Self {
            boxes: HashMap::new(),
            width: available,
            height: 12.,
            card,
            vertical,
            wires: vec![],
            joins: vec![],
        };
        let mut widths = Vec::new();
        for (row, ids) in rows.iter().enumerate() {
            let mut x = 0f32;
            let mut tallest = 0f32;
            for &id in ids {
                let count = model.members[id].len();
                let expanded = count > 1 && state.expanded.contains(id);
                let extra = if expanded { (count - 1) as f32 } else { 0. };
                let w = card + if vertical { 0. } else { extra * (card + 20.) };
                let h = 54.
                    + if vertical { extra * 70. } else { 0. }
                    + if count > 1 { 44. } else { 0. };
                layout.boxes.insert(
                    id,
                    BoxAt {
                        x,
                        y: layout.height,
                        w,
                        h,
                        row,
                    },
                );
                x += w + 14.;
                tallest = tallest.max(h);
            }
            widths.push(x - 14.);
            layout.width = layout.width.max(x + 10.);
            layout.height += tallest + 52. + rows.get(row + 1).map_or(0, Vec::len) as f32 * 8.;
        }
        for b in layout.boxes.values_mut() {
            b.x += (layout.width - widths[b.row]) / 2.;
        }
        let mut gutter = layout.width;
        for (row, ids) in rows.iter().enumerate() {
            for (lane, &target) in ids.iter().enumerate() {
                let Some(parents) = model.graph.parents.get(target) else {
                    continue;
                };
                let b = layout.boxes[target];
                let bus = b.y - 30. - lane as f32 * 8.;
                let mut left = b.center();
                let mut right = left;
                let mut count = 0;
                for parent in parents {
                    let Some(&a) = layout.boxes.get(parent.as_str()) else {
                        continue;
                    };
                    count += 1;
                    let mut start = a.center();
                    let mut y = a.y + a.h;
                    if row > a.row + 1 {
                        // Route long edges outside intermediate rows.
                        let turn = layout.boxes[rows[a.row + 1][0]].y - 18.;
                        layout.wires.push((start, y, 1.5, turn - y));
                        layout.wires.push((start, turn, gutter - start, 1.5));
                        start = gutter;
                        gutter += 10.;
                        y = turn;
                    }
                    left = left.min(start);
                    right = right.max(start);
                    layout.wires.push((start, y, 1.5, bus - y));
                }
                if count > 0 {
                    layout.wires.push((left, bus, right - left + 1.5, 1.5));
                    layout.wires.push((b.center(), bus, 1.5, b.y - bus - 6.));
                    layout.joins.push((b.center(), b.y, count > 1));
                }
            }
        }
        layout.width = gutter;
        layout.height = layout
            .boxes
            .values()
            .map(|b| b.y + b.h + 12.)
            .fold(0., f32::max);
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::{GraphState, HashMap, Layout, Mode};
    use bible_domain::{
        chains::{ChainEdge, ChainGraph, ChainNode},
        reasoning::Reasoning,
    };
    #[test]
    fn phone_and_desktop_layout_keep_parallel_evidence_in_one_vertex() {
        let nodes = ["a", "b", "c", "d", "e"]
            .into_iter()
            .map(|id| ChainNode {
                id: id.into(),
                chain_id: "g".into(),
                refs: vec![],
                assertion: id.into(),
                sort_key: 0,
                created_at: 0,
                updated_at: 0,
            })
            .collect();
        let edges = [("a", "d"), ("c", "d"), ("d", "e"), ("b", "e")]
            .into_iter()
            .map(|(a, b)| ChainEdge {
                chain_id: "g".into(),
                source_node_id: a.into(),
                target_node_id: b.into(),
            })
            .collect();
        let graph = ChainGraph::build("g".into(), nodes, edges).unwrap();
        let model = Reasoning::build(&graph, HashMap::from([("b".into(), "a".into())])).unwrap();
        let mut state = GraphState::default();
        for width in [320., 390., 900.] {
            state.expanded.clear();
            let closed = Layout::new(&model, &state, None, width);
            assert_eq!(closed.boxes.len(), 4);
            state.expanded.insert("a".to_owned());
            let layout = Layout::new(&model, &state, None, width);
            let block = layout.boxes["a"];
            assert_eq!(block.w > closed.boxes["a"].w, width > 520.);
            assert_eq!(block.h > closed.boxes["a"].h, width < 520.);
            assert!(block.x + block.w < layout.boxes["c"].x);
            assert!(block.y + block.h < layout.boxes["d"].y);
            assert!(layout.joins.iter().filter(|j| j.2).count() == 2);
            assert!(layout.wires.iter().all(|&(x, y, w, h)| w >= 0.
                && h >= 0.
                && x + w <= layout.width
                && y + h <= layout.height));
        }
        state.mode = Mode::Focus;
        let focus = Layout::new(&model, &state, Some("c"), 320.);
        assert_eq!(focus.boxes.len(), 3);
        assert!(focus.boxes.contains_key("a"));
        assert!(focus.joins[0].2);
        assert!(focus.boxes.contains_key("d"));
    }
}

fn caption(v: &ChainNodeView) -> String {
    v.labels
        .first()
        .map(|l| l.label.clone())
        .unwrap_or_else(|| v.node.assertion.chars().take(24).collect())
}

impl ChainsPanel {
    pub(super) fn graph_change<T>(
        &mut self,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&shell::AppServices) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let open = self
            .open
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Цепочка закрыта"))?;
        let services = app_services(cx);
        let before = shell::chains::snapshot(services, &open.view.id)?;
        let result = apply(services)?;
        open.graph.undo = shell::chains::snapshot(services, &open.view.id)
            .ok()
            .map(|after| (before, after));
        self.error = None;
        Ok(result)
    }

    fn select_vertex(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if let Some(from) = open.graph.linking.take() {
            let chain = open.view.id.clone();
            match self.graph_change(cx, |s| shell::chains::connect(s, &chain, &from, &id)) {
                Ok(()) => navigation::notify_chains_changed(cx),
                Err(e) => {
                    self.error = Some(e.to_string());
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(open) = self.open.as_mut() {
            open.graph.hide_details = false;
            open.graph.selected = Some(id);
            open.graph.reveal.set(open.graph.mode == Mode::Focus);
        }
        self.error = None;
        cx.notify();
    }

    fn diagram(
        &self,
        open: &OpenChainState,
        selected: Option<&str>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &open.graph;
        let model = &open.view.reasoning;
        let layout = Layout::new(model, state, selected, width.max(100.));
        let theme = cx.theme();
        let (wire, border, fg, accent, bg) = (
            theme.muted_foreground,
            theme.border,
            theme.foreground,
            theme.accent,
            theme.background,
        );
        let mut surface = div()
            .relative()
            .flex_none()
            .w(px(layout.width))
            .h(px(layout.height));
        for &(x, y, w, h) in &layout.wires {
            surface = surface.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h.max(0.)))
                    .bg(wire.opacity(0.72)),
            );
        }
        for &(x, y, joint) in &layout.joins {
            surface = surface.child(
                div()
                    .absolute()
                    .left(px(x - 8.))
                    .top(px(y - 14.))
                    .w(px(18.))
                    .text_center()
                    .text_color(wire)
                    .text_size(px(11.))
                    .child("▼"),
            );
            if joint {
                surface = surface.child(
                    div()
                        .absolute()
                        .left(px(x - 9.))
                        .top(px(y - 39.))
                        .size(px(20.))
                        .rounded_full()
                        .bg(bg)
                        .border_1()
                        .border_color(wire)
                        .text_center()
                        .text_size(px(13.))
                        .child("+"),
                );
            }
        }
        let nodes: HashMap<_, _> = open
            .view
            .nodes
            .iter()
            .map(|n| (n.node.id.as_str(), n))
            .collect();
        for group in &model.graph.topo_order {
            let Some(&b) = layout.boxes.get(group.as_str()) else {
                continue;
            };
            let ids = &model.members[group];
            let expanded = state.expanded.contains(group) && ids.len() > 1;
            let mut block = div()
                .absolute()
                .left(px(b.x))
                .top(px(b.y))
                .w(px(b.w))
                .h(px(b.h))
                .rounded_md()
                .bg(bg);
            let current = selected.filter(|id| model.group[*id] == *group);
            let visible: Vec<&str> = if expanded {
                ids.iter().map(String::as_str).collect()
            } else {
                vec![current.unwrap_or(&ids[0])]
            };
            for (i, id) in visible.into_iter().enumerate() {
                let v = nodes[id];
                let active = selected == Some(id);
                let x = if layout.vertical {
                    0.
                } else {
                    i as f32 * (layout.card + 20.)
                };
                let y = if layout.vertical { i as f32 * 70. } else { 0. };
                if i > 0 {
                    block = block.child(
                        div()
                            .absolute()
                            .left(px(if layout.vertical {
                                layout.card / 2. - 10.
                            } else {
                                x - 20.
                            }))
                            .top(px(if layout.vertical { y - 18. } else { 16. }))
                            .w(px(20.))
                            .text_center()
                            .text_color(wire)
                            .child("="),
                    );
                }
                let key = id.to_owned();
                let title = caption(v);
                let subtitle = if v.labels.len() > 1 {
                    format!("+{} ссылок", v.labels.len() - 1)
                } else if !v.labels.is_empty() && v.node.assertion.trim().is_empty() {
                    open.texts
                        .get(id)
                        .and_then(|texts| texts.first())
                        .and_then(Option::as_ref)
                        .map(|verse| verse.text.chars().take(80).collect())
                        .unwrap_or_default()
                } else if !v.labels.is_empty() {
                    v.node.assertion.clone()
                } else {
                    String::new()
                };
                block = block.child(
                    v_flex()
                        .id(SharedString::from(format!("graph-{id}")))
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(layout.card))
                        .h(px(54.))
                        .justify_center()
                        .items_center()
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .border_1()
                        .border_color(if active { accent } else { border })
                        .bg(if active {
                            accent.opacity(0.17)
                        } else {
                            wire.opacity(0.05)
                        })
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_color(fg)
                                .text_size(px(13. + state.zoom as f32))
                                .child(title),
                        )
                        .when(!subtitle.is_empty(), |el| {
                            el.child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_color(wire)
                                    .text_size(px(11.))
                                    .child(subtitle),
                            )
                        })
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_vertex(key.clone(), cx)),
                        ),
                );
            }
            if ids.len() > 1 {
                let key = group.clone();
                block =
                    block.child(
                        h_flex()
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .h(px(44.))
                            .justify_center()
                            .id(SharedString::from(format!("expand-{group}")))
                            .cursor_pointer()
                            .text_sm()
                            .child(if expanded {
                                "Свернуть".to_owned()
                            } else {
                                format!("= +{}", ids.len() - 1)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(o) = this.open.as_mut() {
                                    if !o.graph.expanded.remove(&key) {
                                        o.graph.expanded.insert(key.clone());
                                    }
                                    if !o.graph.selected.as_ref().is_some_and(|s| {
                                        o.view.reasoning.group.get(s) == Some(&key)
                                    }) {
                                        o.graph.selected =
                                            Some(o.view.reasoning.members[&key][0].clone());
                                    }
                                    o.graph.reveal.set(true);
                                    cx.notify();
                                }
                            })),
                    );
            }
            surface = surface.child(block);
            if current.is_some() && state.reveal.replace(false) {
                let bounds = state.scroll.bounds().size;
                let pos = if expanded {
                    ids.iter()
                        .position(|v| Some(v.as_str()) == current)
                        .unwrap_or(0) as f32
                } else {
                    0.
                };
                let focus_x = if layout.vertical {
                    b.center()
                } else {
                    b.x + layout.card / 2. + pos * (layout.card + 20.)
                };
                let focus_y = b.y + 27. + if layout.vertical { pos * 70. } else { 0. };
                state.scroll.set_offset(point(
                    px((width / 2. - focus_x).min(0.)),
                    px((f32::from(bounds.height) / 2. - focus_y).min(0.)),
                ));
            }
        }
        div()
            .id("reasoning-canvas")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_scroll()
            .track_scroll(&state.scroll)
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                if let Some(o) = this.open.as_mut() {
                    let state = &mut o.graph;
                    state.pinch += event.delta;
                    if state.pinch.abs() >= 0.15 {
                        state.zoom = (state.zoom + state.pinch.signum() as i32).clamp(-2, 3);
                        state.pinch = 0.;
                        state.reveal.set(true);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                if !event.modifiers.secondary(cx) {
                    return;
                }
                if let Some(o) = this.open.as_mut() {
                    let delta = f32::from(event.delta.pixel_delta(px(16.)).y);
                    if delta.abs() > 1. {
                        o.graph.zoom = (o.graph.zoom + delta.signum() as i32).clamp(-2, 3);
                        o.graph.reveal.set(true);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    if let Some(o) = this.open.as_mut() {
                        o.graph.drag = Some((event.position, o.graph.scroll.offset()));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some(o) = this.open.as_mut() {
                    if event.pressed_button != Some(MouseButton::Left) {
                        o.graph.drag = None;
                        return;
                    }
                    if let Some((start, offset)) = o.graph.drag {
                        let delta = event.position - start;
                        if delta.x.abs().max(delta.y.abs()) > px(4.) {
                            o.graph.scroll.set_offset(offset + delta);
                            cx.notify();
                        }
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(o) = this.open.as_mut() {
                        o.graph.drag = None;
                    }
                }),
            )
            .child(surface)
            .into_any_element()
    }

    pub(super) fn graph_body(&self, open: &OpenChainState, cx: &mut Context<Self>) -> AnyElement {
        let state = &open.graph;
        let view = &open.view;
        let selected = view
            .nodes
            .iter()
            .find(|n| Some(&n.node.id) == state.selected.as_ref())
            .or_else(|| view.nodes.first());
        let width = if state.width > 0. { state.width } else { 320. };
        let narrow = width < 720.;
        let detail_width = if narrow || state.hide_details {
            0.
        } else {
            278.
        };
        let owner = cx.weak_entity();
        let mut body = v_flex().relative().flex_1().min_h_0().w_full().on_prepaint(
            move |bounds, window, cx| {
                let measured = f32::from(bounds.size.width);
                if measured > 0. && (measured - width).abs() > 0.5 {
                    window.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(o) = this.open.as_mut() {
                                o.graph.width = measured;
                                cx.notify();
                            }
                        });
                    });
                }
            },
        );
        if let Some(form) = &open.form {
            let title = match &form.placement {
                Placement::Root => "Новый узел",
                Placement::Parallel { .. } => "Параллельное свидетельство",
                Placement::Before { .. } => "Основание для выбранного вывода",
                Placement::Conclusion { .. } => "Следствие",
                Placement::Between { .. } => "Вставка между узлами",
                Placement::Edit { .. } => "Изменить узел",
            };
            return body
                .child(
                    div()
                        .id("graph-edit")
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .p_2()
                                .child(title)
                                .child(self.render_form(form, cx)),
                        ),
                )
                .into_any_element();
        }
        let mut bar = h_flex()
            .flex_wrap()
            .gap_1()
            .p_1()
            .border_b_1()
            .border_color(cx.theme().border);
        for (i, (mode, name)) in [
            (Mode::Graph, "Граф"),
            (Mode::Focus, "Фокус"),
            (Mode::Read, "Чтение"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(
                Button::new(("chain-mode", i))
                    .small()
                    .label(name)
                    .when(state.mode != mode, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(o) = this.open.as_mut() {
                            o.graph.mode = mode;
                            o.graph.linking = None;
                            o.graph.reveal.set(true);
                            cx.notify();
                        }
                    })),
            );
        }
        bar = bar.child(Button::new("graph-root").small().label("+ Стих").on_click(
            cx.listener(|this, _, window, cx| this.start_form(Placement::Root, window, cx)),
        ));
        bar =
            bar.child(
                Button::new("graph-thought")
                    .small()
                    .ghost()
                    .label("+ Мысль")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.manual_form(Placement::Root, window, cx)
                    })),
            );
        if state.undo.is_some() {
            bar = bar.child(
                Button::new("undo-chain")
                    .small()
                    .label("Отменить")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some((before, after)) =
                            this.open.as_mut().and_then(|o| o.graph.undo.take())
                        {
                            match shell::chains::restore(app_services(cx), &before, &after) {
                                Ok(()) => {
                                    this.error = None;
                                    navigation::notify_chains_changed(cx);
                                }
                                Err(e) => {
                                    this.error = Some(e.to_string());
                                    cx.notify();
                                }
                            }
                        }
                    })),
            );
        }
        if state.mode != Mode::Read {
            bar = bar.child(
                Button::new("chain-details")
                    .small()
                    .ghost()
                    .label(if state.hide_details {
                        "Детали"
                    } else {
                        "Скрыть детали"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(o) = this.open.as_mut() {
                            o.graph.hide_details = !o.graph.hide_details;
                            o.graph.reveal.set(true);
                            o.graph.linking = None;
                            cx.notify();
                        }
                    })),
            );
            for (name, step) in [("−", -1), ("+", 1)] {
                bar = bar.child(Button::new(name).small().ghost().label(name).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(o) = this.open.as_mut() {
                            o.graph.zoom = (o.graph.zoom + step).clamp(-2, 3);
                            o.graph.reveal.set(true);
                            cx.notify();
                        }
                    }),
                ));
            }
        }
        body = body.child(bar);
        let Some(node) = selected else {
            return body
                .child(
                    div().p_3().text_sm().child(
                        "Добавьте первый стих через «+ Стих» или начните с собственной мысли.",
                    ),
                )
                .into_any_element();
        };
        let model = &view.reasoning;
        if state.mode == Mode::Read {
            let lookup: HashMap<_, _> = view.nodes.iter().map(|n| (&n.node.id, n)).collect();
            let mut list = v_flex()
                .p_2()
                .gap_2()
                .child(self.render_module_picker(None, cx));
            for group in &model.graph.topo_order {
                if let Some(parents) = model.graph.parents.get(group) {
                    let text = parents
                        .iter()
                        .map(|g| caption(lookup[&model.members[g][0]]))
                        .collect::<Vec<_>>()
                        .join(" + ");
                    list = list.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Из {text} ↓")),
                    );
                }
                for (i, id) in model.members[group].iter().enumerate() {
                    if i > 0 {
                        list = list.child(
                            div()
                                .text_center()
                                .text_sm()
                                .child("= Параллельное свидетельство"),
                        )
                    }
                    list = list.child(self.render_node(lookup[id], true, cx));
                }
            }
            return body
                .child(
                    div()
                        .id("chain-read")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(list),
                )
                .into_any_element();
        }
        let id = &node.node.id;
        let mut details = v_flex().gap_1().p_2();
        if state.linking.is_some() {
            details = details.child("Выберите вывод на графе").child(
                Button::new("cancel-link")
                    .label("Отмена")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(o) = this.open.as_mut() {
                            o.graph.linking = None;
                            cx.notify();
                        }
                    })),
            );
        } else {
            let source = id.clone();
            details = details
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(caption(node)),
                )
                .child(
                    h_flex().flex_wrap().gap_1().child(
                        Button::new("graph-link")
                            .small()
                            .label("Связать с узлом")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(o) = this.open.as_mut() {
                                    o.graph.linking = Some(source.clone());
                                    o.graph.mode = Mode::Graph;
                                    cx.notify();
                                }
                            })),
                    ),
                )
                .child(self.render_node(node, false, cx))
                .child(self.render_module_picker(None, cx));
        }
        let inspector = div()
            .id(SharedString::from(format!("inspect-{id}")))
            .min_h_0()
            .overflow_y_scrollbar()
            .border_color(cx.theme().border)
            .child(details);
        let diagram = self.diagram(open, Some(id), width - detail_width, cx);
        if state.hide_details {
            return body.child(diagram).into_any_element();
        }
        if narrow {
            body = body
                .child(diagram)
                .child(inspector.border_t_1().h(relative(0.42)).w_full());
        } else {
            body = body.child(
                h_flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(diagram)
                    .child(inspector.border_l_1().w(px(detail_width))),
            );
        }
        body.into_any_element()
    }
}
