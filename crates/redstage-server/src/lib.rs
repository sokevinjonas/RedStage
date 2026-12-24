mod studio;
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State, WebSocketUpgrade, ws::Message},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use redstage_core::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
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
}
#[derive(Deserialize, Serialize, ToSchema)]
struct Pipeline {
    actors: usize,
    node: bool,
}

#[derive(Deserialize)]
struct Selection {
    stack: Option<String>,
}
#[utoipa::path(get,path="/api/project",params(("stack"=Option<String>,Query)),responses((status=200,body=Object),(status=404),(status=500)))]
async fn project(
    State(app): State<App>,
    Query(selection): Query<Selection>,
) -> Result<Json<Value>, StatusCode> {
    let (name, root) = match selection.stack.as_deref() {
        Some("ligeo-dev") => (
            "ligeo-dev",
            std::env::var_os("REDSTAGE_LIGEO_ROOT")
                .ok_or(StatusCode::NOT_FOUND)?
                .into(),
        ),
        _ => (app.project.project.as_str(), app.project.root_dir.clone()),
    };
    let key = root.clone();
    let brain = tokio::task::spawn_blocking(move || redstage_brain::scan(&root))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    redstage_store::save_brain(".redstage".into(), key, json!(brain).to_string())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        json!({"name":name,"brain":brain,"maxRps":app.project.scope.max_rps.min(40)}),
    ))
}

#[utoipa::path(get,path="/api/docker",responses((status=200,body=Object),(status=503)))]
async fn docker() -> Result<Json<Value>, StatusCode> {
    let (local, ligeo) = tokio::try_join!(
        redstage_docker::inspect("redstage-local"),
        redstage_docker::inspect("ligeo-dev")
    )
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(json!({"redstage-local":local,"ligeo-dev":ligeo})))
}

struct Active {
    id: i64,
    trace: redstage_swarm::Trace,
    cli: Arc<Mutex<&'static str>>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    job: tokio::task::JoinHandle<()>,
}
#[utoipa::path(get,path="/api/runs",responses((status=200,body=[Object]),(status=500)))]
async fn history() -> Result<Json<Value>, StatusCode> {
    Ok(Json(json!(
        redstage_store::history()
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    )))
}
#[utoipa::path(get,path="/api/runs/{id}",params(("id"=i64,Path)),responses((status=200,body=Object),(status=404),(status=500)))]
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
        return Ok(Json(
            json!({"operations":active.trace.snapshot().await,"cli":*active.cli.lock().await}),
        ));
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
#[utoipa::path(post,path="/api/run",request_body=Pipeline,responses((status=202),(status=409),(status=400),(status=500)))]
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
            "summary":summary,
            "operations":record.snapshot().await,
            "cli":if cli_state=="running"{state}else{cli_state}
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
#[utoipa::path(post,path="/api/cancel",responses((status=204)))]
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
#[utoipa::path(get,path="/ws/events",responses((status=101)))]
async fn events(State(app): State<App>, ws: WebSocketUpgrade) -> Response {
    let mut rx = app.events.subscribe();
    ws.on_upgrade(move|mut socket|async move{
loop{
tokio::select!{
event=rx.recv()=>{
let text=match event{
Ok(text)=>text,
Err(broadcast::error::RecvError::Lagged(n))=>format!("{n} événements perdus"),
Err(_)=>break
};
if socket.send(Message::Text(text.into())).await.is_err(){break}
},
message=socket.recv()=>if !matches!(message,Some(Ok(Message::Ping(_)|Message::Pong(_)))){break}
}
}
})
}

async fn local(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let origin = req.headers().get("origin");
    if !matches!(host, "127.0.0.1:4100" | "localhost:4100")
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
        run,
        cancel,
        events,
        history,
        report,
        studio::plan,
        studio::audit,
        studio::stage
    ),
    components(schemas(Pipeline, studio::Mission))
)]
struct Api;
pub async fn serve(config: Project) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4100").await?;
    redstage_store::recover_runs().await?;
    let app = App {
        stage: Default::default(),
        project: config,
        events: broadcast::channel(256).0,
        task: Default::default(),
    };
    for stack in ["redstage-local", "ligeo-dev"] {
        let sender = app.events.clone();
        tokio::spawn(async move {
            if let Ok(containers) = redstage_docker::inspect(stack).await {
                for item in containers {
                    tokio::spawn(redstage_docker::watch(item.name, sender.clone()));
                }
            }
        });
    }
    let router = Router::new()
        .route("/api/plan", post(studio::plan))
        .route("/api/audit/{format}", get(studio::audit))
        .route("/ws/stage", get(studio::stage))
        .route("/api/project", get(project))
        .route("/api/docker", get(docker))
        .route("/api/runs", get(history))
        .route("/api/runs/{id}", get(report))
        .route("/api/run", post(run))
        .route("/api/cancel", post(cancel))
        .route("/ws/events", get(events))
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", Api::openapi()))
        .fallback_service(ServeDir::new("web/dist"))
        .layer(middleware::from_fn(local))
        .with_state(app);
    println!("RedStage http://127.0.0.1:4100");
    axum::serve(listener, router).await?;
    Ok(())
}
