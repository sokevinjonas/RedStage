use anyhow::{Context, Result, bail, ensure};
use redstage_brain::ProjectBrain;
use redstage_core::{Project, redact_inline};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};

#[derive(Clone, Default, Debug)]
pub struct AiCredentials {
    pub gemini_api_key: Option<String>,
    pub gemini_model: Option<String>,
    pub cli_authenticated: bool,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub actors: u16,
    pub heroes: u8,
    pub days: u8,
}

impl Plan {
    pub fn validate(self) -> Result<Self> {
        ensure!(
            (1..=500).contains(&self.actors) && (1..=5).contains(&self.heroes) && self.days <= 30,
            "Plan hors limites"
        );
        Ok(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrainDigest {
    pub project_name: String,
    pub graphql_count: usize,
    pub openapi_count: usize,
    pub sample_graphql_ops: Vec<String>,
    pub sample_openapi_routes: Vec<String>,
    pub compose_services: Vec<String>,
    pub doc_topics: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MissionSuggestion {
    pub id: String,
    pub category: String,
    pub title: String,
    pub prompt: String,
    pub actors: u16,
    pub heroes: u8,
    pub days: u8,
    pub modules: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MissionPhase {
    pub index: usize,
    pub actor: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub endpoint: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CompiledMission {
    pub provider: String,
    pub project_name: String,
    pub summary: String,
    pub actors: u16,
    pub heroes: u8,
    pub days: u8,
    pub use_time_warp: bool,
    pub run_pentest: bool,
    pub phases: Vec<MissionPhase>,
    pub suggested_pipeline: Option<Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub provider: String,
    pub severity: String,
    pub root_cause: String,
    pub suggested_fix: String,
    pub checks: Vec<String>,
}

/// Build a strictly redacted, bounded summary of ProjectBrain safe to pass to Gemini CLI or API.
pub fn build_brain_digest(project_name: &str, brain: &ProjectBrain) -> BrainDigest {
    let sample_graphql_ops: Vec<String> = brain
        .graphql_ops
        .iter()
        .take(55)
        .map(|op| redact_inline(&format!("{}.{}", op.kind, op.name)))
        .collect();
    let sample_openapi_routes: Vec<String> = brain
        .openapi_routes
        .iter()
        .take(30)
        .map(|r| redact_inline(&format!("{} {}", r.method, r.path)))
        .collect();
    let mut compose_services: Vec<String> = brain
        .compose_services
        .iter()
        .map(|s| redact_inline(&format!("{} ({})", s.name, s.image)))
        .collect();
    compose_services.sort();
    compose_services.dedup();
    compose_services.truncate(16);

    let doc_topics: Vec<String> = brain
        .markdown_docs
        .iter()
        .take(14)
        .map(|d| {
            let heads = d
                .headings
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            redact_inline(&format!("{}: {} [{}]", d.path, d.title, heads))
        })
        .collect();

    BrainDigest {
        project_name: redact_inline(project_name),
        graphql_count: brain.graphql,
        openapi_count: brain.openapi,
        sample_graphql_ops,
        sample_openapi_routes,
        compose_services,
        doc_topics,
    }
}

fn local_parse_plan(prompt: &str) -> Result<Plan> {
    let numbers = regex::Regex::new(
        r"(?i)([0-9]+)\s*(sessions?|bots?|acteurs?|joueurs?|users?|utilisateurs?|héros|navigateurs?|jours?)",
    )?;
    let mut plan = Plan {
        actors: 20,
        heroes: 2,
        days: 1,
    };
    let mut found = false;
    for parts in numbers.captures_iter(prompt) {
        found = true;
        match parts[2].to_lowercase().chars().next() {
            Some('h' | 'n') => plan.heroes = parts[1].parse()?,
            Some('j') if parts[2].to_lowercase().starts_with("jour") => {
                plan.days = parts[1].parse()?
            }
            _ => plan.actors = parts[1].parse()?,
        }
    }
    ensure!(found, "Indiquer le nombre de sessions");
    plan.validate()
}

fn instruction(prompt: &str) -> Result<String> {
    let constraints = serde_json::to_string(&local_parse_plan(prompt)?)?;
    Ok(format!(
        "Return only one JSON object with integer fields actors (1-500), heroes (2-5), days (0-30) for this local session simulation. Keep requested values: {constraints}"
    ))
}

fn extract_json_payload(raw: &str) -> String {
    let cleaned = raw.trim();
    let unfenced = if let Some(rest) = cleaned.strip_prefix("```json") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = cleaned.strip_prefix("```") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        cleaned
    };
    // Locate the outer JSON object or array even if CLI prepends log text
    let obj_start = unfenced.find('{');
    let arr_start = unfenced.find('[');
    let start = match (obj_start, arr_start) {
        (Some(o), Some(a)) => Some(o.min(a)),
        (Some(o), None) => Some(o),
        (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    if let Some(s) = start {
        let sub = &unfenced[s..];
        let end = if sub.starts_with('[') {
            sub.rfind(']')
        } else {
            sub.rfind('}')
        };
        if let Some(e) = end {
            return sub[..=e].trim().to_string();
        }
    }
    unfenced.to_string()
}

#[cfg(test)]
fn parse_response(provider: &str, response: &Value) -> Result<Plan> {
    let answer = match provider {
        "gemini-cli" => &response["response"],
        "gemini-api" => &response["candidates"][0]["content"]["parts"][0]["text"],
        _ => bail!("Fournisseur inconnu"),
    };
    serde_json::from_str::<Plan>(answer.as_str().context("Réponse absente")?)?.validate()
}

pub async fn invoke_gemini_raw(
    provider: &str,
    prompt_text: &str,
    creds: &AiCredentials,
) -> Result<String> {
    let safe_prompt = redact_inline(prompt_text);
    match provider {
        "gemini-cli" => {
            ensure!(
                creds.cli_authenticated,
                "AUTH_REQUIRED:gemini-cli:Aucun compte Google connecté dans Gemini CLI"
            );
            let mut cmd = tokio::process::Command::new("gemini");
            let output = tokio::time::timeout(
                Duration::from_secs(60),
                cmd.current_dir(std::env::temp_dir())
                    .stdin(Stdio::null())
                    .args(["--skip-trust", "-p", &safe_prompt, "-o", "json"])
                    .kill_on_drop(true)
                    .output(),
            )
            .await
            .context("Délai dépassé sur Gemini CLI (60 s)")??;
            ensure!(
                output.status.success(),
                "Gemini CLI a échoué (vérifier ta connexion Google dans un terminal avec `gemini`)"
            );
            let stdout_str = String::from_utf8_lossy(&output.stdout);
            let json_block = extract_json_payload(&stdout_str);
            let envelope: Value =
                serde_json::from_str(&json_block).context("Réponse JSON Gemini CLI illisible")?;
            let text = envelope
                .get("response")
                .and_then(|v| v.as_str())
                .context("Champ response absent de Gemini CLI")?;
            Ok(extract_json_payload(text))
        }
        "gemini-api" => {
            let key = creds
                .gemini_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    std::env::var("GEMINI_API_KEY")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                })
                .ok_or_else(|| {
                    anyhow::anyhow!("AUTH_REQUIRED:gemini-api:Clé Gemini API non configurée")
                })?;
            let model = creds
                .gemini_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| std::env::var("REDSTAGE_GEMINI_MODEL").ok())
                .unwrap_or_else(|| "gemini-2.5-flash".into());
            ensure!(
                model
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)),
                "Modèle Gemini invalide"
            );
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(45))
                .build()?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            );
            let res = client
                .post(url)
                .header("x-goog-api-key", key)
                .json(&json!({
                    "contents": [{"parts": [{"text": safe_prompt}]}],
                    "generationConfig": {"responseMimeType": "application/json"}
                }))
                .send()
                .await?;
            if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
                bail!("AUTH_REQUIRED:gemini-api:Clé Gemini API invalide ou refusée par Google");
            }
            let envelope: Value = res.error_for_status()?.json().await?;
            let text = envelope["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .context("Réponse Gemini API vide")?;
            Ok(extract_json_payload(text))
        }
        _ => bail!("Sélectionner un moteur IA valide : gemini-cli ou gemini-api"),
    }
}

