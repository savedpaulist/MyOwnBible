//! SQL-хранилище логических цепочек (таблицы миграции v2, §6.8).
//! Весь SQL цепочек живёт только здесь; типы и JSON-форма ссылок —
//! `bible_domain::chains`. Поиск узлов по стиху/главе — LIKE по
//! refs_json, как в форке: refs_json короткий, строк мало, а точную
//! проверку диапазонов делает домен на стороне вызывающего.

use std::sync::Arc;

use anyhow::{Result, ensure};
use bible_domain::chains::{Chain, ChainEdge, ChainNode, ChainNodeRow};

use crate::db::StateDb;

pub struct SqliteChainStore {
    db: Arc<StateDb>,
}

type ChainRow = (String, String, i64, i64);
type NodeRowTuple = (String, String, String, String, i64, i64, i64);
type EdgeRowTuple = (String, String, String);

const NODE_COLUMNS: &str = "id, chain_id, refs_json, assertion, created_at, updated_at, sort_key";

fn chain_from_row(row: ChainRow) -> Chain {
    let (id, title, created_at, updated_at) = row;
    Chain {
        id,
        title,
        created_at,
        updated_at,
    }
}

fn node_row_from_tuple(row: NodeRowTuple) -> ChainNodeRow {
    let (id, chain_id, refs_json, assertion, created_at, updated_at, sort_key) = row;
    ChainNodeRow {
        id,
        chain_id,
        refs_json,
        assertion,
        created_at,
        updated_at,
        sort_key,
    }
}

