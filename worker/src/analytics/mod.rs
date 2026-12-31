//! Creator analytics: collects each platform's own figures through its official API, stores a
//! daily snapshot in the analytics database (`ANALYTICS_DB`, kept apart from orders), and builds
//! the admin dashboard and the few public figures on the collaborate page from that stored data.
//!
//! Each platform has its own module and its own metric names. Nothing adds one platform's reach
//! to another's views, and followers are shown per platform, never added up.
//!
//! Without the `ANALYTICS_DB` binding every analytics endpoint answers 503 and the cron skips
//! collection, so the Worker deploys and runs the same with or without it.

pub mod import;
pub mod instagram;
pub mod store;
mod switch;
pub mod tiktok;

use crate::crypto;
use crate::handlers::{Ctx, R, error, internal, json, log, store_err};
use crate::http::{ApiRequest, ApiResponse};
use crate::time::{rfc3339, utc_date};
use async_trait::async_trait;
use orders::analytics::*;
use std::collections::BTreeMap;
use store::*;

/// What goes out: a GET, or a POST with a form or JSON, optionally with a bearer token.
pub struct HttpRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub bearer: Option<&'a str>,
    pub body: Body<'a>,
}

pub enum Body<'a> {
    None,
    /// application/x-www-form-urlencoded
    Form(&'a [(&'a str, &'a str)]),
    /// application/json
    Json(String),
}

/// Outbound HTTPS, so the platform clients run natively in tests with a fake.
#[async_trait(?Send)]
pub trait HttpClient {
    /// Answers (status, body). Errors are short and never carry the URL (it can hold a token).
    async fn request(&self, r: HttpRequest<'_>) -> Result<(u16, String), String>;

    /// A GET, or a POST with an urlencoded form.
    async fn send(
        &self,
        method: &str,
        url: &str,
        form: Option<&[(&str, &str)]>,
    ) -> Result<(u16, String), String> {
        self.request(HttpRequest {
            method,
            url,
            bearer: None,
            body: form.map_or(Body::None, Body::Form),
        })
        .await
    }
}

/// `a=1&b=x%20y` with every byte outside A-Z a-z 0-9 - . _ ~ percent-encoded.
pub fn enc_query(pairs: &[(&str, &str)]) -> String {
    fn enc(s: &str, out: &mut String) {
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        enc(k, &mut out);
        out.push('=');
        enc(v, &mut out);
    }
    out
}

/// Where the browser lands after connecting (the admin page's analytics tab).
const ADMIN_PAGE: &str = "/admin/";
const STATE_TTL_MS: i64 = 15 * 60 * 1000;
const DAY_MS: i64 = 86_400_000;
/// How far back the dashboard reads.
pub const HISTORY_DAYS: i64 = 90;
/// How long the public figures stay without an update. Their date is shown with them.
const PUBLIC_DAYS: i64 = 45;
const TOP_POSTS: usize = 10;
const AUDIENCE_BUCKETS: usize = 10;
pub const BREAKDOWNS: [&str; 4] = ["age", "gender", "country", "city"];

/// Account figures shown on the dashboard, in order.
const LATEST: [&str; 8] = [
    metric::FOLLOWERS,
    metric::FOLLOWING,
    metric::POSTS,
    metric::REACH_28D,
    metric::VIEWS_28D,
    metric::INTERACTIONS_28D,
    metric::ACCOUNTS_ENGAGED_28D,
    metric::LIKES_TOTAL,
];
/// Daily figures charted on the dashboard.
const CHARTED: [&str; 3] = [metric::FOLLOWERS, metric::REACH_DAY, metric::VIEWS_DAY];

fn db<'a>(ctx: &'a Ctx<'_>) -> R<&'a dyn AnalyticsStore> {
    ctx.analytics.ok_or_else(|| {
        error(
            503,
            "Analytics isn't set up yet: the analytics database isn't connected to the Worker.",
        )
    })
}

fn can_connect(ctx: &Ctx<'_>, p: Platform) -> bool {
    match p {
        Platform::Instagram => ctx.config.instagram.is_some(),
        Platform::Tiktok => ctx.config.tiktok.is_some(),
    }
}

// ---- endpoints ---------------------------------------------------------------------------------

/// `/api/admin/analytics/...` (Access has already been checked).
pub async fn admin(ctx: &Ctx<'_>, req: &ApiRequest, m: &str, segs: &[&str]) -> R<ApiResponse> {
    let platform = |key: &str| Platform::from_key(key).ok_or_else(|| error(404, "Not found."));
    match (m, segs) {
        ("GET", []) => Ok(json(200, &admin_view(ctx).await?)),
        ("POST", ["sync"]) => {
            sync_all(ctx).await?;
            Ok(json(200, &admin_view(ctx).await?))
        }
        ("POST", [p, "connect"]) => connect(ctx, platform(p)?).await,
        ("POST", [p, "import"]) => import::upload(ctx, req, platform(p)?).await,
        ("POST", [p, "manual"]) => import::manual(ctx, req, platform(p)?).await,
        ("GET", [p, "callback"]) if req.method.eq_ignore_ascii_case("GET") => {
            Ok(callback(ctx, req, platform(p)?).await)
        }
        ("POST", [p, "switch"]) => {
            switch::confirm(ctx, db(ctx)?, req, platform(p)?).await?;
            Ok(json(200, &admin_view(ctx).await?))
        }
        ("DELETE", [p, "switch"]) => {
            switch::cancel(ctx, db(ctx)?, req, platform(p)?).await?;
            Ok(json(200, &admin_view(ctx).await?))
        }
        ("DELETE", [p]) => {
            switch::disconnect(ctx, db(ctx)?, platform(p)?).await?;
            Ok(json(200, &admin_view(ctx).await?))
        }
        (_, [] | ["sync"] | [_, "connect" | "callback" | "import" | "manual" | "switch"] | [_]) => {
            Err(error(405, "Method not allowed."))
        }
        _ => Err(error(404, "Not found.")),
    }
}

/// `GET /api/stats`: the public figures, cached for a few minutes.
pub async fn public(ctx: &Ctx<'_>) -> R<ApiResponse> {
    let stats = match ctx.analytics {
        Some(_) => public_view(ctx).await?,
        None => PublicStats::default(),
    };
    let mut res = json(200, &stats);
    for (k, v) in res.headers.iter_mut() {
        if k == "cache-control" {
            *v = "public, max-age=600".into();
        }
    }
    Ok(res)
}

pub fn callback_path(p: Platform) -> String {
    format!("/api/admin/analytics/{}/callback", p.key())
}

fn missing_app(p: Platform) -> &'static str {
    match p {
        Platform::Instagram => "Set INSTAGRAM_APP_ID and the INSTAGRAM_APP_SECRET secret first.",
        Platform::Tiktok => "Set TIKTOK_CLIENT_KEY and the TIKTOK_CLIENT_SECRET secret first.",
    }
}

