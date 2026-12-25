use crate::with_runs;
use anyhow::{Result, ensure};
use redstage_core::{AuthRecipe, IdentityRecord, IdentitySession};
use rusqlite::OptionalExtension;
use std::collections::BTreeMap;

fn parse_identity(row: &rusqlite::Row<'_>) -> rusqlite::Result<IdentityRecord> {
    let creds_raw: String = row.get(5)?;
    let sess_raw: String = row.get(6)?;
    Ok(IdentityRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        role: row.get(2)?,
        label: row.get(3)?,
        identifier: row.get(4)?,
        credentials: serde_json::from_str::<BTreeMap<String, String>>(&creds_raw)
            .unwrap_or_default(),
        session: serde_json::from_str::<IdentitySession>(&sess_raw).unwrap_or_default(),
        expires_at: row.get(7)?,
        status: row.get(8)?,
        last_error: row.get(9)?,
        last_auth_at: row.get(10)?,
        created_at: row.get(11)?,
    })
}

pub async fn list_identities(workspace_id: String) -> Result<Vec<IdentityRecord>> {
    with_runs(move |db| {
        let mut stmt = db.prepare(
            "SELECT id, workspace_id, role, label, identifier, credentials_json, session_json,
                    expires_at, status, last_error, last_auth_at, created_at
             FROM identities
             WHERE workspace_id = ?
             ORDER BY CASE WHEN role = 'admin' THEN 0 ELSE 1 END, label ASC",
        )?;
        let rows = stmt
            .query_map([workspace_id], parse_identity)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    })
    .await
}

pub async fn get_identity(id: String) -> Result<Option<IdentityRecord>> {
    with_runs(move |db| {
        let mut stmt = db.prepare(
            "SELECT id, workspace_id, role, label, identifier, credentials_json, session_json,
                    expires_at, status, last_error, last_auth_at, created_at
             FROM identities WHERE id = ?",
        )?;
        let item = stmt.query_row([id], parse_identity).optional()?;
        Ok(item)
    })
    .await
}

pub async fn upsert_identity(record: IdentityRecord) -> Result<IdentityRecord> {
    ensure!(
        !record.workspace_id.trim().is_empty()
            && !record.identifier.trim().is_empty()
            && !record.role.trim().is_empty(),
        "workspace_id, role et identifier requis"
    );
    with_runs(move |db| {
        let creds_json = serde_json::to_string(&record.credentials)?;
        let sess_json = serde_json::to_string(&record.session)?;
        let safe_err = record
            .last_error
            .as_deref()
            .map(redstage_core::redact_inline);
        db.execute(
            "INSERT INTO identities(
                id, workspace_id, role, label, identifier, credentials_json, session_json,
                expires_at, status, last_error, last_auth_at, created_at
             ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(workspace_id, identifier) DO UPDATE SET
                role = excluded.role,
                label = excluded.label,
                credentials_json = excluded.credentials_json,
                session_json = excluded.session_json,
                expires_at = excluded.expires_at,
                status = excluded.status,
                last_error = excluded.last_error,
                last_auth_at = excluded.last_auth_at",
            rusqlite::params![
                record.id,
                record.workspace_id,
                record.role,
                record.label,
                record.identifier,
                creds_json,
                sess_json,
                record.expires_at,
                record.status,
                safe_err,
                record.last_auth_at,
                record.created_at
            ],
        )?;
        let mut stmt = db.prepare(
            "SELECT id, workspace_id, role, label, identifier, credentials_json, session_json,
                    expires_at, status, last_error, last_auth_at, created_at
             FROM identities WHERE workspace_id = ? AND identifier = ?",
        )?;
        let saved = stmt.query_row(
            rusqlite::params![record.workspace_id, record.identifier],
            parse_identity,
        )?;
        Ok(saved)
    })
    .await
}

pub async fn delete_identity(id: String) -> Result<()> {
    with_runs(move |db| {
        db.execute("DELETE FROM identities WHERE id = ?", [id])?;
        Ok(())
    })
    .await
}

pub async fn purge_identities(workspace_id: String, role: Option<String>) -> Result<usize> {
    with_runs(move |db| {
        let count = if let Some(r) = role.filter(|s| !s.trim().is_empty()) {
            db.execute(
                "DELETE FROM identities WHERE workspace_id = ? AND role = ?",
                rusqlite::params![workspace_id, r],
            )?
        } else {
            db.execute(
                "DELETE FROM identities WHERE workspace_id = ?",
                [workspace_id],
            )?
        };
        Ok(count)
    })
    .await
}

pub async fn get_auth_recipe(workspace_id: String) -> Result<Option<AuthRecipe>> {
    with_runs(move |db| {
        let mut stmt = db.prepare(
            "SELECT workspace_id, name, strategy, recipe_json, source, updated_at
             FROM auth_recipes WHERE workspace_id = ?",
        )?;
        let item = stmt
            .query_row([workspace_id], |row| {
                let raw: String = row.get(3)?;
                let mut recipe = serde_json::from_str::<AuthRecipe>(&raw).unwrap_or_default();
                recipe.workspace_id = row.get(0)?;
                recipe.name = row.get(1)?;
                recipe.strategy = row.get(2)?;
                recipe.source = row.get(4)?;
                recipe.updated_at = row.get(5)?;
                Ok(recipe)
            })
            .optional()?;
        Ok(item)
    })
    .await
}

pub async fn upsert_auth_recipe(mut recipe: AuthRecipe) -> Result<AuthRecipe> {
    ensure!(
        !recipe.workspace_id.trim().is_empty() && !recipe.name.trim().is_empty(),
        "workspace_id et name requis pour la recette Auth"
    );
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    recipe.updated_at = now;
    if recipe.source.trim().is_empty() {
        recipe.source = "manual".into();
    }
    if recipe.strategy.trim().is_empty() {
        recipe.strategy = "custom".into();
    }
    with_runs(move |db| {
        let json = serde_json::to_string(&recipe)?;
        db.execute(
            "INSERT INTO auth_recipes(workspace_id, name, strategy, recipe_json, source, updated_at)
             VALUES(?, ?, ?, ?, ?, ?)
             ON CONFLICT(workspace_id) DO UPDATE SET
               name = excluded.name,
               strategy = excluded.strategy,
               recipe_json = excluded.recipe_json,
               source = excluded.source,
               updated_at = excluded.updated_at",
            rusqlite::params![
                recipe.workspace_id,
                recipe.name,
                recipe.strategy,
                json,
                recipe.source,
                recipe.updated_at
            ],
        )?;
        Ok(recipe)
    })
    .await
}
