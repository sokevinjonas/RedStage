mod identities;
mod project_map;
mod studio;
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State, WebSocketUpgrade, ws::Message},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use redstage_core::{Project, Scope, WorkspaceProfile};
use redstage_swarm::PipelineSpec;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio::sync::{Mutex, broadcast};
use tower_http::services::ServeDir;
use utoipa::{OpenApi, ToSchema};
use utoipa_swagger_ui::SwaggerUi;

#[derive(Clone)]
struct App {
    stage: Arc<Mutex<()>>,
    project: Project,
    events: broadcast::Sender<String>,
    task: Arc<Mutex<Option<Active>>>,
    last_pentest: Arc<Mutex<Option<redstage_pentest::LiveAuditReport>>>,
}

#[derive(Deserialize, Serialize, ToSchema)]
struct Pipeline {
    actors: usize,
    node: bool,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct DockerActionRequest {
    stack: String,
    action: String,
    #[serde(default)]
    db_container: Option<String>,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct WorkspaceUpsertRequest {
    id: String,
    name: String,
    root_dir: String,
    compose_project: String,
    #[serde(default)]
    db_container: String,
    #[serde(default)]
    targets: BTreeMap<String, String>,
    #[serde(default)]
    allowlist: Vec<String>,
}

#[derive(Deserialize)]
struct Selection {
    stack: Option<String>,
    root: Option<String>,
}

async fn resolve_root(
    app: &App,
    stack: Option<&str>,
    explicit_root: Option<&str>,
) -> Option<(String, PathBuf)> {
    if let Some(raw) = explicit_root.filter(|s| !s.trim().is_empty()) {
        let p = PathBuf::from(raw.trim());
        if p.is_dir() {
            let label = stack
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "custom".into())
                });
            return Some((label, p));
        }
    }

    if let Some(stack_name) = stack.filter(|s| !s.trim().is_empty()) {
        if let Ok(Some(ws)) = redstage_store::get_workspace(stack_name.to_string()).await {
            let p = PathBuf::from(&ws.root_dir);
            if p.is_dir() {
                return Some((ws.name, p));
            }
        }
        if let Ok(all_ws) = redstage_store::list_workspaces().await
            && let Some(ws) = all_ws.into_iter().find(|w| w.compose_project == stack_name)
        {
            let p = PathBuf::from(&ws.root_dir);
            if p.is_dir() {
                return Some((ws.name, p));
            }
        }
        if let Ok(stacks) = redstage_docker::discover_stacks().await
            && let Some(found) = stacks.into_iter().find(|s| s.project == stack_name)
            && let Some(dir) = found.working_dir
        {
            let p = PathBuf::from(dir);
            if p.is_dir() {
                return Some((stack_name.to_string(), p));
            }
        }
        if stack_name == "ligeo-dev"
            && let Some(env_dir) = std::env::var_os("REDSTAGE_LIGEO_ROOT")
        {
            let p = PathBuf::from(env_dir);
            if p.is_dir() {
                return Some(("ligeo-dev".into(), p));
            }
        }
    }

    if app.project.root_dir.is_dir() {
        return Some((app.project.project.clone(), app.project.root_dir.clone()));
    }
    None
}

#[utoipa::path(
    get,
    path = "/api/project",
    params(("stack" = Option<String>, Query), ("root" = Option<String>, Query)),
    responses((status = 200, body = Object), (status = 404), (status = 500))
)]
async fn project(
    State(app): State<App>,
    Query(selection): Query<Selection>,
) -> Result<Json<Value>, StatusCode> {
    let (name, root) = resolve_root(&app, selection.stack.as_deref(), selection.root.as_deref())
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let root_display = root.to_string_lossy().to_string();
    let key = root.clone();
    let brain = tokio::task::spawn_blocking(move || redstage_brain::scan(&root))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    redstage_store::save_brain(".redstage".into(), key, json!(brain).to_string())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "name": name,
        "rootDir": root_display,
        "brain": brain,
        "maxRps": app.project.scope.max_rps.min(100)
    })))
}

#[utoipa::path(get, path = "/api/docker", responses((status = 200, body = Object), (status = 503)))]
async fn docker() -> Result<Json<Value>, StatusCode> {
    let stacks = redstage_docker::discover_stacks()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let mut map = serde_json::Map::new();
    for s in &stacks {
        map.insert(s.project.clone(), json!(s.containers));
    }
    map.insert("stacks".into(), json!(stacks));
    Ok(Json(Value::Object(map)))
}