async fn connect(ctx: &Ctx<'_>, p: Platform) -> R<ApiResponse> {
    if !can_connect(ctx, p) {
        return Err(error(409, missing_app(p)));
    }
    let store = db(ctx)?;
    let state = crypto::hex(&crypto::random_bytes::<16>().map_err(|e| internal("random", e))?);
    let now = ctx.clock.now_ms();
    store
        .set_analytics_setting(
            &setting_key(p, "oauth_state"),
            &format!("{state}|{now}"),
            &rfc3339(now),
        )
        .await
        .map_err(store_err)?;
    let redirect = format!("{}{}", ctx.origin, callback_path(p));
    let c = ctx.config;
    let url = match (p, &c.instagram, &c.tiktok) {
        (Platform::Instagram, Some(app), _) => instagram::authorize_url(app, &redirect, &state),
        (Platform::Tiktok, _, Some(app)) => tiktok::authorize_url(app, &redirect, &state),
        _ => return Err(error(409, missing_app(p))),
    };
    Ok(json(200, &ConnectUrl { url }))
}

fn redirect(to: &str) -> ApiResponse {
    let mut res = json(303, &serde_json::json!({}));
    res.headers.push(("location".into(), to.into()));
    res
}

/// The platform sends the browser back here. Always redirects to the admin page; a problem is
/// shown there on the platform's card.
async fn callback(ctx: &Ctx<'_>, req: &ApiRequest, p: Platform) -> ApiResponse {
    let done = format!("{ADMIN_PAGE}?view=analytics");
    let failed = format!("{done}&connected=failed&platform={}", p.key());
    let attempt = match begin_attempt(ctx, req, p).await {
        Ok(attempt) => attempt,
        Err(msg) => {
            log(&format!("{} connect: {msg}", p.key()));
            return redirect(&failed);
        }
    };
    match finish_connect(ctx, req, p, &attempt).await {
        Ok(Connected::Yes) => redirect(&format!("{done}&connected={}", p.key())),
        Ok(Connected::Held) => redirect(&format!("{done}&connected=switch&platform={}", p.key())),
        Ok(Connected::Superseded) => {
            log(&format!("{} connect: superseded", p.key()));
            redirect(&failed)
        }
        Err(msg) => {
            log(&format!("{} connect: {msg}", p.key()));
            if let Err(e) = record_failure(ctx, p, &attempt, &msg).await {
                log(&format!("{} connect: {e}", p.key()));
            }
            redirect(&failed)
        }
    }
}

/// Ends `attempt` with the reason for the admin page, unless it isn't the current one any more.
async fn record_failure(
    ctx: &Ctx<'_>,
    p: Platform,
    attempt: &str,
    msg: &str,
) -> Result<(), String> {
    let Some(store) = ctx.analytics else {
        return Ok(());
    };
    for _ in 0..CHANGE_TRIES {
        let stored = store.connection(p).await.map_err(|e| e.to_string())?;
        if !is_current(store, p, attempt).await? {
            return Ok(());
        }
        let recorded = store
            .change_connection(&ConnectionChange {
                attempt: Some(attempt),
                oauth_state: Change::Remove,
                connect_error: Change::Set(msg),
                ..ConnectionChange::new(p, &stored.revision, &random_id()?, &ctx.now())
            })
            .await
            .map_err(|e| e.to_string())?;
        if recorded {
            return Ok(());
        }
    }
    Err("the connection kept changing, so the reason wasn't stored".into())
}

