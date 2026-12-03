//! Instagram API with Instagram Login (a professional account, no Facebook Page needed).
//!
//! Official endpoints only: sign-in on instagram.com, tokens on api.instagram.com and
//! graph.instagram.com, profile, account insights and media insights on graph.instagram.com.
//! Account insights are kept by Instagram for about 90 days, so the daily cron stores a snapshot.
//!
//! Metrics used (current as of v26/v27): `reach`, `views`, `total_interactions`,
//! `accounts_engaged` (account, total_value); `reach`, `views`, `likes`, `comments`, `shares`,
//! `saved`, `total_interactions` (media); `follower_demographics` (age, gender, country, city).
//! Not used because Instagram removed them: `impressions`, `profile_views`, `plays`, `video_views`.

use super::{HttpClient, enc_query};
use orders::analytics::metric;
use serde::Deserialize;

pub const API_VERSION: &str = "v26.0";
pub const SCOPES: &str = "instagram_business_basic,instagram_business_manage_insights";
const GRAPH: &str = "https://graph.instagram.com";

/// How many recent posts get their insights read per collection. Each is one request, and a
/// free-plan Worker invocation may make 50 in all: Instagram uses up to 8 + 15, TikTok up to 7,
/// Facebook up to 4 + 12.
pub const MAX_MEDIA_INSIGHTS: usize = 15;

#[derive(Debug, Clone)]
pub struct App {
    pub app_id: String,
    pub app_secret: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub access_token: String,
    /// Unix ms
    pub expires_at: i64,
    pub obtained_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub user_id: String,
    pub username: String,
    pub followers: Option<f64>,
    pub follows: Option<f64>,
    pub media_count: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub id: String,
    pub media_type: String,
    pub permalink: String,
    pub timestamp: String,
    pub caption: String,
    pub like_count: Option<f64>,
    pub comments_count: Option<f64>,
}

pub fn authorize_url(app: &App, redirect_uri: &str, state: &str) -> String {
    format!(
        "https://www.instagram.com/oauth/authorize?{}",
        enc_query(&[
            ("client_id", &app.app_id),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("state", state),
        ])
    )
}

/// Instagram's error message from a JSON error body, without anything else from the response.
fn api_error(status: u16, body: &str) -> String {
    #[derive(Deserialize)]
    struct Outer {
        error: Option<Inner>,
        error_message: Option<String>,
    }
    #[derive(Deserialize)]
    struct Inner {
        message: Option<String>,
        code: Option<i64>,
    }
    let parsed: Option<Outer> = serde_json::from_str(body).ok();
    let msg = parsed
        .as_ref()
        .and_then(|o| {
            o.error
                .as_ref()
                .and_then(|e| {
                    e.message.clone().map(|m| match e.code {
                        Some(c) => format!("{m} (code {c})"),
                        None => m,
                    })
                })
                .or_else(|| o.error_message.clone())
        })
        .unwrap_or_else(|| "no details".into());
    let mut msg: String = msg.chars().take(200).collect();
    if status == 190 || msg.contains("code 190") {
        msg = "Instagram's sign-in has expired or was revoked. Connect Instagram again.".into();
    }
    format!("Instagram answered {status}: {msg}")
}

async fn get_json(http: &dyn HttpClient, url: &str) -> Result<serde_json::Value, String> {
    let (status, body) = http.send("GET", url, None).await?;
    if status != 200 {
        return Err(api_error(status, &body));
    }
    serde_json::from_str(&body).map_err(|_| "Instagram sent something unexpected.".to_string())
}

/// Sign-in code → long-lived token (60 days) and the account's user id.
pub async fn exchange_code(
    http: &dyn HttpClient,
    app: &App,
    redirect_uri: &str,
    code: &str,
    now_ms: i64,
) -> Result<(Token, String), String> {
    let (status, body) = http
        .send(
            "POST",
            "https://api.instagram.com/oauth/access_token",
            Some(&[
                ("client_id", &app.app_id),
                ("client_secret", &app.app_secret),
                ("grant_type", "authorization_code"),
                ("redirect_uri", redirect_uri),
                ("code", code),
            ]),
        )
        .await?;
    if status != 200 {
        return Err(api_error(status, &body));
    }
    #[derive(Deserialize)]
    struct Short {
        access_token: String,
        user_id: serde_json::Value,
    }
    let short: Short = serde_json::from_str(&body)
        .map_err(|_| "Instagram's sign-in answer was unexpected.".to_string())?;
    let user_id = match short.user_id {
        serde_json::Value::String(s) => s,
        v => v.to_string(),
    };
    let url = format!(
        "{GRAPH}/access_token?{}",
        enc_query(&[
            ("grant_type", "ig_exchange_token"),
            ("client_secret", &app.app_secret),
            ("access_token", &short.access_token),
        ])
    );
    Ok((long_lived(http, &url, now_ms).await?, user_id))
}

/// A fresh 60-day token. Instagram refreshes only tokens at least 24 hours old and not expired.
pub async fn refresh(http: &dyn HttpClient, token: &Token, now_ms: i64) -> Result<Token, String> {
    let url = format!(
        "{GRAPH}/refresh_access_token?{}",
        enc_query(&[
            ("grant_type", "ig_refresh_token"),
            ("access_token", &token.access_token),
        ])
    );
    long_lived(http, &url, now_ms).await
}

