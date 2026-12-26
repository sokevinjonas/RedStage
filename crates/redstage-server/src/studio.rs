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
    let resolved = resolve_root(&app, req.stack.as_deref(), None).await;
    let ws = req
        .stack
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| resolved.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_else(|| app.project.project.clone());
    let map_md = redstage_store::get_project_map(ws.clone())
        .await
        .ok()
        .flatten()
        .map(|m| m.content);
    let (name, brain) = if let Some((n, root)) = resolved {
        let b = tokio::task::spawn_blocking(move || redstage_brain::scan(&root))
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Échec scan projet" })),
                )
            })?
            .unwrap_or_default();
        (n, b)
    } else if map_md.is_some() {
        (ws.clone(), redstage_brain::ProjectBrain::default())
    } else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": "Projet introuvable — connecte un dossier ou importe une Carte .md." }),
            ),
        ));
    };
    let suggestions = redstage_ai::suggest_missions(
        &app.project,
        &name,
        &brain,
        map_md.as_deref(),
        &req.provider,
        &creds,
    )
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
    let resolved = resolve_root(&app, req.stack.as_deref(), None).await;
    let ws = req
        .stack
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| resolved.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_else(|| app.project.project.clone());
    let map_md = redstage_store::get_project_map(ws.clone())
        .await
        .ok()
        .flatten()
        .map(|m| m.content);
    let (name, root_opt, brain) = if let Some((n, root)) = resolved {
        let root_for_scan = root.clone();
        let b = tokio::task::spawn_blocking(move || redstage_brain::scan(&root_for_scan))
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Échec scan projet" })),
                )
            })?
            .unwrap_or_default();
        (n, Some(root), b)
    } else if map_md.is_some() {
        (ws.clone(), None, redstage_brain::ProjectBrain::default())
    } else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": "Projet introuvable — connecte un dossier ou importe une Carte .md." }),
            ),
        ));
    };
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
        root_opt.as_deref(),
        &brain,
        map_md.as_deref(),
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
    #[serde(default)]
    pre_auth: bool,
    #[serde(default)]
    stack: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenerateScriptRequest {
    #[serde(default)]
    pub stack: Option<String>,
    pub goal: String,
    pub target_url: String,
}