/// Whether `attempt` is still the platform's newest sign-in attempt.
async fn is_current(
    store: &dyn AnalyticsStore,
    p: Platform,
    attempt: &str,
) -> Result<bool, String> {
    let current = store
        .analytics_setting(&setting_key(p, "oauth_state"))
        .await
        .map_err(|e| e.to_string())?;
    Ok(current.as_deref() == Some(attempt))
}

/// Checks the state that the platform sent back, which works once, and returns the attempt that it
/// belongs to. The attempt stays in the settings until it ends: a disconnect removes it and a newer
/// "connect" replaces it, so that whatever is still under way for it changes nothing any more.
async fn begin_attempt(ctx: &Ctx<'_>, req: &ApiRequest, p: Platform) -> Result<String, String> {
    let store = ctx
        .analytics
        .ok_or("The analytics database isn't connected.")?;
    if !can_connect(ctx, p) {
        return Err(missing_app(p).into());
    }
    let state_key = setting_key(p, "oauth_state");
    let saved = store
        .analytics_setting(&state_key)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let (state, at) = saved
        .split_once('|')
        .ok_or("The connect link expired. Start again.")?;
    let given = req.query_param("state").unwrap_or_default();
    let at: i64 = at
        .parse()
        .map_err(|_| "The connect link expired. Start again.")?;
    let now = ctx.clock.now_ms();
    let fresh = now
        .checked_sub(at)
        .is_some_and(|age| (0..=STATE_TTL_MS).contains(&age));
    if state.is_empty()
        || given.is_empty()
        || !crypto::ct_eq(state.as_bytes(), given.as_bytes())
        || !fresh
    {
        return Err("The connect link expired or didn't match. Start again.".into());
    }
    // No time in it, so the same link can't start it again.
    let attempt = format!("{state}|used");
    if !store
        .replace_analytics_setting(&state_key, &saved, &attempt, &ctx.now())
        .await
        .map_err(|e| e.to_string())?
    {
        return Err("The connect link expired or didn't match. Start again.".into());
    }
    Ok(attempt)
}

/// How a sign-in ended.
enum Connected {
    Yes,
    /// The stored figures are another account's: it waits for the admin's decision.
    Held,
    /// The admin disconnected or started another sign-in meanwhile. Nothing was changed.
    Superseded,
}

async fn finish_connect(
    ctx: &Ctx<'_>,
    req: &ApiRequest,
    p: Platform,
    attempt: &str,
) -> Result<Connected, String> {
    let store = ctx
        .analytics
        .ok_or("The analytics database isn't connected.")?;
    if req.query_param("error").is_some() {
        return Err(format!(
            "{} access wasn't allowed. Connect again and choose Allow.",
            p.label()
        ));
    }
    let now = ctx.clock.now_ms();
    let code = req
        .query_param("code")
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{} sent no code.", p.label()))?;
    // Instagram appends "#_" to the code in some redirects.
    let code = code.trim_end_matches("#_");
    let redirect = format!("{}{}", ctx.origin, callback_path(p));
    let c = ctx.config;
    let (account, token) = match (p, &c.instagram, &c.tiktok) {
        (Platform::Instagram, Some(app), _) => {
            let (token, user_id) =
                instagram::exchange_code(ctx.http, app, &redirect, code, now).await?;
            // Read first: a sign-in is stored only together with whose it is.
            let profile = instagram::profile(ctx.http, &token.access_token).await?;
            let id = if profile.user_id.is_empty() {
                user_id
            } else {
                profile.user_id
            };
            let username = profile.username;
            (switch::Identity { id, username }, ig_token_json(&token))
        }
        (Platform::Tiktok, _, Some(app)) => {
            let token = tiktok::exchange_code(ctx.http, app, &redirect, code, now).await?;
            let profile = tiktok::profile(ctx.http, &token.access_token).await?;
            let account = switch::Identity {
                id: token.open_id.clone(),
                username: profile.username,
            };
            (account, tt_token_json(&token))
        }
        _ => return Err(missing_app(p).into()),
    };
    let token = encrypt_secret(ctx, &token)?;
    let account = AccountRow {
        platform: p,
        account_id: account.id,
        username: account.username,
        source: "api".into(),
        connected_at: rfc3339(now),
        last_sync_at: None,
        last_error: String::new(),
    };
    for _ in 0..CHANGE_TRIES {
        let stored = store.connection(p).await.map_err(|e| e.to_string())?;
        if !is_current(store, p, attempt).await? {
            return Ok(Connected::Superseded);
        }
        if switch::figures_are_anothers(&stored, &account) {
            if switch::hold(ctx, store, &stored, &account, &token, attempt).await? {
                return Ok(Connected::Held);
            }
            continue;
        }
        let (revision, sign_in_id) = (random_id()?, random_id()?);
        let now = ctx.now();
        let connected = store
            .change_connection(&ConnectionChange {
                account: Change::Set(&account),
                sign_in: Change::Set(SignIn {
                    id: &sign_in_id,
                    token: &token,
                }),
                // The account row says whose the figures are now, and an earlier question is
                // settled.
                pending: Change::Remove,
                figures_of: Change::Remove,
                attempt: Some(attempt),
                oauth_state: Change::Remove,
                connect_error: Change::Remove,
                ..ConnectionChange::new(p, &stored.revision, &revision, &now)
            })
            .await
            .map_err(|e| e.to_string())?;
        if connected {
            sync_platform(ctx, store, p).await;
            return Ok(Connected::Yes);
        }
    }
    Err(format!(
        "{}'s connection kept changing meanwhile. Connect again.",
        p.label()
    ))
}

