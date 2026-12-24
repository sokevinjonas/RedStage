use anyhow::{Result, ensure};
use rusqlite::Connection;
use std::path::PathBuf;

fn migrate(db: &mut Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(version <= 2, "Base SQLite plus récente que RedStage");
    if version == 0 {
        tx.execute_batch(include_str!("../001.sql"))?;
    }
    if version < 2 {
        tx.execute_batch(include_str!("../002.sql"))?;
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
