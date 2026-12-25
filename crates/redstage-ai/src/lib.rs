use anyhow::{Context, Result, bail, ensure};
use redstage_brain::ProjectBrain;
use redstage_core::{AuthRecipe, Project, Scope, redact_inline};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};

#[derive(Clone, Default, Debug)]
pub struct AiCredentials {
    pub agy_path: Option<String>,
    pub agy_model: String,
    pub agy_authenticated: bool,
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

/// Build a strictly redacted, bounded summary of ProjectBrain safe to pass to Antigravity CLI (`agy`).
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
fn parse_response(response: &Value) -> Result<Plan> {
    let answer = &response["response"];
    serde_json::from_str::<Plan>(answer.as_str().context("Réponse absente")?)?.validate()
}

fn is_valid_provider(provider: &str) -> bool {
    matches!(provider, "" | "agy" | "agy-cli")
}

/// Calls Antigravity CLI (`agy`) in non-interactive JSON mode using the user's signed-in Google account.
pub async fn invoke_agy_raw(prompt_text: &str, creds: &AiCredentials) -> Result<String> {
    let bin = creds
        .agy_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "AUTH_REQUIRED:agy:Antigravity CLI (agy) n'est pas installé sur ce poste"
            )
        })?;
    ensure!(
        creds.agy_authenticated,
        "AUTH_REQUIRED:agy:Aucun compte Google connecté dans Antigravity CLI (agy)"
    );
    let model = if creds.agy_model.trim().is_empty() {
        "gemini-helium-low".to_string()
    } else {
        creds.agy_model.trim().to_string()
    };
    ensure!(
        model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)),
        "Modèle Antigravity invalide"
    );

    let safe_prompt = redact_inline(prompt_text);
    let print_arg = format!("--print={safe_prompt}");

    let mut cmd = tokio::process::Command::new(bin);
    let output = tokio::time::timeout(
        Duration::from_secs(100),
        cmd.current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .args([
                "--output-format",
                "json",
                "--disable-slash-commands",
                "--print-timeout",
                "90s",
                "--model",
                &model,
                &print_arg,
            ])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Délai dépassé sur Antigravity CLI (100 s)")??;

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    let combined_lower = format!("{stdout_str}\n{stderr_str}").to_lowercase();
    if combined_lower.contains("sign in")
        || combined_lower.contains("not authenticated")
        || combined_lower.contains("unauthenticated")
        || combined_lower.contains("login")
    {
        bail!(
            "AUTH_REQUIRED:agy:Session Google Antigravity requise — lance `agy` dans un terminal pour te connecter"
        );
    }
    ensure!(
        output.status.success(),
        "Antigravity CLI (agy) a échoué : {}",
        redact_inline(
            stderr_str
                .trim()
                .chars()
                .take(180)
                .collect::<String>()
                .as_str()
        )
    );

    let json_block = extract_json_payload(&stdout_str);
    let envelope: Value =
        serde_json::from_str(&json_block).context("Réponse JSON Antigravity CLI illisible")?;
    let text = envelope
        .get("response")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Réponse vide ou délai dépassé sur Antigravity (agy) — réessaie avec le modèle rapide gemini-helium-low."
            )
        })?;
    Ok(extract_json_payload(text))
}

pub async fn test_provider_connection(creds: &AiCredentials) -> Result<String> {
    let raw = invoke_agy_raw(
        r#"Return strictly this JSON object without markdown or extra text: {"ok":true,"engine":"agy"}"#,
        creds,
    )
    .await?;
    let parsed: Value =
        serde_json::from_str(&raw).context("Réponse de test Antigravity invalide")?;
    ensure!(parsed["ok"] == true, "Réponse inattendue d'Antigravity");
    Ok(format!(
        "Connexion Antigravity · Compte Google vérifiée ({}).",
        if creds.agy_model.is_empty() {
            "gemini-helium-low"
        } else {
            creds.agy_model.as_str()
        }
    ))
}

pub async fn compile(
    project: &Project,
    provider: &str,
    prompt: &str,
    creds: &AiCredentials,
) -> Result<Plan> {
    ensure!(
        !prompt.is_empty() && prompt.len() <= 800,
        "Mission invalide"
    );
    ensure!(
        is_valid_provider(provider),
        "Seul Antigravity (agy · Compte Google) est actif."
    );
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur désactivé"
    );
    let instruction = instruction(prompt)?;
    let raw = invoke_agy_raw(&instruction, creds).await?;
    serde_json::from_str::<Plan>(&raw)?.validate()
}

