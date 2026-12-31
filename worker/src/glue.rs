//! The Worker entry point: converts `worker::Request`/`Response`, reads vars and secrets, and
//! hands `/api/*` to [`crate::handlers`]. Everything else goes to Workers Static Assets, which
//! adds the headers in public/_headers. A request over plain http is first sent to the same
//! address on https. Built files (/pkg, /assets, /fonts) are served without running the Worker,
//! see `run_worker_first` in wrangler.toml.
//!
//! Vars: TURNSTILE_SITE_KEY, ACCESS_TEAM_DOMAIN, ACCESS_AUD, EMAIL_FROM, NOTIFY_EMAIL.
//! Secrets: TURNSTILE_SECRET_KEY, PII_ENC_KEY, PII_ENC_KEY_ID (optional, default "1"),
//! PII_ENC_KEY_PREV + PII_ENC_KEY_PREV_ID (only during a rotation), PII_HMAC_KEY,
//! RESEND_API_KEY, EMAIL_REPLY_TO, NOTIFY_TO, NOTIFY_FROM (the last four optional; NOTIFY_FROM is
//! for Email Routing only), ADMIN_EMAILS (optional: the Access logins allowed to use the admin
//! API, comma-separated).
//! Bindings: DB (orders), ASSETS (the built site), and optionally NOTIFY (send_email).
//! Invoice seller details (secrets, never in the repo): SELLER_NAME, SELLER_ADDRESS (lines
//! separated by commas), SELLER_IBAN, and optionally SELLER_PHONE, SELLER_EMAIL, SELLER_BIC,
//! SELLER_TAX_NOTE.
//! Analytics: binding ANALYTICS_DB (its own D1 database), var INSTAGRAM_APP_ID, secret
//! INSTAGRAM_APP_SECRET, var TIKTOK_CLIENT_KEY, secret TIKTOK_CLIENT_SECRET.

use crate::access::{JwksCache, JwksSource};
use crate::analytics::HttpClient;
use crate::analytics::store::AnalyticsStore;
use crate::confirm::{self, Confirmation, Handover, Mailer, NoopMailer};
use crate::crypto::{Keyring, decode_key};
use crate::d1::{D1Analytics, D1Store};
use crate::handlers::{self, Config, Ctx, Job};
use crate::http::{ApiRequest, ApiResponse, https_redirect};
use crate::notify::{NoopNotifier, Notice, Notifier, raw_message};
use crate::time::Clock;
use crate::turnstile::{self, Turnstile};
use async_trait::async_trait;
use futures_util::future::{Either, select};
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;
use worker::email::{EmailMessage, SendEmail};
use worker::wasm_bindgen::JsValue;
use worker::*;

thread_local! {
    /// Access signing keys, kept for the life of the isolate.
    static JWKS: Rc<JwksCache> = Rc::new(JwksCache::new());
}

struct JsClock;
impl Clock for JsClock {
    fn now_ms(&self) -> i64 {
        js_sys::Date::now() as i64
    }
}

struct HttpTurnstile {
    secret: Option<String>,
}

#[async_trait(?Send)]
impl Turnstile for HttpTurnstile {
    async fn verify(
        &self,
        token: &str,
        remote_ip: Option<&str>,
        expect: &turnstile::Expected<'_>,
    ) -> bool {
        let Some(secret) = &self.secret else {
            console_error!("TURNSTILE_SECRET_KEY is not set; refusing");
            return false;
        };
        if token.is_empty() || token.len() > 2048 {
            console_error!(
                "turnstile: token missing or too long ({} chars)",
                token.len()
            );
            return false;
        }
        let headers = Headers::new();
        if headers.set("content-type", "application/json").is_err() {
            return false;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(JsValue::from_str(&turnstile::siteverify_body(
                secret, token, remote_ip,
            ))));
        let result = async {
            let req = Request::new_with_init(turnstile::SITEVERIFY_URL, &init)?;
            let mut resp = Fetch::Request(req).send().await?;
            resp.text().await
        }
        .await;
        match result {
            Ok(body) => {
                let strict = !turnstile::is_test_secret(secret);
                let ok = turnstile::siteverify_accepts(&body, expect, strict);
                if !ok {
                    console_error!(
                        "turnstile: check failed: {}",
                        turnstile::siteverify_failure_note(&body)
                    );
                }
                ok
            }
            Err(e) => {
                console_error!("turnstile: {e}");
                false
            }
        }
    }
}

struct HttpJwks;