#[utoipa::path(
    get,
    path = "/api/docker/logs/{container}",
    params(("container" = String, Path)),
    responses((status = 200, body = Object), (status = 400), (status = 503))
)]
async fn docker_logs(Path(container): Path<String>) -> Result<Json<Value>, StatusCode> {
    let lines = redstage_docker::tail_logs(&container, 80)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(Json(json!({ "container": container, "lines": lines })))
}

#[utoipa::path(
    post,
    path = "/api/docker/action",
    request_body = DockerActionRequest,
    responses((status = 200, body = Object), (status = 400))
)]
async fn docker_action(
    State(app): State<App>,
    Json(req): Json<DockerActionRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let _ = app.events.send(format!(
        "[DOCKER] Action « {} » sur stack {}...",
        req.action, req.stack
    ));
    match redstage_docker::stack_action(&req.stack, &req.action, req.db_container.as_deref()).await
    {
        Ok(message) => {
            let _ = app.events.send(format!("[DOCKER] {message}"));
            Ok(Json(json!({ "ok": true, "message": message })))
        }
        Err(err) => {
            let msg = redstage_core::redact_inline(&err.to_string());
            let _ = app.events.send(format!("[DOCKER] Échec · {msg}"));
            Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": msg })),
            ))
        }
    }
}

#[utoipa::path(get, path = "/api/workspaces", responses((status = 200, body = [Object]), (status = 500)))]
async fn list_workspaces() -> Result<Json<Value>, StatusCode> {
    let list = redstage_store::list_workspaces()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!(list)))
}

#[utoipa::path(
    post,
    path = "/api/workspaces",
    request_body = WorkspaceUpsertRequest,
    responses((status = 200, body = Object), (status = 400), (status = 500))
)]
async fn upsert_workspace(
    State(app): State<App>,
    Json(req): Json<WorkspaceUpsertRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if req.id.trim().is_empty()
        || req.name.trim().is_empty()
        || !PathBuf::from(&req.root_dir).is_dir()
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "error": "Identifiant, nom ou dossier projet introuvable sur le disque." }),
            ),
        ));
    }
    let scope = Scope::local_only(200);
    for target in req.targets.values() {
        if !target.trim().is_empty()
            && let Err(err) = scope.check(target.trim())
        {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("URL refusée par Scope Guard: {err}") })),
            ));
        }
    }
    let profile = WorkspaceProfile {
        id: req.id.trim().to_string(),
        name: req.name.trim().to_string(),
        root_dir: req.root_dir.trim().to_string(),
        compose_project: req.compose_project.trim().to_string(),
        db_container: req.db_container.trim().to_string(),
        targets: req.targets,
        allowlist: req.allowlist,
        updated_at: 0,
    };
    let saved = redstage_store::upsert_workspace(profile)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec de sauvegarde SQLite." })),
            )
        })?;
    let _ = app.events.send(format!(
        "[WORKSPACE] Projet « {} » connecté ({})",
        saved.name, saved.root_dir
    ));
    Ok(Json(json!(saved)))
}

struct Active {
    id: i64,
    trace: redstage_swarm::Trace,
    cli: Arc<Mutex<&'static str>>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    job: tokio::task::JoinHandle<()>,
}

#[utoipa::path(get, path = "/api/runs", responses((status = 200, body = [Object]), (status = 500)))]
async fn history() -> Result<Json<Value>, StatusCode> {
    Ok(Json(json!(
        redstage_store::history()
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    )))
}

