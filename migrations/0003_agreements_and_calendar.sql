-- Photo permission from the order form, the invoice lines the studio sets, the customer's signed
-- sales agreement, and days the studio blocks by hand.
-- invoice_enc and signature_enc hold ciphertext like the other *_enc columns; '' means none yet.
ALTER TABLE orders ADD COLUMN photo_permission INTEGER;           -- NULL: asked before the question existed
ALTER TABLE orders ADD COLUMN invoice_enc TEXT NOT NULL DEFAULT ''; -- JSON Vec<orders::api::InvoiceItem>
ALTER TABLE orders ADD COLUMN invoice_sent_at TEXT;
ALTER TABLE orders ADD COLUMN signature_enc TEXT NOT NULL DEFAULT ''; -- JSON orders::api::SignatureRecord
ALTER TABLE orders ADD COLUMN signed_at TEXT;
CREATE INDEX orders_needed_by ON orders (needed_by);

CREATE TABLE blocked_days (
  day        TEXT PRIMARY KEY,                          -- YYYY-MM-DD
  created_at TEXT NOT NULL
) WITHOUT ROWID;
