use anyhow::{Result, ensure};
use rusqlite::Connection;
use std::path::PathBuf;

fn migrate(db: &mut Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(version <= 3, "Base SQLite plus récente que RedStage");
    if version == 0 {
        tx.execute_batch(include_str!("../001.sql"))?;
    }
    if version < 2 {
        tx.execute_batch(include_str!("../002.sql"))?;
    }
    if version < 3 {
        tx.execute_batch(include_str!("../003.sql"))?;
    }
    tx.commit()?;
    Ok(())
}

pub async fn save_brain(directory: PathBuf, root: PathBuf, summary: String) -> Result<()> {
    tokio::task::spawn_blocking(move || -> Result<()> {
        std::fs::create_dir_all(&directory)?;
        let mut db = Connection::open(directory.join("redstage.db"))?;
        migrate(&mut db)?;
        db.execute(
            "INSERT OR REPLACE INTO brain(id, summary) VALUES(?, ?)",
            rusqlite::params![
                root.canonicalize()?.as_os_str().as_encoded_bytes(),
                redstage_core::redact(&summary)
            ],
        )?;
        Ok(())
    })
    .await?
}
async fn with_runs<T: Send + 'static>(
    action: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(".redstage")?;
        let mut db = Connection::open(".redstage/redstage.db")?;
        migrate(&mut db)?;
        action(&db)
    })
    .await?
}

// The Studio holds the exclusive listening socket before recovery.
pub async fn recover_runs() -> Result<()> {
    with_runs(|db| {
        db.execute(
            "UPDATE runs SET state='interrupted' WHERE state='running'",
            [],
        )?;
        Ok(())
    })
    .await
}
pub async fn start_run(actors: usize, node: bool) -> Result<i64> {
    with_runs(move |db| {
        db.execute(
            "INSERT INTO runs(started, actors,node) VALUES(unixepoch(),?,?)",
            (actors, node),
        )?;
        Ok(db.last_insert_rowid())
    })
    .await
}
pub async fn finish_run(id: i64, state: &'static str, report: String) -> Result<()> {
    with_runs(move |db| {
        ensure!(
            db.execute(
                "UPDATE runs SET state=?, report=? WHERE id=? AND state='running'",
                (state, report, id)
            )? == 1,
            "Exécution absente"
        );
        Ok(())
    })
    .await
}
pub async fn history() -> Result<Vec<serde_json::Value>> {
    with_runs(|db|{
 let mut query=db.prepare("SELECT id,started,actors,node,state FROM runs ORDER BY id DESC LIMIT 100")?;
 let rows=query.query_map([],|row|Ok(serde_json::json!({
 "id":row.get::<_,i64>(0)?,"started":row.get::<_,i64>(1)?,"actors":row.get::<_,usize>(2)?,"node":row.get::<_,bool>(3)?,"state":row.get::<_,String>(4)?
 })))?;
 Ok(rows.collect::<rusqlite::Result<_>>()?)
 }).await
}
pub async fn report(id: i64) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    with_runs(move |db| {
        Ok(db
            .query_row("SELECT report FROM runs WHERE id=?", [id], |row| {
                row.get::<_, Option<String>>(0)
            })
            .optional()?
            .flatten())
    })
    .await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn persistent() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("redstage-test-{}", std::process::id()));
        save_brain(dir.clone(), dir.clone(), "{}".into()).await?;
        save_brain(dir.clone(), dir.clone(), "Bearer fake".into()).await?;
        let db = Connection::open(dir.join("redstage.db"))?;
        for (sql, want) in [
            ("PRAGMA journal_mode", "wal"),
            ("SELECT summary FROM brain", "***REDACTED***"),
        ] {
            assert_eq!(db.query_row(sql, [], |r| r.get::<_, String>(0))?, want);
        }
        drop(db);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
