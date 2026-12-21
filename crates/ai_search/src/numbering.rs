//! v1 packs a module column into the high six bits of each local reference.
use super::Hit;
use std::collections::HashMap;
const MASK: u32 = (1 << 26) - 1;

pub struct Numbering {
    modules: Vec<String>,
    kjv: usize,
    synodal: usize,
    rows: HashMap<u32, Vec<u32>>,
    pub(crate) keys: Vec<Option<u32>>,
}
impl Numbering {
    pub(crate) fn new(modules: Vec<String>, refs: Vec<u32>) -> anyhow::Result<Self> {
        let find = |name| {
            modules
                .iter()
                .position(|m| m == name)
                .ok_or_else(|| anyhow::anyhow!("Missing numbering column {name}"))
        };
        let kjv = find("KJPCE+")?;
        let synodal = find("RSTI")?;
        let chunks = refs.chunks_exact(modules.len());
        let mut rows: HashMap<_, _> = chunks
            .clone()
            .filter(|r| r[kjv] != 0)
            .map(|r| (r[kjv] & MASK, r.to_vec()))
            .collect();
        let keys = chunks
            .map(|r| {
                if r[kjv] != 0 {
                    return Some(r[kjv] & MASK);
                }
                // Supplementary rows have local coordinates only. Never let a
                // local Psalm number overwrite an unrelated canonical passage.
                let key = r.iter().find(|&&x| x != 0)? & MASK;
                if r.iter().any(|&x| x != 0 && x & MASK != key) {
                    return None;
                }
                let row = rows.entry(key).or_insert_with(|| vec![0; modules.len()]);
                if row[kjv] != 0 {
                    return None;
                }
                for (dst, &src) in row.iter_mut().zip(r) {
                    if src != 0 {
                        *dst = src
                    }
                }
                Some(key)
            })
            .collect();
        Ok(Self {
            modules,
            kjv,
            synodal,
            rows,
            keys,
        })
    }
    pub fn column(&self, module: &str, russian: bool) -> usize {
        self.modules
            .iter()
            .position(|m| m.eq_ignore_ascii_case(module))
            .unwrap_or(if russian { self.synodal } else { self.kjv })
    }
    pub fn resolve(&self, hit: &Hit, column: usize) -> Option<(i64, u16, u16)> {
        let key = (hit.book as u32) << 16 | (hit.chapter as u32) << 8 | hit.verse as u32;
        let r = self.rows.get(&key)?.get(column)? & MASK;
        (r != 0).then(|| unpack(r))
    }
}
pub(crate) fn unpack(r: u32) -> (i64, u16, u16) {
    ((r >> 16) as i64, ((r >> 8) & 255) as u16, (r & 255) as u16)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_collision_does_not_replace_psalm() {
        let key = 230 << 16 | 23 << 8 | 1;
        let n = Numbering::new(
            vec!["KJPCE+".into(), "RSTI".into()],
            vec![key, (1 << 26) + key - 256, 0, (1 << 26) + key],
        )
        .unwrap();
        let h = Hit {
            book: 230,
            chapter: 23,
            verse: 1,
            relevance: 0.9,
        };
        assert_eq!(n.keys, vec![Some(key), None]);
        assert_eq!(n.resolve(&h, n.column("another", true)), Some((230, 22, 1)));
        assert_eq!(
            n.resolve(&h, n.column("another", false)),
            Some((230, 23, 1))
        );
        assert_eq!(n.resolve(&h, n.column("RSTI", false)), Some((230, 22, 1)));
    }
}