#[async_trait(?Send)]
impl JwksSource for HttpJwks {
    async fn fetch(&self, url: &str) -> std::result::Result<String, String> {
        let url = Url::parse(url).map_err(|e| e.to_string())?;
        let mut resp = Fetch::Url(url).send().await.map_err(|e| e.to_string())?;
        if resp.status_code() != 200 {
            return Err(format!("JWKS answered {}", resp.status_code()));
        }
        resp.text().await.map_err(|e| e.to_string())
    }

    async fn verify_rs256(
        &self,
        n: &str,
        e: &str,
        data: &[u8],
        sig: &[u8],
    ) -> std::result::Result<bool, String> {
        web_crypto::verify_rs256(n, e, data, sig).await
    }
}

/// Web Crypto's RSASSA-PKCS1-v1_5 / SHA-256 check, through the Worker's own `crypto.subtle`.
mod web_crypto {
    use wasm_bindgen::prelude::*;
    use worker::js_sys::{Array, JSON, Promise, Uint8Array};
    use worker::wasm_bindgen_futures::JsFuture;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = importKey, catch)]
        fn import_key(
            format: &str,
            key: &JsValue,
            algorithm: &JsValue,
            extractable: bool,
            usages: &Array,
        ) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = verify, catch)]
        fn subtle_verify(
            algorithm: &JsValue,
            key: &JsValue,
            signature: &Uint8Array,
            data: &Uint8Array,
        ) -> Result<Promise, JsValue>;
    }

    fn js_err(e: JsValue) -> String {
        e.as_string()
            .unwrap_or_else(|| "Web Crypto refused the key or signature".to_string())
    }

    pub async fn verify_rs256(n: &str, e: &str, data: &[u8], sig: &[u8]) -> Result<bool, String> {
        let jwk = serde_json::json!({ "kty": "RSA", "n": n, "e": e, "alg": "RS256", "ext": true });
        let jwk = JSON::parse(&jwk.to_string()).map_err(js_err)?;
        let alg =
            JSON::parse(r#"{"name":"RSASSA-PKCS1-v1_5","hash":"SHA-256"}"#).map_err(js_err)?;
        let usages = Array::of1(&JsValue::from_str("verify"));
        let key = JsFuture::from(import_key("jwk", &jwk, &alg, false, &usages).map_err(js_err)?)
            .await
            .map_err(js_err)?;
        let ok = JsFuture::from(
            subtle_verify(&alg, &key, &Uint8Array::from(sig), &Uint8Array::from(data))
                .map_err(js_err)?,
        )
        .await
        .map_err(js_err)?;
        Ok(ok.as_bool() == Some(true))
    }
}

fn env_str(env: &Env, name: &str) -> Option<String> {
    env.secret(name)
        .map(|s| s.to_string())
        .or_else(|_| env.var(name).map(|v| v.to_string()))
        .ok()
        .map(|s| s.trim().to_string())
        // Empty values and wrangler.toml's "REPLACE_WITH_..." placeholders count as unset.
        .filter(|s| !s.is_empty() && !s.starts_with("REPLACE_WITH"))
}

