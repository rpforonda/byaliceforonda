//! TikTok through its official Login Kit and Display API (open.tiktokapis.com, v2).
//!
//! What TikTok's API offers a creator's own account: follower, following, total-likes and video
//! counts, and each video's lifetime views, likes, comments and shares. No account reach and no
//! audience breakdowns. So TikTok's period figures are worked out from the videos posted in the
//! last 28 days: their views, and their likes + comments + shares.
//!
//! An app works in TikTok's sandbox (the developer's own and invited test accounts) until TikTok
//! approves it; the code is the same either way.

use super::{Body, HttpClient, HttpRequest, enc_query};
use serde::Deserialize;

pub const SCOPES: &str = "user.info.basic,user.info.profile,user.info.stats,video.list";
const API: &str = "https://open.tiktokapis.com/v2";
/// Pages of 20 videos read per collection (each is one request).
pub const MAX_VIDEO_PAGES: usize = 5;

#[derive(Debug, Clone)]
pub struct App {
    pub client_key: String,
    pub client_secret: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub access_token: String,
    /// Unix ms
    pub expires_at: i64,
    pub refresh_token: String,
    pub refresh_expires_at: i64,
    pub open_id: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub username: String,
    pub followers: Option<f64>,
    pub following: Option<f64>,
    pub likes: Option<f64>,
    pub videos: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub id: String,
    /// Unix seconds
    pub create_time: i64,
    pub share_url: String,
    pub description: String,
    pub views: Option<f64>,
    pub likes: Option<f64>,
    pub comments: Option<f64>,
    pub shares: Option<f64>,
}

pub fn authorize_url(app: &App, redirect_uri: &str, state: &str) -> String {
    format!(
        "https://www.tiktok.com/v2/auth/authorize/?{}",
        enc_query(&[
            ("client_key", &app.client_key),
            ("scope", SCOPES),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("state", state),
        ])
    )
}

/// TikTok's error, in words, from either error shape it uses; nothing else from the response.
fn api_error(status: u16, body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let code = v["error"]["code"]
        .as_str()
        .or_else(|| v["error"].as_str())
        .unwrap_or("");
    let msg = v["error"]["message"]
        .as_str()
        .or_else(|| v["error_description"].as_str())
        .unwrap_or("");
    if matches!(
        code,
        "access_token_invalid" | "invalid_grant" | "scope_not_authorized" | "token_expired"
    ) {
        return "TikTok's sign-in has expired or was revoked. Connect TikTok again.".into();
    }
    let detail: String = match (code, msg) {
        ("", "") => "no details".into(),
        (c, "") => c.into(),
        ("", m) => m.into(),
        (c, m) => format!("{m} ({c})"),
    };
    format!(
        "TikTok answered {status}: {}",
        detail.chars().take(200).collect::<String>()
    )
}

/// A v2 answer: `data` when `error.code` is "ok" (or absent).
fn data(status: u16, body: &str) -> Result<serde_json::Value, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "TikTok sent something unexpected.".to_string())?;
    let code = v["error"]["code"].as_str().unwrap_or("ok");
    if status != 200 || code != "ok" {
        return Err(api_error(status, body));
    }
    Ok(v["data"].clone())
}

async fn token_call(
    http: &dyn HttpClient,
    form: &[(&str, &str)],
    now_ms: i64,
) -> Result<Token, String> {
    let (status, body) = http
        .send("POST", &format!("{API}/oauth/token/"), Some(form))
        .await?;
    #[derive(Deserialize)]
    struct T {
        access_token: Option<String>,
        expires_in: Option<i64>,
        refresh_token: Option<String>,
        refresh_expires_in: Option<i64>,
        open_id: Option<String>,
    }
    let t: T = serde_json::from_str(&body).map_err(|_| api_error(status, &body))?;
    match (status, t.access_token, t.refresh_token) {
        (200, Some(access_token), Some(refresh_token)) => Ok(Token {
            access_token,
            expires_at: now_ms + t.expires_in.unwrap_or(86_400) * 1000,
            refresh_token,
            refresh_expires_at: now_ms + t.refresh_expires_in.unwrap_or(365 * 86_400) * 1000,
            open_id: t.open_id.unwrap_or_default(),
        }),
        _ => Err(api_error(status, &body)),
    }
}

