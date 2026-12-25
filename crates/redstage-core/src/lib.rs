pub mod auth;
pub use auth::{AuthRecipe, AuthStep, IdentityPublic, IdentityRecord, IdentitySession, OtpSource};

use anyhow::{Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::LazyLock};
use url::Url;

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub version: u8,
    pub project: String,
    pub root_dir: PathBuf,
    pub scope: Scope,
    pub targets: BTreeMap<String, String>,
    #[serde(default)]
    pub cli: Cli,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Cli {
    pub allowlist: Vec<String>,
    pub timeout_ms: u64,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub allowed_hosts: Vec<String>,
    pub safe_mode: bool,
    pub max_rps: u32,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProfile {
    pub id: String,
    pub name: String,
    pub root_dir: String,
    pub compose_project: String,
    #[serde(default)]
    pub db_container: String,
    #[serde(default)]
    pub targets: BTreeMap<String, String>,
    #[serde(default)]
    pub allowlist: Vec<String>,
    #[serde(default)]
    pub updated_at: i64,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            allowed_hosts: vec!["localhost".into(), "127.0.0.1".into(), "::1".into()],
            safe_mode: true,
            max_rps: 60,
        }
    }
}

impl Project {
    pub fn parse(input: &str) -> Result<Self> {
        let config: Self = serde_yaml::from_str(input)
            .map_err(|_| anyhow::anyhow!("Configuration YAML invalide"))?;
        ensure!(
            config.version == 1
                && config.scope.safe_mode
                && (1..=1000).contains(&config.scope.max_rps),
            "Version, safeMode ou maxRps invalide"
        );
        for target in config.targets.values() {
            config.scope.check(target)?;
        }
        Ok(config)
    }
}

impl Scope {
    pub fn local_only(max_rps: u32) -> Self {
        Self {
            allowed_hosts: vec!["localhost".into(), "127.0.0.1".into(), "::1".into()],
            safe_mode: true,
            max_rps: max_rps.clamp(1, 1000),
        }
    }

    pub fn check(&self, target: &str) -> Result<Url> {
        let url = Url::parse(target)?;
        let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
        ensure!(
            matches!(url.scheme(), "http" | "ws")
                && matches!(host, "localhost" | "127.0.0.1" | "::1")
                && self.allowed_hosts.iter().any(|s| s == host)
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none(),
            "Cible hors périmètre"
        );
        Ok(url)
    }
}

// Drop the entire record when any sensitive field is present, including multi-line values.
pub fn redact(record: &str) -> String {
    static SENSITIVE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)authorization|bearer|cookie|pass(word|wd)?|mot de passe|secret|otp|token|\bpin(hash)?\b|api[_ -]?key|jwt|[a-z0-9_-]{6,}\.[a-z0-9_-]{6,}\.[a-z0-9_-]+|://[^/ ]+@",
        )
    });
    match &*SENSITIVE {
        Ok(re) if !re.is_match(record) => record.into(),
        _ => "***REDACTED***".into(),
    }
}

// Strip terminal ANSI escape sequences (e.g. NestJS color logs \x1b[32m).
pub fn strip_ansi(text: &str) -> String {
    static ANSI: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").ok());
    match &*ANSI {
        Some(re) => re.replace_all(text, "").into_owned(),
        None => text.to_string(),
    }
}

// Mask secret values inline while preserving surrounding non-sensitive documentation or JSON structure.
pub fn redact_inline(text: &str) -> String {
    static PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
            r"(?i)(bearer\s+)[a-z0-9._\-+/=]+",
            r"(?i)((?:api[_-]?key|secret|token|password|passwd|pinhash|twofasecret|authorization|cookie)\s*[:=]\s*)([^\s,;'\x22}]+)",
            r"(?i)(otp[^\n:]{0,60}:\s*)([0-9]{4,10})",
            r"eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]+",
            r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}",
            r"://[^/\s:@]+:[^/\s@]+@",
        ]
        .iter()
        .filter_map(|pat| Regex::new(pat).ok())
        .collect()
    });
    let mut out = strip_ansi(text);
    for (idx, re) in PATTERNS.iter().enumerate() {
        out = match idx {
            0..=2 => re.replace_all(&out, "${1}***REDACTED***").into_owned(),
            _ => re.replace_all(&out, "***REDACTED***").into_owned(),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries() {
        let scope = Scope {
            allowed_hosts: vec!["127.0.0.1".into(), "example.org".into()],
            safe_mode: true,
            max_rps: 40,
        };
        assert!(scope.check("http://127.0.0.1:3000").is_ok());
        for target in [
            "http://example.org",
            "file:///etc/passwd",
            "http://127.0.0.1@example.org",
            "http://169.254.169.254",
            "http://user@127.0.0.1",
        ] {
            assert!(scope.check(target).is_err());
        }
    }

    #[test]
    fn secrets() {
        for s in [
            "Bearer fake",
            "Cookie: fake",
            "GEMINI_API_KEY=fake",
            "password=fake",
            "eyJ123.abcdef.fake",
            "OTP fake",
        ] {
            assert!(!redact(s).contains("fake"))
        }
        assert_eq!(redact("HTTP 500"), "HTTP 500");
        let inline =
            redact_inline("\x1b[32mOTP pour alice@test.dev: 69648196\x1b[39m token=supersecret123");
        assert!(!inline.contains("\x1b[32m"));
        assert!(!inline.contains("alice@test.dev"));
        assert!(!inline.contains("69648196"));
        assert!(!inline.contains("supersecret123"));
    }

    #[test]
    fn configuration() {
        let yaml = include_str!("../../../fixtures/local/redstage.yaml");
        assert!(Project::parse(yaml).is_ok());
        assert!(Project::parse(&yaml.replace("true", "false")).is_err());
    }
}
