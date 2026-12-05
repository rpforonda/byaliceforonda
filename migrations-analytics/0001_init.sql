-- Creator analytics (orders::analytics), in its own D1 database (binding ANALYTICS_DB) so its
-- size, migrations and restores never touch orders. Each platform keeps its own metric names;
-- nothing here mixes platforms.

-- One row per connected platform account.
CREATE TABLE analytics_accounts (
  platform     TEXT PRIMARY KEY CHECK (platform IN ('instagram', 'tiktok', 'facebook')),
  account_id   TEXT NOT NULL,
  username     TEXT NOT NULL DEFAULT '',
  -- 'api' (collected daily) or 'import' (CSV uploaded by hand)
  source       TEXT NOT NULL CHECK (source IN ('api', 'import')),
  connected_at TEXT NOT NULL,
  last_sync_at TEXT,
  last_error   TEXT NOT NULL DEFAULT ''
) WITHOUT ROWID;

-- Account metrics, one value per platform, day and metric (orders::analytics::metric names).
-- `day` is the UTC day the value describes; a later collection for the same day replaces it.
CREATE TABLE analytics_daily (
  platform   TEXT NOT NULL,
  day        TEXT NOT NULL,
  metric     TEXT NOT NULL,
  value      REAL NOT NULL,
  source     TEXT NOT NULL,
  fetched_at TEXT NOT NULL,
  PRIMARY KEY (platform, day, metric)
) WITHOUT ROWID;

-- Posts and videos with their latest lifetime metrics (JSON object of metric -> number).
CREATE TABLE analytics_posts (
  platform     TEXT NOT NULL,
  post_id      TEXT NOT NULL,
  kind         TEXT NOT NULL DEFAULT '',
  posted_at    TEXT NOT NULL,
  permalink    TEXT NOT NULL DEFAULT '',
  caption      TEXT NOT NULL DEFAULT '',
  metrics_json TEXT NOT NULL DEFAULT '{}',
  fetched_at   TEXT NOT NULL,
  PRIMARY KEY (platform, post_id)
) WITHOUT ROWID;
CREATE INDEX analytics_posts_by_date ON analytics_posts (platform, posted_at);

-- The latest audience breakdowns (age, gender, country, city), replaced on each collection.
CREATE TABLE analytics_audience (
  platform  TEXT NOT NULL,
  breakdown TEXT NOT NULL,
  bucket    TEXT NOT NULL,
  value     REAL NOT NULL,
  day       TEXT NOT NULL,
  PRIMARY KEY (platform, breakdown, bucket)
) WITHOUT ROWID;

-- Connection state: platform access tokens (encrypted with the PII key, like personal data) and
-- short-lived sign-in states.
CREATE TABLE analytics_settings (
  key        TEXT PRIMARY KEY,
  value      TEXT NOT NULL,
  updated_at TEXT NOT NULL
) WITHOUT ROWID;