/// How often a step is decided again when the connection changed since it was read.
const CHANGE_TRIES: usize = 3;

/// A name that nothing had before: for a revision, a sign-in or a proposal.
fn random_id() -> Result<String, String> {
    let bytes = crypto::random_bytes::<16>().map_err(|e| e.to_string())?;
    Ok(crypto::hex(&bytes))
}

/// [`random_id`] for an endpoint.
fn new_id() -> R<String> {
    random_id().map_err(|e| internal("random", e))
}

// ---- tokens: stored encrypted with the personal-data key ---------------------------------------

fn encrypt_secret(ctx: &Ctx<'_>, v: &serde_json::Value) -> Result<String, String> {
    let keyring = ctx
        .config
        .keyring
        .as_ref()
        .ok_or("PII_ENC_KEY is missing.")?;
    keyring.encrypt(&v.to_string()).map_err(|e| e.to_string())
}

/// Stores a renewed sign-in over the one it renews. Fails, storing nothing, when the platform
/// was disconnected or connected again meanwhile.
async fn renew_secret(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    p: Platform,
    stored: &str,
    v: &serde_json::Value,
) -> Result<(), String> {
    let renewed = store
        .replace_analytics_setting(
            &setting_key(p, "token"),
            stored,
            &encrypt_secret(ctx, v)?,
            &ctx.now(),
        )
        .await
        .map_err(|e| e.to_string())?;
    if renewed {
        Ok(())
    } else {
        Err(format!(
            "{}'s connection changed during the update. Update again.",
            p.label()
        ))
    }
}

fn decrypt_secret(ctx: &Ctx<'_>, stored: &str) -> Result<serde_json::Value, String> {
    let keyring = ctx
        .config
        .keyring
        .as_ref()
        .ok_or("PII_ENC_KEY is missing.")?;
    let plain = keyring.decrypt(stored).map_err(|e| e.to_string())?;
    serde_json::from_str(&plain).map_err(|e| e.to_string())
}

/// Re-encrypts the stored sign-ins that aren't on the current key (key rotation). `false` when
/// one was renewed or removed meanwhile and so left alone.
pub(crate) async fn rotate_tokens(ctx: &Ctx<'_>, keyring: &crypto::Keyring) -> R<bool> {
    let Some(store) = ctx.analytics else {
        return Ok(true);
    };
    let mut all = true;
    let keys = Platform::ALL
        .into_iter()
        .flat_map(|p| [setting_key(p, "token"), setting_key(p, "pending")]);
    for key in keys {
        let Some(old) = store.analytics_setting(&key).await.map_err(store_err)? else {
            continue;
        };
        if !keyring.needs_rotation(&old) {
            continue;
        }
        let new = keyring
            .reencrypt(&old)
            .map_err(|e| error(500, &format!("Can't re-encrypt a sign-in: {e}")))?;
        all &= store
            .replace_analytics_setting(&key, &old, &new, &ctx.now())
            .await
            .map_err(store_err)?;
    }
    Ok(all)
}

fn ig_token_json(t: &instagram::Token) -> serde_json::Value {
    serde_json::json!({ "t": t.access_token, "exp": t.expires_at, "got": t.obtained_at })
}

fn ig_token(v: &serde_json::Value) -> instagram::Token {
    instagram::Token {
        access_token: v["t"].as_str().unwrap_or_default().to_string(),
        expires_at: v["exp"].as_i64().unwrap_or(0),
        obtained_at: v["got"].as_i64().unwrap_or(0),
    }
}

fn tt_token_json(t: &tiktok::Token) -> serde_json::Value {
    serde_json::json!({
        "t": t.access_token, "exp": t.expires_at,
        "r": t.refresh_token, "rexp": t.refresh_expires_at, "id": t.open_id,
    })
}

fn tt_token(v: &serde_json::Value) -> tiktok::Token {
    tiktok::Token {
        access_token: v["t"].as_str().unwrap_or_default().to_string(),
        expires_at: v["exp"].as_i64().unwrap_or(0),
        refresh_token: v["r"].as_str().unwrap_or_default().to_string(),
        refresh_expires_at: v["rexp"].as_i64().unwrap_or(0),
        open_id: v["id"].as_str().unwrap_or_default().to_string(),
    }
}

