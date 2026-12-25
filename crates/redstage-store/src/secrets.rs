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
    #[serde(default = "default_agy_model")]
    pub agy_model: String,
    #[serde(default)]
    pub persona_a_token: Option<String>,
    #[serde(default)]
    pub persona_b_token: Option<String>,
    #[serde(default)]
    pub admin_token: Option<String>,
    #[serde(default)]
    pub dev_totp_secret: Option<String>,
}

fn default_agy_model() -> String {
    "gemini-helium-low".into()
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SecretsUpdate {
    #[serde(default)]
    pub agy_model: Option<String>,
    /// `Some("")` clears the stored secret; `None` leaves it unchanged.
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
    pub agy_installed: bool,
    pub agy_authenticated: bool,
    pub agy_path: Option<String>,
    pub agy_model: String,
    pub persona_a_configured: bool,
    pub persona_b_configured: bool,
    pub admin_token_configured: bool,
    pub dev_totp_configured: bool,
}

fn find_agy_binary() -> Option<String> {
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("agy");
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let base = PathBuf::from(home);
        for rel in [".local/bin/agy", ".gemini/bin/agy"] {
            let candidate = base.join(rel);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn inspect_agy_auth() -> bool {
    let Some(home) = env::var_os("HOME") else {
        return false;
    };
    let base = PathBuf::from(home).join(".gemini");
    let markers = [
        base.join("antigravity-cli/settings.json"),
        base.join("antigravity-cli/installation_id"),
        base.join("antigravity-cli/conversation_summaries.db"),
        base.join("antigravity/user_settings.pb"),
    ];
    markers.iter().any(|p| p.is_file())
}

pub fn load_secrets_sync() -> StoredSecrets {
    let path = Path::new(SECRETS_PATH);
    let Ok(raw) = fs::read_to_string(path) else {
        return StoredSecrets {
            agy_model: default_agy_model(),
            ..Default::default()
        };
    };
    let mut parsed =
        serde_json::from_str::<StoredSecrets>(&raw).unwrap_or_else(|_| StoredSecrets {
            agy_model: default_agy_model(),
            ..Default::default()
        });
    if parsed.agy_model.trim().is_empty() {
        parsed.agy_model = default_agy_model();
    }
    parsed
}

pub async fn load_secrets() -> StoredSecrets {
    tokio::task::spawn_blocking(load_secrets_sync)
        .await
        .unwrap_or_default()
}

pub async fn get_secrets_status() -> SecretsStatus {
    tokio::task::spawn_blocking(|| {
        let stored = load_secrets_sync();
        let agy_path = find_agy_binary();
        let agy_installed = agy_path.is_some();
        let agy_authenticated = agy_installed && inspect_agy_auth();
        SecretsStatus {
            agy_installed,
            agy_authenticated,
            agy_path,
            agy_model: stored.agy_model,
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
        agy_installed: false,
        agy_authenticated: false,
        agy_path: None,
        agy_model: default_agy_model(),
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
        if let Some(m) = patch.agy_model {
            let trimmed = m.trim();
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
            {
                current.agy_model = trimmed.to_string();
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
