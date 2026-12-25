use super::*;
use redstage_core::{AuthRecipe, IdentityRecord, IdentitySession};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Deserialize)]
pub struct WorkspaceQuery {
    #[serde(default)]
    pub stack: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdentityUpsertRequest {
    pub workspace_id: String,
    pub role: String,
    #[serde(default)]
    pub label: Option<String>,
    pub identifier: String,
    #[serde(default)]
    pub credentials: BTreeMap<String, String>,
    /// Optional fallback manual token ONLY for external apps without a local auth flow.
    #[serde(default)]
    pub manual_token: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdentityProvisionRequest {
    pub workspace_id: String,
    #[serde(default = "default_user_role")]
    pub role: String,
    #[serde(default = "default_count")]
    pub count: usize,
    #[serde(default = "default_prefix")]
    pub prefix: String,
    #[serde(default = "default_true")]
    pub authenticate: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdentityAuthRequest {
    pub workspace_id: String,
    #[serde(default)]
    pub identity_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdentityPurgeRequest {
    pub workspace_id: String,
    #[serde(default)]
    pub identity_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DetectAuthRecipeRequest {
    pub workspace_id: String,
}

fn default_user_role() -> String {
    "user".into()
}
fn default_count() -> usize {
    2
}
fn default_prefix() -> String {
    "bot".into()
}
fn default_true() -> bool {
    true
}

fn is_privileged_role(role: &str) -> bool {
    matches!(
        role.to_lowercase().as_str(),
        "admin" | "superadmin" | "privileged" | "staff"
    )
}

#[utoipa::path(
    get,
    path = "/api/identities",
    params(("stack" = Option<String>, Query)),
    responses((status = 200, body = Object), (status = 500))
)]
pub async fn list(
    State(app): State<App>,
    Query(q): Query<WorkspaceQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = q
        .stack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app.project.project.clone());
    let now = now_unix();
    let records = redstage_store::list_identities(ws.clone())
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec lecture table identities" })),
            )
        })?;
    let recipe = redstage_store::get_auth_recipe(ws.clone())
        .await
        .unwrap_or(None);
    let public_list: Vec<_> = records.iter().map(|r| r.to_public(now)).collect();
    Ok(Json(json!({
        "workspaceId": ws,
        "recipe": recipe,
        "identities": public_list
    })))
}

#[utoipa::path(
    post,
    path = "/api/identities/upsert",
    request_body = IdentityUpsertRequest,
    responses((status = 200, body = Object), (status = 400), (status = 500))
)]
pub async fn upsert(
    State(app): State<App>,
    Json(req): Json<IdentityUpsertRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = req.workspace_id.trim().to_string();
    let role = req.role.trim().to_lowercase();
    let identifier = req.identifier.trim().to_string();
    if ws.is_empty() || role.is_empty() || identifier.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "workspaceId, role et identifier sont requis." })),
        ));
    }

    let existing = redstage_store::list_identities(ws.clone())
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|r| r.identifier.eq_ignore_ascii_case(&identifier));

    let now = now_unix();
    let mut credentials = existing
        .as_ref()
        .map(|r| r.credentials.clone())
        .unwrap_or_default();
    for (k, v) in req.credentials {
        let key = k.trim().to_string();
        if key.is_empty() {
            continue;
        }
        let val = v.trim();
        if val.is_empty() {
            // Preserve existing secret unless explicitly sent as "__CLEAR__"
            continue;
        } else if val == "__CLEAR__" {
            credentials.remove(&key);
        } else {
            credentials.insert(key, val.to_string());
        }
    }

    let mut session = existing
        .as_ref()
        .map(|r| r.session.clone())
        .unwrap_or_default();
    let mut expires_at = existing.as_ref().and_then(|r| r.expires_at);
    let mut status = existing
        .as_ref()
        .map(|r| r.status.clone())
        .unwrap_or_else(|| "pending".into());
    let mut last_auth_at = existing.as_ref().and_then(|r| r.last_auth_at);

    if let Some(tok) = req.manual_token {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            let clean = trimmed
                .strip_prefix("Bearer ")
                .or_else(|| trimmed.strip_prefix("bearer "))
                .unwrap_or(trimmed)
                .trim()
                .to_string();
            expires_at = redstage_swarm::decode_jwt_exp(&clean);
            session.access_token = Some(clean);
            status = "active".into();
            last_auth_at = Some(now);
        }
    }

    let label = req
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| existing.as_ref().map(|r| r.label.clone()))
        .unwrap_or_else(|| identifier.split('@').next().unwrap_or(&role).to_string());
    let id = existing.map(|r| r.id).unwrap_or_else(|| {
        format!(
            "id-{}-{}-{}",
            role,
            now,
            identifier.bytes().fold(0u64, |acc, b| acc
                .wrapping_mul(31)
                .wrapping_add(u64::from(b)))
                % 100_000
        )
    });

    let record = IdentityRecord {
        id,
        workspace_id: ws.clone(),
        role: role.clone(),
        label,
        identifier,
        credentials,
        session,
        expires_at,
        status,
        last_error: None,
        last_auth_at,
        created_at: now,
    };

    let saved = redstage_store::upsert_identity(record).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": redstage_core::redact_inline(&e.to_string()) })),
        )
    })?;
    let _ = app.events.send(format!(
        "[IDENTITIES] Profil `{}` ({}) enregistré pour {ws}",
        saved.label, saved.role
    ));
    Ok(Json(json!(saved.to_public(now))))
}

