//! Cloudflare Turnstile, verified server-side before anything is stored.

use async_trait::async_trait;

pub const SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[async_trait(?Send)]
pub trait Turnstile {
    /// True only when Cloudflare confirms the token, and that it was solved on `expect.hostname`
    /// in the widget named `expect.action`. Network or configuration problems are false (fail
    /// closed).
    async fn verify(&self, token: &str, remote_ip: Option<&str>, expect: &Expected<'_>) -> bool;
}

/// Where a token must have been solved: the site's host name and the widget's action, one of
/// [`orders::turnstile_action`].
pub struct Expected<'a> {
    pub hostname: &'a str,
    pub action: &'a str,
}

/// Cloudflare's documented dummy secrets (always pass, always fail, token spent) for local
/// work. Their answers carry a placeholder host name and no action, so those aren't checked.
pub fn is_test_secret(secret: &str) -> bool {
    [
        "1x0000000000000000000000000000000",
        "2x0000000000000000000000000000000",
        "3x0000000000000000000000000000000",
    ]
    .iter()
    .any(|p| secret.starts_with(p))
}

/// Whether siteverify's answer accepts the token for `expect`. With `strict` false (a test
/// secret) only `success` counts.
pub fn siteverify_accepts(body: &str, expect: &Expected<'_>, strict: bool) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let field = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let success = v.get("success").and_then(|x| x.as_bool()).unwrap_or(false);
    success
        && (!strict
            || (field("hostname").eq_ignore_ascii_case(expect.hostname)
                && field("action") == expect.action))
}

/// The JSON body for siteverify.
pub fn siteverify_body(secret: &str, token: &str, remote_ip: Option<&str>) -> String {
    let mut v = serde_json::json!({ "secret": secret, "response": token });
    if let Some(ip) = remote_ip {
        v["remoteip"] = ip.into();
    }
    v.to_string()
}

/// Siteverify's `error-codes` and `hostname`, for the Worker log when a check fails. Holds no
/// token or secret.
pub fn siteverify_failure_note(body: &str) -> String {
    let v: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return "unreadable siteverify answer".into(),
    };
    let codes = v
        .get("error-codes")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    let host = v.get("hostname").and_then(|h| h.as_str()).unwrap_or("");
    match v.get("action").and_then(|a| a.as_str()) {
        Some(action) if !action.is_empty() => {
            format!("error-codes=[{codes}] hostname={host} action={action}")
        }
        _ => format!("error-codes=[{codes}] hostname={host}"),
    }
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
    async fn verify(&self, token: &str, _remote_ip: Option<&str>, _expect: &Expected<'_>) -> bool {
        self.calls.set(self.calls.get() + 1);
        !token.is_empty() && token == self.accept
    }
}

#[cfg(test)]
mod note_tests {
    use super::*;

    #[test]
    fn failure_note_lists_codes_and_host() {
        let body = r#"{"success":false,"error-codes":["invalid-input-secret","timeout-or-duplicate"],"hostname":"x.workers.dev"}"#;
        assert_eq!(
            siteverify_failure_note(body),
            "error-codes=[invalid-input-secret,timeout-or-duplicate] hostname=x.workers.dev"
        );
        assert_eq!(
            siteverify_failure_note("nope"),
            "unreadable siteverify answer"
        );
    }
}
