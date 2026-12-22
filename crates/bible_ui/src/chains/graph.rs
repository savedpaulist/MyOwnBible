use super::*;
mod interaction;
mod layout;
mod touch;
use gpui_kit::base::ElementExt as _;
use interaction::{Gesture, Target};
// Leave room to pan above and to the left of the automatic origin.
const PAD: f32 = 1024.;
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
    detailed: bool,
    folded: HashSet<String>,
    heights: HashMap<String, f32>,
    width: f32,
    zoom: i32,
    pinch: f32,
    gesture: Option<Gesture>,
    move_mode: bool,
    touch: Option<touch::CardDrag>,
    positions: HashMap<String, (f32, f32)>,
    undo: Option<(shell::chains::Snapshot, shell::chains::Snapshot)>,
    scroll: ScrollHandle,
    linking: Option<String>,
}

#[core::prelude::v1::test]
fn back_cancels_linking_and_move_mode_before_leaving_the_chain() {
    let mut graph = GraphState::default();
    assert!(!graph.cancel_interaction());
    graph.linking = Some("source".into());
    assert!(graph.cancel_interaction());
    assert!(graph.linking.is_none());
    graph.move_mode = true;
    assert!(graph.cancel_interaction());
    assert!(!graph.move_mode);
    assert!(!graph.cancel_interaction());
}

impl GraphState {
    pub(super) fn cancel_interaction(&mut self) -> bool {
        if self.linking.take().is_some() {
            return true;
        }
        if !self.move_mode {
            return false;
        }
        self.move_mode = false;
        self.touch = None;
        self.gesture = None;
        true
    }

