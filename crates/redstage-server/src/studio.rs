use super::*;
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Deserialize, ToSchema)]
pub struct Mission {
    prompt: String,
    provider: String,
}

#[utoipa::path(post,path="/api/plan",request_body=Mission,responses((status=200,body=Object),(status=422)))]
pub async fn plan(
    State(app): State<App>,
    Json(request): Json<Mission>,
) -> Result<Json<Value>, StatusCode> {
    let plan = redstage_ai::compile(&app.project, &request.provider, &request.prompt)
        .await
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let _ = app.events.send(format!(
        "Plan validé · {} sessions · {} héros",
        plan.actors, plan.heroes
    ));
    Ok(Json(json!(plan)))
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

#[derive(Deserialize)]
pub struct Options {
    heroes: u8,
    days: u8,
}

#[utoipa::path(get,path="/ws/stage",params(("heroes"=u8,Query),("days"=u8,Query)),responses((status=101),(status=400),(status=409)))]
pub async fn stage(
    State(app): State<App>,
    Query(options): Query<Options>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    if !(2..=5).contains(&options.heroes)
        || options.days > 30
        || !app.project.cli.allowlist.iter().any(|s| s == "stage")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let guard = app
        .stage
        .clone()
        .try_lock_owned()
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(ws
        .max_message_size(128)
        .on_upgrade(move |mut socket| async move {
            let _guard = guard;
            let outcome = tokio::time::timeout(
                Duration::from_secs(300),
                bridge(&mut socket, options, app.events.clone()),
            )
            .await;
            if !matches!(outcome, Ok(Ok(()))) {
                let _ = app
                    .events
                    .send("Stage · Déconnexion ou arrêt du worker".into());
                let _ = socket
                    .send(Message::Text(
                        r#"{"error":"Stage indisponible ou délai dépassé"}"#.into(),
                    ))
                    .await;
            }
        }))
}

async fn bridge(
    socket: &mut axum::extract::ws::WebSocket,
    options: Options,
    events: broadcast::Sender<String>,
) -> anyhow::Result<()> {
    let mut child = tokio::process::Command::new("node")
        .args([
            "--experimental-strip-types",
            "workers/playwright-sim/stage.ts",
            &options.heroes.to_string(),
            &options.days.to_string(),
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
                let event:Value = serde_json::from_str(&line)?;
                if let Some(text) = event["log"].as_str() {
                    let _ = events.send(format!("Stage · {}",redstage_core::redact(text)));
                }
                done = event["done"] == true;
                if done {
                    let _ = events.send("Stage · Fin du parcours navigateur".into());
                }
                if socket.send(Message::Text(line.into())).await.is_err() || done { break }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(cmd))) if matches!(cmd.as_str(),
                        "pause"|"step"|"resume"|"day"|"stop"|"actor 0"|"actor 1"|"actor 2"|"actor 3"|"actor 4"
                    ) => {
                        input.write_all(format!("{cmd}\n").as_bytes()).await?;
                        let _ = events.send(format!("Stage · {cmd}"));
                    }
                    Some(Ok(Message::Ping(_)|Message::Pong(_))) => continue,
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
