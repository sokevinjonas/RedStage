use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const SECRETS_PATH: &str = ".redstage/secrets.json";

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StoredSecrets {
    #[serde(default)]
    pub gemini_api_key: Option<String>,
    #[serde(default = "default_model")]
    pub gemini_model: String,
    #[serde(default)]
    pub persona_a_token: Option<String>,
    #[serde(default)]
    pub persona_b_token: Option<String>,
    #[serde(default)]
    pub admin_token: Option<String>,
    #[serde(default)]
    pub dev_totp_secret: Option<String>,
}

fn default_model() -> String {
    "gemini-2.5-flash".into()
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SecretsUpdate {
    /// `Some("")` clears the stored secret; `None` leaves it unchanged.
    #[serde(default)]
    pub gemini_api_key: Option<String>,
    #[serde(default)]
    pub gemini_model: Option<String>,
    #[serde(default)]
    pub persona_a_token: Option<String>,
    #[serde(default)]
    pub persona_b_token: Option<String>,
    #[serde(default)]
    pub admin_token: Option<String>,
    #[serde(default)]
    pub dev_totp_secret: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SecretsStatus {
    pub gemini_api_configured: bool,
    pub gemini_api_source: String,
    pub gemini_api_hint: Option<String>,
    pub gemini_model: String,
    pub gemini_cli_installed: bool,
    pub gemini_cli_authenticated: bool,
    pub gemini_cli_account_hint: Option<String>,
    pub gemini_cli_path: Option<String>,
    pub persona_a_configured: bool,
    pub persona_b_configured: bool,
    pub admin_token_configured: bool,
    pub dev_totp_configured: bool,
}

fn mask_hint(secret: &str) -> String {
    let trimmed = secret.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        "••••".into()
    } else {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}…{tail}")
    }
}

fn mask_email(email: &str) -> String {
    if let Some((user, domain)) = email.split_once('@') {
        let prefix: String = user.chars().take(2).collect();
        format!("{prefix}***@{domain}")
    } else {
        "compte connecté".into()
    }
}

fn find_in_path(bin: &str) -> Option<String> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

fn inspect_gemini_cli_auth() -> (bool, Option<String>) {
    let Some(home) = env::var_os("HOME") else {
        return (false, None);
    };
    let gemini_dir = PathBuf::from(home).join(".gemini");
    let oauth_creds = gemini_dir.join("oauth_creds.json");
    let accounts_file = gemini_dir.join("google_accounts.json");

    let active_email = fs::read_to_string(&accounts_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| v.get("active").and_then(|a| a.as_str()).map(str::to_string))
        .filter(|s| !s.trim().is_empty());

    let has_oauth = oauth_creds
        .metadata()
        .map(|m| m.is_file() && m.len() > 20)
        .unwrap_or(false);

    if has_oauth || active_email.is_some() {
        (true, active_email.map(|e| mask_email(&e)))
    } else {
        (false, None)
    }
}

pub fn load_secrets_sync() -> StoredSecrets {
    let path = Path::new(SECRETS_PATH);
    let Ok(raw) = fs::read_to_string(path) else {
        return StoredSecrets {
            gemini_model: default_model(),
            ..Default::default()
        };
    };
    let mut parsed =
        serde_json::from_str::<StoredSecrets>(&raw).unwrap_or_else(|_| StoredSecrets {
            gemini_model: default_model(),
            ..Default::default()
        });
    if parsed.gemini_model.trim().is_empty() {
        parsed.gemini_model = default_model();
    }
    parsed
}

pub fn effective_gemini_api_key(stored: &StoredSecrets) -> Option<(String, &'static str)> {
    if let Some(k) = stored
        .gemini_api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some((k.to_string(), "vault"));
    }
    if let Ok(env_k) = env::var("GEMINI_API_KEY")
        && !env_k.trim().is_empty()
    {
        return Some((env_k.trim().to_string(), "env"));
    }
    None
}

pub async fn load_secrets() -> StoredSecrets {
    tokio::task::spawn_blocking(load_secrets_sync)
        .await
        .unwrap_or_default()
}

pub async fn get_secrets_status() -> SecretsStatus {
    tokio::task::spawn_blocking(|| {
        let stored = load_secrets_sync();
        let (api_ok, api_src, api_hint) = match effective_gemini_api_key(&stored) {
            Some((k, src)) => (true, src.to_string(), Some(mask_hint(&k))),
            None => (false, "none".to_string(), None),
        };
        let cli_path = find_in_path("gemini");
        let cli_installed = cli_path.is_some();
        let (cli_auth, cli_hint) = if cli_installed {
            inspect_gemini_cli_auth()
        } else {
            (false, None)
        };
        SecretsStatus {
            gemini_api_configured: api_ok,
            gemini_api_source: api_src,
            gemini_api_hint: api_hint,
            gemini_model: stored.gemini_model,
            gemini_cli_installed: cli_installed,
            gemini_cli_authenticated: cli_auth,
            gemini_cli_account_hint: cli_hint,
            gemini_cli_path: cli_path,
            persona_a_configured: stored
                .persona_a_token
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            persona_b_configured: stored
                .persona_b_token
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            admin_token_configured: stored
                .admin_token
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            dev_totp_configured: stored
                .dev_totp_secret
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
        }
    })
    .await
    .unwrap_or_else(|_| SecretsStatus {
        gemini_api_configured: false,
        gemini_api_source: "none".into(),
        gemini_api_hint: None,
        gemini_model: default_model(),
        gemini_cli_installed: false,
        gemini_cli_authenticated: false,
        gemini_cli_account_hint: None,
        gemini_cli_path: None,
        persona_a_configured: false,
        persona_b_configured: false,
        admin_token_configured: false,
        dev_totp_configured: false,
    })
}

fn apply_opt(slot: &mut Option<String>, incoming: Option<String>) {
    if let Some(v) = incoming {
        let trimmed = v.trim();
        if trimmed.is_empty() {
            *slot = None;
        } else {
            *slot = Some(trimmed.to_string());
        }
    }
}

pub async fn update_secrets(patch: SecretsUpdate) -> Result<SecretsStatus> {
    tokio::task::spawn_blocking(move || -> Result<()> {
        let mut current = load_secrets_sync();
        apply_opt(&mut current.gemini_api_key, patch.gemini_api_key);
        if let Some(m) = patch.gemini_model {
            let trimmed = m.trim();
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
            {
                current.gemini_model = trimmed.to_string();
            }
        }
        apply_opt(&mut current.persona_a_token, patch.persona_a_token);
        apply_opt(&mut current.persona_b_token, patch.persona_b_token);
        apply_opt(&mut current.admin_token, patch.admin_token);
        apply_opt(&mut current.dev_totp_secret, patch.dev_totp_secret);

        let path = Path::new(SECRETS_PATH);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&current)?;
        fs::write(path, json)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    })
    .await??;
    Ok(get_secrets_status().await)
}
