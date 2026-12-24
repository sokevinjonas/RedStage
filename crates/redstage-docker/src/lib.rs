use anyhow::Result;
use bollard::{
    Docker,
    query_parameters::{ListContainersOptionsBuilder, LogsOptionsBuilder, StatsOptionsBuilder},
};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
pub struct Container {
    pub name: String,
    pub status: String,
    pub ports: Vec<u16>,
    pub memory: Option<u64>,
    pub cpu: Option<f64>,
}

pub async fn inspect(project: &str) -> Result<Vec<Container>> {
    let docker = Docker::connect_with_local_defaults()?;
    let opts = ListContainersOptionsBuilder::default()
        .all(true)
        .filters(&HashMap::from([(
            "label",
            vec![format!("com.docker.compose.project={project}")],
        )]))
        .build();
    let list = docker.list_containers(Some(opts)).await?;
    let mut result: Vec<_> = stream::iter(list)
        .map(|item| {
            let docker = docker.clone();
            async move {
                let id = item.id.unwrap_or_default();
                let options = StatsOptionsBuilder::default().stream(false).build();
                let stats = docker
                    .stats(&id, Some(options))
                    .next()
                    .await
                    .and_then(Result::ok);
                let cpu = stats.as_ref().and_then(|s| {
                    let now = s.cpu_stats.as_ref()?;
                    let before = s.precpu_stats.as_ref()?;
                    let system = now
                        .system_cpu_usage?
                        .checked_sub(before.system_cpu_usage?)?;
                    let delta = now
                        .cpu_usage
                        .as_ref()?
                        .total_usage?
                        .checked_sub(before.cpu_usage.as_ref()?.total_usage?)?;
                    (system > 0)
                        .then_some(100.0 * delta as f64 * now.online_cpus? as f64 / system as f64)
                });
                Container {
                    name: item
                        .names
                        .unwrap_or_default()
                        .first()
                        .map(|s| s.trim_start_matches('/').to_string())
                        .unwrap_or_default(),
                    status: item.status.unwrap_or_default(),
                    ports: item
                        .ports
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|p| p.public_port)
                        .collect(),
                    memory: stats.and_then(|s| s.memory_stats?.usage),
                    cpu,
                }
            }
        })
        .buffer_unordered(8)
        .collect()
        .await;
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

pub async fn watch(name: String, events: tokio::sync::broadcast::Sender<String>) -> Result<()> {
    let docker = Docker::connect_with_local_defaults()?;
    let options = LogsOptionsBuilder::default()
        .follow(true)
        .stdout(true)
        .stderr(true)
        .tail("10")
        .build();
    let mut logs = docker.logs(&name, Some(options));
    while let Some(line) = logs.next().await {
        let text = line?.to_string().to_lowercase();
        let category = if text.contains("otp") {
            "OTP masqué"
        } else if text.contains("500") {
            "HTTP 500 possible"
        } else if text.contains("sql") || text.contains("error:") {
            "Erreur SQL possible"
        } else {
            continue;
        };
        let _ = events.send(format!("{name} · {category}"));
    }
    Ok(())
}

/// Only the disposable Compose fixture can be modified.
pub async fn fixture_action(project: &redstage_core::Project, action: &str) -> Result<()> {
    use anyhow::ensure;
    use tokio::{
        process::Command,
        time::{Duration, timeout},
    };
    ensure!(
        project.project == "redstage-local" && project.cli.allowlist.iter().any(|s| s == action),
        "Action non autorisée"
    );
    let directory = project.root_dir.canonicalize()?;
    ensure!(
        directory == std::path::Path::new("fixtures/local").canonicalize()?,
        "Dossier de test requis"
    );
    let args: &[&str] = match action {
        "start" => &["start"],
        "restart" => &["restart"],
        "snapshot" => &[
            "exec",
            "-T",
            "--user",
            "postgres",
            "postgres",
            "pg_dump",
            "-U",
            "postgres",
            "-Fc",
            "-f",
            "/tmp/redstage.dump",
            "postgres",
        ],
        "restore" => &[
            "exec",
            "-T",
            "--user",
            "postgres",
            "postgres",
            "pg_restore",
            "-U",
            "postgres",
            "--single-transaction",
            "--clean",
            "--if-exists",
            "-d",
            "postgres",
            "/tmp/redstage.dump",
        ],
        "purge" => &[
            "exec",
            "-T",
            "--user",
            "postgres",
            "postgres",
            "rm",
            "-f",
            "/tmp/redstage.dump",
        ],
        _ => anyhow::bail!("Action inconnue"),
    };
    let result = timeout(
        Duration::from_millis(project.cli.timeout_ms.min(60000)),
        Command::new("docker")
            .args([
                "--host",
                "unix:///var/run/docker.sock",
                "compose",
                "-p",
                "redstage-local",
                "-f",
                "compose.yaml",
            ])
            .args(args)
            .current_dir(directory)
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(result.status.success(), "Échec de l’action Docker {action}");
    Ok(())
}
