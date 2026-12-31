//! Storage for creator analytics, as a trait: D1 in the Worker, memory in tests.

use crate::store::StoreResult;
use async_trait::async_trait;
use orders::analytics::{PERIOD_DAYS, Platform, metric};
use std::collections::BTreeMap;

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

impl Figures {
    /// Whether there's nothing in it to store.
    pub fn is_empty(&self) -> bool {
        self.daily.iter().all(|(_, values)| values.is_empty())
            && self.posts.is_empty()
            && self.audience.is_empty()
    }
}

/// The settings key for one platform's connection state: "instagram_token",
/// "tiktok_oauth_state"...
pub fn setting_key(p: Platform, what: &str) -> String {
    format!("{}_{what}", p.key())
}

/// Whose figures a platform holds and how they are collected, all read at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Connection {
    /// Another one after every [`ConnectionChange`], and once a collection stored the first
    /// figures ([`FIRST_FIGURES`]). Empty before all of that.
    pub revision: String,
    pub account: Option<AccountRow>,
    /// Names the sign-in, a new name each time an account is connected. Empty for one from before
    /// they had names.
    pub sign_in_id: String,
    /// The sign-in itself (encrypted).
    pub token: Option<String>,
    /// Another account's sign-in that waits for the admin's decision (encrypted).
    pub pending: Option<String>,
    /// Whose the figures are, kept when that account was disconnected.
    pub figures_of: Option<String>,
    /// Whether any figures, posts or audience are stored.
    pub has_figures: bool,
}

/// Ends the revision of a connection whose collection stored figures where there were none. A step
/// that was decided when nobody's figures were there is outdated then.
pub const FIRST_FIGURES: &str = "+";

/// What a [`ConnectionChange`] does to one part of a [`Connection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<T> {
    Keep,
    Set(T),
    Remove,
}

/// A named sign-in: see [`Connection::sign_in_id`] and [`Connection::token`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignIn<'a> {
    pub id: &'a str,
    pub token: &'a str,
}

/// One step of a platform's connection. It's written only while the revision is still the one the
/// step was decided on, all together or not at all.
#[derive(Debug, Clone)]
pub struct ConnectionChange<'a> {
    pub platform: Platform,
    /// [`Connection::revision`] as read.
    pub was: &'a str,
    /// The new one, never used before.
    pub revision: &'a str,
    pub account: Change<&'a AccountRow>,
    pub sign_in: Change<SignIn<'a>>,
    pub pending: Change<&'a str>,
    pub figures_of: Change<&'a str>,
    /// Deletes every stored figure, post and audience of the platform.
    pub delete_figures: bool,
    /// The sign-in attempt that this step ends: it's written only while the platform's
    /// "oauth_state" setting is exactly this, which a newer attempt or a disconnect changes.
    pub attempt: Option<&'a str>,
    pub oauth_state: Change<&'a str>,
    /// Why the last attempt failed, for the admin page.
    pub connect_error: Change<&'a str>,
    pub now: &'a str,
}

impl<'a> ConnectionChange<'a> {
    /// Changes only the revision; the caller sets the rest.
    pub fn new(platform: Platform, was: &'a str, revision: &'a str, now: &'a str) -> Self {
        ConnectionChange {
            platform,
            was,
            revision,
            account: Change::Keep,
            sign_in: Change::Keep,
            pending: Change::Keep,
            figures_of: Change::Keep,
            delete_figures: false,
            attempt: None,
            oauth_state: Change::Keep,
            connect_error: Change::Keep,
            now,
        }
    }

    /// What it does to each [`setting_key`].
    pub fn settings(&self) -> [(&'static str, Change<&'a str>); 7] {
        let (id, token) = match self.sign_in {
            Change::Keep => (Change::Keep, Change::Keep),
            Change::Set(s) => (Change::Set(s.id), Change::Set(s.token)),
            Change::Remove => (Change::Remove, Change::Remove),
        };
        [
            ("revision", Change::Set(self.revision)),
            ("sign_in_id", id),
            ("token", token),
            ("pending", self.pending),
            ("figures_of", self.figures_of),
            ("oauth_state", self.oauth_state),
            ("connect_error", self.connect_error),
        ]
    }
}

/// The connection that a collection runs for.
#[derive(Debug, Clone, Copy)]
pub struct Collected<'a> {
    pub platform: Platform,
    pub account_id: &'a str,
    pub sign_in_id: &'a str,
}

#[async_trait(?Send)]
pub trait AnalyticsStore {
    async fn analytics_accounts(&self) -> StoreResult<Vec<AccountRow>>;
    async fn connection(&self, platform: Platform) -> StoreResult<Connection>;
    /// `false`, having changed nothing, when the connection changed since it was read, or
    /// [`attempt`](ConnectionChange::attempt) isn't the current one.
    async fn change_connection(&self, c: &ConnectionChange<'_>) -> StoreResult<bool>;
    /// Records a collection: when, if it stored anything (a failed one keeps the last time), and
    /// its problem ("" when it worked). Changes nothing when `by` isn't the connection any more.
    async fn set_analytics_sync(
        &self,
        by: Collected<'_>,
        collected_at: Option<&str>,
        error: &str,
    ) -> StoreResult<()>;
    /// Stores what a collection found on `day`, all together or not at all. `false`, having
    /// written nothing, when `by` isn't the connection any more: the figures may be another
    /// account's by now. The first figures change the connection's revision. A stored figure is
    /// replaced or kept as in
    /// [`put_daily`](Self::put_daily) and [`put_posts`](Self::put_posts).
    async fn store_figures(
        &self,
        by: Collected<'_>,
        figures: &Figures,
        day: &str,
        now: &str,
    ) -> StoreResult<bool>;
    /// Stores one day's values with `c`, or `None`, having stored nothing, as for
    /// [`change_connection`](Self::change_connection). A value already stored for that day and
    /// metric is replaced. When the values set a period other than the day's stored one, the day's
    /// other period figures are removed in the same write (see [`superseded`]), and their names
    /// returned.
    async fn put_daily(
        &self,
        day: &str,
        values: &[(String, f64)],
        source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>>;
    /// [`put_daily`](Self::put_daily) for many days at once: (day, metric, value).
    async fn put_daily_rows(
        &self,
        rows: &[(String, String, f64)],
        source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>>;
    /// Every daily value on or after `from` (YYYY-MM-DD), oldest first.
    async fn daily_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<DailyValue>>;
    /// Inserts or updates posts with `c`; `false` as for
    /// [`change_connection`](Self::change_connection). A stored figure the new row doesn't have is
    /// kept: only the newest posts are collected with their reach, so an older one would lose it.
    async fn put_posts(&self, posts: &[PostRow], c: &ConnectionChange<'_>) -> StoreResult<bool>;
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
    async fn delete_analytics_setting(&self, key: &str) -> StoreResult<()>;
}

/// Values by day, for a write that treats each day by itself.
pub fn by_day(rows: &[(String, String, f64)]) -> BTreeMap<&str, Vec<(String, f64)>> {
    let mut days: BTreeMap<&str, Vec<(String, f64)>> = BTreeMap::new();
    for (day, m, v) in rows {
        days.entry(day).or_default().push((m.clone(), *v));
    }
    days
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
