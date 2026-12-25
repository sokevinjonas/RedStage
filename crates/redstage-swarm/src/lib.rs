pub mod auth;
pub mod pipeline;
pub use auth::{
    decode_jwt_exp, ensure_fresh_identity, execute_auth_flow, generate_totp,
    run_auth_steps_on_identity, virtual_ip_for_identifier,
};
pub use pipeline::{
    PipelineOperation, PipelineReport, PipelineSpec, PipelineStep, StepOutcome, execute_pipeline,
};

use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, stream};
use redstage_core::Project;
use reqwest::{Client, redirect::Policy};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, Semaphore, broadcast::Sender},
    time::{Interval, MissedTickBehavior, interval, timeout},
};
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

const API: &str = "http://127.0.0.1:44100";
const WS: &str = "ws://127.0.0.1:44100";
#[derive(Serialize)]
pub struct Summary {
    pub actors: usize,
    pub errors: usize,
    pub duration_ms: u128,
    pub requests: usize,
    pub p50_us: u128,
    pub p95_us: u128,
    pub p99_us: u128,
}

// Only fixed protocol labels and numeric metadata can leave the actor.
#[derive(Serialize, Clone)]
pub struct Operation {
    pub at_ms: u128,
    pub step: &'static str,
    pub actor: usize,
    pub us: u128,
    pub ok: bool,
    pub status: Option<u16>,
}

#[derive(Default, Clone)]
pub struct Trace(std::sync::Arc<Mutex<Vec<Operation>>>);
impl Trace {
    pub async fn snapshot(&self) -> Vec<Operation> {
        self.0.lock().await.clone()
    }
}

struct Session {
    actor: usize,
    id: String,
    cookie: String,
}
struct Engine {
    events: Sender<String>,
    client: Client,
    clock: Mutex<Interval>,
    slots: Semaphore,
    trace: Trace,
}
impl Engine {
    async fn measure<T>(
        &self,
        step: &'static str,
        actor: usize,
        request: impl Future<Output = Result<(T, u16)>>,
    ) -> Result<T> {
        let _permit = self.slots.acquire().await?;
        self.clock.lock().await.tick().await;
        let start = Instant::now();
        let result = timeout(Duration::from_secs(5), request).await;
        let status = match &result {
            Ok(Ok((_, status))) => Some(*status),
            Ok(Err(error)) => error
                .downcast_ref::<reqwest::Error>()
                .and_then(|e| e.status())
                .map(|s| s.as_u16()),
            Err(_) => None,
        };
        let op = Operation {
            at_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis(),
            step,
            actor,
            us: start.elapsed().as_micros(),
            ok: matches!(result, Ok(Ok(_))),
            status,
        };
        let _ = self.events.send(format!(
            "{step} · acteur {actor} · {} · {} µs · {}",
            status
                .map(|n| n.to_string())
                .unwrap_or_else(|| "sans statut".into()),
            op.us,
            if op.ok { "OK" } else { "échec" }
        ));
        self.trace.0.lock().await.push(op);
        Ok(result??.0)
    }
    async fn login(&self, actor: usize) -> Result<(Session, u16)> {
        let response = self
            .client
            .post(format!("{API}/session"))
            .send()
            .await?
            .error_for_status()?;
        let status = response.status().as_u16();
        let cookie = response
            .headers()
            .get("set-cookie")
            .context("cookie absent")?
            .to_str()?
            .split(';')
            .next()
            .context("session absente")?
            .to_string();
        let body: Value = response.json().await?;
        let id = body["id"].as_str().context("identité absente")?.to_string();
        Ok((Session { actor, id, cookie }, status))
    }
    async fn verify(&self, session: Session) -> Result<()> {
        self.measure("GraphQL", session.actor, async {
            let response = self
                .client
                .post(format!("{API}/graphql"))
                .header("Cookie", &session.cookie)
                .json(&json!({"query":"{ me { id } }"}))
                .send()
                .await?
                .error_for_status()?;
            let status = response.status().as_u16();
            let body: Value = response.json().await?;
            ensure!(
                body["data"]["me"]["id"] == session.id,
                "Identité GraphQL incorrecte"
            );
            Ok(((), status))
        })
        .await?;
        self.measure("WS", session.actor, async {
            let mut request = WS.into_client_request()?;
            request
                .headers_mut()
                .insert("Cookie", session.cookie.parse()?);
            let (mut socket, response) = connect_async(request).await?;
            let message = socket.next().await.context("WS fermé")??;
            ensure!(message.to_text()? == session.id, "Identité WS incorrecte");
            Ok(((), response.status().as_u16()))
        })
        .await
    }
}

