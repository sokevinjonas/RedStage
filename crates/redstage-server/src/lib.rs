use axum::{
    Json, Router,
    extract::{Query, Request, State, WebSocketUpgrade, ws::Message},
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
    project: Project,
    events: broadcast::Sender<String>,
    task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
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

async fn execute(app: &App, plan: Pipeline) -> anyhow::Result<String> {
    if plan.node {
        let version = redstage_swarm::command(&app.project, "node --version").await?;
        let _ = app.events.send(format!("CLI · Node {version}"));
    }
    let result = redstage_swarm::run(&app.project, plan.actors, app.events.clone()).await?;
    Ok(serde_json::to_string(&result)?)
}

#[utoipa::path(post,path="/api/run",request_body=Pipeline,responses((status=202),(status=409),(status=400)))]
async fn run(State(app): State<App>, Json(plan): Json<Pipeline>) -> StatusCode {
    if !(1..=500).contains(&plan.actors) {
        return StatusCode::BAD_REQUEST;
    }
    let mut task = app.task.lock().await;
    if task.as_ref().is_some_and(|job| !job.is_finished()) {
        return StatusCode::CONFLICT;
    }
    let worker = app.clone();
    *task = Some(tokio::spawn(async move {
        let message = match execute(&worker, plan).await {
            Ok(summary) => format!("run.summary {summary}"),
            Err(_) => "run.error · Vérifier la cible locale et la configuration".into(),
        };
        let _ = worker.events.send(message);
    }));
    StatusCode::ACCEPTED
}
#[utoipa::path(post,path="/api/cancel",responses((status=204)))]
async fn cancel(State(app): State<App>) -> StatusCode {
    let mut task = app.task.lock().await;
    if let Some(job) = task.take() {
        job.abort();
        if job.await.is_err() {
            let _ = app.events.send("run.cancelled · Exécution annulée".into());
        }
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
    paths(project, docker, run, cancel, events),
    components(schemas(Pipeline))
)]
struct Api;
pub async fn serve(config: Project) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4100").await?;
    let app = App {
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
        .route("/api/project", get(project))
        .route("/api/docker", get(docker))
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
