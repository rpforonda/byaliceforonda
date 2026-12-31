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

-- Refuses the Worker before this migration, which may still run beside the new one during a
-- deployment. It doesn't check that the order is still the one its PDF was made from, so it must
-- not send invoices any more. It sets invoice_sent_at without naming an attempt; the row then stays
-- as it is, and that Worker takes the invoice for already sent and emails nothing. The new Worker
-- sets a time only while it changes invoice_attempt, or keeps both while the customer signs.
-- After a rollback to that Worker, no invoice goes out until this trigger is dropped.
CREATE TRIGGER orders_invoice_needs_attempt
BEFORE UPDATE OF invoice_sent_at ON orders
WHEN NEW.invoice_sent_at IS NOT NULL
  AND NEW.invoice_attempt IS OLD.invoice_attempt
  AND NEW.signature_enc = OLD.signature_enc
BEGIN
  SELECT RAISE(IGNORE);
END;
