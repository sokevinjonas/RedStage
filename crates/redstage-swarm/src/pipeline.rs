use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, stream};
use redstage_core::{Scope, redact_inline};
use reqwest::{Client, Method, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{Barrier, Mutex, Semaphore, broadcast::Sender},
    time::{Interval, MissedTickBehavior, interval, timeout},
};

static NONCE: AtomicU64 = AtomicU64::new(1);

fn next_uuid_like() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = NONCE.fetch_add(1, Ordering::Relaxed);
    format!(
        "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
        (ts & 0xffff_ffff) as u32,
        ((ts >> 32) & 0xffff) as u16,
        ((ts >> 48) & 0x0fff) as u16,
        (seq & 0x0fff) as u16,
        (ts.wrapping_mul(6364136223846793005)
            .wrapping_add(seq as u128)
            & 0xffff_ffff_ffff) as u64
    )
}

fn interpolate(template: &str, vars: &BTreeMap<String, String>, actor: Option<usize>) -> String {
    let mut out = template.to_string();
    while let Some(pos) = out.find("{{randUuid}}") {
        out.replace_range(pos..pos + "{{randUuid}}".len(), &next_uuid_like());
    }
    if let Some(a) = actor {
        out = out.replace("{{actor}}", &a.to_string());
    }
    for (k, v) in vars {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

fn percentile_us(times: &mut [u128], p: usize) -> u128 {
    if times.is_empty() {
        return 0;
    }
    times.sort_unstable();
    let idx = (times.len() * p).div_ceil(100).saturating_sub(1);
    times[idx.min(times.len() - 1)]
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSpec {
    pub name: String,
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default = "default_rps")]
    pub max_rps: u32,
    #[serde(default)]
    pub root_dir: Option<String>,
    #[serde(default)]
    pub allowlist: Vec<String>,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    pub steps: Vec<PipelineStep>,
}

fn default_rps() -> u32 {
    60
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PipelineStep {
    Http {
        name: String,
        method: String,
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        body: Option<String>,
        #[serde(default, alias = "expect_status")]
        expect_status: Option<u16>,
        #[serde(default)]
        extract: BTreeMap<String, String>,
        #[serde(default, alias = "assert_contains")]
        assert_contains: Option<String>,
        #[serde(default, alias = "assert_not_contains")]
        assert_not_contains: Option<String>,
    },
    Graphql {
        name: String,
        url: String,
        query: String,
        #[serde(default)]
        variables: Option<Value>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        extract: BTreeMap<String, String>,
        #[serde(default = "default_true", alias = "assert_no_errors")]
        assert_no_errors: bool,
    },
    Race {
        name: String,
        parallel: usize,
        method: String,
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        body: Option<String>,
        #[serde(default, alias = "expect_max_succeeded")]
        expect_max_succeeded: Option<usize>,
    },
    Swarm {
        name: String,
        actors: usize,
        #[serde(default = "default_concurrency")]
        concurrency: usize,
        method: String,
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        body: Option<String>,
    },
    Cli {
        name: String,
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default = "default_cli_timeout", alias = "timeout_ms")]
        timeout_ms: u64,
        #[serde(default, alias = "expect_exit_code")]
        expect_exit_code: i32,
    },
    /// Universal autonomous Bot Wave: provisions & authenticates N bots using the workspace's
    /// SQLite `AuthRecipe`, persists sessions, and runs optional authenticated `postAuthSteps` per bot.
    #[serde(alias = "bot_wave")]
    BotWave {
        name: String,
        #[serde(default, alias = "workspace_id")]
        workspace_id: Option<String>,
        #[serde(default = "default_bot_role")]
        role: String,
        count: usize,
        #[serde(default = "default_bot_concurrency")]
        concurrency: usize,
        #[serde(default = "default_bot_prefix")]
        prefix: String,
        #[serde(default, alias = "post_auth_steps")]
        post_auth_steps: Vec<redstage_core::AuthStep>,
    },
}

fn default_bot_role() -> String {
    "user".into()
}
fn default_bot_concurrency() -> usize {
    4
}
fn default_bot_prefix() -> String {
    "sim".into()
}

