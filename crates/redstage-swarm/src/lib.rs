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

struct Session {
    id: String,
    cookie: String,
}
struct Engine {
    client: Client,
    clock: Mutex<Interval>,
    slots: Semaphore,
    latencies: Mutex<Vec<u128>>,
}
impl Engine {
    async fn measure<T>(&self, request: impl Future<Output = Result<T>>) -> Result<T> {
        let _permit = self.slots.acquire().await?;
        self.clock.lock().await.tick().await;
        let start = Instant::now();
        let result = timeout(Duration::from_secs(5), request).await;
        self.latencies
            .lock()
            .await
            .push(start.elapsed().as_micros());
        result?
    }
    async fn login(&self) -> Result<Session> {
        let response = self
            .client
            .post(format!("{API}/session"))
            .send()
            .await?
            .error_for_status()?;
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
        Ok(Session { id, cookie })
    }
    async fn verify(&self, session: Session) -> Result<()> {
        self.measure(async {
            let body: Value = self
                .client
                .post(format!("{API}/graphql"))
                .header("Cookie", &session.cookie)
                .json(&json!({"query":"{ me { id } }"}))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            ensure!(
                body["data"]["me"]["id"] == session.id,
                "Identité GraphQL incorrecte"
            );
            Ok(())
        })
        .await?;
        self.measure(async {
            let mut request = WS.into_client_request()?;
            request
                .headers_mut()
                .insert("Cookie", session.cookie.parse()?);
            let (mut socket, _) = connect_async(request).await?;
            let message = socket.next().await.context("WS fermé")??;
            ensure!(message.to_text()? == session.id, "Identité WS incorrecte");
            Ok(())
        })
        .await
    }
}

pub async fn run(project: &Project, actors: usize, events: Sender<String>) -> Result<Summary> {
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
        client: Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .pool_max_idle_per_host(16)
            .timeout(Duration::from_secs(4))
            .build()?,
        clock: Mutex::new(clock),
        slots: Semaphore::new(32),
        latencies: Mutex::new(vec![]),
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
        .map(|_| engine.measure(engine.login()))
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
    let mut times = engine.latencies.into_inner();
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
