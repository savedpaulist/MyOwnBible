use super::*;

#[derive(Default)]
struct Links {
    groups: shell::tab_sync::Groups,
    readers: HashMap<u64, WeakEntity<ReaderPanel>>,
}
impl Global for Links {}

pub(super) fn selection_group(tab: u64, cx: &App) -> Option<u32> {
    if app_services(cx).settings().sync_tab_selection {
        cx.global::<Links>().groups.group(tab)
    } else {
        None
    }
}

impl ReaderPanel {
    pub(super) fn register_reader(&self, cx: &mut Context<Self>) {
        if !cx.has_global::<Links>() {
            cx.set_global(Links::default());
        }
        let reader = cx.weak_entity();
        cx.global_mut::<Links>().readers.insert(self.tab_id, reader);
        cx.on_release(|this, cx| {
            cx.global::<ReaderLineBounds>()
                .0
                .borrow_mut()
                .remove(&this.tab_id);
            let links = cx.global_mut::<Links>();
            links.readers.remove(&this.tab_id);
            links.groups.remove(this.tab_id);
        })
        .detach();
    }

    pub(crate) fn sync_label(&self) -> Option<String> {
        if self.plan_date.is_some() || self.book.is_none() {
            return None;
        }
        Some(format!(
            "{} · {}  #{}",
            self.module.as_ref()?,
            self.location_label(),
            self.tab_id
        ))
    }

    pub(crate) fn group_color(&self, cx: &App) -> Option<Hsla> {
        let group = cx.global::<Links>().groups.group(self.tab_id)?;
        let base = cx.theme().primary;
        let light = cx.theme().background.l > 0.5;
        Some(hsla(
            (base.h + group as f32 / 3600.).fract(),
            base.s.clamp(0.45, 0.82),
            if light {
                base.l.clamp(0.32, 0.45)
            } else {
                base.l.clamp(0.62, 0.78)
            },
            1.,
        ))
    }

    pub(crate) fn sync_id(&self) -> u64 {
        self.tab_id
    }

    pub(crate) fn link_tab(&self, other: Option<u64>, window: &mut Window, cx: &mut App) {
        let links = cx.global_mut::<Links>();
        if let Some(other) = other {
            links.groups.link(self.tab_id, other);
            self.send_position(window, cx);
            self.publish_location(cx);
        } else {
            links.groups.remove(self.tab_id);
        }
        cx.refresh_windows();
    }

    pub(super) fn send_position(&self, window: &mut Window, cx: &mut App) {
        let Some(book) = self.book else { return };
        let (chapter, verse) = self.current_position();
        let top = self.list_state.logical_scroll_top();
        let fraction = if !self.interlinear.continuous()
            && matches!(self.rows.get(top.item_ix), Some(Row::Verse { .. }))
        {
            self.list_state
                .bounds_for_item(top.item_ix)
                .map_or(0., |b| {
                    (top.offset_in_item / b.size.height.max(px(1.))).clamp(0., 0.999)
                })
        } else {
            0.
        };
        let links = cx.global::<Links>();
        let peers = links
            .groups
            .peers(self.tab_id)
            .filter_map(|id| links.readers.get(&id).cloned())
            .collect::<Vec<_>>();
        for peer in peers {
            let _ = peer.update(cx, |reader, cx| {
                let Some(module) = reader.module.clone() else {
                    return;
                };
                if reader.book != Some(book) {
                    let Ok(model) = shell::services::book_index(app_services(cx), &module, book)
                    else {
                        return;
                    };
                    if !model.items.contains(&(chapter, verse)) {
                        return;
                    }
                    reader.apply_model(
                        model,
                        &OpenBook::at(module, book, chapter, verse),
                        window,
                        cx,
                    );
                }
                let (_, Some((item_ix, _, _))) = shell::reading_rows::locate(
                    &reader.rows,
                    &reader.chapter_rows,
                    Some(chapter),
                    Some(verse),
                ) else {
                    return;
                };

                reader.following.set(true);
                if reader.interlinear.continuous() && reader.interlinear.anchor != item_ix {
                    reader.interlinear.anchor = item_ix;
                    reader.list_state.reset(reader.rows.len());
                }
                reader.list_state.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
                if fraction > 0.
                    && let Some(bounds) = reader.list_state.bounds_for_item(item_ix)
                {
                    reader.list_state.scroll_to(ListOffset {
                        item_ix,
                        offset_in_item: bounds.size.height * fraction,
                    });
                }
                reader.position = (chapter, verse);
                cx.notify();
            });
        }
    }
}
