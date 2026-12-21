//! Session-only groups. A tab belongs to at most one group.
use std::collections::HashMap;

#[derive(Default)]
pub struct Groups(HashMap<u64, u32>);

impl Groups {
    pub fn group(&self, tab: u64) -> Option<u32> {
        self.0.get(&tab).copied()
    }

    pub fn peers(&self, tab: u64) -> impl Iterator<Item = u64> + '_ {
        let group = self.group(tab);
        self.0
            .iter()
            .filter_map(move |(&other, &id)| (tab != other && Some(id) == group).then_some(other))
    }

    pub fn remove(&mut self, tab: u64) {
        if let Some(group) = self.0.remove(&tab) {
            let mut left = self.0.iter().filter(|(_, id)| **id == group);
            if let Some((&last, _)) = left.next()
                && left.next().is_none()
            {
                self.0.remove(&last);
            }
        }
    }

    /// Picking an ungrouped tab adds it. Picking a grouped one joins its group.
    pub fn link(&mut self, source: u64, target: u64) {
        if source == target {
            return;
        }
        if let Some(group) = self.group(target) {
            if self.group(source) != Some(group) {
                self.remove(source);
                self.0.insert(source, group);
            }
        } else {
            let group = self.group(source).unwrap_or_else(|| {
                let seed = uuid::Uuid::now_v7().as_u128() as u32 % 3600;
                // Keep neighbouring groups visually distinct when possible.
                (0..3600)
                    .map(|i| (seed + i * 1379) % 3600)
                    .find(|h| {
                        self.0.values().all(|other| {
                            let d = h.abs_diff(*other);
                            d.min(3600 - d) >= 300
                        })
                    })
                    .unwrap_or_else(|| (0..).find(|h| !self.0.values().any(|id| id == h)).unwrap())
            });
            self.0.insert(source, group);
            self.0.insert(target, group);
        }
    }
}

#[test]
fn groups_are_symmetric_and_dissolve_without_orphans() {
    let mut groups = Groups::default();
    groups.link(1, 2);
    groups.link(3, 4);
    assert_ne!(groups.group(1), groups.group(4));
    assert_eq!(groups.peers(1).collect::<Vec<_>>(), [2]);
    assert_eq!(groups.peers(2).collect::<Vec<_>>(), [1]);
    groups.link(2, 5);
    groups.link(5, 4);
    assert_eq!(groups.peers(5).count(), 2);
    groups.remove(5);
    groups.remove(1);
    assert_eq!(groups.group(2), None);
    assert_eq!(groups.peers(3).collect::<Vec<_>>(), [4]);
}