fn default_true() -> bool {
    true
}
fn default_concurrency() -> usize {
    16
}
fn default_cli_timeout() -> u64 {
    30_000
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StepOutcome {
    pub index: usize,
    pub kind: String,
    pub name: String,
    pub ok: bool,
    pub duration_ms: u128,
    pub status: Option<u16>,
    pub detail: String,
    pub assertions: Vec<String>,
    pub p50_us: Option<u128>,
    pub p95_us: Option<u128>,
    pub p99_us: Option<u128>,
    pub release_skew_us: Option<u128>,
    pub succeeded: Option<usize>,
    pub rejected: Option<usize>,
    pub stdout_preview: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PipelineOperation {
    pub at_ms: u128,
    pub step: String,
    pub actor: usize,
    pub us: u128,
    pub ok: bool,
    pub status: Option<u16>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PipelineReport {
    pub name: String,
    pub ok: bool,
    pub duration_ms: u128,
    pub total_requests: usize,
    pub failed_requests: usize,
    pub p50_us: u128,
    pub p95_us: u128,
    pub p99_us: u128,
    pub extracted_vars: BTreeMap<String, String>,
    pub steps: Vec<StepOutcome>,
    pub operations: Vec<PipelineOperation>,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn check_cli_allowed(allowlist: &[String], program: &str, args: &[String]) -> Result<()> {
    ensure!(
        !program.is_empty()
            && !program.contains('/')
            && !program.contains('\\')
            && !program.contains("..")
            && program
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
        "Binaire CLI refusé: {program}"
    );
    ensure!(
        !matches!(program, "sh" | "bash" | "zsh" | "dash" | "fish"),
        "Interpréteur shell direct interdit — déclarer le binaire cible"
    );
    let full = if args.is_empty() {
        program.to_string()
    } else {
        format!("{program} {}", args.join(" "))
    };
    let allowed = allowlist.iter().any(|rule| {
        let trimmed = rule.trim();
        !trimmed.is_empty()
            && (trimmed == program || full == trimmed || full.starts_with(&format!("{trimmed} ")))
    });
    ensure!(allowed, "Commande absente de l'allowlist: {program}");
    Ok(())
}

fn extract_json_vars(
    body: &str,
    extract: &BTreeMap<String, String>,
    vars: &mut BTreeMap<String, String>,
) -> Vec<String> {
    let mut notes = Vec::new();
    if extract.is_empty() {
        return notes;
    }
    let Ok(json) = serde_json::from_str::<Value>(body) else {
        notes.push("Extraction ignorée: réponse non JSON".into());
        return notes;
    };
    for (var_name, pointer) in extract {
        if let Some(val) = json.pointer(pointer) {
            let text = match val {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            vars.insert(var_name.clone(), text);
            notes.push(format!("Variable {{{{{var_name}}}}} extraite ({pointer})"));
        } else {
            notes.push(format!("Variable {{{{{var_name}}}}} absente ({pointer})"));
        }
    }
    notes
}

fn response_has_graphql_errors(body: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(body).ok()?;
    let errors = parsed.get("errors")?.as_array()?;
    if errors.is_empty() {
        return None;
    }
    let first = errors[0]
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("Erreur GraphQL");
    Some(redact_inline(first))
}

async fn send_single_http(
    client: &Client,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
) -> Result<(u16, String, u128)> {
    let parsed_method = Method::from_bytes(method.to_uppercase().as_bytes())
        .with_context(|| format!("Méthode HTTP invalide: {method}"))?;
    let mut req = client.request(parsed_method, url);
    let mut has_content_type = false;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(payload) = body {
        if !has_content_type {
            req = req.header("content-type", "application/json");
        }
        req = req.body(payload.to_string());
    }
    let start = Instant::now();
    let res = timeout(Duration::from_secs(10), req.send()).await??;
    let status = res.status().as_u16();
    let text = timeout(Duration::from_secs(10), res.text()).await??;
    Ok((status, text, start.elapsed().as_micros()))
}

pub async fn execute_pipeline(
    spec: &PipelineSpec,
    events: Sender<String>,
) -> Result<PipelineReport> {
    ensure!(
        !spec.steps.is_empty(),
        "Le pipeline doit contenir au moins une étape"
    );
    ensure!(spec.steps.len() <= 40, "Maximum 40 étapes par pipeline");
    let scope = Scope::local_only(spec.max_rps.clamp(1, 500));
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .pool_max_idle_per_host(32)
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut vars = spec.variables.clone();
    let mut step_outcomes = Vec::with_capacity(spec.steps.len());
    let mut all_ops: Vec<PipelineOperation> = Vec::new();
    let mut all_times: Vec<u128> = Vec::new();
    let mut failed_requests = 0usize;
    let run_start = Instant::now();

    let _ = events.send(format!(
        "[PIPELINE] Démarrage « {} » ({} étapes · max {} req/s)",
        spec.name,
        spec.steps.len(),
        scope.max_rps
    ));

    for (idx, step) in spec.steps.iter().enumerate() {
        let step_num = idx + 1;
        let step_start = Instant::now();

        match step {
            PipelineStep::Http {
                name,
                method,
                url,
                headers,
                body,
                expect_status,
                extract,
                assert_contains,
                assert_not_contains,
            } => {
                let target = interpolate(url, &vars, None);
                if let Err(err) = scope.check(&target) {
                    failed_requests += 1;
                    let _ = events.send(format!("[HTTP] #{step_num} {name} · REFUSÉ ({err})"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: "HTTP".into(),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: err.to_string(),
                        assertions: vec![format!("Scope Guard: {err}")],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: None,
                        rejected: None,
                        stdout_preview: None,
                    });
                    continue;
                }
                let resolved_headers: BTreeMap<String, String> = headers
                    .iter()
                    .map(|(k, v)| (k.clone(), interpolate(v, &vars, None)))
                    .collect();
                let resolved_body = body.as_deref().map(|b| interpolate(b, &vars, None));

                match send_single_http(
                    &client,
                    method,
                    &target,
                    &resolved_headers,
                    resolved_body.as_deref(),
                )
                .await
                {
                    Ok((status, text, us)) => {
                        let mut assertions = Vec::new();
                        let mut ok = true;
                        if let Some(want) = expect_status {
                            let matched = status == *want;
                            ok &= matched;
                            assertions.push(format!(
                                "status == {want} → {} ({status})",
                                if matched { "PASS" } else { "FAIL" }
                            ));
                        } else if status >= 400 {
                            ok = false;
                            assertions.push(format!("HTTP {status} >= 400 → FAIL"));
                        }
                        if let Some(needle) = assert_contains {
                            let found = text.contains(needle.as_str());
                            ok &= found;
                            assertions.push(format!(
                                "contains({needle}) → {}",
                                if found { "PASS" } else { "FAIL" }
                            ));
                        }
                        if let Some(forbidden) = assert_not_contains {
                            let clean = !text.contains(forbidden.as_str());
                            ok &= clean;
                            assertions.push(format!(
                                "not_contains({forbidden}) → {}",
                                if clean { "PASS" } else { "FAIL" }
                            ));
                        }
                        assertions.extend(extract_json_vars(&text, extract, &mut vars));
                        all_times.push(us);
                        if !ok {
                            failed_requests += 1;
                        }
                        all_ops.push(PipelineOperation {
                            at_ms: now_ms(),
                            step: "HTTP".into(),
                            actor: 1,
                            us,
                            ok,
                            status: Some(status),
                        });
                        let preview = redact_inline(&text).chars().take(240).collect::<String>();
                        let _ = events.send(format!(
                            "[HTTP] #{step_num} {name} · {method} {target} · {status} · {:.2} ms · {}",
                            us as f64 / 1000.0,
                            if ok { "PASS" } else { "FAIL" }
                        ));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "HTTP".into(),
                            name: name.clone(),
                            ok,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: Some(status),
                            detail: format!("{method} {target} → HTTP {status}"),
                            assertions,
                            p50_us: Some(us),
                            p95_us: Some(us),
                            p99_us: Some(us),
                            release_skew_us: None,
                            succeeded: Some(usize::from(ok)),
                            rejected: Some(usize::from(!ok)),
                            stdout_preview: Some(preview),
                        });
                    }
                    Err(err) => {
                        failed_requests += 1;
                        let msg = redact_inline(&err.to_string());
                        let _ = events.send(format!("[HTTP] #{step_num} {name} · ERREUR · {msg}"));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "HTTP".into(),
                            name: name.clone(),
                            ok: false,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: None,
                            detail: msg,
                            assertions: vec!["Connexion HTTP échouée".into()],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(0),
                            rejected: Some(1),
                            stdout_preview: None,
                        });
                    }
                }
            }

            PipelineStep::Graphql {
                name,
                url,
                query,
                variables,
                headers,
                extract,
                assert_no_errors,
            } => {
                let target = interpolate(url, &vars, None);
                if let Err(err) = scope.check(&target) {
                    failed_requests += 1;
                    let _ = events.send(format!("[GQL] #{step_num} {name} · REFUSÉ ({err})"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: "GraphQL".into(),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: err.to_string(),
                        assertions: vec![format!("Scope Guard: {err}")],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: None,
                        rejected: None,
                        stdout_preview: None,
                    });
                    continue;
                }
                let resolved_headers: BTreeMap<String, String> = headers
                    .iter()
                    .map(|(k, v)| (k.clone(), interpolate(v, &vars, None)))
                    .collect();
                let payload_val = serde_json::json!({
                    "query": interpolate(query, &vars, None),
                    "variables": variables.as_ref().map(|v| {
                        let raw = interpolate(&v.to_string(), &vars, None);
                        serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| v.clone())
                    })
                });
                let payload_str = payload_val.to_string();

                match send_single_http(
                    &client,
                    "POST",
                    &target,
                    &resolved_headers,
                    Some(&payload_str),
                )
                .await
                {
                    Ok((status, text, us)) => {
                        let gql_err = response_has_graphql_errors(&text);
                        let mut assertions = Vec::new();
                        let mut ok = status < 400;
                        assertions.push(format!(
                            "HTTP {status} → {}",
                            if status < 400 { "PASS" } else { "FAIL" }
                        ));
                        if *assert_no_errors {
                            if let Some(ref err_msg) = gql_err {
                                ok = false;
                                assertions.push(format!("GraphQL errors == 0 → FAIL ({err_msg})"));
                            } else {
                                assertions.push("GraphQL errors == 0 → PASS".into());
                            }
                        }
                        assertions.extend(extract_json_vars(&text, extract, &mut vars));
                        all_times.push(us);
                        if !ok {
                            failed_requests += 1;
                        }
                        all_ops.push(PipelineOperation {
                            at_ms: now_ms(),
                            step: "GraphQL".into(),
                            actor: 1,
                            us,
                            ok,
                            status: Some(status),
                        });
                        let preview = redact_inline(&text).chars().take(240).collect::<String>();
                        let _ = events.send(format!(
                            "[GQL] #{step_num} {name} · HTTP {status} · {:.2} ms · {}",
                            us as f64 / 1000.0,
                            if ok { "PASS" } else { "FAIL" }
                        ));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "GraphQL".into(),
                            name: name.clone(),
                            ok,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: Some(status),
                            detail: format!("POST {target} → HTTP {status}"),
                            assertions,
                            p50_us: Some(us),
                            p95_us: Some(us),
                            p99_us: Some(us),
                            release_skew_us: None,
                            succeeded: Some(usize::from(ok)),
                            rejected: Some(usize::from(!ok)),
                            stdout_preview: Some(preview),
                        });
                    }
                    Err(err) => {
                        failed_requests += 1;
                        let msg = redact_inline(&err.to_string());
                        let _ = events.send(format!("[GQL] #{step_num} {name} · ERREUR · {msg}"));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "GraphQL".into(),
                            name: name.clone(),
                            ok: false,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: None,
                            detail: msg,
                            assertions: vec!["Requête GraphQL échouée".into()],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(0),
                            rejected: Some(1),
                            stdout_preview: None,
                        });
                    }
                }
            }

            PipelineStep::Race {
                name,
                parallel,
                method,
                url,
                headers,
                body,
                expect_max_succeeded,
            } => {
                let count = (*parallel).clamp(2, 100);
                let target = interpolate(url, &vars, None);
                if let Err(err) = scope.check(&target) {
                    failed_requests += count;
                    let _ = events.send(format!("[RACE] #{step_num} {name} · REFUSÉ ({err})"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: format!("RACE ×{count}"),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: err.to_string(),
                        assertions: vec![format!("Scope Guard: {err}")],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: Some(0),
                        rejected: Some(count),
                        stdout_preview: None,
                    });
                    continue;
                }
                let _ = events.send(format!(
                    "[RACE] #{step_num} {name} · Barrière synchronisée de {count} appels simultanés vers {target}..."
                ));
                let barrier = Arc::new(Barrier::new(count));
                let t0 = Instant::now();
                let mut handles = Vec::with_capacity(count);
                for i in 1..=count {
                    let client = client.clone();
                    let barrier = barrier.clone();
                    let method = method.clone();
                    let req_url = interpolate(url, &vars, Some(i));
                    let req_headers: BTreeMap<String, String> = headers
                        .iter()
                        .map(|(k, v)| (k.clone(), interpolate(v, &vars, Some(i))))
                        .collect();
                    let req_body = body.as_deref().map(|b| interpolate(b, &vars, Some(i)));
                    handles.push(tokio::spawn(async move {
                        barrier.wait().await;
                        let release_us = t0.elapsed().as_micros();
                        let res = send_single_http(
                            &client,
                            &method,
                            &req_url,
                            &req_headers,
                            req_body.as_deref(),
                        )
                        .await;
                        (i, release_us, res)
                    }));
                }

                let mut releases = Vec::with_capacity(count);
                let mut latencies = Vec::with_capacity(count);
                let mut succeeded = 0usize;
                let mut rejected = 0usize;
                let mut sample_err = None;

                for handle in handles {
                    if let Ok((actor_id, release_us, res)) = handle.await {
                        releases.push(release_us);
                        match res {
                            Ok((status, text, us)) => {
                                let gql_err = response_has_graphql_errors(&text);
                                let call_ok = status < 400 && gql_err.is_none();
                                if call_ok {
                                    succeeded += 1;
                                } else {
                                    rejected += 1;
                                    if sample_err.is_none() {
                                        sample_err =
                                            gql_err.or_else(|| Some(format!("HTTP {status}")));
                                    }
                                }
                                latencies.push(us);
                                all_times.push(us);
                                all_ops.push(PipelineOperation {
                                    at_ms: now_ms(),
                                    step: format!("RACE×{count}"),
                                    actor: actor_id,
                                    us,
                                    ok: call_ok,
                                    status: Some(status),
                                });
                            }
                            Err(err) => {
                                rejected += 1;
                                if sample_err.is_none() {
                                    sample_err = Some(redact_inline(&err.to_string()));
                                }
                                all_ops.push(PipelineOperation {
                                    at_ms: now_ms(),
                                    step: format!("RACE×{count}"),
                                    actor: actor_id,
                                    us: 0,
                                    ok: false,
                                    status: None,
                                });
                            }
                        }
                    }
                }

                let skew_us = releases
                    .iter()
                    .max()
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(releases.iter().min().copied().unwrap_or(0));
                let p50 = percentile_us(&mut latencies, 50);
                let p95 = percentile_us(&mut latencies, 95);
                let p99 = percentile_us(&mut latencies, 99);

                let mut assertions = Vec::new();
                let ok = if let Some(max_ok) = expect_max_succeeded {
                    let pass = succeeded <= *max_ok;
                    assertions.push(format!(
                        "succeeded ({succeeded}) <= {max_ok} → {}",
                        if pass { "PASS" } else { "FAIL" }
                    ));
                    pass
                } else {
                    assertions.push(format!("{succeeded} réussis / {rejected} rejetés"));
                    succeeded > 0
                };
                assertions.push(format!("Écart barrière (skew): {skew_us} µs"));
                if !ok {
                    failed_requests += 1;
                }
                let _ = events.send(format!(
                    "[RACE] #{step_num} {name} · {succeeded} OK / {rejected} rejetés · skew {skew_us} µs · P95 {:.2} ms · {}",
                    p95 as f64 / 1000.0,
                    if ok { "PASS" } else { "FAIL" }
                ));
                step_outcomes.push(StepOutcome {
                    index: step_num,
                    kind: format!("RACE ×{count}"),
                    name: name.clone(),
                    ok,
                    duration_ms: step_start.elapsed().as_millis(),
                    status: None,
                    detail: format!(
                        "{succeeded}/{count} réussis, {rejected} rejetés (skew {skew_us} µs)"
                    ),
                    assertions,
                    p50_us: Some(p50),
                    p95_us: Some(p95),
                    p99_us: Some(p99),
                    release_skew_us: Some(skew_us),
                    succeeded: Some(succeeded),
                    rejected: Some(rejected),
                    stdout_preview: sample_err,
                });
            }

            PipelineStep::Swarm {
                name,
                actors,
                concurrency,
                method,
                url,
                headers,
                body,
            } => {
                let total = (*actors).clamp(1, 500);
                let conc = (*concurrency).clamp(1, 64);
                let target_sample = interpolate(url, &vars, Some(1));
                if let Err(err) = scope.check(&target_sample) {
                    failed_requests += total;
                    let _ = events.send(format!("[SWARM] #{step_num} {name} · REFUSÉ ({err})"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: format!("SWARM ×{total}"),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: err.to_string(),
                        assertions: vec![format!("Scope Guard: {err}")],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: Some(0),
                        rejected: Some(total),
                        stdout_preview: None,
                    });
                    continue;
                }
                let _ = events.send(format!(
                    "[SWARM] #{step_num} {name} · Lancement de {total} bots virtuels (concurrence {conc}, max {} req/s)",
                    scope.max_rps
                ));
                let mut tick: Interval =
                    interval(Duration::from_secs_f64(1.0 / scope.max_rps as f64));
                tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                let clock = Arc::new(Mutex::new(tick));
                let sem = Arc::new(Semaphore::new(conc));
                let vars_arc = Arc::new(vars.clone());
                let headers_arc = Arc::new(headers.clone());
                let body_arc = Arc::new(body.clone());
                let url_arc = Arc::new(url.clone());
                let method_arc = Arc::new(method.clone());

                type SwarmItem = (usize, Result<(u16, String, u128)>);
                let results: Vec<SwarmItem> = stream::iter(1..=total)
                    .map(|actor_id| {
                        let client = client.clone();
                        let sem = sem.clone();
                        let clock = clock.clone();
                        let vars = vars_arc.clone();
                        let headers = headers_arc.clone();
                        let body = body_arc.clone();
                        let url = url_arc.clone();
                        let method = method_arc.clone();
                        async move {
                            let _permit = sem.acquire_owned().await;
                            clock.lock().await.tick().await;
                            let req_url = interpolate(&url, &vars, Some(actor_id));
                            let req_headers: BTreeMap<String, String> = headers
                                .iter()
                                .map(|(k, v)| (k.clone(), interpolate(v, &vars, Some(actor_id))))
                                .collect();
                            let req_body = body
                                .as_deref()
                                .map(|b| interpolate(b, &vars, Some(actor_id)));
                            let res = send_single_http(
                                &client,
                                &method,
                                &req_url,
                                &req_headers,
                                req_body.as_deref(),
                            )
                            .await;
                            (actor_id, res)
                        }
                    })
                    .buffer_unordered(conc)
                    .collect()
                    .await;

                let mut latencies = Vec::with_capacity(total);
                let mut succeeded = 0usize;
                let mut rejected = 0usize;
                for (actor_id, res) in results {
                    match res {
                        Ok((status, text, us)) => {
                            let ok_req =
                                status < 400 && response_has_graphql_errors(&text).is_none();
                            if ok_req {
                                succeeded += 1;
                            } else {
                                rejected += 1;
                                failed_requests += 1;
                            }
                            latencies.push(us);
                            all_times.push(us);
                            all_ops.push(PipelineOperation {
                                at_ms: now_ms(),
                                step: format!("SWARM×{total}"),
                                actor: actor_id,
                                us,
                                ok: ok_req,
                                status: Some(status),
                            });
                        }
                        Err(_) => {
                            rejected += 1;
                            failed_requests += 1;
                            all_ops.push(PipelineOperation {
                                at_ms: now_ms(),
                                step: format!("SWARM×{total}"),
                                actor: actor_id,
                                us: 0,
                                ok: false,
                                status: None,
                            });
                        }
                    }
                }
                let dur_ms = step_start.elapsed().as_millis().max(1);
                let rps = (total as f64) / (dur_ms as f64 / 1000.0);
                let p50 = percentile_us(&mut latencies, 50);
                let p95 = percentile_us(&mut latencies, 95);
                let p99 = percentile_us(&mut latencies, 99);
                let ok = rejected == 0;
                let _ = events.send(format!(
                    "[SWARM] #{step_num} {name} · {succeeded}/{total} OK · {:.1} req/s · P95 {:.2} ms",
                    rps,
                    p95 as f64 / 1000.0
                ));
                step_outcomes.push(StepOutcome {
                    index: step_num,
                    kind: format!("SWARM ×{total}"),
                    name: name.clone(),
                    ok,
                    duration_ms: dur_ms,
                    status: None,
                    detail: format!("{succeeded}/{total} réussis · {:.1} req/s", rps),
                    assertions: vec![
                        format!("Erreurs: {rejected}"),
                        format!("Débit effectif: {:.1} req/s", rps),
                    ],
                    p50_us: Some(p50),
                    p95_us: Some(p95),
                    p99_us: Some(p99),
                    release_skew_us: None,
                    succeeded: Some(succeeded),
                    rejected: Some(rejected),
                    stdout_preview: None,
                });
            }

            PipelineStep::Cli {
                name,
                program,
                args,
                cwd,
                timeout_ms,
                expect_exit_code,
            } => {
                let resolved_args: Vec<String> =
                    args.iter().map(|a| interpolate(a, &vars, None)).collect();
                if let Err(err) = check_cli_allowed(&spec.allowlist, program, &resolved_args) {
                    failed_requests += 1;
                    let _ = events.send(format!("[CLI] #{step_num} {name} · REFUSÉ ({err})"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: "CLI".into(),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: err.to_string(),
                        assertions: vec![format!("Allowlist CLI: {err}")],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: Some(0),
                        rejected: Some(1),
                        stdout_preview: None,
                    });
                    continue;
                }
                let dir_str = cwd.as_deref().or(spec.root_dir.as_deref()).unwrap_or(".");
                let work_dir = match Path::new(dir_str).canonicalize() {
                    Ok(p) => p,
                    Err(err) => {
                        failed_requests += 1;
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "CLI".into(),
                            name: name.clone(),
                            ok: false,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: None,
                            detail: format!("Dossier introuvable: {err}"),
                            assertions: vec!["Répertoire CLI invalide".into()],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(0),
                            rejected: Some(1),
                            stdout_preview: None,
                        });
                        continue;
                    }
                };
                let _ = events.send(format!(
                    "[CLI] #{step_num} {name} · $ {program} {}",
                    redact_inline(&resolved_args.join(" "))
                ));
                let exec = timeout(
                    Duration::from_millis((*timeout_ms).clamp(500, 60_000)),
                    tokio::process::Command::new(program)
                        .args(&resolved_args)
                        .env_remove("NODE_OPTIONS")
                        .current_dir(work_dir)
                        .kill_on_drop(true)
                        .output(),
                )
                .await;
                match exec {
                    Ok(Ok(output)) => {
                        let code = output.status.code().unwrap_or(-1);
                        let ok = code == *expect_exit_code;
                        let combined = format!(
                            "{}{}",
                            String::from_utf8_lossy(&output.stdout),
                            if output.stderr.is_empty() {
                                String::new()
                            } else {
                                format!("\n{}", String::from_utf8_lossy(&output.stderr))
                            }
                        );
                        let safe_out = redact_inline(combined.trim())
                            .chars()
                            .take(400)
                            .collect::<String>();
                        if !ok {
                            failed_requests += 1;
                        }
                        let _ = events.send(format!(
                            "[CLI] #{step_num} {name} · exit {code} · {}",
                            safe_out.lines().next().unwrap_or("(vide)")
                        ));
                        all_ops.push(PipelineOperation {
                            at_ms: now_ms(),
                            step: "CLI".into(),
                            actor: 1,
                            us: step_start.elapsed().as_micros(),
                            ok,
                            status: Some(code.clamp(0, 65535) as u16),
                        });
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "CLI".into(),
                            name: name.clone(),
                            ok,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: Some(code.clamp(0, 65535) as u16),
                            detail: format!("{program} → exit {code}"),
                            assertions: vec![format!(
                                "exit == {expect_exit_code} → {} ({code})",
                                if ok { "PASS" } else { "FAIL" }
                            )],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(usize::from(ok)),
                            rejected: Some(usize::from(!ok)),
                            stdout_preview: Some(safe_out),
                        });
                    }
                    Ok(Err(err)) => {
                        failed_requests += 1;
                        let msg = redact_inline(&err.to_string());
                        let _ = events.send(format!("[CLI] #{step_num} {name} · ERREUR · {msg}"));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "CLI".into(),
                            name: name.clone(),
                            ok: false,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: None,
                            detail: msg,
                            assertions: vec!["Lancement CLI échoué".into()],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(0),
                            rejected: Some(1),
                            stdout_preview: None,
                        });
                    }
                    Err(_) => {
                        failed_requests += 1;
                        let _ = events.send(format!("[CLI] #{step_num} {name} · TIMEOUT"));
                        step_outcomes.push(StepOutcome {
                            index: step_num,
                            kind: "CLI".into(),
                            name: name.clone(),
                            ok: false,
                            duration_ms: step_start.elapsed().as_millis(),
                            status: None,
                            detail: "Délai CLI dépassé".into(),
                            assertions: vec!["Timeout dépassé".into()],
                            p50_us: None,
                            p95_us: None,
                            p99_us: None,
                            release_skew_us: None,
                            succeeded: Some(0),
                            rejected: Some(1),
                            stdout_preview: None,
                        });
                    }
                }
            }

            PipelineStep::BotWave {
                name,
                workspace_id,
                role,
                count,
                concurrency,
                prefix,
                post_auth_steps,
            } => {
                let ws = workspace_id
                    .clone()
                    .or_else(|| spec.workspace_id.clone())
                    .unwrap_or_else(|| "default".into());
                let total = (*count).clamp(1, 500);
                let Some(recipe) = redstage_store::get_auth_recipe(ws.clone())
                    .await
                    .ok()
                    .flatten()
                else {
                    failed_requests += 1;
                    let msg = format!(
                        "Aucune recette Auth enregistrée pour `{ws}` — détecte-la d'abord dans Secrets & Clés."
                    );
                    let _ = events.send(format!("[BOT-WAVE] #{step_num} {name} · {msg}"));
                    step_outcomes.push(StepOutcome {
                        index: step_num,
                        kind: format!("BOT-WAVE ×{total}"),
                        name: name.clone(),
                        ok: false,
                        duration_ms: step_start.elapsed().as_millis(),
                        status: None,
                        detail: msg,
                        assertions: vec!["Recette Auth requise".into()],
                        p50_us: None,
                        p95_us: None,
                        p99_us: None,
                        release_skew_us: None,
                        succeeded: Some(0),
                        rejected: Some(total),
                        stdout_preview: None,
                    });
                    continue;
                };

                // Keep concurrency gentle when intercepting dev OTPs from Docker logs
                let max_conc = if recipe.otp_source.is_some() {
                    (*concurrency).clamp(1, 3)
                } else {
                    (*concurrency).clamp(1, 24)
                };
                let existing = redstage_store::list_identities(ws.clone())
                    .await
                    .unwrap_or_default();
                let now = crate::auth::now_unix();
                let clean_prefix: String = prefix
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect();
                let clean_prefix = if clean_prefix.is_empty() {
                    "sim".to_string()
                } else {
                    clean_prefix
                };
                // Pick a collision-free starting index strictly above any previously numbered identity
                let max_existing_num = existing
                    .iter()
                    .filter_map(|i| {
                        i.label
                            .rsplit('_')
                            .next()
                            .and_then(|s| s.parse::<usize>().ok())
                    })
                    .max()
                    .unwrap_or(0);
                let base_idx = max_existing_num.max(existing.len());

                let _ = events.send(format!(
                    "[BOT-WAVE] #{step_num} {name} · démarrage {total} bots `{role}` sur {ws} (1 IP simulée/bot, concurrence {max_conc}, {} action(s) post-auth)",
                    post_auth_steps.len()
                ));

                let recipe_arc = Arc::new(recipe);
                let scope_arc = Arc::new(scope.clone());
                let post_steps_arc = Arc::new(post_auth_steps.clone());
                let events_arc = events.clone();
                let role_arc = role.clone();
                let ws_arc = ws.clone();
                let prefix_arc = clean_prefix;
                let rate_limited_hits = Arc::new(AtomicU64::new(0));
                let first_error_logged = Arc::new(std::sync::atomic::AtomicBool::new(false));

                let outcomes: Vec<(usize, u128, Result<()>)> = stream::iter(1..=total)
                    .map(|idx| {
                        let recipe = recipe_arc.clone();
                        let scope = scope_arc.clone();
                        let post_steps = post_steps_arc.clone();
                        let ev = events_arc.clone();
                        let role_s = role_arc.clone();
                        let ws_s = ws_arc.clone();
                        let pref = prefix_arc.clone();
                        let rl_hits = rate_limited_hits.clone();
                        let first_logged = first_error_logged.clone();
                        async move {
                            if rl_hits.load(Ordering::Relaxed) >= 5 {
                                return (
                                    idx,
                                    0,
                                    Err(anyhow::anyhow!(
                                        "Interrompu après 5 erreurs 429 consécutives (rate limit cible)"
                                    )),
                                );
                            }
                            let bot_start = Instant::now();
                            let num = base_idx + idx;
                            let label = format!("{pref}_{num:03}");
                            let identifier = recipe
                                .identifier_template
                                .replace("{{n}}", &format!("{num:03}"))
                                .replace("{{label}}", &label);
                            let mut credentials = if recipe.default_credentials.is_empty() {
                                BTreeMap::from([
                                    ("password".into(), "RedStageDev123!".into()),
                                    ("pin".into(), "2468".into()),
                                ])
                            } else {
                                recipe.default_credentials.clone()
                            };
                            credentials
                                .entry("clientIp".into())
                                .or_insert_with(|| crate::auth::virtual_ip_for_identifier(&identifier));
                            let mut rec = redstage_core::IdentityRecord {
                                id: format!("id-{role_s}-{now}-{num}"),
                                workspace_id: ws_s,
                                role: role_s,
                                label: label.clone(),
                                identifier,
                                credentials,
                                session: redstage_core::IdentitySession::default(),
                                expires_at: None,
                                status: "pending".into(),
                                last_error: None,
                                last_auth_at: None,
                                created_at: now,
                            };
                            let res: Result<()> = async {
                                let (authed, _) = crate::auth::ensure_fresh_identity(
                                    &recipe, &rec, &scope, None, true,
                                )
                                .await?;
                                rec = redstage_store::upsert_identity(authed).await?;
                                if !post_steps.is_empty() {
                                    let done = crate::auth::run_auth_steps_on_identity(
                                        &recipe,
                                        &post_steps,
                                        &rec,
                                        &scope,
                                        None,
                                    )
                                    .await?;
                                    rec = redstage_store::upsert_identity(done).await?;
                                }
                                Ok(())
                            }
                            .await;
                            match &res {
                                Ok(()) => {
                                    rl_hits.store(0, Ordering::Relaxed);
                                }
                                Err(e) => {
                                    let msg = redact_inline(&e.to_string());
                                    let lower = msg.to_lowercase();
                                    let is_rl = lower.contains("429")
                                        || lower.contains("throttl")
                                        || lower.contains("too many requests");
                                    if is_rl {
                                        rl_hits.fetch_add(1, Ordering::Relaxed);
                                    } else {
                                        rec.status = "error".into();
                                        rec.last_error = Some(msg.clone());
                                        let _ = redstage_store::upsert_identity(rec).await;
                                    }
                                    if !first_logged.swap(true, Ordering::Relaxed) {
                                        let _ = ev.send(format!(
                                            "[BOT-WAVE] 1re erreur ({label}) : {msg}"
                                        ));
                                    }
                                }
                            }
                            if idx == 1 || idx == total || idx % 5 == 0 {
                                let tag = if res.is_ok() { "OK" } else { "ERR" };
                                let _ = ev.send(format!(
                                    "[BOT-WAVE] {idx}/{total} · {label} · {tag} ({} ms)",
                                    bot_start.elapsed().as_millis()
                                ));
                            }
                            (idx, bot_start.elapsed().as_micros(), res)
                        }
                    })
                    .buffer_unordered(max_conc)
                    .collect()
                    .await;

                let mut succeeded = 0usize;
                let mut rejected = 0usize;
                let mut first_err: Option<String> = None;
                let mut latencies = Vec::with_capacity(total);
                for (actor_id, us, res) in outcomes {
                    latencies.push(us);
                    all_times.push(us);
                    let ok_bot = res.is_ok();
                    if ok_bot {
                        succeeded += 1;
                    } else {
                        rejected += 1;
                        failed_requests += 1;
                        if first_err.is_none()
                            && let Err(e) = res
                        {
                            first_err = Some(redact_inline(&e.to_string()));
                        }
                    }
                    all_ops.push(PipelineOperation {
                        at_ms: now_ms(),
                        step: format!("BOT-WAVE×{total}"),
                        actor: actor_id,
                        us,
                        ok: ok_bot,
                        status: Some(if ok_bot { 200 } else { 500 }),
                    });
                }
                let dur_ms = step_start.elapsed().as_millis().max(1);
                let p50 = percentile_us(&mut latencies, 50);
                let p95 = percentile_us(&mut latencies, 95);
                let p99 = percentile_us(&mut latencies, 99);
                let ok = rejected == 0;
                let mut assertions = vec![
                    format!("Bots créés & authentifiés : {succeeded}/{total}"),
                    format!("Erreurs : {rejected}"),
                ];
                if let Some(err) = first_err {
                    assertions.push(format!("1re erreur : {err}"));
                }
                let _ = events.send(format!(
                    "[BOT-WAVE] #{step_num} {name} · terminé : {succeeded}/{total} OK · P95 {:.0} ms",
                    p95 as f64 / 1000.0
                ));
                step_outcomes.push(StepOutcome {
                    index: step_num,
                    kind: format!("BOT-WAVE ×{total}"),
                    name: name.clone(),
                    ok,
                    duration_ms: dur_ms,
                    status: None,
                    detail: format!(
                        "{succeeded}/{total} bots opérationnels (enregistrés en SQLite)"
                    ),
                    assertions,
                    p50_us: Some(p50),
                    p95_us: Some(p95),
                    p99_us: Some(p99),
                    release_skew_us: None,
                    succeeded: Some(succeeded),
                    rejected: Some(rejected),
                    stdout_preview: None,
                });
            }
        }
    }

    let ok = step_outcomes.iter().all(|s| s.ok);
    let p50_us = percentile_us(&mut all_times, 50);
    let p95_us = percentile_us(&mut all_times, 95);
    let p99_us = percentile_us(&mut all_times, 99);
    let redacted_vars: BTreeMap<String, String> = vars
        .into_iter()
        .map(|(k, v)| {
            let safe_v = if redstage_core::redact(&k) == "***REDACTED***" {
                "***REDACTED***".into()
            } else {
                redact_inline(&v)
            };
            (k, safe_v)
        })
        .collect();

    let report = PipelineReport {
        name: spec.name.clone(),
        ok,
        duration_ms: run_start.elapsed().as_millis(),
        total_requests: all_ops.len(),
        failed_requests,
        p50_us,
        p95_us,
        p99_us,
        extracted_vars: redacted_vars,
        steps: step_outcomes,
        operations: all_ops,
    };

    let _ = events.send(format!(
        "[PIPELINE] Terminé « {} » · {} · {} op(s) · P95 {:.2} ms",
        report.name,
        if report.ok { "SUCCÈS" } else { "ÉCHEC" },
        report.total_requests,
        report.p95_us as f64 / 1000.0
    ));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn cli_allowlist_rules() {
        let allow = vec!["node --version".into(), "docker exec".into()];
        assert!(check_cli_allowed(&allow, "node", &["--version".into()]).is_ok());
        assert!(check_cli_allowed(&allow, "docker", &["exec".into(), "pg".into()]).is_ok());
        assert!(check_cli_allowed(&allow, "sh", &["-c".into(), "id".into()]).is_err());
        assert!(check_cli_allowed(&allow, "rm", &["-rf".into()]).is_err());
        assert!(check_cli_allowed(&allow, "/bin/node", &["--version".into()]).is_err());
    }

    #[tokio::test]
    async fn pipeline_extract_and_race_barrier() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let counter = Arc::new(AtomicU64::new(0));
        let counter_srv = counter.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let c = counter_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let (status_line, body) = if req.starts_with("GET /meta") {
                        ("200 OK", "{\"project\":\"ligeo-test\"}")
                    } else {
                        let prev = c.fetch_add(1, Ordering::SeqCst);
                        if prev == 0 {
                            ("200 OK", "{\"won\":true}")
                        } else {
                            ("409 Conflict", "{\"won\":false}")
                        }
                    };
                    let resp = format!(
                        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let spec = PipelineSpec {
            name: "Test Extract + Race".into(),
            workspace_id: None,
            max_rps: 200,
            root_dir: None,
            allowlist: vec!["node --version".into()],
            variables: BTreeMap::new(),
            steps: vec![
                PipelineStep::Http {
                    name: "Read meta".into(),
                    method: "GET".into(),
                    url: format!("http://{addr}/meta"),
                    headers: BTreeMap::new(),
                    body: None,
                    expect_status: Some(200),
                    extract: BTreeMap::from([("proj".into(), "/project".into())]),
                    assert_contains: Some("ligeo-test".into()),
                    assert_not_contains: None,
                },
                PipelineStep::Race {
                    name: "Withdraw Race x5".into(),
                    parallel: 5,
                    method: "POST".into(),
                    url: format!("http://{addr}/withdraw?p={{{{proj}}}}"),
                    headers: BTreeMap::new(),
                    body: Some("{\"key\":\"{{randUuid}}\"}".into()),
                    expect_max_succeeded: Some(1),
                },
                PipelineStep::Cli {
                    name: "Check Node".into(),
                    program: "node".into(),
                    args: vec!["--version".into()],
                    cwd: None,
                    timeout_ms: 5000,
                    expect_exit_code: 0,
                },
            ],
        };

        let report = execute_pipeline(&spec, tokio::sync::broadcast::channel(32).0).await?;
        server.abort();
        assert!(report.ok, "report failed: {report:?}");
        assert_eq!(
            report.extracted_vars.get("proj").map(String::as_str),
            Some("ligeo-test")
        );
        assert_eq!(report.steps[1].succeeded, Some(1));
        assert_eq!(report.steps[1].rejected, Some(4));
        assert!(report.steps[2].ok);
        Ok(())
    }
}
