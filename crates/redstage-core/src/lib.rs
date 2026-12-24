use anyhow::{Result, ensure};
use regex::Regex;
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf, sync::LazyLock};
use url::Url;

#[derive(Deserialize, Clone)]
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
#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Cli {
    pub allowlist: Vec<String>,
    pub timeout_ms: u64,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub allowed_hosts: Vec<String>,
    pub safe_mode: bool,
    pub max_rps: u32,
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
    }
    #[test]
    fn configuration() {
        let yaml = include_str!("../../../fixtures/local/redstage.yaml");
        assert!(Project::parse(yaml).is_ok());
        assert!(Project::parse(&yaml.replace("true", "false")).is_err());
    }
}