async fn long_lived(http: &dyn HttpClient, url: &str, now_ms: i64) -> Result<Token, String> {
    let v = get_json(http, url).await?;
    let access_token = v["access_token"]
        .as_str()
        .ok_or("Instagram sent no token.")?
        .to_string();
    let secs = v["expires_in"].as_i64().unwrap_or(60 * 24 * 3600);
    Ok(Token {
        access_token,
        expires_at: now_ms + secs * 1000,
        obtained_at: now_ms,
    })
}

/// Refresh when the token is past a day old and has under 20 days left.
pub fn wants_refresh(t: &Token, now_ms: i64) -> bool {
    const DAY: i64 = 24 * 3600 * 1000;
    now_ms - t.obtained_at > DAY && t.expires_at - now_ms < 20 * DAY && t.expires_at > now_ms
}

fn url(path: &str, token: &str, params: &[(&str, &str)]) -> String {
    let mut q: Vec<(&str, &str)> = params.to_vec();
    q.push(("access_token", token));
    format!("{GRAPH}/{API_VERSION}/{path}?{}", enc_query(&q))
}

pub async fn profile(http: &dyn HttpClient, token: &str) -> Result<Profile, String> {
    let v = get_json(
        http,
        &url(
            "me",
            token,
            &[(
                "fields",
                "user_id,username,followers_count,follows_count,media_count",
            )],
        ),
    )
    .await?;
    let id = match &v["user_id"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => v["id"].as_str().unwrap_or_default().to_string(),
    };
    Ok(Profile {
        user_id: id,
        username: v["username"].as_str().unwrap_or_default().to_string(),
        followers: v["followers_count"].as_f64(),
        follows: v["follows_count"].as_f64(),
        media_count: v["media_count"].as_f64(),
    })
}

/// Account metrics added up between `since` and `until` (Unix seconds), as Instagram reports
/// them: (metric name, value). Metrics with no data are left out.
pub async fn account_totals(
    http: &dyn HttpClient,
    token: &str,
    user_id: &str,
    metrics: &str,
    since: i64,
    until: i64,
) -> Result<Vec<(String, f64)>, String> {
    let (since, until) = (since.to_string(), until.to_string());
    let v = get_json(
        http,
        &url(
            &format!("{user_id}/insights"),
            token,
            &[
                ("metric", metrics),
                ("period", "day"),
                ("metric_type", "total_value"),
                ("since", &since),
                ("until", &until),
            ],
        ),
    )
    .await?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d["name"].as_str()?.to_string(),
                d["total_value"]["value"].as_f64()?,
            ))
        })
        .collect())
}

/// Follower demographics for the last 30 days: (bucket, count), largest first. Instagram sends
/// nothing for accounts under 100 followers.
pub async fn demographics(
    http: &dyn HttpClient,
    token: &str,
    user_id: &str,
    breakdown: &str,
) -> Result<Vec<(String, f64)>, String> {
    let v = get_json(
        http,
        &url(
            &format!("{user_id}/insights"),
            token,
            &[
                ("metric", "follower_demographics"),
                ("period", "lifetime"),
                ("timeframe", "this_month"),
                ("metric_type", "total_value"),
                ("breakdown", breakdown),
            ],
        ),
    )
    .await?;
    let mut out: Vec<(String, f64)> = v["data"][0]["total_value"]["breakdowns"][0]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let key = r["dimension_values"]
                .as_array()?
                .iter()
                .filter_map(|d| d.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Some((key, r["value"].as_f64()?))
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(out)
}

/// The account's most recent posts (one page, newest first).
pub async fn recent_media(
    http: &dyn HttpClient,
    token: &str,
    limit: usize,
) -> Result<Vec<Media>, String> {
    let limit = limit.to_string();
    let v = get_json(
        http,
        &url(
            "me/media",
            token,
            &[
                (
                    "fields",
                    "id,media_type,permalink,timestamp,caption,like_count,comments_count",
                ),
                ("limit", &limit),
            ],
        ),
    )
    .await?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(Media {
                id: m["id"].as_str()?.to_string(),
                media_type: m["media_type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
                permalink: m["permalink"].as_str().unwrap_or_default().to_string(),
                timestamp: m["timestamp"].as_str().unwrap_or_default().to_string(),
                caption: m["caption"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(140)
                    .collect(),
                like_count: m["like_count"].as_f64(),
                comments_count: m["comments_count"].as_f64(),
            })
        })
        .collect())
}

/// Lifetime metrics of one post or reel.
pub async fn media_insights(
    http: &dyn HttpClient,
    token: &str,
    media_id: &str,
) -> Result<Vec<(String, f64)>, String> {
    let v = get_json(
        http,
        &url(
            &format!("{media_id}/insights"),
            token,
            &[(
                "metric",
                "reach,views,likes,comments,shares,saved,total_interactions",
            )],
        ),
    )
    .await?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d["name"].as_str()?.to_string(),
                d["values"][0]["value"].as_f64()?,
            ))
        })
        .collect())
}

/// Instagram's name → the stored 28-day metric name.
pub fn period_metric(name: &str) -> Option<&'static str> {
    Some(match name {
        "reach" => metric::REACH_28D,
        "views" => metric::VIEWS_28D,
        "total_interactions" => metric::INTERACTIONS_28D,
        "accounts_engaged" => metric::ACCOUNTS_ENGAGED_28D,
        _ => return None,
    })
}
