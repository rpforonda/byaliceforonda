//! Creator analytics: collects each platform's own figures through its official API, stores a
//! daily snapshot in the analytics database (`ANALYTICS_DB`, kept apart from orders), and builds
//! the admin dashboard and the few public figures on the collaborate page from that stored data.
//!
//! Each platform has its own module and its own metric names. Nothing adds one platform's reach
//! to another's views; the only combined figure is followers.
//!
//! Without the `ANALYTICS_DB` binding every analytics endpoint answers 503 and the cron skips
//! collection, so the Worker deploys and runs the same with or without it.

pub mod instagram;
pub mod store;

use crate::crypto;
use crate::handlers::{Ctx, R, error, internal, json, log, store_err};
use crate::http::{ApiRequest, ApiResponse};
use crate::time::{rfc3339, utc_date};
use async_trait::async_trait;
use orders::analytics::*;
use std::collections::BTreeMap;
use store::*;

/// Outbound HTTPS, so the platform clients run natively in tests with a fake.
#[async_trait(?Send)]
pub trait HttpClient {
    /// A GET, or a POST with an urlencoded form. Answers (status, body).
    async fn send(
        &self,
        method: &str,
        url: &str,
        form: Option<&[(&str, &str)]>,
    ) -> Result<(u16, String), String>;
}

/// Refuses every request (the cron's stand-in when nothing is connected, and some tests).
pub struct NoHttp;

#[async_trait(?Send)]
impl HttpClient for NoHttp {
    async fn send(
        &self,
        _: &str,
        _: &str,
        _: Option<&[(&str, &str)]>,
    ) -> Result<(u16, String), String> {
        Err("no network here".into())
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

pub const CALLBACK_PATH: &str = "/api/admin/analytics/instagram/callback";
/// Where the browser lands after connecting (the admin page's analytics tab).
const ADMIN_PAGE: &str = "/admin/";
const IG_TOKEN: &str = "instagram_token";
const IG_STATE: &str = "instagram_oauth_state";
const IG_CONNECT_ERROR: &str = "instagram_connect_error";
const STATE_TTL_MS: i64 = 15 * 60 * 1000;
const DAY_MS: i64 = 86_400_000;
/// How far back the dashboard reads.
pub const HISTORY_DAYS: i64 = 90;
/// How far back the public figures look for a latest value.
const PUBLIC_DAYS: i64 = 14;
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
        Platform::Tiktok | Platform::Facebook => false,
    }
}

// ---- endpoints ---------------------------------------------------------------------------------

