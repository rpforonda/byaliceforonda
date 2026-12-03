//! Creator analytics: the JSON the Worker's analytics endpoints return, and the names of the
//! metrics each platform reports.
//!
//! Every platform keeps its own metric names. Instagram's `reach` and TikTok's `views` measure
//! different things, so nothing here adds them together; the one combined figure is followers,
//! which mean the same on every platform.
//!
//! - `GET  /api/stats` → [`PublicStats`] (public, cached; the few figures shown to brands)
//! - `GET  /api/admin/analytics` → [`AdminAnalytics`]
//! - `POST /api/admin/analytics/sync` → [`AdminAnalytics`] (collects today's snapshot now)
//! - `POST /api/admin/analytics/instagram/connect` → [`ConnectUrl`] (where to send the browser)
//! - `GET  /api/admin/analytics/instagram/callback?code=&state=` → redirect to /admin
//! - `DELETE /api/admin/analytics/{platform}` → [`AdminAnalytics`] (forgets the connection and
//!   its token; collected numbers stay)

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Instagram,
    Tiktok,
    Facebook,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::Instagram, Platform::Tiktok, Platform::Facebook];

    pub fn key(self) -> &'static str {
        match self {
            Platform::Instagram => "instagram",
            Platform::Tiktok => "tiktok",
            Platform::Facebook => "facebook",
        }
    }

    pub fn from_key(s: &str) -> Option<Platform> {
        Platform::ALL.into_iter().find(|p| p.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::Instagram => "Instagram",
            Platform::Tiktok => "TikTok",
            Platform::Facebook => "Facebook",
        }
    }
}

/// Largest insights export the admin page uploads (bytes).
pub const MAX_IMPORT_BYTES: usize = 1_000_000;

/// Days covered by the period figures (reach, views, interactions, engagement rate).
pub const PERIOD_DAYS: u32 = 28;

/// Stored metric names. Account metrics are stored once per day; `*_28d` ones are the platform's
/// own figure for the 28 days up to that day (reach can't be added up across days: the same
/// person reached on two days counts once).
pub mod metric {
    pub const FOLLOWERS: &str = "followers";
    pub const FOLLOWING: &str = "following";
    pub const POSTS: &str = "posts";
    /// Instagram, Facebook: unique accounts reached in the last 28 days.
    pub const REACH_28D: &str = "reach_28d";
    /// Times content was shown or played in the last 28 days (Instagram, Facebook views;
    /// TikTok from the API: views of videos posted in that time; TikTok from an imported Studio
    /// file: all video views in that time, as TikTok Studio counts them).
    pub const VIEWS_28D: &str = "views_28d";
    /// Likes, comments, shares, saves and replies in the last 28 days.
    pub const INTERACTIONS_28D: &str = "interactions_28d";
    pub const ACCOUNTS_ENGAGED_28D: &str = "accounts_engaged_28d";
    /// TikTok: lifetime likes across all videos.
    pub const LIKES_TOTAL: &str = "likes_total";
    /// One day's figures, for the charts.
    pub const REACH_DAY: &str = "reach";
    pub const VIEWS_DAY: &str = "views";
    pub const FOLLOWER_CHANGE_DAY: &str = "follower_change";
    /// New follows that day (not the follower total).
    pub const FOLLOWS_DAY: &str = "follows";
    pub const PROFILE_VISITS_DAY: &str = "profile_visits";
    pub const INTERACTIONS_DAY: &str = "interactions";
}

/// What a figure is, for formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Count,
    /// Stored as a fraction (0.034 is 3.4%).
    Percent,
}

/// A label for a stored metric name, or the name itself.
pub fn metric_label(name: &str) -> &str {
    match name {
        metric::FOLLOWERS => "Followers",
        metric::FOLLOWING => "Following",
        metric::POSTS => "Posts",
        metric::REACH_28D => "Reach, 28 days",
        metric::VIEWS_28D => "Views, 28 days",
        metric::INTERACTIONS_28D => "Interactions, 28 days",
        metric::ACCOUNTS_ENGAGED_28D => "Accounts engaged, 28 days",
        metric::LIKES_TOTAL => "Total likes",
        metric::REACH_DAY => "Reach per day",
        metric::VIEWS_DAY => "Views per day",
        metric::FOLLOWER_CHANGE_DAY => "Follower change per day",
        metric::FOLLOWS_DAY => "New follows per day",
        metric::PROFILE_VISITS_DAY => "Profile visits per day",
        metric::INTERACTIONS_DAY => "Interactions per day",
        "engagement_rate" => "Engagement rate, 28 days",
        "likes" => "Likes",
        "reactions" => "Reactions",
        "comments" => "Comments",
        "shares" => "Shares",
        "saved" => "Saves",
        "total_interactions" => "Interactions",
        _ => name,
    }
}

/// A single post's figure: its lifetime count, so no period in the label.
pub fn post_metric_label(name: &str) -> &str {
    match name {
        "reach" => "Reach",
        "views" => "Views",
        "follows" => "Follows",
        "profile_visits" => "Profile visits",
        other => metric_label(other),
    }
}