#[utoipa::path(
    post,
    path = "/api/identities/provision",
    request_body = IdentityProvisionRequest,
    responses((status = 200, body = Object), (status = 400), (status = 500))
)]
pub async fn provision(
    State(app): State<App>,
    Json(req): Json<IdentityProvisionRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = req.workspace_id.trim().to_string();
    let count = req.count.clamp(1, 50);
    let role = if req.role.trim().is_empty() {
        "user".to_string()
    } else {
        req.role.trim().to_lowercase()
    };
    let prefix = if req.prefix.trim().is_empty() {
        "bot".to_string()
    } else {
        req.prefix
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect()
    };
    if ws.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "workspaceId requis." })),
        ));
    }

    let recipe = redstage_store::get_auth_recipe(ws.clone())
        .await
        .unwrap_or(None);
    let existing = redstage_store::list_identities(ws.clone())
        .await
        .unwrap_or_default();
    let max_num = existing
        .iter()
        .filter_map(|i| {
            i.label
                .rsplit('_')
                .next()
                .and_then(|s| s.parse::<usize>().ok())
        })
        .max()
        .unwrap_or(0);
    let existing_count = max_num.max(existing.len());
    let now = now_unix();
    let scope = Scope::local_only(60);

    let mut created = Vec::new();
    let mut authed = 0usize;
    let mut errors = Vec::new();

    for offset in 1..=count {
        let num = existing_count + offset;
        let label = format!("{prefix}_{num:03}");
        let identifier = recipe
            .as_ref()
            .map(|r| {
                r.identifier_template
                    .replace("{{n}}", &format!("{num:03}"))
                    .replace("{{label}}", &label)
            })
            .unwrap_or_else(|| format!("{prefix}-{num:03}@redstage.local"));
        let mut credentials = recipe
            .as_ref()
            .map(|r| r.default_credentials.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| {
                BTreeMap::from([
                    ("password".into(), "RedStageDev123!".into()),
                    ("pin".into(), "2468".into()),
                ])
            });
        credentials
            .entry("clientIp".into())
            .or_insert_with(|| redstage_swarm::virtual_ip_for_identifier(&identifier));

        let mut record = IdentityRecord {
            id: format!("id-{role}-{now}-{num}"),
            workspace_id: ws.clone(),
            role: role.clone(),
            label,
            identifier,
            credentials,
            session: IdentitySession::default(),
            expires_at: None,
            status: "pending".into(),
            last_error: None,
            last_auth_at: None,
            created_at: now,
        };
        record = redstage_store::upsert_identity(record).await.map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": redstage_core::redact_inline(&e.to_string()) })),
            )
        })?;

        if req.authenticate
            && let Some(ref rec) = recipe
        {
            match redstage_swarm::ensure_fresh_identity(
                rec,
                &record,
                &scope,
                Some(&app.events),
                true,
            )
            .await
            {
                Ok((fresh, _)) => {
                    record = redstage_store::upsert_identity(fresh)
                        .await
                        .unwrap_or(record);
                    authed += 1;
                }
                Err(err) => {
                    let msg = redstage_core::redact_inline(&err.to_string());
                    record.status = "error".into();
                    record.last_error = Some(msg.clone());
                    let _ = redstage_store::upsert_identity(record.clone()).await;
                    errors.push(format!("{}: {msg}", record.label));
                }
            }
        }
        created.push(record.to_public(now_unix()));
    }

    let _ = app.events.send(format!(
        "[IDENTITIES] {} identité(s) `{role}` créées pour {ws} ({authed} authentifiée(s))",
        created.len()
    ));

    Ok(Json(json!({
        "workspaceId": ws,
        "created": created,
        "authenticated": authed,
        "hasRecipe": recipe.is_some(),
        "errors": errors
    })))
}

