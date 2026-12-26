use anyhow::{Context, Result, bail, ensure};
use bollard::{
    Docker,
    query_parameters::{
        InspectContainerOptionsBuilder, ListContainersOptionsBuilder, LogsOptionsBuilder,
        StatsOptionsBuilder,
    },
};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::AsyncWriteExt,
    process::Command,
    time::{Duration, timeout},
};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub name: String,
    pub service: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub healthy: bool,
    pub ports: Vec<u16>,
    pub memory: Option<u64>,
    pub cpu: Option<f64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DockerStack {
    pub project: String,
    pub working_dir: Option<String>,
    pub config_files: Vec<String>,
    pub db_container: Option<String>,
    pub has_snapshot: bool,
    pub snapshot_bytes: Option<u64>,
    pub healthy_count: usize,
    pub running_count: usize,
    pub containers: Vec<Container>,
}

fn snapshot_path(project: &str) -> Result<PathBuf> {
    ensure!(
        !project.is_empty()
            && project
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
        "Nom de stack Docker invalide"
    );
    Ok(PathBuf::from(".redstage/snapshots").join(format!("{project}.dump")))
}

async fn map_container(docker: Docker, item: bollard::models::ContainerSummary) -> Container {
    let id = item.id.clone().unwrap_or_default();
    let state = item
        .state
        .as_ref()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let running = state.eq_ignore_ascii_case("running");
    let stats = if running {
        let options = StatsOptionsBuilder::default().stream(false).build();
        docker
            .stats(&id, Some(options))
            .next()
            .await
            .and_then(Result::ok)
    } else {
        None
    };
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
        (system > 0).then_some(100.0 * delta as f64 * now.online_cpus? as f64 / system as f64)
    });
    let status = item.status.unwrap_or_default();
    let labels = item.labels.unwrap_or_default();
    let mut ports: Vec<u16> = item
        .ports
        .unwrap_or_default()
        .iter()
        .filter_map(|p| p.public_port)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    Container {
        name: item
            .names
            .unwrap_or_default()
            .first()
            .map(|s| s.trim_start_matches('/').to_string())
            .unwrap_or_default(),
        service: labels
            .get("com.docker.compose.service")
            .cloned()
            .unwrap_or_default(),
        image: item.image.unwrap_or_default(),
        state,
        healthy: status.contains("(healthy)"),
        status,
        ports,
        memory: stats.and_then(|s| s.memory_stats?.usage),
        cpu,
    }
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
        .map(|item| map_container(docker.clone(), item))
        .buffer_unordered(8)
        .collect()
        .await;
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

/// Auto-discover all Docker Compose stacks (and standalone containers) present on the local daemon.
pub async fn discover_stacks() -> Result<Vec<DockerStack>> {
    let docker = Docker::connect_with_local_defaults()?;
    let opts = ListContainersOptionsBuilder::default().all(true).build();
    let list = docker.list_containers(Some(opts)).await?;

    let mut meta: BTreeMap<String, (Option<String>, Vec<String>)> = BTreeMap::new();
    let mut grouped: BTreeMap<String, Vec<bollard::models::ContainerSummary>> = BTreeMap::new();

    for item in list {
        let project = item
            .labels
            .as_ref()
            .and_then(|l| l.get("com.docker.compose.project"))
            .cloned()
            .unwrap_or_else(|| "standalone".into());
        let entry = meta.entry(project.clone()).or_insert((None, Vec::new()));
        if entry.0.is_none() {
            entry.0 = item
                .labels
                .as_ref()
                .and_then(|l| l.get("com.docker.compose.project.working_dir"))
                .cloned();
        }
        if entry.1.is_empty()
            && let Some(files) = item
                .labels
                .as_ref()
                .and_then(|l| l.get("com.docker.compose.project.config_files"))
        {
            entry.1 = files
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        grouped.entry(project).or_default().push(item);
    }

    let mut stacks = Vec::new();
    for (project, items) in grouped {
        let mut containers: Vec<_> = stream::iter(items)
            .map(|item| map_container(docker.clone(), item))
            .buffer_unordered(8)
            .collect()
            .await;
        containers.sort_by(|a, b| a.name.cmp(&b.name));

        let db_container = containers
            .iter()
            .find(|c| {
                c.image.to_lowercase().contains("postgres")
                    || c.service.to_lowercase().contains("postgres")
                    || c.name.to_lowercase().contains("postgres")
            })
            .map(|c| c.name.clone());
        let healthy_count = containers.iter().filter(|c| c.healthy).count();
        let running_count = containers
            .iter()
            .filter(|c| c.state.eq_ignore_ascii_case("running"))
            .count();
        let (has_snapshot, snapshot_bytes) = snapshot_path(&project)
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| (true, Some(m.len())))
            .unwrap_or((false, None));
        let (working_dir, config_files) = meta.remove(&project).unwrap_or((None, Vec::new()));

        stacks.push(DockerStack {
            project,
            working_dir,
            config_files,
            db_container,
            has_snapshot,
            snapshot_bytes,
            healthy_count,
            running_count,
            containers,
        });
    }
    Ok(stacks)
}