/// Engagement rate as each platform's figures allow: interactions divided by reach (Instagram,
/// Facebook) or by views (TikTok), over the same 28 days. `None` without both figures.
pub fn engagement_rate(
    platform: Platform,
    interactions: Option<f64>,
    reach: Option<f64>,
    views: Option<f64>,
) -> Option<f64> {
    let base = match platform {
        Platform::Instagram | Platform::Facebook => reach?,
        Platform::Tiktok => views?,
    };
    let i = interactions?;
    (base > 0.0).then(|| i / base)
}

/// How each platform's engagement rate is worked out, shown next to it.
pub fn engagement_note(platform: Platform) -> &'static str {
    match platform {
        Platform::Instagram | Platform::Facebook => "interactions ÷ accounts reached, last 28 days",
        Platform::Tiktok => "likes, comments and shares ÷ views, videos from the last 28 days",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stat {
    pub key: String,
    pub label: String,
    pub value: f64,
    pub unit: Unit,
    /// How the figure is worked out, when that isn't obvious.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

// ---- public (collaborate page) -----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PublicStats {
    /// Followers on every platform that has a figure, added up (the only combined number).
    pub combined_followers: Option<u64>,
    /// The latest day any figure is from (YYYY-MM-DD).
    pub as_of: Option<String>,
    pub platforms: Vec<PublicPlatform>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicPlatform {
    pub platform: Platform,
    pub username: String,
    /// Followers, reach or views, and engagement rate: this platform's own figures.
    pub stats: Vec<Stat>,
}

// ---- admin dashboard ---------------------------------------------------------------------------

/// Figures typed in from a platform's insights screen, for what its exports leave out.
/// Period figures are the platform's own 28-day totals ending on `day`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ManualFigures {
    /// YYYY-MM-DD: the last day the figures cover.
    pub day: String,
    #[serde(default)]
    pub username: String,
    pub followers: Option<f64>,
    pub reach_28d: Option<f64>,
    pub views_28d: Option<f64>,
    pub interactions_28d: Option<f64>,
    pub accounts_engaged_28d: Option<f64>,
}

impl ManualFigures {
    /// (stored metric name, value) for each figure given.
    pub fn values(&self) -> Vec<(&'static str, f64)> {
        [
            (metric::FOLLOWERS, self.followers),
            (metric::REACH_28D, self.reach_28d),
            (metric::VIEWS_28D, self.views_28d),
            (metric::INTERACTIONS_28D, self.interactions_28d),
            (metric::ACCOUNTS_ENGAGED_28D, self.accounts_engaged_28d),
        ]
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect()
    }
}

/// What an upload or typed entry stored, in words for the admin page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ImportResult {
    /// "daily", "posts" or "manual"
    pub kind: String,
    /// First and last day covered (daily figures) or posted (posts).
    pub from: String,
    pub to: String,
    pub days: u32,
    pub posts: u32,
    /// Labels of what was stored.
    pub stored: Vec<String>,
    /// Columns that weren't recognised and were left out.
    pub skipped: Vec<String>,
    pub notes: Vec<String>,
    pub analytics: AdminAnalytics,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AdminAnalytics {
    pub platforms: Vec<AdminPlatform>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminPlatform {
    pub platform: Platform,
    /// Collected daily through the platform's API.
    pub connected: bool,
    /// Figures came from uploaded exports or typed figures (no API connection); `last_sync_at`
    /// is then the last import.
    #[serde(default)]
    pub imported: bool,
    /// The Worker has what it needs to start connecting this platform (its app id and secret).
    pub can_connect: bool,
    pub username: String,
    pub last_sync_at: Option<String>,
    /// The last collection's problem, in words, or empty.
    pub last_error: String,
    /// The latest value of each stored account metric.
    pub latest: Vec<Stat>,
    /// Daily values for the charts, oldest first.
    pub series: Vec<Series>,
    pub top_posts: Vec<PostStats>,
    pub audience: Vec<AudienceBreakdown>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub metric: String,
    pub label: String,
    /// (YYYY-MM-DD, value)
    pub points: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostStats {
    pub post_id: String,
    /// reel, image, carousel, video
    pub kind: String,
    pub posted_at: String,
    pub permalink: String,
    pub caption: String,
    /// This post's own metrics (lifetime, as of the last collection).
    pub metrics: Vec<Stat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudienceBreakdown {
    /// age, gender, country or city
    pub breakdown: String,
    /// (bucket, share of the audience as a fraction), largest first
    pub buckets: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectUrl {
    pub url: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_keys_round_trip() {
        for p in Platform::ALL {
            assert_eq!(Platform::from_key(p.key()), Some(p));
        }
        assert_eq!(
            serde_json::to_string(&Platform::Tiktok).unwrap(),
            "\"tiktok\""
        );
    }

    #[test]
    fn engagement_rate_uses_each_platforms_own_base() {
        let ig = engagement_rate(Platform::Instagram, Some(50.0), Some(1000.0), Some(9000.0));
        assert_eq!(ig, Some(0.05));
        let tt = engagement_rate(Platform::Tiktok, Some(50.0), Some(1000.0), Some(500.0));
        assert_eq!(tt, Some(0.1));
        assert_eq!(
            engagement_rate(Platform::Instagram, Some(5.0), Some(0.0), None),
            None
        );
        assert_eq!(
            engagement_rate(Platform::Instagram, None, Some(10.0), None),
            None
        );
    }
}
