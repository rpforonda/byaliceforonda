//! Exercise the real feedback handler with a quote change at its store boundary.
use super::*;
use std::cell::{Cell, RefCell};
use worker_api::store::*;

#[derive(Clone, Copy)]
enum ClaimRace {
    Cancel,
    Overtake,
}

struct QuoteRace<'a> {
    inner: &'a MemoryStore,
    order_id: i64,
    replacement: &'a str,
    calls: Cell<u32>,
    checked: RefCell<Option<String>>,
    rotation_note: Option<&'a str>,
    rotation_calls: Cell<u32>,
    wipe_proof: Option<i64>,
    wipe_calls: Cell<u32>,
    claim_race: Option<ClaimRace>,
    claim_calls: Cell<u32>,
}

// All operations except apply_feedback are transparent delegation to MemoryStore.
// No timing, global test hook or production changes.
macro_rules! race_store {
    ($(fn $name:ident(&self $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty;)*) => {
        #[async_trait::async_trait(?Send)]
        impl<'a> Store for QuoteRace<'a> {
            $(async fn $name(&self, $($arg: $ty),*) -> $ret {
                self.inner.$name($($arg),*).await
            })*

            async fn replace_order_pii(
                &self,
                order_id: i64,
                old: &OrderPii,
                new: &OrderPii,
            ) -> StoreResult<bool> {
                if let Some(note) = self.rotation_note {
                    assert_eq!(order_id, self.order_id);
                    assert_eq!(self.rotation_calls.get(), 0);
                    self.rotation_calls.set(1);
                    self.inner.set_admin_notes(order_id, note, "2026-12-31T00:00:00Z").await?;
                }
                self.inner.replace_order_pii(order_id, old, new).await
            }

            async fn replace_proof_crypto(
                &self,
                proof_id: i64,
                old_len: usize,
                note_enc: &str,
                data_enc: &[u8],
            ) -> StoreResult<bool> {
                if self.wipe_proof == Some(proof_id) {
                    assert_eq!(self.wipe_calls.get(), 0);
                    self.wipe_calls.set(1);
                    let row = self.inner.list_orders(None).await?
                        .into_iter().find(|row| row.id == self.order_id).unwrap();
                    let meta = self.inner.proof_meta(proof_id).await?.unwrap();
                    assert!(self.inner.move_order(&StatusMove {
                        order_id: row.id,
                        from: row.order.status,
                        to: OrderStatus::Cancelled,
                        needs_free_day: false,
                        clear_proof_type: Some(&meta.content_type),
                        now: "2026-12-31T00:00:00Z",
                    }).await?);
                    assert_eq!(self.inner.proof_data(proof_id).await?.unwrap(), Vec::<u8>::new());
                }
                self.inner.replace_proof_crypto(proof_id, old_len, note_enc, data_enc).await
            }

            async fn claim_invoice(
                &self, id: i64, attempt: &str, at: &str, again: bool,
            ) -> StoreResult<bool> {
                let claimed = self.inner.claim_invoice(id, attempt, at, again).await?;
                if claimed && self.claim_calls.get() == 0 {
                    if let Some(effect) = self.claim_race {
                        assert_eq!(id, self.order_id);
                        self.claim_calls.set(1);
                        match effect {
                            ClaimRace::Cancel => {
                                let row = self.inner.list_orders(None).await?
                                    .into_iter().find(|r| r.id == id).unwrap();
                                assert!(self.inner.move_order(&StatusMove {
                                    order_id: id, from: row.order.status,
                                    to: OrderStatus::Cancelled, needs_free_day: false,
                                    clear_proof_type: None, now: at,
                                }).await?);
                            }
                            ClaimRace::Overtake => {
                                assert!(self.inner.claim_invoice(id, "overtaking-attempt", at, true).await?);
                            }
                        }
                    }
                }
                Ok(claimed)
            }

            async fn apply_feedback(&self, w: &FeedbackWrite<'_>) -> StoreResult<bool> {
                assert_eq!(w.order_id, self.order_id);
                assert_eq!(self.calls.get(), 0);
                self.calls.set(1);
                *self.checked.borrow_mut() = w.invoice_enc.map(str::to_owned);
                let prior_quote = w.invoice_enc.expect("feedback must pass the checked quote");
                let status = self.inner.list_orders(None).await?.into_iter()
                    .find(|r| r.id == w.order_id).unwrap().order.status;
                let price = PriceWrite {
                    order: StatusMove {
                        order_id: w.order_id, from: status, to: status,
                        needs_free_day: false, clear_proof_type: None, now: w.now,
                    },
                    admin_notes_enc: None,
                    invoice_enc: self.replacement,
                    invoice_was: prior_quote,
                    signature_was: "",
                    sign_again: None,
                };
                assert!(self.inner.save_prices(&price).await?);
                self.inner.apply_feedback(w).await
            }
        }
    };
}

race_store! {
    fn insert_order(&self, order: &NewOrder) -> StoreResult<i64>;
    fn order_by_number(&self, order_number: &str) -> StoreResult<Option<OrderRow>>;
    fn order_by_token_hash(&self, token_hash: &str, now: &str) -> StoreResult<Option<OrderRow>>;
    fn list_orders(&self, status: Option<OrderStatus>) -> StoreResult<Vec<OrderRow>>;
    fn move_order(&self, m: &StatusMove<'_>) -> StoreResult<bool>;
    fn set_admin_notes(&self, order_id: i64, admin_notes_enc: &str, now: &str) -> StoreResult<()>;
    fn orders_by_email_hmac(&self, email_hmac: &str) -> StoreResult<Vec<OrderRow>>;
    fn save_prices(&self, w: &PriceWrite<'_>) -> StoreResult<bool>;
    fn release_invoice(&self, order_id: i64, attempt: &str) -> StoreResult<bool>;
    fn held_days(&self, from: &str) -> StoreResult<Vec<(String, String)>>;
    fn blocked_days(&self, from: &str) -> StoreResult<Vec<String>>;
    fn block_day(&self, day: &str, now: &str) -> StoreResult<()>;
    fn unblock_day(&self, day: &str) -> StoreResult<()>;
    fn setting(&self, key: &str) -> StoreResult<Option<String>>;
    fn insert_gallery_image(&self, created_at: &str, content_type: &str, data: &[u8]) -> StoreResult<i64>;
    fn gallery_image(&self, id: i64) -> StoreResult<Option<(String, Vec<u8>)>>;
    fn gallery_image_ids(&self) -> StoreResult<Vec<i64>>;
    fn delete_gallery_image(&self, id: i64) -> StoreResult<()>;
    fn set_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()>;
    fn insert_token(&self, order_id: i64, token_hash: &str, now: &str, expires_at: &str) -> StoreResult<()>;
    fn revoke_tokens(&self, order_id: i64) -> StoreResult<()>;
    fn add_proof(&self, meta: &ProofMeta, data: &[u8], replaces: &[i64], m: &StatusMove<'_>) -> StoreResult<Option<i64>>;
    fn proofs_for_order(&self, order_id: i64) -> StoreResult<Vec<ProofMeta>>;
    fn proof_meta(&self, proof_id: i64) -> StoreResult<Option<ProofMeta>>;
    fn proof_data(&self, proof_id: i64) -> StoreResult<Option<Vec<u8>>>;
    fn all_proofs(&self) -> StoreResult<Vec<ProofMeta>>;
    fn remove_proof(&self, order_id: i64, proof_id: i64, now: &str) -> StoreResult<bool>;
    fn insert_message(&self, msg: &MessageRow) -> StoreResult<i64>;
    fn messages_for_order(&self, order_id: i64) -> StoreResult<Vec<MessageRow>>;
    fn all_messages(&self) -> StoreResult<Vec<MessageRow>>;
    fn set_message_body(&self, message_id: i64, body_enc: &str) -> StoreResult<()>;
    fn insert_inquiry(&self, inquiry: &NewInquiry) -> StoreResult<i64>;
    fn inquiry_by_reference(&self, reference: &str) -> StoreResult<Option<InquiryRow>>;
    fn list_inquiries(&self, status: Option<InquiryStatus>) -> StoreResult<Vec<InquiryRow>>;
    fn set_inquiry_status(&self, id: i64, status: InquiryStatus, now: &str) -> StoreResult<()>;
    fn set_inquiry_admin_notes(&self, id: i64, admin_notes_enc: &str, now: &str) -> StoreResult<()>;
    fn replace_inquiry_pii(&self, id: i64, old: &InquiryPii, new: &InquiryPii) -> StoreResult<bool>;
    fn delete_order(&self, order_id: i64) -> StoreResult<()>;
    fn delete_inquiry(&self, id: i64) -> StoreResult<()>;
    fn purge(&self, before: &PurgeBefore) -> StoreResult<PurgeReport>;
    fn rate_limit_hit(&self, key: &str, window_start: i64) -> StoreResult<u32>;
    fn rate_limit_prune(&self, before: i64) -> StoreResult<()>;
}

#[tokio::test]
async fn feedback_handler_passes_checked_quote_and_refuses_a_concurrent_price_change() {
    let mut env = TestEnv::new();
    env.config.seller = Some(order_flow_seller());
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    assert_eq!(
        env.call(approve_print_step(&order.status_token, model, None))
            .await
            .status,
        200
    );
    let print = put_sequence_print(&env, &order).await;
    quote_sequence_print(&env, &order).await;
    let initial = order_flow_row(&env, &order).await;
    assert_eq!(
        env.admin(update_mail_quote(&order, "Revised price", None))
            .await
            .status,
        200
    );
    let revised = order_flow_row(&env, &order).await;
    assert_ne!(initial.order.pii.invoice_enc, revised.order.pii.invoice_enc);
    // Restore the first quote so the handler really checks it. The fake store
    // changes it to the valid revised ciphertext immediately before the write.
    let first_quote = PriceWrite {
        order: StatusMove {
            order_id: initial.id,
            from: revised.order.status,
            to: revised.order.status,
            needs_free_day: false,
            clear_proof_type: None,
            now: &initial.updated_at,
        },
        admin_notes_enc: None,
        invoice_enc: &initial.order.pii.invoice_enc,
        invoice_was: &revised.order.pii.invoice_enc,
        signature_was: "",
        sign_again: None,
    };
    assert!(env.store.save_prices(&first_quote).await.unwrap());
    let before = order_flow_row(&env, &order).await;
    let proofs = env.store.state.borrow().proofs.clone();
    let messages = env.store.state.borrow().messages.clone();
    env.mails.0.borrow_mut().clear();
    let notice_count = env.notices.0.borrow().len();
    let race = QuoteRace {
        inner: &env.store,
        order_id: initial.id,
        replacement: &revised.order.pii.invoice_enc,
        calls: Cell::new(0),
        checked: RefCell::new(None),
        rotation_note: None,
        rotation_calls: Cell::new(0),
        wipe_proof: None,
        wipe_calls: Cell::new(0),
        claim_race: None,
        claim_calls: Cell::new(0),
    };
    let req = || {
        ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
            token: order.status_token.clone(),
            proof_id: Some(print),
            approve: true,
            message: "Synthetic approval".into(),
            signature: sig_for(true),
            turnstile_token: PASS.into(),
        })
    };
    let ctx = Ctx {
        store: &race,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    let r = handlers::handle(&ctx, &req().header("cf-connecting-ip", "203.0.113.7")).await;
    assert_eq!(race.calls.get(), 1);
    assert_eq!(
        race.checked.borrow().as_deref(),
        Some(before.order.pii.invoice_enc.as_str())
    );
    assert_eq!(r.status, 409);
    let after = order_flow_row(&env, &order).await;
    assert_eq!(after.order.status, before.order.status);
    assert_eq!(after.order.pii.invoice_enc, revised.order.pii.invoice_enc);
    assert_eq!(
        after.order.pii.signature_enc,
        before.order.pii.signature_enc
    );
    assert_eq!(after.signed_at, before.signed_at);
    assert_eq!(after.invoice_sent_at, before.invoice_sent_at);
    assert_eq!(env.store.state.borrow().proofs, proofs);
    assert_eq!(env.store.state.borrow().messages, messages);
    assert_eq!(env.notices.0.borrow().len(), notice_count);
    assert!(env.mails.0.borrow().is_empty());

    // A new request checking the now-current quote succeeds once.
    assert_eq!(env.call(req()).await.status, 200);
    let after = order_flow_row(&env, &order).await;
    assert_eq!(after.order.status, OrderStatus::InProgress);
    assert!(after.signed_at.is_some());
    assert!(after.invoice_sent_at.is_some());
    assert_eq!(sequence_invoice_events(&env), (0, 1));
}

#[tokio::test]
async fn rotation_reports_incomplete_after_a_concurrent_save_then_finishes() {
    let mut env = TestEnv::new();
    let order = env.place().await;
    let initial = order_flow_row(&env, &order).await;
    let concurrent = ring("1", 1).encrypt("Another admin's saved notes").unwrap();
    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    env.config.hmac_key = Some(test_key(3).to_vec());
    let race = QuoteRace {
        inner: &env.store,
        order_id: initial.id,
        replacement: "",
        calls: Cell::new(0),
        checked: RefCell::new(None),
        rotation_note: Some(&concurrent),
        rotation_calls: Cell::new(0),
        wipe_proof: None,
        wipe_calls: Cell::new(0),
        claim_race: None,
        claim_calls: Cell::new(0),
    };
    let ctx = Ctx {
        store: &race,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    let rotate = || ApiRequest::new("POST", "/api/admin/rotate-keys");
    let r = handlers::handle(
        &ctx,
        &rotate()
            .header("cf-access-jwt-assertion", &good_jwt())
            .header("sec-fetch-site", "same-origin")
            .header("cf-connecting-ip", "203.0.113.7"),
    )
    .await;
    assert_eq!(r.status, 200);
    let report: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(race.rotation_calls.get(), 1);
    assert_eq!(report.orders, 0);
    assert!(!report.done);
    let after = order_flow_row(&env, &order).await;
    let mut expected = initial.order.pii.clone();
    expected.admin_notes_enc = concurrent.clone();
    assert_eq!(after.order.pii, expected);
    assert_eq!(after.order.status, initial.order.status);
    assert_eq!(after.signed_at, initial.signed_at);
    assert_eq!(after.invoice_sent_at, initial.invoice_sent_at);

    let r = env.admin(rotate()).await;
    assert_eq!(r.status, 200);
    let report: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(report.orders, 1);
    assert!(report.done);
    let after = order_flow_row(&env, &order).await;
    let new_key = ring("2", 9);
    assert_eq!(
        new_key.decrypt(&after.order.pii.admin_notes_enc).unwrap(),
        "Another admin's saved notes"
    );
    assert_eq!(after.order.status, initial.order.status);
    assert_eq!(after.signed_at, initial.signed_at);
    assert_eq!(after.invoice_sent_at, initial.invoice_sent_at);
}

#[tokio::test]
async fn rotation_reencrypts_both_platform_signins() {
    use worker_api::analytics::store::AnalyticsStore;

    let mut env = TestEnv::new();
    let old_key = ring("1", 1);
    let ig = r#"{"t":"synthetic-ig","exp":123,"got":1}"#;
    let tt =
        r#"{"t":"synthetic-tt","exp":123,"r":"synthetic-refresh","rexp":321,"id":"synthetic-id"}"#;
    for (key, plain) in [("instagram_token", ig), ("tiktok_token", tt)] {
        env.store
            .set_analytics_setting(key, &old_key.encrypt(plain).unwrap(), "old")
            .await
            .unwrap();
    }
    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    let r = env
        .admin(ApiRequest::new("POST", "/api/admin/rotate-keys"))
        .await;
    assert_eq!(r.status, 200);
    let report: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert!(report.done);
    let new_key = ring("2", 9);
    for (key, plain) in [("instagram_token", ig), ("tiktok_token", tt)] {
        let encrypted = env.store.analytics_setting(key).await.unwrap().unwrap();
        assert_eq!(new_key.decrypt(&encrypted).unwrap(), plain);
        assert!(!new_key.needs_rotation(&encrypted));
    }
}

#[tokio::test]
async fn rotation_does_not_restore_model_wiped_during_its_write() {
    let mut env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    let initial = order_flow_row(&env, &order).await;
    let data = env.store.proof_data(model).await.unwrap().unwrap();
    assert!(!data.is_empty());
    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    let race = QuoteRace {
        inner: &env.store,
        order_id: initial.id,
        replacement: "",
        calls: Cell::new(0),
        checked: RefCell::new(None),
        rotation_note: None,
        rotation_calls: Cell::new(0),
        wipe_proof: Some(model),
        wipe_calls: Cell::new(0),
        claim_race: None,
        claim_calls: Cell::new(0),
    };
    let ctx = Ctx {
        store: &race,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    let rotate = || ApiRequest::new("POST", "/api/admin/rotate-keys");
    let r = handlers::handle(
        &ctx,
        &rotate()
            .header("cf-access-jwt-assertion", &good_jwt())
            .header("sec-fetch-site", "same-origin")
            .header("cf-connecting-ip", "203.0.113.7"),
    )
    .await;
    assert_eq!(r.status, 200);
    let report: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(race.wipe_calls.get(), 1);
    assert_eq!(report.proofs, 0);
    assert!(!report.done);
    assert!(
        env.store
            .proof_data(model)
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::Cancelled
    );

    let r = env.admin(rotate()).await;
    assert_eq!(r.status, 200);
    let report: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert!(report.done);
    assert!(
        env.store
            .proof_data(model)
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::Cancelled
    );
}

#[test]
fn invoice_handover_distinguishes_acceptance_refusal_and_uncertainty() {
    use worker_api::confirm::Handover;
    for (status, expected) in [
        (Some(200), Handover::Accepted),
        (Some(400), Handover::Refused),
        (Some(408), Handover::Unknown),
        (Some(409), Handover::Unknown),
        (Some(422), Handover::Refused),
        (Some(429), Handover::Refused),
        (Some(500), Handover::Unknown),
        (None, Handover::Unknown),
    ] {
        assert_eq!(Handover::from_answer(status), expected, "{status:?}");
    }
}

#[tokio::test]
async fn invoice_old_callbacks_cannot_release_or_report_newer_claim() {
    let env = TestEnv::new();
    let order = env.place().await;
    let initial = order_flow_row(&env, &order).await;
    let (a, b, at) = ("attempt-a", "attempt-b", "2026-12-02T09:00:00Z");
    assert!(
        env.store
            .claim_invoice(initial.id, a, at, false)
            .await
            .unwrap()
    );
    assert!(
        !env.store
            .claim_invoice(initial.id, b, at, false)
            .await
            .unwrap()
    );
    assert!(env.store.release_invoice(initial.id, a).await.unwrap());
    assert!(
        env.store
            .claim_invoice(initial.id, b, at, false)
            .await
            .unwrap()
    );
    let notices_before = env.notices.0.borrow().len();
    let ctx = Ctx {
        store: &env.store,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    let failed = |attempt: &str| handlers::Job::InvoiceFailed {
        order_number: order.order_number.clone(),
        attempt: attempt.into(),
    };
    let unknown = |attempt: &str| handlers::Job::InvoiceUnconfirmed {
        order_number: order.order_number.clone(),
        attempt: attempt.into(),
    };

    for job in [failed(a), unknown(a)] {
        handlers::run_job(&ctx, job).await.unwrap();
        assert_eq!(
            order_flow_row(&env, &order)
                .await
                .invoice_attempt
                .as_deref(),
            Some(b)
        );
        assert_eq!(env.notices.0.borrow().len(), notices_before);
    }

    handlers::run_job(&ctx, unknown(b)).await.unwrap();
    assert_eq!(
        order_flow_row(&env, &order)
            .await
            .invoice_attempt
            .as_deref(),
        Some(b)
    );
    assert_eq!(env.notices.0.borrow().len(), notices_before + 1);
    assert!(matches!(
        env.notices.0.borrow().last(),
        Some(Notice::InvoiceUnconfirmed { order_number }) if order_number == &order.order_number
    ));

    handlers::run_job(&ctx, failed(b)).await.unwrap();
    assert!(order_flow_row(&env, &order).await.invoice_sent_at.is_none());
    assert_eq!(env.notices.0.borrow().len(), notices_before + 2);
    assert!(matches!(
        env.notices.0.borrow().last(),
        Some(Notice::InvoiceFailed { order_number }) if order_number == &order.order_number
    ));
    handlers::run_job(&ctx, failed(b)).await.unwrap();
    handlers::run_job(&ctx, unknown(b)).await.unwrap();
    assert_eq!(env.notices.0.borrow().len(), notices_before + 2);
}

#[test]
fn invoice_retry_cannot_erase_unknown_acceptance() {
    use worker_api::confirm::Handover::{Accepted, Refused, Unknown};
    for (first, retry, expected) in [
        (Accepted, Accepted, Accepted),
        (Accepted, Refused, Accepted),
        (Accepted, Unknown, Accepted),
        (Refused, Accepted, Refused),
        (Refused, Refused, Refused),
        (Refused, Unknown, Refused),
        (Unknown, Accepted, Accepted),
        (Unknown, Refused, Unknown),
        (Unknown, Unknown, Unknown),
    ] {
        assert_eq!(first.then(retry), expected);
    }
    assert_eq!(Unknown.then(Refused).then(Accepted), Accepted);
    assert_eq!(Unknown.then(Refused).then(Refused), Unknown);
}

#[tokio::test]
async fn invoice_does_not_queue_after_claim_is_cancelled_or_overtaken() {
    for (effect, button) in [
        (ClaimRace::Cancel, false),
        (ClaimRace::Cancel, true),
        (ClaimRace::Overtake, false),
        (ClaimRace::Overtake, true),
    ] {
        let mut env = TestEnv::new();
        env.config.seller = Some(order_flow_seller());
        let order = env.place().await;
        let row = order_flow_row(&env, &order).await;
        let request = if button {
            assert_eq!(
                env.admin(update_mail_quote(&order, "Synthetic banner", None))
                    .await
                    .status,
                200
            );
            ApiRequest::new(
                "POST",
                &format!("/api/admin/orders/{}/invoice", order.order_number),
            )
        } else {
            update_mail_quote(&order, "Synthetic banner", Some(OrderStatus::InProgress))
        };
        env.mails.0.borrow_mut().clear();
        let race = QuoteRace {
            inner: &env.store,
            order_id: row.id,
            replacement: "",
            calls: Cell::new(0),
            checked: RefCell::new(None),
            rotation_note: None,
            rotation_calls: Cell::new(0),
            wipe_proof: None,
            wipe_calls: Cell::new(0),
            claim_race: Some(effect),
            claim_calls: Cell::new(0),
        };
        let ctx = Ctx {
            store: &race,
            turnstile: &env.turnstile,
            jwks: &env.jwks,
            jwks_cache: &env.cache,
            clock: &env.clock,
            config: &env.config,
            notifier: &env.notices,
            mailer: &env.mails,
            analytics: Some(&env.store),
            http: &env.http,
            origin: "https://site.test",
        };
        let r = handlers::handle(
            &ctx,
            &request
                .header("cf-access-jwt-assertion", &good_jwt())
                .header("sec-fetch-site", "same-origin")
                .header("cf-connecting-ip", "203.0.113.7"),
        )
        .await;
        assert_eq!(race.claim_calls.get(), 1, "reached the race boundary");
        assert_eq!(sequence_invoice_events(&env).1, 0);
        let after = order_flow_row(&env, &order).await;
        match effect {
            ClaimRace::Cancel => {
                assert_eq!(r.status, if button { 409 } else { 200 });
                assert_eq!(after.order.status, OrderStatus::Cancelled);
                assert!(after.invoice_sent_at.is_none());
            }
            ClaimRace::Overtake => {
                assert_eq!(r.status, 200);
                assert_eq!(after.invoice_attempt.as_deref(), Some("overtaking-attempt"));
                assert!(after.invoice_sent_at.is_some());
            }
        }
    }
}

#[tokio::test]
async fn failed_or_stopped_manual_resend_preserves_earlier_delivery_coverage() {
    for failed_job in [true, false] {
        let mut env = TestEnv::new();
        env.config.seller = Some(order_flow_seller());
        let order = env.place().await;
        let save = || update_mail_quote(&order, "Synthetic banner", Some(OrderStatus::InProgress));
        assert_eq!(env.admin(save()).await.status, 200);
        let a = order_flow_row(&env, &order).await;
        let attempt_a = a.invoice_attempt.as_deref().unwrap();
        assert!(a.invoice_sent_at.is_some());
        assert_eq!(sequence_invoice_events(&env).1, 1);
        let b = "reviewer-resend-b";
        if failed_job {
            assert_eq!(
                env.admin(ApiRequest::new(
                    "POST",
                    &format!("/api/admin/orders/{}/invoice", order.order_number)
                ))
                .await
                .status,
                200
            );
        } else {
            assert!(
                env.store
                    .claim_invoice(a.id, b, "2026-12-02T09:00:00Z", true)
                    .await
                    .unwrap()
            );
        }
        let current = order_flow_row(&env, &order).await;
        let attempt_b = current.invoice_attempt.as_deref().unwrap();
        assert_ne!(attempt_a, attempt_b);
        let ctx = Ctx {
            store: &env.store,
            turnstile: &env.turnstile,
            jwks: &env.jwks,
            jwks_cache: &env.cache,
            clock: &env.clock,
            config: &env.config,
            notifier: &env.notices,
            mailer: &env.mails,
            analytics: Some(&env.store),
            http: &env.http,
            origin: "https://site.test",
        };
        if failed_job {
            handlers::run_job(
                &ctx,
                handlers::Job::InvoiceFailed {
                    order_number: order.order_number.clone(),
                    attempt: attempt_b.into(),
                },
            )
            .await
            .unwrap();
        } else {
            assert!(env.store.release_invoice(a.id, attempt_b).await.unwrap());
        }
        let restored = order_flow_row(&env, &order).await;
        assert_eq!(restored.invoice_attempt, a.invoice_attempt);
        assert_eq!(restored.invoice_sent_at, a.invoice_sent_at);
        let mailed = sequence_invoice_events(&env).1;
        assert_eq!(env.admin(save()).await.status, 200);
        assert_eq!(sequence_invoice_events(&env).1, mailed);
        handlers::run_job(
            &ctx,
            handlers::Job::InvoiceFailed {
                order_number: order.order_number.clone(),
                attempt: attempt_b.into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            order_flow_row(&env, &order).await.invoice_attempt,
            a.invoice_attempt
        );
        assert!(
            !env.store
                .claim_invoice(a.id, "auto-c", "2026-12-02T09:00:00Z", false)
                .await
                .unwrap()
        );
    }
}

#[tokio::test]
async fn late_failure_of_earlier_attempt_cannot_be_restored_after_resend_fails() {
    let env = TestEnv::new();
    let order = env.place().await;
    let id = order_flow_row(&env, &order).await.id;
    let at = "2026-12-02T09:00:00Z";
    assert!(env.store.claim_invoice(id, "a", at, false).await.unwrap());
    assert!(env.store.claim_invoice(id, "b", at, true).await.unwrap());
    let ctx = Ctx {
        store: &env.store,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    for attempt in ["a", "b"] {
        handlers::run_job(
            &ctx,
            handlers::Job::InvoiceFailed {
                order_number: order.order_number.clone(),
                attempt: attempt.into(),
            },
        )
        .await
        .unwrap();
        let row = order_flow_row(&env, &order).await;
        if attempt == "a" {
            assert_eq!(row.invoice_attempt.as_deref(), Some("b"));
        } else {
            assert!(row.invoice_sent_at.is_none());
        }
    }
    assert!(env.store.claim_invoice(id, "c", at, false).await.unwrap());
    assert!(!env.store.release_invoice(id, "a").await.unwrap());
    assert!(!env.store.release_invoice(id, "b").await.unwrap());
    assert_eq!(
        order_flow_row(&env, &order)
            .await
            .invoice_attempt
            .as_deref(),
        Some("c")
    );
}

#[tokio::test]
async fn resigning_agreement_does_not_resurrect_earlier_invoice_attempts() {
    let mut env = TestEnv::new();
    env.config.seller = Some(order_flow_seller());
    let order = env.place().await;
    let proof = upload(&env, &order.order_number).await;
    let price = |amount, based_on| {
        patch(
            &order.order_number,
            &AdminUpdate {
                invoice_items: Some(vec![InvoiceItem {
                    description: "Synthetic banner".into(),
                    quantity: 1,
                    unit_price_cents: amount,
                }]),
                agreement_was: based_on,
                ..Default::default()
            },
        )
    };
    let approve = || approve_print_step(&order.status_token, proof, sig_for(true));
    assert_eq!(env.admin(price(4000, None)).await.status, 200);
    assert_eq!(env.call(approve()).await.status, 200);
    let a = order_flow_row(&env, &order).await;
    assert!(a.invoice_attempt.is_some());
    assert_eq!(
        env.admin(ApiRequest::new(
            "POST",
            &format!("/api/admin/orders/{}/invoice", order.order_number)
        ))
        .await
        .status,
        200
    );
    let b = order_flow_row(&env, &order).await;
    assert_ne!(a.invoice_attempt, b.invoice_attempt);
    let detail = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", order.order_number),
        ))
        .await;
    assert_eq!(detail.status, 200);
    let detail: AdminOrderDetail = serde_json::from_slice(&detail.body).unwrap();
    assert_eq!(
        env.admin(price(4500, Some(detail.agreement))).await.status,
        200
    );
    assert!(order_flow_row(&env, &order).await.invoice_sent_at.is_none());
    assert_eq!(env.call(approve()).await.status, 200);
    let c = order_flow_row(&env, &order).await;
    assert!(c.invoice_sent_at.is_some());
    assert_ne!(c.invoice_attempt, a.invoice_attempt);
    assert_ne!(c.invoice_attempt, b.invoice_attempt);
    let ctx = Ctx {
        store: &env.store,
        turnstile: &env.turnstile,
        jwks: &env.jwks,
        jwks_cache: &env.cache,
        clock: &env.clock,
        config: &env.config,
        notifier: &env.notices,
        mailer: &env.mails,
        analytics: Some(&env.store),
        http: &env.http,
        origin: "https://site.test",
    };
    for attempt in [&a, &b, &c] {
        handlers::run_job(
            &ctx,
            handlers::Job::InvoiceFailed {
                order_number: order.order_number.clone(),
                attempt: attempt.invoice_attempt.clone().unwrap(),
            },
        )
        .await
        .unwrap();
        let row = order_flow_row(&env, &order).await;
        if attempt.invoice_attempt == c.invoice_attempt {
            assert!(row.invoice_sent_at.is_none());
        } else {
            assert_eq!(row.invoice_attempt, c.invoice_attempt);
            assert_eq!(row.invoice_sent_at, c.invoice_sent_at);
        }
    }
    assert!(
        env.store
            .claim_invoice(c.id, "new-agreement-retry", "2026-12-02T09:00:00Z", false)
            .await
            .unwrap()
    );
}