pub async fn tail_logs(container: &str, lines: usize) -> Result<Vec<String>> {
    ensure!(
        !container.is_empty()
            && container
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
        "Nom de conteneur invalide"
    );
    let docker = Docker::connect_with_local_defaults()?;
    let options = LogsOptionsBuilder::default()
        .stdout(true)
        .stderr(true)
        .tail(&lines.clamp(1, 200).to_string())
        .build();
    let mut stream = docker.logs(container, Some(options));
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let line = chunk?.to_string();
        let trimmed = line.trim_end();
        if !trimmed.is_empty() {
            out.push(redstage_core::redact_inline(trimmed));
        }
    }
    Ok(out)
}

/// Captures a dev OTP or verification code directly in memory from a local Docker container's logs.
/// NEVER broadcasts or persists the raw log line or extracted code.
pub async fn wait_for_dev_otp(
    container: &str,
    identifier: &str,
    pattern: &str,
    since_unix: i64,
    timeout_secs: u64,
) -> Result<String> {
    wait_for_dev_otp_inner(
        container,
        identifier,
        pattern,
        since_unix,
        timeout_secs,
        false,
    )
    .await
}

/// Interactive single-actor OTP capture: prefers exact `identifier` match, and if no exact match
/// appears within 3 seconds while a valid OTP log line DID arrive after `since_unix`, falls back
/// to the most recent OTP line (prevents timeouts when Vision typing slightly altered an email).
/// NEVER used for parallel multi-bot waves where strict exact matching is mandatory.
pub async fn wait_for_dev_otp_interactive(
    container: &str,
    identifier: &str,
    pattern: &str,
    since_unix: i64,
    timeout_secs: u64,
) -> Result<String> {
    wait_for_dev_otp_inner(
        container,
        identifier,
        pattern,
        since_unix,
        timeout_secs,
        true,
    )
    .await
}

async fn wait_for_dev_otp_inner(
    container: &str,
    identifier: &str,
    pattern: &str,
    since_unix: i64,
    timeout_secs: u64,
    allow_recent_fallback: bool,
) -> Result<String> {
    ensure!(
        !container.is_empty()
            && container
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
        "Nom de conteneur Docker invalide pour capture OTP"
    );
    let re = regex::Regex::new(pattern).context("Regex OTP invalide dans la recette Auth")?;
    let ident_lower = identifier.trim().to_lowercase();
    let docker = Docker::connect_with_local_defaults()?;
    let options = LogsOptionsBuilder::default()
        .stdout(true)
        .stderr(true)
        .follow(true)
        .since(since_unix.max(0) as i32)
        .build();
    let mut stream = docker.logs(container, Some(options));
    let deadline = Duration::from_secs(timeout_secs.clamp(3, 45));
    let mut fallback_code: Option<String> = None;
    let fallback_wait = Duration::from_secs(3);
    let start = tokio::time::Instant::now();

    let found = timeout(deadline, async move {
        while let Some(chunk) = stream.next().await {
            let Ok(msg) = chunk else {
                continue;
            };
            let clean = redstage_core::strip_ansi(&msg.to_string());
            let lower = clean.to_lowercase();
            let Some(cap) = re.captures(&clean) else {
                continue;
            };
            let Some(m) = cap.get(1) else {
                continue;
            };
            let code = m.as_str().trim().to_string();
            if code.is_empty() {
                continue;
            }
            if ident_lower.is_empty() || lower.contains(&ident_lower) {
                return Some(code);
            }
            if allow_recent_fallback {
                fallback_code = Some(code);
                if start.elapsed() >= fallback_wait {
                    return fallback_code;
                }
            }
        }
        if allow_recent_fallback {
            fallback_code
        } else {
            None
        }
    })
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "Aucun code OTP détecté dans les logs du conteneur `{container}` sous {} s",
            deadline.as_secs()
        )
    })?;

    found.ok_or_else(|| {
        anyhow::anyhow!("Flux de logs du conteneur `{container}` interrompu avant réception OTP")
    })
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
        let raw = line?.to_string();
        let text = raw.to_lowercase();
        if text.contains("[system]")
            || text.contains("database system is ready")
            || text.contains("postgresql init process")
        {
            continue;
        }
        let category = if text.contains("otp") {
            "OTP dev détecté (masqué)".to_string()
        } else if text.contains("500") || text.contains("exceptionshandler") {
            format!(
                "Erreur serveur possible · {}",
                redstage_core::redact_inline(raw.trim())
                    .chars()
                    .take(140)
                    .collect::<String>()
            )
        } else if text.contains("queryfailederror")
            || text.contains("syntax error")
            || text.contains("sqlstate")
            || text.contains("error:")
            || text.contains("fatal:")
        {
            format!(
                "Erreur SQL/runtime · {}",
                redstage_core::redact_inline(raw.trim())
                    .chars()
                    .take(140)
                    .collect::<String>()
            )
        } else {
            continue;
        };
        let _ = events.send(format!("[DOCKER] {name} · {category}"));
    }
    Ok(())
}

