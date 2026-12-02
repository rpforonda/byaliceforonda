//! Cloudflare Turnstile, verified server-side before anything is stored.

use async_trait::async_trait;

pub const SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[async_trait(?Send)]
pub trait Turnstile {
    /// True only when Cloudflare confirms the token. Network or configuration problems are false
    /// (fail closed).
    async fn verify(&self, token: &str, remote_ip: Option<&str>) -> bool;
}

/// The JSON body for siteverify.
pub fn siteverify_body(secret: &str, token: &str, remote_ip: Option<&str>) -> String {
    let mut v = serde_json::json!({ "secret": secret, "response": token });
    if let Some(ip) = remote_ip {
        v["remoteip"] = ip.into();
    }
    v.to_string()
}

/// Reads `success` from siteverify's answer.
pub fn siteverify_success(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("success")?.as_bool())
        .unwrap_or(false)
}

/// Accepts exactly one token (tests).
pub struct FakeTurnstile {
    pub accept: String,
    pub calls: std::cell::Cell<u32>,
}

impl FakeTurnstile {
    pub fn accepting(token: &str) -> Self {
        FakeTurnstile {
            accept: token.into(),
            calls: Default::default(),
        }
    }
}

#[async_trait(?Send)]
impl Turnstile for FakeTurnstile {
    async fn verify(&self, token: &str, _remote_ip: Option<&str>) -> bool {
        self.calls.set(self.calls.get() + 1);
        !token.is_empty() && token == self.accept
    }
}