#[utoipa::path(
    get,
    path = "/api/runs/{id}",
    params(("id" = i64, Path)),
    responses((status = 200, body = Object), (status = 404), (status = 500))
)]
async fn report(State(app): State<App>, Path(id): Path<i64>) -> Result<Json<Value>, StatusCode> {
    if let Some(text) = redstage_store::report(id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return serde_json::from_str(&text)
            .map(Json)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    if let Some(active) = app
        .task
        .lock()
        .await
        .as_ref()
        .filter(|t| t.id == id && !t.job.is_finished())
    {
        return Ok(Json(json!({
            "operations": active.trace.snapshot().await,
            "cli": *active.cli.lock().await
        })));
    }
    Err(StatusCode::NOT_FOUND)
}

async fn execute(
    app: &App,
    plan: Pipeline,
    trace: redstage_swarm::Trace,
    cli: Arc<Mutex<&'static str>>,
) -> anyhow::Result<redstage_swarm::Summary> {
    if plan.node {
        let version = redstage_swarm::command(&app.project, "node --version").await;
        *cli.lock().await = if version.is_ok() { "success" } else { "failed" };
        let _ = app.events.send(format!("CLI · Node {}", version?));
    }
    redstage_swarm::run_traced(&app.project, plan.actors, app.events.clone(), trace).await
}

#[utoipa::path(
    post,
    path = "/api/run",
    request_body = Pipeline,
    responses((status = 202), (status = 409), (status = 400), (status = 500))
)]
async fn run(State(app): State<App>, Json(plan): Json<Pipeline>) -> StatusCode {
    if !(1..=500).contains(&plan.actors) {
        return StatusCode::BAD_REQUEST;
    }
    let mut task = app.task.lock().await;
    if task
        .as_ref()
        .is_some_and(|active| !active.job.is_finished())
    {
        return StatusCode::CONFLICT;
    }
    let Ok(id) = redstage_store::start_run(plan.actors, plan.node).await else {
        return StatusCode::INTERNAL_SERVER_ERROR;
    };
    let trace = redstage_swarm::Trace::default();
    let cli = Arc::new(Mutex::new(if plan.node { "running" } else { "skipped" }));
    let (cancel, stop) = tokio::sync::oneshot::channel();
    let worker = app.clone();
    let record = trace.clone();
    let step = cli.clone();
    let _ = app.events.send(format!("run.started {id}"));
    let job = tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = stop => None,
            result = execute(&worker, plan, record.clone(), step.clone()) => Some(result),
        };
        let (state, summary, message) = match outcome {
            None => (
                "cancelled",
                None,
                "run.cancelled · Exécution annulée".to_string(),
            ),
            Some(Ok(summary)) => {
                let state = if summary.errors == 0 {
                    "success"
                } else {
                    "failed"
                };
                let message = format!("run.summary {}", json!(summary));
                (state, Some(summary), message)
            }
            Some(Err(_)) => (
                "failed",
                None,
                "run.error · Vérifier la cible locale et la configuration".into(),
            ),
        };
        let cli_state = *step.lock().await;
        let data = json!({
            "mode": "fixture",
            "summary": summary,
            "operations": record.snapshot().await,
            "cli": if cli_state == "running" { state } else { cli_state }
        });
        if redstage_store::finish_run(id, state, data.to_string())
            .await
            .is_err()
        {
            let _ = worker
                .events
                .send("run.error · Échec de sauvegarde SQLite".into());
        } else {
            let _ = worker.events.send(message);
        }
    });
    *task = Some(Active {
        id,
        trace,
        cli,
        cancel: Some(cancel),
        job,
    });
    StatusCode::ACCEPTED
}