#[utoipa::path(
    post,
    path = "/api/identities/auth",
    request_body = IdentityAuthRequest,
    responses((status = 200, body = Object), (status = 400), (status = 422))
)]
pub async fn authenticate(
    State(app): State<App>,
    Json(req): Json<IdentityAuthRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = req.workspace_id.trim().to_string();
    let Some(recipe) = redstage_store::get_auth_recipe(ws.clone())
        .await
        .unwrap_or(None)
    else {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "Aucune recette Auth enregistrée pour cette stack. Clique d'abord sur « Détecter recette Auth (IA) »."
            })),
        ));
    };

    let mut targets = if let Some(id) = req.identity_id.filter(|s| !s.trim().is_empty()) {
        redstage_store::get_identity(id)
            .await
            .unwrap_or(None)
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        redstage_store::list_identities(ws.clone())
            .await
            .unwrap_or_default()
    };

    if let Some(role) = req.role.filter(|s| !s.trim().is_empty()) {
        let want = role.to_lowercase();
        targets.retain(|r| r.role.to_lowercase() == want);
    }

    if targets.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Aucune identité trouvée à authentifier." })),
        ));
    }

    let scope = Scope::local_only(60);
    let mut refreshed = 0usize;
    let mut already_fresh = 0usize;
    let mut failed = 0usize;
    let mut results = Vec::new();
    let mut errors = Vec::new();

    for mut rec in targets {
        match redstage_swarm::ensure_fresh_identity(
            &recipe,
            &rec,
            &scope,
            Some(&app.events),
            req.force,
        )
        .await
        {
            Ok((fresh, did_refresh)) => {
                if did_refresh {
                    refreshed += 1;
                    rec = redstage_store::upsert_identity(fresh).await.unwrap_or(rec);
                } else {
                    already_fresh += 1;
                }
                results.push(rec.to_public(now_unix()));
            }
            Err(err) => {
                failed += 1;
                let msg = redstage_core::redact_inline(&err.to_string());
                rec.status = "error".into();
                rec.last_error = Some(msg.clone());
                let _ = redstage_store::upsert_identity(rec.clone()).await;
                errors.push(format!("{}: {msg}", rec.label));
                results.push(rec.to_public(now_unix()));
            }
        }
    }

    let _ = app.events.send(format!(
        "[AUTH] Vérification {ws} : {already_fresh} déjà valide(s), {refreshed} ré-authentifiée(s), {failed} erreur(s)"
    ));

    Ok(Json(json!({
        "workspaceId": ws,
        "alreadyFresh": already_fresh,
        "refreshed": refreshed,
        "failed": failed,
        "errors": errors,
        "identities": results
    })))
}

