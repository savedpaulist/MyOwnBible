//! A cache belongs to one open book (or plan) and one set of parse settings.
//! The list owns only a weak reference, so navigation invalidates old work.
use crate::services::app_services_arc;
use bible_domain::{
    ids::{BookNumber, ModuleId},
    ports::VerseSource as _,
};
use gpui_kit::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
};

type Key = (BookNumber, u16);
type Page<T> = HashMap<u16, Rc<T>>;
type Prepare<T> = dyn Fn(u16, u16, String) -> T + Send + Sync;

struct Flight {
    index: usize,
    urgent: bool,
    token: Arc<()>,
    _task: Task<()>,
}

pub(crate) struct ChapterCache<T> {
    module: ModuleId,
    owner: EntityId,
    prepare: Arc<Prepare<T>>,
    chapters: Vec<Key>,
    row_chapter: Vec<Option<usize>>,
    // Failed chapters count as ready so an error cannot cause a render loop.
    pages: RefCell<HashMap<usize, Page<T>>>,
    flight: RefCell<Option<Flight>>,
    demand: RefCell<Vec<usize>>,
    revision: Cell<u64>,
}

pub(crate) struct Frame<T> {
    cache: Weak<ChapterCache<T>>,
    requested: Rc<RefCell<Vec<usize>>>,
}

pub(crate) enum Lookup<T> {
    Pending,
    Missing,
    Ready(Rc<T>),
}

impl<T: Send + 'static> Frame<T> {
    pub fn verse(&self, row: usize, verse: u16) -> Lookup<T> {
        let Some(cache) = self.cache.upgrade() else {
            return Lookup::Pending;
        };
        let Some(index) = cache.row_chapter[row] else {
            return Lookup::Missing;
        };
        let mut requested = self.requested.borrow_mut();
        if !requested.contains(&index) {
            requested.push(index);
        }
        let pages = cache.pages.borrow();
        match pages.get(&index) {
            None => Lookup::Pending,
            Some(page) => page
                .get(&verse)
                .cloned()
                .map_or(Lookup::Missing, Lookup::Ready),
        }
    }
}

// GPUI asks for the anchor first, then the rest of the viewport and overdraw.
// Pin that working set and at most one neighboring chapter on each side.
fn schedule(demand: &[usize], count: usize) -> Vec<usize> {
    let mut order = demand.to_vec();
    if let (Some(first), Some(last)) = (demand.iter().min(), demand.iter().max()) {
        if last + 1 < count {
            order.push(last + 1);
        }
        if *first > 0 {
            order.push(first - 1);
        }
    }
    order
}

fn next_request<T>(
    pages: &mut HashMap<usize, Page<T>>,
    demand: &[usize],
    count: usize,
) -> Option<(usize, bool)> {
    let order = schedule(demand, count);
    pages.retain(|ix, _| order.contains(ix));
    order
        .into_iter()
        .enumerate()
        .find(|(_, ix)| !pages.contains_key(ix))
        .map(|(rank, index)| (index, rank < demand.len()))
}

