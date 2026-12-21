//! Local history is deliberately outside the synchronized record set.
use crate::db::StateDb;
use anyhow::Result;
use sqlez::connection::Connection;

pub(crate) fn migrate(db: &Connection) -> Result<()> {
    db.exec("CREATE TABLE searches(id INTEGER PRIMARY KEY, query TEXT UNIQUE NOT NULL) STRICT")?()?;
    db.exec(
        "CREATE TABLE activity(id INTEGER PRIMARY KEY, stamp INTEGER NOT NULL,
        entity TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL,
        book INTEGER, chapter INTEGER, verse INTEGER) STRICT",
    )?()?;
    // Triggers share the writer's transaction. Store a short snapshot so a deleted
    // item remains recognizable without retaining full documents.
    for (table, detail, changed, anchored) in [
        (
            "tags",
            "'#' || r.name",
            "OLD.name IS NOT NEW.name OR OLD.color IS NOT NEW.color",
            false,
        ),
        (
            "verse_tags",
            "(SELECT '#' || name FROM tags WHERE id=r.tag_id)",
            "",
            true,
        ),
        (
            "verse_comments",
            "r.body",
            "OLD.body IS NOT NEW.body OR OLD.note_relpath IS NOT NEW.note_relpath",
            true,
        ),
        ("annotations", "r.color", "OLD.color IS NOT NEW.color", true),
        (
            "study_questions",
            "r.question",
            "OLD.question IS NOT NEW.question OR OLD.answer IS NOT NEW.answer",
            false,
        ),
        ("chains", "r.title", "OLD.title IS NOT NEW.title", false),
        (
            "chain_nodes",
            "coalesce(nullif(r.assertion,''),r.refs_json)",
            "OLD.assertion IS NOT NEW.assertion OR OLD.refs_json IS NOT NEW.refs_json",
            false,
        ),
    ] {
        for (action, row) in [("insert", "NEW"), ("update", "NEW"), ("delete", "OLD")] {
            if action == "update" && changed.is_empty() {
                continue;
            }
            let condition = if action == "update" {
                changed
            } else if table == "verse_tags" {
                // Cascading tag deletion already records the tag itself.
                "EXISTS (SELECT 1 FROM tags WHERE id=r.tag_id)"
            } else if table == "chain_nodes" {
                "EXISTS (SELECT 1 FROM chains WHERE id=r.chain_id)"
            } else {
                "1"
            };
            let address = if anchored {
                "r.book,r.chapter,r.verse"
            } else {
                "NULL,NULL,NULL"
            };
            let sql = format!("CREATE TRIGGER log_{table}_{action} AFTER {action} ON {table}
                WHEN ({condition}) AND NOT EXISTS (SELECT 1 FROM meta WHERE key='sync_applying')
                BEGIN INSERT INTO activity(stamp,entity,action,detail,book,chapter,verse)
                VALUES(unixepoch(),'{table}','{action}',substr(coalesce({detail},''),1,120),{address}); END");
            db.exec(&sql.replace("r.", &format!("{row}.")))?()?;
        }
    }
    Ok(())
}

pub struct Change {
    pub id: i64,
    pub time: String,
    pub entity: String,
    pub action: String,
    pub detail: String,
    pub address: Option<(i64, i64, i64)>,
}

impl StateDb {
    pub fn record_note(&self, action: &str, path: &str) -> Result<()> {
        self.with(|db| {
            db.exec_bound(
                "INSERT INTO activity(stamp,entity,action,detail) VALUES(unixepoch(),'notes',?,?)",
            )?((action, path))
        })
    }