pub async fn run(project: &Project, actors: usize, events: Sender<String>) -> Result<Summary> {
    run_traced(project, actors, events, Trace::default()).await
}
pub async fn run_traced(
    project: &Project,
    actors: usize,
    events: Sender<String>,
    trace: Trace,
) -> Result<Summary> {
    ensure!((1..=500).contains(&actors), "1 à 500 sessions");
    for (key, url) in [("api", API), ("ws", WS)] {
        project.scope.check(url)?;
        ensure!(
            project.targets.get(key).is_some_and(|v| v == url),
            "Cible de démonstration requise"
        );
    }
    let mut clock = interval(Duration::from_secs_f64(
        1.0 / project.scope.max_rps.min(40) as f64,
    ));
    clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let engine = Engine {
        events: events.clone(),
        client: Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .pool_max_idle_per_host(16)
            .timeout(Duration::from_secs(4))
            .build()?,
        clock: Mutex::new(clock),
        slots: Semaphore::new(32),
        trace,
    };
    let health: Value = engine
        .client
        .get(format!("{API}/health"))
        .send()
        .await?
        .json()
        .await?;
    ensure!(
        health["fixture"] == "redstage-local",
        "Cible de test absente"
    );
    let start = Instant::now();
    let _ = events.send(format!("REST · ouverture de {actors} sessions"));
    let sessions: Vec<_> = stream::iter(0..actors)
        .map(|i| engine.measure("REST", i + 1, engine.login(i + 1)))
        .buffer_unordered(actors)
        .filter_map(|r| async { r.ok() })
        .collect()
        .await;
    let unique: HashSet<_> = sessions.iter().map(|s| &s.id).collect();
    ensure!(unique.len() == sessions.len(), "Identités dupliquées");
    let _ = events.send(format!(
        "GraphQL + WS · vérification de {} identités",
        sessions.len()
    ));
    let results: Vec<_> = stream::iter(sessions)
        .map(|s| engine.verify(s))
        .buffer_unordered(actors)
        .collect()
        .await;
    let errors = actors - results.iter().filter(|r| r.is_ok()).count();
    let mut times: Vec<_> = engine.trace.0.lock().await.iter().map(|op| op.us).collect();
    times.sort_unstable();
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    Ok(Summary {
        actors,
        errors,
        requests: times.len(),
        duration_ms: start.elapsed().as_millis(),
        p50_us: percentile(50),
        p95_us: percentile(95),
        p99_us: percentile(99),
    })
}

pub async fn command(project: &Project, line: &str) -> Result<String> {
    ensure!(
        line == "node --version" && project.cli.allowlist.iter().any(|item| item == line),
        "Commande refusée"
    );
    let output = timeout(
        Duration::from_millis(project.cli.timeout_ms.min(5000)),
        tokio::process::Command::new("node")
            .arg("--version")
            .env_remove("NODE_OPTIONS")
            .current_dir(project.root_dir.canonicalize()?)
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(output.status.success(), "Échec de Node");
    Ok(redstage_core::redact(
        String::from_utf8(output.stdout)?.trim(),
    ))
}

#[tokio::test]
async fn refuse_other_commands() {
    let project = Project::parse(include_str!("../../../fixtures/local/redstage.yaml")).unwrap();
    assert!(command(&project, "node --version extra").await.is_err());
}
