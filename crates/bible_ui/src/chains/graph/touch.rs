use super::*;
use std::rc::Rc;

/// Preview the entire parallel group. Only a completed gesture changes the
/// stored coordinates, so cancellation also respects incoming sync updates.
pub(super) struct CardDrag {
    pub group: String,
    start: Point<Pixels>,
    origin: (f32, f32),
    preview: Option<(f32, f32)>,
}

#[derive(Debug, PartialEq)]
enum Action {
    Ignore,
    Preview,
    Save,
}

impl GraphState {
    pub(super) fn card_position(&self, id: &str) -> Option<(f32, f32)> {
        self.touch
            .as_ref()
            .filter(|drag| drag.group == id)
            .and_then(|drag| drag.preview)
            .or_else(|| self.positions.get(id).copied())
    }

    fn touch_card(
        &mut self,
        phase: TouchPhase,
        start: Point<Pixels>,
        at: Point<Pixels>,
        targets: &[Target],
    ) -> Action {
        if phase == TouchPhase::Started {
            let local = self.local(start);
            let Some(card) = targets.iter().rev().find(|t| t.contains(local)) else {
                return Action::Ignore;
            };
            self.gesture = None;
            self.reveal.set(false);
            self.touch = Some(CardDrag {
                group: card.group.clone(),
                origin: card.origin,
                start: local,
                preview: None,
            });
            return Action::Preview;
        }
        let local = self.local(at);
        let Some(drag) = self.touch.as_mut() else {
            return Action::Ignore;
        };
        if phase == TouchPhase::Cancelled {
            self.touch = None;
            return Action::Preview;
        }
        let delta = local - drag.start;
        if drag.preview.is_some() || interaction::dragged(delta) {
            drag.preview = Some(interaction::translated(drag.origin, delta));
        }
        if phase == TouchPhase::Ended {
            let drag = self.touch.take().unwrap();
            if let Some(pos) = drag.preview {
                self.positions.insert(drag.group, pos);
                return Action::Save;
            }
        }
        Action::Preview
    }
}

// Claim only contacts that start on a card. GPUI handles taps, scrolling
// and pinch on the remaining surface. Continue outside the original hitbox.
pub(super) fn layer(
    targets: Rc<Vec<Target>>,
    direct: bool,
    cx: &mut Context<ChainsPanel>,
) -> AnyElement {
    let owner = cx.weak_entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let handle = move |phase: TouchPhase,
                               start: Point<Pixels>,
                               at: Point<Pixels>,
                               window: &mut Window,
                               cx: &mut App| {
                if phase == TouchPhase::Started && !hitbox.is_hovered_at(start, window) {
                    return;
                }
                let Some(panel) = owner.upgrade() else { return };
                panel.update(cx, |this, cx| {
                    let Some(open) = this.open.as_mut() else {
                        return;
                    };
                    if direct != open.graph.move_mode {
                        return;
                    }
                    let action = open.graph.touch_card(phase, start, at, &targets);
                    if action == Action::Ignore {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    if !direct && phase == TouchPhase::Started {
                        window.capture_long_press(&cx.entity());
                    }
                    if action == Action::Save {
                        this.persist_positions(cx);
                    }
                    cx.notify();
                });
            };
            if direct {
                window.on_mouse_event(move |e: &TouchDragEvent, phase, window, cx| {
                    if phase.bubble() {
                        handle(e.phase, e.start_position, e.position, window, cx);
                    }
                });
            } else {
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if phase.bubble() {
                        handle(e.phase, e.start_position, e.position, window, cx);
                    }
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Action, GraphState, HashMap, PAD, Pixels, Point, Target, TouchPhase, point, px};
    fn p(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }
    fn card() -> Target {
        Target {
            id: "verse".into(),
            group: "group".into(),
            origin: (30., 50.),
            x: PAD + 30.,
            y: PAD + 50.,
            w: 128.,
            h: 54.,
        }
    }
    #[test]
    fn touch_tracks_scrolled_group_and_saves_release_coordinates_once() {
        let mut state = GraphState::with_positions(HashMap::new());
        let start = p(65., 70.);
        assert_eq!(
            state.touch_card(TouchPhase::Started, start, start, &[card()]),
            Action::Preview
        );
        assert_eq!(
            state.touch_card(TouchPhase::Moved, start, p(190., 25.), &[]),
            Action::Preview
        );
        assert_eq!(state.card_position("group"), Some((155., 5.)));
        assert!(state.positions.is_empty());
        assert_eq!(
            state.touch_card(TouchPhase::Ended, start, p(220., 12.), &[]),
            Action::Save
        );
        assert_eq!(state.positions["group"], (185., -8.));
        assert_eq!(
            state.touch_card(TouchPhase::Ended, start, p(220., 12.), &[]),
            Action::Ignore
        );
    }
    #[test]
    fn background_is_free_and_cancel_or_jitter_never_commits() {
        let mut state = GraphState::with_positions(HashMap::new());
        let start = p(48., 68.);
        assert_eq!(
            state.touch_card(TouchPhase::Started, p(2., 2.), p(2., 2.), &[card()]),
            Action::Ignore
        );
        state.touch_card(TouchPhase::Started, start, start, &[card()]);
        assert_eq!(
            state.touch_card(TouchPhase::Ended, start, p(50., 70.), &[]),
            Action::Preview
        );
        assert!(state.positions.is_empty());
        state.touch_card(TouchPhase::Started, start, start, &[card()]);
        state.touch_card(TouchPhase::Moved, start, p(100., 140.), &[]);
        state.refresh_positions(HashMap::from([("group".into(), (15., 10.))]));
        assert_eq!(
            state.touch_card(TouchPhase::Cancelled, start, start, &[]),
            Action::Preview
        );
        assert_eq!(state.card_position("group"), Some((15., 10.)));
    }
}
