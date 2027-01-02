-- Studio settings edited on the admin page. 'price_list' holds JSON orders::api::PriceList.
CREATE TABLE settings (
  key        TEXT PRIMARY KEY,
  value      TEXT NOT NULL,
  updated_at TEXT NOT NULL
) WITHOUT ROWID;