pub async fn test_provider_connection(provider: &str, creds: &AiCredentials) -> Result<String> {
    let raw = invoke_gemini_raw(
        provider,
        r#"Return strictly this JSON object without markdown: {"ok":true,"engine":"gemini"}"#,
        creds,
    )
    .await?;
    let parsed: Value = serde_json::from_str(&raw).context("Réponse de test Gemini invalide")?;
    ensure!(parsed["ok"] == true, "Réponse inattendue de Gemini");
    Ok(format!("Connexion {provider} vérifiée avec succès."))
}

pub async fn compile(project: &Project, provider: &str, prompt: &str) -> Result<Plan> {
    ensure!(
        !prompt.is_empty() && prompt.len() <= 800,
        "Mission invalide"
    );
    if provider == "local" {
        return local_parse_plan(prompt);
    }
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur désactivé"
    );
    let instruction = instruction(prompt)?;
    let creds = AiCredentials {
        cli_authenticated: true,
        ..Default::default()
    };
    let raw = invoke_gemini_raw(provider, &instruction, &creds).await?;
    serde_json::from_str::<Plan>(&raw)?.validate()
}

/// Real Gemini-powered Smart Mission Suggestions grounded in the redacted ProjectBrain.
pub async fn suggest_missions(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
    creds: &AiCredentials,
) -> Result<Vec<MissionSuggestion>> {
    ensure!(
        matches!(provider, "gemini-cli" | "gemini-api"),
        "Choisir Gemini CLI (Compte Google) ou Gemini API."
    );
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );
    let digest = build_brain_digest(project_name, brain);
    let digest_json = serde_json::to_string(&digest)?;
    let prompt = format!(
        "You are RedStage AI Director. Based ONLY on this redacted project context JSON: {digest_json}\n\
         Propose 4 precise, domain-specific French QA / live multi-bot simulation / security mission prompts tailored to this exact project.\n\
         Return ONLY a valid JSON array of 4 objects with exact keys:\n\
         - id (short slug string)\n\
         - category (one of: lifecycle, race, realtime, security)\n\
         - title (short French title, max 75 chars)\n\
         - prompt (detailed French multi-step user prompt, 120-260 chars)\n\
         - actors (integer 10..500)\n\
         - heroes (integer 2..5)\n\
         - days (integer 0..14)\n\
         - modules (array of 2..4 short tags like Playwright, Swarm, Time-Warp, Race, Pentest)."
    );
    let raw = invoke_gemini_raw(provider, &prompt, creds).await?;
    let list: Vec<MissionSuggestion> =
        serde_json::from_str(&raw).context("Format de suggestions Gemini invalide")?;
    ensure!(!list.is_empty(), "Gemini n'a retourné aucune suggestion");
    Ok(list
        .into_iter()
        .take(6)
        .map(|mut s| {
            s.actors = s.actors.clamp(1, 500);
            s.heroes = s.heroes.clamp(1, 5);
            s.days = s.days.min(30);
            s.title = redact_inline(&s.title);
            s.prompt = redact_inline(&s.prompt);
            s
        })
        .collect())
}