    pub fn changes_before(&self, before: i64) -> Result<Vec<Change>> {
        self.with(|db| {
            let rows: Vec<(
                i64,
                String,
                String,
                String,
                String,
                Option<i64>,
                Option<i64>,
                Option<i64>,
            )> = db.select_bound(
                "SELECT id,datetime(stamp,'unixepoch','localtime'),entity,action,detail,
                book,chapter,verse FROM activity WHERE id < ? ORDER BY id DESC LIMIT 51",
            )?(before)?;
            Ok(rows
                .into_iter()
                .map(|(id, time, entity, action, detail, b, c, v)| Change {
                    id,
                    time,
                    entity,
                    action,
                    detail,
                    address: b.zip(c).zip(v).map(|((b, c), v)| (b, c, v)),
                })
                .collect())
        })
    }

    pub fn remember_search(&self, query: &str) -> Result<()> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(());
        }
        self.with(|db| {
            db.exec_bound(
                "INSERT OR REPLACE INTO searches(query) SELECT ?1
            WHERE ?1 IS NOT (SELECT query FROM searches ORDER BY id DESC LIMIT 1)",
            )?(query)
        })
    }

    pub fn recent_searches(&self) -> Result<Vec<String>> {
        self.with(|db| db.select("SELECT query FROM searches ORDER BY id DESC LIMIT 50")?())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_tracks_real_changes_and_survives_deletion() -> Result<()> {
        let db = StateDb::in_memory()?;
        db.with(|c| {
            c.exec("INSERT INTO tags(name,color) VALUES ('мир','red')")?()?;
            c.exec("INSERT INTO verse_tags VALUES (10,1,2,1,0)")?()?;
            c.exec("UPDATE tags SET color=color")?()?;
            c.exec("DELETE FROM tags")?()
        })?;
        let rows = db.changes_before(i64::MAX)?;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].address, Some((10, 1, 2)));
        assert_eq!(rows[1].detail, "#мир");
        assert_eq!(db.changes_before(rows[1].id)?.len(), 1);
        Ok(())
    }
    #[test]
    fn pages_and_queries_survive_reopening() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        {
            let db = StateDb::open_at(&path)?;
            for i in 1..=107 {
                db.record_note("insert", &format!("{i}.md"))?;
            }
            db.remember_search("вера")?;
        }
        let db = StateDb::open_at(&path)?;
        assert_eq!(db.recent_searches()?, ["вера"]);
        let first = db.changes_before(i64::MAX)?;
        assert_eq!(first.len(), 51);
        db.record_note("insert", "new.md")?;
        let second = db.changes_before(first[49].id)?;
        assert_eq!(first[50].id, second[0].id);
        let last = db.changes_before(second[49].id)?;
        assert_eq!(last.len(), 7);
        assert_eq!(last.last().unwrap().detail, "1.md");
        Ok(())
    }

    #[test]
    fn comment_edits_and_remote_sync() -> Result<()> {
        let db = StateDb::in_memory()?;
        db.with(|c| {
            c.exec("INSERT INTO verse_comments(id,module_id,book,chapter,verse,body,created_at,updated_at)
                    VALUES('test','RST',500,3,16,'one',0,0)")?()?;
            c.exec("UPDATE verse_comments SET body='two'")?()
        })?;
        let rows = db.changes_before(i64::MAX)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].detail, "two");
        assert_eq!(rows[0].address, Some((500, 3, 16)));
        let remote = StateDb::in_memory()?;
        for (key, value) in db.sync_records()? {
            assert!(remote.sync_replace(&key, None, Some(&value))?);
        }
        assert!(remote.changes_before(i64::MAX)?.is_empty());
        remote.with(|c| c.exec("DELETE FROM verse_comments")?())?;
        assert_eq!(remote.changes_before(i64::MAX)?[0].action, "delete");
        Ok(())
    }

    #[test]
    fn recent_queries_are_unique_and_ordered() -> Result<()> {
        let db = StateDb::in_memory()?;
        for q in ["мир", "свет", " мир ", " "] {
            db.remember_search(q)?;
        }
        assert_eq!(db.recent_searches()?, ["мир", "свет"]);
        Ok(())
    }
}
