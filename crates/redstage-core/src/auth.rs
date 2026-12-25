use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_otp_regex() -> String {
    r"(?i)(?:otp|code|token)[^\n:]{0,60}:\s*([0-9A-Za-z]{4,12})".into()
}

fn default_otp_timeout() -> u64 {
    15
}

fn default_post() -> String {
    "POST".into()
}

fn default_auth_header() -> String {
    "Authorization".into()
}

fn default_auth_scheme() -> String {
    "Bearer".into()
}

fn default_identifier_template() -> String {
    "bot-{{n}}@redstage.local".into()
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OtpSource {
    /// Docker container whose dev logs emit OTP / verification codes.
    #[serde(default)]
    pub docker_container: String,
    /// Regex whose capture group 1 extracts the OTP / code.
    #[serde(default = "default_otp_regex")]
    pub regex: String,
    /// Maximum seconds to wait for the OTP log line.
    #[serde(default = "default_otp_timeout")]
    pub timeout_secs: u64,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AuthStep {
    pub name: String,
    #[serde(default = "default_post")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    /// Capture an OTP from `recipe.otp_source` immediately after this request succeeds.
    #[serde(default)]
    pub wait_for_otp: bool,
    /// Extract values into session/vars: destination (`session.accessToken`, `session.refreshToken`,
    /// `session.expiresAt`, `vars.<key>`) -> selector (JSON pointer `/...`, `cookie:<name>`, `header:<name>`).
    #[serde(default)]
    pub extract: BTreeMap<String, String>,
    /// Ignore errors for idempotent bootstrap steps (e.g. signup when account already exists).
    #[serde(default)]
    pub optional: bool,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AuthRecipe {
    pub workspace_id: String,
    pub name: String,
    #[serde(default)]
    pub strategy: String,
    #[serde(default = "default_auth_header")]
    pub auth_header: String,
    #[serde(default = "default_auth_scheme")]
    pub auth_scheme: String,
    #[serde(default)]
    pub otp_source: Option<OtpSource>,
    /// Named generic flows: e.g. `signup`, `login`, `refresh`, `privileged_login`.
    #[serde(default)]
    pub flows: BTreeMap<String, Vec<AuthStep>>,
    /// Generic default credentials assigned when provisioning new identities (e.g. `password`, `pin`).
    #[serde(default)]
    pub default_credentials: BTreeMap<String, String>,
    /// Identifier template for provisioned bots (e.g. `bot-{{n}}@redstage.local`).
    #[serde(default = "default_identifier_template")]
    pub identifier_template: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySession {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub auth_header: Option<String>,
    #[serde(default)]
    pub auth_scheme: Option<String>,
    #[serde(default)]
    pub cookies: BTreeMap<String, String>,
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

impl IdentitySession {
    pub fn has_auth(&self) -> bool {
        self.access_token
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || !self.cookies.is_empty()
    }

    /// Formats the primary auth header `(header_name, header_value)` if an access token is present.
    pub fn bearer_or_header(&self) -> Option<(String, String)> {
        let token = self
            .access_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let header = self
            .auth_header
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Authorization")
            .to_string();
        let scheme = self.auth_scheme.as_deref().unwrap_or("Bearer").trim();
        let value = if scheme.is_empty() {
            token.to_string()
        } else {
            format!("{scheme} {token}")
        };
        Some((header, value))
    }

    pub fn cookie_header(&self) -> Option<String> {
        if self.cookies.is_empty() {
            return None;
        }
        Some(
            self.cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IdentityRecord {
    pub id: String,
    pub workspace_id: String,
    pub role: String,
    pub label: String,
    pub identifier: String,
    pub credentials: BTreeMap<String, String>,
    pub session: IdentitySession,
    pub expires_at: Option<i64>,
    pub status: String,
    pub last_error: Option<String>,
    pub last_auth_at: Option<i64>,
    pub created_at: i64,
}

impl IdentityRecord {
    pub fn is_fresh(&self, now_unix: i64, skew_secs: i64) -> bool {
        if !self.session.has_auth() {
            return false;
        }
        match self.expires_at {
            Some(exp) => exp > now_unix + skew_secs,
            None => self.status == "active",
        }
    }

    /// Safe projection for Studio UI and API responses — NEVER leaks raw secrets or tokens.
    pub fn to_public(&self, now_unix: i64) -> IdentityPublic {
        let expires_in_secs = self.expires_at.map(|exp| exp - now_unix);
        let computed_status = if !self.session.has_auth() {
            if self.status == "error" {
                "error".into()
            } else {
                "pending".into()
            }
        } else if let Some(rem) = expires_in_secs {
            if rem <= 0 {
                "expired".into()
            } else {
                "active".into()
            }
        } else {
            self.status.clone()
        };
        IdentityPublic {
            id: self.id.clone(),
            workspace_id: self.workspace_id.clone(),
            role: self.role.clone(),
            label: self.label.clone(),
            identifier: self.identifier.clone(),
            credential_keys: self.credentials.keys().cloned().collect(),
            has_session: self.session.has_auth(),
            has_refresh_token: self
                .session
                .refresh_token
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            cookie_count: self.session.cookies.len(),
            expires_at: self.expires_at,
            expires_in_secs,
            status: computed_status,
            last_error: self.last_error.clone(),
            last_auth_at: self.last_auth_at,
            created_at: self.created_at,
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IdentityPublic {
    pub id: String,
    pub workspace_id: String,
    pub role: String,
    pub label: String,
    pub identifier: String,
    pub credential_keys: Vec<String>,
    pub has_session: bool,
    pub has_refresh_token: bool,
    pub cookie_count: usize,
    pub expires_at: Option<i64>,
    pub expires_in_secs: Option<i64>,
    pub status: String,
    pub last_error: Option<String>,
    pub last_auth_at: Option<i64>,
    pub created_at: i64,
}
