use anyhow::{Context, Result, ensure};
use redstage_brain::ProjectBrain;
use redstage_core::{Project, redact_inline};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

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

/// Build a strictly redacted, bounded summary of ProjectBrain safe to pass to local or cloud LLMs.
pub fn build_brain_digest(project_name: &str, brain: &ProjectBrain) -> BrainDigest {
    let sample_graphql_ops: Vec<String> = brain
        .graphql_ops
        .iter()
        .take(45)
        .map(|op| redact_inline(&format!("{}.{}", op.kind, op.name)))
        .collect();
    let sample_openapi_routes: Vec<String> = brain
        .openapi_routes
        .iter()
        .take(25)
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
        .take(12)
        .map(|d| {
            let heads = d
                .headings
                .iter()
                .take(3)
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

fn local(prompt: &str) -> Result<Plan> {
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

fn extract_numbers_lenient(prompt: &str) -> Plan {
    local(prompt).unwrap_or(Plan {
        actors: 20,
        heroes: 2,
        days: 2,
    })
}

fn instruction(prompt: &str) -> Result<String> {
    let constraints = serde_json::to_string(&local(prompt)?)?;
    Ok(format!(
        "Return only one JSON object with integer fields actors (1-500), heroes (2-5), days (0-30) for this local session simulation. Keep requested values: {constraints}"
    ))
}

#[cfg(test)]
fn parse_response(provider: &str, response: &Value) -> Result<Plan> {
    let answer = match provider {
        "gemini-cli" => &response["response"],
        "gemini-api" => &response["candidates"][0]["content"]["parts"][0]["text"],
        _ => anyhow::bail!("Fournisseur inconnu"),
    };
    serde_json::from_str::<Plan>(answer.as_str().context("Réponse absente")?)?.validate()
}

fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim()
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim()
            .into()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim()
            .strip_suffix("```")
            .unwrap_or(rest)
            .trim()
            .into()
    } else {
        trimmed.into()
    }
}

async fn invoke_gemini_raw(provider: &str, prompt_text: &str) -> Result<String> {
    let safe_prompt = redact_inline(prompt_text);
    let answer = match provider {
        "gemini-cli" => {
            let mut cmd = tokio::process::Command::new("gemini");
            let output = tokio::time::timeout(
                Duration::from_secs(45),
                cmd.current_dir(std::env::temp_dir())
                    .args(["--prompt", &safe_prompt, "--output-format", "json"])
                    .kill_on_drop(true)
                    .output(),
            )
            .await??;
            ensure!(output.status.success(), "Gemini CLI indisponible");
            serde_json::from_slice::<Value>(&output.stdout)?
        }
        "gemini-api" => {
            let key = std::env::var("GEMINI_API_KEY").context("Variable GEMINI_API_KEY absente")?;
            let model = std::env::var("REDSTAGE_GEMINI_MODEL")
                .unwrap_or_else(|_| "gemini-2.5-flash".into());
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
            client
                .post(url)
                .header("x-goog-api-key", key)
                .json(&json!({
                    "contents": [{"parts": [{"text": safe_prompt}]}],
                    "generationConfig": {"responseMimeType": "application/json"}
                }))
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?
        }
        _ => anyhow::bail!("Fournisseur inconnu"),
    };

    let raw = match provider {
        "gemini-cli" => answer["response"].as_str(),
        "gemini-api" => answer["candidates"][0]["content"]["parts"][0]["text"].as_str(),
        _ => None,
    }
    .context("Réponse JSON Gemini vide")?;
    Ok(strip_code_fences(raw))
}

pub async fn compile(project: &Project, provider: &str, prompt: &str) -> Result<Plan> {
    ensure!(
        !prompt.is_empty() && prompt.len() <= 800,
        "Mission invalide"
    );
    if provider == "local" {
        return local(prompt);
    }
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur désactivé"
    );
    let instruction = instruction(prompt)?;
    let raw = invoke_gemini_raw(provider, &instruction).await?;
    serde_json::from_str::<Plan>(&raw)?.validate()
}

fn heuristic_suggestions(digest: &BrainDigest) -> Vec<MissionSuggestion> {
    let joined_ops = digest.sample_graphql_ops.join(" ").to_lowercase();
    let joined_docs = digest.doc_topics.join(" ").to_lowercase();
    let is_ligeo = joined_ops.contains("acceptduel")
        || joined_ops.contains("admincreateseason")
        || joined_docs.contains("ligeo")
        || digest.project_name.to_lowercase().contains("ligeo");

    if is_ligeo {
        return vec![
            MissionSuggestion {
                id: "ligeo-season-e2e".into(),
                category: "lifecycle".into(),
                title: "Cycle complet Saison FC Mobile (Admin + 100 bots + Time-Warp)".into(),
                prompt: "L'admin crée une saison FC Mobile pour dans 4 jours, 100 joueurs s'inscrivent avec 3 héros Playwright visibles, Time-Warp +4 jours, journées de match + 1 litige Bob IA puis clôture et audit sécurité.".into(),
                actors: 100,
                heroes: 3,
                days: 4,
                modules: vec!["Docker Snapshot".into(), "Playwright Live".into(), "Swarm ×100".into(), "Time-Warp +4j".into(), "Pentest".into()],
            },
            MissionSuggestion {
                id: "ligeo-withdraw-race".into(),
                category: "race".into(),
                title: "Stress-test financier : Race ×10 retraits & intégrité ledger IGO".into(),
                prompt: "Simuler 50 utilisateurs, déclencher 10 requêtes simultanées sur les endpoints GraphQL critiques, vérifier 0 double-dépense et 0 erreur 500 dans les logs Docker.".into(),
                actors: 50,
                heroes: 2,
                days: 0,
                modules: vec!["Race ×10".into(), "Swarm ×50".into(), "Docker Logs".into()],
            },
            MissionSuggestion {
                id: "ligeo-duel-salon-ws".into(),
                category: "realtime".into(),
                title: "Duels 1v1 & Salon Temps Réel WebSocket multi-acteurs".into(),
                prompt: "Ouvrir 3 héros Playwright (Admin + 2 joueurs mobiles) et 40 bots sur le salon eFootball, tester la propagation WebSocket, la modération Admin et l'isolation inter-jeux.".into(),
                actors: 40,
                heroes: 3,
                days: 1,
                modules: vec!["Playwright ×3".into(), "WebSocket".into(), "Docker Watch".into()],
            },
            MissionSuggestion {
                id: "ligeo-pentest-p0".into(),
                category: "security".into(),
                title: "Audit Sécurité Complet : BOLA/IDOR, BFLA Admin, GraphQL & PII /verify".into(),
                prompt: "Auditer GraphQL :3000, Landing :8090/verify et Admin :5173 avec 20 sessions : vérifier blocage anonyme, JWT alg:none, Alias Batching > 10, CORS, CSP et zéro fuite PII.".into(),
                actors: 20,
                heroes: 2,
                days: 0,
                modules: vec!["Pentest 6 Suites".into(), "SARIF 2.1.0".into(), "PoC cURL".into()],
            },
        ];
    }

    let api_label = if digest.graphql_count > 0 {
        format!("GraphQL ({} opérations)", digest.graphql_count)
    } else if digest.openapi_count > 0 {
        format!("REST OpenAPI ({} routes)", digest.openapi_count)
    } else {
        "API locale".into()
    };

    vec![
        MissionSuggestion {
            id: "generic-e2e".into(),
            category: "lifecycle".into(),
            title: format!(
                "Simulation E2E {} (50 bots + 2 héros Playwright)",
                digest.project_name
            ),
            prompt: format!(
                "Lancer 50 utilisateurs virtuels et 2 héros Playwright sur {} ({}), avancer de 2 jours avec Time-Warp et vérifier 0 erreur 500 dans Docker.",
                digest.project_name, api_label
            ),
            actors: 50,
            heroes: 2,
            days: 2,
            modules: vec![
                "Playwright Live".into(),
                "Swarm ×50".into(),
                "Time-Warp".into(),
            ],
        },
        MissionSuggestion {
            id: "generic-race".into(),
            category: "race".into(),
            title: "Test concurrence parallèle (Barrière RACE ×10 + latence P95)".into(),
            prompt: format!(
                "Tester la tenue en concurrence de {} avec 10 appels simultanés et 100 bots virtuels pour mesurer P50/P95/P99 et l'absence de deadlock.",
                digest.project_name
            ),
            actors: 100,
            heroes: 2,
            days: 0,
            modules: vec!["Race ×10".into(), "Swarm ×100".into()],
        },
        MissionSuggestion {
            id: "generic-pentest".into(),
            category: "security".into(),
            title: "Audit Défensif OWASP 6 suites + Export SARIF".into(),
            prompt: format!(
                "Exécuter l'audit défensif complet sur {} (accès anonyme, JWT alg:none, CORS, headers CSP, XSS/SQLi sûres, fuite PII) avec 10 sessions.",
                digest.project_name
            ),
            actors: 10,
            heroes: 2,
            days: 0,
            modules: vec!["Pentest 6 Suites".into(), "SARIF".into()],
        },
    ]
}

pub async fn suggest_missions(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
) -> Result<Vec<MissionSuggestion>> {
    let digest = build_brain_digest(project_name, brain);
    let fallback = heuristic_suggestions(&digest);
    if provider == "local" {
        return Ok(fallback);
    }
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );
    let digest_json = serde_json::to_string(&digest)?;
    let prompt = format!(
        "You are RedStage AI Director. Based ONLY on this redacted project context JSON: {digest_json}\n\
         Return a JSON array of 4 precise, domain-specific French QA/simulation/security mission suggestions.\n\
         Each item must have exact keys: id (string), category (one of lifecycle, race, realtime, security), \
         title (string, max 80 chars), prompt (string, max 240 chars), actors (int 10-500), heroes (int 2-5), days (int 0-14), modules (array of 2-4 short labels). Return valid JSON array only."
    );
    match invoke_gemini_raw(provider, &prompt).await {
        Ok(raw) => {
            if let Ok(list) = serde_json::from_str::<Vec<MissionSuggestion>>(&raw)
                && !list.is_empty()
            {
                let bounded: Vec<MissionSuggestion> = list
                    .into_iter()
                    .take(6)
                    .map(|mut s| {
                        s.actors = s.actors.clamp(1, 500);
                        s.heroes = s.heroes.clamp(1, 5);
                        s.days = s.days.min(30);
                        s
                    })
                    .collect();
                return Ok(bounded);
            }
            Ok(fallback)
        }
        Err(_) => Ok(fallback),
    }
}

