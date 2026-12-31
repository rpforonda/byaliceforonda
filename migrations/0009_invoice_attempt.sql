-- Names the attempt that invoice_sent_at stands for, so that a late answer from the email service
-- about an earlier attempt is told apart from the current one. NULL for invoices sent before.
ALTER TABLE orders ADD COLUMN invoice_attempt TEXT;
