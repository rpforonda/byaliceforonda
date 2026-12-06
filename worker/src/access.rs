//! Cloudflare Access: every `/api/admin/*` call must carry a valid Access JWT in
//! `Cf-Access-Jwt-Assertion`. RS256 against the team's JWKS (cached per isolate for an hour,
//! picked by `kid`), `aud` must contain the application's AUD tag, `iss` must be the team domain,
//! `exp`/`nbf` are checked with a small leeway.
//!
//! The RS256 check itself is done by the platform: Web Crypto (`crypto.subtle.verify`) in the
//! Worker, so the deployed code carries no RSA implementation of its own.

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use std::cell::RefCell;

pub const LEEWAY_SECS: i64 = 60;
pub const JWKS_TTL_MS: i64 = 60 * 60 * 1000;
/// An unknown `kid` refetches the JWKS (Access rotates keys), but at most this often.
pub const JWKS_REFETCH_MIN_MS: i64 = 60 * 1000;

#[async_trait(?Send)]
pub trait JwksSource {
    /// GET the JWKS document at `url`.
    async fn fetch(&self, url: &str) -> Result<String, String>;
    /// RS256 (RSASSA-PKCS1-v1_5 with SHA-256): does `sig` sign `data` under the RSA key whose
    /// modulus and exponent are `n` and `e` (unpadded base64url, as in a JWK)? `Ok(false)` for a
    /// signature that doesn't match; `Err` only when the check couldn't run.
    async fn verify_rs256(&self, n: &str, e: &str, data: &[u8], sig: &[u8])
    -> Result<bool, String>;
}

/// An RSA public key from the JWKS: modulus and exponent, unpadded base64url.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaKey {
    pub n: String,
    pub e: String,
}

