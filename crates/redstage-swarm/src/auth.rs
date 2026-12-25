use anyhow::{Context, Result, bail, ensure};
use redstage_core::{AuthRecipe, AuthStep, IdentityRecord, Scope, redact_inline};
use reqwest::{Client, Method, redirect::Policy};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

static PICK_NONCE: AtomicU64 = AtomicU64::new(1);

/// Deterministic, sticky RFC 5737 / simulation client IP (`198.51.100..254.1..250`) per bot identity.
/// Lets N bots behave like N distinct real users behind a local reverse proxy while keeping
/// target rate-limits 100% intact for any single bot that spams from its own sticky IP.
pub fn virtual_ip_for_identifier(identifier: &str) -> String {
    let mut hash: u64 = 14695981039346656037;
    for b in identifier.trim().to_lowercase().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(1099511628211);
    }
    let third = 100 + ((hash >> 8) % 155);
    let fourth = 1 + (hash % 250);
    format!("198.51.{third}.{fourth}")
}

fn is_rate_limit_error(err: &anyhow::Error) -> bool {
    let lower = err.to_string().to_lowercase();
    lower.contains("429")
        || lower.contains("too many requests")
        || lower.contains("throttl")
        || lower.contains("rate limit")
}
use tokio::sync::broadcast::Sender;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Pure-Rust SHA-1 (FIPS 180-4) used exclusively for RFC 6238 TOTP (`HMAC-SHA1`).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1(key);
        key_block[..20].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha1(&inner);

    let mut outer = Vec::with_capacity(64 + 20);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha1(&outer)
}

fn base32_decode(input: &str) -> Result<Vec<u8>> {
    let mut bits: u32 = 0;
    let mut bit_count: u8 = 0;
    let mut out = Vec::new();
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u8) - b'A',
            '2'..='7' => (ch as u8) - b'2' + 26,
            _ => bail!("Secret Base32 TOTP invalide"),
        };
        bits = (bits << 5) | u32::from(val);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            out.push(((bits >> bit_count) & 0xFF) as u8);
        }
    }
    ensure!(!out.is_empty(), "Secret Base32 TOTP vide");
    Ok(out)
}

