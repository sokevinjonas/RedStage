use anyhow::{Context, Result, ensure};
use redstage_core::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub actors: u16,
    pub heroes: u8,
    pub days: u8,
}

impl Plan {
    pub fn validate(self) -> Result<Self> {
        ensure!(
            (1..=500).contains(&self.actors) && (2..=5).contains(&self.heroes) && self.days <= 30,
            "Plan hors limites"
        );
        Ok(self)
    }
}

fn local(prompt: &str) -> Result<Plan> {
    let numbers =
        regex::Regex::new(r"(?i)([0-9]+)\s*(sessions?|bots?|acteurs?|héros|navigateurs?|jours?)")?;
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
            Some('j') => plan.days = parts[1].parse()?,
            _ => plan.actors = parts[1].parse()?,
        }
    }
    ensure!(found, "Indiquer le nombre de sessions");
    plan.validate()
}

fn instruction(prompt: &str) -> Result<String> {
    let constraints = serde_json::to_string(&local(prompt)?)?;
    Ok(format!(
        "Return only one JSON object with integer fields actors (1-500), heroes (2-5), days (0-30) for this local session simulation. Keep requested values: {constraints}"
    ))
}

fn parse_response(provider: &str, response: &Value) -> Result<Plan> {
    let answer = match provider {
        "gemini-cli" => &response["response"],
        "gemini-api" => &response["candidates"][0]["content"]["parts"][0]["text"],
        _ => anyhow::bail!("Fournisseur inconnu"),
    };
    serde_json::from_str::<Plan>(answer.as_str().context("Réponse absente")?)?.validate()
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
    // Never forward repository files, logs or arbitrary user input to Gemini.
    let instruction = instruction(prompt)?;
    let answer = match provider {
        "gemini-cli" => {
            let mut cmd = tokio::process::Command::new("gemini");
            let output = tokio::time::timeout(
                Duration::from_secs(40),
                cmd.current_dir(std::env::temp_dir())
                    .args(["--prompt", &instruction, "--output-format", "json"])
                    .kill_on_drop(true)
                    .output(),
            )
            .await??;
            ensure!(output.status.success(), "Gemini CLI indisponible");
            serde_json::from_slice::<Value>(&output.stdout)?
        }
        "gemini-api" => {
            let key = std::env::var("GEMINI_API_KEY")?;
            let model = std::env::var("REDSTAGE_GEMINI_MODEL")
                .unwrap_or_else(|_| "gemini-2.5-flash".into());
            ensure!(
                model
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)),
                "Modèle invalide"
            );
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(40))
                .build()?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            );
            client
                .post(url)
                .header("x-goog-api-key", key)
                .json(&json!({
                    "contents":[{"parts":[{"text":instruction}]}],
                    "generationConfig":{"responseMimeType":"application/json"}
                }))
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?
        }
        _ => anyhow::bail!("Fournisseur inconnu"),
    };
    parse_response(provider, &answer)
}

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
    assert!(parse_response("gemini-cli", &json!({"response":plan.replace("10","501")})).is_err());
}

#[test]
fn limits() {
    let p = local("500 sessions avec 4 héros pendant 3 jours").unwrap();
    assert_eq!((p.actors, p.heroes, p.days), (500, 4, 3));
    assert!(local("501 sessions").is_err());
    assert!(
        serde_json::from_str::<Plan>(r#"{"actors":1,"heroes":2,"days":1,"command":"x"}"#).is_err()
    );
}