/// Real Gemini-powered Mission Plan Generator: turns any French prompt + ProjectBrain into executable phases.
pub async fn compile_mission(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
    prompt: &str,
    creds: &AiCredentials,
) -> Result<CompiledMission> {
    ensure!(
        matches!(provider, "gemini-cli" | "gemini-api"),
        "Choisir Gemini CLI (Compte Google) ou Gemini API."
    );
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 2000,
        "Décris ta mission (1 à 2000 caractères)"
    );
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AiCompiledPayload {
        summary: String,
        actors: u16,
        heroes: u8,
        days: u8,
        use_time_warp: bool,
        run_pentest: bool,
        phases: Vec<MissionPhase>,
    }

    let digest = build_brain_digest(project_name, brain);
    let digest_json = serde_json::to_string(&digest)?;
    let safe_user_prompt = redact_inline(prompt);
    let ai_prompt = format!(
        "You are RedStage AI Director. Project context JSON (redacted): {digest_json}\n\
         User mission in French: {safe_user_prompt}\n\
         Generate an actionable step-by-step simulation plan as a single JSON object with exact keys:\n\
         - summary (concise French summary string)\n\
         - actors (integer 1..500)\n\
         - heroes (integer 1..5)\n\
         - days (integer 0..30)\n\
         - useTimeWarp (boolean)\n\
         - runPentest (boolean)\n\
         - phases (array of 4..8 objects, each with: index (1..N), actor (string), kind (one of docker, playwright, api, race, swarm, timewarp, pentest), title (French), detail (precise French technical action referencing real operations/services from the project context), endpoint (nullable localhost URL or GraphQL/REST op name)).\n\
         Return ONLY valid JSON."
    );

    let raw = invoke_gemini_raw(provider, &ai_prompt, creds).await?;
    let parsed: AiCompiledPayload =
        serde_json::from_str(&raw).context("Format de plan Gemini invalide")?;
    ensure!(!parsed.phases.is_empty(), "Plan IA vide");

    let actors = parsed.actors.clamp(1, 500);
    let heroes = parsed.heroes.clamp(1, 5);
    let days = parsed.days.min(30);
    let phases: Vec<MissionPhase> = parsed
        .phases
        .into_iter()
        .take(10)
        .enumerate()
        .map(|(i, mut p)| {
            p.index = i + 1;
            p.actor = redact_inline(&p.actor);
            p.title = redact_inline(&p.title);
            p.detail = redact_inline(&p.detail);
            p
        })
        .collect();

    let is_ligeo = digest.project_name.to_lowercase().contains("ligeo")
        || digest
            .sample_graphql_ops
            .iter()
            .any(|o| o.contains("publicSiteConfig"));

    let suggested_pipeline = if is_ligeo {
        Some(json!({
            "name": format!("Plan IA Gemini · {}", digest.project_name),
            "maxRps": 120,
            "allowlist": ["node --version"],
            "variables": {},
            "steps": [
                {
                    "kind": "graphql",
                    "name": "Lecture config publique Ligeo",
                    "url": "http://127.0.0.1:3000/graphql",
                    "query": "{ publicSiteConfig { effectivePhase showAlertBanner showDownloadLinks showPassesSection } }",
                    "headers": {},
                    "extract": { "phase": "/data/publicSiteConfig/effectivePhase" },
                    "assertNoErrors": true
                },
                {
                    "kind": "race",
                    "name": "Barrière concurrence ×10",
                    "parallel": 10,
                    "method": "POST",
                    "url": "http://127.0.0.1:3000/graphql",
                    "headers": {},
                    "body": "{\"query\":\"{ publicSiteConfig { effectivePhase } }\"}"
                },
                {
                    "kind": "swarm",
                    "name": format!("Foule {} Virtual Bots", actors.min(100)),
                    "actors": actors.min(100),
                    "concurrency": 16,
                    "method": "POST",
                    "url": "http://127.0.0.1:3000/graphql",
                    "headers": {},
                    "body": "{\"query\":\"{ publicSiteConfig { effectivePhase } }\"}"
                }
            ]
        }))
    } else {
        None
    };

    Ok(CompiledMission {
        provider: provider.into(),
        project_name: digest.project_name,
        summary: redact_inline(&parsed.summary),
        actors,
        heroes,
        days,
        use_time_warp: parsed.use_time_warp,
        run_pentest: parsed.run_pentest,
        phases,
        suggested_pipeline,
    })
}