fn edge_from_row(row: EdgeRowTuple) -> ChainEdge {
    let (chain_id, source_node_id, target_node_id) = row;
    ChainEdge {
        chain_id,
        source_node_id,
        target_node_id,
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn write_positions(
    conn: &sqlez::connection::Connection,
    id: &str,
    positions: &std::collections::HashMap<String, (f32, f32)>,
) -> Result<()> {
    let key = format!("graph-layout:{id}");
    if positions.is_empty() {
        conn.exec_bound("DELETE FROM meta WHERE key = ?")?(key)?;
    } else {
        ensure!(
            positions
                .values()
                .all(|(x, y)| x.is_finite() && y.is_finite()),
            "Некорректные координаты графа"
        );
        let json = serde_json::to_string(positions)?;
        conn.exec_bound("INSERT INTO meta(key,value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value")?((key,json))?;
    }
    Ok(())
}

impl SqliteChainStore {
    pub fn new(db: Arc<StateDb>) -> Self {
        Self { db }
    }

    pub fn bible_modules_for_chain(
        &self,
        id: &str,
    ) -> Result<(Option<String>, std::collections::HashMap<String, String>)> {
        self.db.with(|connection| {
            let module: Option<String> = connection.select_row_bound(
                "SELECT bible_module FROM chains WHERE id = ? AND bible_module IS NOT NULL",
            )?(id)?;
            let overrides: Vec<(String, String)> = connection.select_bound(
                "SELECT id, bible_module FROM chain_nodes WHERE chain_id = ? AND bible_module IS NOT NULL",
            )?(id)?;
            Ok((module, overrides.into_iter().collect()))
        })
    }

    pub fn set_bible_module(
        &self,
        chain: &str,
        node: Option<&str>,
        module: Option<&str>,
    ) -> Result<()> {
        self.db.with(|connection| {
            if let Some(node) = node {
                connection.exec_bound(
                    "UPDATE chain_nodes SET bible_module = ? WHERE chain_id = ? AND id = ?",
                )?((module, chain, node))?;
            } else {
                connection.exec_bound("UPDATE chains SET bible_module = ? WHERE id = ?")?((
                    module, chain,
                ))?;
            }
            Ok(())
        })
    }

    pub fn list_chains(&self) -> Result<Vec<Chain>> {
        self.db.with(|connection| {
            let rows: Vec<ChainRow> = connection.select(
                "SELECT id, title, created_at, updated_at \
                 FROM chains ORDER BY updated_at DESC",
            )?()?;
            Ok(rows.into_iter().map(chain_from_row).collect())
        })
    }

    pub fn chain_get(&self, id: &str) -> Result<Option<Chain>> {
        self.db.with(|connection| {
            let row: Option<ChainRow> = connection.select_row_bound(
                "SELECT id, title, created_at, updated_at FROM chains WHERE id = ?",
            )?(id.to_string())?;
            Ok(row.map(chain_from_row))
        })
    }

    /// Создать или переименовать. created_at не трогаем при обновлении.
    pub fn chain_upsert(&self, id: &str, title: &str) -> Result<()> {
        let now = now_unix();
        self.db.with(|connection| {
            connection.exec_bound(
                "INSERT INTO chains(id, title, created_at, updated_at) \
                 VALUES (?, ?, ?, ?) \
                 ON CONFLICT(id) DO UPDATE SET title = excluded.title, \
                     updated_at = excluded.updated_at",
            )?((id.to_string(), title.to_string(), now, now))?;
            Ok(())
        })
    }

    pub fn graph_positions(
        &self,
        id: &str,
    ) -> Result<std::collections::HashMap<String, (f32, f32)>> {
        self.db.with(|conn| {
            let raw: Option<String> =
                conn.select_row_bound("SELECT value FROM meta WHERE key = ?")?(format!(
                    "graph-layout:{id}"
                ))?;
            Ok(match raw {
                Some(json) => serde_json::from_str(&json)?,
                None => Default::default(),
            })
        })
    }

    pub fn save_graph_positions(
        &self,
        id: &str,
        positions: &std::collections::HashMap<String, (f32, f32)>,
    ) -> Result<()> {
        self.db.with(|conn| write_positions(conn, id, positions))
    }

    pub fn chain_delete(&self, id: &str) -> Result<()> {
        self.db.with(|connection| {
            connection.with_savepoint("delete_chain_layout", || {
                connection.exec_bound("DELETE FROM chains WHERE id = ?")?(id.to_string())?;
                connection.exec_bound("DELETE FROM meta WHERE key = ?")?(format!(
                    "graph-layout:{id}"
                ))?;
                Ok(())
            })
        })
    }

    pub fn nodes_for_chain(&self, chain_id: &str) -> Result<Vec<ChainNode>> {
        self.db.with(|connection| {
            let rows: Vec<NodeRowTuple> = connection.select_bound(&format!(
                "SELECT {NODE_COLUMNS} FROM chain_nodes \
                     WHERE chain_id = ? ORDER BY sort_key, created_at"
            ))?(chain_id.to_string())?;
            rows.into_iter()
                .map(|row| ChainNode::try_from(node_row_from_tuple(row)).map_err(Into::into))
                .collect()
        })
    }

    pub fn node_get(&self, id: &str) -> Result<Option<ChainNode>> {
        self.db.with(|connection| {
            let row: Option<NodeRowTuple> = connection.select_row_bound(&format!(
                "SELECT {NODE_COLUMNS} FROM chain_nodes WHERE id = ?"
            ))?(id.to_string())?;
            match row {
                None => Ok(None),
                Some(row) => Ok(Some(ChainNode::try_from(node_row_from_tuple(row))?)),
            }
        })
    }

    /// Вставить или обновить узел. created_at/sort_key сохраняются при
    /// обновлении, если вызывающий не передал свои (он передаёт — снимок
    /// существующего узла читается в shell).
    pub fn node_upsert(&self, node: &ChainNode) -> Result<()> {
        self.db
            .with(|connection| Self::write_node(connection, node))
    }

    fn write_node(connection: &sqlez::connection::Connection, node: &ChainNode) -> Result<()> {
        let row = ChainNodeRow::from(node);
        connection.exec_bound(
            "INSERT INTO chain_nodes(\
                id, chain_id, refs_json, assertion, created_at, updated_at, sort_key) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
                refs_json = excluded.refs_json, \
                assertion = excluded.assertion, \
                updated_at = excluded.updated_at, \
                sort_key = excluded.sort_key",
        )?((
            row.id,
            row.chain_id,
            row.refs_json,
            row.assertion,
            row.created_at,
            row.updated_at,
            row.sort_key,
        ))?;
        Ok(())
    }

    /// Insert a prerequisite, conclusion, or split one existing edge atomically.
    pub fn insert_node(
        &self,
        node: &ChainNode,
        source: Option<&str>,
        target: Option<&str>,
    ) -> Result<()> {
        self.insert_placed(node, source, target, None, None)
    }

    pub fn insert_placed(
        &self,
        node: &ChainNode,
        source: Option<&str>,
        target: Option<&str>,
        parallel: Option<&str>,
        module: Option<&str>,
    ) -> Result<()> {
        ensure!(
            parallel.is_none() || (source.is_none() && target.is_none()),
            "Параллельное свидетельство не может разрывать связь"
        );
        self.db.with(|conn| conn.with_savepoint("insert_chain_node", || {
            let existing: Option<i64> =
                conn.select_row_bound("SELECT 1 FROM chain_nodes WHERE id = ?")?(node.id.as_str())?;
            ensure!(existing.is_none(), "Узел с таким идентификатором уже существует.");
            for id in source.into_iter().chain(target) {
                let chain_id: Option<String> = conn.select_row_bound(
                    "SELECT chain_id FROM chain_nodes WHERE id = ?",
                )?(id)?;
                ensure!(chain_id.as_deref() == Some(node.chain_id.as_str()), "Узел цепочки не найден.");
            }
            if let (Some(source), Some(target)) = (source, target) {
                let existing: Option<i64> = conn.select_row_bound(
                    "SELECT 1 FROM chain_edges WHERE chain_id = ? AND source_node_id = ? AND target_node_id = ?",
                )?((node.chain_id.as_str(), source, target))?;
                ensure!(existing.is_some(), "Связь между узлами уже изменена.");
                conn.exec_bound("DELETE FROM chain_edges WHERE source_node_id = ? AND target_node_id = ?")?((source, target))?;
            }
            let group=if let Some(anchor)=parallel{
                let key:Option<String>=conn.select_row_bound(
                    "SELECT COALESCE(parallel_group,id) FROM chain_nodes WHERE id=? AND chain_id=?"
                )?((anchor,node.chain_id.as_str()))?;
                Some(key.ok_or_else(||anyhow::anyhow!("Основание не найдено"))?)
            }else{None};
            Self::write_node(conn, node)?;
            conn.exec_bound("UPDATE chain_nodes SET parallel_group=?,bible_module=? WHERE id=?")?((group.as_deref(),module,node.id.as_str()))?;
            let mut insert_edge = conn.exec_bound(
                "INSERT INTO chain_edges (chain_id, source_node_id, target_node_id, created_at)
                 VALUES (?, ?, ?, ?)",
            )?;
            let id = node.id.as_str();
            for (from, to) in source.map(|source| (source, id)).into_iter().chain(target.map(|target| (id, target))) {
                insert_edge((node.chain_id.as_str(), from, to, node.created_at))?;
            }
            Ok(())
        }))
    }

    pub fn snapshot(&self, id: &str) -> Result<crate::sync_data::Record> {
        self.db
            .with(|conn| crate::sync_data::chain_record(conn, id))
    }

    pub fn restore(
        &self,
        before: &crate::sync_data::Record,
        after: &crate::sync_data::Record,
    ) -> Result<()> {
        ensure!(
            before.key == after.key && before.key.kind == crate::sync_data::Kind::Chain,
            "Другая цепочка"
        );
        // Undo is structural. Keep the latest layout, including moves downloaded
        // since this edit. sync_replace still checks the entire current record.
        let [id]: [String; 1] = serde_json::from_str(&before.key.id)?;
        let current = self.snapshot(&id)?;
        let mut expected = after.value.clone();
        let mut target = before.value.clone();
        for record in [&mut expected, &mut target] {
            let object = record
                .as_object_mut()
                .ok_or_else(|| anyhow::anyhow!("Некорректная цепочка"))?;
            object.remove("graph_layout");
            if let Some(layout) = current.value.get("graph_layout") {
                object.insert("graph_layout".into(), layout.clone());
            }
        }
        ensure!(
            self.db
                .sync_replace(&before.key, Some(&expected), Some(&target))?,
            "Цепочка изменилась. Отмена недоступна."
        );
        Ok(())
    }

    pub fn parallel_groups(
        &self,
        chain: &str,
    ) -> Result<std::collections::HashMap<String, String>> {
        self.db.with(|conn|{
            let rows: Vec<(String,String)>=conn.select_bound(
                "SELECT id,parallel_group FROM chain_nodes WHERE chain_id=? AND parallel_group IS NOT NULL"
            )?(chain)?;
            Ok(rows.into_iter().collect())
        })
    }

    pub fn insert_parallel(&self, node: &ChainNode, anchor: &str) -> Result<()> {
        self.insert_placed(node, None, None, Some(anchor), None)
    }

    /// Check reachability on logical groups inside the same write transaction.
    pub fn connect(&self, chain: &str, source: &str, target: &str) -> Result<()> {
        self.db.with(|conn|conn.with_savepoint("chain_connect",||{
            let allowed:Option<i64>=conn.select_row_bound(
                "WITH RECURSIVE nodes AS (
                    SELECT id,COALESCE(parallel_group,id) AS g FROM chain_nodes WHERE chain_id=?1
                 ), links(a,b) AS (
                    SELECT s.g,t.g FROM chain_edges e
                    JOIN nodes s ON s.id=e.source_node_id JOIN nodes t ON t.id=e.target_node_id
                 ), reachable(g) AS (
                    SELECT g FROM nodes WHERE id=?3 UNION
                    SELECT b FROM links JOIN reachable ON a=reachable.g
                 )
                 SELECT 1 FROM nodes s,nodes t WHERE s.id=?2 AND t.id=?3
                 AND NOT EXISTS(SELECT 1 FROM reachable WHERE g=s.g)
                 AND NOT EXISTS(SELECT 1 FROM links WHERE a=s.g AND b=t.g)"
            )?((chain,source,target))?;
            ensure!(allowed.is_some(),"Связь уже существует, образует цикл или узел недоступен.");
            conn.exec_bound("INSERT INTO chain_edges(chain_id,source_node_id,target_node_id,created_at) VALUES(?,?,?,?)")?((chain,source,target,now_unix()))?;
            Ok(())
        }))
    }

    pub fn node_delete(&self, id: &str) -> Result<()> {
        self.db.with(|connection| {
            connection.exec_bound("DELETE FROM chain_nodes WHERE id = ?")?(id.to_string())?;
            Ok(())
        })
    }

    pub fn edges_for_chain(&self, chain_id: &str) -> Result<Vec<ChainEdge>> {
        self.db.with(|connection| {
            let rows: Vec<EdgeRowTuple> = connection.select_bound(
                "SELECT chain_id, source_node_id, target_node_id \
                 FROM chain_edges WHERE chain_id = ?",
            )?(chain_id.to_string())?;
            Ok(rows.into_iter().map(edge_from_row).collect())
        })
    }

    pub fn edge_insert(&self, edge: &ChainEdge) -> Result<()> {
        self.db.with(|connection| {
            connection.exec_bound(
                "INSERT OR IGNORE INTO chain_edges(\
                    chain_id, source_node_id, target_node_id, created_at) \
                 VALUES (?, ?, ?, ?)",
            )?((
                edge.chain_id.clone(),
                edge.source_node_id.clone(),
                edge.target_node_id.clone(),
                now_unix(),
            ))?;
            Ok(())
        })
    }

    pub fn edge_delete(&self, source_node_id: &str, target_node_id: &str) -> Result<()> {
        self.db.with(|connection| {
            connection.exec_bound(
                "DELETE FROM chain_edges \
                 WHERE source_node_id = ? AND target_node_id = ?",
            )?((source_node_id.to_string(), target_node_id.to_string()))?;
            Ok(())
        })
    }

    /// Узлы, чей refs_json упоминает стих (LIKE по компактной форме).
    /// Диапазоны (`500/3:14-18`) ловит только точная строка — точную
    /// проверку покрытия делает домен в shell; здесь отдаём кандидатов
    /// по книге/главе, чтобы не читать всю таблицу.
    pub fn nodes_referencing_chapter(
        &self,
        book_number: i64,
        chapter: u16,
    ) -> Result<Vec<ChainNode>> {
        let pattern = format!("%\"{book_number}/{chapter}%");
        self.db.with(|connection| {
            let rows: Vec<NodeRowTuple> = connection.select_bound(&format!(
                "SELECT {NODE_COLUMNS} FROM chain_nodes \
                     WHERE refs_json LIKE ? ORDER BY updated_at DESC"
            ))?(pattern)?;
            rows.into_iter()
                .map(|row| ChainNode::try_from(node_row_from_tuple(row)).map_err(Into::into))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bible_domain::reference::Reference;

    fn store() -> SqliteChainStore {
        SqliteChainStore::new(StateDb::in_memory().unwrap())
    }

    #[test]
    fn graph_positions_survive_reopening_and_reset_per_chain() {
        let db = StateDb::in_memory().unwrap();
        let store = SqliteChainStore::new(db.clone());
        store.chain_upsert("a", "A").unwrap();
        let positions = std::collections::HashMap::from([("v".to_string(), (-34.5, 120.25))]);
        store.save_graph_positions("a", &positions).unwrap();
        let reopened = SqliteChainStore::new(db);
        assert_eq!(reopened.graph_positions("a").unwrap(), positions);
        assert!(reopened.graph_positions("b").unwrap().is_empty());
        reopened
            .save_graph_positions("a", &Default::default())
            .unwrap();
        assert!(store.graph_positions("a").unwrap().is_empty());
        store.save_graph_positions("a", &positions).unwrap();
        store.chain_delete("a").unwrap();
        assert!(store.graph_positions("a").unwrap().is_empty());
    }

    #[test]
    fn layout_syncs_both_ways_and_reset_and_deletion_clear_it() {
        let desktop = store();
        let phone = store();
        desktop.chain_upsert("g", "graph").unwrap();
        desktop.node_upsert(&sample_node("a", "g", vec![])).unwrap();
        let initial = desktop.snapshot("g").unwrap();
        assert!(initial.value.get("graph_layout").is_none());
        let key = &initial.key;
        assert!(
            phone
                .db
                .sync_replace(key, None, Some(&initial.value))
                .unwrap()
        );
        let mut positions = std::collections::HashMap::from([("a".to_string(), (-20.25, 587.125))]);
        desktop.save_graph_positions("g", &positions).unwrap();
        let first = desktop.db.sync_records().unwrap().remove(key).unwrap();
        assert!(
            phone
                .db
                .sync_replace(key, Some(&initial.value), Some(&first))
                .unwrap()
        );
        assert_eq!(phone.graph_positions("g").unwrap(), positions);
        positions.insert("a".into(), (48.5, 160.));
        phone.save_graph_positions("g", &positions).unwrap();
        let second = phone.snapshot("g").unwrap().value;
        assert!(
            desktop
                .db
                .sync_replace(key, Some(&first), Some(&second))
                .unwrap()
        );
        assert_eq!(desktop.graph_positions("g").unwrap(), positions);
        assert!(
            !desktop
                .db
                .sync_replace(key, Some(&first), Some(&initial.value))
                .unwrap()
        );
        let mut bad = second.clone();
        bad["graph_layout"]["a"] = serde_json::json!([1, "bad"]);
        assert!(
            desktop
                .db
                .sync_replace(key, Some(&second), Some(&bad))
                .is_err()
        );
        assert_eq!(desktop.snapshot("g").unwrap().value, second);
        desktop
            .save_graph_positions("g", &Default::default())
            .unwrap();
        let reset = desktop.snapshot("g").unwrap();
        assert_eq!(reset, initial);
        assert!(
            phone
                .db
                .sync_replace(key, Some(&second), Some(&reset.value))
                .unwrap()
        );
        assert!(phone.graph_positions("g").unwrap().is_empty());
        assert!(
            phone
                .db
                .sync_replace(key, Some(&reset.value), Some(&second))
                .unwrap()
        );
        assert!(phone.db.sync_replace(key, Some(&second), None).unwrap());
        assert!(phone.graph_positions("g").unwrap().is_empty());
    }

    fn sample_node(id: &str, chain: &str, refs: Vec<Reference>) -> ChainNode {
        ChainNode {
            id: id.to_string(),
            chain_id: chain.to_string(),
            refs,
            assertion: format!("assertion {id}"),
            created_at: 100,
            updated_at: 200,
            sort_key: 100,
        }
    }

    #[test]
    fn group_survives_sync_and_undo_rejects_stale_snapshot() {
        let db = store();
        db.chain_upsert("g", "test").unwrap();
        db.node_upsert(&sample_node("a", "g", vec![])).unwrap();
        let before = db.snapshot("g").unwrap();
        db.insert_parallel(&sample_node("b", "g", vec![]), "a")
            .unwrap();
        db.insert_node(&sample_node("c", "g", vec![]), Some("a"), None)
            .unwrap();
        let after = db.snapshot("g").unwrap();
        let copy = store();
        assert!(
            copy.db
                .sync_replace(&after.key, None, Some(&after.value))
                .unwrap()
        );
        assert_eq!(copy.parallel_groups("g").unwrap()["b"], "a");
        assert_eq!(copy.edges_for_chain("g").unwrap().len(), 1);
        copy.restore(&before, &after).unwrap();
        assert_eq!(copy.snapshot("g").unwrap(), before);
        let positions = std::collections::HashMap::from([("a".to_string(), (10., 20.))]);
        db.save_graph_positions("g", &positions).unwrap();
        db.restore(&before, &after).unwrap();
        assert_eq!(db.graph_positions("g").unwrap(), positions);
        db.chain_upsert("g", "new title").unwrap();
        assert!(db.restore(&before, &after).is_err());
    }

    #[test]
    fn parallel_links_are_checked_as_a_group() {
        let db = store();
        db.chain_upsert("g", "test").unwrap();
        for id in ["a", "c", "d"] {
            db.node_upsert(&sample_node(id, "g", vec![])).unwrap();
        }
        db.insert_parallel(&sample_node("b", "g", vec![]), "a")
            .unwrap();
        assert_eq!(db.parallel_groups("g").unwrap()["b"], "a");
        db.connect("g", "a", "c").unwrap();
        db.connect("g", "c", "d").unwrap();
        for (x, y) in [("b", "c"), ("a", "b"), ("d", "b"), ("c", "c")] {
            assert!(db.connect("g", x, y).is_err());
        }
        assert!(
            db.insert_parallel(&sample_node("z", "g", vec![]), "unknown")
                .is_err()
        );
        assert!(db.node_get("z").unwrap().is_none());
        db.edge_delete("a", "c").unwrap();
        db.connect("g", "d", "b").unwrap();
    }

    #[test]
    fn chain_crud() {
        let store = store();
        store.chain_upsert("c1", "Первая").unwrap();
        store.chain_upsert("c2", "Вторая").unwrap();
        let chains = store.list_chains().unwrap();
        assert_eq!(chains.len(), 2);

        store.chain_upsert("c1", "Переименованная").unwrap();
        let chain = store.chain_get("c1").unwrap().unwrap();
        assert_eq!(chain.title, "Переименованная");

        store.chain_delete("c2").unwrap();
        assert!(store.chain_get("c2").unwrap().is_none());
        assert_eq!(store.list_chains().unwrap().len(), 1);
    }

    #[test]
    fn inserting_before_or_after_splits_one_edge_and_preserves_others() {
        let store = store();
        store.chain_upsert("c", "Chain").unwrap();
        for id in ["a", "b", "branch"] {
            store.node_upsert(&sample_node(id, "c", vec![])).unwrap();
        }
        for target in ["b", "branch"] {
            store
                .edge_insert(&ChainEdge {
                    chain_id: "c".into(),
                    source_node_id: "a".into(),
                    target_node_id: target.into(),
                })
                .unwrap();
        }
        store
            .insert_node(&sample_node("new", "c", vec![]), Some("a"), Some("b"))
            .unwrap();
        let edges = store.edges_for_chain("c").unwrap();
        let pairs = edges
            .iter()
            .map(|edge| (edge.source_node_id.as_str(), edge.target_node_id.as_str()))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            pairs,
            std::collections::BTreeSet::from([("a", "new"), ("new", "b"), ("a", "branch")])
        );
        assert!(
            store
                .insert_node(&sample_node("bad", "c", vec![]), Some("a"), Some("b"))
                .is_err()
        );
        assert!(store.node_get("bad").unwrap().is_none());
    }

    #[test]
    fn node_and_edge_crud_with_cascade() {
        let store = store();
        store.chain_upsert("c1", "Цепочка").unwrap();
        store
            .node_upsert(&sample_node(
                "n1",
                "c1",
                vec![Reference {
                    book_number: 500,
                    chapter: 3,
                    verse: Some(16),
                    end_verse: None,
                }],
            ))
            .unwrap();
        store
            .node_upsert(&sample_node(
                "n2",
                "c1",
                vec![Reference {
                    book_number: 500,
                    chapter: 3,
                    verse: Some(14),
                    end_verse: Some(18),
                }],
            ))
            .unwrap();
        store
            .edge_insert(&ChainEdge {
                chain_id: "c1".into(),
                source_node_id: "n1".into(),
                target_node_id: "n2".into(),
            })
            .unwrap();

        let nodes = store.nodes_for_chain("c1").unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].refs[0].verse, Some(16));
        let edges = store.edges_for_chain("c1").unwrap();
        assert_eq!(edges.len(), 1);

        // Обновление узла сохраняет created_at/sort_key из снимка.
        let mut edited = store.node_get("n1").unwrap().unwrap();
        edited.assertion = "новое утверждение".into();
        store.node_upsert(&edited).unwrap();
        let reread = store.node_get("n1").unwrap().unwrap();
        assert_eq!(reread.assertion, "новое утверждение");
        assert_eq!(reread.created_at, 100);

        // Каскад: удаление узла сносит его рёбра, удаление цепочки — узлы.
        store.node_delete("n2").unwrap();
        assert!(store.edges_for_chain("c1").unwrap().is_empty());
        store.node_upsert(&sample_node("n3", "c1", vec![])).unwrap();
        store.chain_delete("c1").unwrap();
        assert!(store.nodes_for_chain("c1").unwrap().is_empty());
    }

    #[test]
    fn referencing_chapter_finds_exact_and_range() {
        let store = store();
        store.chain_upsert("c1", "Цепочка").unwrap();
        store
            .node_upsert(&sample_node(
                "n1",
                "c1",
                vec![Reference {
                    book_number: 500,
                    chapter: 3,
                    verse: Some(16),
                    end_verse: None,
                }],
            ))
            .unwrap();
        store
            .node_upsert(&sample_node(
                "n2",
                "c1",
                vec![Reference {
                    book_number: 500,
                    chapter: 3,
                    verse: Some(1),
                    end_verse: Some(5),
                }],
            ))
            .unwrap();
        store
            .node_upsert(&sample_node(
                "n3",
                "c1",
                vec![Reference {
                    book_number: 510,
                    chapter: 3,
                    verse: Some(16),
                    end_verse: None,
                }],
            ))
            .unwrap();

        let hits = store.nodes_referencing_chapter(500, 3).unwrap();
        let mut ids: Vec<&str> = hits.iter().map(|node| node.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, vec!["n1", "n2"]);
        assert!(store.nodes_referencing_chapter(500, 4).unwrap().is_empty());
    }
}