// ---- collection --------------------------------------------------------------------------------

/// Collects today's snapshot for every connected platform (the daily cron, and the dashboard's
/// "Update now"). A platform's problem is stored on its account row, not returned.
pub async fn sync_all(ctx: &Ctx<'_>) -> R<()> {
    let store = db(ctx)?;
    for acct in store.analytics_accounts().await.map_err(store_err)? {
        if acct.source == "api" {
            sync_platform(ctx, store, acct.platform).await;
        }
    }
    Ok(())
}

/// Collects a platform's snapshot, if an account is connected. The account and its sign-in are
/// read at one moment: if another takes over meanwhile, what was collected is dropped.
async fn sync_platform(ctx: &Ctx<'_>, store: &dyn AnalyticsStore, p: Platform) {
    let connection = match store.connection(p).await {
        Ok(c) => c,
        Err(e) => return log(&format!("analytics {}: {e}", p.key())),
    };
    let Some(account) = connection.account.as_ref().filter(|a| a.source == "api") else {
        return;
    };
    let by = Collected {
        platform: p,
        account_id: &account.account_id,
        sign_in_id: &connection.sign_in_id,
    };
    let now = ctx.clock.now_ms();
    let collected = match (p, &connection.token) {
        (_, None) => Err(format!(
            "{0} isn't connected. Connect it on the admin page.",
            p.label()
        )),
        (Platform::Instagram, Some(token)) => collect_instagram(ctx, store, by, token, now).await,
        (Platform::Tiktok, Some(token)) => collect_tiktok(ctx, store, by, token, now).await,
    };
    let stored = match collected {
        Ok((figures, warnings)) => store
            .store_figures(by, &figures, &utc_date(now), &rfc3339(now))
            .await
            .map(|stored| (stored, warnings))
            .map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    let (collected, problem) = match stored {
        Ok((true, warnings)) => (Some(rfc3339(now)), warnings.join(" ")),
        Ok((false, _)) => {
            log(&format!(
                "analytics {}: the connection changed during the collection, nothing stored",
                p.key()
            ));
            return;
        }
        Err(e) => (None, e),
    };
    if !problem.is_empty() {
        log(&format!("analytics {}: {problem}", p.key()));
    }
    let problem: String = problem.chars().take(500).collect();
    if let Err(e) = store
        .set_analytics_sync(by, collected.as_deref(), &problem)
        .await
    {
        log(&format!("analytics {}: {e}", p.key()));
    }
}

/// Fails when the platform answers for another account than the connected one.
fn check_account(by: Collected<'_>, id: &str) -> Result<(), String> {
    if id.is_empty() || by.account_id.is_empty() || id == by.account_id {
        return Ok(());
    }
    Err(format!(
        "{0} answered for another account. Connect {0} again.",
        by.platform.label()
    ))
}

/// Fails on what makes the snapshot useless (no token, no profile); anything else becomes a
/// warning and the rest is still collected.
async fn collect_instagram(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    by: Collected<'_>,
    stored: &str,
    now: i64,
) -> Result<(Figures, Vec<String>), String> {
    let mut warnings = Vec::new();
    let mut token = ig_token(&decrypt_secret(ctx, stored)?);
    if token.expires_at <= now {
        return Err("Instagram's sign-in expired. Connect Instagram again.".into());
    }
    if instagram::wants_refresh(&token, now) {
        match instagram::refresh(ctx.http, &token, now).await {
            Ok(t) => {
                renew_secret(ctx, store, Platform::Instagram, stored, &ig_token_json(&t)).await?;
                token = t;
            }
            Err(e) => warnings.push(format!("Couldn't renew Instagram's sign-in: {e}")),
        }
    }
    let t = token.access_token.as_str();
    let http = ctx.http;
    let profile = instagram::profile(http, t).await?;
    check_account(by, &profile.user_id)?;
    let user = profile.user_id.clone();

    let mut vals: Vec<(String, f64)> = [
        (metric::FOLLOWERS, profile.followers),
        (metric::FOLLOWING, profile.follows),
        (metric::POSTS, profile.media_count),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k.to_string(), v?)))
    .collect();

    let until = now / 1000;
    let since = until - i64::from(PERIOD_DAYS) * 86_400;
    match instagram::account_totals(
        http,
        t,
        &user,
        "reach,views,total_interactions,accounts_engaged",
        since,
        until,
    )
    .await
    {
        Ok(totals) => {
            let before = vals.len();
            vals.extend(
                totals
                    .into_iter()
                    .filter_map(|(k, v)| Some((instagram::period_metric(&k)?.to_string(), v))),
            );
            if vals.len() > before {
                vals.push((metric::PERIOD.into(), f64::from(PERIOD_DAYS)));
            }
        }
        Err(e) => warnings.push(format!("28-day figures: {e}")),
    }
    let mut figures = Figures {
        username: profile.username,
        daily: vec![(utc_date(now), vals)],
        ..Default::default()
    };

    // Yesterday's own reach and views, for the charts (today's are still counting).
    let day_start = until.div_euclid(86_400) * 86_400;
    let yesterday = utc_date((day_start - 86_400) * 1000);
    match instagram::account_totals(http, t, &user, "reach,views", day_start - 86_400, day_start)
        .await
    {
        Ok(day) => {
            let day: Vec<(String, f64)> = day
                .into_iter()
                .filter_map(|(k, v)| {
                    let m = match k.as_str() {
                        "reach" => metric::REACH_DAY,
                        "views" => metric::VIEWS_DAY,
                        _ => return None,
                    };
                    Some((m.to_string(), v))
                })
                .collect();
            figures.daily.push((yesterday, day));
        }
        Err(e) => warnings.push(format!("Daily reach: {e}")),
    }

    match instagram::recent_media(http, t, 25).await {
        Ok(media) => {
            let mut insight_error = None;
            for (i, m) in media.into_iter().enumerate() {
                let mut metrics: Vec<(String, f64)> = Vec::new();
                if i < instagram::MAX_MEDIA_INSIGHTS && insight_error.is_none() {
                    match instagram::media_insights(http, t, &m.id).await {
                        Ok(v) => metrics = v,
                        Err(e) => insight_error = Some(e),
                    }
                }
                if metrics.is_empty() {
                    metrics.extend(m.like_count.map(|v| ("likes".to_string(), v)));
                    metrics.extend(m.comments_count.map(|v| ("comments".to_string(), v)));
                }
                figures.posts.push(PostRow {
                    post_id: m.id,
                    kind: m.media_type,
                    posted_at: m.timestamp,
                    permalink: m.permalink,
                    caption: m.caption,
                    metrics,
                });
            }
            if let Some(e) = insight_error {
                warnings.push(format!("Post insights: {e}"));
            }
        }
        Err(e) => warnings.push(format!("Recent posts: {e}")),
    }

    for b in BREAKDOWNS {
        match instagram::demographics(http, t, &user, b).await {
            Ok(rows) => figures
                .audience
                .extend(rows.into_iter().map(|(k, v)| (b.to_string(), k, v))),
            // Instagram has no demographics for accounts under 100 followers; not a fault.
            Err(_) if profile.followers.is_some_and(|f| f < 100.0) => break,
            Err(e) => {
                warnings.push(format!("Audience: {e}"));
                break;
            }
        }
    }
    warnings.dedup();
    Ok((figures, warnings))
}