impl RsaKey {
    /// Checks both halves decode and the modulus is at least 2048 bits.
    fn from_jwk(n: &str, e: &str) -> Option<Self> {
        let (n, e) = (n.trim_end_matches('='), e.trim_end_matches('='));
        let nb = URL_SAFE_NO_PAD.decode(n).ok()?;
        let eb = URL_SAFE_NO_PAD.decode(e).ok()?;
        let n_bits = nb.iter().skip_while(|b| **b == 0).count() * 8;
        (n_bits >= 2048 && !eb.is_empty() && eb.len() <= 8).then(|| Self {
            n: n.to_string(),
            e: e.to_string(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessError {
    NotConfigured,
    Missing,
    Malformed,
    UnsupportedAlg,
    UnknownKey,
    BadSignature,
    WrongAudience,
    WrongIssuer,
    Expired,
    NotYetValid,
    Jwks(String),
}

#[derive(Deserialize, Clone, Debug)]
struct Jwk {
    kid: Option<String>,
    kty: String,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Default)]
struct CacheEntry {
    url: String,
    keys: Vec<(String, RsaKey)>,
    fetched_at_ms: i64,
}

/// JWKS keys kept in memory. The Worker keeps one per isolate.
#[derive(Default)]
pub struct JwksCache {
    entry: RefCell<Option<CacheEntry>>,
}

impl JwksCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn lookup(&self, url: &str, kid: &str, now_ms: i64) -> (Option<RsaKey>, bool) {
        let e = self.entry.borrow();
        match e.as_ref().filter(|e| e.url == url) {
            None => (None, true),
            Some(e) => {
                let fresh = now_ms - e.fetched_at_ms < JWKS_TTL_MS;
                let key = fresh
                    .then(|| {
                        e.keys
                            .iter()
                            .find(|(k, _)| k == kid)
                            .map(|(_, k)| k.clone())
                    })
                    .flatten();
                let may_refetch = !fresh || now_ms - e.fetched_at_ms >= JWKS_REFETCH_MIN_MS;
                (key, may_refetch)
            }
        }
    }

    async fn key_for(
        &self,
        src: &dyn JwksSource,
        url: &str,
        kid: &str,
        now_ms: i64,
    ) -> Result<RsaKey, AccessError> {
        let (key, may_refetch) = self.lookup(url, kid, now_ms);
        if let Some(k) = key {
            return Ok(k);
        }
        if !may_refetch {
            return Err(AccessError::UnknownKey);
        }
        let body = src.fetch(url).await.map_err(AccessError::Jwks)?;
        let set: JwkSet =
            serde_json::from_str(&body).map_err(|e| AccessError::Jwks(e.to_string()))?;
        let keys: Vec<(String, RsaKey)> = set
            .keys
            .into_iter()
            .filter(|k| k.kty == "RSA")
            .filter_map(|k| {
                let key = RsaKey::from_jwk(k.n.as_deref()?, k.e.as_deref()?)?;
                Some((k.kid.unwrap_or_default(), key))
            })
            .collect();
        let found = keys.iter().find(|(k, _)| k == kid).map(|(_, k)| k.clone());
        *self.entry.borrow_mut() = Some(CacheEntry {
            url: url.to_string(),
            keys,
            fetched_at_ms: now_ms,
        });
        found.ok_or(AccessError::UnknownKey)
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Claims {
    #[serde(default)]
    aud: serde_json::Value,
    #[serde(default)]
    iss: String,
    exp: Option<i64>,
    nbf: Option<i64>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
}

/// "myteam.cloudflareaccess.com" from "myteam.cloudflareaccess.com", "https://myteam…/" etc.
pub fn normalize_team_domain(d: &str) -> String {
    let d = d.trim();
    let d = d
        .strip_prefix("https://")
        .or_else(|| d.strip_prefix("http://"))
        .unwrap_or(d);
    d.trim_end_matches('/').to_string()
}

pub fn certs_url(team_domain: &str) -> String {
    format!(
        "https://{}/cdn-cgi/access/certs",
        normalize_team_domain(team_domain)
    )
}

/// Checks an Access JWT. `aud`/`team_domain` of `None` (or empty) refuses everything.
pub async fn verify(
    token: Option<&str>,
    aud: Option<&str>,
    team_domain: Option<&str>,
    now_ms: i64,
    src: &dyn JwksSource,
    cache: &JwksCache,
) -> Result<Claims, AccessError> {
    let aud = aud
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(AccessError::NotConfigured)?;
    let team = team_domain
        .map(normalize_team_domain)
        .filter(|s| !s.is_empty())
        .ok_or(AccessError::NotConfigured)?;
    let token = token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(AccessError::Missing)?;

    let mut parts = token.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(AccessError::Malformed);
    };
    let header: Header = URL_SAFE_NO_PAD
        .decode(h)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(AccessError::Malformed)?;
    if header.alg != "RS256" {
        return Err(AccessError::UnsupportedAlg);
    }
    let kid = header.kid.ok_or(AccessError::Malformed)?;
    let sig = URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|_| AccessError::Malformed)?;

    let key = cache.key_for(src, &certs_url(&team), &kid, now_ms).await?;
    let signed = src
        .verify_rs256(&key.n, &key.e, format!("{h}.{p}").as_bytes(), &sig)
        .await
        .map_err(|_| AccessError::BadSignature)?;
    if !signed {
        return Err(AccessError::BadSignature);
    }

    let claims: Claims = URL_SAFE_NO_PAD
        .decode(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(AccessError::Malformed)?;
    let aud_ok = match &claims.aud {
        serde_json::Value::String(a) => a == aud,
        serde_json::Value::Array(v) => v.iter().any(|a| a.as_str() == Some(aud)),
        _ => false,
    };
    if !aud_ok {
        return Err(AccessError::WrongAudience);
    }
    if claims.iss.trim_end_matches('/') != format!("https://{team}") {
        return Err(AccessError::WrongIssuer);
    }
    let now = now_ms.div_euclid(1000);
    match claims.exp {
        Some(exp) if now <= exp + LEEWAY_SECS => {}
        _ => return Err(AccessError::Expired),
    }
    if let Some(nbf) = claims.nbf
        && now + LEEWAY_SECS < nbf
    {
        return Err(AccessError::NotYetValid);
    }
    Ok(claims)
}
