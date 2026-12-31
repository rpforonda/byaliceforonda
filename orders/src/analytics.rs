//! Creator analytics: the JSON the Worker's analytics endpoints return, and the names of the
//! metrics each platform reports.
//!
//! Every platform keeps its own metric names. Instagram's `reach` and TikTok's `views` measure
//! different things, and even followers are separate audiences, so no figure from one platform is
//! ever added to another's.
//!
//! - `GET  /api/stats` → [`PublicStats`] (public, cached; the few figures shown to brands)
//! - `GET  /api/admin/analytics` → [`AdminAnalytics`]
//! - `POST /api/admin/analytics/sync` → [`AdminAnalytics`] (collects today's snapshot now)
//! - `POST /api/admin/analytics/{platform}/connect` → [`ConnectUrl`] (where to send the browser)
//! - `GET  /api/admin/analytics/{platform}/callback?code=&state=` → redirect to the admin
//!   page's analytics tab
//! - `POST /api/admin/analytics/{platform}/import?name=` with an insights export (CSV) as the
//!   body → [`ImportResult`]
//! - `POST /api/admin/analytics/{platform}/manual` [`ManualFigures`] → [`ImportResult`]
//!   (figures typed in, with the period they cover)
//! - `POST /api/admin/analytics/{platform}/switch` [`SwitchAnswer`] → [`AdminAnalytics`] (deletes the stored
//!   figures and connects the account in [`AdminPlatform::switch`])
//! - `DELETE /api/admin/analytics/{platform}/switch` [`SwitchAnswer`] → [`AdminAnalytics`] (keeps the stored
//!   figures and forgets that account's sign-in)
//! - `DELETE /api/admin/analytics/{platform}` → [`AdminAnalytics`] (forgets the connection and
//!   its token; collected numbers stay)
//!
//! `{platform}` is `instagram` or `tiktok` ([`Platform::key`]). The daily cron also collects a
//! snapshot from each connected platform.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Instagram,
    Tiktok,
}

impl Platform {
    pub const ALL: [Platform; 2] = [Platform::Instagram, Platform::Tiktok];

    pub fn key(self) -> &'static str {
        match self {
            Platform::Instagram => "instagram",
            Platform::Tiktok => "tiktok",
        }
    }

    pub fn from_key(s: &str) -> Option<Platform> {
        Platform::ALL.into_iter().find(|p| p.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::Instagram => "Instagram",
            Platform::Tiktok => "TikTok",
        }
    }
}

/// Largest insights export the admin page uploads (bytes).
pub const MAX_IMPORT_BYTES: usize = 1_000_000;

/// Days covered by the period figures (reach, views, interactions, engagement rate), unless the
/// day's `metric::PERIOD` says otherwise.
pub const PERIOD_DAYS: u32 = 28;

/// Periods figures may be typed for: the ranges the platforms' insights screens and exports
/// offer (Instagram's Edits app exports 30 days).
pub const PERIOD_CHOICES: [u32; 6] = [7, 14, 28, 30, 60, 90];

/// Stored metric names. Account metrics are stored once per day; `*_28d` ones are the platform's
/// own figure for the period up to that day: 28 days, or the days that day's `PERIOD` gives
/// (reach can't be added up across days: the same person reached on two days counts once).
pub mod metric {
    pub const FOLLOWERS: &str = "followers";
    pub const FOLLOWING: &str = "following";
    pub const POSTS: &str = "posts";
    /// Instagram: unique accounts reached in the last 28 days.
    pub const REACH_28D: &str = "reach_28d";
    /// Times content was shown or played in the last 28 days (Instagram views;
    /// TikTok from the API: views of videos posted in that time; TikTok from an imported Studio
    /// file: all video views in that time, as TikTok Studio counts them).
    pub const VIEWS_28D: &str = "views_28d";
    /// Likes, comments, shares, saves and replies in the last 28 days.
    pub const INTERACTIONS_28D: &str = "interactions_28d";
    pub const ACCOUNTS_ENGAGED_28D: &str = "accounts_engaged_28d";
    /// How many days that day's `*_28d` figures cover. Stored with every set of period figures;
    /// a day without it means 28.
    pub const PERIOD: &str = "period_days";
    /// The figures a day's `PERIOD` applies to. One day's period figures always share a period.
    pub const PERIOD_FIGURES: [&str; 4] =
        [REACH_28D, VIEWS_28D, INTERACTIONS_28D, ACCOUNTS_ENGAGED_28D];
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
        metric::PERIOD => "Days covered",
        "likes" => "Likes",
        "reactions" => "Reactions",
        "comments" => "Comments",
        "shares" => "Shares",
        "saved" => "Saves",
        "total_interactions" => "Interactions",
        _ => name,
    }
}