#[utoipa::path(
    post,
    path = "/api/identities/purge",
    request_body = IdentityPurgeRequest,
    responses((status = 200, body = Object), (status = 500))
)]
pub async fn purge(
    State(app): State<App>,
    Json(req): Json<IdentityPurgeRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let removed = if let Some(id) = req.identity_id.filter(|s| !s.trim().is_empty()) {
        redstage_store::delete_identity(id).await.map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec suppression identité" })),
            )
        })?;
        1usize
    } else {
        redstage_store::purge_identities(req.workspace_id.clone(), req.role.clone())
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Échec purge identités" })),
                )
            })?
    };
    let _ = app.events.send(format!(
        "[IDENTITIES] {removed} identité(s) supprimée(s) du pool local ({})",
        req.workspace_id
    ));
    Ok(Json(json!({ "removed": removed })))
}

#[utoipa::path(
    post,
    path = "/api/auth-recipe/detect",
    request_body = DetectAuthRecipeRequest,
    responses((status = 200, body = Object), (status = 401), (status = 404), (status = 422))
)]
pub async fn detect_recipe(
    State(app): State<App>,
    Json(req): Json<DetectAuthRecipeRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = req.workspace_id.trim().to_string();
    let creds = studio::load_ai_credentials().await;
    let Some((name, root)) = resolve_root(&app, Some(&ws), None).await else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Projet introuvable pour détecter la recette Auth." })),
        ));
    };
    let root_for_scan = root.clone();
    let brain = tokio::task::spawn_blocking(move || redstage_brain::scan(&root_for_scan))
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec scan projet" })),
            )
        })?
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec lecture projet" })),
            )
        })?;

    let containers: Vec<(String, Vec<u16>)> = redstage_docker::discover_stacks()
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|s| s.project == ws || s.project == name)
        .map(|s| {
            s.containers
                .into_iter()
                .map(|c| (c.name, c.ports))
                .collect()
        })
        .unwrap_or_default();

    let _ = app.events.send(format!(
        "[AUTH-AI] Analyse du projet {ws} via Antigravity (agy) pour déduire la recette Auth…"
    ));

    let recipe =
        redstage_ai::infer_auth_recipe(&app.project, &ws, &root, &brain, &containers, &creds)
            .await
            .map_err(studio::map_ai_error)?;

    let saved = redstage_store::upsert_auth_recipe(recipe)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": redstage_core::redact_inline(&e.to_string()) })),
            )
        })?;

    let _ = app.events.send(format!(
        "[AUTH-AI] Recette universelle `{}` enregistrée ({} flux : {})",
        saved.name,
        saved.flows.len(),
        saved.flows.keys().cloned().collect::<Vec<_>>().join(", ")
    ));

    Ok(Json(json!(saved)))
}

#[utoipa::path(
    post,
    path = "/api/auth-recipe/save",
    request_body = Object,
    responses((status = 200, body = Object), (status = 400), (status = 500))
)]
pub async fn save_recipe(
    State(app): State<App>,
    Json(recipe): Json<AuthRecipe>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let scope = Scope::local_only(60);
    for steps in recipe.flows.values() {
        for step in steps {
            if let Err(err) = scope.check(&step.url) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": format!("URL refusée par Scope Guard ({}) : {err}", step.url)
                    })),
                ));
            }
        }
    }
    let saved = redstage_store::upsert_auth_recipe(recipe)
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": redstage_core::redact_inline(&e.to_string()) })),
            )
        })?;
    let _ = app.events.send(format!(
        "[AUTH] Recette `{}` sauvegardée pour {}",
        saved.name, saved.workspace_id
    ));
    Ok(Json(json!(saved)))
}

