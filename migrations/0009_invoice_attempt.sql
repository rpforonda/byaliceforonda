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

-- The Worker before this migration writes invoice_sent_at without naming an attempt, and may still
-- run beside the new one during a deployment or after a rollback. An invoice it sends takes the
-- place of the named one, even in the same second, so a late answer about that one must not touch
-- it. The new Worker sets invoice_sent_at to a time only while it changes invoice_attempt, or keeps
-- both while the customer signs, so what it writes stays as it is.
CREATE TRIGGER orders_invoice_sent_unnamed
AFTER UPDATE OF invoice_sent_at ON orders
WHEN NEW.invoice_sent_at IS NOT NULL
  AND NEW.invoice_attempt = OLD.invoice_attempt
  AND NEW.signature_enc = OLD.signature_enc
BEGIN
  UPDATE orders SET invoice_attempt = NULL WHERE id = NEW.id;
END;