fn config(env: &Env) -> Config {
    let keyring = env_str(env, "PII_ENC_KEY").and_then(|k| {
        Keyring::from_env_values(
            &k,
            env_str(env, "PII_ENC_KEY_ID").as_deref(),
            env_str(env, "PII_ENC_KEY_PREV").as_deref(),
            env_str(env, "PII_ENC_KEY_PREV_ID").as_deref(),
        )
        .map_err(|e| console_error!("PII_ENC_KEY: {e}"))
        .ok()
    });
    let hmac_key = env_str(env, "PII_HMAC_KEY").and_then(|k| {
        decode_key(&k)
            .map(|k| k.to_vec())
            .map_err(|e| console_error!("PII_HMAC_KEY: {e}"))
            .ok()
    });
    Config {
        keyring,
        hmac_key,
        turnstile_site_key: env_str(env, "TURNSTILE_SITE_KEY").unwrap_or_default(),
        access_aud: env_str(env, "ACCESS_AUD"),
        access_team_domain: env_str(env, "ACCESS_TEAM_DOMAIN"),
        admin_emails: env_str(env, "ADMIN_EMAILS")
            .map(|v| {
                v.split([',', ' ', '\n'])
                    .map(|e| e.trim().to_ascii_lowercase())
                    .filter(|e| !e.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        seller: seller(env),
        instagram: match (
            env_str(env, "INSTAGRAM_APP_ID"),
            env_str(env, "INSTAGRAM_APP_SECRET"),
        ) {
            (Some(app_id), Some(app_secret)) => {
                Some(crate::analytics::instagram::App { app_id, app_secret })
            }
            _ => None,
        },
        tiktok: match (
            env_str(env, "TIKTOK_CLIENT_KEY"),
            env_str(env, "TIKTOK_CLIENT_SECRET"),
        ) {
            (Some(client_key), Some(client_secret)) => Some(crate::analytics::tiktok::App {
                client_key,
                client_secret,
            }),
            _ => None,
        },
    }
}

/// The analytics database, when the ANALYTICS_DB binding exists.
fn analytics_db(env: &Env) -> Option<D1Analytics> {
    env.d1("ANALYTICS_DB").ok().map(|db| D1Analytics { db })
}

/// Outbound HTTPS for the analytics platforms (Fetch API).
struct FetchHttp;

#[async_trait(?Send)]
impl HttpClient for FetchHttp {
    async fn request(
        &self,
        r: crate::analytics::HttpRequest<'_>,
    ) -> std::result::Result<(u16, String), String> {
        use crate::analytics::Body;
        let result = async {
            let mut init = RequestInit::new();
            let headers = Headers::new();
            if let Some(t) = r.bearer {
                headers.set("authorization", &format!("Bearer {t}"))?;
            }
            init.with_method(if r.method == "POST" {
                Method::Post
            } else {
                Method::Get
            });
            match &r.body {
                Body::None => {}
                Body::Form(form) => {
                    headers.set("content-type", "application/x-www-form-urlencoded")?;
                    init.with_body(Some(JsValue::from_str(&crate::analytics::enc_query(form))));
                }
                Body::Json(json) => {
                    headers.set("content-type", "application/json; charset=UTF-8")?;
                    init.with_body(Some(JsValue::from_str(json)));
                }
            }
            init.with_headers(headers);
            let req = Request::new_with_init(r.url, &init)?;
            let mut resp = Fetch::Request(req).send().await?;
            let status = resp.status_code();
            Ok::<_, worker::Error>((status, resp.text().await?))
        }
        .await;
        // The URL can carry a token, so it never goes into the error.
        result.map_err(|_| "The request didn't go through.".to_string())
    }
}

fn seller(env: &Env) -> Option<crate::invoice::Seller> {
    let get = |n: &str| env_str(env, n).unwrap_or_default();
    let s = crate::invoice::Seller {
        name: get("SELLER_NAME"),
        address: get("SELLER_ADDRESS"),
        phone: get("SELLER_PHONE"),
        email: get("SELLER_EMAIL"),
        iban: get("SELLER_IBAN"),
        bic: get("SELLER_BIC"),
        tax_note: get("SELLER_TAX_NOTE"),
    };
    (!s.name.is_empty() && !s.address.is_empty() && !s.iban.is_empty()).then_some(s)
}

/// Bodies bigger than this aren't read at all (the handlers apply the exact per-route limits).
const MAX_READ_BYTES: usize = crate::handlers::MAX_PROOF_UPLOAD_BYTES + 64 * 1024;

/// Reads the body in chunks and stops as soon as it passes `MAX_READ_BYTES`, so a body sent
/// without a length (chunked) can't make the Worker buffer more than that.
async fn read_body_capped(req: &mut Request) -> Result<Option<Vec<u8>>> {
    use futures_util::StreamExt;
    let mut out = Vec::new();
    let mut stream = match req.stream() {
        Ok(s) => s,
        // No body at all.
        Err(_) => return Ok(Some(out)),
    };
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if out.len() + chunk.len() > MAX_READ_BYTES {
            return Ok(None);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Some(out))
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, wctx: Context) -> Result<Response> {
    let url = req.url()?;
    let method = req.method().to_string();
    // Before anything else, so nothing is answered or read over plain http.
    if let Some(r) = https_redirect(
        url.scheme(),
        url.host_str().unwrap_or(""),
        url.path(),
        url.query(),
        &method,
    ) {
        let mut resp = Response::empty()?.with_status(r.status);
        resp.headers_mut().set("location", &r.location)?;
        return Ok(resp);
    }
    let path = url.path().to_string();
    if path != "/api" && !path.starts_with("/api/") {
        return env.assets("ASSETS")?.fetch_request(req).await;
    }

    let headers: Vec<(String, String)> = req.headers().entries().collect();
    let declared_len = req
        .headers()
        .get("content-length")?
        .and_then(|l| l.parse::<usize>().ok())
        .unwrap_or(0);
    let body = if method == "GET" || method == "HEAD" {
        Vec::new()
    } else if declared_len > MAX_READ_BYTES {
        return to_response(handlers::error(413, "The request is too large."));
    } else {
        match read_body_capped(&mut req).await {
            Ok(Some(b)) => b,
            Ok(None) => return to_response(handlers::error(413, "The request is too large.")),
            Err(_) => return to_response(handlers::error(400, "We couldn't read the request.")),
        }
    };
    let api_req = ApiRequest {
        method,
        path,
        query: url.query().unwrap_or("").to_string(),
        headers,
        body,
    };

    let origin = url.origin().ascii_serialization();
    let wctx = Rc::new(wctx);
    let (response, job) = with_ctx(&env, &wctx, &origin, async |ctx| {
        handlers::respond(ctx, &api_req).await
    })
    .await?;
    if let Some(job) = job {
        // After the response: how long the answer took must not depend on this work.
        let later = Rc::clone(&wctx);
        wctx.wait_until(async move { run_job(&env, &later, &origin, job).await });
    }
    to_response(response)
}

/// Runs a job after the response has gone out, and logs if it failed.
async fn run_job(env: &Env, wctx: &Rc<Context>, origin: &str, job: Job) {
    let ran = with_ctx(env, wctx, origin, async |ctx| {
        handlers::run_job(ctx, job).await
    })
    .await;
    // The status code only, so nothing about the customer reaches the logs.
    match ran {
        Ok(Ok(())) => {}
        Ok(Err(r)) => console_error!("background job failed: {}", r.status),
        Err(e) => console_error!("background job could not start: {e}"),
    }
}

/// Builds the services for one request (or one background job) and runs `f` with them.
async fn with_ctx<T>(
    env: &Env,
    wctx: &Rc<Context>,
    origin: &str,
    f: impl AsyncFnOnce(&Ctx<'_>) -> T,
) -> Result<T> {
    let cfg = config(env);
    let store = D1Store { db: env.d1("DB")? };
    let ts = HttpTurnstile {
        secret: env_str(env, "TURNSTILE_SECRET_KEY"),
    };
    let cache = JWKS.with(Rc::clone);
    let adb = analytics_db(env);
    let resend = Resend::from_env(env, wctx, origin);
    let email = EmailNotifier::from_env(env, wctx, origin);
    let resend_notices = resend
        .as_ref()
        .filter(|_| email.is_none())
        .and_then(ResendNotifier::new);
    let noop = NoopNotifier;
    let notifier: &dyn Notifier = match (&email, &resend_notices) {
        (Some(e), _) => e,
        (None, Some(r)) => r,
        (None, None) => &noop,
    };
    let no_mail = NoopMailer;
    let mailer: &dyn Mailer = match &resend {
        Some(r) => r,
        None => &no_mail,
    };
    let ctx = Ctx {
        store: &store,
        turnstile: &ts,
        jwks: &HttpJwks,
        jwks_cache: &cache,
        clock: &JsClock,
        config: &cfg,
        notifier,
        mailer,
        analytics: adb.as_ref().map(|a| a as &dyn AnalyticsStore),
        http: &FetchHttp,
        origin,
    };
    Ok(f(&ctx).await)
}

/// Daily cron (wrangler.toml): retention deletes and expired links, then the analytics
/// snapshot when the analytics database is bound.
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _sctx: ScheduleContext) {
    let adb = analytics_db(&env);
    let result = async {
        let cfg = config(&env);
        let store = D1Store { db: env.d1("DB")? };
        let ts = HttpTurnstile { secret: None };
        let cache = JWKS.with(Rc::clone);
        let ctx = Ctx {
            store: &store,
            turnstile: &ts,
            jwks: &HttpJwks,
            jwks_cache: &cache,
            clock: &JsClock,
            config: &cfg,
            notifier: &NoopNotifier,
            mailer: &NoopMailer,
            analytics: adb.as_ref().map(|a| a as &dyn AnalyticsStore),
            http: &FetchHttp,
            origin: "",
        };
        let purged = handlers::purge(&ctx)
            .await
            .map_err(|e| worker::Error::RustError(format!("{e:?}")));
        if ctx.analytics.is_some() && crate::analytics::sync_all(&ctx).await.is_err() {
            console_error!("analytics: collection failed");
        }
        purged
    }
    .await;
    match result {
        Ok(r) => console_log!(
            "purge: {} orders, {} inquiries, {} links deleted",
            r.orders,
            r.inquiries,
            r.tokens
        ),
        Err(e) => console_error!("purge failed: {e}"),
    }
}

fn to_response(api: ApiResponse) -> Result<Response> {
    let mut resp = Response::from_bytes(api.body)?.with_status(api.status);
    let h = resp.headers_mut();
    for (k, v) in &api.headers {
        h.set(k, v)?;
    }
    Ok(resp)
}

/// Sends [`Notice`]s through the `NOTIFY` send_email binding (Cloudflare Email Routing).
/// Switched on with NOTIFY_EMAIL = "on" plus NOTIFY_FROM (an address on a domain with Email
/// Routing) and NOTIFY_TO (a verified destination address). Anything missing means no email.
struct EmailNotifier {
    binding: SendEmail,
    from: String,
    to: String,
    origin: String,
    wctx: Rc<Context>,
}

impl EmailNotifier {
    fn from_env(env: &Env, wctx: &Rc<Context>, origin: &str) -> Option<Self> {
        if !env_str(env, "NOTIFY_EMAIL").is_some_and(|v| v.trim().eq_ignore_ascii_case("on")) {
            return None;
        }
        let from = env_str(env, "NOTIFY_FROM").filter(|v| v.contains('@'))?;
        let to = env_str(env, "NOTIFY_TO").filter(|v| v.contains('@'))?;
        let binding = env
            .get_binding::<SendEmail>("NOTIFY")
            .map_err(|e| console_error!("NOTIFY binding: {e}"))
            .ok()?;
        Some(EmailNotifier {
            binding,
            from,
            to,
            origin: origin.to_string(),
            wctx: Rc::clone(wctx),
        })
    }
}

impl Notifier for EmailNotifier {
    fn notify(&self, notice: Notice) {
        let date = js_sys::Date::new_0()
            .to_utc_string()
            .as_string()
            .unwrap_or_default();
        let id = format!(
            "{}.{}",
            js_sys::Date::now() as u64,
            (js_sys::Math::random() * 1e9) as u64
        );
        let raw = raw_message(&self.from, &self.to, &notice, &self.origin, &date, &id);
        let (binding, from, to) = (self.binding.clone(), self.from.clone(), self.to.clone());
        self.wctx.wait_until(async move {
            let sent = match EmailMessage::new(&from, &to, &raw) {
                Ok(msg) => binding.send(&msg).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(e) = sent {
                console_error!("notification email failed: {e:?}");
            }
        });
    }
}

/// Sends customer confirmations (and, when NOTIFY_TO is set and Email Routing notices are off,
/// the owner notices) through Resend's HTTP API. Switched on by RESEND_API_KEY (secret) and
/// EMAIL_FROM (a bare address on the domain verified in Resend). EMAIL_REPLY_TO is where the
/// customer's replies go.
struct Resend {
    api_key: String,
    from: String,
    reply_to: Option<String>,
    notify_to: Option<String>,
    origin: String,
    wctx: Rc<Context>,
    /// For the job that follows a failed email.
    env: Env,
}

impl Resend {
    fn from_env(env: &Env, wctx: &Rc<Context>, origin: &str) -> Option<Self> {
        let api_key = env_str(env, "RESEND_API_KEY")?;
        let from = env_str(env, "EMAIL_FROM")
            .and_then(|v| confirm::safe_recipient(&v).map(String::from))?;
        Some(Resend {
            api_key,
            from,
            reply_to: env_str(env, "EMAIL_REPLY_TO")
                .and_then(|v| confirm::safe_recipient(&v).map(String::from)),
            notify_to: env_str(env, "NOTIFY_TO")
                .and_then(|v| confirm::safe_recipient(&v).map(String::from)),
            origin: origin.to_string(),
            wctx: Rc::clone(wctx),
            env: env.clone(),
        })
    }

    /// Posts one email after the response has gone out.
    fn send(&self, body: String, what: String) {
        let key = self.api_key.clone();
        self.wctx.wait_until(async move {
            post_email(&key, &body, None, &what).await;
        });
    }

    fn body(&self, to: &str, c: &Confirmation) -> String {
        confirm::confirmation_body(
            &self.from,
            to,
            self.reply_to.as_deref(),
            self.notify_to.as_deref(),
            c,
            &self.origin,
        )
    }
}

/// How long one attempt to hand over an invoice may take, and the pauses before the later ones.
/// Together they stay under the 30 s that Cloudflare allows after a response.
const INVOICE_ATTEMPT: Duration = Duration::from_secs(7);
const INVOICE_PAUSES: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

/// Posts one email to Resend. Resend sends emails with the same `idempotency_key` only once.
/// Logs the outcome, never the address.
async fn post_email(
    api_key: &str,
    body: &str,
    idempotency_key: Option<&str>,
    what: &str,
) -> Handover {
    let result = async {
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        headers.set("authorization", &format!("Bearer {api_key}"))?;
        if let Some(k) = idempotency_key {
            headers.set("idempotency-key", k)?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(JsValue::from_str(body)));
        let req = Request::new_with_init(confirm::RESEND_URL, &init)?;
        Ok::<_, worker::Error>(Fetch::Request(req).send().await?.status_code())
    }
    .await;
    let handover = Handover::from_answer(result.as_ref().ok().copied());
    // Only the status code: Resend's error text can repeat the recipient's address.
    match (handover, result) {
        (Handover::Accepted, _) => console_log!("email sent: {what}"),
        (_, Ok(code)) => console_error!("email failed: {what}: Resend answered {code}"),
        (_, Err(e)) => console_error!("email failed: {what}: {e}"),
    }
    handover
}

/// [`post_email`] for an invoice: asks again, under the same key, while the outcome is unclear.
async fn post_invoice(api_key: &str, body: &str, idempotency_key: &str, what: &str) -> Handover {
    let attempt = async || {
        let post = pin!(post_email(api_key, body, Some(idempotency_key), what));
        match select(post, Delay::from(INVOICE_ATTEMPT)).await {
            Either::Left((handover, _)) => handover,
            Either::Right(_) => {
                console_error!("email failed: {what}: no answer in time");
                Handover::Unknown
            }
        }
    };
    let mut handover = attempt().await;
    for pause in INVOICE_PAUSES {
        if handover != Handover::Unknown {
            break;
        }
        Delay::from(pause).await;
        handover = attempt().await;
    }
    handover
}

impl Mailer for Resend {
    fn confirm(&self, to: &str, c: Confirmation) {
        let body = self.body(to, &c);
        let what = match &c {
            Confirmation::Order { order_number, .. } => format!("confirmation {order_number}"),
            Confirmation::Inquiry { reference } => format!("confirmation {reference}"),
            Confirmation::StatusLinks { links } => format!("status links ({})", links.len()),
            Confirmation::Invoice { order_number, .. } => format!("invoice {order_number}"),
            Confirmation::Update { order_number, what } => {
                format!("{what:?} update {order_number}")
            }
        };
        self.send(body, what);
    }

    fn invoice(&self, to: &str, order_number: String, pdf: Vec<u8>, claimed_at: &str) {
        let c = Confirmation::Invoice { order_number, pdf };
        let body = self.body(to, &c);
        let Confirmation::Invoice { order_number, .. } = c else {
            return;
        };
        let claimed_at = claimed_at.to_string();
        let api_key = self.api_key.clone();
        let (env, wctx, origin) = (self.env.clone(), Rc::clone(&self.wctx), self.origin.clone());
        self.wctx.wait_until(async move {
            let key = format!("invoice/{order_number}/{claimed_at}");
            let what = format!("invoice {order_number}");
            let job = match post_invoice(&api_key, &body, &key, &what).await {
                Handover::Accepted => return,
                Handover::Refused => Job::InvoiceFailed {
                    order_number,
                    claimed_at,
                },
                Handover::Unknown => Job::InvoiceUnconfirmed {
                    order_number,
                    claimed_at,
                },
            };
            run_job(&env, &wctx, &origin, job).await;
        });
    }
}

/// Owner notices through Resend, to NOTIFY_TO.
struct ResendNotifier<'r>(&'r Resend, String);

impl<'r> ResendNotifier<'r> {
    fn new(r: &'r Resend) -> Option<Self> {
        let to = r.notify_to.clone()?;
        Some(ResendNotifier(r, to))
    }
}

impl Notifier for ResendNotifier<'_> {
    fn notify(&self, notice: Notice) {
        let body = confirm::resend_body(
            &self.0.from,
            &self.1,
            None,
            notice.subject(),
            notice.body(&self.0.origin),
            "Catch up with Alice",
        );
        self.0.send(body, format!("notice: {}", notice.subject()));
    }
}