/// Automatically picks & refreshes up to 2 standard (non-privileged) identities for BOLA/IDOR pentesting.
pub async fn resolve_fresh_pair_for_pentest(
    workspace_id: &str,
    events: &broadcast::Sender<String>,
) -> (Option<String>, Option<String>) {
    let Ok(records) = redstage_store::list_identities(workspace_id.to_string()).await else {
        return (None, None);
    };
    let recipe = redstage_store::get_auth_recipe(workspace_id.to_string())
        .await
        .unwrap_or(None);
    let scope = Scope::local_only(60);
    let mut tokens = Vec::new();

    for rec in records.into_iter().filter(|r| !is_privileged_role(&r.role)) {
        if tokens.len() >= 2 {
            break;
        }
        let fresh_rec = if let Some(ref rcp) = recipe {
            match redstage_swarm::ensure_fresh_identity(rcp, &rec, &scope, Some(events), false)
                .await
            {
                Ok((updated, changed)) => {
                    if changed {
                        let _ = redstage_store::upsert_identity(updated.clone()).await;
                    }
                    updated
                }
                Err(_) => rec,
            }
        } else {
            rec
        };
        if let Some(tok) = fresh_rec
            .session
            .access_token
            .filter(|s| !s.trim().is_empty())
        {
            tokens.push(tok);
        }
    }
    let a = tokens.first().cloned();
    let b = tokens.get(1).cloned();
    if a.is_some() || b.is_some() {
        let _ = events.send(format!(
            "[PENTEST] Auto-auth pool ({workspace_id}) : {} jeton(s) frais injecté(s)",
            usize::from(a.is_some()) + usize::from(b.is_some())
        ));
    }
    (a, b)
}

/// Automatically injects fresh `{{admin:token}}`, `{{bot:N:token}}`, `{{identity:N:token}}`
/// into any pipeline spec before execution, refreshing expired tokens transparently!
pub async fn inject_fresh_pipeline_tokens(
    workspace_id: &str,
    spec: &mut PipelineSpec,
    events: &broadcast::Sender<String>,
) {
    let serialized = serde_json::to_string(spec).unwrap_or_default();
    if !serialized.contains("{{admin:")
        && !serialized.contains("{{bot:")
        && !serialized.contains("{{identity:")
    {
        return;
    }
    let Ok(records) = redstage_store::list_identities(workspace_id.to_string()).await else {
        return;
    };
    let recipe = redstage_store::get_auth_recipe(workspace_id.to_string())
        .await
        .unwrap_or(None);
    let scope = Scope::local_only(60);

    let mut user_idx = 0usize;
    for rec in records {
        let is_priv = is_privileged_role(&rec.role);
        let needed = (is_priv && serialized.contains("{{admin:"))
            || (!is_priv
                && (serialized.contains(&format!("{{{{bot:{user_idx}:"))
                    || serialized.contains(&format!("{{{{identity:{user_idx}:"))));
        if !needed {
            if !is_priv {
                user_idx += 1;
            }
            continue;
        }
        let fresh = if let Some(ref rcp) = recipe {
            match redstage_swarm::ensure_fresh_identity(rcp, &rec, &scope, Some(events), false)
                .await
            {
                Ok((updated, changed)) => {
                    if changed {
                        let _ = redstage_store::upsert_identity(updated.clone()).await;
                    }
                    updated
                }
                Err(_) => rec,
            }
        } else {
            rec
        };
        if let Some(tok) = fresh.session.access_token.clone() {
            if is_priv {
                spec.variables.entry("admin:token".into()).or_insert(tok);
                spec.variables
                    .entry("admin:identifier".into())
                    .or_insert(fresh.identifier);
            } else {
                spec.variables
                    .entry(format!("bot:{user_idx}:token"))
                    .or_insert(tok.clone());
                spec.variables
                    .entry(format!("identity:{user_idx}:token"))
                    .or_insert(tok);
                spec.variables
                    .entry(format!("bot:{user_idx}:identifier"))
                    .or_insert(fresh.identifier.clone());
                spec.variables
                    .entry(format!("identity:{user_idx}:identifier"))
                    .or_insert(fresh.identifier);
            }
        }
        if !is_priv {
            user_idx += 1;
        }
    }
}
