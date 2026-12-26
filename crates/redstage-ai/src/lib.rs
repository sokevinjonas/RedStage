use anyhow::{Context, Result, bail, ensure};
use redstage_brain::ProjectBrain;
use redstage_core::{AuthRecipe, Project, Scope, redact_inline};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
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
    #[serde(default)]
    pub live_goal: String,
    #[serde(default)]
    pub needs_admin: bool,
    #[serde(default)]
    pub target_url: Option<String>,
    #[serde(default)]
    pub admin_url: Option<String>,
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

/// Strictly detects real Antigravity CLI authentication failures.
/// NEVER treats a successful (`exit 0`) JSON payload mentioning the word "login" as an auth failure.
fn is_agy_auth_failure(success: bool, stderr: &str, stdout: &str) -> bool {
    if success {
        return false;
    }
    let combined = format!("{stderr}\n{stdout}").to_lowercase();
    combined.contains("not authenticated")
        || combined.contains("unauthenticated")
        || combined.contains("sign in")
        || combined.contains("please log in")
        || combined.contains("please login")
        || combined.contains("auth required")
        || combined.contains("continue with google")
}

/// Calls Antigravity CLI (`agy`) in non-interactive JSON mode using the user's signed-in Google account.
pub async fn invoke_agy_raw(prompt_text: &str, creds: &AiCredentials) -> Result<String> {
    invoke_agy_with_dir(prompt_text, None, creds).await
}