/// TikTok gives account totals and per-video lifetime counts; the 28-day figures are the sums over
/// videos posted in the last 28 days.
async fn collect_tiktok(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    by: Collected<'_>,
    stored: &str,
    now: i64,
) -> Result<(Figures, Vec<String>), String> {
    let mut warnings = Vec::new();
    let app = ctx
        .config
        .tiktok
        .as_ref()
        .ok_or("Set TIKTOK_CLIENT_KEY and the TIKTOK_CLIENT_SECRET secret first.")?;
    let mut token = tt_token(&decrypt_secret(ctx, stored)?);
    // Access tokens last a day, so the daily collection nearly always renews first.
    if token.expires_at - now < 3_600_000 {
        if token.refresh_expires_at <= now {
            return Err("TikTok's sign-in expired. Connect TikTok again.".into());
        }
        token = tiktok::refresh(ctx.http, app, &token, now).await?;
        renew_secret(ctx, store, Platform::Tiktok, stored, &tt_token_json(&token)).await?;
    }
    check_account(by, &token.open_id)?;
    let t = token.access_token.as_str();
    let http = ctx.http;
    let profile = tiktok::profile(http, t).await?;

    let mut vals: Vec<(String, f64)> = [
        (metric::FOLLOWERS, profile.followers),
        (metric::FOLLOWING, profile.following),
        (metric::POSTS, profile.videos),
        (metric::LIKES_TOTAL, profile.likes),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k.to_string(), v?)))
    .collect();

    let secs = now / 1000;
    let history_since = secs - HISTORY_DAYS * 86_400;
    let period_since = secs - i64::from(PERIOD_DAYS) * 86_400;
    let mut posts = Vec::new();
    match tiktok::videos_since(http, t, history_since).await {
        Ok(videos) => {
            let recent = videos.iter().filter(|v| v.create_time >= period_since);
            let (mut views, mut inter) = (0.0, 0.0);
            for v in recent {
                views += v.views.unwrap_or(0.0);
                inter +=
                    v.likes.unwrap_or(0.0) + v.comments.unwrap_or(0.0) + v.shares.unwrap_or(0.0);
            }
            vals.push((metric::VIEWS_28D.into(), views));
            vals.push((metric::INTERACTIONS_28D.into(), inter));
            vals.push((metric::PERIOD.into(), f64::from(PERIOD_DAYS)));
            posts = videos
                .into_iter()
                .map(|v| PostRow {
                    post_id: v.id,
                    kind: "video".into(),
                    posted_at: rfc3339(v.create_time * 1000),
                    permalink: v.share_url,
                    caption: v.description,
                    metrics: [
                        ("views", v.views),
                        ("likes", v.likes),
                        ("comments", v.comments),
                        ("shares", v.shares),
                    ]
                    .into_iter()
                    .filter_map(|(k, x)| Some((k.to_string(), x?)))
                    .collect(),
                })
                .collect();
        }
        Err(e) => warnings.push(format!("Videos: {e}")),
    }
    let figures = Figures {
        username: profile.username,
        daily: vec![(utc_date(now), vals)],
        posts,
        audience: Vec::new(),
    };
    Ok((figures, warnings))
}