/// `/api/admin/analytics/...` (Access has already been checked).
pub async fn admin(ctx: &Ctx<'_>, req: &ApiRequest, m: &str, segs: &[&str]) -> R<ApiResponse> {
    match (m, segs) {
        ("GET", []) => Ok(json(200, &admin_view(ctx).await?)),
        ("POST", ["sync"]) => {
            sync_all(ctx).await?;
            Ok(json(200, &admin_view(ctx).await?))
        }
        ("POST", ["instagram", "connect"]) => connect(ctx).await,
        ("GET", ["instagram", "callback"]) => Ok(callback(ctx, req).await),
        ("DELETE", [p]) => {
            let p = Platform::from_key(p).ok_or_else(|| error(404, "Not found."))?;
            let store = db(ctx)?;
            store.delete_analytics_account(p).await.map_err(store_err)?;
            if p == Platform::Instagram {
                store
                    .delete_analytics_setting(IG_TOKEN)
                    .await
                    .map_err(store_err)?;
            }
            Ok(json(200, &admin_view(ctx).await?))
        }
        (_, [] | ["sync"] | ["instagram", "connect" | "callback"] | [_]) => {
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

async fn connect(ctx: &Ctx<'_>) -> R<ApiResponse> {
    let app = ctx.config.instagram.as_ref().ok_or_else(|| {
        error(
            409,
            "Set INSTAGRAM_APP_ID and the INSTAGRAM_APP_SECRET secret first.",
        )
    })?;
    let store = db(ctx)?;
    let state = crypto::hex(&crypto::random_bytes::<16>().map_err(|e| internal("random", e))?);
    let now = ctx.clock.now_ms();
    store
        .set_analytics_setting(IG_STATE, &format!("{state}|{now}"), &rfc3339(now))
        .await
        .map_err(store_err)?;
    let redirect = format!("{}{CALLBACK_PATH}", ctx.origin);
    Ok(json(
        200,
        &ConnectUrl {
            url: instagram::authorize_url(app, &redirect, &state),
        },
    ))
}

fn redirect(to: &str) -> ApiResponse {
    let mut res = json(303, &serde_json::json!({}));
    res.headers.push(("location".into(), to.into()));
    res
}

/// Instagram sends the browser back here. Always redirects to the admin page; a problem is
/// shown there.
async fn callback(ctx: &Ctx<'_>, req: &ApiRequest) -> ApiResponse {
    let done = format!("{ADMIN_PAGE}?view=analytics");
    match finish_connect(ctx, req).await {
        Ok(()) => {
            if let Some(s) = ctx.analytics {
                let _ = s.delete_analytics_setting(IG_CONNECT_ERROR).await;
            }
            redirect(&format!("{done}&connected=instagram"))
        }
        Err(msg) => {
            log(&format!("instagram connect: {msg}"));
            if let Some(s) = ctx.analytics {
                let _ = s
                    .set_analytics_setting(IG_CONNECT_ERROR, &msg, &ctx.now())
                    .await;
            }
            redirect(&format!("{done}&connected=failed"))
        }
    }
}

async fn finish_connect(ctx: &Ctx<'_>, req: &ApiRequest) -> Result<(), String> {
    let store = ctx
        .analytics
        .ok_or("The analytics database isn't connected.")?;
    let app = ctx
        .config
        .instagram
        .as_ref()
        .ok_or("INSTAGRAM_APP_ID or INSTAGRAM_APP_SECRET is missing.")?;
    let saved = store
        .analytics_setting(IG_STATE)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let _ = store.delete_analytics_setting(IG_STATE).await;
    if req.query_param("error").is_some() {
        return Err("Instagram access wasn't allowed. Connect again and choose Allow.".into());
    }
    let (state, at) = saved
        .split_once('|')
        .ok_or("The connect link expired. Start again.")?;
    let given = req.query_param("state").unwrap_or_default();
    let at: i64 = at.parse().unwrap_or(0);
    let now = ctx.clock.now_ms();
    if state.is_empty()
        || !crypto::ct_eq(state.as_bytes(), given.as_bytes())
        || now - at > STATE_TTL_MS
    {
        return Err("The connect link expired or didn't match. Start again.".into());
    }
    let code = req
        .query_param("code")
        .filter(|c| !c.is_empty())
        .ok_or("Instagram sent no code.")?;
    // Instagram appends "#_" to the code in some redirects.
    let code = code.trim_end_matches("#_");
    let redirect = format!("{}{CALLBACK_PATH}", ctx.origin);
    let (token, user_id) = instagram::exchange_code(ctx.http, app, &redirect, code, now).await?;
    save_token(ctx, &token).await?;
    let profile = instagram::profile(ctx.http, &token.access_token).await?;
    let id = if profile.user_id.is_empty() {
        user_id
    } else {
        profile.user_id.clone()
    };
    store
        .put_analytics_account(&AccountRow {
            platform: Platform::Instagram,
            account_id: id,
            username: profile.username,
            source: "api".into(),
            connected_at: rfc3339(now),
            last_sync_at: None,
            last_error: String::new(),
        })
        .await
        .map_err(|e| e.to_string())?;
    sync_platform(ctx, store, Platform::Instagram).await;
    Ok(())
}

// ---- tokens ------------------------------------------------------------------------------------

async fn save_token(ctx: &Ctx<'_>, t: &instagram::Token) -> Result<(), String> {
    let store = ctx
        .analytics
        .ok_or("The analytics database isn't connected.")?;
    let keyring = ctx
        .config
        .keyring
        .as_ref()
        .ok_or("PII_ENC_KEY is missing.")?;
    let plain = serde_json::json!({
        "t": t.access_token,
        "exp": t.expires_at,
        "got": t.obtained_at,
    })
    .to_string();
    let enc = keyring.encrypt(&plain).map_err(|e| e.to_string())?;
    store
        .set_analytics_setting(IG_TOKEN, &enc, &rfc3339(t.obtained_at))
        .await
        .map_err(|e| e.to_string())
}

async fn load_token(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
) -> Result<Option<instagram::Token>, String> {
    let Some(enc) = store
        .analytics_setting(IG_TOKEN)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let keyring = ctx
        .config
        .keyring
        .as_ref()
        .ok_or("PII_ENC_KEY is missing.")?;
    let plain = keyring.decrypt(&enc).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&plain).map_err(|e| e.to_string())?;
    Ok(Some(instagram::Token {
        access_token: v["t"].as_str().unwrap_or_default().to_string(),
        expires_at: v["exp"].as_i64().unwrap_or(0),
        obtained_at: v["got"].as_i64().unwrap_or(0),
    }))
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

async fn sync_platform(ctx: &Ctx<'_>, store: &dyn AnalyticsStore, p: Platform) {
    let now = ctx.clock.now_ms();
    let result = match p {
        Platform::Instagram => sync_instagram(ctx, store, now).await,
        Platform::Tiktok | Platform::Facebook => {
            Err(format!("{} collection isn't built yet.", p.label()))
        }
    };
    let problem = match result {
        Ok(warnings) => warnings.join(" "),
        Err(e) => e,
    };
    if !problem.is_empty() {
        log(&format!("analytics {}: {problem}", p.key()));
    }
    let problem: String = problem.chars().take(500).collect();
    if let Err(e) = store.set_analytics_sync(p, &rfc3339(now), &problem).await {
        log(&format!("analytics {}: {e}", p.key()));
    }
}

/// Fails on what makes the snapshot useless (no token, no profile); anything else becomes a
/// warning and the rest is still stored.
async fn sync_instagram(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    now: i64,
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    let mut token = load_token(ctx, store)
        .await?
        .ok_or("Instagram isn't connected. Connect it on the admin page.")?;
    if token.expires_at <= now {
        return Err("Instagram's sign-in expired. Connect Instagram again.".into());
    }
    if instagram::wants_refresh(&token, now) {
        match instagram::refresh(ctx.http, &token, now).await {
            Ok(t) => {
                save_token(ctx, &t).await?;
                token = t;
            }
            Err(e) => warnings.push(format!("Couldn't renew Instagram's sign-in: {e}")),
        }
    }
    let t = token.access_token.as_str();
    let http = ctx.http;
    let profile = instagram::profile(http, t).await?;
    let user = profile.user_id.clone();
    let today = utc_date(now);
    let stamp = rfc3339(now);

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
        Ok(totals) => vals.extend(
            totals
                .into_iter()
                .filter_map(|(k, v)| Some((instagram::period_metric(&k)?.to_string(), v))),
        ),
        Err(e) => warnings.push(format!("28-day figures: {e}")),
    }
    store
        .put_daily(Platform::Instagram, &today, &vals, "api", &stamp)
        .await
        .map_err(|e| e.to_string())?;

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
            store
                .put_daily(Platform::Instagram, &yesterday, &day, "api", &stamp)
                .await
                .map_err(|e| e.to_string())?;
        }
        Err(e) => warnings.push(format!("Daily reach: {e}")),
    }

    match instagram::recent_media(http, t, 25).await {
        Ok(media) => {
            let mut posts = Vec::with_capacity(media.len());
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
                posts.push(PostRow {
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
            store
                .put_posts(Platform::Instagram, &posts, &stamp)
                .await
                .map_err(|e| e.to_string())?;
        }
        Err(e) => warnings.push(format!("Recent posts: {e}")),
    }

    let mut audience = Vec::new();
    for b in BREAKDOWNS {
        match instagram::demographics(http, t, &user, b).await {
            Ok(rows) => audience.extend(rows.into_iter().map(|(k, v)| (b.to_string(), k, v))),
            // Instagram has no demographics for accounts under 100 followers; not a fault.
            Err(_) if profile.followers.is_some_and(|f| f < 100.0) => break,
            Err(e) => {
                warnings.push(format!("Audience: {e}"));
                break;
            }
        }
    }
    if !audience.is_empty() {
        store
            .put_audience(Platform::Instagram, &today, &audience)
            .await
            .map_err(|e| e.to_string())?;
    }

    if !profile.username.is_empty()
        && let Some(mut acct) = store
            .analytics_accounts()
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|a| a.platform == Platform::Instagram)
        && acct.username != profile.username
    {
        acct.username = profile.username;
        store
            .put_analytics_account(&acct)
            .await
            .map_err(|e| e.to_string())?;
    }
    warnings.dedup();
    Ok(warnings)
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

/// The latest stored value of each metric: (day, value).
fn latest(daily: &[DailyValue]) -> BTreeMap<&str, (&str, f64)> {
    let mut out = BTreeMap::new();
    for d in daily {
        out.insert(d.metric.as_str(), (d.day.as_str(), d.value));
    }
    out
}

/// The latest engagement rate, from the same day's interactions and reach (or views).
fn rate(p: Platform, l: &BTreeMap<&str, (&str, f64)>) -> Option<Stat> {
    let get = |k: &str| l.get(k).map(|x| x.1);
    let r = engagement_rate(
        p,
        get(metric::INTERACTIONS_28D),
        get(metric::REACH_28D),
        get(metric::VIEWS_28D),
    )?;
    Some(stat(
        "engagement_rate",
        r,
        Unit::Percent,
        engagement_note(p),
    ))
}

/// The figure each post is ranked by: reach where the platform reports it, views otherwise.
fn rank_metric(p: Platform) -> &'static str {
    match p {
        Platform::Instagram | Platform::Facebook => "reach",
        Platform::Tiktok => "views",
    }
}

pub async fn admin_view(ctx: &Ctx<'_>) -> R<AdminAnalytics> {
    let store = db(ctx)?;
    let now = ctx.clock.now_ms();
    let from = utc_date(now - HISTORY_DAYS * DAY_MS);
    let accounts = store.analytics_accounts().await.map_err(store_err)?;
    let connect_error = store
        .analytics_setting(IG_CONNECT_ERROR)
        .await
        .map_err(store_err)?
        .unwrap_or_default();
    let mut platforms = Vec::new();
    for p in Platform::ALL {
        let acct = accounts.iter().find(|a| a.platform == p);
        let daily = store.daily_since(p, &from).await.map_err(store_err)?;
        let l = latest(&daily);
        let mut stats: Vec<Stat> = LATEST
            .iter()
            .filter_map(|k| l.get(k).map(|(_, v)| stat(k, *v, Unit::Count, "")))
            .collect();
        stats.extend(rate(p, &l));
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
                    .map(|(k, v)| stat(k, *v, Unit::Count, ""))
                    .collect(),
            })
            .collect();
        let audience = audience_view(store.audience(p).await.map_err(store_err)?);
        let mut last_error = acct.map(|a| a.last_error.clone()).unwrap_or_default();
        if acct.is_none() && p == Platform::Instagram {
            last_error = connect_error.clone();
        }
        platforms.push(AdminPlatform {
            platform: p,
            connected: acct.is_some(),
            can_connect: can_connect(ctx, p),
            username: acct.map(|a| a.username.clone()).unwrap_or_default(),
            last_sync_at: acct.and_then(|a| a.last_sync_at.clone()),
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
    let mut combined = 0u64;
    for p in Platform::ALL {
        let daily = store.daily_since(p, &from).await.map_err(store_err)?;
        let l = latest(&daily);
        let Some((day, followers)) = l.get(metric::FOLLOWERS).copied() else {
            continue;
        };
        combined += followers.max(0.0) as u64;
        if out.as_of.as_deref().is_none_or(|d| d < day) {
            out.as_of = Some(day.to_string());
        }
        let mut stats = vec![stat(metric::FOLLOWERS, followers, Unit::Count, "")];
        let period = match p {
            Platform::Instagram | Platform::Facebook => metric::REACH_28D,
            Platform::Tiktok => metric::VIEWS_28D,
        };
        if let Some((_, v)) = l.get(period) {
            stats.push(stat(period, *v, Unit::Count, ""));
        }
        stats.extend(rate(p, &l));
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
    out.combined_followers = (!out.platforms.is_empty()).then_some(combined);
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
