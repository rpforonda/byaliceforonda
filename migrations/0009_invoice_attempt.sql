-- Names the attempt that invoice_sent_at stands for, so that a late answer from the email service
-- about an earlier attempt is told apart from the current one. NULL for invoices sent before.
ALTER TABLE orders ADD COLUMN invoice_attempt TEXT;

-- What invoice_sent_at and invoice_attempt held before the admin sent the same agreement's invoice
-- again. If the new email fails, the newest of these takes its place back.
CREATE TABLE earlier_invoices (
  id       INTEGER PRIMARY KEY,
  order_id INTEGER NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  attempt  TEXT,
  sent_at  TEXT NOT NULL
);
CREATE INDEX earlier_invoices_order ON earlier_invoices (order_id);
