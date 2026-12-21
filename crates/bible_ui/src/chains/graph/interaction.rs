use super::*;
use gpui_kit::component::{Icon, tooltip::Tooltip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Port {
    Cause,
    Parallel,
    Effect,
}
impl Port {
    fn placement(self, id: String) -> Placement {
        match self {
            Self::Cause => Placement::Before { target: id },
            Self::Parallel => Placement::Parallel { anchor: id },
            Self::Effect => Placement::Conclusion { parent: id },
        }
    }
    fn endpoints(self, origin: String, other: String) -> Option<(String, String)> {
        match self {
            Self::Cause => Some((other, origin)),
            Self::Effect => Some((origin, other)),
            Self::Parallel => None,
        }
    }
}

pub(super) struct Target {
    pub group: String,
    pub origin: (f32, f32),
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Target {
    pub fn contains(&self, p: Point<Pixels>) -> bool {
        (self.x..=self.x + self.w).contains(&f32::from(p.x))
            && (self.y..=self.y + self.h).contains(&f32::from(p.y))
    }
}

pub(super) enum Gesture {
    Pan {
        start: Point<Pixels>,
        offset: Point<Pixels>,
    },
    Card {
        id: String,
        group: String,
        start: Point<Pixels>,
        origin: (f32, f32),
        moved: bool,
    },
    Wire {
        id: String,
        port: Port,
        start: Point<Pixels>,
        at: Point<Pixels>,
        moved: bool,
    },
}
pub(super) fn translated(origin: (f32, f32), delta: Point<Pixels>) -> (f32, f32) {
    (
        (origin.0 + f32::from(delta.x)).max(12. - PAD),
        (origin.1 + f32::from(delta.y)).max(12. - PAD),
    )
}
pub(super) fn dragged(delta: Point<Pixels>) -> bool {
    delta.x.abs().max(delta.y.abs()) > px(6.)
}

impl GraphState {
    pub(super) fn local(&self, point: Point<Pixels>) -> Point<Pixels> {
        point - self.scroll.bounds().origin - self.scroll.offset()
    }

    pub(super) fn move_pointer(&mut self, position: Point<Pixels>) -> bool {
        let local = self.local(position);
        match self.gesture.as_mut() {
            Some(Gesture::Pan { start, offset }) => {
                let delta = position - *start;
                if !dragged(delta) {
                    return false;
                }
                self.scroll.set_offset(*offset + delta);
            }
            Some(Gesture::Card {
                group,
                start,
                origin,
                moved,
                ..
            }) => {
                let delta = local - *start;
                if !*moved && !dragged(delta) {
                    return false;
                }
                *moved = true;
                self.positions
                    .insert(group.clone(), translated(*origin, delta));
            }
            Some(Gesture::Wire {
                start, at, moved, ..
            }) => {
                *at = local;
                *moved |= dragged(local - *start);
            }
            None => return false,
        }
        true
    }
}

impl Gesture {
    pub fn pointer(&self) -> Option<Point<Pixels>> {
        if let Self::Wire {
            at,
            moved: true,
            port: Port::Effect | Port::Cause,
            ..
        } = self
        {
            Some(*at)
        } else {
            None
        }
    }

    pub fn preview(&self, color: Hsla) -> Option<AnyElement> {
        let Self::Wire { start, port, .. } = self else {
            return None;
        };
        let at = self.pointer()?;
        let (from, to) = if *port == Port::Cause {
            (at, *start)
        } else {
            (*start, at)
        };
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let a = bounds.origin + from;
                    let b = bounds.origin + to;
                    let delta = b - a;
                    let dx = f32::from(delta.x);
                    let dy = f32::from(delta.y);
                    let length = dx.hypot(dy);
                    if length < 1. {
                        return;
                    }
                    let (x, y) = (dx / length, dy / length);
                    let mut line = PathBuilder::stroke(px(2.));
                    line.move_to(a);
                    line.line_to(b);
                    for sign in [-1., 1.] {
                        line.move_to(b);
                        line.line_to(
                            b - point(px(10. * x + sign * 5. * y), px(10. * y - sign * 5. * x)),
                        );
                    }
                    if let Ok(path) = line.build() {
                        window.paint_path(path, color);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full()
            .into_any_element(),
        )
    }
}

impl ChainsPanel {
    pub(super) fn persist_positions(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        match shell::chains::save_graph_positions(app_services(cx), &o.view.id, &o.graph.positions)
        {
            Ok(()) => navigation::notify_chains_changed(cx),
            Err(e) => {
                self.error = Some(crate::i18n::message(
                    "Не удалось сохранить расположение графа — {}",
                    format_args!("{e:#}"),
                ))
            }
        }
    }

    pub(super) fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(gesture) = self.open.as_mut().and_then(|o| o.graph.gesture.take()) {
            if matches!(gesture, Gesture::Card { moved: true, .. }) {
                self.persist_positions(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn ports(
        &self,
        id: &str,
        x: f32,
        y: f32,
        has_input: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mobile = crate::mobile::is_mobile_layout();
        let size = if mobile { 44. } else { 32. };
        let (bg, line, fg, tint) = (
            cx.theme().background,
            cx.theme().border,
            cx.theme().foreground,
            cx.theme().primary,
        );
        let mut row = h_flex()
            .absolute()
            .left(px(x - size * 1.5 - 1.))
            .top(px(y))
            .rounded_full()
            .bg(bg)
            .border_1()
            .border_color(line)
            .shadow_sm();
        for (port, icon, tip) in [
            (
                Port::Cause,
                IconName::ArrowUp,
                if has_input {
                    crate::i18n::tr_static("Добавить недостающую часть")
                } else {
                    crate::i18n::tr_static("Добавить основание")
                },
            ),
            (
                Port::Parallel,
                IconName::Equal,
                crate::i18n::tr_static("Добавить параллельный стих"),
            ),
            (
                Port::Effect,
                IconName::ArrowDown,
                crate::i18n::tr_static("Добавить следствие или протянуть стрелку"),
            ),
        ] {
            let key = id.to_owned();
            row = row.child(
                h_flex()
                    .id(SharedString::from(format!("port-{id}-{port:?}")))
                    .size(px(size))
                    .rounded_full()
                    .justify_center()
                    .items_center()
                    .text_color(fg)
                    .cursor_pointer()
                    .hover(move |s| s.bg(tint.opacity(0.16)).text_color(tint))
                    .when(!mobile, |el| {
                        el.tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                    })
                    .child(Icon::new(icon).small())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(o) = this.open.as_mut() {
                                let start = o.graph.local(event.position);
                                o.graph.gesture = Some(Gesture::Wire {
                                    id: key.clone(),
                                    port,
                                    start,
                                    at: start,
                                    moved: false,
                                });
                            }
                        }),
                    ),
            );
        }
        row.into_any_element()
    }

    pub(super) fn end_gesture(
        &mut self,
        position: Point<Pixels>,
        targets: &[Target],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(o) = self.open.as_mut() else { return };
        let point = o.graph.local(position);
        let Some(gesture) = o.graph.gesture.take() else {
            return;
        };
        cx.notify();
        match gesture {
            Gesture::Pan { .. } => {}
            Gesture::Card {
                id, moved, start, ..
            } => {
                if moved {
                    self.persist_positions(cx);
                } else if !dragged(point - start) {
                    self.select_vertex(id, cx);
                }
            }
            Gesture::Wire {
                id,
                port,
                start,
                moved,
                ..
            } => {
                if !moved && !dragged(point - start) {
                    self.start_form(port.placement(id), window, cx);
                    return;
                }
                if port == Port::Parallel {
                    return;
                }
                if let Some(target) = targets.iter().find(|t| t.contains(point)) {
                    if target.id == id {
                        return;
                    }
                    if let Some((from, to)) = port.endpoints(id, target.id.clone()) {
                        o.graph.linking = Some(from);
                        self.select_vertex(to, cx);
                    }
                } else {
                    self.start_form(port.placement(id), window, cx);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Port;
    #[test]
    fn dragging_from_upper_port_reverses_direction() {
        assert_eq!(
            Port::Cause.endpoints("B".into(), "A".into()),
            Port::Effect.endpoints("A".into(), "B".into())
        );
        assert!(Port::Parallel.endpoints("A".into(), "B".into()).is_none());
    }
    #[test]
    fn drag_moves_card_freely_in_both_axes() {
        use super::{Gesture, GraphState, point, px};
        let mut state = GraphState::default();
        state.gesture = Some(Gesture::Card {
            id: "a".into(),
            group: "a".into(),
            start: point(px(100.), px(90.)),
            origin: (10., 20.),
            moved: false,
        });
        assert!(!state.move_pointer(point(px(103.), px(94.))));
        assert!(state.positions.is_empty());
        assert!(state.move_pointer(point(px(104.), px(50.))));
        assert_eq!(state.positions["a"], (14., -20.));
        state.move_pointer(point(px(600.), px(190.)));
        assert_eq!(state.positions["a"], (510., 120.));
    }
    #[test]
    fn drag_hit_testing_accounts_for_scroll_and_click_slop() {
        use super::{Gesture, GraphState, Port, Target, point, px};
        let mut state = GraphState::default();
        state.scroll.set_offset(point(px(-40.), px(-90.)));
        let start = state.local(point(px(40.), px(30.)));
        state.gesture = Some(Gesture::Wire {
            id: "a".into(),
            port: Port::Effect,
            start,
            at: start,
            moved: false,
        });
        state.move_pointer(point(px(41.), px(32.)));
        assert!(state.gesture.as_ref().unwrap().pointer().is_none());
        state.move_pointer(point(px(130.), px(140.)));
        let at = state.gesture.as_ref().unwrap().pointer().unwrap();
        assert!(
            Target {
                id: "b".into(),
                group: "b".into(),
                origin: (150., 210.),
                x: 150.,
                y: 210.,
                w: 128.,
                h: 54.
            }
            .contains(at)
        );
    }
}