/// Generates a 6-digit RFC 6238 TOTP code (SHA-1, 30 s step) for a Base32 secret.
pub fn generate_totp(base32_secret: &str, unix_secs: u64) -> Result<String> {
    let key = base32_decode(base32_secret)?;
    let counter = unix_secs / 30;
    let digest = hmac_sha1(&key, &counter.to_be_bytes());
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    Ok(format!("{:06}", bin % 1_000_000))
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Extracts the standard `exp` claim (Unix seconds) from a JWT payload without needing its signing key.
pub fn decode_jwt_exp(token: &str) -> Option<i64> {
    let payload_b64 = token.trim().split('.').nth(1)?;
    let bytes = base64url_decode(payload_b64)?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    val.get("exp").and_then(|v| v.as_i64())
}

fn expand_random_placeholders(input: &str) -> String {
    let mut out = input.to_string();
    while let Some(start) = out.find("{{random:") {
        let rest = &out[start + "{{random:".len()..];
        let Some(end_rel) = rest.find("}}") else {
            break;
        };
        let choices: Vec<&str> = rest[..end_rel]
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let picked = if choices.is_empty() {
            String::new()
        } else {
            let n = PICK_NONCE.fetch_add(1, Ordering::Relaxed) as usize;
            let t = now_unix().unsigned_abs() as usize;
            choices[(n.wrapping_mul(31).wrapping_add(t)) % choices.len()].to_string()
        };
        out.replace_range(start..start + "{{random:".len() + end_rel + 2, &picked);
    }
    out
}

fn check_unresolved_templates(text: &str, label: &str, step_name: &str) -> Result<()> {
    if text.contains("{{totp}}") {
        bail!(
            "Étape `{step_name}` : secret TOTP Base32 manquant pour `{label}` — renseigne « Secret TOTP Base32 dev » dans Secrets & Clés."
        );
    }
    if text.contains("{{otp}}") {
        bail!(
            "Étape `{step_name}` : code OTP non reçu pour `{label}` — vérifie `otpSource` (conteneur Docker serveur) dans la recette Auth."
        );
    }
    if let Some(pos) = text.find("{{cred.") {
        let rest = &text[pos + "{{cred.".len()..];
        let key = rest.split("}}").next().unwrap_or("?");
        bail!(
            "Étape `{step_name}` : credential `{key}` manquant sur le profil `{label}` — renseigne-le dans Secrets & Clés."
        );
    }
    Ok(())
}

fn render_template(
    template: &str,
    identity: &IdentityRecord,
    vars: &BTreeMap<String, String>,
    totp: Option<&str>,
) -> String {
    let mut out = expand_random_placeholders(template);
    out = out.replace("{{identifier}}", &identity.identifier);
    out = out.replace("{{email}}", &identity.identifier);
    out = out.replace("{{label}}", &identity.label);
    out = out.replace("{{username}}", &identity.label);
    out = out.replace("{{role}}", &identity.role);
    if let Some(code) = totp {
        out = out.replace("{{totp}}", code);
    }
    if let Some(tok) = identity.session.access_token.as_deref() {
        out = out.replace("{{session.accessToken}}", tok);
    }
    if let Some(rt) = identity.session.refresh_token.as_deref() {
        out = out.replace("{{session.refreshToken}}", rt);
    }
    for (k, v) in &identity.credentials {
        out = out.replace(&format!("{{{{cred.{k}}}}}"), v);
    }
    for (k, v) in vars {
        out = out.replace(&format!("{{{{vars.{k}}}}}"), v);
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

fn json_val_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_expiry_value(raw: &str, now: i64) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<i64>() {
        // Distinguish relative TTL (e.g. 3600s) vs absolute Unix timestamp
        return Some(if num < 1_000_000_000 { now + num } else { num });
    }
    None
}

async fn run_single_step(
    client: &Client,
    recipe: &AuthRecipe,
    step: &AuthStep,
    identity: &mut IdentityRecord,
    vars: &mut BTreeMap<String, String>,
    scope: &Scope,
) -> Result<()> {
    let totp = identity
        .credentials
        .get("totpSecret")
        .or_else(|| identity.credentials.get("totp"))
        .and_then(|s| generate_totp(s, now_unix().max(0) as u64).ok());

    let url = render_template(&step.url, identity, vars, totp.as_deref());
    scope.check(&url)?;

    let method = Method::from_bytes(step.method.trim().to_uppercase().as_bytes())
        .context("Méthode HTTP invalide dans AuthRecipe")?;

    let mut req = client.request(method, &url);
    // Automatically attach active session auth header & cookies so chained steps work out of the box
    if let Some((hdr, val)) = identity.session.bearer_or_header()
        && !step.headers.keys().any(|k| k.eq_ignore_ascii_case(&hdr))
    {
        req = req.header(hdr, val);
    }
    if let Some(cookie) = identity.session.cookie_header()
        && !step
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("cookie"))
    {
        req = req.header("Cookie", cookie);
    }
    // Attach each identity's sticky simulated client IP (strictly on localhost Scope Guard targets)
    // so N bots behave as N distinct real users without weakening target rate limits per IP.
    let client_ip = identity
        .credentials
        .get("clientIp")
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| virtual_ip_for_identifier(&identity.identifier));
    if !step
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("x-forwarded-for"))
    {
        req = req.header("X-Forwarded-For", &client_ip);
    }
    if !step
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("x-real-ip"))
    {
        req = req.header("X-Real-IP", &client_ip);
    }
    for (k, v) in &step.headers {
        let rendered = render_template(v, identity, vars, totp.as_deref());
        check_unresolved_templates(&rendered, &identity.label, &step.name)?;
        req = req.header(k, rendered);
    }
    if let Some(body) = &step.body {
        let rendered = render_template(body, identity, vars, totp.as_deref());
        check_unresolved_templates(&rendered, &identity.label, &step.name)?;
        if !step
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("content-type"))
        {
            req = req.header("Content-Type", "application/json");
        }
        req = req.body(rendered);
    }

    let before_unix = now_unix() - 2;
    let resp = req
        .send()
        .await
        .with_context(|| format!("Étape `{}` : échec réseau", step.name))?;
    let status = resp.status();

    // Capture Set-Cookie headers universally into identity.session.cookies
    for val in resp.headers().get_all("set-cookie") {
        if let Ok(raw) = val.to_str()
            && let Some(first_pair) = raw.split(';').next()
            && let Some((cname, cval)) = first_pair.split_once('=')
        {
            let name = cname.trim();
            if !name.is_empty() {
                identity
                    .session
                    .cookies
                    .insert(name.to_string(), cval.trim().to_string());
            }
        }
    }
    let headers_map: BTreeMap<String, String> = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|s| (k.as_str().to_lowercase(), s.to_string()))
        })
        .collect();

    let body_text = resp.text().await.unwrap_or_default();
    let parsed_json = serde_json::from_str::<Value>(&body_text).ok();

    let graphql_error = parsed_json
        .as_ref()
        .and_then(|v| v.get("errors"))
        .and_then(|e| e.as_array())
        .and_then(|arr| arr.first())
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .map(str::to_string);

    if !status.is_success() || graphql_error.is_some() {
        let detail = graphql_error.unwrap_or_else(|| {
            format!(
                "HTTP {} {}",
                status.as_u16(),
                redact_inline(body_text.chars().take(160).collect::<String>().as_str())
            )
        });
        bail!("Étape `{}` : {detail}", step.name);
    }

    // Apply generic extractions (JSON Pointer, cookie:<name>, header:<name>)
    let now = now_unix();
    for (dest, selector) in &step.extract {
        let extracted = if let Some(cookie_name) = selector.strip_prefix("cookie:") {
            identity.session.cookies.get(cookie_name).cloned()
        } else if let Some(hdr_name) = selector.strip_prefix("header:") {
            headers_map.get(&hdr_name.to_lowercase()).cloned()
        } else {
            parsed_json
                .as_ref()
                .and_then(|j| j.pointer(selector))
                .and_then(json_val_to_string)
        };
        let Some(val) = extracted.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        match dest.as_str() {
            "session.accessToken" => {
                if let Some(exp) = decode_jwt_exp(&val) {
                    identity.expires_at = Some(exp);
                }
                identity.session.access_token = Some(val);
                identity.session.auth_header = Some(recipe.auth_header.clone());
                identity.session.auth_scheme = Some(recipe.auth_scheme.clone());
            }
            "session.refreshToken" => {
                identity.session.refresh_token = Some(val);
            }
            "session.expiresAt" | "session.expiresIn" => {
                if let Some(exp) = parse_expiry_value(&val, now) {
                    identity.expires_at = Some(exp);
                }
            }
            other => {
                let key = other.strip_prefix("vars.").unwrap_or(other);
                vars.insert(key.to_string(), val);
            }
        }
    }

    // Optional dev OTP capture directly in RAM from Docker container logs
    if step.wait_for_otp {
        let otp_cfg = recipe.otp_source.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "Étape `{}` exige `waitForOtp`, mais `otpSource` est absent de la recette Auth",
                step.name
            )
        })?;
        let code = redstage_docker::wait_for_dev_otp(
            &otp_cfg.docker_container,
            &identity.identifier,
            &otp_cfg.regex,
            before_unix,
            otp_cfg.timeout_secs,
        )
        .await?;
        vars.insert("otp".into(), code);
    }

    Ok(())
}