impl<T: Send + 'static> ChapterCache<T> {
    pub fn new(
        module: ModuleId,
        owner: EntityId,
        list: &ListState,
        rows: impl Iterator<Item = Option<Key>>,
        prepare: impl Fn(u16, u16, String) -> T + Send + Sync + 'static,
    ) -> Rc<Self> {
        let mut chapters = Vec::new();
        let row_chapter = rows
            .map(|key| {
                key.map(|key| {
                    if chapters.last() != Some(&key) {
                        chapters.push(key);
                    }
                    chapters.len() - 1
                })
            })
            .collect();
        let cache = Rc::new(Self {
            module,
            owner,
            prepare: Arc::new(prepare),
            chapters,
            row_chapter,
            pages: RefCell::default(),
            flight: RefCell::default(),
            demand: RefCell::default(),
            revision: Cell::new(0),
        });
        let weak = Rc::downgrade(&cache);
        list.set_item_measurement_readiness(move |row, _| {
            weak.upgrade().is_none_or(|cache| {
                cache
                    .row_chapter
                    .get(row)
                    .copied()
                    .flatten()
                    .is_none_or(|index| cache.pages.borrow().contains_key(&index))
            })
        });
        cache
    }

    pub fn module(&self) -> &ModuleId {
        &self.module
    }

    pub fn pause(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        self.flight.take();
        self.demand.borrow_mut().clear();
    }

    pub fn prioritize(self: &Rc<Self>, row: usize, cx: &mut App) {
        self.revision.set(self.revision.get().wrapping_add(1));
        if let Some(index) = self.row_chapter.get(row).copied().flatten() {
            self.set_demand(vec![index], cx);
        }
    }

    fn set_demand(self: &Rc<Self>, demand: Vec<usize>, cx: &mut App) {
        if !demand.is_empty() && *self.demand.borrow() != demand {
            self.demand.replace(demand);
            self.pump(cx);
        }
    }

    pub fn cached(&self, row: usize, verse: u16) -> Option<Rc<T>> {
        let index = self.row_chapter.get(row).copied().flatten()?;
        self.pages.borrow().get(&index)?.get(&verse).cloned()
    }

    pub fn frame(self: &Rc<Self>, cx: &mut App) -> Frame<T> {
        let requested = Rc::new(RefCell::new(Vec::new()));
        let frame = Frame {
            cache: Rc::downgrade(self),
            requested: requested.clone(),
        };
        let weak = frame.cache.clone();
        // A link may supersede this frame before GPUI flushes deferred work.
        let revision = self.revision.get();
        cx.defer(move |cx| {
            if let Some(cache) = weak.upgrade()
                && cache.revision.get() == revision
            {
                cache.set_demand(requested.take(), cx);
            }
        });
        frame
    }

    // One in-flight chapter per view. Replace the queue on every scroll,
    // including when the new target was previously a low-priority neighbor.
    fn pump(self: &Rc<Self>, cx: &mut App) {
        let demand = self.demand.borrow();
        let Some((index, urgent)) =
            next_request(&mut self.pages.borrow_mut(), &demand, self.chapters.len())
        else {
            self.flight.take();
            return;
        };
        let mut flight = self.flight.borrow_mut();
        if flight
            .as_ref()
            .is_some_and(|job| job.index == index && job.urgent == urgent)
        {
            return;
        }
        flight.take();
        let token = Arc::new(());
        let alive = Arc::downgrade(&token);
        let (book, chapter) = self.chapters[index];
        let services = app_services_arc(cx);
        let module = self.module.clone();
        let prepare = self.prepare.clone();
        let priority = if urgent {
            Priority::High
        } else {
            Priority::Low
        };
        // Give a fling time to supersede speculative reads before taking the DB lock.
        let delay = (!urgent).then(|| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(32))
        });
        let job = cx
            .background_executor()
            .spawn_with_priority(priority, async move {
                if let Some(delay) = delay {
                    delay.await;
                }
                if alive.strong_count() == 0 {
                    return None;
                }
                let rows = match services.registry.chapter(&module, book, chapter) {
                    Ok(rows) => rows,
                    Err(err) => {
                        log::error!("Loading {module} {}:{chapter}: {err:#}", book.0);
                        Vec::new()
                    }
                };
                let mut page = Vec::with_capacity(rows.len());
                for row in rows {
                    if alive.strong_count() == 0 {
                        return None;
                    }
                    page.push((row.verse, prepare(chapter, row.verse, row.text)));
                }
                Some(page)
            });
        let weak = Rc::downgrade(self);
        let check = Arc::downgrade(&token);
        let task = cx.spawn(async move |cx| {
            let Some(page) = job.await else { return };
            let Some(cache) = weak.upgrade() else { return };
            if !cache
                .flight
                .borrow()
                .as_ref()
                .is_some_and(|job| check.ptr_eq(&Arc::downgrade(&job.token)))
            {
                return;
            }
            cache.flight.take();
            cache.pages.borrow_mut().insert(
                index,
                page.into_iter().map(|(v, t)| (v, Rc::new(t))).collect(),
            );
            cx.update(|cx| {
                if urgent {
                    cx.notify(cache.owner);
                }
                cache.pump(cx);
            });
        });
        *flight = Some(Flight {
            index,
            urgent,
            token,
            _task: task,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, next_request, schedule};
    use std::collections::HashMap;

    #[test]
    fn jump_replaces_prefetch_and_preserves_anchor_priority() {
        let mut pages = HashMap::<usize, Page<()>>::new();
        pages.insert(1, Page::new());
        assert_eq!(next_request(&mut pages, &[1], 150), Some((2, false)));
        assert_eq!(
            next_request(&mut pages, &[118, 119, 117], 150),
            Some((118, true))
        );
        assert!(pages.is_empty());
        pages.insert(118, Page::new());
        assert_eq!(
            next_request(&mut pages, &[118, 119, 117], 150),
            Some((119, true))
        );
        assert_eq!(next_request(&mut pages, &[149], 150), Some((149, true)));
        assert_eq!(schedule(&[149], 150), vec![149, 148]);
        assert_eq!(schedule(&[0], 1), vec![0]);
    }

    #[test]
    fn cache_does_not_grow_after_sequential_and_random_seeks() {
        let mut pages = HashMap::<usize, Page<()>>::new();
        for chapter in (0..150).chain([0, 105, 149, 3, 70, 69, 67, 0]) {
            while let Some((ix, urgent)) = next_request(&mut pages, &[chapter], 150) {
                assert_eq!(urgent, chapter == ix);
                pages.insert(ix, Page::new());
            }
            assert!(pages.len() <= 3);
            assert!(pages.contains_key(&chapter));
            assert!(pages.keys().all(|i| i.abs_diff(chapter) <= 1));
        }
    }

    #[test]
    fn prefetch_becomes_urgent_when_user_scrolls_to_it() {
        let mut pages = HashMap::<usize, Page<()>>::new();
        pages.insert(3, Page::new());
        assert_eq!(next_request(&mut pages, &[3], 10), Some((4, false)));
        assert_eq!(next_request(&mut pages, &[4, 3], 10), Some((4, true)));
        pages.insert(4, Page::new());
        assert_eq!(next_request(&mut pages, &[4, 3], 10), Some((5, false)));
    }
}