fn build_heuristic_mission(provider: &str, digest: &BrainDigest, prompt: &str) -> CompiledMission {
    let base = extract_numbers_lenient(prompt);
    let lower = prompt.to_lowercase();
    let use_time_warp = base.days > 0
        || lower.contains("jour")
        || lower.contains("date")
        || lower.contains("time-warp")
        || lower.contains("saison");
    let run_pentest = lower.contains("pentest")
        || lower.contains("sécurité")
        || lower.contains("securite")
        || lower.contains("audit")
        || lower.contains("idor")
        || lower.contains("xss");
    let has_graphql = digest.graphql_count > 0;
    let is_ligeo = digest.project_name.to_lowercase().contains("ligeo")
        || digest
            .sample_graphql_ops
            .iter()
            .any(|o| o.contains("publicSiteConfig"));

    let mut phases = vec![
        MissionPhase {
            index: 1,
            actor: "Docker Supervisor".into(),
            kind: "docker".into(),
            title: "Vérification conteneurs Healthy & Snapshot DB".into(),
            detail: format!(
                "Contrôle des {} services détectés et sauvegarde préventive avant simulation.",
                digest.compose_services.len().max(1)
            ),
            endpoint: Some("/api/docker".into()),
        },
        MissionPhase {
            index: 2,
            actor: "Admin Bot (Playwright)".into(),
            kind: "playwright".into(),
            title: if lower.contains("saison") {
                "Administration & création de la saison".into()
            } else {
                "Initialisation & contrôle interface Admin / Web".into()
            },
            detail: format!(
                "{} héros Playwright ouverts en contextes isolés avec capture réseau & console.",
                base.heroes
            ),
            endpoint: Some(if is_ligeo {
                "http://127.0.0.1:5173/".into()
            } else {
                "http://127.0.0.1:8090/".into()
            }),
        },
        MissionPhase {
            index: 3,
            actor: format!("Swarm ×{} Virtual Bots", base.actors),
            kind: "swarm".into(),
            title: format!("Montée en charge {} acteurs concurrents", base.actors),
            detail: if has_graphql {
                format!(
                    "Exécution concurrente sur GraphQL ({} opérations indexées) avec mesure P50/P95/P99.",
                    digest.graphql_count
                )
            } else {
                "Exécution concurrente HTTP/REST avec mesure P50/P95/P99.".into()
            },
            endpoint: Some(if is_ligeo {
                "http://127.0.0.1:3000/graphql".into()
            } else {
                "http://127.0.0.1:44100/graphql".into()
            }),
        },
    ];

    if use_time_warp {
        let d = base.days.max(1);
        phases.push(MissionPhase {
            index: phases.len() + 1,
            actor: "Time-Warp Engine".into(),
            kind: "timewarp".into(),
            title: format!("Avance temporelle +{d} jour(s) (DB + Horloge Chromium)"),
            detail:
                "Décalage atomique des colonnes temporelles Postgres + synchronisation page.clock."
                    .into(),
            endpoint: Some("/api/docker/timewarp".into()),
        });
    }

    if lower.contains("race") || lower.contains("retrait") || lower.contains("simultan") {
        phases.push(MissionPhase {
            index: phases.len() + 1,
            actor: "Race Barrier ×10".into(),
            kind: "race".into(),
            title: "Rafale concurrence synchronisée ×10".into(),
            detail: "Déclenchement barrière Tokio simultané pour vérifier l'idempotence et l'absence de double-dépense.".into(),
            endpoint: Some(if is_ligeo {
                "http://127.0.0.1:3000/graphql".into()
            } else {
                "http://127.0.0.1:44100/session".into()
            }),
        });
    }

    if run_pentest {
        phases.push(MissionPhase {
            index: phases.len() + 1,
            actor: "Pentest Défensif".into(),
            kind: "pentest".into(),
            title: "Audit actif 6 suites OWASP & export SARIF".into(),
            detail: "Contrôles non destructifs BOLA/Auth/GraphQL/CORS/XSS/PII + PoC cURL.".into(),
            endpoint: Some("/api/pentest/run".into()),
        });
    }

    let suggested_pipeline = if is_ligeo {
        Some(json!({
            "name": format!("Mission IA · {}", digest.project_name),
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
                    "name": format!("Foule {} Virtual Bots", base.actors.min(100)),
                    "actors": base.actors.min(100),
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

    CompiledMission {
        provider: provider.into(),
        project_name: digest.project_name.clone(),
        summary: format!(
            "{} phases compilées pour {} ({} bots virtuels, {} héros Playwright, +{}j)",
            phases.len(),
            digest.project_name,
            base.actors,
            base.heroes,
            if use_time_warp { base.days.max(1) } else { 0 }
        ),
        actors: base.actors,
        heroes: base.heroes,
        days: if use_time_warp { base.days.max(1) } else { 0 },
        use_time_warp,
        run_pentest,
        phases,
        suggested_pipeline,
    }
}

pub async fn compile_mission(
    project: &Project,
    project_name: &str,
    brain: &ProjectBrain,
    provider: &str,
    prompt: &str,
) -> Result<CompiledMission> {
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 1200,
        "Mission vide ou trop longue (max 1200 caractères)"
    );
    let digest = build_brain_digest(project_name, brain);
    let mut mission = build_heuristic_mission(provider, &digest, prompt);
    if provider == "local" {
        return Ok(mission);
    }
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé dans l'allowlist"
    );

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AiCompiledOverride {
        summary: String,
        actors: u16,
        heroes: u8,
        days: u8,
        use_time_warp: bool,
        run_pentest: bool,
        phases: Vec<MissionPhase>,
    }

    let digest_json = serde_json::to_string(&digest)?;
    let safe_user_prompt = redact_inline(prompt);
    let ai_prompt = format!(
        "You are RedStage AI Director. Project context JSON (redacted): {digest_json}\n\
         User mission in French: {safe_user_prompt}\n\
         Compile this mission into a strict JSON object with keys: \
         summary (French string), actors (int 1-500), heroes (int 1-5), days (int 0-30), \
         useTimeWarp (bool), runPentest (bool), phases (array of 3-7 objects with index, actor, kind in [docker,playwright,api,race,swarm,timewarp,pentest], title, detail, endpoint nullable). \
         Use ONLY real localhost endpoints or operations from the context. Return valid JSON only."
    );

    if let Ok(raw) = invoke_gemini_raw(provider, &ai_prompt).await
        && let Ok(parsed) = serde_json::from_str::<AiCompiledOverride>(&raw)
        && !parsed.phases.is_empty()
    {
        mission.summary = redact_inline(&parsed.summary);
        mission.actors = parsed.actors.clamp(1, 500);
        mission.heroes = parsed.heroes.clamp(1, 5);
        mission.days = parsed.days.min(30);
        mission.use_time_warp = parsed.use_time_warp;
        mission.run_pentest = parsed.run_pentest;
        mission.phases = parsed
            .phases
            .into_iter()
            .take(8)
            .enumerate()
            .map(|(i, mut p)| {
                p.index = i + 1;
                p.title = redact_inline(&p.title);
                p.detail = redact_inline(&p.detail);
                p
            })
            .collect();
    }
    Ok(mission)
}

pub async fn diagnose_issue(
    project: &Project,
    provider: &str,
    error_text: &str,
    docker_logs: &[String],
    target_url: Option<&str>,
) -> Result<Diagnosis> {
    let safe_err = redact_inline(error_text);
    let safe_logs: Vec<String> = docker_logs
        .iter()
        .take(15)
        .map(|l| redact_inline(l))
        .collect();
    let combined = format!("{} {}", safe_err, safe_logs.join(" ")).to_lowercase();

    let heuristic = if combined.contains("column") && combined.contains("does not exist") {
        Diagnosis {
            provider: provider.into(),
            severity: "high".into(),
            root_cause: "Décalage entre le schéma ORM/entité et les colonnes réelles PostgreSQL (migration manquante ou camelCase/snake_case).".into(),
            suggested_fix: "Vérifier le nom de colonne SQL (`@Column({ name: '...' })`) et exécuter les migrations en attente.".into(),
            checks: vec!["Exécuter migration:run".into(), "Comparer entity.ts vs \\d table dans Postgres".into()],
        }
    } else if combined.contains("csp")
        || combined.contains("content-security-policy")
        || combined.contains("nosniff")
    {
        Diagnosis {
            provider: provider.into(),
            severity: "medium".into(),
            root_cause: "En-têtes de sécurité HTTP (CSP, X-Content-Type-Options, X-Frame-Options) absents du reverse proxy local ou du serveur.".into(),
            suggested_fix: "Ajouter les directives `header` dans Caddyfile/Nginx ou activer Helmet sur le serveur.".into(),
            checks: vec!["Vérifier curl -sI sur la route".into(), "Relancer la suite Headers dans RS-04".into()],
        }
    } else if combined.contains("401")
        || combined.contains("403")
        || combined.contains("unauthenticated")
    {
        Diagnosis {
            provider: provider.into(),
            severity: "medium".into(),
            root_cause: "Requête rejetée par la couche d'authentification ou d'autorisation (session expirée, rôle insuffisant ou en-tête manquant).".into(),
            suggested_fix: "Vérifier le jeton du Persona actif, le cookie de session et les rôles requis par l'endpoint.".into(),
            checks: vec!["Contrôler l'étape Login du pipeline".into(), "Vérifier les logs du conteneur serveur".into()],
        }
    } else if combined.contains("500") || combined.contains("exception") {
        Diagnosis {
            provider: provider.into(),
            severity: "critical".into(),
            root_cause: "Exception serveur non gérée (HTTP 500) détectée durant la simulation.".into(),
            suggested_fix: "Corréler l'horodatage exact de la requête dans le Terminal Live avec la pile d'erreur du conteneur backend.".into(),
            checks: vec!["Ouvrir Logs du conteneur backend dans RS-01".into(), "Rejouer la requête isolée dans RS-03".into()],
        }
    } else {
        Diagnosis {
            provider: provider.into(),
            severity: "low".into(),
            root_cause: format!("Anomalie observée : {}", safe_err.chars().take(180).collect::<String>()),
            suggested_fix: "Vérifier la disponibilité des conteneurs Docker, la conformité du payload au schéma API et les logs navigateur.".into(),
            checks: vec!["Scanner Docker dans RS-01".into(), "Inspecter l'onglet Réseau/Console dans RS-02".into()],
        }
    };

    if provider == "local" {
        return Ok(heuristic);
    }
    ensure!(
        project.cli.allowlist.iter().any(|s| s == "gemini-plan"),
        "Fournisseur IA désactivé"
    );

    let ai_prompt = format!(
        "You are RedStage Root-Cause Analyst. Target: {}. Error: {safe_err}. Redacted Docker logs: {:?}.\n\
         Return strict JSON object with keys: severity (low|medium|high|critical), rootCause (French), suggestedFix (French), checks (array of 2-3 short French verification steps).",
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
    if let Ok(raw) = invoke_gemini_raw(provider, &ai_prompt).await
        && let Ok(parsed) = serde_json::from_str::<AiDiag>(&raw)
    {
        return Ok(Diagnosis {
            provider: provider.into(),
            severity: parsed.severity,
            root_cause: redact_inline(&parsed.root_cause),
            suggested_fix: redact_inline(&parsed.suggested_fix),
            checks: parsed
                .checks
                .into_iter()
                .map(|c| redact_inline(&c))
                .collect(),
        });
    }
    Ok(heuristic)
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
        let p = local("500 sessions avec 4 héros pendant 3 jours").unwrap();
        assert_eq!((p.actors, p.heroes, p.days), (500, 4, 3));
        assert!(local("501 sessions").is_err());
        assert!(
            serde_json::from_str::<Plan>(r#"{"actors":1,"heroes":2,"days":1,"command":"x"}"#)
                .is_err()
        );
    }

    #[test]
    fn brain_digest_redacts_canary_secrets_and_generates_context_suggestions() {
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
        brain.graphql_ops.push(GraphqlOp {
            kind: "Query".into(),
            name: "publicSiteConfig".into(),
            args: vec![],
            return_type: "PublicSiteConfig!".into(),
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

        let suggestions = heuristic_suggestions(&digest);
        assert!(suggestions.len() >= 4);
        assert!(suggestions[0].title.contains("Saison"));

        let compiled = build_heuristic_mission(
            "local",
            &digest,
            "Crée une saison pour dans 4 jours avec 120 joueurs, 3 héros, race retraits et audit sécurité",
        );
        assert_eq!(compiled.actors, 120);
        assert_eq!(compiled.heroes, 3);
        assert_eq!(compiled.days, 4);
        assert!(compiled.use_time_warp);
        assert!(compiled.run_pentest);
        assert!(compiled.phases.len() >= 5);
        assert!(compiled.suggested_pipeline.is_some());
    }
}
