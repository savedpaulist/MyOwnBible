//! Parallel evidence is one logical vertex. Original edges retain their endpoints.
use crate::chains::{ChainEdge, ChainGraph, ChainNode};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct Reasoning {
    pub graph: ChainGraph,
    pub members: HashMap<String, Vec<String>>,
    pub group: HashMap<String, String>,
}

impl Reasoning {
    pub fn build(raw: &ChainGraph, mut group: HashMap<String, String>) -> Result<Self> {
        let mut members = HashMap::<String, Vec<String>>::new();
        let mut vertices = Vec::<ChainNode>::new();
        for id in &raw.topo_order {
            let key = group.entry(id.clone()).or_insert_with(|| id.clone());
            let list = members.entry(key.clone()).or_default();
            if list.is_empty() {
                let mut node = raw.nodes[id].clone();
                node.id = key.clone();
                vertices.push(node);
            }
            list.push(id.clone());
        }
        let mut pairs = HashSet::new();
        let mut edges = Vec::new();
        for edge in &raw.edges {
            let a = &group[&edge.source_node_id];
            let b = &group[&edge.target_node_id];
            if pairs.insert((a, b)) {
                edges.push(ChainEdge {
                    chain_id: raw.chain_id.clone(),
                    source_node_id: a.clone(),
                    target_node_id: b.clone(),
                });
            }
        }
        let graph = ChainGraph::build(raw.chain_id.clone(), vertices, edges)
            .context("Связь замыкает круг между основаниями и выводом")?;
        Ok(Self {
            graph,
            members,
            group,
        })
    }

    /// Keep a conclusion's other prerequisites visible in focus mode.
    /// Rank the induced graph again: two direct successors can also be linked.
    pub fn levels(&self, focus: Option<&str>) -> Vec<Vec<&str>> {
        let visible = focus.and_then(|id| self.group.get(id)).map(|center| {
            let mut ids = HashSet::from([center]);
            ids.extend(self.graph.parents.get(center).into_iter().flatten());
            for child in self.graph.children.get(center).into_iter().flatten() {
                ids.insert(child);
                ids.extend(self.graph.parents.get(child).into_iter().flatten());
            }
            ids
        });
        let mut depth_by_id = HashMap::<&String, usize>::new();
        let mut rows = std::collections::BTreeMap::new();
        for id in &self.graph.topo_order {
            if visible.as_ref().is_some_and(|ids| !ids.contains(id)) {
                continue;
            }
            let depth = self
                .graph
                .parents
                .get(id)
                .into_iter()
                .flatten()
                .filter_map(|p| depth_by_id.get(p))
                .max()
                .map_or(0, |d| d + 1);
            depth_by_id.insert(id, depth);
            rows.entry(depth).or_insert_with(Vec::new).push(id.as_str());
        }
        rows.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn graph(pairs: &[(&str, &str)]) -> ChainGraph {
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
        let edges = pairs
            .iter()
            .map(|&(a, b)| ChainEdge {
                chain_id: "g".into(),
                source_node_id: a.into(),
                target_node_id: b.into(),
            })
            .collect();
        ChainGraph::build("g".into(), nodes, edges).unwrap()
    }
    #[test]
    fn parallel_plus_part_then_conclusion() {
        let raw = graph(&[("a", "d"), ("b", "d"), ("c", "d"), ("d", "e")]);
        let r = Reasoning::build(&raw, HashMap::from([("b".into(), "a".into())])).unwrap();
        assert_eq!(r.members["a"], ["a", "b"]);
        assert_eq!(r.graph.parents["d"].len(), 2);
        assert_eq!(r.levels(None), [vec!["a", "c"], vec!["d"], vec!["e"]]);
        assert_eq!(r.levels(Some("b")), [vec!["a", "c"], vec!["d"]]);
    }
    #[test]
    fn focus_preserves_order_between_direct_successors() {
        let raw = graph(&[("a", "c"), ("a", "d"), ("c", "d")]);
        let r = Reasoning::build(&raw, HashMap::new()).unwrap();
        assert_eq!(r.levels(Some("a")), [vec!["a"], vec!["c"], vec!["d"]]);
    }
    #[test]
    fn parallel_cannot_hide_a_cycle() {
        let raw = graph(&[("a", "c"), ("c", "b")]);
        assert!(Reasoning::build(&raw, HashMap::from([("b".into(), "a".into())])).is_err());
    }
}