pub async fn exchange_code(
    http: &dyn HttpClient,
    app: &App,
    redirect_uri: &str,
    code: &str,
    now_ms: i64,
) -> Result<Token, String> {
    token_call(
        http,
        &[
            ("client_key", &app.client_key),
            ("client_secret", &app.client_secret),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
        ],
        now_ms,
    )
    .await
}

/// A fresh access token (they last a day). TikTok may also send a new refresh token.
pub async fn refresh(
    http: &dyn HttpClient,
    app: &App,
    t: &Token,
    now_ms: i64,
) -> Result<Token, String> {
    let mut fresh = token_call(
        http,
        &[
            ("client_key", &app.client_key),
            ("client_secret", &app.client_secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh_token),
        ],
        now_ms,
    )
    .await?;
    if fresh.open_id.is_empty() {
        fresh.open_id = t.open_id.clone();
    }
    Ok(fresh)
}

pub async fn profile(http: &dyn HttpClient, token: &str) -> Result<Profile, String> {
    let url = format!(
        "{API}/user/info/?fields=open_id,username,display_name,follower_count,following_count,likes_count,video_count"
    );
    let (status, body) = http
        .request(HttpRequest {
            method: "GET",
            url: &url,
            bearer: Some(token),
            body: Body::None,
        })
        .await?;
    let u = &data(status, &body)?["user"];
    Ok(Profile {
        username: u["username"]
            .as_str()
            .or_else(|| u["display_name"].as_str())
            .unwrap_or_default()
            .to_string(),
        followers: u["follower_count"].as_f64(),
        following: u["following_count"].as_f64(),
        likes: u["likes_count"].as_f64(),
        videos: u["video_count"].as_f64(),
    })
}

/// The account's videos posted at or after `since` (Unix seconds), newest first, reading at most
/// [`MAX_VIDEO_PAGES`] pages.
pub async fn videos_since(
    http: &dyn HttpClient,
    token: &str,
    since: i64,
) -> Result<Vec<Video>, String> {
    let url = format!(
        "{API}/video/list/?fields=id,create_time,share_url,video_description,view_count,like_count,comment_count,share_count"
    );
    let mut out = Vec::new();
    let mut cursor: Option<i64> = None;
    for _ in 0..MAX_VIDEO_PAGES {
        let body_json = match cursor {
            Some(c) => serde_json::json!({ "max_count": 20, "cursor": c }),
            None => serde_json::json!({ "max_count": 20 }),
        };
        let (status, body) = http
            .request(HttpRequest {
                method: "POST",
                url: &url,
                bearer: Some(token),
                body: Body::Json(body_json.to_string()),
            })
            .await?;
        let d = data(status, &body)?;
        let mut older = false;
        for v in d["videos"].as_array().into_iter().flatten() {
            let Some(id) = v["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| v["id"].as_i64().map(|n| n.to_string()))
            else {
                continue;
            };
            let create_time = v["create_time"].as_i64().unwrap_or(0);
            if create_time < since {
                older = true;
                continue;
            }
            out.push(Video {
                id,
                create_time,
                share_url: v["share_url"].as_str().unwrap_or_default().to_string(),
                description: v["video_description"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(140)
                    .collect(),
                views: v["view_count"].as_f64(),
                likes: v["like_count"].as_f64(),
                comments: v["comment_count"].as_f64(),
                shares: v["share_count"].as_f64(),
            });
        }
        if older || !d["has_more"].as_bool().unwrap_or(false) {
            break;
        }
        cursor = d["cursor"].as_i64();
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}