// ---- views -------------------------------------------------------------------------------------

fn stat(key: &str, value: f64, unit: Unit, note: &str) -> Stat {
    Stat {
        key: key.into(),
        label: metric_label(key).into(),
        value,
        unit,
        note: note.into(),
    }
}

/// The days each day's period figures cover, for the days that stored one.
fn periods(daily: &[DailyValue]) -> BTreeMap<&str, u32> {
    daily
        .iter()
        .filter(|d| d.metric == metric::PERIOD)
        .filter_map(|d| Some((d.day.as_str(), period_days(d.value)?)))
        .collect()
}

/// A figure from `day`, labelled with the period that day's figures cover ("Reach, 30 days").
fn day_stat(key: &str, day: &str, value: f64, periods: &BTreeMap<&str, u32>) -> Stat {
    let days = periods.get(day).copied().unwrap_or(PERIOD_DAYS);
    Stat {
        label: period_label(key, days).unwrap_or_else(|| metric_label(key).into()),
        ..stat(key, value, Unit::Count, "")
    }
}

/// The latest stored value of each metric: (day, value).
fn latest(daily: &[DailyValue]) -> BTreeMap<&str, (&str, f64)> {
    let mut out = BTreeMap::new();
    for d in daily {
        out.insert(d.metric.as_str(), (d.day.as_str(), d.value));
    }
    out
}

/// The latest engagement rate, from one day's period interactions and reach (or views): the
/// latest day that has both, so figures from different days (an import and a typed figure) never
/// mix. It names that day's period, and comes with the day.
fn rate(p: Platform, daily: &[DailyValue]) -> Option<(&str, Stat)> {
    let mut days: BTreeMap<&str, [Option<f64>; 3]> = BTreeMap::new();
    for d in daily {
        let i = match d.metric.as_str() {
            metric::INTERACTIONS_28D => 0,
            metric::REACH_28D => 1,
            metric::VIEWS_28D => 2,
            _ => continue,
        };
        days.entry(d.day.as_str()).or_default()[i] = Some(d.value);
    }
    let (day, r) = days
        .iter()
        .rev()
        .find_map(|(day, [i, r, v])| Some((*day, engagement_rate(p, *i, *r, *v)?)))?;
    let period = periods(daily).get(day).copied().unwrap_or(PERIOD_DAYS);
    let stat = Stat {
        label: period_label("engagement_rate", period)
            .unwrap_or_else(|| metric_label("engagement_rate").into()),
        ..stat(
            "engagement_rate",
            r,
            Unit::Percent,
            &engagement_note(p, period),
        )
    };
    Some((day, stat))
}

/// The figure each post is ranked by: reach where the platform reports it, views otherwise.
fn rank_metric(p: Platform) -> &'static str {
    match p {
        Platform::Instagram => "reach",
        Platform::Tiktok => "views",
    }
}

