//! Local history is deliberately outside the synchronized record set.
use crate::db::StateDb;
use anyhow::Result;
use sqlez::connection::Connection;

pub(crate) fn create_tables(db: &Connection) -> Result<()> {
    db.exec("CREATE TABLE searches(id INTEGER PRIMARY KEY, query TEXT UNIQUE NOT NULL) STRICT")?()?;
    db.exec(
        "CREATE TABLE activity(id INTEGER PRIMARY KEY, stamp INTEGER NOT NULL,
        entity TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL,
        book INTEGER, chapter INTEGER, verse INTEGER) STRICT",
    )?()?;
    Ok(())
}

pub(crate) fn group_activity(db: &Connection) -> Result<()> {
    db.exec("ALTER TABLE activity ADD COLUMN item_key TEXT NOT NULL DEFAULT ''")?()?;
    db.exec("ALTER TABLE activity ADD COLUMN style TEXT")?()?;
    // V8 didn't retain word offsets, modules or persistent object IDs.
    // Keep these snapshots separate from precisely addressed new events.
    db.exec("UPDATE activity SET item_key = CASE
        WHEN entity = 'notes' THEN json_array('notes',detail)
        WHEN entity IN ('annotations','verse_comments') THEN json_array('archive',entity,book,chapter,verse)
        ELSE json_array('archive',entity,book,chapter,verse,detail) END")?()?;
    db.exec("CREATE INDEX activity_by_item ON activity(item_key,id DESC)")?()?;
    // One indexed row per item keeps pagination independent of the number of edits.
    db.exec(
        "CREATE TABLE activity_heads(item_key TEXT PRIMARY KEY, last_id INTEGER UNIQUE NOT NULL,
        total INTEGER NOT NULL) STRICT",
    )?()?;
    db.exec("INSERT INTO activity_heads SELECT item_key,max(id),count(*) FROM activity GROUP BY item_key")?()?;
    db.exec(
        "CREATE TRIGGER activity_insert AFTER INSERT ON activity BEGIN
        INSERT INTO activity_heads VALUES(NEW.item_key,NEW.id,1)
        ON CONFLICT(item_key) DO UPDATE SET last_id=excluded.last_id,total=total+1; END",
    )?()?;
    db.exec("CREATE TABLE activity_notes(path TEXT PRIMARY KEY, item_key TEXT NOT NULL) STRICT")?(
    )?;
    db.exec(
        "INSERT INTO activity_notes SELECT a.detail,a.item_key FROM activity_heads h
        JOIN activity a ON a.id=h.last_id WHERE a.entity='notes' AND a.action!='delete'",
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
            db.exec(&format!("DROP TRIGGER IF EXISTS log_{table}_{action}"))?()?;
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
            let identity = match table {
                // All styles on one word share a key. -1 denotes the whole verse.
                "annotations" => "r.module_id,r.book,r.chapter,r.verse,r.word_index",
                "verse_tags" => "r.tag_id,r.book,r.chapter,r.verse",
                _ => "r.id",
            };
            let style = if table == "annotations" {
                "r.kind"
            } else {
                "NULL"
            };
            let sql = format!("CREATE TRIGGER log_{table}_{action} AFTER {action} ON {table}
                WHEN ({condition}) AND NOT EXISTS (SELECT 1 FROM meta WHERE key='sync_applying')
                BEGIN INSERT INTO activity(stamp,entity,action,detail,book,chapter,verse,item_key,style)
                VALUES(unixepoch(),'{table}','{action}',substr(coalesce({detail},''),1,120),{address},
                    json_array('{table}',{identity}),{style}); END");
            db.exec(&sql.replace("r.", &format!("{row}.")))?()?;
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum ChangeTarget {
    Passage {
        module: Option<String>,
        reference: bible_domain::ids::VerseRef,
        word: Option<u32>,
        comment: Option<String>,
    },
    Note(String),
    Tag(i64),
    Question(String),
    Chain {
        id: String,
        node: Option<String>,
    },
}

pub struct Change {
    pub id: i64,
    pub time: String,
    pub entity: String,
    pub action: String,
    pub detail: String,
    pub address: Option<(i64, i64, i64)>,
    pub key: String,
    pub total: i64,
    pub style: Option<String>,
    pub module: Option<String>,
    pub word_index: Option<u32>,
    pub archived: bool,
}

type ChangeRow = (
    i64,
    String,
    String,
    String,
    String,
    (Option<i64>, Option<i64>, Option<i64>),
    String,
    i64,
    Option<String>,
);

const COLUMNS: &str = "a.id,datetime(a.stamp,'unixepoch','localtime'),a.entity,a.action,a.detail,
    a.book,a.chapter,a.verse,a.item_key,h.total,a.style";

fn change((id, time, entity, action, detail, (b, c, v), key, total, style): ChangeRow) -> Change {
    let identity: serde_json::Value = serde_json::from_str(&key).unwrap_or_default();
    let archived = identity[0] == "archive";
    let annotation = identity[0] == "annotations";
    Change {
        id,
        time,
        entity,
        action,
        detail,
        key,
        total,
        style,
        archived,
        address: b.zip(c).zip(v).map(|((b, c), v)| (b, c, v)),
        module: if annotation {
            identity[1].as_str().map(str::to_owned)
        } else {
            None
        },
        word_index: if annotation {
            identity[5].as_u64().and_then(|i| i.try_into().ok())
        } else {
            None
        },
    }
}

impl Change {
    pub fn has_destination(&self) -> bool {
        if self.archived {
            return self.address.is_some();
        }
        self.action != "delete" || matches!(self.entity.as_str(), "annotations" | "verse_tags")
    }
}

impl StateDb {
    /// Resolve mutable paths and parent IDs at click time, never from display strings.
    pub fn change_target(&self, change: &Change) -> Result<Option<ChangeTarget>> {
        use ChangeTarget::*;
        use bible_domain::ids::{BookNumber, VerseRef};
        if !change.has_destination() {
            return Ok(None);
        }
        let identity: serde_json::Value = serde_json::from_str(&change.key)?;
        let id = identity[1].as_str().unwrap_or_default();
        if let Some((book, chapter, verse)) = change.address {
            let reference =
                VerseRef::single(BookNumber(book), chapter.try_into()?, verse.try_into()?);
            if change.entity == "verse_comments" && !change.archived {
                let current: Option<(String, i64, i64, i64, i64)> = self.with(|db| {
                    db.select_row_bound(
                        "SELECT module_id,book,chapter,verse,word_index FROM verse_comments WHERE id=?",
                    )?(id)
                })?;
                let Some((module, b, c, v, word)) = current else {
                    return Ok(None);
                };
                return Ok(Some(Passage {
                    module: Some(module),
                    reference: VerseRef::single(BookNumber(b), c.try_into()?, v.try_into()?),
                    word: word.try_into().ok(),
                    comment: Some(id.to_owned()),
                }));
            }
            return Ok(Some(Passage {
                module: change.module.clone(),
                reference,
                word: change.word_index,
                comment: None,
            }));
        }
        Ok(match change.entity.as_str() {
            "tags" => identity[1].as_i64().map(Tag),
            "study_questions" => Some(Question(id.to_owned())),
            "chains" => Some(Chain {
                id: id.to_owned(),
                node: None,
            }),
            "chain_nodes" => self
                .with(|db| db.select_row_bound("SELECT chain_id FROM chain_nodes WHERE id=?")?(id))?
                .map(|parent| Chain {
                    id: parent,
                    node: Some(id.to_owned()),
                }),
            "notes" => self
                .with(|db| {
                    db.select_row_bound("SELECT path FROM activity_notes WHERE item_key=?")?(
                        change.key.as_str(),
                    )
                })?
                .map(Note),
            _ => None,
        })
    }

    pub fn record_note(&self, action: &str, path: &str) -> Result<()> {
        self.note_event(action, path, None)
    }

    pub fn record_note_move(&self, path: &str, target: &str) -> Result<()> {
        self.note_event("move", path, Some(target))
    }

    fn note_event(&self, action: &str, path: &str, target: Option<&str>) -> Result<()> {
        self.with(|db| db.with_savepoint("note_activity", || {
            db.exec_bound("INSERT OR IGNORE INTO activity_notes VALUES (?,json_array('notes',hex(randomblob(16))))")?(path)?;
            let detail = target.map(|to|format!("{path} → {to}")).unwrap_or_else(||path.to_owned());
            db.exec_bound("INSERT INTO activity(stamp,entity,action,detail,item_key)
                SELECT unixepoch(),'notes',?,?,item_key FROM activity_notes WHERE path=?")?((action,detail,path))?;
            if let Some(to)=target {
                db.exec_bound("UPDATE OR REPLACE activity_notes SET path=? WHERE path=?")?((to,path))?;
            } else if action=="delete" {
                db.exec_bound("DELETE FROM activity_notes WHERE path=?")?(path)?;
            }
            Ok(())
        }))
    }

    pub fn change_groups_before(&self, before: i64) -> Result<Vec<Change>> {
        self.with(|db| {
            let rows: Vec<ChangeRow> = db.select_bound(&format!(
                "SELECT {COLUMNS}
                FROM activity_heads h JOIN activity a ON a.id=h.last_id
                WHERE h.last_id < ? ORDER BY h.last_id DESC LIMIT 51"
            ))?(before)?;
            Ok(rows.into_iter().map(change).collect())
        })
    }

    pub fn item_changes_before(&self, key: &str, before: i64) -> Result<Vec<Change>> {
        self.with(|db| {
            let rows: Vec<ChangeRow> = db.select_bound(&format!(
                "SELECT {COLUMNS}
                FROM activity a JOIN activity_heads h ON h.item_key=a.item_key
                WHERE a.item_key = ? AND a.id < ? ORDER BY a.id DESC LIMIT 51"
            ))?((key, before))?;
            Ok(rows.into_iter().map(change).collect())
        })
    }

    pub fn changes_before(&self, before: i64) -> Result<Vec<Change>> {
        self.with(|db| {
            let rows: Vec<ChangeRow> = db.select_bound(&format!(
                "SELECT {COLUMNS}
                FROM activity a JOIN activity_heads h ON h.item_key=a.item_key
                WHERE a.id < ? ORDER BY a.id DESC LIMIT 51"
            ))?(before)?;
            Ok(rows.into_iter().map(change).collect())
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
    fn word_history_groups_styles_but_not_adjacent_words_or_translations() -> Result<()> {
        let db = StateDb::in_memory()?;
        db.with(|c|{
            for (module,index) in [("A",0),("A",1),("B",0),("A",-1)] {
                c.exec_bound("INSERT INTO annotations VALUES (?,10,1,1,?,'highlight','green',0)")?((module,index))?;
            }
            c.exec("INSERT INTO annotations VALUES ('A',10,1,1,0,'word_color','pink',0)")?()?;
            for i in 0..60 {
                c.exec_bound("UPDATE annotations SET color=? WHERE module_id='A' AND word_index=0 AND kind='word_color'")?(if i%2==0 {"green"} else {"blue"})?;
            }
            c.exec("DELETE FROM annotations WHERE module_id='A' AND word_index=0 AND kind='word_color'")?()
        })?;
        let groups = db.change_groups_before(i64::MAX)?;
        assert_eq!(groups.len(), 4);
        let word = &groups[0];
        assert_eq!(word.module.as_deref(), Some("A"));
        assert_eq!(word.word_index, Some(0));
        assert_eq!(word.total, 63);
        assert_eq!(
            db.change_target(word)?,
            Some(ChangeTarget::Passage {
                module: Some("A".into()),
                reference: bible_domain::ids::VerseRef::single(
                    bible_domain::ids::BookNumber(10),
                    1,
                    1
                ),
                word: Some(0),
                comment: None,
            })
        );
        assert_eq!(word.action, "delete");
        assert_eq!(word.style.as_deref(), Some("word_color"));
        assert_eq!(db.change_groups_before(word.id)?.len(), 3);
        let first = db.item_changes_before(&word.key, i64::MAX)?;
        assert_eq!(first.len(), 51);
        let rest = db.item_changes_before(&word.key, first[49].id)?;
        assert_eq!(rest.len(), 13);
        assert_eq!(rest.last().unwrap().style.as_deref(), Some("highlight"));
        Ok(())
    }

    #[test]
    fn targets_use_persistent_identity_not_the_title() -> Result<()> {
        let db = StateDb::in_memory()?;
        db.with(|c|{
            c.exec("INSERT INTO annotations VALUES ('RST''47+',70,5,14,19,'word_color','pink',0)")?()?;
            c.exec("INSERT INTO verse_comments(id,module_id,book,chapter,verse,body,created_at,updated_at)
                VALUES ('n1','A',70,5,14,'identical',1,1),('n2','B',70,5,14,'identical',1,1)")?()?;
            c.exec("INSERT INTO chains(id,title,created_at,updated_at) VALUES('parent','title',1,1)")?()?;
            c.exec("INSERT INTO chain_nodes(id,chain_id,created_at,updated_at) VALUES('node','parent',1,1)")?()?;
            c.exec("INSERT INTO study_questions(id,question,answer,created_at) VALUES('question','title','',1)")?()
        })?;
        let rows = db.change_groups_before(i64::MAX)?;
        assert_eq!(
            db.change_target(&rows[0])?,
            Some(ChangeTarget::Question("question".into()))
        );
        assert_eq!(
            db.change_target(&rows[1])?,
            Some(ChangeTarget::Chain {
                id: "parent".into(),
                node: Some("node".into())
            })
        );
        assert_eq!(
            db.change_target(&rows[2])?,
            Some(ChangeTarget::Chain {
                id: "parent".into(),
                node: None
            })
        );
        let reference =
            bible_domain::ids::VerseRef::single(bible_domain::ids::BookNumber(70), 5, 14);
        assert_eq!(
            db.change_target(&rows[3])?,
            Some(ChangeTarget::Passage {
                module: Some("B".into()),
                reference,
                word: None,
                comment: Some("n2".into())
            })
        );
        assert_eq!(
            db.change_target(&rows[5])?,
            Some(ChangeTarget::Passage {
                module: Some("RST'47+".into()),
                reference,
                word: Some(19),
                comment: None
            })
        );
        db.record_note("insert", "a.md")?;
        let original = db.change_groups_before(i64::MAX)?.remove(0);
        db.record_note_move("a.md", "folder/a.md")?;
        assert_eq!(
            db.change_target(&original)?,
            Some(ChangeTarget::Note("folder/a.md".into()))
        );
        db.record_note("delete", "folder/a.md")?;
        db.record_note("insert", "folder/a.md")?;
        assert_eq!(db.change_target(&original)?, None);
        Ok(())
    }

    #[test]
    fn legacy_changes_are_preserved_by_verse() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("old.db");
        {
            let db = StateDb::open_at(&file)?;
            db.with(|c|{
                c.exec("DROP TABLE activity")?()?;
                c.exec("DROP TABLE activity_heads")?()?;
                c.exec("DROP TABLE activity_notes")?()?;
                c.exec("CREATE TABLE activity(id INTEGER PRIMARY KEY,stamp INTEGER NOT NULL,
                    entity TEXT NOT NULL,action TEXT NOT NULL,detail TEXT NOT NULL,
                    book INTEGER,chapter INTEGER,verse INTEGER) STRICT")?()?;
                c.exec("INSERT INTO activity VALUES (1,1,'annotations','insert','pink',70,5,14),
                    (2,2,'annotations','insert','green',70,5,15),(3,3,'annotations','update','yellow',70,5,14)")?()?;
                c.exec("UPDATE meta SET value='8' WHERE key='schema_version'")?()
            })?;
        }
        let db = StateDb::open_at(&file)?;
        let rows = db.change_groups_before(i64::MAX)?;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].archived);
        assert_eq!(rows[0].total, 2);
        assert_eq!(
            db.item_changes_before(&rows[0].key, i64::MAX)?[1].detail,
            "pink"
        );
        db.with(|c| {
            c.exec("INSERT INTO annotations VALUES ('A',70,5,14,0,'word_color','blue',0)")?()
        })?;
        assert_eq!(db.change_groups_before(i64::MAX)?.len(), 3);
        Ok(())
    }

    #[test]
    fn rename_move_and_recreate_preserve_identity() -> Result<()> {
        let db = StateDb::in_memory()?;
        db.record_note("insert", "one.md")?;
        db.record_note_move("one.md", "folder/one.md")?;
        db.record_note("update", "folder/one.md")?;
        db.record_note("delete", "folder/one.md")?;
        db.record_note("insert", "folder/one.md")?;
        db.with(|c| {
            c.exec("INSERT INTO tags(name,color) VALUES ('old','green')")?()?;
            c.exec("UPDATE tags SET name='new'")?()
        })?;
        let groups = db.change_groups_before(i64::MAX)?;
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].detail, "#new");
        assert_eq!(groups[0].total, 2);
        assert_eq!(groups[1].total, 1);
        assert_eq!(groups[2].total, 4);
        Ok(())
    }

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
