//! Storage for creator analytics, as a trait: D1 in the Worker, memory in tests.

use crate::store::StoreResult;
use async_trait::async_trait;
use orders::analytics::Platform;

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

#[async_trait(?Send)]
pub trait AnalyticsStore {
    async fn analytics_accounts(&self) -> StoreResult<Vec<AccountRow>>;
    /// Inserts or replaces the platform's account row.
    async fn put_analytics_account(&self, row: &AccountRow) -> StoreResult<()>;
    async fn delete_analytics_account(&self, platform: Platform) -> StoreResult<()>;
    /// Records a collection: when, and its problem ("" when it worked).
    async fn set_analytics_sync(
        &self,
        platform: Platform,
        at: &str,
        error: &str,
    ) -> StoreResult<()>;
    /// Stores one day's values; a value already stored for that day and metric is replaced.
    async fn put_daily(
        &self,
        platform: Platform,
        day: &str,
        values: &[(String, f64)],
        source: &str,
        now: &str,
    ) -> StoreResult<()>;
    /// Stores many days' values at once: (day, metric, value). Replaces what's stored for the
    /// same day and metric.
    async fn put_daily_rows(
        &self,
        platform: Platform,
        rows: &[(String, String, f64)],
        source: &str,
        now: &str,
    ) -> StoreResult<()> {
        let mut by_day: std::collections::BTreeMap<&str, Vec<(String, f64)>> = Default::default();
        for (day, m, v) in rows {
            by_day.entry(day).or_default().push((m.clone(), *v));
        }
        for (day, values) in by_day {
            self.put_daily(platform, day, &values, source, now).await?;
        }
        Ok(())
    }
    /// Every daily value on or after `from` (YYYY-MM-DD), oldest first.
    async fn daily_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<DailyValue>>;
    /// Inserts or replaces posts (with their latest metrics).
    async fn put_posts(&self, platform: Platform, posts: &[PostRow], now: &str) -> StoreResult<()>;
    /// Posts published on or after `from`, newest first.
    async fn posts_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<PostRow>>;
    /// Replaces the platform's audience breakdowns: (breakdown, bucket, value).
    async fn put_audience(
        &self,
        platform: Platform,
        day: &str,
        rows: &[(String, String, f64)],
    ) -> StoreResult<()>;
    async fn audience(&self, platform: Platform) -> StoreResult<Vec<(String, String, f64)>>;
    /// Connection state (encrypted tokens, sign-in states).
    async fn analytics_setting(&self, key: &str) -> StoreResult<Option<String>>;
    async fn set_analytics_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()>;
    async fn delete_analytics_setting(&self, key: &str) -> StoreResult<()>;
}