pub async fn diagnose_issue(
    project: &Project,
    provider: &str,
    error_text: &str,
    docker_logs: &[String],
    target_url: Option<&str>,
    creds: &AiCredentials,
) -> Result<Diagnosis> {
    ensure!(
        matches!(provider, "gemini-cli" | "gemini-api"),
        "Choisir Gemini CLI (Compte Google) ou Gemini API."
    );
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé"
    );
    let safe_err = redact_inline(error_text);
    let safe_logs: Vec<String> = docker_logs
        .iter()
        .take(15)
        .map(|l| redact_inline(l))
        .collect();
    let ai_prompt = format!(
        "You are RedStage Root-Cause Analyst. Target: {}. Error: {safe_err}. Redacted Docker logs: {:?}.\n\
         Return strictly one JSON object with keys: severity (low|medium|high|critical), rootCause (French), suggestedFix (French), checks (array of 2-3 short French verification steps).",
        target_url.unwrap_or("localhost"),
        safe_logs
    );
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AiDiag {
        severity: String,
        root_cause: String,
        suggested_fix: String,
        checks: Vec<String>,
    }
    let raw = invoke_gemini_raw(provider, &ai_prompt, creds).await?;
    let parsed: AiDiag = serde_json::from_str(&raw).context("Format diagnostic Gemini invalide")?;
    Ok(Diagnosis {
        provider: provider.into(),
        severity: parsed.severity,
        root_cause: redact_inline(&parsed.root_cause),
        suggested_fix: redact_inline(&parsed.suggested_fix),
        checks: parsed
            .checks
            .into_iter()
            .map(|c| redact_inline(&c))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use redstage_brain::{GraphqlOp, MarkdownDoc};

    #[test]
    fn provider_contracts() {
        let prompt = instruction("3 héros, 10 sessions. Bearer CANARY").unwrap();
        assert!(!prompt.contains("CANARY"));
        let plan = r#"{"actors":10,"heroes":3,"days":1}"#;
        let api = json!({"candidates":[{"content":{"parts":[{"text":plan}]}}]});
        assert_eq!(parse_response("gemini-api", &api).unwrap().heroes, 3);
        assert_eq!(
            parse_response("gemini-cli", &json!({"response":plan}))
                .unwrap()
                .actors,
            10
        );
        assert!(
            parse_response("gemini-cli", &json!({"response":plan.replace("10","501")})).is_err()
        );
    }

    #[test]
    fn limits() {
        let p = local_parse_plan("500 sessions avec 4 héros pendant 3 jours").unwrap();
        assert_eq!((p.actors, p.heroes, p.days), (500, 4, 3));
        assert!(local_parse_plan("501 sessions").is_err());
        assert!(
            serde_json::from_str::<Plan>(r#"{"actors":1,"heroes":2,"days":1,"command":"x"}"#)
                .is_err()
        );
    }

    #[test]
    fn brain_digest_redacts_canary_secrets_and_extracts_json() {
        let mut brain = ProjectBrain {
            graphql: 2,
            markdown: 1,
            ..Default::default()
        };
        brain.graphql_ops.push(GraphqlOp {
            kind: "Mutation".into(),
            name: "adminCreateSeason".into(),
            args: vec![],
            return_type: "Season!".into(),
        });
        brain.markdown_docs.push(MarkdownDoc {
            path: "README.md".into(),
            title: "Ligeo Spec token=CANARY_SECRET_999".into(),
            headings: vec!["Mail admin@secret.dev".into()],
            excerpt: "Bearer CANARY_JWT".into(),
        });

        let digest = build_brain_digest("ligeo-dev", &brain);
        let serialized = serde_json::to_string(&digest).unwrap();
        assert!(!serialized.contains("CANARY_SECRET_999"));
        assert!(!serialized.contains("admin@secret.dev"));
        assert!(!serialized.contains("CANARY_JWT"));

        let extracted = extract_json_payload("Loaded extensions...\n```json\n{\"ok\":true}\n```");
        assert_eq!(extracted, "{\"ok\":true}");
    }
}
