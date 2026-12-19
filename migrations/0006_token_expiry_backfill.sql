-- Status links issued before 0002 had no expiry date. Give each one the usual 90 days from
-- when it was issued (TOKEN_TTL_DAYS); the Worker now refuses links without a date, and the
-- daily clean-up deletes any that are left.
UPDATE order_tokens
SET expires_at = strftime('%Y-%m-%dT%H:%M:%SZ', created_at, '+90 days')
WHERE expires_at IS NULL;