pub async fn admin_view(ctx: &Ctx<'_>) -> R<AdminAnalytics> {
    let store = db(ctx)?;
    let now = ctx.clock.now_ms();
    let from = utc_date(now - HISTORY_DAYS * DAY_MS);
    let accounts = store.analytics_accounts().await.map_err(store_err)?;
    let mut platforms = Vec::new();
    for p in Platform::ALL {
        let acct = accounts.iter().find(|a| a.platform == p);
        let daily = store.daily_since(p, &from).await.map_err(store_err)?;
        let l = latest(&daily);
        let per = periods(&daily);
        let mut stats: Vec<Stat> = LATEST
            .iter()
            .filter_map(|k| l.get(k).map(|(day, v)| day_stat(k, day, *v, &per)))
            .collect();
        stats.extend(rate(p, &daily).map(|(_, stat)| stat));
        let series = CHARTED
            .iter()
            .filter_map(|k| {
                let points: Vec<(String, f64)> = daily
                    .iter()
                    .filter(|d| d.metric == *k)
                    .map(|d| (d.day.clone(), d.value))
                    .collect();
                (!points.is_empty()).then(|| Series {
                    metric: k.to_string(),
                    label: metric_label(k).into(),
                    points,
                })
            })
            .collect();
        let mut posts = store.posts_since(p, &from).await.map_err(store_err)?;
        let rank = rank_metric(p);
        let score = |post: &PostRow| {
            post.metrics
                .iter()
                .find(|(k, _)| k == rank)
                .map(|(_, v)| *v)
                .unwrap_or(-1.0)
        };
        posts.sort_by(|a, b| score(b).total_cmp(&score(a)));
        let top_posts = posts
            .into_iter()
            .take(TOP_POSTS)
            .map(|post| PostStats {
                post_id: post.post_id,
                kind: post.kind,
                posted_at: post.posted_at,
                permalink: post.permalink,
                caption: post.caption,
                metrics: post
                    .metrics
                    .iter()
                    .map(|(k, v)| Stat {
                        label: post_metric_label(k).into(),
                        ..stat(k, *v, Unit::Count, "")
                    })
                    .collect(),
            })
            .collect();
        let audience = audience_view(store.audience(p).await.map_err(store_err)?);
        // Why the last connect failed, also when an earlier connection or upload is still shown.
        let connect_error = store
            .analytics_setting(&setting_key(p, "connect_error"))
            .await
            .map_err(store_err)?;
        let last_error = [connect_error, acct.map(|a| a.last_error.clone())]
            .into_iter()
            .flatten()
            .filter(|e| !e.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        platforms.push(AdminPlatform {
            platform: p,
            connected: acct.is_some_and(|a| a.source == "api"),
            imported: acct.is_some_and(|a| a.source == "import"),
            can_connect: can_connect(ctx, p),
            username: acct.map(|a| a.username.clone()).unwrap_or_default(),
            last_sync_at: acct.and_then(|a| a.last_sync_at.clone()),
            switch: switch::question(ctx, store, p).await?,
            last_error,
            latest: stats,
            series,
            top_posts,
            audience,
        });
    }
    Ok(AdminAnalytics { platforms })
}

/// (breakdown, bucket, count) → each breakdown's largest buckets as shares of its total.
fn audience_view(rows: Vec<(String, String, f64)>) -> Vec<AudienceBreakdown> {
    BREAKDOWNS
        .iter()
        .filter_map(|b| {
            let mut buckets: Vec<(String, f64)> = rows
                .iter()
                .filter(|(k, _, _)| k == b)
                .map(|(_, bucket, v)| (bucket.clone(), *v))
                .collect();
            let total: f64 = buckets.iter().map(|x| x.1).sum();
            if total <= 0.0 {
                return None;
            }
            buckets.sort_by(|a, b| b.1.total_cmp(&a.1));
            buckets.truncate(AUDIENCE_BUCKETS);
            for x in &mut buckets {
                x.1 /= total;
            }
            Some(AudienceBreakdown {
                breakdown: b.to_string(),
                buckets,
            })
        })
        .collect()
}

/// The few figures brands see: followers, reach (or views for TikTok) and engagement rate, per
/// platform, plus followers added up. A platform appears once it has a follower count.
pub async fn public_view(ctx: &Ctx<'_>) -> R<PublicStats> {
    let store = db(ctx)?;
    let now = ctx.clock.now_ms();
    let from = utc_date(now - PUBLIC_DAYS * DAY_MS);
    let accounts = store.analytics_accounts().await.map_err(store_err)?;
    let mut out = PublicStats::default();
    for p in Platform::ALL {
        let daily = store.daily_since(p, &from).await.map_err(store_err)?;
        let l = latest(&daily);
        let Some((day, followers)) = l.get(metric::FOLLOWERS).copied() else {
            continue;
        };
        let mut oldest = day;
        let mut stats = vec![stat(metric::FOLLOWERS, followers, Unit::Count, "")];
        let period = match p {
            Platform::Instagram => metric::REACH_28D,
            Platform::Tiktok => metric::VIEWS_28D,
        };
        if let Some((period_day, v)) = l.get(period) {
            oldest = oldest.min(period_day);
            stats.push(day_stat(period, period_day, *v, &periods(&daily)));
        }
        if let Some((rate_day, rate)) = rate(p, &daily) {
            oldest = oldest.min(rate_day);
            stats.push(rate);
        }
        // One date stands under all the figures, so it's the oldest one's.
        if out.as_of.as_deref().is_none_or(|d| oldest < d) {
            out.as_of = Some(oldest.to_string());
        }
        out.platforms.push(PublicPlatform {
            platform: p,
            username: accounts
                .iter()
                .find(|a| a.platform == p)
                .map(|a| a.username.clone())
                .unwrap_or_default(),
            stats,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_encoding() {
        assert_eq!(
            enc_query(&[("a", "x y"), ("redirect_uri", "https://e.test/cb?x=1")]),
            "a=x%20y&redirect_uri=https%3A%2F%2Fe.test%2Fcb%3Fx%3D1"
        );
    }

    #[test]
    fn audience_shares() {
        let v = audience_view(vec![
            ("age".into(), "25-34".into(), 30.0),
            ("age".into(), "18-24".into(), 10.0),
            ("gender".into(), "F".into(), 0.0),
        ]);
        assert_eq!(v.len(), 1);
        assert_eq!(
            v[0].buckets,
            vec![("25-34".into(), 0.75), ("18-24".into(), 0.25)]
        );
    }
}