#[utoipa::path(
    post,
    path = "/api/pipeline/run",
    params(("stack" = Option<String>, Query)),
    request_body = Object,
    responses((status = 202, body = Object), (status = 400), (status = 409), (status = 500))
)]
async fn run_universal_pipeline(
    State(app): State<App>,
    Query(sel): Query<Selection>,
    Json(mut spec): Json<PipelineSpec>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if spec.steps.is_empty() || spec.steps.len() > 40 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Le pipeline doit contenir entre 1 et 40 étapes." })),
        ));
    }
    let ws = sel
        .stack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app.project.project.clone());
    if spec.workspace_id.is_none() {
        spec.workspace_id = Some(ws.clone());
    }
    identities::inject_fresh_pipeline_tokens(&ws, &mut spec, &app.events).await;
    let mut task = app.task.lock().await;
    if task
        .as_ref()
        .is_some_and(|active| !active.job.is_finished())
    {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({ "error": "Une exécution est déjà en cours." })),
        ));
    }
    let step_count = spec.steps.len();
    let has_cli = spec
        .steps
        .iter()
        .any(|s| matches!(s, redstage_swarm::PipelineStep::Cli { .. }));
    let id = redstage_store::start_run(step_count, has_cli)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Échec d'enregistrement SQLite." })),
            )
        })?;
    let trace = redstage_swarm::Trace::default();
    let cli = Arc::new(Mutex::new(if has_cli { "running" } else { "skipped" }));
    let (cancel, stop) = tokio::sync::oneshot::channel();
    let worker = app.clone();
    let _ = app.events.send(format!("run.started {id}"));
    let job = tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = stop => None,
            result = redstage_swarm::execute_pipeline(&spec, worker.events.clone()) => Some(result),
        };
        let (state, report_json, message) = match outcome {
            None => (
                "cancelled",
                json!({ "mode": "universal", "cli": "cancelled", "operations": [] }),
                "run.cancelled · Pipeline annulé".to_string(),
            ),
            Some(Ok(report)) => {
                let state = if report.ok { "success" } else { "failed" };
                let summary = json!({
                    "actors": report.steps.len(),
                    "errors": report.failed_requests,
                    "requests": report.total_requests,
                    "duration_ms": report.duration_ms,
                    "p50_us": report.p50_us,
                    "p95_us": report.p95_us,
                    "p99_us": report.p99_us,
                });
                let cli_status = if !has_cli {
                    "skipped"
                } else if report
                    .steps
                    .iter()
                    .filter(|s| s.kind == "CLI")
                    .all(|s| s.ok)
                {
                    "success"
                } else {
                    "failed"
                };
                let msg = format!("run.summary {}", summary);
                let data = json!({
                    "mode": "universal",
                    "cli": cli_status,
                    "summary": summary,
                    "pipeline": report,
                    "operations": report.operations,
                });
                (state, data, msg)
            }
            Some(Err(err)) => {
                let err_msg = redstage_core::redact_inline(&err.to_string());
                (
                    "failed",
                    json!({ "mode": "universal", "cli": "failed", "error": err_msg, "operations": [] }),
                    format!("run.error · {err_msg}"),
                )
            }
        };
        if redstage_store::finish_run(id, state, report_json.to_string())
            .await
            .is_err()
        {
            let _ = worker
                .events
                .send("run.error · Échec de sauvegarde SQLite".into());
        } else {
            let _ = worker.events.send(message);
        }
    });
    *task = Some(Active {
        id,
        trace,
        cli,
        cancel: Some(cancel),
        job,
    });
    Ok((StatusCode::ACCEPTED, Json(json!({ "id": id }))))
}

#[utoipa::path(post, path = "/api/cancel", responses((status = 204)))]
async fn cancel(State(app): State<App>) -> StatusCode {
    let mut task = app.task.lock().await;
    if let Some(mut active) = task.take() {
        if let Some(cancel) = active.cancel.take() {
            let _ = cancel.send(());
        }
        let _ = active.job.await;
    }
    StatusCode::NO_CONTENT
}

#[utoipa::path(get, path = "/ws/events", responses((status = 101)))]
async fn events(State(app): State<App>, ws: WebSocketUpgrade) -> Response {
    let mut rx = app.events.subscribe();
    ws.on_upgrade(move |mut socket| async move {
        loop {
            tokio::select! {
                event = rx.recv() => {
                    let text = match event {
                        Ok(text) => text,
                        Err(broadcast::error::RecvError::Lagged(n)) => format!("{n} événements perdus"),
                        Err(_) => break
                    };
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                },
                message = socket.recv() => {
                    if !matches!(message, Some(Ok(Message::Ping(_) | Message::Pong(_)))) {
                        break;
                    }
                }
            }
        }
    })
}