#[utoipa::path(
    post,
    path = "/api/stage/generate-script",
    request_body = GenerateScriptRequest,
    responses((status = 200, body = Object), (status = 400), (status = 401))
)]
pub async fn generate_script(
    State(app): State<App>,
    Json(req): Json<GenerateScriptRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let creds = load_ai_credentials().await;
    let resolved = resolve_root(&app, req.stack.as_deref(), None).await;
    let ws = req
        .stack
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| resolved.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_else(|| app.project.project.clone());
    let map_md = redstage_store::get_project_map(ws.clone())
        .await
        .ok()
        .flatten()
        .map(|m| m.content);
    let root_opt = resolved.map(|(_, r)| r);
    let res = redstage_ai::generate_fast_script(
        &app.project,
        &req.goal,
        &req.target_url,
        root_opt.as_deref(),
        map_md.as_deref(),
        &creds,
    )
    .await
    .map_err(map_ai_error)?;
    let _ = app.events.send(format!(
        "[FAST-SCRIPT] {} étape(s) générée(s) ({})",
        res.steps.len(),
        if res.source_used {
            "avec code source local"
        } else {
            "via Carte .md"
        }
    ));
    Ok(Json(json!(res)))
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
        .max_message_size(16_384)
        .on_upgrade(move |mut socket| async move {
            let _guard = guard;
            let outcome = tokio::time::timeout(
                Duration::from_secs(600),
                bridge(&mut socket, options, live_mode, app.clone()),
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

fn origin_of(raw_url: &str) -> Option<String> {
    let parsed = raw_url.trim();
    let (scheme, rest) = parsed.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    Some(format!(
        "{}://{}",
        scheme.to_lowercase(),
        authority.to_lowercase()
    ))
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

async fn bridge(
    socket: &mut axum::extract::ws::WebSocket,
    options: Options,
    live_mode: bool,
    app: App,
) -> anyhow::Result<()> {
    let events = app.events.clone();
    let mode_arg = if live_mode { "live" } else { "synthetic" };
    let target_arg = options.target_url.unwrap_or_default();
    let admin_arg = options.admin_url.unwrap_or_default();
    let has_admin_slot = !admin_arg.trim().is_empty();
    let pre_auth_enabled = options.pre_auth && live_mode;
    let stack_for_auth = options
        .stack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app.project.project.clone());
    let target_origin = origin_of(&target_arg).unwrap_or_default();
    let admin_origin = origin_of(&admin_arg).unwrap_or_else(|| target_origin.clone());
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

    let (auto_cmd_tx, mut auto_cmd_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let (ui_tx, mut ui_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let dom_slot: Arc<Mutex<Option<tokio::sync::oneshot::Sender<Value>>>> = Default::default();
    let recent_net_errors: Arc<Mutex<Vec<String>>> = Default::default();
    let mut autopilot_task: Option<tokio::task::JoinHandle<()>> = None;
    let mut done = false;

    // Pre-Auth Fast-Track: authenticate the primary actor via API (AuthRecipe) in ~1 s
    // and inject cookies/localStorage privately into Playwright over stdin (ZERO raw secrets logged).
    if pre_auth_enabled {
        let tx_events = events.clone();
        let tx_cmd = auto_cmd_tx.clone();
        let tx_ui = ui_tx.clone();
        let ws = stack_for_auth.clone();
        tokio::spawn(async move {
            let Ok(Some(recipe)) = redstage_store::get_auth_recipe(ws.clone()).await else {
                let _ = tx_events.send(
                    "[PRE-AUTH] Aucune recette Auth trouvée — ouvre l'app normalement.".into(),
                );
                return;
            };
            let list = redstage_store::list_identities(ws.clone())
                .await
                .unwrap_or_default();
            let chosen = if has_admin_slot {
                list.into_iter().find(|i| {
                    matches!(
                        i.role.to_lowercase().as_str(),
                        "admin" | "superadmin" | "privileged" | "staff"
                    )
                })
            } else {
                list.into_iter().find(|i| {
                    !matches!(
                        i.role.to_lowercase().as_str(),
                        "admin" | "superadmin" | "privileged" | "staff"
                    )
                })
            };
            let Some(identity) = chosen else {
                let _ = tx_events.send(
                    "[PRE-AUTH] Aucune identité correspondante dans le pool Secrets & Clés.".into(),
                );
                return;
            };
            let scope = redstage_core::Scope::local_only(60);
            match redstage_swarm::ensure_fresh_identity(
                &recipe,
                &identity,
                &scope,
                Some(&tx_events),
                false,
            )
            .await
            {
                Ok((fresh, _)) => {
                    let _ = redstage_store::upsert_identity(fresh.clone()).await;
                    let cookies: Vec<Value> = fresh
                        .session
                        .cookies
                        .iter()
                        .map(|(k, v)| json!({"name": k, "value": v}))
                        .collect();
                    let mut storage = serde_json::Map::new();
                    if let Some(tok) = fresh
                        .session
                        .access_token
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        storage.insert("accessToken".into(), json!(tok));
                        storage.insert("token".into(), json!(tok));
                    }
                    if let Some(rt) = fresh
                        .session
                        .refresh_token
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        storage.insert("refreshToken".into(), json!(rt));
                    }
                    let cookie_n = cookies.len();
                    let storage_n = storage.len();
                    let _ = tx_cmd.send(
                        json!({
                            "cmd": "seed_session",
                            "cookies": cookies,
                            "localStorage": storage,
                            "reload": true
                        })
                        .to_string(),
                    );
                    let _ = tx_ui.send(
                        json!({
                            "autopilot": {
                                "running": false,
                                "status": format!(
                                    "Pre-Auth API réussi ({}) · {} cookie(s), {} clé(s) storage injectés.",
                                    fresh.label, cookie_n, storage_n
                                )
                            }
                        })
                        .to_string(),
                    );
                }
                Err(err) => {
                    let msg = redstage_core::redact_inline(&err.to_string());
                    let _ = tx_events.send(format!("[PRE-AUTH] Échec · {msg}"));
                }
            }
        });
    }

    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { break };
                let event: Value = serde_json::from_str(&line)?;
                if let Some(dom) = event.get("domSnapshot") {
                    if let Some(tx) = dom_slot.lock().await.take() {
                        let _ = tx.send(dom.clone());
                    }
                    continue;
                }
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
                        let summary = format!(
                            "{method} {} → {status} ({flag})",
                            redstage_core::redact_inline(path)
                        );
                        let _ = events.send(format!("[STAGE-NET] {summary}"));
                        if status >= 400 {
                            let mut errs = recent_net_errors.lock().await;
                            errs.push(summary);
                            if errs.len() > 10 {
                                errs.remove(0);
                            }
                        }
                    }
                }
                if let Some(con) = event.get("console")
                    && let (Some(level), Some(text)) = (
                        con.get("level").and_then(Value::as_str),
                        con.get("text").and_then(Value::as_str),
                    )
                {
                    let clean = redstage_core::redact_inline(text);
                    let _ = events.send(format!("[STAGE-CONSOLE:{level}] {clean}"));
                    if level == "error" || level == "pageerror" {
                        let mut errs = recent_net_errors.lock().await;
                        errs.push(format!("console.{level}: {clean}"));
                        if errs.len() > 10 {
                            errs.remove(0);
                        }
                    }
                }
                done = event["done"] == true;
                if done {
                    let _ = events.send("[STAGE] Fin de la session Playwright".into());
                }
                if socket.send(Message::Text(line.into())).await.is_err() || done { break }
            }
            Some(auto_cmd) = auto_cmd_rx.recv() => {
                if input.write_all(format!("{auto_cmd}\n").as_bytes()).await.is_ok() {
                    let _ = input.flush().await;
                }
            }
            Some(ui_msg) = ui_rx.recv() => {
                if socket.send(Message::Text(ui_msg.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(cmd))) => {
                        if cmd.trim().starts_with('{')
                            && let Ok(parsed) = serde_json::from_str::<Value>(cmd.as_str())
                        {
                            match parsed.get("cmd").and_then(Value::as_str) {
                                Some("autopilot_stop") => {
                                    if let Some(h) = autopilot_task.take() {
                                        h.abort();
                                    }
                                    let _ = events.send("[AUTOPILOT] Arrêté par l'utilisateur.".into());
                                    let _ = ui_tx.send(
                                        json!({"autopilot":{"running":false,"status":"Autopilot arrêté."}})
                                            .to_string(),
                                    );
                                    continue;
                                }
                                Some("autopilot_start") => {
                                    if let Some(h) = autopilot_task.take() {
                                        h.abort();
                                    }
                                    let goal = parsed
                                        .get("goal")
                                        .and_then(Value::as_str)
                                        .unwrap_or("Explorer l'application et vérifier les parcours principaux")
                                        .trim()
                                        .to_string();
                                    let stack_name = parsed
                                        .get("stack")
                                        .and_then(Value::as_str)
                                        .filter(|s| !s.trim().is_empty())
                                        .unwrap_or(&app.project.project)
                                        .to_string();
                let max_steps = parsed
                                        .get("maxSteps")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(20)
                                        .clamp(1, 30) as usize;
                                    autopilot_task = Some(tokio::spawn(run_autopilot_loop(
                                        app.clone(),
                                        stack_name,
                                        goal,
                                        max_steps,
                                        has_admin_slot,
                                        target_origin.clone(),
                                        admin_origin.clone(),
                                        recent_net_errors.clone(),
                                        auto_cmd_tx.clone(),
                                        ui_tx.clone(),
                                        dom_slot.clone(),
                                    )));
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(valid) = validate_stage_command(cmd.as_str()) {
                            input.write_all(format!("{valid}\n").as_bytes()).await?;
                            let _ = input.flush().await;
                        }
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break
                }
            }
        }
    }
    if let Some(h) = autopilot_task.take() {
        h.abort();
    }
    drop(input);
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait()).await??;
    anyhow::ensure!(done && status.success(), "Stage interrompu");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_autopilot_loop(
    app: App,
    stack_name: String,
    goal: String,
    max_steps: usize,
    has_admin_slot: bool,
    target_origin: String,
    admin_origin: String,
    recent_net_errors: Arc<Mutex<Vec<String>>>,
    auto_cmd_tx: tokio::sync::mpsc::UnboundedSender<String>,
    ui_tx: tokio::sync::mpsc::UnboundedSender<String>,
    dom_slot: Arc<Mutex<Option<tokio::sync::oneshot::Sender<Value>>>>,
) {
    let creds = load_ai_credentials().await;
    if !creds.agy_authenticated || creds.agy_path.is_none() {
        let _ = ui_tx.send(
            json!({
                "authRequired": true,
                "autopilot": {
                    "running": false,
                    "error": "Antigravity (agy) non connecté — vérifie Secrets & Clés."
                }
            })
            .to_string(),
        );
        return;
    }

    let recipe = redstage_store::get_auth_recipe(stack_name.clone())
        .await
        .ok()
        .flatten();
    let project_map_md = redstage_store::get_project_map(stack_name.clone())
        .await
        .ok()
        .flatten()
        .map(|m| m.content);
    let all_identities = redstage_store::list_identities(stack_name.clone())
        .await
        .unwrap_or_default();
    let has_otp_capture = recipe
        .as_ref()
        .and_then(|r| r.otp_source.as_ref())
        .is_some_and(|o| !o.docker_container.trim().is_empty());

    let _ = app.events.send(format!(
        "[AUTOPILOT] Démarrage sur {stack_name} (max {max_steps} étapes) · « {} »",
        redstage_core::redact_inline(&goal.chars().take(110).collect::<String>())
    ));

    let mut history: Vec<String> = Vec::new();
    let mut captured_otp: Option<String> = None;
    let mut last_action_sig: Option<String> = None;
    let mut repeat_count: usize = 0;

    for step in 1..=max_steps {
        let _ = ui_tx.send(
            json!({
                "autopilot": {
                    "running": true,
                    "step": step,
                    "maxSteps": max_steps,
                    "status": format!("Étape {step}/{max_steps} · Lecture de l'écran…")
                }
            })
            .to_string(),
        );

        let mut dom_opt: Option<Value> = None;
        for attempt in 0..2 {
            let (tx, rx) = tokio::sync::oneshot::channel();
            *dom_slot.lock().await = Some(tx);
            if auto_cmd_tx.send(r#"{"cmd":"inspect_dom"}"#.into()).is_err() {
                return;
            }
            match tokio::time::timeout(Duration::from_secs(12), rx).await {
                Ok(Ok(d)) => {
                    dom_opt = Some(d);
                    break;
                }
                Ok(Err(_)) => {
                    // Bridge closed gracefully (user stopped Playwright Live).
                    return;
                }
                Err(_) if attempt == 0 => {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                Err(_) => {
                    let _ = ui_tx.send(
                        json!({"autopilot":{"running":false,"error":"Page trop lente ou bloquée pendant la lecture du DOM (réessaie une fois chargée)."}})
                            .to_string(),
                    );
                    return;
                }
            }
        }
        let Some(mut dom) = dom_opt else { return };

        let actor_idx = dom.get("actor").and_then(Value::as_u64).unwrap_or(0) as usize;
        let actor_count = dom.get("actorCount").and_then(Value::as_u64).unwrap_or(1) as usize;
        let page_url = dom
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let is_canvas_or_wasm = dom
            .get("isCanvasOrWasm")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let screenshot_b64 = dom
            .as_object_mut()
            .and_then(|obj| obj.remove("screenshotBase64"))
            .and_then(|v| v.as_str().map(str::to_string));

        let is_admin = actor_idx == 0 && has_admin_slot;
        let allowed_origin = if is_admin && !admin_origin.is_empty() {
            admin_origin.clone()
        } else if !target_origin.is_empty() {
            target_origin.clone()
        } else {
            origin_of(&page_url).unwrap_or_default()
        };

        let page_text_lower = dom
            .get("pageTextSummary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let actor_urls: Vec<String> = dom
            .get("actorUrls")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .enumerate()
                    .map(|(i, v)| format!("Acteur {i}: {}", v.as_str().unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default();

        let actor_role = if is_admin { "admin" } else { "user" };
        let identity = if is_admin {
            all_identities.iter().find(|i| {
                matches!(
                    i.role.to_lowercase().as_str(),
                    "admin" | "superadmin" | "privileged" | "staff"
                )
            })
        } else {
            all_identities
                .iter()
                .filter(|i| {
                    !matches!(
                        i.role.to_lowercase().as_str(),
                        "admin" | "superadmin" | "privileged" | "staff"
                    )
                })
                .nth(actor_idx.saturating_sub(usize::from(has_admin_slot)))
        };
        let has_actor_identity = identity.is_some();

        // Guard 1: If the targeted local port is closed/unreachable, stop immediately with a clear French message!
        if page_text_lower.contains("service inaccessible sur cet acteur") && actor_count <= 1 {
            let msg = "Le service local ciblé ne répond pas (port fermé ou application client non démarrée). Démarre ton serveur local ou sélectionne un port actif dans « URLs & Time-Warp ».";
            let _ = app
                .events
                .send(format!("[AUTOPILOT] Arrêt préventif · {msg}"));
            let _ = ui_tx.send(json!({"autopilot":{"running":false,"error":msg}}).to_string());
            return;
        }

        // Guard 2: NEVER invent fake credentials on an Admin login screen when no admin profile exists!
        let looks_like_login = page_text_lower.contains("connexion")
            || page_text_lower.contains("se connecter")
            || page_text_lower.contains("sign in")
            || page_text_lower.contains("e-mail professionnel")
            || page_text_lower.contains("code otp");
        if is_admin && !has_actor_identity && looks_like_login && actor_count <= 1 {
            let msg = "Aucun compte Admin configuré : ajoute ton profil admin (+ secret TOTP si 3FA) dans Secrets & Clés avant de piloter le Back-Office.";
            let _ = app
                .events
                .send(format!("[AUTOPILOT] Arrêt préventif · {msg}"));
            let _ = ui_tx.send(
                json!({"autopilot":{"running":false,"needsIdentity":true,"error":msg}}).to_string(),
            );
            return;
        }

        let mut placeholders = Vec::new();
        if let Some(id) = identity {
            placeholders.push("{{identifier}}".into());
            placeholders.push("{{label}}".into());
            for k in id.credentials.keys() {
                if k == "totpSecret" || k == "totp" {
                    placeholders.push("{{totp}}".into());
                } else {
                    placeholders.push(format!("{{{{cred.{k}}}}}"));
                }
            }
        }
        if captured_otp.is_some() {
            placeholders.push("{{otp}}".into());
        }

        let net_errs = recent_net_errors.lock().await.clone();

        // Prepare private temp screenshot file if Vision mode is active (Canvas / Compose Wasm / Flutter Web)
        let vision_dir =
            std::env::temp_dir().join(format!("redstage-vision-{}", std::process::id()));
        let mut vision_file: Option<std::path::PathBuf> = None;
        if is_canvas_or_wasm
            && let Some(ref b64) = screenshot_b64
            && let Some(bytes) = decode_base64(b64)
            && std::fs::create_dir_all(&vision_dir).is_ok()
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(&vision_dir, std::fs::Permissions::from_mode(0o700));
            }
            let file_path = vision_dir.join(format!("step-{step}.jpg"));
            if std::fs::write(&file_path, &bytes).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &file_path,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                vision_file = Some(file_path);
            }
        }
        let pilot_mode = if vision_file.is_some() {
            "vision"
        } else {
            "dom"
        };

        let _ = ui_tx.send(
            json!({
                "autopilot": {
                    "running": true,
                    "mode": pilot_mode,
                    "step": step,
                    "maxSteps": max_steps,
                    "status": if vision_file.is_some() {
                        format!("Étape {step}/{max_steps} · Vision IA (Wasm/Canvas)…")
                    } else {
                        format!("Étape {step}/{max_steps} · Décision IA (agy)…")
                    }
                }
            })
            .to_string(),
        );

        let decision_res = redstage_ai::decide_browser_action(
            &app.project,
            &goal,
            actor_role,
            &allowed_origin,
            has_actor_identity,
            &actor_urls,
            project_map_md.as_deref(),
            &dom,
            vision_file.as_deref(),
            &net_errs,
            &history,
            &placeholders,
            has_otp_capture,
            &creds,
        )
        .await;

        // Always delete the temporary screenshot right after agy returns.
        if let Some(ref p) = vision_file {
            let _ = std::fs::remove_file(p);
        }

        let decision = match decision_res {
            Ok(d) => d,
            Err(err) => {
                let msg = redstage_core::redact_inline(&err.to_string());
                let _ = app
                    .events
                    .send(format!("[AUTOPILOT] Erreur IA étape {step} : {msg}"));
                let _ = ui_tx.send(json!({"autopilot":{"running":false,"error":msg}}).to_string());
                return;
            }
        };

        let reason = if decision.reason.is_empty() {
            decision.action.clone()
        } else {
            decision.reason.clone()
        };

        // Loop detection: stop cleanly if AI repeats the exact same action/coordinates on the same page twice.
        let sig = format!(
            "{}|{}|{}|{:?}|{:?}|{:?}|{:?}",
            actor_idx,
            page_url,
            decision.action,
            decision.element_id,
            decision.click_x.map(|v| (v * 100.0).round() as i32),
            decision.click_y.map(|v| (v * 100.0).round() as i32),
            decision.value
        );
        if decision.action != "done" && decision.action != "wait" {
            if last_action_sig.as_deref() == Some(sig.as_str()) {
                repeat_count += 1;
                if repeat_count >= 2 {
                    let msg = format!(
                        "Autopilot arrêté (boucle détectée sur « {reason} » sans changement de page)."
                    );
                    let _ = app.events.send(format!("[AUTOPILOT] {msg}"));
                    let _ = ui_tx.send(
                        json!({"autopilot":{"running":false,"step":step,"maxSteps":max_steps,"status":msg}})
                            .to_string(),
                    );
                    return;
                }
            } else {
                last_action_sig = Some(sig);
                repeat_count = 0;
            }
        }

        let _ = app.events.send(format!(
            "[AUTOPILOT] Étape {step}/{max_steps} ({}) · {reason}",
            decision.action
        ));
        let _ = ui_tx.send(
            json!({
                "autopilot": {
                    "running": true,
                    "step": step,
                    "maxSteps": max_steps,
                    "status": format!("Étape {step}/{max_steps} · {reason}")
                }
            })
            .to_string(),
        );

        let before_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
            - 2;

        match decision.action.as_str() {
            "done" => {
                let _ = ui_tx.send(
                    json!({
                        "autopilot": {
                            "running": false,
                            "done": true,
                            "step": step,
                            "maxSteps": max_steps,
                            "status": format!("Mission terminée : {reason}")
                        }
                    })
                    .to_string(),
                );
                return;
            }
            "fill" => {
                if let Some(el_id) = decision.element_id {
                    let raw_val = decision.value.unwrap_or_default();
                    let mut val = raw_val.clone();
                    let mut masked = false;
                    if let Some(id) = identity {
                        val = val.replace("{{identifier}}", &id.identifier);
                        val = val.replace("{{email}}", &id.identifier);
                        val = val.replace("{{label}}", &id.label);
                        val = val.replace("{{username}}", &id.label);
                        if val.contains("{{totp}}")
                            && let Some(sec) = id
                                .credentials
                                .get("totpSecret")
                                .or_else(|| id.credentials.get("totp"))
                            && let Ok(code) =
                                redstage_swarm::generate_totp(sec, (before_unix + 2).max(0) as u64)
                        {
                            val = val.replace("{{totp}}", &code);
                            masked = true;
                        }
                        for (k, v) in &id.credentials {
                            let tag = format!("{{{{cred.{k}}}}}");
                            if val.contains(&tag) {
                                val = val.replace(&tag, v);
                                masked = true;
                            }
                        }
                    }
                    // If AI asks for {{otp}} and we haven't captured it yet, check recent Docker logs right now!
                    if val.contains("{{otp}}")
                        && captured_otp.is_none()
                        && let Some(otp_cfg) = recipe.as_ref().and_then(|r| r.otp_source.as_ref())
                        && !otp_cfg.docker_container.trim().is_empty()
                    {
                        let ident_match = identity.map(|i| i.identifier.as_str()).unwrap_or("");
                        if let Ok(code) = redstage_docker::wait_for_dev_otp_interactive(
                            &otp_cfg.docker_container,
                            ident_match,
                            &otp_cfg.regex,
                            before_unix - 15,
                            8,
                        )
                        .await
                        {
                            captured_otp = Some(code);
                        }
                    }
                    if let Some(otp) = captured_otp.as_deref()
                        && val.contains("{{otp}}")
                    {
                        val = val.replace("{{otp}}", otp);
                        masked = true;
                    }
                    // NEVER type raw unresolved placeholders like {{otp}}, {{totp}} or {{identifier}} into the browser!
                    if val.contains("{{") && val.contains("}}") {
                        let msg = format!(
                            "Donnée d'authentification manquante ({}) — vérifie le profil `{actor_role}` dans Secrets & Clés.",
                            redstage_core::redact_inline(&val)
                        );
                        let _ = app.events.send(format!("[AUTOPILOT] Bloqué · {msg}"));
                        let _ = ui_tx.send(
                            json!({"autopilot":{"running":false,"needsIdentity":true,"error":msg}})
                                .to_string(),
                        );
                        return;
                    }
                    let cmd = json!({
                        "cmd": "fill_el",
                        "id": el_id,
                        "value": val,
                        "submit": decision.submit,
                        "masked": masked
                    });
                    let _ = auto_cmd_tx.send(cmd.to_string());
                }
            }
            "click" => {
                if let Some(el_id) = decision.element_id {
                    let cmd = json!({
                        "cmd": "click_el",
                        "id": el_id,
                        "label": decision.label.clone().unwrap_or_else(|| reason.clone())
                    });
                    let _ = auto_cmd_tx.send(cmd.to_string());
                }
            }
            "click_xy" => {
                if let (Some(cx), Some(cy)) = (decision.click_x, decision.click_y) {
                    let _ = app.events.send(format!(
                        "[AUTOPILOT-VISION] Clic visuel ({:.2}, {:.2}) · {}",
                        cx,
                        cy,
                        decision.label.as_deref().unwrap_or(&reason)
                    ));
                    let _ = auto_cmd_tx.send(json!({"cmd":"click","x":cx,"y":cy}).to_string());
                }
            }
            "type_text" => {
                let mut val = decision.value.clone().unwrap_or_default();
                let mut masked = false;
                if let Some(id) = identity {
                    val = val.replace("{{identifier}}", &id.identifier);
                    val = val.replace("{{email}}", &id.identifier);
                    val = val.replace("{{label}}", &id.label);
                    val = val.replace("{{username}}", &id.label);
                    for (k, v) in &id.credentials {
                        let tag = format!("{{{{cred.{k}}}}}");
                        if val.contains(&tag) {
                            val = val.replace(&tag, v);
                            masked = true;
                        }
                    }
                }
                if let Some(otp) = captured_otp.as_deref()
                    && val.contains("{{otp}}")
                {
                    val = val.replace("{{otp}}", otp);
                    masked = true;
                }
                if val.contains("{{") && val.contains("}}") {
                    let msg = format!(
                        "Donnée manquante ({}) pour saisie clavier — vérifie `{actor_role}` dans Secrets & Clés.",
                        redstage_core::redact_inline(&val)
                    );
                    let _ = ui_tx.send(
                        json!({"autopilot":{"running":false,"needsIdentity":true,"error":msg}})
                            .to_string(),
                    );
                    return;
                }
                let _ = app.events.send(format!(
                    "[AUTOPILOT-VISION] Saisie clavier ({})",
                    if masked { "***REDACTED***" } else { "texte" }
                ));
                let _ = auto_cmd_tx.send(
                    json!({
                        "cmd": "type",
                        "text": val,
                        "submit": decision.submit,
                        "replace": true,
                        "masked": masked
                    })
                    .to_string(),
                );
            }
            "select" => {
                if let (Some(el_id), Some(val)) = (decision.element_id, decision.value) {
                    let _ = auto_cmd_tx
                        .send(json!({"cmd":"select_el","id":el_id,"value":val}).to_string());
                }
            }
            "scroll" => {
                let dy = decision.scroll_y.unwrap_or(420);
                let _ = auto_cmd_tx.send(json!({"cmd":"scroll","dy":dy}).to_string());
            }
            "goto" => {
                if let Some(u) = decision.url {
                    let dest_origin = origin_of(&u).unwrap_or_default();
                    if !allowed_origin.is_empty() && dest_origin != allowed_origin {
                        let msg = format!(
                            "Origin Lock : navigation bloquée vers {u} (acteur `{actor_role}` confiné à {allowed_origin})."
                        );
                        let _ = app.events.send(format!("[AUTOPILOT] {msg}"));
                        history.push(format!("Step {step}: BLOQUÉ — {msg}"));
                    } else {
                        let _ = auto_cmd_tx.send(json!({"cmd":"goto","url":u}).to_string());
                    }
                }
            }
            "switch_actor" => {
                let idx = decision.actor_index.unwrap_or(0);
                let _ = auto_cmd_tx.send(json!({"cmd":"actor","index":idx}).to_string());
            }
            _ => {}
        }

        if decision.wait_for_otp
            && let Some(otp_cfg) = recipe.as_ref().and_then(|r| r.otp_source.as_ref())
            && !otp_cfg.docker_container.trim().is_empty()
        {
            let ident_match = identity.map(|i| i.identifier.as_str()).unwrap_or("");
            let _ = ui_tx.send(
                json!({
                    "autopilot": {
                        "running": true,
                        "step": step,
                        "maxSteps": max_steps,
                        "status": format!("Étape {step}/{max_steps} · Capture OTP Docker en cours…")
                    }
                })
                .to_string(),
            );
            if let Ok(code) = redstage_docker::wait_for_dev_otp_interactive(
                &otp_cfg.docker_container,
                ident_match,
                &otp_cfg.regex,
                before_unix,
                otp_cfg.timeout_secs,
            )
            .await
            {
                captured_otp = Some(code);
                let _ = app.events.send(
                    "[AUTOPILOT] Code OTP dev capturé automatiquement en mémoire (masqué).".into(),
                );
                history.push(format!("Step {step}: {reason} (OTP capturé)"));
            } else {
                history.push(format!("Step {step}: {reason} (OTP non reçu)"));
            }
        } else {
            history.push(format!("Step {step}: {} -> {reason}", decision.action));
        }

        tokio::time::sleep(Duration::from_millis(1200)).await;
    }

    let msg = format!(
        "Limite d'étapes atteinte ({max_steps}/{max_steps}) — objectif non terminé. Clique « Continuer » pour poursuivre."
    );
    let _ = app.events.send(format!("[AUTOPILOT] {msg}"));
    let _ = ui_tx.send(
        json!({
            "autopilot": {
                "running": false,
                "done": false,
                "incomplete": true,
                "step": max_steps,
                "maxSteps": max_steps,
                "status": msg
            }
        })
        .to_string(),
    );
}