/// Runs a named flow (`signup`, `login`, `refresh`, `privileged_login`, etc.) from a universal `AuthRecipe`.
pub async fn execute_auth_flow(
    recipe: &AuthRecipe,
    identity: &IdentityRecord,
    flow_name: &str,
    scope: &Scope,
    events: Option<&Sender<String>>,
) -> Result<IdentityRecord> {
    let steps = recipe
        .flows
        .get(flow_name)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Flux `{flow_name}` non défini dans la recette Auth `{}`",
                recipe.name
            )
        })?;
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?;

    let mut updated = identity.clone();
    let mut vars = BTreeMap::new();

    for step in steps {
        match run_single_step(&client, recipe, step, &mut updated, &mut vars, scope).await {
            Ok(()) => {}
            Err(err) if step.optional => {
                if let Some(tx) = events {
                    let _ = tx.send(format!(
                        "[AUTH] {} · étape optionnelle `{}` ignorée",
                        updated.label, step.name
                    ));
                }
            }
            Err(err) => return Err(err),
        }
    }

    ensure!(
        updated.session.has_auth(),
        "Le flux `{flow_name}` s'est terminé sans produire de jeton ni de cookie de session"
    );
    let now = now_unix();
    if updated.expires_at.is_none()
        && let Some(tok) = updated.session.access_token.as_deref()
    {
        updated.expires_at = decode_jwt_exp(tok);
    }
    updated.status = "active".into();
    updated.last_error = None;
    updated.last_auth_at = Some(now);
    if let Some(tx) = events {
        let _ = tx.send(format!(
            "[AUTH] {} ({}) authentifié via flux `{flow_name}`",
            updated.label, updated.role
        ));
    }
    Ok(updated)
}

