//! Logical positions for parallel documents with independent line wrapping.
use std::ops::Range;

#[derive(Clone, Copy)]
pub(crate) struct DocumentLocation {
    pub document: u64,
    pub group: Option<u32>,
    pub key: (u64, u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mirror {
    Anchor,
    Interior,
    Cursor,
}

impl DocumentLocation {
    pub(super) fn mirror(self, anchor: Self, cursor: Self) -> Option<Mirror> {
        if self.document == anchor.document
            || anchor.document != cursor.document
            || self.group.is_none()
            || self.group != anchor.group
            || self.group != cursor.group
        {
            return None;
        }
        if self.key == anchor.key {
            Some(Mirror::Anchor)
        } else if self.key == cursor.key {
            Some(Mirror::Cursor)
        } else if (anchor.key.min(cursor.key)..anchor.key.max(cursor.key)).contains(&self.key) {
            Some(Mirror::Interior)
        } else {
            None
        }
    }
}

// Byte offsets are meaningful only within the same text. In a translation
// that uses a different word, highlight the corresponding word as a unit.
pub(super) fn boundary_range(source: &str, peer: &str, selected: Range<usize>) -> (usize, usize) {
    if source == peer {
        (selected.start, selected.end)
    } else {
        (0, peer.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(document: u64, section: u64, part: u32) -> DocumentLocation {
        DocumentLocation {
            document,
            group: Some(7),
            key: (section, part),
        }
    }

    #[test]
    fn reversed_across_sections() {
        let start = at(1, 21, 3);
        let end = at(1, 20, 7);
        assert_eq!(at(2, 21, 3).mirror(start, end), Some(Mirror::Anchor));
        assert_eq!(at(2, 20, 7).mirror(start, end), Some(Mirror::Cursor));
        assert_eq!(at(2, 21, 1).mirror(start, end), Some(Mirror::Interior));
        assert_eq!(at(2, 20, 5).mirror(start, end), None);
        assert_eq!(at(2, 21, 4).mirror(start, end), None);
    }

    #[test]
    fn only_linked_peers() {
        let anchor = at(1, 12, 9);
        let mut peer = at(2, 12, 9);
        assert_eq!(peer.mirror(anchor, anchor), Some(Mirror::Anchor));
        assert_eq!(anchor.mirror(anchor, anchor), None);
        peer.group = Some(8);
        assert_eq!(peer.mirror(anchor, anchor), None);
        peer.group = None;
        let disabled = DocumentLocation {
            group: None,
            ..anchor
        };
        assert_eq!(peer.mirror(disabled, disabled), None);
    }

    #[test]
    fn partial_unicode_word_and_translation() {
        let text = "начало";
        let (a, b) = boundary_range(text, text, 2..8);
        assert_eq!(&text[a..b], "ача");
        assert_eq!(boundary_range(text, "beginning", 2..8), (0, 9));
    }
}