/// Calls Antigravity CLI (`agy`), optionally exposing a single sandboxed temp directory (e.g. for Vision screenshot reads).
pub async fn invoke_agy_with_dir(
    prompt_text: &str,
    add_dir: Option<&Path>,
    creds: &AiCredentials,
) -> Result<String> {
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

    let mut args = vec![
        "--output-format".to_string(),
        "json".to_string(),
        "--disable-slash-commands".to_string(),
        "--print-timeout".to_string(),
        "100s".to_string(),
        "--model".to_string(),
        model,
    ];
    if let Some(dir) = add_dir {
        args.push("--add-dir".to_string());
        args.push(dir.to_string_lossy().to_string());
    }
    args.push(print_arg);

    let mut cmd = tokio::process::Command::new(bin);
    let output = tokio::time::timeout(
        Duration::from_secs(115),
        cmd.current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .args(&args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Délai dépassé sur Antigravity CLI (115 s)")??;

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    if is_agy_auth_failure(output.status.success(), &stderr_str, &stdout_str) {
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

fn format_project_map_excerpt(project_map_md: Option<&str>, max_chars: usize) -> String {
    let Some(raw) = project_map_md.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let clean = redact_inline(raw);
    let truncated: String = clean.chars().take(max_chars).collect();
    format!(
        "\nIMPORTED PROJECT MAP (.md — authoritative source of apps, URLs, roles, routes & business rules!):\n{truncated}\n"
    )
}

/// Real Antigravity-powered Smart Mission Suggestions grounded in the redacted ProjectBrain and optional imported Project Map.
pub async fn suggest_missions(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    project_map_md: Option<&str>,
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
    let map_block = format_project_map_excerpt(project_map_md, 6000);
    let prompt = format!(
        "You are RedStage AI Director. Based ONLY on this redacted project context JSON: {digest_json}\n{map_block}\
         Propose EXACTLY 12 diverse, precise, domain-specific French QA / live multi-bot simulation / UI Playwright / security mission prompts tailored to this exact project.\n\
         Spread them across all 5 categories (`lifecycle`, `race`, `realtime`, `ui`, `security`) so the user can pick 1 or combine several into a single complete mission.\n\
         Return ONLY a valid JSON array of 12 objects without markdown fences, with exact keys:\n\
         - id (short unique slug string)\n\
         - category (one of: lifecycle, race, realtime, ui, security)\n\
         - title (short French title, max 72 chars)\n\
         - prompt (clear actionable French instruction ready to execute or combine, 100-220 chars)\n\
         - actors (integer 1..500)\n\
         - heroes (integer 1..5)\n\
         - days (integer 0..14)\n\
         - modules (array of 2..4 short tags like Playwright, Swarm, Time-Warp, Race, Pentest, GraphQL, WS)."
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
        .take(12)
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

fn validate_pipeline_urls(val: &Value, scope: &Scope) -> bool {
    match val {
        Value::Object(map) => {
            if let Some(url) = map.get("url").and_then(|v| v.as_str())
                && scope.check(url).is_err()
            {
                return false;
            }
            map.values().all(|v| validate_pipeline_urls(v, scope))
        }
        Value::Array(arr) => arr.iter().all(|v| validate_pipeline_urls(v, scope)),
        _ => true,
    }
}

/// Real Antigravity-powered Mission Plan Generator: turns any French prompt + ProjectBrain into
/// human-readable phases AND a real, Scope-Guard-validated executable universal `suggestedPipeline`.
#[allow(clippy::too_many_arguments)]
pub async fn compile_mission(
    project: &Project,
    project_name: &str,
    root: Option<&Path>,
    brain: &ProjectBrain,
    project_map_md: Option<&str>,
    running_containers: &[(String, Vec<u16>)],
    has_auth_recipe: bool,
    provider: &str,
    prompt: &str,
    creds: &AiCredentials,
) -> Result<CompiledMission> {
    ensure!(
        is_valid_provider(provider),
        "Seul Antigravity (agy · Compte Google) est actif."
    );
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 4000,
        "Décris ta mission (1 à 4000 caractères)"
    );
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AiCompiledPayload {
        summary: String,
        #[serde(default)]
        live_goal: String,
        #[serde(default)]
        needs_admin: bool,
        #[serde(default)]
        target_url: Option<String>,
        #[serde(default)]
        admin_url: Option<String>,
        actors: u16,
        heroes: u8,
        days: u8,
        use_time_warp: bool,
        run_pentest: bool,
        phases: Vec<MissionPhase>,
        #[serde(default)]
        suggested_pipeline: Option<Value>,
    }

    let digest = build_brain_digest(project_name, brain);
    let digest_json = serde_json::to_string(&digest)?;
    let safe_user_prompt = redact_inline(prompt);

    // Collect schema types referenced by operations relevant to the user's prompt
    let prompt_words: Vec<String> = safe_user_prompt
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 4)
        .map(str::to_string)
        .collect();
    let mut ref_types = std::collections::HashSet::new();
    let mut matched_ops = Vec::new();
    for op in &brain.graphql_ops {
        let lower = op.name.to_lowercase();
        let hit = prompt_words.iter().any(|w| {
            lower.contains(w)
                || ((w.starts_with("profil") || w.starts_with("avatar"))
                    && (lower.contains("profile") || lower.contains("avatar")))
                || (w.starts_with("saison") && lower.contains("season"))
                || (w.starts_with("joueur")
                    && (lower.contains("profile") || lower.contains("user")))
                || (w.starts_with("compte")
                    && (lower.contains("otp")
                        || lower.contains("auth")
                        || lower.contains("profile")))
        });
        if !hit || matched_ops.len() >= 25 {
            continue;
        }
        let ret = op
            .return_type
            .trim_matches(|c: char| matches!(c, '[' | ']' | '!'));
        if !ret.is_empty() {
            ref_types.insert(ret.to_string());
        }
        for arg in &op.args {
            if let Some((_, ty)) = arg.split_once(':') {
                let clean = ty
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(|c: char| matches!(c, '[' | ']' | '!'));
                if !clean.is_empty() {
                    ref_types.insert(clean.to_string());
                }
            }
        }
        matched_ops.push(redact_inline(&format!(
            "{} {}({}) -> {}",
            op.kind,
            op.name,
            op.args.join(", "),
            op.return_type
        )));
    }
    let schema_hints = root
        .map(|r| extract_auth_schema_hints(r, brain, &ref_types))
        .unwrap_or_default();
    let map_block = format_project_map_excerpt(project_map_md, 10_000);
    let containers_summary: Vec<String> = running_containers
        .iter()
        .map(|(name, ports)| format!("{name} ports={ports:?}"))
        .collect();

    let ai_prompt = format!(
        "You are RedStage AI Director. Project context JSON (redacted): {digest_json}\n{map_block}\
         Running Docker containers: {containers_summary:?}\n\
         Has saved AuthRecipe for workspace `{project_name}`: {has_auth_recipe}\n\
         Matched GraphQL ops for this prompt: {matched_ops:?}\n\
         EXACT Schema input/output definitions (ONLY use fields that literally exist here!):\n{schema_hints}\n\
         User mission in French: {safe_user_prompt}\n\n\
         Generate an actionable step-by-step simulation plan AND a real executable `suggestedPipeline` JSON object (no markdown fences) with exact keys:\n\
         - summary (concise French summary string)\n\
         - needsAdmin (boolean: true ONLY if the user prompt explicitly mentions admin / back-office / staff / moderation actions; MUST be false if the prompt only describes player/client/public actions!)\n\
         - targetUrl (nullable string: exact localhost URL from the IMPORTED PROJECT MAP matching the main non-admin surface requested by the prompt — e.g. the user/client app URL for player missions, or the public landing/marketing URL for landing missions. Always preserve trailing slash or exact path.)\n\
         - adminUrl (nullable string: exact localhost URL of the admin/back-office surface from the IMPORTED PROJECT MAP ONLY when `needsAdmin` is true, else null)\n\
         - liveGoal (short concrete French UI instruction specifically for the Playwright Live browser to verify visually on `targetUrl` / `adminUrl` — distinct from bulk API bot creation! CRITICAL: follow the IMPORTED PROJECT MAP surfaces strictly; NEVER confuse landing/marketing URL with the player app URL, and NEVER confuse an admin port with the player app!)\n\
         - actors (integer 1..500)\n\
         - heroes (integer 1..5)\n\
         - days (integer 0..30)\n\
         - useTimeWarp (boolean)\n\
         - runPentest (boolean)\n\
         - phases (array of 4..8 objects, each with: index (1..N), actor (string), kind (one of docker, playwright, api, race, swarm, timewarp, pentest), title (French), detail (precise French technical action referencing real operations/services from the project context), endpoint (nullable localhost URL or GraphQL/REST op name))\n\
         - suggestedPipeline (object matching RedStage PipelineSpec: {{\"name\": \"...\", \"workspaceId\": \"{project_name}\", \"maxRps\": 60, \"allowlist\": [], \"variables\": {{}}, \"steps\": [...]}}).\n\
         Available universal step kinds in `suggestedPipeline.steps` (ALL urls MUST be http://127.0.0.1:<port>/...):\n\
         1. `botWave`: {{\"kind\":\"botWave\",\"name\":\"...\",\"workspaceId\":\"{project_name}\",\"role\":\"user\",\"count\":<1..500>,\"concurrency\":3,\"prefix\":\"sim\",\"postAuthSteps\":[{{\"name\":\"...\",\"method\":\"POST\",\"url\":\"http://127.0.0.1:<port>/...\",\"headers\":{{\"Content-Type\":\"application/json\"}},\"body\":\"...\",\"optional\":false}}]}} — use `botWave` whenever the user asks to create/sign up/simulate N users performing authenticated actions! CRITICAL: NEVER leave `postAuthSteps` empty when the user asks bots to customize/perform actions (such as choosing an avatar, updating profile, joining a season, creating an order) — put the exact domain mutation/endpoint (e.g. `updateProfile` if signup may already create a base profile) inside `postAuthSteps` using ONLY fields that exist in the schema above, and use `{{{{random:AVATAR_01|AVATAR_02|AVATAR_03|AVATAR_04|AVATAR_05|AVATAR_06|AVATAR_07|AVATAR_08|AVATAR_09|AVATAR_10|AVATAR_11|AVATAR_12|AVATAR_13|AVATAR_14|AVATAR_15|AVATAR_16}}}}` or any pipe-separated `{{{{random:OPT1|OPT2|...}}}}` whenever varied choices are requested. RedStage automatically attaches each bot's fresh Bearer/Cookie session and unique sticky virtual IP (`X-Forwarded-For`).\n\
         2. `graphql`: {{\"kind\":\"graphql\",\"name\":\"...\",\"url\":\"http://127.0.0.1:<port>/graphql\",\"query\":\"...\",\"headers\":{{}},\"extract\":{{}},\"assertNoErrors\":true}}\n\
         3. `http`: {{\"kind\":\"http\",\"name\":\"...\",\"method\":\"GET\",\"url\":\"http://127.0.0.1:<port>/...\",\"headers\":{{}},\"expectStatus\":200}}\n\
         4. `race`: {{\"kind\":\"race\",\"name\":\"...\",\"parallel\":10,\"method\":\"POST\",\"url\":\"...\",\"headers\":{{}},\"body\":\"...\"}}\n\
         5. `swarm`: {{\"kind\":\"swarm\",\"name\":\"...\",\"actors\":50,\"concurrency\":16,\"method\":\"POST\",\"url\":\"...\",\"headers\":{{}},\"body\":\"...\"}}\n\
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

    let scope = Scope::local_only(120);
    let suggested_pipeline = parsed.suggested_pipeline.filter(|pipe| {
        pipe.get("steps")
            .and_then(|s| s.as_array())
            .is_some_and(|arr| !arr.is_empty())
            && validate_pipeline_urls(pipe, &scope)
    });

    let live_goal = if !parsed.live_goal.trim().is_empty() {
        redact_inline(parsed.live_goal.trim())
    } else {
        let ui_steps: Vec<String> = phases
            .iter()
            .filter(|p| p.kind.eq_ignore_ascii_case("playwright"))
            .map(|p| format!("{} — {}", p.title, p.detail))
            .collect();
        if !ui_steps.is_empty() {
            ui_steps.join(" ; ")
        } else {
            format!(
                "Vérifier visuellement le résultat dans le navigateur sans erreur UI : {}",
                redact_inline(&parsed.summary)
            )
        }
    };

    let target_url = parsed
        .target_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty() && scope.check(u).is_ok());
    let admin_url = parsed
        .admin_url
        .map(|u| u.trim().to_string())
        .filter(|u| parsed.needs_admin && !u.is_empty() && scope.check(u).is_ok());

    Ok(CompiledMission {
        provider: format!("agy ({})", creds.agy_model),
        project_name: digest.project_name,
        summary: redact_inline(&parsed.summary),
        live_goal,
        needs_admin: parsed.needs_admin,
        target_url,
        admin_url,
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

/// Extracts exact, strictly redacted GraphQL input/output type definitions referenced by target operations.
fn extract_auth_schema_hints(
    root: &Path,
    brain: &ProjectBrain,
    referenced_types: &std::collections::HashSet<String>,
) -> String {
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
                let type_name = trimmed
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .trim_end_matches('{')
                    .trim();
                capture = referenced_types.contains(type_name);
            }
            if capture {
                hints.push_str(line);
                hints.push('\n');
                if trimmed == "}" {
                    capture = false;
                    hints.push('\n');
                }
                if hints.len() >= 5500 {
                    break;
                }
            }
        }
        if hints.len() >= 5500 {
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
        "password", "profile", "verify",
    ];
    let mut referenced_types = std::collections::HashSet::new();
    let mut auth_gql_ops: Vec<String> = Vec::new();
    for op in &brain.graphql_ops {
        let n = op.name.to_lowercase();
        if !keywords.iter().any(|k| n.contains(k)) {
            continue;
        }
        if auth_gql_ops.len() >= 35 {
            break;
        }
        let ret_clean = op
            .return_type
            .trim_matches(|c: char| matches!(c, '[' | ']' | '!'));
        if !ret_clean.is_empty() {
            referenced_types.insert(ret_clean.to_string());
        }
        for arg in &op.args {
            if let Some((_, ty)) = arg.split_once(':') {
                let clean = ty
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(|c: char| matches!(c, '[' | ']' | '!'));
                if !clean.is_empty() {
                    referenced_types.insert(clean.to_string());
                }
            }
        }
        auth_gql_ops.push(redact_inline(&format!(
            "{} {}({}) -> {}",
            op.kind,
            op.name,
            op.args.join(", "),
            op.return_type
        )));
    }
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
    let schema_hints = extract_auth_schema_hints(root, brain, &referenced_types);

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

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActionDecision {
    /// One of: `fill`, `click`, `click_xy`, `type_text`, `select`, `scroll`, `goto`, `switch_actor`, `wait`, `done`.
    pub action: String,
    #[serde(default)]
    pub element_id: Option<u32>,
    #[serde(default)]
    pub click_x: Option<f64>,
    #[serde(default)]
    pub click_y: Option<f64>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub scroll_y: Option<i32>,
    #[serde(default)]
    pub actor_index: Option<usize>,
    /// True if clicking/submitting this element triggers a dev OTP log that RedStage should intercept in Docker.
    #[serde(default)]
    pub wait_for_otp: bool,
    #[serde(default)]
    pub reason: String,
}

/// Autonomous Playwright AI Pilot decision engine powered by Antigravity (`agy`).
/// Supports both fast HTML DOM mode AND Vision mode (screenshot + normalized `click_xy` / `type_text`)
/// for Compose Multiplatform Wasm, Flutter Web, Canvas, or closed Shadow DOM apps.
/// Receives ONLY redacted metadata + placeholder names (ZERO raw passwords/tokens/OTPs).
#[allow(clippy::too_many_arguments)]
pub async fn decide_browser_action(
    project: &Project,
    goal: &str,
    actor_role: &str,
    allowed_origin: &str,
    has_actor_identity: bool,
    actor_urls: &[String],
    project_map_md: Option<&str>,
    dom_snapshot: &Value,
    screenshot_path: Option<&Path>,
    recent_network_errors: &[String],
    history: &[String],
    available_placeholders: &[String],
    has_otp_capture: bool,
    creds: &AiCredentials,
) -> Result<BrowserActionDecision> {
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé"
    );
    let safe_goal = redact_inline(goal);
    let safe_dom = redact_inline(&serde_json::to_string(dom_snapshot)?);
    let safe_hist: Vec<String> = history
        .iter()
        .rev()
        .take(10)
        .rev()
        .map(|h| redact_inline(h))
        .collect();
    let safe_net_errs: Vec<String> = recent_network_errors
        .iter()
        .rev()
        .take(6)
        .rev()
        .map(|e| redact_inline(e))
        .collect();
    let safe_actor_urls: Vec<String> = actor_urls.iter().map(|u| redact_inline(u)).collect();
    let map_block = format_project_map_excerpt(project_map_md, 4500);

    let vision_block = if let Some(img_path) = screenshot_path {
        format!(
            "\nVISION MODE ACTIVE (Canvas / Wasm / Compose / Flutter Web / Shadow DOM app):\n\
             READ the live browser screenshot file `{}` first!\n\
             Because there are NO standard HTML DOM buttons, you MUST pilot the UI visually using:\n\
             - `\"action\": \"click_xy\"` with normalized `\"clickX\"` (0.0..1.0 left→right) and `\"clickY\"` (0.0..1.0 top→bottom) pointing right at the center of the visible button/tab/input/link, plus a concise `\"label\"`.\n\
             - `\"action\": \"type_text\"` with `\"value\"` (use allowed placeholders if typing auth fields) and optional `\"submit\": true` ONLY AFTER you clicked an input field in the previous step. RedStage automatically clears the active input before typing to prevent duplicated text.\n\
             - `\"action\": \"scroll\"` with `\"scrollY\"` to explore lower sections.\n\
             - Do NOT switch tabs away from PIN login unless the PIN field clearly rejects keyboard input after clicking its exact center; verify the screenshot carefully first.\n",
            img_path.display()
        )
    } else {
        String::new()
    };

    let ai_prompt = format!(
        "You are RedStage Autonomous Browser Agent piloting a live Playwright browser.\n\
         User visual goal (French): {safe_goal}\n\
         Current actor role: {actor_role}\n\
         STRICT ORIGIN LOCK — current actor MUST stay on origin: `{allowed_origin}`. NEVER emit `goto` to any different host or port!\n\
         Configured identity exists in RedStage Secrets for this role: {has_actor_identity}\n\
         Open browser actor tabs (index -> URL): {safe_actor_urls:?}\n\
         Docker dev OTP capture available: {has_otp_capture}\n\
         ONLY placeholders you are allowed to emit inside `value` (NEVER invent placeholders outside this list!): {available_placeholders:?}\n\
         Recent HTTP/GraphQL errors on the page: {safe_net_errs:?}\n\
         Recent actions already executed: {safe_hist:?}\n\
         Current visible page DOM snapshot JSON: {safe_dom}\n\
         {map_block}{vision_block}\n\
         Choose the SINGLE best next browser action to progress toward the user goal.\n\
         CRITICAL RULES:\n\
         1. ORIGIN LOCK: Stay strictly inside `{allowed_origin}`. If the goal mentions a URL on another port, IGNORE that URL and continue inside `{allowed_origin}`.\n\
         2. If the current page is an authentication/login screen AND `Configured identity exists` is false: DO NOT invent fake emails/passwords and DO NOT fill the form! Either switch to another open actor tab via `switch_actor`, OR return `\"action\": \"done\"` explaining that the {actor_role} account must be configured in Secrets & Clés first.\n\
         3. NEVER use a placeholder (like `{{{{otp}}}}` or `{{{{totp}}}}`) unless it is explicitly listed in the allowed placeholders list above.\n\
         4. NEVER click destructive buttons (delete/purge/revoke/logout) unless explicitly requested in the goal.\n\
         5. NEVER repeat the exact same action/coordinates twice without screen progress — try a different element/tab, scroll, or return `\"action\": \"done\"`.\n\
         6. In DOM mode, prefer `fill` on empty inputs before `click` on submit buttons. If clicking a button requests an e-mail OTP code and `Docker dev OTP capture available` is true, set `\"waitForOtp\": true`.\n\
         7. If the goal is achieved, or cannot be progressed further on `{allowed_origin}`, return `\"action\": \"done\"` with a clear French summary.\n\
         Return STRICTLY one valid JSON object (no markdown fences) with keys:\n\
         {{\"action\":\"fill|click|click_xy|type_text|select|scroll|goto|switch_actor|wait|done\",\"elementId\":null|int,\"clickX\":null|float,\"clickY\":null|float,\"label\":null|string,\"value\":null|string,\"submit\":false,\"url\":null|string,\"scrollY\":null|int,\"actorIndex\":null|int,\"waitForOtp\":false,\"reason\":\"short French explanation\"}}"
    );

    let add_dir = screenshot_path.and_then(|p| p.parent());
    let raw = invoke_agy_with_dir(&ai_prompt, add_dir, creds).await?;
    let mut decision: BrowserActionDecision =
        serde_json::from_str(&raw).context("Décision Autopilot IA invalide")?;
    decision.action = decision.action.trim().to_lowercase();
    if let Some(x) = decision.click_x {
        decision.click_x = Some(x.clamp(0.01, 0.99));
    }
    if let Some(y) = decision.click_y {
        decision.click_y = Some(y.clamp(0.01, 0.99));
    }
    if decision.action == "goto"
        && let Some(ref u) = decision.url
    {
        Scope::local_only(60).check(u).with_context(|| {
            format!("Navigation IA refusée par Scope Guard hors localhost : {u}")
        })?;
    }
    decision.reason = redact_inline(&decision.reason);
    Ok(decision)
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FastScriptStep {
    /// One of: `goto`, `click_xy`, `type`, `scroll`, `wait`, `assert_url`.
    pub action: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub click_x: Option<f64>,
    #[serde(default)]
    pub click_y: Option<f64>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub scroll_y: Option<i32>,
    #[serde(default)]
    pub wait_ms: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FastScriptResult {
    pub provider: String,
    pub summary: String,
    pub source_used: bool,
    pub steps: Vec<FastScriptStep>,
    pub spec_ts: String,
}

/// One-shot Source-Code Playwright Generator (`agy --add-dir <project_root>`, strictly READ-ONLY).
/// Generates BOTH a typed replayable action sequence (`steps`) for the live Playwright monitor
/// AND an exportable `specTs` Playwright test file — 10x faster than step-by-step Vision calls.
#[allow(clippy::too_many_arguments)]
pub async fn generate_fast_script(
    project: &Project,
    goal: &str,
    target_url: &str,
    project_root: Option<&Path>,
    project_map_md: Option<&str>,
    creds: &AiCredentials,
) -> Result<FastScriptResult> {
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé"
    );
    let scope = Scope::local_only(60);
    scope
        .check(target_url)
        .with_context(|| format!("URL refusée par Scope Guard : {target_url}"))?;

    let safe_goal = redact_inline(goal);
    let map_block = format_project_map_excerpt(project_map_md, 7000);
    let source_note = if let Some(root) = project_root {
        format!(
            "Local project source directory attached READ-ONLY: `{}`.\n\
             Inspect routes, navigation bars, screens, buttons, and auth flow inside this directory to build an accurate, fast Playwright flow. NEVER modify, create, or delete any file in that directory!\n",
            root.display()
        )
    } else {
        "No local source directory available (remote/black-box mode). Rely strictly on the imported Project Map below.\n".to_string()
    };

    let ai_prompt = format!(
        "You are RedStage Playwright Script Engineer.\n\
         {source_note}\
         Target origin (STRICT ORIGIN LOCK): {target_url}\n\
         User goal (French): {safe_goal}\n\
         {map_block}\n\
         Produce a single concise, fast, deterministic Playwright flow (max 20 steps) that stays strictly inside `{target_url}`'s origin.\n\
         NOTE: RedStage may pre-authenticate the session via cookies/localStorage before replay, so focus steps on navigating the target screens and menus.\n\
         Return STRICTLY one valid JSON object (no markdown fences) with exact keys:\n\
         - summary (concise French summary)\n\
         - steps (array of objects: {{\"action\":\"goto|click_xy|type|scroll|wait\",\"label\":\"short French description\",\"url\":null|string,\"clickX\":null|float,\"clickY\":null|float,\"text\":null|string,\"submit\":false,\"scrollY\":null|int,\"waitMs\":null|int}})\n\
         - specTs (clean exportable TypeScript `@playwright/test` file matching the flow, using placeholders like `{{{{identifier}}}}` instead of any real secrets).\n\
         ALL `goto` URLs MUST stay on `{target_url}`'s exact host and port. NEVER output real passwords or tokens."
    );

    let raw = invoke_agy_with_dir(&ai_prompt, project_root, creds).await?;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RawFastScript {
        summary: String,
        #[serde(default)]
        steps: Vec<FastScriptStep>,
        #[serde(default)]
        spec_ts: String,
    }
    let parsed: RawFastScript =
        serde_json::from_str(&raw).context("Format de script rapide Antigravity invalide")?;
    ensure!(
        !parsed.steps.is_empty(),
        "Antigravity n'a généré aucune étape exécutable"
    );

    let target_origin = target_url
        .split_once("://")
        .and_then(|(sch, rest)| {
            rest.split(['/', '?', '#'])
                .next()
                .map(|a| format!("{}://{}", sch.to_lowercase(), a.to_lowercase()))
        })
        .unwrap_or_default();

    let mut clean_steps = Vec::new();
    for mut st in parsed.steps.into_iter().take(25) {
        st.action = st.action.trim().to_lowercase();
        st.label = redact_inline(&st.label);
        if let Some(ref u) = st.url {
            if scope.check(u).is_err() {
                continue;
            }
            let dest_origin = u
                .split_once("://")
                .and_then(|(sch, rest)| {
                    rest.split(['/', '?', '#'])
                        .next()
                        .map(|a| format!("{}://{}", sch.to_lowercase(), a.to_lowercase()))
                })
                .unwrap_or_default();
            if !target_origin.is_empty() && dest_origin != target_origin {
                continue;
            }
        }
        if let Some(x) = st.click_x {
            st.click_x = Some(x.clamp(0.01, 0.99));
        }
        if let Some(y) = st.click_y {
            st.click_y = Some(y.clamp(0.01, 0.99));
        }
        if let Some(ms) = st.wait_ms {
            st.wait_ms = Some(ms.clamp(100, 5000));
        }
        clean_steps.push(st);
    }
    ensure!(
        !clean_steps.is_empty(),
        "Aucune étape valide conservée après validation Origin Lock"
    );

    Ok(FastScriptResult {
        provider: format!("agy ({})", creds.agy_model),
        summary: redact_inline(&parsed.summary),
        source_used: project_root.is_some(),
        steps: clean_steps,
        spec_ts: redact_inline(&parsed.spec_ts),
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

        // Successful agy responses mentioning "login" MUST NOT trigger AUTH_REQUIRED!
        assert!(!is_agy_auth_failure(
            true,
            "",
            r#"{"response":"[{\"title\":\"Test loginWithPin\"}]"}"#
        ));
        assert!(is_agy_auth_failure(
            false,
            "Error: User is not authenticated. Please sign in.",
            ""
        ));
    }
}