/// Runs arbitrary authenticated post-auth steps on a single identity (e.g. createProfile, pick avatar, submit form).
pub async fn run_auth_steps_on_identity(
    recipe: &AuthRecipe,
    steps: &[AuthStep],
    identity: &IdentityRecord,
    scope: &Scope,
    events: Option<&Sender<String>>,
) -> Result<IdentityRecord> {
    if steps.is_empty() {
        return Ok(identity.clone());
    }
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut updated = identity.clone();
    let mut vars = BTreeMap::new();
    for step in steps {
        match run_single_step(&client, recipe, step, &mut updated, &mut vars, scope).await {
            Ok(()) => {}
            Err(_err) if step.optional => {
                if let Some(tx) = events {
                    let _ = tx.send(format!(
                        "[BOT] {} · étape optionnelle `{}` ignorée",
                        updated.label, step.name
                    ));
                }
            }
            Err(err) => return Err(err),
        }
    }
    Ok(updated)
}

/// Guarantees a fresh session for any identity:
/// 1. Returns immediately if token is still valid (`> 60s` remaining).
/// 2. Otherwise attempts `refresh` (if refresh token exists), then role-appropriate `login`, then `signup`.
pub async fn ensure_fresh_identity(
    recipe: &AuthRecipe,
    identity: &IdentityRecord,
    scope: &Scope,
    events: Option<&Sender<String>>,
    force: bool,
) -> Result<(IdentityRecord, bool)> {
    let now = now_unix();
    if !force && identity.is_fresh(now, 60) {
        return Ok((identity.clone(), false));
    }

    let is_privileged = matches!(
        identity.role.to_lowercase().as_str(),
        "admin" | "superadmin" | "privileged" | "staff"
    );

    let mut attempts: Vec<&str> = Vec::new();
    if identity
        .session
        .refresh_token
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        && recipe.flows.contains_key("refresh")
    {
        attempts.push("refresh");
    }
    if is_privileged && recipe.flows.contains_key("privileged_login") {
        attempts.push("privileged_login");
    } else {
        if identity.last_auth_at.is_some() && recipe.flows.contains_key("login") {
            attempts.push("login");
        }
        if recipe.flows.contains_key("signup") {
            attempts.push("signup");
        }
        if !attempts.contains(&"login") && recipe.flows.contains_key("login") {
            attempts.push("login");
        }
    }

    ensure!(
        !attempts.is_empty(),
        "Aucun flux compatible dans la recette Auth `{}` pour le rôle `{}`",
        recipe.name,
        identity.role
    );

    let mut last_err = None;
    for flow in attempts {
        match execute_auth_flow(recipe, identity, flow, scope, events).await {
            Ok(fresh) => return Ok((fresh, true)),
            Err(err) => {
                // Never mask a real 429 rate-limit error behind a secondary fallback flow
                if is_rate_limit_error(&err) {
                    bail!("{}", redact_inline(&err.to_string()));
                }
                last_err = Some(err);
            }
        }
    }

    let err_msg = last_err
        .map(|e| redact_inline(&e.to_string()))
        .unwrap_or_else(|| "Échec d'authentification".into());
    bail!("{err_msg}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use redstage_core::IdentitySession;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn rfc6238_totp_and_jwt_exp() {
        // Official RFC 6238 SHA-1 test vector: ASCII "12345678901234567890" -> Base32 "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        // At t = 59s, expected 8-digit TOTP is 94287082 -> 6-digit is 287082.
        let code = generate_totp("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", 59).unwrap();
        assert_eq!(code, "287082");

        // Header {"alg":"HS256"}, Payload {"sub":"1","exp":4102444800}
        let fake_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIiwiZXhwIjo0MTAyNDQ0ODAwfQ.sig";
        assert_eq!(decode_jwt_exp(fake_jwt), Some(4_102_444_800));

        // Sticky per-bot virtual IPs are deterministic and distinct across users
        let ip_a1 = virtual_ip_for_identifier("bot-001@redstage.local");
        let ip_a2 = virtual_ip_for_identifier("bot-001@redstage.local");
        let ip_b = virtual_ip_for_identifier("bot-002@redstage.local");
        assert_eq!(ip_a1, ip_a2);
        assert_ne!(ip_a1, ip_b);
        assert!(ip_a1.starts_with("198.51."));
    }

    #[tokio::test]
    async fn universal_auth_recipe_auto_login_and_refresh() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body = if req.contains("/refresh") {
                        r#"{"accessToken":"eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJib3QiLCJleHAiOjQxMDI0NDQ4MDB9.fresh","refreshToken":"rt-2"}"#
                    } else {
                        r#"{"accessToken":"eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJib3QiLCJleHAiOjEwMDAwMDAwMDB9.old","refreshToken":"rt-1"}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: sid=abc123; HttpOnly\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            }
        });

        let mut flows = BTreeMap::new();
        flows.insert(
            "login".into(),
            vec![AuthStep {
                name: "REST Login".into(),
                method: "POST".into(),
                url: format!("http://{addr}/login"),
                headers: BTreeMap::new(),
                body: Some(r#"{"email":"{{identifier}}","password":"{{cred.password}}"}"#.into()),
                wait_for_otp: false,
                extract: BTreeMap::from([
                    ("session.accessToken".into(), "/accessToken".into()),
                    ("session.refreshToken".into(), "/refreshToken".into()),
                ]),
                optional: false,
            }],
        );
        flows.insert(
            "refresh".into(),
            vec![AuthStep {
                name: "REST Refresh".into(),
                method: "POST".into(),
                url: format!("http://{addr}/refresh"),
                headers: BTreeMap::new(),
                body: Some(r#"{"refreshToken":"{{session.refreshToken}}"}"#.into()),
                wait_for_otp: false,
                extract: BTreeMap::from([
                    ("session.accessToken".into(), "/accessToken".into()),
                    ("session.refreshToken".into(), "/refreshToken".into()),
                ]),
                optional: false,
            }],
        );
        let recipe = AuthRecipe {
            workspace_id: "demo".into(),
            name: "Demo REST".into(),
            strategy: "rest-jwt".into(),
            auth_header: "Authorization".into(),
            auth_scheme: "Bearer".into(),
            otp_source: None,
            flows,
            default_credentials: BTreeMap::from([("password".into(), "DevPass123!".into())]),
            identifier_template: "bot-{{n}}@demo.local".into(),
            source: "manual".into(),
            updated_at: 0,
        };
        let bot = IdentityRecord {
            id: "id-1".into(),
            workspace_id: "demo".into(),
            role: "user".into(),
            label: "bot-01".into(),
            identifier: "bot-01@demo.local".into(),
            credentials: BTreeMap::from([("password".into(), "DevPass123!".into())]),
            session: IdentitySession::default(),
            expires_at: None,
            status: "pending".into(),
            last_error: None,
            last_auth_at: None,
            created_at: 0,
        };
        let scope = Scope::local_only(40);
        // 1st call logs in and gets an already-expired JWT (`exp = 1_000_000_000`) + cookie `sid`
        let (first, did1) = ensure_fresh_identity(&recipe, &bot, &scope, None, false)
            .await
            .unwrap();
        assert!(did1);
        assert_eq!(
            first.session.cookies.get("sid").map(String::as_str),
            Some("abc123")
        );
        assert_eq!(first.expires_at, Some(1_000_000_000));

        // 2nd call sees expired JWT -> automatically runs `refresh` -> gets fresh JWT (`exp = 4_102_444_800`)!
        let (second, did2) = ensure_fresh_identity(&recipe, &first, &scope, None, false)
            .await
            .unwrap();
        assert!(did2);
        assert_eq!(second.expires_at, Some(4_102_444_800));

        // 3rd call sees fresh JWT -> ZERO network call!
        let (_third, did3) = ensure_fresh_identity(&recipe, &second, &scope, None, false)
            .await
            .unwrap();
        assert!(!did3);

        server.abort();
    }
}
