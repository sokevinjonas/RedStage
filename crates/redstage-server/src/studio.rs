use super::*;
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Deserialize, ToSchema)]
pub struct Mission {
    prompt: String,
    provider: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AiSuggestRequest {
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default = "default_ai_provider")]
    pub provider: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AiCompileRequest {
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default = "default_ai_provider")]
    pub provider: String,
    pub prompt: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AiDiagnoseRequest {
    #[serde(default = "default_ai_provider")]
    pub provider: String,
    pub error_text: String,
    #[serde(default)]
    pub docker_logs: Vec<String>,
    #[serde(default)]
    pub target_url: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretsUpdateRequest {
    #[serde(default)]
    pub agy_model: Option<String>,
}

#[derive(Deserialize, Default, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TestAiRequest {
    #[serde(default = "default_ai_provider")]
    pub provider: String,
}

pub(crate) async fn load_ai_credentials() -> redstage_ai::AiCredentials {
    let status = redstage_store::get_secrets_status().await;
    redstage_ai::AiCredentials {
        agy_path: status.agy_path,
        agy_model: status.agy_model,
        agy_authenticated: status.agy_installed && status.agy_authenticated,
    }
}

pub(crate) fn map_ai_error(err: anyhow::Error) -> (StatusCode, Json<Value>) {
    let raw = err.to_string();
    if let Some(rest) = raw.strip_prefix("AUTH_REQUIRED:") {
        let mut parts = rest.splitn(2, ':');
        let provider = parts.next().unwrap_or("agy");
        let message = parts
            .next()
            .unwrap_or("Connexion Antigravity (agy) requise");
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "code": "AI_AUTH_REQUIRED",
                "provider": provider,
                "error": redstage_core::redact_inline(message)
            })),
        );
    }
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": redstage_core::redact_inline(&raw) })),
    )
}

#[utoipa::path(
    get,
    path = "/api/secrets/status",
    responses((status = 200, body = Object))
)]
pub async fn secrets_status() -> Json<Value> {
    Json(json!(redstage_store::get_secrets_status().await))
}

#[utoipa::path(
    post,
    path = "/api/secrets",
    request_body = SecretsUpdateRequest,
    responses((status = 200, body = Object), (status = 500))
)]
pub async fn secrets_update(
    State(app): State<App>,
    Json(req): Json<SecretsUpdateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let patch = redstage_store::SecretsUpdate {
        agy_model: req.agy_model,
    };
    let status = redstage_store::update_secrets(patch).await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Échec d'enregistrement du coffre local (.redstage/secrets.json)." })),
        )
    })?;
    let _ = app
        .events
        .send("[SECRETS] Coffre local mis à jour (permissions 0600)".into());
    Ok(Json(json!(status)))
}

#[utoipa::path(
    post,
    path = "/api/secrets/test-ai",
    request_body = TestAiRequest,
    responses((status = 200, body = Object), (status = 401), (status = 422))
)]
pub async fn secrets_test_ai(
    State(app): State<App>,
    Json(req): Json<TestAiRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if !matches!(req.provider.as_str(), "" | "agy" | "agy-cli") {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "Seul le moteur Antigravity (agy) est actif." })),
        ));
    }
    let creds = load_ai_credentials().await;
    match redstage_ai::test_provider_connection(&creds).await {
        Ok(message) => {
            let _ = app.events.send(format!("[AI-TEST] {message}"));
            Ok(Json(json!({ "ok": true, "message": message })))
        }
        Err(err) => Err(map_ai_error(err)),
    }
}

fn default_ai_provider() -> String {
    "agy".into()
}

#[utoipa::path(
    post,
    path = "/api/ai/suggest",
    request_body = AiSuggestRequest,
    responses((status = 200, body = Object), (status = 401), (status = 404), (status = 422))
)]
pub async fn ai_suggest(
    State(app): State<App>,
    Json(req): Json<AiSuggestRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let creds = load_ai_credentials().await;
    let Some((name, root)) = resolve_root(&app, req.stack.as_deref(), None).await else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Projet introuvable pour générer des suggestions." })),
        ));
    };
    let brain = tokio::task::spawn_blocking(move || redstage_brain::scan(&root))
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
    let suggestions =
        redstage_ai::suggest_missions(&app.project, &name, &brain, &req.provider, &creds)
            .await
            .map_err(map_ai_error)?;
    let _ = app.events.send(format!(
        "[AI-DIRECTOR] {} suggestions générées pour {} ({})",
        suggestions.len(),
        name,
        req.provider
    ));
    Ok(Json(json!({
        "project": name,
        "provider": req.provider,
        "suggestions": suggestions
    })))
}