/// Real Antigravity-powered Smart Mission Suggestions grounded in the redacted ProjectBrain.
pub async fn suggest_missions(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
    creds: &AiCredentials,
) -> Result<Vec<MissionSuggestion>> {
    ensure!(
        is_valid_provider(provider),
        "Seul Antigravity (agy · Compte Google) est actif."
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
         Return ONLY a valid JSON array of 4 objects without markdown fences, with exact keys:\n\
         - id (short slug string)\n\
         - category (one of: lifecycle, race, realtime, security)\n\
         - title (short French title, max 75 chars)\n\
         - prompt (detailed French multi-step user prompt, 120-260 chars)\n\
         - actors (integer 10..500)\n\
         - heroes (integer 2..5)\n\
         - days (integer 0..14)\n\
         - modules (array of 2..4 short tags like Playwright, Swarm, Time-Warp, Race, Pentest)."
    );
    let raw = invoke_agy_raw(&prompt, creds).await?;
    let list: Vec<MissionSuggestion> =
        serde_json::from_str(&raw).context("Format de suggestions Antigravity invalide")?;
    ensure!(
        !list.is_empty(),
        "Antigravity n'a retourné aucune suggestion"
    );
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

/// Real Antigravity-powered Mission Plan Generator: turns any French prompt + ProjectBrain into executable phases.
pub async fn compile_mission(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
    prompt: &str,
    creds: &AiCredentials,
) -> Result<CompiledMission> {
    ensure!(
        is_valid_provider(provider),
        "Seul Antigravity (agy · Compte Google) est actif."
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
         Generate an actionable step-by-step simulation plan as a single JSON object without markdown fences, with exact keys:\n\
         - summary (concise French summary string)\n\
         - actors (integer 1..500)\n\
         - heroes (integer 1..5)\n\
         - days (integer 0..30)\n\
         - useTimeWarp (boolean)\n\
         - runPentest (boolean)\n\
         - phases (array of 4..8 objects, each with: index (1..N), actor (string), kind (one of docker, playwright, api, race, swarm, timewarp, pentest), title (French), detail (precise French technical action referencing real operations/services from the project context), endpoint (nullable localhost URL or GraphQL/REST op name)).\n\
         Return ONLY valid JSON."
    );

    let raw = invoke_agy_raw(&ai_prompt, creds).await?;
    let parsed: AiCompiledPayload =
        serde_json::from_str(&raw).context("Format de plan Antigravity invalide")?;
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
            "name": format!("Plan IA Antigravity · {}", digest.project_name),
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
        provider: format!("agy ({})", creds.agy_model),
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
        is_valid_provider(provider),
        "Seul Antigravity (agy · Compte Google) est actif."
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
         Return strictly one JSON object without markdown fences, with keys: severity (low|medium|high|critical), rootCause (French), suggestedFix (French), checks (array of 2-3 short French verification steps).",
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
    let raw = invoke_agy_raw(&ai_prompt, creds).await?;
    let parsed: AiDiag =
        serde_json::from_str(&raw).context("Format diagnostic Antigravity invalide")?;
    Ok(Diagnosis {
        provider: format!("agy ({})", creds.agy_model),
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

/// Extracts a bounded, strictly redacted excerpt of auth-related GraphQL/OpenAPI types from any project root.
fn extract_auth_schema_hints(root: &Path, brain: &ProjectBrain) -> String {
    let keywords = [
        "auth", "login", "otp", "pin", "register", "signup", "token", "refresh", "totp", "session",
        "password", "profile", "admin",
    ];
    let mut hints = String::new();
    for rel in &brain.files {
        let lower = rel.to_lowercase();
        if !(lower.ends_with(".gql") || lower.ends_with(".graphql")) {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        let mut capture = false;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("input ") || trimmed.starts_with("type ") {
                let l = trimmed.to_lowercase();
                capture = keywords.iter().any(|k| l.contains(k));
            }
            if capture {
                hints.push_str(line);
                hints.push('\n');
                if trimmed == "}" {
                    capture = false;
                    hints.push('\n');
                }
                if hints.len() >= 3200 {
                    break;
                }
            }
        }
        if hints.len() >= 3200 {
            break;
        }
    }
    redact_inline(&hints)
}

/// Uses Antigravity (`agy`) to infer a 100% universal, executable `AuthRecipe` for ANY connected project.
pub async fn infer_auth_recipe(
    project: &Project,
    workspace_id: &str,
    root: &Path,
    brain: &ProjectBrain,
    running_containers: &[(String, Vec<u16>)],
    creds: &AiCredentials,
) -> Result<AuthRecipe> {
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );
    let keywords = [
        "auth", "login", "otp", "pin", "register", "signup", "token", "refresh", "totp", "session",
        "password", "profile", "admin", "verify", "me",
    ];
    let auth_gql_ops: Vec<String> = brain
        .graphql_ops
        .iter()
        .filter(|op| {
            let n = op.name.to_lowercase();
            keywords.iter().any(|k| n.contains(k))
        })
        .take(40)
        .map(|op| {
            redact_inline(&format!(
                "{} {}({}) -> {}",
                op.kind,
                op.name,
                op.args.join(", "),
                op.return_type
            ))
        })
        .collect();
    let auth_rest_routes: Vec<String> = brain
        .openapi_routes
        .iter()
        .filter(|r| {
            let p = format!("{} {}", r.path, r.summary).to_lowercase();
            keywords.iter().any(|k| p.contains(k))
        })
        .take(35)
        .map(|r| redact_inline(&format!("{} {} ({})", r.method, r.path, r.summary)))
        .collect();
    let containers_summary: Vec<String> = running_containers
        .iter()
        .map(|(name, ports)| format!("{name} ports={ports:?}"))
        .collect();
    let schema_hints = extract_auth_schema_hints(root, brain);

    let ai_prompt = format!(
        "You are RedStage Auth Architect. Inspect this redacted project metadata and produce ONE universal AuthRecipe JSON object (no markdown fences) that lets automated bots sign up, log in, refresh expired tokens, and optionally authenticate a privileged admin.\n\
         Workspace: {workspace_id}\n\
         Running Docker containers: {containers_summary:?}\n\
         Auth GraphQL operations: {auth_gql_ops:?}\n\
         Auth OpenAPI routes: {auth_rest_routes:?}\n\
         Schema input/output hints:\n{schema_hints}\n\n\
         Return STRICTLY one valid JSON object matching this exact schema:\n\
         {{\n\
           \"workspaceId\": \"{workspace_id}\",\n\
           \"name\": \"short descriptive recipe name\",\n\
           \"strategy\": \"rest-jwt | cookie-session | graphql-otp-pin | mfa-3fa | oauth2\",\n\
           \"authHeader\": \"Authorization\",\n\
           \"authScheme\": \"Bearer\",\n\
           \"otpSource\": null OR {{\"dockerContainer\":\"<server container name>\",\"regex\":\"(?i)otp[^\\\\n:]{{0,60}}:\\\\s*([0-9]{{4,10}})\",\"timeoutSecs\":15}},\n\
           \"identifierTemplate\": \"bot-{{{{n}}}}@redstage.local\",\n\
           \"defaultCredentials\": {{\"pin\":\"2468\"}} OR {{\"password\":\"RedStageDev123!\"}},\n\
           \"flows\": {{\n\
             \"signup\": [AuthStep...],\n\
             \"login\": [AuthStep...],\n\
             \"refresh\": [AuthStep...],\n\
             \"privileged_login\": [AuthStep...]\n\
           }}\n\
         }}\n\
         Each AuthStep has exact keys:\n\
         - name (string)\n\
         - method (\"POST\"|\"GET\")\n\
         - url (MUST be http://127.0.0.1:<port>/... using detected localhost ports)\n\
         - headers (object of string->string, e.g. {{\"Content-Type\":\"application/json\"}})\n\
         - body (string JSON payload; for GraphQL use valid JSON string like \"{{\\\"query\\\":\\\"mutation ...\\\"}}\"; available template vars: {{{{identifier}}}}, {{{{label}}}}, {{{{cred.password}}}}, {{{{cred.pin}}}}, {{{{cred.totpSecret}}}}, {{{{otp}}}}, {{{{totp}}}}, {{{{session.accessToken}}}}, {{{{session.refreshToken}}}})\n\
         - waitForOtp (boolean: true on the step that triggers a dev OTP log so RedStage captures {{{{otp}}}} from otpSource)\n\
         - extract (object mapping destination like \"session.accessToken\", \"session.refreshToken\", \"session.expiresAt\" to JSON pointer like \"/data/verifyOtp/accessToken\" or \"/access_token\" or \"cookie:sid\")\n\
         - optional (boolean: true for secondary setup steps like setQuickPin/createProfile that might already exist).\n\
         Return ONLY valid JSON."
    );

    let raw = invoke_agy_raw(&ai_prompt, creds).await?;
    let mut recipe: AuthRecipe =
        serde_json::from_str(&raw).context("Recette Auth JSON générée par Antigravity invalide")?;
    recipe.workspace_id = workspace_id.to_string();
    if recipe.name.trim().is_empty() {
        recipe.name = format!("Recette Auth IA · {workspace_id}");
    }
    recipe.source = format!("ai-detected ({})", creds.agy_model);

    // Enforce Scope Guard strictly on every URL emitted by the AI!
    let scope = Scope::local_only(60);
    for steps in recipe.flows.values() {
        for step in steps {
            scope.check(&step.url).with_context(|| {
                format!(
                    "URL hors périmètre local détectée dans la recette IA : {}",
                    step.url
                )
            })?;
        }
    }
    ensure!(
        !recipe.flows.is_empty(),
        "La recette Auth générée par Antigravity ne contient aucun flux"
    );
    Ok(recipe)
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
        assert_eq!(
            parse_response(&json!({"status":"SUCCESS","response":plan}))
                .unwrap()
                .actors,
            10
        );
        assert!(parse_response(&json!({"response":plan.replace("10","501")})).is_err());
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

        let extracted = extract_json_payload("Loaded...\n```json\n{\"ok\":true}\n```");
        assert_eq!(extracted, "{\"ok\":true}");
    }
}
