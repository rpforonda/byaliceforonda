//! Scheduled upkeep: re-encrypting rows on new keys and purging old ones.

use super::*;

/// Re-encrypts rows that aren't on the current key (or whose email HMAC isn't from the current
/// HMAC key), at most [`ROTATE_BATCH`] per call. Returns how many rows it rewrote. A row saved
/// or wiped between the read and the write is left as it is now, for the next call.
pub(super) async fn rotate(ctx: &Ctx<'_>) -> R<ApiResponse> {
    let (ring, hk) = ctx.keys()?;
    let mut budget = ROTATE_BATCH;
    let re = |s: &str| -> R<String> {
        if ring.needs_rotation(s) {
            ring.reencrypt(s)
                .map_err(|e| error(500, &format!("Can't re-encrypt: {e}")))
        } else {
            Ok(s.to_string())
        }
    };
    let (mut orders_n, mut messages_n, mut inquiries_n) = (0u32, 0u32, 0u32);
    let mut skipped = false;
    for row in ctx.store.list_orders(None).await.map_err(store_err)? {
        if budget == 0 {
            break;
        }
        let p = &row.order.pii;
        let email = ring
            .decrypt(&p.email_enc)
            .map_err(|e| error(500, &format!("Can't decrypt an order: {e}")))?;
        let new = OrderPii {
            name_enc: re(&p.name_enc)?,
            email_enc: re(&p.email_enc)?,
            phone_enc: re(&p.phone_enc)?,
            address_enc: re(&p.address_enc)?,
            design_enc: re(&p.design_enc)?,
            admin_notes_enc: re(&p.admin_notes_enc)?,
            email_hmac: crypto::email_hmac(hk, &email),
            invoice_enc: if p.invoice_enc.is_empty() {
                String::new()
            } else {
                re(&p.invoice_enc)?
            },
            signature_enc: if p.signature_enc.is_empty() {
                String::new()
            } else {
                re(&p.signature_enc)?
            },
        };
        if new != *p {
            let replaced = ctx
                .store
                .replace_order_pii(row.id, p, &new)
                .await
                .map_err(store_err)?;
            orders_n += u32::from(replaced);
            skipped |= !replaced;
            budget -= 1;
        }
    }
    if budget > 0 {
        for m in ctx.store.all_messages().await.map_err(store_err)? {
            if budget == 0 {
                break;
            }
            if ring.needs_rotation(&m.body_enc) {
                ctx.store
                    .set_message_body(m.id, &re(&m.body_enc)?)
                    .await
                    .map_err(store_err)?;
                messages_n += 1;
                budget -= 1;
            }
        }
    }
    let mut proofs_n = 0u32;
    if budget > 0 {
        for p in ctx.store.all_proofs().await.map_err(store_err)? {
            if budget == 0 {
                break;
            }
            let data = ctx
                .store
                .proof_data(p.id)
                .await
                .map_err(store_err)?
                .unwrap_or_default();
            // A 3D proof emptied when its order closed has no data to re-encrypt.
            if ring.needs_rotation(&p.note) || (!data.is_empty() && ring.bytes_need_rotation(&data))
            {
                let old_len = data.len();
                let data_enc = if data.is_empty() {
                    data
                } else {
                    let plain = ring
                        .decrypt_bytes(&data)
                        .map_err(|e| error(500, &format!("Can't decrypt a proof: {e}")))?;
                    ring.encrypt_bytes(&plain)
                        .map_err(|e| error(500, &format!("Can't re-encrypt: {e}")))?
                };
                let note = ring
                    .decrypt(&p.note)
                    .map_err(|e| error(500, &format!("Can't decrypt a proof note: {e}")))?;
                let note_enc = ring
                    .encrypt(&note)
                    .map_err(|e| error(500, &format!("Can't re-encrypt: {e}")))?;
                let replaced = ctx
                    .store
                    .replace_proof_crypto(p.id, old_len, &note_enc, &data_enc)
                    .await
                    .map_err(store_err)?;
                proofs_n += u32::from(replaced);
                skipped |= !replaced;
                budget -= 1;
            }
        }
    }
    if budget > 0 {
        for row in ctx.store.list_inquiries(None).await.map_err(store_err)? {
            if budget == 0 {
                break;
            }
            let p = &row.inquiry.pii;
            let new = InquiryPii {
                name_enc: re(&p.name_enc)?,
                email_enc: re(&p.email_enc)?,
                company_enc: re(&p.company_enc)?,
                website_enc: re(&p.website_enc)?,
                budget_enc: re(&p.budget_enc)?,
                timeline_enc: re(&p.timeline_enc)?,
                message_enc: re(&p.message_enc)?,
                admin_notes_enc: re(&p.admin_notes_enc)?,
            };
            if new != *p {
                let replaced = ctx
                    .store
                    .replace_inquiry_pii(row.id, p, &new)
                    .await
                    .map_err(store_err)?;
                inquiries_n += u32::from(replaced);
                skipped |= !replaced;
                budget -= 1;
            }
        }
    }
    if budget > 0 {
        skipped |= !crate::analytics::rotate_tokens(ctx, ring).await?;
    }
    Ok(json(
        200,
        &RotateReport {
            orders: orders_n,
            messages: messages_n,
            proofs: proofs_n,
            inquiries: inquiries_n,
            done: budget > 0 && !skipped,
        },
    ))
}

/// The daily clean-up: deletes closed orders after [`RETAIN_CLOSED_ORDER_DAYS`], any order
/// unchanged for [`RETAIN_ANY_ORDER_DAYS`], inquiries unchanged for [`RETAIN_INQUIRY_DAYS`],
/// expired status links and old rate-limit counters.
pub async fn purge(ctx: &Ctx<'_>) -> StoreResult<PurgeReport> {
    let now = ctx.clock.now_ms();
    let before = PurgeBefore {
        now: rfc3339(now),
        closed_orders: rfc3339(now - RETAIN_CLOSED_ORDER_DAYS * DAY_MS),
        any_order: rfc3339(now - RETAIN_ANY_ORDER_DAYS * DAY_MS),
        inquiries: rfc3339(now - RETAIN_INQUIRY_DAYS * DAY_MS),
    };
    let report = ctx.store.purge(&before).await?;
    ctx.store
        .rate_limit_prune(now.div_euclid(1000) - WINDOW_SECS)
        .await?;
    Ok(report)
}