#[utoipa::path(
    post,
    path = "/api/ai/compile",
    request_body = AiCompileRequest,
    responses((status = 200, body = Object), (status = 401), (status = 404), (status = 422))
)]
pub async fn ai_compile(
    State(app): State<App>,
    Json(req): Json<AiCompileRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let creds = load_ai_credentials().await;
    let Some((name, root)) = resolve_root(&app, req.stack.as_deref(), None).await else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Projet introuvable pour générer le plan." })),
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
    let ws = req
        .stack
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&name)
        .to_string();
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
    let has_auth_recipe = redstage_store::get_auth_recipe(ws.clone())
        .await
        .ok()
        .flatten()
        .is_some();
    let mission = redstage_ai::compile_mission(
        &app.project,
        &ws,
        &root,
        &brain,
        &containers,
        has_auth_recipe,
        &req.provider,
        &req.prompt,
        &creds,
    )
    .await
    .map_err(map_ai_error)?;
    let _ = app.events.send(format!(
        "[AI-PLAN] {} ({})",
        mission.summary, mission.provider
    ));
    Ok(Json(json!(mission)))
}

#[utoipa::path(
    post,
    path = "/api/ai/diagnose",
    request_body = AiDiagnoseRequest,
    responses((status = 200, body = Object), (status = 401), (status = 422))
)]
pub async fn ai_diagnose(
    State(app): State<App>,
    Json(req): Json<AiDiagnoseRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let creds = load_ai_credentials().await;
    let diag = redstage_ai::diagnose_issue(
        &app.project,
        &req.provider,
        &req.error_text,
        &req.docker_logs,
        req.target_url.as_deref(),
        &creds,
    )
    .await
    .map_err(map_ai_error)?;
    let _ = app.events.send(format!(
        "[AI-DIAG] Sévérité {} · {}",
        diag.severity, diag.root_cause
    ));
    Ok(Json(json!(diag)))
}

#[utoipa::path(post,path="/api/plan",request_body=Mission,responses((status=200,body=Object),(status=422)))]
pub async fn plan(
    State(app): State<App>,
    Json(request): Json<Mission>,
) -> Result<Json<Value>, StatusCode> {
    let creds = load_ai_credentials().await;
    let plan = redstage_ai::compile(&app.project, &request.provider, &request.prompt, &creds)
        .await
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let _ = app.events.send(format!(
        "Plan validé · {} sessions · {} héros",
        plan.actors, plan.heroes
    ));
    Ok(Json(json!(plan)))
}

#[utoipa::path(
    post,
    path = "/api/pentest/run",
    params(("stack" = Option<String>, Query)),
    request_body = Object,
    responses((status = 200, body = Object), (status = 400))
)]
pub async fn pentest_run(
    State(app): State<App>,
    Query(sel): Query<Selection>,
    Json(mut target): Json<redstage_pentest::LivePentestTarget>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    // Auto-inject & auto-refresh up to 2 standard identities from the SQLite Identity Pool for BOLA/IDOR.
    let need_a = target
        .persona_a_token
        .as_deref()
        .is_none_or(|s| s.trim().is_empty());
    let need_b = target
        .persona_b_token
        .as_deref()
        .is_none_or(|s| s.trim().is_empty());
    if need_a || need_b {
        let ws = sel
            .stack
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| app.project.project.clone());
        let (a, b) = identities::resolve_fresh_pair_for_pentest(&ws, &app.events).await;
        if need_a {
            target.persona_a_token = a;
        }
        if need_b {
            target.persona_b_token = b;
        }
    }
    match redstage_pentest::run_live_audit(&target, Some(app.events.clone())).await {
        Ok(report) => {
            *app.last_pentest.lock().await = Some(report.clone());
            Ok(Json(json!(report)))
        }
        Err(err) => {
            let msg = redstage_core::redact_inline(&err.to_string());
            let _ = app.events.send(format!("[PENTEST] Refusé · {msg}"));
            Err((StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))))
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/pentest/export/{format}",
    params(("format" = String, Path)),
    responses((status = 200, body = String), (status = 404), (status = 422))
)]
pub async fn pentest_export(
    State(app): State<App>,
    Path(format): Path<String>,
) -> Result<Response, StatusCode> {
    let guard = app.last_pentest.lock().await;
    let Some(report) = guard.as_ref() else {
        return Err(StatusCode::NOT_FOUND);
    };
    let rendered = redstage_pentest::render_live(report, &format)
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let mime = if format == "html" {
        "text/html; charset=utf-8"
    } else {
        "application/json"
    };
    Ok((
        [("content-type", mime), ("cache-control", "no-store")],
        rendered,
    )
        .into_response())
}

