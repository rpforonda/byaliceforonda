//! Storage for creator analytics, as a trait: D1 in the Worker, memory in tests.

use crate::store::StoreResult;
use async_trait::async_trait;
use orders::analytics::{PERIOD_DAYS, Platform, metric};

#[derive(Debug, Clone, PartialEq)]
pub struct AccountRow {
    pub platform: Platform,
    pub account_id: String,
    pub username: String,
    /// "api" or "import"
    pub source: String,
    pub connected_at: String,
    pub last_sync_at: Option<String>,
    pub last_error: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PostRow {
    pub post_id: String,
    pub kind: String,
    pub posted_at: String,
    pub permalink: String,
    pub caption: String,
    /// Lifetime metrics as of the last collection, in the platform's own names.
    pub metrics: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyValue {
    pub day: String,
    pub metric: String,
    pub value: f64,
}

/// What one collection found. See [`AnalyticsStore::store_figures`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Figures {
    /// The account's username by now, empty when the platform didn't give it.
    pub username: String,
    /// (day, values)
    pub daily: Vec<(String, Vec<(String, f64)>)>,
    pub posts: Vec<PostRow>,
    /// (breakdown, bucket, value). The breakdowns it has replace the stored ones.
    pub audience: Vec<(String, String, f64)>,
}

/// Another account takes over a platform. See [`AnalyticsStore::switch_analytics_account`].
#[derive(Debug, Clone)]
pub struct SwitchWrite<'a> {
    pub account: &'a AccountRow,
    /// The setting (key, value) that holds the new account's sign-in until now.
    pub held: (&'a str, &'a str),
    /// The setting (key, value) that its sign-in moves to.
    pub token: (&'a str, &'a str),
    /// The setting that named the account of the deleted figures.
    pub owner_key: &'a str,
    pub now: &'a str,
}

#[async_trait(?Send)]
pub trait AnalyticsStore {
    async fn analytics_accounts(&self) -> StoreResult<Vec<AccountRow>>;
    /// Inserts or replaces the platform's account row.
    async fn put_analytics_account(&self, row: &AccountRow) -> StoreResult<()>;
    async fn delete_analytics_account(&self, platform: Platform) -> StoreResult<()>;
    /// Deletes everything stored for the platform and puts the new account and its sign-in in
    /// place, all together or not at all. `false`, having changed nothing, when the held sign-in
    /// is gone or another one took its place.
    async fn switch_analytics_account(&self, w: &SwitchWrite<'_>) -> StoreResult<bool>;
    /// Records a collection of `account`: when, if it stored anything (a failed one keeps the last
    /// time), and its problem ("" when it worked). Changes nothing when the platform was
    /// disconnected or connected again since `account` was read.
    async fn set_analytics_sync(
        &self,
        account: &AccountRow,
        collected_at: Option<&str>,
        error: &str,
    ) -> StoreResult<()>;
    /// Stores what a collection of `account` found on `day`, all together or not at all. `false`,
    /// having written nothing, when the platform was disconnected or connected again since
    /// `account` was read: the figures may be another account's by now. A stored figure is
    /// replaced or kept as in [`put_daily`](Self::put_daily) and [`put_posts`](Self::put_posts).
    async fn store_figures(
        &self,
        account: &AccountRow,
        figures: &Figures,
        day: &str,
        now: &str,
    ) -> StoreResult<bool>;
    /// Stores one day's values; a value already stored for that day and metric is replaced.
    /// When the values set a period other than the day's stored one, the day's other period
    /// figures are removed in the same write (see [`superseded`]), and their names returned.
    async fn put_daily(
        &self,
        platform: Platform,
        day: &str,
        values: &[(String, f64)],
        source: &str,
        now: &str,
    ) -> StoreResult<Vec<String>>;
    /// Stores many days' values at once: (day, metric, value). Replaces what's stored for the
    /// same day and metric.
    async fn put_daily_rows(
        &self,
        platform: Platform,
        rows: &[(String, String, f64)],
        source: &str,
        now: &str,
    ) -> StoreResult<Vec<String>> {
        let mut by_day: std::collections::BTreeMap<&str, Vec<(String, f64)>> = Default::default();
        for (day, m, v) in rows {
            by_day.entry(day).or_default().push((m.clone(), *v));
        }
        let mut removed = Vec::new();
        for (day, values) in by_day {
            removed.extend(self.put_daily(platform, day, &values, source, now).await?);
        }
        removed.sort_unstable();
        removed.dedup();
        Ok(removed)
    }
    /// Every daily value on or after `from` (YYYY-MM-DD), oldest first.
    async fn daily_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<DailyValue>>;
    /// Inserts or updates posts. A stored figure the new row doesn't have is kept: only the newest
    /// posts are collected with their reach, so an older one would lose it.
    async fn put_posts(&self, platform: Platform, posts: &[PostRow], now: &str) -> StoreResult<()>;
    /// Posts published on or after `from`, newest first.
    async fn posts_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<PostRow>>;
    /// The stored audience: (breakdown, bucket, value).
    async fn audience(&self, platform: Platform) -> StoreResult<Vec<(String, String, f64)>>;
    /// Connection state (encrypted tokens, sign-in states).
    async fn analytics_setting(&self, key: &str) -> StoreResult<Option<String>>;
    async fn set_analytics_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()>;
    /// Atomically replaces a setting only when its current value is exactly `old`.
    async fn replace_analytics_setting(
        &self,
        key: &str,
        old: &str,
        new: &str,
        now: &str,
    ) -> StoreResult<bool>;
    /// Atomically deletes a setting only when its current value is exactly `value`.
    async fn consume_analytics_setting(&self, key: &str, value: &str) -> StoreResult<bool>;
    async fn delete_analytics_setting(&self, key: &str) -> StoreResult<()>;
}

/// The stored period figures a write must remove so that one day's period figures share one
/// period: when `values` sets a period that differs from the day's stored one (28 when none is
/// stored), every stored period figure that `values` doesn't replace. `stored` is that day's rows.
pub fn superseded(stored: &[(&str, f64)], values: &[(String, f64)]) -> Vec<String> {
    let Some(new) = values
        .iter()
        .find(|(m, _)| m == metric::PERIOD)
        .map(|(_, v)| *v)
    else {
        return Vec::new();
    };
    let old = stored
        .iter()
        .find(|(m, _)| *m == metric::PERIOD)
        .map_or(f64::from(PERIOD_DAYS), |(_, v)| *v);
    if old == new {
        return Vec::new();
    }
    stored
        .iter()
        .map(|(m, _)| *m)
        .filter(|m| metric::PERIOD_FIGURES.contains(m) && !values.iter().any(|(n, _)| n == m))
        .map(str::to_owned)
        .collect()
}
