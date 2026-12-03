//! A Facebook Page through Facebook Login for Business and the Graph API (graph.facebook.com).
//!
//! Official endpoints only. Page metrics used, as Meta lists them after its 2025-2026 changes:
//! `page_total_media_view_unique` (unique viewers, Meta's replacement for page reach),
//! `page_media_view` (content views) and `page_post_engagements`, each for `day` and `days_28`;
//! the Page's `followers_count`. Per post: `post_total_media_view_unique`, `post_media_view`, and
//! the post's reaction, comment and share counts. Not used because Meta removed them:
//! `page_impressions*`, `page_fans`, `page_engaged_users`, `post_impressions*`.
//!
//! The connected person picks the Page on Facebook's own screen; a long-lived Page token is kept.

use super::{HttpClient, enc_query};
use serde::Deserialize;

pub const API_VERSION: &str = "v26.0";
const GRAPH: &str = "https://graph.facebook.com";
/// Asked for when the app has no Login for Business configuration id.
pub const SCOPES: &str = "pages_show_list,pages_read_engagement,read_insights";
/// How many recent posts get their insights read per collection (one request each).
pub const MAX_POST_INSIGHTS: usize = 12;

#[derive(Debug, Clone)]
pub struct App {
    pub app_id: String,
    pub app_secret: String,
    /// Facebook Login for Business configuration; it takes the place of `scope` when set.
    pub config_id: Option<String>,
    /// Which Page to use when the account manages several.
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageToken {
    pub page_id: String,
    pub name: String,
    pub access_token: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub id: String,
    pub username: String,
    pub followers: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub id: String,
    pub created_time: String,
    pub permalink: String,
    pub message: String,
    pub reactions: Option<f64>,
    pub comments: Option<f64>,
    pub shares: Option<f64>,
}

pub fn authorize_url(app: &App, redirect_uri: &str, state: &str) -> String {
    let mut q: Vec<(&str, &str)> = vec![
        ("client_id", &app.app_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("state", state),
    ];
    match &app.config_id {
        Some(c) => q.push(("config_id", c)),
        None => q.push(("scope", SCOPES)),
    }
    format!(
        "https://www.facebook.com/{API_VERSION}/dialog/oauth?{}",
        enc_query(&q)
    )
}

/// Facebook's error message, without anything else from the response.
fn api_error(status: u16, body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let code = v["error"]["code"].as_i64();
    if code == Some(190) {
        return "Facebook's sign-in has expired or was revoked. Connect Facebook again.".into();
    }
    let msg: String = v["error"]["message"]
        .as_str()
        .unwrap_or("no details")
        .chars()
        .take(200)
        .collect();
    match code {
        Some(c) => format!("Facebook answered {status}: {msg} (code {c})"),
        None => format!("Facebook answered {status}: {msg}"),
    }
}

async fn get_json(http: &dyn HttpClient, url: &str) -> Result<serde_json::Value, String> {
    let (status, body) = http.send("GET", url, None).await?;
    if status != 200 {
        return Err(api_error(status, &body));
    }
    serde_json::from_str(&body).map_err(|_| "Facebook sent something unexpected.".to_string())
}

fn url(path: &str, token: &str, params: &[(&str, &str)]) -> String {
    let mut q: Vec<(&str, &str)> = params.to_vec();
    q.push(("access_token", token));
    format!("{GRAPH}/{API_VERSION}/{path}?{}", enc_query(&q))
}

/// Sign-in code → long-lived user token → the Page's own token (which does not expire).
pub async fn exchange_code(
    http: &dyn HttpClient,
    app: &App,
    redirect_uri: &str,
    code: &str,
) -> Result<PageToken, String> {
    let short = get_json(
        http,
        &format!(
            "{GRAPH}/{API_VERSION}/oauth/access_token?{}",
            enc_query(&[
                ("client_id", &app.app_id),
                ("redirect_uri", redirect_uri),
                ("client_secret", &app.app_secret),
                ("code", code),
            ])
        ),
    )
    .await?;
    let short = short["access_token"]
        .as_str()
        .ok_or("Facebook sent no token.")?;
    let long = get_json(
        http,
        &format!(
            "{GRAPH}/{API_VERSION}/oauth/access_token?{}",
            enc_query(&[
                ("grant_type", "fb_exchange_token"),
                ("client_id", &app.app_id),
                ("client_secret", &app.app_secret),
                ("fb_exchange_token", short),
            ])
        ),
    )
    .await?;
    let user_token = long["access_token"]
        .as_str()
        .ok_or("Facebook sent no token.")?;
    let accounts = get_json(
        http,
        &url(
            "me/accounts",
            user_token,
            &[("fields", "id,name,access_token"), ("limit", "100")],
        ),
    )
    .await?;
    #[derive(Deserialize)]
    struct Acct {
        id: String,
        #[serde(default)]
        name: String,
        access_token: Option<String>,
    }
    let pages: Vec<Acct> = serde_json::from_value(accounts["data"].clone()).unwrap_or_default();
    let page = match (&app.page_id, pages.len()) {
        (_, 0) => {
            return Err(
                "No Facebook Page was shared. Connect again and choose Alice's Page.".into(),
            );
        }
        (Some(want), _) => pages
            .into_iter()
            .find(|p| &p.id == want)
            .ok_or("The Page in FACEBOOK_PAGE_ID wasn't among the Pages shared.")?,
        (None, 1) => pages.into_iter().next().ok_or("No Page.")?,
        (None, _) => {
            return Err(
                "Several Pages were shared. Connect again and choose only Alice's Page, or set \
                 FACEBOOK_PAGE_ID."
                    .into(),
            );
        }
    };
    let access_token = page
        .access_token
        .ok_or("Facebook sent no Page token. The account needs to manage the Page.")?;
    Ok(PageToken {
        page_id: page.id,
        name: page.name,
        access_token,
    })
}

pub async fn page(http: &dyn HttpClient, t: &PageToken) -> Result<Page, String> {
    let v = get_json(
        http,
        &url(
            &t.page_id,
            &t.access_token,
            &[("fields", "id,name,username,followers_count")],
        ),
    )
    .await?;
    Ok(Page {
        id: v["id"].as_str().unwrap_or(&t.page_id).to_string(),
        username: v["username"]
            .as_str()
            .or_else(|| v["name"].as_str())
            .unwrap_or_default()
            .to_string(),
        followers: v["followers_count"].as_f64(),
    })
}

/// Page metrics for one period ("day" or "days_28"): (Facebook's name, the latest value).
/// With `since`/`until` (Unix seconds) the window ends at `until`.
pub async fn page_insights(
    http: &dyn HttpClient,
    t: &PageToken,
    metrics: &str,
    period: &str,
    since: i64,
    until: i64,
) -> Result<Vec<(String, f64)>, String> {
    let (since, until) = (since.to_string(), until.to_string());
    let v = get_json(
        http,
        &url(
            &format!("{}/insights", t.page_id),
            &t.access_token,
            &[
                ("metric", metrics),
                ("period", period),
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
            let last = d["values"].as_array()?.last()?;
            Some((d["name"].as_str()?.to_string(), last["value"].as_f64()?))
        })
        .collect())
}

/// The Page's most recent posts (one page, newest first).
pub async fn recent_posts(
    http: &dyn HttpClient,
    t: &PageToken,
    limit: usize,
) -> Result<Vec<Post>, String> {
    let limit = limit.to_string();
    let v = get_json(
        http,
        &url(
            &format!("{}/posts", t.page_id),
            &t.access_token,
            &[
                (
                    "fields",
                    "id,created_time,permalink_url,message,shares,reactions.summary(total_count).limit(0),comments.summary(total_count).limit(0)",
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
        .filter_map(|p| {
            Some(Post {
                id: p["id"].as_str()?.to_string(),
                created_time: p["created_time"].as_str().unwrap_or_default().to_string(),
                permalink: p["permalink_url"].as_str().unwrap_or_default().to_string(),
                message: p["message"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(140)
                    .collect(),
                reactions: p["reactions"]["summary"]["total_count"].as_f64(),
                comments: p["comments"]["summary"]["total_count"].as_f64(),
                shares: p["shares"]["count"].as_f64().or(Some(0.0)),
            })
        })
        .collect())
}

/// One post's lifetime viewers and views, stored as "reach" and "views".
pub async fn post_insights(
    http: &dyn HttpClient,
    t: &PageToken,
    post_id: &str,
) -> Result<Vec<(String, f64)>, String> {
    let v = get_json(
        http,
        &url(
            &format!("{post_id}/insights"),
            &t.access_token,
            &[("metric", "post_total_media_view_unique,post_media_view")],
        ),
    )
    .await?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let key = match d["name"].as_str()? {
                "post_total_media_view_unique" => "reach",
                "post_media_view" => "views",
                _ => return None,
            };
            Some((key.to_string(), d["values"][0]["value"].as_f64()?))
        })
        .collect())
}