#[utoipa::path(get,path="/api/audit/{format}",params(("format"=String,Path)),responses((status=200,body=String),(status=422)))]
pub async fn audit(
    State(app): State<App>,
    Path(format): Path<String>,
) -> Result<Response, StatusCode> {
    let input = tokio::fs::read_to_string("fixtures/local/observations.json")
        .await
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let report =
        redstage_pentest::audit(&input, "high").map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let result =
        redstage_pentest::render(&report, &format).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    for check in &report.checks {
        let _ = app.events.send(format!(
            "Audit · {} · {} · {}",
            check.id,
            check.title,
            if check.passed { "OK" } else { "Échec" }
        ));
    }
    let _ = app.events.send(format!(
        "Audit local · {} contrôles · seuil {}",
        report.checks.len(),
        if report.blocked {
            "atteint"
        } else {
            "respecté"
        }
    ));
    let mime = if format == "html" {
        "text/html; charset=utf-8"
    } else {
        "application/json"
    };
    Ok((
        [("content-type", mime), ("cache-control", "no-store")],
        result,
    )
        .into_response())
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeWarpRequest {
    pub stack: String,
    pub days: i32,
    #[serde(default)]
    pub db_container: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/docker/timewarp",
    request_body = TimeWarpRequest,
    responses((status = 200, body = Object), (status = 400))
)]
pub async fn timewarp(
    State(app): State<App>,
    Json(req): Json<TimeWarpRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let _ = app.events.send(format!(
        "[TIME-WARP] Décalage temporel {}j demandé sur {}...",
        req.days, req.stack
    ));
    match redstage_docker::timewarp_postgres(&req.stack, req.days, req.db_container.as_deref())
        .await
    {
        Ok(res) => {
            let _ = app.events.send(format!(
                "[TIME-WARP] {} · {}j appliqué sur {} ({} ligne(s) mise(s) à jour)",
                res.project, res.days_shifted, res.db_container, res.total_rows
            ));
            Ok(Json(json!(res)))
        }
        Err(err) => {
            let msg = redstage_core::redact_inline(&err.to_string());
            let _ = app.events.send(format!("[TIME-WARP] Échec · {msg}"));
            Err((StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    #[serde(default = "default_heroes")]
    heroes: u8,
    #[serde(default)]
    days: u8,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    target_url: Option<String>,
    #[serde(default)]
    admin_url: Option<String>,
}

fn default_heroes() -> u8 {
    2
}

#[utoipa::path(
    get,
    path = "/ws/stage",
    params(
        ("heroes" = u8, Query),
        ("days" = u8, Query),
        ("mode" = Option<String>, Query),
        ("targetUrl" = Option<String>, Query),
        ("adminUrl" = Option<String>, Query)
    ),
    responses((status = 101), (status = 400), (status = 409))
)]
pub async fn stage(
    State(app): State<App>,
    Query(options): Query<Options>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let live_mode = options.mode.as_deref() == Some("live")
        || options
            .target_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty());
    let min_heroes = if live_mode { 1 } else { 2 };
    if !(min_heroes..=5).contains(&options.heroes)
        || options.days > 30
        || !app.project.cli.allowlist.iter().any(|s| s == "stage")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let scope = redstage_core::Scope::local_only(60);
    if live_mode {
        let Some(ref target) = options.target_url else {
            return Err(StatusCode::BAD_REQUEST);
        };
        if scope.check(target.trim()).is_err() {
            return Err(StatusCode::BAD_REQUEST);
        }
        if let Some(ref adm) = options.admin_url
            && !adm.trim().is_empty()
            && scope.check(adm.trim()).is_err()
        {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let guard = app
        .stage
        .clone()
        .try_lock_owned()
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(ws
        .max_message_size(4096)
        .on_upgrade(move |mut socket| async move {
            let _guard = guard;
            let outcome = tokio::time::timeout(
                Duration::from_secs(600),
                bridge(&mut socket, options, live_mode, app.events.clone()),
            )
            .await;
            if !matches!(outcome, Ok(Ok(()))) {
                let _ = app
                    .events
                    .send("[STAGE] Déconnexion ou arrêt du worker Playwright".into());
                let _ = socket
                    .send(Message::Text(
                        r#"{"error":"Stage indisponible ou délai dépassé"}"#.into(),
                    ))
                    .await;
            }
        }))
}

fn validate_stage_command(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if matches!(
        trimmed,
        "pause"
            | "step"
            | "resume"
            | "day"
            | "stop"
            | "actor 0"
            | "actor 1"
            | "actor 2"
            | "actor 3"
            | "actor 4"
    ) {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with('{') {
        let parsed: Value = serde_json::from_str(trimmed).ok()?;
        let cmd = parsed.get("cmd")?.as_str()?;
        if !matches!(
            cmd,
            "click"
                | "type"
                | "goto"
                | "scroll"
                | "viewport"
                | "bot_explore"
                | "aria"
                | "record_start"
                | "record_stop"
                | "pause"
                | "resume"
                | "step"
                | "day"
                | "actor"
                | "stop"
        ) {
            return None;
        }
        if cmd == "goto" {
            let url = parsed.get("url")?.as_str()?;
            redstage_core::Scope::local_only(60).check(url).ok()?;
        }
        return Some(trimmed.to_string());
    }
    None
}

async fn bridge(
    socket: &mut axum::extract::ws::WebSocket,
    options: Options,
    live_mode: bool,
    events: broadcast::Sender<String>,
) -> anyhow::Result<()> {
    let mode_arg = if live_mode { "live" } else { "synthetic" };
    let target_arg = options.target_url.unwrap_or_default();
    let admin_arg = options.admin_url.unwrap_or_default();
    let mut child = tokio::process::Command::new("node")
        .args([
            "--experimental-strip-types",
            "workers/playwright-sim/stage.ts",
            &options.heroes.to_string(),
            &options.days.to_string(),
            mode_arg,
            &target_arg,
            &admin_arg,
        ])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", std::env::var_os("HOME").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = child.stdin.take().ok_or_else(|| anyhow::anyhow!("stdin"))?;
    let mut lines = BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdout"))?,
    )
    .lines();
    let mut done = false;
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { break };
                let event: Value = serde_json::from_str(&line)?;
                if let Some(text) = event["log"].as_str() {
                    let _ = events.send(format!("[STAGE] {}", redstage_core::redact_inline(text)));
                }
                if let Some(net) = event.get("network")
                    && let (Some(method), Some(path), Some(status)) = (
                        net.get("method").and_then(Value::as_str),
                        net.get("path").and_then(Value::as_str),
                        net.get("status").and_then(Value::as_u64),
                    )
                {
                    let flag = net.get("flag").and_then(Value::as_str).unwrap_or("OK");
                    if status >= 400 || flag != "OK" {
                        let _ = events.send(format!(
                            "[STAGE-NET] {method} {} → {status} ({flag})",
                            redstage_core::redact_inline(path)
                        ));
                    }
                }
                if let Some(con) = event.get("console")
                    && let (Some(level), Some(text)) = (
                        con.get("level").and_then(Value::as_str),
                        con.get("text").and_then(Value::as_str),
                    )
                {
                    let _ = events.send(format!(
                        "[STAGE-CONSOLE:{level}] {}",
                        redstage_core::redact_inline(text)
                    ));
                }
                done = event["done"] == true;
                if done {
                    let _ = events.send("[STAGE] Fin de la session Playwright".into());
                }
                if socket.send(Message::Text(line.into())).await.is_err() || done { break }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(cmd))) => {
                        if let Some(valid) = validate_stage_command(cmd.as_str()) {
                            input.write_all(format!("{valid}\n").as_bytes()).await?;
                        }
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break
                }
            }
        }
    }
    drop(input);
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait()).await??;
    anyhow::ensure!(done && status.success(), "Stage interrompu");
    Ok(())
}
