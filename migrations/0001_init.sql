-- Hoksi Haus guest orders and collaboration inquiries (Cloudflare D1 / SQLite).
-- Personal fields (*_enc) hold AES-256-GCM ciphertext "v1.<key_id>.<base64url>"; emails and IP
-- addresses appear only as HMAC-SHA256 (hex); status tokens only as SHA-256 (hex).

CREATE TABLE orders (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  order_number    TEXT    NOT NULL UNIQUE,            -- "HH-" + 8 Crockford base32
  kind            TEXT    NOT NULL,                   -- banner | painted_ball | print3d
  status          TEXT    NOT NULL,                   -- orders::api::OrderStatus
  created_at      TEXT    NOT NULL,                   -- RFC 3339 UTC
  updated_at      TEXT    NOT NULL,
  needed_by       TEXT    NOT NULL,                   -- YYYY-MM-DD
  occasion        TEXT    NOT NULL,
  banner_size     TEXT,
  ball_type       TEXT,
  buy_ball        INTEGER NOT NULL DEFAULT 0,
  print_colors    TEXT    NOT NULL DEFAULT '[]',      -- JSON array
  print_size      TEXT    NOT NULL DEFAULT '',
  rush            INTEGER NOT NULL DEFAULT 0,
  delivery        TEXT    NOT NULL,
  payment         TEXT    NOT NULL,
  name_enc        TEXT    NOT NULL,
  email_enc       TEXT    NOT NULL,
  phone_enc       TEXT    NOT NULL,
  address_enc     TEXT    NOT NULL,
  design_enc      TEXT    NOT NULL,
  admin_notes_enc TEXT    NOT NULL,
  email_hmac      TEXT    NOT NULL
);
CREATE INDEX orders_email_hmac ON orders (email_hmac);
CREATE INDEX orders_status_created ON orders (status, created_at);
CREATE INDEX orders_created ON orders (created_at);

-- Several tokens per order (each lookup issues a new one).
CREATE TABLE order_tokens (
  token_hash TEXT    PRIMARY KEY,                     -- SHA-256 hex of the token
  order_id   INTEGER NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  created_at TEXT    NOT NULL
);
CREATE INDEX order_tokens_order ON order_tokens (order_id);

CREATE TABLE proofs (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  order_id     INTEGER NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  created_at   TEXT    NOT NULL,
  note         TEXT    NOT NULL DEFAULT '',
  state        TEXT    NOT NULL,                      -- pending | approved | changes_requested
  content_type TEXT    NOT NULL,                      -- image/jpeg | image/png | image/webp
  size         INTEGER NOT NULL,
  data         BLOB    NOT NULL                       -- at most orders::MAX_PROOF_BYTES
);
CREATE INDEX proofs_order ON proofs (order_id);

CREATE TABLE messages (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  order_id   INTEGER NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  created_at TEXT    NOT NULL,
  author     TEXT    NOT NULL,                        -- customer | studio
  proof_id   INTEGER REFERENCES proofs (id) ON DELETE SET NULL,
  body_enc   TEXT    NOT NULL
);
CREATE INDEX messages_order ON messages (order_id);

CREATE TABLE inquiries (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  reference       TEXT    NOT NULL UNIQUE,            -- "IQ-" + 8 Crockford base32
  created_at      TEXT    NOT NULL,
  updated_at      TEXT    NOT NULL,
  status          TEXT    NOT NULL,                   -- new | replied | archived
  name_enc        TEXT    NOT NULL,
  email_enc       TEXT    NOT NULL,
  company_enc     TEXT    NOT NULL,
  website_enc     TEXT    NOT NULL,
  budget_enc      TEXT    NOT NULL,
  timeline_enc    TEXT    NOT NULL,
  message_enc     TEXT    NOT NULL,
  admin_notes_enc TEXT    NOT NULL
);
CREATE INDEX inquiries_status_created ON inquiries (status, created_at);
CREATE INDEX inquiries_created ON inquiries (created_at);

-- Fixed one-hour windows; key = HMAC(client IP) ":" route.
CREATE TABLE rate_limits (
  key          TEXT    NOT NULL,
  window_start INTEGER NOT NULL,                      -- Unix seconds
  count        INTEGER NOT NULL,
  PRIMARY KEY (key, window_start)
) WITHOUT ROWID;
CREATE INDEX rate_limits_window ON rate_limits (window_start);