async fn resolve_postgres_env(container: &str) -> Result<(String, String)> {
    let docker = Docker::connect_with_local_defaults()?;
    let info = docker
        .inspect_container(
            container,
            Some(InspectContainerOptionsBuilder::default().build()),
        )
        .await?;
    let envs = info.config.and_then(|c| c.env).unwrap_or_default();
    let mut user = "postgres".to_string();
    let mut db = "postgres".to_string();
    for kv in envs {
        if let Some(val) = kv.strip_prefix("POSTGRES_USER=")
            && !val.is_empty()
        {
            user = val.to_string();
        } else if let Some(val) = kv.strip_prefix("POSTGRES_DB=")
            && !val.is_empty()
        {
            db = val.to_string();
        }
    }
    Ok((user, db))
}

/// Safe Docker Compose & Postgres Snapshot/Restore/Purge actions on any discovered local dev stack.
pub async fn stack_action(
    project: &str,
    action: &str,
    db_container_override: Option<&str>,
) -> Result<String> {
    let stacks = discover_stacks().await?;
    let stack = stacks
        .into_iter()
        .find(|s| s.project == project)
        .context("Stack Docker introuvable")?;

    match action {
        "start" | "restart" => {
            let working_dir = stack
                .working_dir
                .as_deref()
                .context("Répertoire Compose introuvable pour cette stack")?;
            let mut cmd = Command::new("docker");
            cmd.args([
                "--host",
                "unix:///var/run/docker.sock",
                "compose",
                "-p",
                project,
            ]);
            for file in &stack.config_files {
                cmd.args(["-f", file]);
            }
            cmd.arg(action).current_dir(working_dir).kill_on_drop(true);
            let output = timeout(Duration::from_secs(60), cmd.output()).await??;
            ensure!(
                output.status.success(),
                "Échec docker compose {action}: {}",
                redstage_core::redact_inline(&String::from_utf8_lossy(&output.stderr))
            );
            Ok(format!("Stack {project} : {action} terminé"))
        }
        "snapshot" => {
            let db_container = db_container_override
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or(stack.db_container)
                .context("Aucun conteneur PostgreSQL détecté dans cette stack")?;
            let (pg_user, pg_db) = resolve_postgres_env(&db_container).await?;
            let dump_file = snapshot_path(project)?;
            if let Some(parent) = dump_file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let output = timeout(
                Duration::from_secs(60),
                Command::new("docker")
                    .args([
                        "--host",
                        "unix:///var/run/docker.sock",
                        "exec",
                        "-i",
                        &db_container,
                        "pg_dump",
                        "-U",
                        &pg_user,
                        "-Fc",
                        &pg_db,
                    ])
                    .kill_on_drop(true)
                    .output(),
            )
            .await??;
            ensure!(
                output.status.success(),
                "Échec pg_dump sur {db_container}: {}",
                redstage_core::redact_inline(&String::from_utf8_lossy(&output.stderr))
            );
            tokio::fs::write(&dump_file, &output.stdout).await?;
            Ok(format!(
                "Snapshot {project} créé ({} Ko) depuis {db_container}/{pg_db}",
                output.stdout.len() / 1024
            ))
        }
        "restore" => {
            let db_container = db_container_override
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or(stack.db_container)
                .context("Aucun conteneur PostgreSQL détecté dans cette stack")?;
            let dump_file = snapshot_path(project)?;
            ensure!(dump_file.is_file(), "Aucun snapshot trouvé pour {project}");
            let bytes = tokio::fs::read(&dump_file).await?;
            let (pg_user, pg_db) = resolve_postgres_env(&db_container).await?;
            let mut child = Command::new("docker")
                .args([
                    "--host",
                    "unix:///var/run/docker.sock",
                    "exec",
                    "-i",
                    &db_container,
                    "pg_restore",
                    "-U",
                    &pg_user,
                    "--single-transaction",
                    "--clean",
                    "--if-exists",
                    "-d",
                    &pg_db,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(&bytes).await?;
                drop(stdin);
            }
            let output = timeout(Duration::from_secs(60), child.wait_with_output()).await??;
            ensure!(
                output.status.success(),
                "Échec pg_restore sur {db_container}: {}",
                redstage_core::redact_inline(&String::from_utf8_lossy(&output.stderr))
            );
            Ok(format!(
                "Snapshot {project} restauré dans {db_container}/{pg_db}"
            ))
        }
        "purge" => {
            let dump_file = snapshot_path(project)?;
            if dump_file.is_file() {
                tokio::fs::remove_file(&dump_file).await?;
                Ok(format!("Snapshot {project} purgé"))
            } else {
                Ok(format!("Aucun snapshot à purger pour {project}"))
            }
        }
        _ => bail!("Action Docker inconnue: {action}"),
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TimeWarpUpdate {
    pub table: String,
    pub column: String,
    pub rows: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TimeWarpResult {
    pub project: String,
    pub db_container: String,
    pub days_shifted: i32,
    pub has_snapshot: bool,
    pub total_rows: i64,
    pub updates: Vec<TimeWarpUpdate>,
}

/// Shift scheduling timestamps backward by `days` in a local Docker Postgres DB so future events arrive sooner.
pub async fn timewarp_postgres(
    project: &str,
    days: i32,
    db_container_override: Option<&str>,
) -> Result<TimeWarpResult> {
    ensure!(
        (-30..=30).contains(&days) && days != 0,
        "Décalage Time-Warp invalide (-30 à +30 jours, non nul)"
    );
    let stacks = discover_stacks().await?;
    let stack = stacks
        .into_iter()
        .find(|s| s.project == project)
        .context("Stack Docker introuvable")?;
    let db_container = db_container_override
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(stack.db_container)
        .context("Aucun conteneur PostgreSQL détecté dans cette stack")?;
    let (pg_user, pg_db) = resolve_postgres_env(&db_container).await?;

    let sql = format!(
        r#"
DO $$
DECLARE
  r RECORD;
  n BIGINT;
BEGIN
  CREATE TEMP TABLE IF NOT EXISTS _rs_tw(tbl text, col text, cnt bigint);
  TRUNCATE _rs_tw;
  FOR r IN
    SELECT table_name, column_name
    FROM information_schema.columns
    WHERE table_schema = 'public'
      AND data_type IN ('timestamp without time zone', 'timestamp with time zone')
      AND table_name NOT IN ('migrations', 'admin_audit_logs', 'user_sessions', 'otp_codes')
      AND lower(column_name) IN (
        'registration_start_at','registration_end_at','start_at','end_at',
        'starts_at','ends_at','scheduled_at','deadline_at','expires_at',
        'registrationstartat','registrationendat','startat','endat'
      )
  LOOP
    EXECUTE format(
      'UPDATE %I SET %I = %I - make_interval(days => %s) WHERE %I IS NOT NULL',
      r.table_name, r.column_name, r.column_name, {days}, r.column_name
    );
    GET DIAGNOSTICS n = ROW_COUNT;
    IF n > 0 THEN
      INSERT INTO _rs_tw VALUES (r.table_name, r.column_name, n);
    END IF;
  END LOOP;
END $$;
SELECT tbl || '|' || col || '|' || cnt FROM _rs_tw ORDER BY tbl, col;
"#
    );

    let mut child = Command::new("docker")
        .args([
            "--host",
            "unix:///var/run/docker.sock",
            "exec",
            "-i",
            &db_container,
            "psql",
            "-U",
            &pg_user,
            "-d",
            &pg_db,
            "-t",
            "-A",
            "-v",
            "ON_ERROR_STOP=1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(sql.as_bytes()).await?;
        drop(stdin);
    }
    let output = timeout(Duration::from_secs(30), child.wait_with_output()).await??;
    ensure!(
        output.status.success(),
        "Échec Time-Warp Postgres: {}",
        redstage_core::redact_inline(&String::from_utf8_lossy(&output.stderr))
    );
    let mut updates = Vec::new();
    let mut total_rows = 0i64;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let parts: Vec<&str> = line.trim().split('|').collect();
        if parts.len() == 3
            && let Ok(cnt) = parts[2].parse::<i64>()
        {
            total_rows += cnt;
            updates.push(TimeWarpUpdate {
                table: parts[0].to_string(),
                column: parts[1].to_string(),
                rows: cnt,
            });
        }
    }
    Ok(TimeWarpResult {
        project: project.to_string(),
        db_container,
        days_shifted: days,
        has_snapshot: stack.has_snapshot,
        total_rows,
        updates,
    })
}

/// Only the disposable Compose fixture can be modified via `redstage fixture`.
pub async fn fixture_action(project: &redstage_core::Project, action: &str) -> Result<()> {
    ensure!(
        project.project == "redstage-local" && project.cli.allowlist.iter().any(|s| s == action),
        "Action non autorisée"
    );
    let directory = project.root_dir.canonicalize()?;
    ensure!(
        directory == Path::new("fixtures/local").canonicalize()?,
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
        _ => bail!("Action inconnue"),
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
