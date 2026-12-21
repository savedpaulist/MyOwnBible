use super::*;

impl GraphState {
    pub(super) fn height(&self, id: &str) -> f32 {
        self.heights.get(id).copied().unwrap_or(54.)
    }

    pub(super) fn visible_members<'a>(
        &self,
        group: &str,
        ids: &'a [String],
        selected: Option<&str>,
    ) -> &'a [String] {
        if self.expanded.contains(group) {
            return ids;
        }
        let index = ids
            .iter()
            .position(|id| Some(id.as_str()) == selected)
            .unwrap_or(0);
        &ids[index..=index]
    }
}

impl<'a> Layout<'a> {
    pub(super) fn new(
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
        let card = ((if state.detailed { 278. } else { 196. }) + state.zoom as f32 * 16.).max(
            if crate::mobile::is_mobile_layout() {
                124.
            } else {
                104.
            },
        );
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
                let members = &model.members[id];
                let visible = state.visible_members(id, members, selected);
                let heights = visible.iter().map(|member| state.height(member));
                let h = if vertical {
                    heights.sum::<f32>() + extra * 20.
                } else {
                    heights.fold(0., f32::max)
                } + if count > 1 { 44. } else { 0. };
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
            layout.height += tallest
                + if crate::mobile::is_mobile_layout() {
                    112.
                } else {
                    96.
                };
        }
        for b in layout.boxes.values_mut() {
            b.x += (layout.width - widths[b.row]) / 2.;
        }
        for (&id, b) in &mut layout.boxes {
            if let Some((x, y)) = state.card_position(id) {
                b.x = x;
                b.y = y;
            }
            b.x += PAD;
            b.y += PAD;
            layout.width = layout.width.max(b.x + b.w + 16. - PAD);
        }
        // Saved positions refer to whichever card size was in use during
        // the drag. Resolve overlaps only for display, preserving those positions
        // when comments are collapsed or the reader switches back to brief mode.
        if !state.positions.is_empty()
            && state.touch.is_none()
            && !matches!(state.gesture, Some(Gesture::Card { moved: true, .. }))
        {
            let mut ids = layout.boxes.keys().copied().collect::<Vec<_>>();
            ids.sort_by(|a, b| {
                layout.boxes[a]
                    .y
                    .total_cmp(&layout.boxes[b].y)
                    .then(a.cmp(b))
            });
            let mut placed: Vec<BoxAt> = Vec::new();
            for id in ids {
                let b = layout.boxes.get_mut(id).unwrap();
                for other in &placed {
                    if b.x < other.x + other.w
                        && b.x + b.w > other.x
                        && b.y < other.y + other.h
                        && b.y + b.h > other.y
                    {
                        b.y = other.y + other.h + 96.;
                    }
                }
                let index = placed.partition_point(|p| p.y <= b.y);
                placed.insert(index, *b);
            }
        }
        let mut gutter = layout.width + PAD;
        for (row, ids) in rows.iter().enumerate() {
            for &target in ids {
                let Some(parents) = model.graph.parents.get(target) else {
                    continue;
                };
                let b = layout.boxes[target];
                let manual = !state.positions.is_empty() || state.touch.is_some();
                let mut normal = (0., -1.);
                if manual {
                    let mut delta = (0., 0.);
                    for p in parents {
                        if let Some(a) = layout.boxes.get(p.as_str()) {
                            delta.0 += a.center() - b.center();
                            delta.1 += a.y + a.h / 2. - b.y - b.h / 2.;
                        }
                    }
                    normal = b.side(delta.0, delta.1);
                }
                let (x, y) = b.anchor(normal);
                let to = (x + 32. * normal.0, y + 32. * normal.1);
                let mut visible = false;
                for parent in parents {
                    let Some(&a) = layout.boxes.get(parent.as_str()) else {
                        continue;
                    };
                    visible = true;
                    let detour = if !manual && row > a.row + 1 {
                        let turn = layout.boxes[rows[a.row + 1][0]].y - 26.;
                        let lane = gutter;
                        gutter += 12.;
                        Some((lane, turn))
                    } else {
                        None
                    };
                    layout.wires.push(Route {
                        from: if manual {
                            a.anchor(a.side(to.0 - a.center(), to.1 - a.y - a.h / 2.))
                        } else {
                            (a.center(), a.y + a.h)
                        },
                        to,
                        source: parent,
                        target,
                        detour,
                    });
                }
                if visible {
                    layout.joins.push((x, y, parents.len() > 1, target, normal));
                }
            }
        }
        layout.width = gutter + PAD;
        layout.height = layout
            .boxes
            .values()
            .map(|b| b.y + b.h + 60. + PAD)
            .fold(0., f32::max);
        layout
    }
}