/// A period figure's label when it covers `days` days ("Reach, 30 days"); `None` for figures
/// without a period. With 28 days it matches `metric_label`.
pub fn period_label(name: &str, days: u32) -> Option<String> {
    period_figure_name(name).map(|what| format!("{what}, {days} days"))
}

/// A period figure's name without its period: "Reach".
pub fn period_figure_name(name: &str) -> Option<&'static str> {
    Some(match name {
        metric::REACH_28D => "Reach",
        metric::VIEWS_28D => "Views",
        metric::INTERACTIONS_28D => "Interactions",
        metric::ACCOUNTS_ENGAGED_28D => "Accounts engaged",
        "engagement_rate" => "Engagement rate",
        _ => return None,
    })
}

/// The days a stored `metric::PERIOD` value stands for, when it is one of `PERIOD_CHOICES`.
pub fn period_days(value: f64) -> Option<u32> {
    PERIOD_CHOICES.into_iter().find(|d| f64::from(*d) == value)
}

/// A count from "1,234", "1.234", "1 234", "12.5K", "1.2M", "3%"-free text; `None` when empty.
/// Shared by the export reader and the admin page's typed figures.
pub fn parse_number(s: &str) -> Option<f64> {
    let s: String = s
        .trim()
        .trim_matches('"')
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    if s.is_empty() || s == "-" || s == "--" {
        return None;
    }
    let (body, mult) = match s.chars().last()? {
        'k' | 'K' => (&s[..s.len() - 1], 1_000.0),
        'm' | 'M' => (&s[..s.len() - 1], 1_000_000.0),
        _ => (s.as_str(), 1.0),
    };
    let groups_of_three = |sep: char| {
        let parts: Vec<&str> = body.split(sep).collect();
        parts.len() > 1 && parts[1..].iter().all(|p| p.len() == 3)
    };
    let cleaned = if mult == 1.0 && groups_of_three(',') {
        body.replace(',', "")
    } else if mult == 1.0 && groups_of_three('.') {
        body.replace('.', "")
    } else {
        body.replace(',', ".")
    };
    cleaned.parse::<f64>().ok().map(|v| v * mult)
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

/// Engagement rate as each platform's figures allow: interactions divided by reach (Instagram)
/// or by views (TikTok), over the same 28 days. `None` without both figures.
pub fn engagement_rate(
    platform: Platform,
    interactions: Option<f64>,
    reach: Option<f64>,
    views: Option<f64>,
) -> Option<f64> {
    let base = match platform {
        Platform::Instagram => reach?,
        Platform::Tiktok => views?,
    };
    let i = interactions?;
    (base > 0.0).then_some(i / base)
}

/// How each platform's engagement rate is worked out over `days` days, shown next to it.
pub fn engagement_note(platform: Platform, days: u32) -> String {
    match platform {
        Platform::Instagram => format!("interactions ÷ accounts reached, last {days} days"),
        Platform::Tiktok => {
            format!("likes, comments and shares ÷ views, videos from the last {days} days")
        }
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
    /// The day the oldest of the figures is from (YYYY-MM-DD).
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
/// Period figures are the platform's own totals for the `period_days` ending on `day`.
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
    /// Days the period figures cover; `PERIOD_DAYS` when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_days: Option<u32>,
}

impl ManualFigures {
    /// Days the period figures cover.
    pub fn period(&self) -> u32 {
        self.period_days.unwrap_or(PERIOD_DAYS)
    }

    /// (stored metric name, value) for each figure given, plus the period when any period
    /// figure is given, so the day's figures say what they cover.
    pub fn values(&self) -> Vec<(&'static str, f64)> {
        let mut out: Vec<(&'static str, f64)> = [
            (metric::FOLLOWERS, self.followers),
            (metric::REACH_28D, self.reach_28d),
            (metric::VIEWS_28D, self.views_28d),
            (metric::INTERACTIONS_28D, self.interactions_28d),
            (metric::ACCOUNTS_ENGAGED_28D, self.accounts_engaged_28d),
        ]
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect();
        if out.iter().any(|(k, _)| *k != metric::FOLLOWERS) {
            out.push((metric::PERIOD, f64::from(self.period())));
        }
        out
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
    /// Another account signed in than the one the stored figures are from: the admin decides
    /// whether it replaces them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<AccountSwitch>,
    /// The last collection's problem, in words, or empty.
    pub last_error: String,
    /// The latest value of each stored account metric.
    pub latest: Vec<Stat>,
    /// Daily values for the charts, oldest first.
    pub series: Vec<Series>,
    pub top_posts: Vec<PostStats>,
    pub audience: Vec<AudienceBreakdown>,
}

/// Two accounts of one platform, by username; empty when it isn't known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSwitch {
    /// The account the stored figures are from.
    pub from: String,
    /// The account that signed in.
    pub to: String,
    /// Names this very sign-in. The admin's answer carries it, so that an answer to an older
    /// question can't decide about another account that signed in since.
    pub proposal: String,
}

/// The admin's answer to an [`AccountSwitch`]: the body of both `/switch` calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchAnswer {
    pub proposal: String,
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
    #[test]
    fn period_labels_name_their_days_and_match_the_28_day_labels() {
        assert_eq!(
            period_label(metric::REACH_28D, 30).as_deref(),
            Some("Reach, 30 days")
        );
        assert_eq!(period_label(metric::FOLLOWERS, 30), None);
        for k in [
            metric::REACH_28D,
            metric::VIEWS_28D,
            metric::INTERACTIONS_28D,
            metric::ACCOUNTS_ENGAGED_28D,
            "engagement_rate",
        ] {
            assert_eq!(
                period_label(k, PERIOD_DAYS).as_deref(),
                Some(metric_label(k))
            );
        }
        assert_eq!(
            engagement_note(Platform::Instagram, 30),
            "interactions ÷ accounts reached, last 30 days"
        );
    }

    #[test]
    fn stored_periods_are_only_the_offered_choices() {
        assert_eq!(period_days(30.0), Some(30));
        assert_eq!(period_days(28.0), Some(28));
        assert_eq!(period_days(29.0), None);
        assert_eq!(period_days(30.5), None);
        assert_eq!(period_days(-28.0), None);
        assert!(PERIOD_CHOICES.contains(&PERIOD_DAYS));
    }

    #[test]
    fn typed_figures_store_their_period_only_with_period_figures() {
        let only_followers = ManualFigures {
            day: "2026-12-04".into(),
            followers: Some(3200.0),
            period_days: Some(30),
            ..Default::default()
        };
        assert_eq!(only_followers.values(), vec![(metric::FOLLOWERS, 3200.0)]);

        let month = ManualFigures {
            reach_28d: Some(50_000.0),
            period_days: Some(30),
            ..only_followers.clone()
        };
        assert_eq!(
            month.values(),
            vec![
                (metric::FOLLOWERS, 3200.0),
                (metric::REACH_28D, 50_000.0),
                (metric::PERIOD, 30.0)
            ]
        );

        let default_period = ManualFigures {
            period_days: None,
            ..month
        };
        assert_eq!(default_period.period(), PERIOD_DAYS);
        assert!(
            default_period
                .values()
                .contains(&(metric::PERIOD, f64::from(PERIOD_DAYS)))
        );
    }

    #[test]
    fn typed_figures_without_a_period_still_read() {
        let f: ManualFigures =
            serde_json::from_str(r#"{"day":"2026-12-04","followers":1,"reach_28d":2}"#).unwrap();
        assert_eq!(f.period_days, None);
        assert_eq!(f.period(), PERIOD_DAYS);
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_number("1,234"), Some(1234.0));
        assert_eq!(parse_number("1.234"), Some(1234.0));
        assert_eq!(parse_number("1 234 567"), Some(1_234_567.0));
        assert_eq!(parse_number("12.5K"), Some(12_500.0));
        assert_eq!(parse_number("3.2K"), Some(3_200.0));
        assert_eq!(parse_number("107K"), Some(107_000.0));
        assert_eq!(parse_number("4,8K"), Some(4_800.0));
        assert_eq!(parse_number("1.2M"), Some(1_200_000.0));
        assert_eq!(parse_number("0,5"), Some(0.5));
        assert_eq!(parse_number(""), None);
        assert_eq!(parse_number("--"), None);
        assert_eq!(parse_number("abc"), None);
    }
}
