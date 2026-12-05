-- Status links expire (see worker/src/handlers.rs TOKEN_TTL_DAYS). Links issued before this
-- migration have no expiry date; the daily clean-up removes them with the order.
ALTER TABLE order_tokens ADD COLUMN expires_at TEXT;
CREATE INDEX order_tokens_expires ON order_tokens (expires_at);
CREATE INDEX orders_updated ON orders (updated_at);
CREATE INDEX inquiries_updated ON inquiries (updated_at);
