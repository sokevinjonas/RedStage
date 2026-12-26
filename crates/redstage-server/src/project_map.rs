use super::*;

#[derive(Deserialize)]
pub struct MapQuery {
    #[serde(default)]
    pub stack: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMapUpsertRequest {
    pub workspace_id: String,
    pub content: String,
    #[serde(default)]
    pub source: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/project-map",
    params(("stack" = Option<String>, Query)),
    responses((status = 200, body = Object), (status = 500))
)]
pub async fn get_map(
    State(app): State<App>,
    Query(q): Query<MapQuery>,
) -> Result<Json<Value>, StatusCode> {
    let ws = q
        .stack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app.project.project.clone());
    let stored = redstage_store::get_project_map(ws.clone())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(match stored {
        Some(m) => json!({
            "workspaceId": m.workspace_id,
            "exists": true,
            "content": m.content,
            "source": m.source,
            "updatedAt": m.updated_at,
        }),
        None => json!({
            "workspaceId": ws,
            "exists": false,
            "content": "",
            "source": null,
            "updatedAt": null,
        }),
    }))
}

#[utoipa::path(
    put,
    path = "/api/project-map",
    request_body = ProjectMapUpsertRequest,
    responses((status = 200, body = Object), (status = 400))
)]
pub async fn put_map(
    State(app): State<App>,
    Json(req): Json<ProjectMapUpsertRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ws = req.workspace_id.trim();
    if ws.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Identifiant de projet requis." })),
        ));
    }
    if req.content.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "La carte Markdown ne peut pas être vide." })),
        ));
    }
    let source = req.source.unwrap_or_else(|| "manual".into());
    match redstage_store::upsert_project_map(ws.to_string(), req.content, source).await {
        Ok(m) => {
            let _ = app.events.send(format!(
                "[PROJECT-MAP] Carte .md enregistrée pour {} ({} octets · {})",
                m.workspace_id,
                m.content.len(),
                m.source
            ));
            Ok(Json(json!({
                "workspaceId": m.workspace_id,
                "exists": true,
                "content": m.content,
                "source": m.source,
                "updatedAt": m.updated_at,
            })))
        }
        Err(err) => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": redstage_core::redact_inline(&err.to_string()) })),
        )),
    }
}

#[utoipa::path(
    delete,
    path = "/api/project-map",
    params(("stack" = Option<String>, Query)),
    responses((status = 200, body = Object), (status = 500))
)]
pub async fn delete_map(
    State(app): State<App>,
    Query(q): Query<MapQuery>,
) -> Result<Json<Value>, StatusCode> {
    let ws = q
        .stack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app.project.project.clone());
    let deleted = redstage_store::delete_project_map(ws.clone())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if deleted {
        let _ = app
            .events
            .send(format!("[PROJECT-MAP] Carte .md supprimée pour {ws}"));
    }
    Ok(Json(json!({ "ok": true, "deleted": deleted })))
}