fn studio_port() -> u16 {
    std::env::var("REDSTAGE_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|p| *p >= 1024)
        .unwrap_or(4100)
}

async fn local(req: Request, next: Next) -> Response {
    let port = studio_port();
    let allowed_ip = format!("127.0.0.1:{port}");
    let allowed_name = format!("localhost:{port}");
    let host = req
        .headers()
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let origin = req.headers().get("origin");
    if (host != allowed_ip && host != allowed_name)
        || (origin.is_some() || req.method() == "POST" || req.uri().path().starts_with("/ws/"))
            && origin.and_then(|h| h.to_str().ok()) != Some(format!("http://{host}").as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

#[derive(OpenApi)]
#[openapi(
    paths(
        project,
        docker,
        docker_logs,
        docker_action,
        studio::timewarp,
        list_workspaces,
        upsert_workspace,
        run,
        run_universal_pipeline,
        cancel,
        events,
        history,
        report,
        studio::plan,
        studio::ai_suggest,
        studio::ai_compile,
        studio::ai_diagnose,
        studio::secrets_status,
        studio::secrets_update,
        studio::secrets_test_ai,
        identities::list,
        identities::upsert,
        identities::provision,
        identities::authenticate,
        identities::purge,
        identities::detect_recipe,
        identities::save_recipe,
        project_map::get_map,
        project_map::put_map,
        project_map::delete_map,
        studio::audit,
        studio::pentest_run,
        studio::pentest_export,
        studio::stage,
        studio::generate_script
    ),
    components(schemas(
        Pipeline,
        DockerActionRequest,
        WorkspaceUpsertRequest,
        studio::TimeWarpRequest,
        studio::AiSuggestRequest,
        studio::AiCompileRequest,
        studio::AiDiagnoseRequest,
        studio::GenerateScriptRequest,
        studio::SecretsUpdateRequest,
        studio::TestAiRequest,
        identities::IdentityUpsertRequest,
        identities::IdentityProvisionRequest,
        identities::IdentityAuthRequest,
        identities::IdentityPurgeRequest,
        identities::DetectAuthRecipeRequest,
        project_map::ProjectMapUpsertRequest,
        studio::Mission
    ))
)]
struct Api;

pub async fn serve(config: Project) -> anyhow::Result<()> {
    let port = studio_port();
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    redstage_store::recover_runs().await?;
    let app = App {
        stage: Default::default(),
        project: config,
        events: broadcast::channel(512).0,
        task: Default::default(),
        last_pentest: Default::default(),
    };
    let sender = app.events.clone();
    tokio::spawn(async move {
        if let Ok(stacks) = redstage_docker::discover_stacks().await {
            for stack in stacks {
                for item in stack.containers {
                    if item.state.eq_ignore_ascii_case("running") {
                        tokio::spawn(redstage_docker::watch(item.name, sender.clone()));
                    }
                }
            }
        }
    });
    let router = Router::new()
        .route("/api/plan", post(studio::plan))
        .route("/api/ai/suggest", post(studio::ai_suggest))
        .route("/api/ai/compile", post(studio::ai_compile))
        .route("/api/ai/diagnose", post(studio::ai_diagnose))
        .route("/api/secrets", post(studio::secrets_update))
        .route("/api/secrets/status", get(studio::secrets_status))
        .route("/api/secrets/test-ai", post(studio::secrets_test_ai))
        .route("/api/identities", get(identities::list))
        .route("/api/identities/upsert", post(identities::upsert))
        .route("/api/identities/provision", post(identities::provision))
        .route("/api/identities/auth", post(identities::authenticate))
        .route("/api/identities/purge", post(identities::purge))
        .route("/api/auth-recipe/detect", post(identities::detect_recipe))
        .route("/api/auth-recipe/save", post(identities::save_recipe))
        .route(
            "/api/project-map",
            get(project_map::get_map)
                .put(project_map::put_map)
                .delete(project_map::delete_map),
        )
        .route("/api/audit/{format}", get(studio::audit))
        .route("/api/pentest/run", post(studio::pentest_run))
        .route("/api/pentest/export/{format}", get(studio::pentest_export))
        .route("/api/stage/generate-script", post(studio::generate_script))
        .route("/ws/stage", get(studio::stage))
        .route("/api/project", get(project))
        .route("/api/docker", get(docker))
        .route("/api/docker/logs/{container}", get(docker_logs))
        .route("/api/docker/action", post(docker_action))
        .route("/api/docker/timewarp", post(studio::timewarp))
        .route(
            "/api/workspaces",
            get(list_workspaces).post(upsert_workspace),
        )
        .route("/api/runs", get(history))
        .route("/api/runs/{id}", get(report))
        .route("/api/run", post(run))
        .route("/api/pipeline/run", post(run_universal_pipeline))
        .route("/api/cancel", post(cancel))
        .route("/ws/events", get(events))
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", Api::openapi()))
        .fallback_service(ServeDir::new("web/dist"))
        .layer(middleware::from_fn(local))
        .with_state(app);
    println!("RedStage http://{addr}");
    axum::serve(listener, router).await?;
    Ok(())
}