    pub(super) fn with_positions(positions: HashMap<String, (f32, f32)>) -> Self {
        let state = Self {
            positions,
            ..Default::default()
        };
        state.scroll.set_offset(point(px(-PAD), px(-PAD)));
        state.reveal.set(!state.positions.is_empty());
        state
    }
    pub(super) fn cancel_missing_drag(&mut self, model: &bible_domain::reasoning::Reasoning) {
        if self
            .touch
            .as_ref()
            .is_some_and(|drag| !model.members.contains_key(&drag.group))
        {
            self.touch = None;
        }
        if model.members.is_empty() {
            self.move_mode = false;
        }
    }
    pub(super) fn refresh_positions(&mut self, mut positions: HashMap<String, (f32, f32)>) {
        // Keep the card under the pointer if a sync completes mid-drag.
        if let Some(Gesture::Card {
            group, moved: true, ..
        }) = &self.gesture
            && let Some(&pos) = self.positions.get(group)
        {
            positions.insert(group.clone(), pos);
        }
        if self.positions != positions {
            self.positions = positions;
            self.reveal
                .set(self.gesture.is_none() && self.touch.is_none());
        }
    }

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
    fn side(self, dx: f32, dy: f32) -> (f32, f32) {
        if dx.abs() > dy.abs() * 1.25 {
            (dx.signum(), 0.)
        } else if dy < 0. {
            (0., -1.)
        } else {
            (0., 1.)
        }
    }
    fn anchor(self, (nx, ny): (f32, f32)) -> (f32, f32) {
        (
            self.center() + nx * self.w / 2.,
            self.y + self.h * (1. + ny) / 2.,
        )
    }
    fn center(self) -> f32 {
        self.x + self.w / 2.
    }
}
struct Route<'a> {
    source: &'a str,
    target: &'a str,
    from: (f32, f32),
    to: (f32, f32),
    detour: Option<(f32, f32)>,
}
struct Layout<'a> {
    boxes: HashMap<&'a str, BoxAt>,
    width: f32,
    height: f32,
    card: f32,
    vertical: bool,
    wires: Vec<Route<'a>>,
    joins: Vec<(f32, f32, bool, &'a str, (f32, f32))>,
}
impl<'a> Layout<'a> {
    /// Paint one path per emphasis level, so incoming lines share one arrowhead.
    fn connections(&self, selected: Option<&str>, wire: Hsla, accent: Hsla) -> AnyElement {
        let lines = self
            .wires
            .iter()
            .map(|r| {
                let active = selected == Some(r.source) || selected == Some(r.target);
                (r.from, r.to, r.detour, active)
            })
            .collect::<Vec<_>>();
        let highlighted: HashSet<_> = self
            .wires
            .iter()
            .filter(|r| Some(r.source) == selected)
            .map(|r| r.target)
            .collect();
        let heads = self
            .joins
            .iter()
            .map(|&(x, y, _, id, n)| (x, y, n, selected == Some(id) || highlighted.contains(id)))
            .collect::<Vec<_>>();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let pt = |x, y| bounds.origin + point(px(x), px(y));
                for highlight in [false, true] {
                    let mut path = PathBuilder::stroke(px(if highlight { 1.8 } else { 1.25 }));
                    let mut any = false;
                    for &((x, y), (tx, ty), detour, active) in &lines {
                        if highlight != active {
                            continue;
                        }
                        any = true;
                        path.move_to(pt(x, y));
                        if let Some((lane, turn)) = detour {
                            let r = 9.;
                            path.line_to(pt(x, turn - r));
                            path.curve_to(pt(x + r, turn), pt(x, turn));
                            path.line_to(pt(lane - r, turn));
                            path.curve_to(pt(lane, turn + r), pt(lane, turn));
                            path.line_to(pt(lane, ty - r));
                            path.curve_to(pt(lane - r, ty), pt(lane, ty));
                            path.line_to(pt(tx, ty));
                        } else {
                            let mid = y + (ty - y) * 0.58;
                            path.cubic_bezier_to(pt(tx, ty), pt(x, mid), pt(tx, mid));
                        }
                    }
                    for &(x, y, (nx, ny), active) in &heads {
                        if highlight != active {
                            continue;
                        }
                        let at = |d: f32, s: f32| pt(x + nx * d - ny * s, y + ny * d + nx * s);
                        path.move_to(at(32., 0.));
                        path.line_to(at(2., 0.));
                        path.move_to(at(8., -4.));
                        path.line_to(at(2., 0.));
                        path.line_to(at(8., 4.));
                    }
                    if any && let Ok(path) = path.build() {
                        window.paint_path(
                            path,
                            if highlight {
                                accent.opacity(0.9)
                            } else {
                                wire.opacity(0.70)
                            },
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{GraphState, HashMap, Layout, Mode};
    use bible_domain::reasoning::{Reasoning, graph};
    #[test]
    fn phone_and_desktop_layout_keep_parallel_evidence_in_one_vertex() {
        let graph = graph(&[("a", "d"), ("c", "d"), ("d", "e"), ("b", "e")]);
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
            for route in &layout.wires {
                let a = layout.boxes[route.source];
                let b = layout.boxes[route.target];
                assert_eq!(route.from, (a.center(), a.y + a.h));
                assert_eq!(route.to, (b.center(), b.y - 32.));
                assert!(route.from.1 < route.to.1);
                if let Some((x, y)) = route.detour {
                    assert!(x < layout.width && y > route.from.1 && y < route.to.1);
                }
            }
        }
        state.heights.insert("a".into(), 214.);
        state.heights.insert("b".into(), 316.);
        let phone = Layout::new(&model, &state, None, 320.);
        assert_eq!(phone.boxes["a"].h, 214. + 316. + 20. + 44.);
        assert!(phone.boxes["d"].y > phone.boxes["a"].y + phone.boxes["a"].h);
        let desktop = Layout::new(&model, &state, None, 900.);
        assert_eq!(desktop.boxes["a"].h, 316. + 44.);
        state.expanded.clear();
        let folded = Layout::new(&model, &state, Some("b"), 900.);
        assert_eq!(folded.boxes["a"].h, 316. + 44.);
        state.positions = HashMap::from([("a".into(), (20., 20.)), ("d".into(), (20., 110.))]);
        let manual = Layout::new(&model, &state, Some("b"), 900.);
        assert!(manual.boxes["d"].y > manual.boxes["a"].y + manual.boxes["a"].h);
        assert_eq!(state.positions["d"], (20., 110.));
        state.heights.clear();
        state.expanded.insert("a".to_owned());
        state.positions = HashMap::from([
            ("d".into(), (300., -320.)),
            ("a".into(), (300., 200.)),
            ("c".into(), (300., 400.)),
        ]);
        let moved = Layout::new(&model, &state, None, 320.);
        let (_, _, joint, _, dir) = *moved.joins.iter().find(|j| j.3 == "d").unwrap();
        assert!(joint);
        assert_eq!(dir, (0., 1.));
        state.positions.insert("d".into(), (1200., 300.));
        let sideways = Layout::new(&model, &state, None, 320.);
        assert_eq!(
            sideways.joins.iter().find(|j| j.3 == "d").unwrap().4,
            (-1., 0.)
        );
        assert!(sideways.width > sideways.boxes["d"].x + sideways.card);
        state.positions.clear();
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
            .ok_or_else(|| anyhow::anyhow!(crate::i18n::tr_static("Цепочка закрыта")))?;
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
            open.graph
                .reveal
                .set(open.graph.mode == Mode::Focus || open.graph.hide_details);
            open.graph.hide_details = false;
            open.graph.selected = Some(id);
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
            theme.primary,
            theme.background,
        );
        let mut targets = Vec::new();
        let pointer = state.gesture.as_ref().and_then(Gesture::pointer);
        let mut surface = div()
            .relative()
            .flex_none()
            .w(px(layout.width))
            .h(px(layout.height));
        let group = selected.map(|id| model.group[id].as_str());
        surface = surface.child(layout.connections(group, wire, accent));
        let by_target: HashMap<_, _> = open
            .view
            .edges
            .iter()
            .map(|edge| (model.group[&edge.target_node_id].as_str(), edge))
            .collect();
        let moving = state.touch.as_ref().map(|t| t.group.as_str());
        let arranging = state.move_mode || moving.is_some();
        for &(x, y, joint, target, (nx, ny)) in layout.joins.iter().filter(|_| !arranging) {
            // A joint denotes an additional required premise. A single line
            // can be split without guessing which parent the user meant.
            let placement = if joint {
                let id = selected
                    .filter(|id| model.group[*id] == target)
                    .unwrap_or(&model.members[target][0]);
                Placement::Before {
                    target: id.to_owned(),
                }
            } else {
                let Some(edge) = by_target.get(target) else {
                    continue;
                };
                Placement::Between {
                    source: edge.source_node_id.clone(),
                    target: edge.target_node_id.clone(),
                }
            };
            let mobile = crate::mobile::is_mobile_layout();
            let hit = if mobile { 44. } else { 30. };
            let tip = if joint {
                crate::i18n::tr_static("Добавить недостающую часть")
            } else {
                crate::i18n::tr_static("Вставить стих в связь")
            };
            surface = surface.child(
                h_flex()
                    .id(SharedString::from(format!("junction-{target}")))
                    .absolute()
                    .left(px(x + nx * 32. - hit / 2.))
                    .top(px(y + ny * 32. - hit / 2.))
                    .size(px(hit))
                    .justify_center()
                    .items_center()
                    .cursor_pointer()
                    .text_color(if joint { accent } else { wire })
                    .hover(move |s| s.text_color(fg))
                    .when(!mobile, |el| {
                        el.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
                        })
                    })
                    .child(
                        h_flex()
                            .size(px(if joint { 24. } else { 20. }))
                            .bg(bg)
                            .border_1()
                            .border_color(if joint { accent } else { border })
                            .rounded_full()
                            .justify_center()
                            .child(gpui_kit::component::Icon::new(IconName::Plus).xsmall()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_form(placement.clone(), window, cx)
                    })),
            );
        }
        let nodes: HashMap<_, _> = open
            .view
            .nodes
            .iter()
            .map(|n| (n.node.id.as_str(), n))
            .collect();
        let mut order = model.graph.topo_order.iter().collect::<Vec<_>>();
        if let Some(lifted) = moving {
            order.sort_by_key(|g| g.as_str() == lifted);
        }
        for group in order {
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
            let visible = state.visible_members(group, ids, selected);
            let mut next_y = 0.;
            let mut focus_y = b.y;
            for (i, member) in visible.iter().enumerate() {
                let id = member.as_str();
                let v = nodes[id];
                let active = selected == Some(id);
                let x = if layout.vertical {
                    0.
                } else {
                    i as f32 * (layout.card + 20.)
                };
                let y = next_y;
                let height = state.height(id);
                if active {
                    focus_y = b.y + y;
                }
                if layout.vertical {
                    next_y += height + 20.;
                }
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
                let target = Target {
                    group: group.clone(),
                    origin: (b.x - PAD, b.y - PAD),
                    id: id.to_owned(),
                    x: b.x + x,
                    y: b.y + y,
                    w: layout.card,
                    h: height,
                };
                let hovered =
                    moving == Some(group.as_str()) || pointer.is_some_and(|p| target.contains(p));
                targets.push(target);
                let key = id.to_owned();
                let group_key = group.clone();
                let origin = (b.x - PAD, b.y - PAD);
                let measured_id = id.to_owned();
                let owner = cx.weak_entity();
                let mut content = v_flex()
                    .flex_none()
                    .w_full()
                    .gap_1()
                    .p_2()
                    .text_size(px(13. + state.zoom as f32))
                    .line_height(px(19. + state.zoom as f32))
                    .text_color(fg)
                    .whitespace_normal()
                    .on_prepaint(move |bounds, window, cx| {
                        let actual = (f32::from(bounds.size.height).ceil() + 4.).max(42.);
                        if (actual - height).abs() < 0.5 {
                            return;
                        }
                        window.defer(cx, move |_, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if let Some(o) = this.open.as_mut() {
                                    if o.graph.selected.as_ref() == Some(&measured_id)
                                        && o.graph.gesture.is_none()
                                        && !o.graph.move_mode
                                    {
                                        o.graph.reveal.set(true);
                                    }
                                    o.graph.heights.insert(measured_id, actual);
                                    cx.notify();
                                }
                            });
                        });
                    });
                for (index, label) in v.labels.iter().enumerate() {
                    content = content.child(
                        div()
                            .w_full()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label.label.clone()),
                    );
                    if state.detailed {
                        let text = open.reference_text(id, index);
                        content = content.child(
                            div()
                                .w_full()
                                .when(crate::bidi::is_hebrew_paragraph(text), |d| d.text_right())
                                .child(text.to_owned()),
                        );
                    }
                }
                if !v.node.assertion.trim().is_empty() {
                    let folded = state.folded.contains(id);
                    if !v.labels.is_empty() {
                        let fold_id = id.to_owned();
                        content = content.child(
                            div()
                                .id(SharedString::from(format!("fold-{id}")))
                                .w_full()
                                .text_color(accent)
                                .cursor_pointer()
                                .child(crate::i18n::tr_static(if folded {
                                    "▸ Комментарий"
                                } else {
                                    "▾ Комментарий"
                                }))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(o) = this.open.as_mut() {
                                        if !o.graph.folded.remove(&fold_id) {
                                            o.graph.folded.insert(fold_id.clone());
                                        }
                                        cx.notify();
                                    }
                                })),
                        );
                    }
                    if !folded || v.labels.is_empty() {
                        content = content.child(div().w_full().child(v.node.assertion.clone()));
                    }
                }
                block = block.child(
                    v_flex()
                        .id(SharedString::from(format!("graph-{id}")))
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(layout.card))
                        .h(px(height))
                        .overflow_hidden()
                        .cursor_pointer()
                        .rounded_md()
                        .border_2()
                        .border_color(if hovered || active { accent } else { border })
                        .bg(if active || hovered {
                            accent.opacity(if hovered { 0.25 } else { 0.12 })
                        } else {
                            wire.opacity(0.05)
                        })
                        .child(content)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(o) = this.open.as_mut() {
                                    o.graph.gesture = Some(Gesture::Card {
                                        id: key.clone(),
                                        group: group_key.clone(),
                                        start: o.graph.local(event.position),
                                        origin,
                                        moved: false,
                                    });
                                }
                            }),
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
                                crate::i18n::tr_static("Свернуть").to_owned()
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
            if let Some(id) = current.filter(|_| state.linking.is_none() && !arranging) {
                let index = if expanded {
                    ids.iter().position(|v| v == id).unwrap_or(0)
                } else {
                    0
                };
                let x = if layout.vertical {
                    b.center()
                } else {
                    b.x + layout.card / 2. + index as f32 * (layout.card + 20.)
                };
                surface = surface.child(
                    self.ports(
                        id,
                        x,
                        if layout
                            .joins
                            .iter()
                            .any(|&(_, _, _, target, (_, ny))| target == group && ny > 0.)
                        {
                            b.y - if crate::mobile::is_mobile_layout() {
                                50.
                            } else {
                                38.
                            }
                        } else {
                            b.y + b.h + 4.
                        },
                        model.graph.parents.contains_key(group),
                        cx,
                    ),
                );
            }
            if let Some(focused) = current
                && state.reveal.replace(false)
            {
                let bounds = state.scroll.bounds().size;
                let initial = f32::from(bounds.height) == 0.;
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
                let offset = if initial {
                    // Preserve the automatic origin for cards still in view.
                    let x = (focus_x - PAD).clamp(
                        layout.card / 2. + 8.,
                        (width - layout.card / 2. - 8.).max(layout.card / 2. + 8.),
                    );
                    let y = (focus_y - PAD).clamp(12., 160.);
                    point(px(x - focus_x), px(y - focus_y))
                } else {
                    point(
                        px((width / 2. - focus_x).min(0.)),
                        px(((f32::from(bounds.height) - state.height(focused)) / 2.)
                            .clamp(12., 96.)
                            - focus_y),
                    )
                };
                state.scroll.set_offset(offset);
            }
        }
        if let Some(gesture) = state.gesture.as_ref() {
            if let Some(preview) = gesture.preview(accent) {
                surface = surface.child(preview);
            }
        }
        let targets = std::rc::Rc::new(targets);
        if crate::mobile::is_mobile_layout() {
            surface = surface.child(touch::layer(targets.clone(), state.move_mode, cx));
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
                        o.graph.gesture = Some(Gesture::Pan {
                            start: event.position,
                            offset: o.graph.scroll.offset(),
                        });
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some(o) = this.open.as_mut() {
                    if !event.dragging() {
                        this.finish_drag(cx);
                        return;
                    }
                    if o.graph.move_pointer(event.position) {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                    this.end_gesture(event.position, &targets, window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.finish_drag(cx);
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
        let detail_width = if narrow || state.hide_details || state.move_mode {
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
                Placement::Root => crate::i18n::tr_static("Новый узел"),
                Placement::Parallel { .. } => crate::i18n::tr_static("Параллельное свидетельство"),
                Placement::Before { .. } => {
                    crate::i18n::tr_static("Основание для выбранного вывода")
                }
                Placement::Conclusion { .. } => crate::i18n::tr_static("Следствие"),
                Placement::Between { .. } => crate::i18n::tr_static("Вставка между узлами"),
                Placement::Edit { .. } => crate::i18n::tr_static("Изменить узел"),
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
        if crate::mobile::is_mobile_layout() && selected.is_none() && state.undo.is_none() {
            return body
                .child(
                    v_flex()
                        .p_4()
                        .gap_3()
                        .child(crate::mobile::text(
                            "Начните цепочку со стиха или своей мысли.",
                            "Start with a verse or a thought.",
                        ))
                        .child(
                            Button::new("graph-first-verse")
                                .primary()
                                .h(px(48.))
                                .label(crate::mobile::text("Добавить стих", "Add verse"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_form(Placement::Root, window, cx)
                                })),
                        )
                        .child(
                            Button::new("graph-first-thought")
                                .h(px(48.))
                                .label(crate::mobile::text("Добавить мысль", "Add thought"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.manual_form(Placement::Root, window, cx)
                                })),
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
        if !state.move_mode {
            for (i, (mode, name)) in [
                (Mode::Graph, crate::i18n::tr_static("Граф")),
                (Mode::Focus, crate::i18n::tr_static("Фокус")),
                (Mode::Read, crate::i18n::tr_static("Чтение")),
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
                                o.graph.touch = None;
                                o.graph.mode = mode;
                                o.graph.linking = None;
                                o.graph.reveal.set(true);
                                cx.notify();
                            }
                        })),
                );
            }
        }
        if crate::mobile::is_mobile_layout() && state.mode != Mode::Read && selected.is_some() {
            bar = bar.child(
                Button::new("graph-move-mode")
                    .small()
                    .label(if state.move_mode {
                        crate::i18n::tr_static("✓ Готово")
                    } else {
                        crate::i18n::tr_static("Перемещение")
                    })
                    .when(state.move_mode, |b| b.primary())
                    .when(!state.move_mode, |b| b.ghost())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(o) = this.open.as_mut() {
                            o.graph.move_mode = !o.graph.move_mode;
                            o.graph.touch = None;
                            o.graph.gesture = None;
                            o.graph.linking = None;
                            cx.notify();
                        }
                    })),
            );
        }
        if !state.move_mode {
            bar = bar.child(
                Button::new("graph-root")
                    .small()
                    .label(crate::i18n::tr_static("+ Стих"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.start_form(Placement::Root, window, cx)
                    })),
            );
            bar = bar.child(
                Button::new("graph-thought")
                    .small()
                    .ghost()
                    .label(crate::i18n::tr_static("+ Мысль"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.manual_form(Placement::Root, window, cx)
                    })),
            );
            if state.undo.is_some() {
                bar = bar.child(
                    Button::new("undo-chain")
                        .small()
                        .ghost()
                        .icon(IconName::Undo2)
                        .tooltip(crate::i18n::tr_static("Отменить изменение"))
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
                        .icon(if narrow {
                            IconName::PanelBottom
                        } else {
                            IconName::PanelRight
                        })
                        .tooltip(if state.hide_details {
                            crate::i18n::tr_static("Детали")
                        } else {
                            crate::i18n::tr_static("Скрыть детали")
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
                if !state.positions.is_empty() {
                    bar = bar.child(
                        Button::new("graph-arrange")
                            .small()
                            .ghost()
                            .icon(IconName::LayoutGrid)
                            .tooltip(crate::i18n::tr_static("Упорядочить"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(o) = this.open.as_mut() {
                                    o.graph.positions.clear();
                                    o.graph.reveal.set(true);
                                    this.persist_positions(cx);
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
        }
        if state.mode != Mode::Read {
            let mut density = h_flex().flex_none().gap_1();
            for (detailed, label) in [(false, "Кратко"), (true, "Подробно")] {
                density = density.child(
                    Button::new(("graph-density", detailed as usize))
                        .small()
                        .w(px(84.))
                        .label(crate::i18n::tr(cx, label))
                        .when(state.detailed != detailed, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(o) = this.open.as_mut() {
                                o.graph.detailed = detailed;
                                o.graph.reveal.set(true);
                                cx.notify();
                            }
                        })),
                );
            }
            bar = bar.child(density);
            for (name, step, icon) in [
                (crate::i18n::tr_static("Уменьшить"), -1, IconName::ZoomOut),
                (crate::i18n::tr_static("Увеличить"), 1, IconName::ZoomIn),
            ] {
                bar = bar.child(
                    Button::new(name)
                        .small()
                        .ghost()
                        .icon(icon)
                        .tooltip(name)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(o) = this.open.as_mut() {
                                o.graph.zoom = (o.graph.zoom + step).clamp(-2, 3);
                                o.graph.reveal.set(true);
                                cx.notify();
                            }
                        })),
                );
            }
        }
        body = body.child(bar);
        let Some(node) = selected else {
            return body
                .child(div().p_3().text_sm().child(crate::i18n::tr_static(
                    "Добавьте первый стих через «+ Стих» или начните с собственной мысли.",
                )))
                .into_any_element();
        };
        if state.move_mode {
            return body
                .child(self.diagram(open, Some(&node.node.id), width, cx))
                .into_any_element();
        }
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
                            .child(crate::i18n::message("Из {} ↓", &text)),
                    );
                }
                for (i, id) in model.members[group].iter().enumerate() {
                    if i > 0 {
                        list = list.child(
                            div()
                                .text_center()
                                .text_sm()
                                .child(crate::i18n::tr_static("= Параллельное свидетельство")),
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
            details = details
                .child(crate::i18n::tr_static("Выберите вывод на графе"))
                .child(
                    Button::new("cancel-link")
                        .label(crate::i18n::tr_static("Отмена"))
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
                    h_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(caption(node)),
                        )
                        .child(
                            Button::new("graph-link")
                                .small()
                                .ghost()
                                .icon(IconName::Link2)
                                .label(crate::i18n::tr_static("Связать"))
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
