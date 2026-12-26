pub mod identities;
pub mod secrets;
pub use identities::{
    delete_identity, get_auth_recipe, get_identity, list_identities, purge_identities,
    upsert_auth_recipe, upsert_identity,
};
pub use secrets::{
    SecretsStatus, SecretsUpdate, StoredSecrets, get_secrets_status, load_secrets, update_secrets,
};

use anyhow::{Result, ensure};
use redstage_core::WorkspaceProfile;
use rusqlite::{Connection, OptionalExtension};
use std::{collections::BTreeMap, path::PathBuf};

fn migrate(db: &mut Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(version <= 6, "Base SQLite plus récente que RedStage");
    if version == 0 {
        tx.execute_batch(include_str!("../001.sql"))?;
    }
    if version < 2 {
        tx.execute_batch(include_str!("../002.sql"))?;
    }
    if version < 3 {
        tx.execute_batch(include_str!("../003.sql"))?;
    }
    if version < 4 {
        tx.execute_batch(include_str!("../004.sql"))?;
    }
    if version < 5 {
        tx.execute_batch(include_str!("../005.sql"))?;
    }
    if version < 6 {
        tx.execute_batch(include_str!("../006.sql"))?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StoredProjectMap {
    pub workspace_id: String,
    pub content: String,
    pub source: String,
    pub updated_at: i64,
}

pub async fn get_project_map(workspace_id: String) -> Result<Option<StoredProjectMap>> {
    with_runs(move |db| {
        db.query_row(
            "SELECT workspace_id, content, source, updated_at FROM project_maps WHERE workspace_id = ?",
            [workspace_id],
            |row| {
                Ok(StoredProjectMap {
                    workspace_id: row.get(0)?,
                    content: row.get(1)?,
                    source: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    })
    .await
}

pub async fn upsert_project_map(
    workspace_id: String,
    content: String,
    source: String,
) -> Result<StoredProjectMap> {
    ensure!(
        !workspace_id.trim().is_empty(),
        "Identifiant de projet requis"
    );
    ensure!(
        content.len() <= 100_000,
        "Carte .md trop volumineuse (max 100 Ko)"
    );
    let safe_content = redstage_core::redact_inline(&content);
    let safe_source = if source.trim().is_empty() {
        "manual".to_string()
    } else {
        source.trim().chars().take(32).collect()
    };
    with_runs(move |db| {
        db.execute(
            "INSERT INTO project_maps(workspace_id, content, source, updated_at)
             VALUES(?, ?, ?, unixepoch())
             ON CONFLICT(workspace_id) DO UPDATE SET
               content = excluded.content,
               source = excluded.source,
               updated_at = unixepoch()",
            rusqlite::params![workspace_id, safe_content, safe_source],
        )?;
        db.query_row(
            "SELECT workspace_id, content, source, updated_at FROM project_maps WHERE workspace_id = ?",
            [workspace_id],
            |row| {
                Ok(StoredProjectMap {
                    workspace_id: row.get(0)?,
                    content: row.get(1)?,
                    source: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            },
        )
        .map_err(Into::into)
    })
    .await
}

pub async fn delete_project_map(workspace_id: String) -> Result<bool> {
    with_runs(move |db| {
        let count = db.execute(
            "DELETE FROM project_maps WHERE workspace_id = ?",
            [workspace_id],
        )?;
        Ok(count > 0)
    })
    .await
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

pub(crate) async fn with_runs<T: Send + 'static>(
    action: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(".redstage")?;
        let db_path = std::path::Path::new(".redstage/redstage.db");
        let mut db = Connection::open(db_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600));
        }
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
    with_runs(|db| {
        let mut query =
            db.prepare("SELECT id,started,actors,node,state FROM runs ORDER BY id DESC LIMIT 100")?;
        let rows = query.query_map([], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "started": row.get::<_, i64>(1)?,
                "actors": row.get::<_, usize>(2)?,
                "node": row.get::<_, bool>(3)?,
                "state": row.get::<_, String>(4)?
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
}

pub async fn report(id: i64) -> Result<Option<String>> {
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

pub async fn list_workspaces() -> Result<Vec<WorkspaceProfile>> {
    with_runs(|db| {
        let mut stmt = db.prepare(
            "SELECT id, name, root_dir, compose_project, db_container, targets_json, allowlist_json, updated_at
             FROM workspaces ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let targets_raw: String = row.get(5)?;
            let allowlist_raw: String = row.get(6)?;
            Ok(WorkspaceProfile {
                id: row.get(0)?,
                name: row.get(1)?,
                root_dir: row.get(2)?,
                compose_project: row.get(3)?,
                db_container: row.get(4)?,
                targets: serde_json::from_str::<BTreeMap<String, String>>(&targets_raw)
                    .unwrap_or_default(),
                allowlist: serde_json::from_str::<Vec<String>>(&allowlist_raw).unwrap_or_default(),
                updated_at: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
}

pub async fn upsert_workspace(profile: WorkspaceProfile) -> Result<WorkspaceProfile> {
    with_runs(move |db| {
        let targets_json = serde_json::to_string(&profile.targets)?;
        let allowlist_json = serde_json::to_string(&profile.allowlist)?;
        db.execute(
            "INSERT INTO workspaces(id, name, root_dir, compose_project, db_container, targets_json, allowlist_json, updated_at)
             VALUES(?, ?, ?, ?, ?, ?, ?, unixepoch())
             ON CONFLICT(id) DO UPDATE SET
               name=excluded.name,
               root_dir=excluded.root_dir,
               compose_project=excluded.compose_project,
               db_container=excluded.db_container,
               targets_json=excluded.targets_json,
               allowlist_json=excluded.allowlist_json,
               updated_at=unixepoch()",
            rusqlite::params![
                profile.id,
                profile.name,
                profile.root_dir,
                profile.compose_project,
                profile.db_container,
                targets_json,
                allowlist_json
            ],
        )?;
        Ok(profile)
    })
    .await
}

pub async fn get_workspace(id: String) -> Result<Option<WorkspaceProfile>> {
    with_runs(move |db| {
        let mut stmt = db.prepare(
            "SELECT id, name, root_dir, compose_project, db_container, targets_json, allowlist_json, updated_at
             FROM workspaces WHERE id=?",
        )?;
        let item = stmt
            .query_row([id], |row| {
                let targets_raw: String = row.get(5)?;
                let allowlist_raw: String = row.get(6)?;
                Ok(WorkspaceProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    root_dir: row.get(2)?,
                    compose_project: row.get(3)?,
                    db_container: row.get(4)?,
                    targets: serde_json::from_str::<BTreeMap<String, String>>(&targets_raw)
                        .unwrap_or_default(),
                    allowlist: serde_json::from_str::<Vec<String>>(&allowlist_raw)
                        .unwrap_or_default(),
                    updated_at: row.get(7)?,
                })
            })
            .optional()?;
        Ok(item)
    })
    .await
}

pub async fn delete_workspace(id: String) -> Result<()> {
    with_runs(move |db| {
        db.execute("DELETE FROM workspaces WHERE id=?", [id])?;
        Ok(())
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
            ("PRAGMA user_version", "6"),
        ] {
            let value = if sql.contains("user_version") {
                db.query_row(sql, [], |r| r.get::<_, i64>(0))?.to_string()
            } else {
                db.query_row(sql, [], |r| r.get::<_, String>(0))?
            };
            assert_eq!(value, want);
        }
        drop(db);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
