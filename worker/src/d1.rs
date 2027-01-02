//! [`Store`] on Cloudflare D1 (schema: migrations/0001_init.sql).

use crate::analytics::store::{
    AccountRow, AnalyticsStore, Change, Collected, Connection, ConnectionChange, DailyValue,
    FIRST_FIGURES, Figures, PostRow, by_day, setting_key,
};
use crate::store::*;
use async_trait::async_trait;
use orders::analytics::{PERIOD_DAYS, Platform, metric};
use orders::api::{Author, InquiryStatus, OrderStatus};
use serde::Deserialize;
use worker::wasm_bindgen::JsValue;
use worker::{D1Database, D1PreparedStatement, js_sys, wasm_bindgen_futures::JsFuture};

pub struct D1Store {
    pub db: D1Database,
}

/// Rows per JSON-batched insert statement (each becomes one D1 query).
const JSON_ROWS_PER_STATEMENT: usize = 200;

fn err(e: impl std::fmt::Display) -> StoreError {
    let m = e.to_string();
    if m.contains("UNIQUE constraint failed") || m.contains("SQLITE_CONSTRAINT_UNIQUE") {
        StoreError::Conflict
    } else {
        StoreError::Other(m)
    }
}

fn s(v: &str) -> JsValue {
    JsValue::from_str(v)
}
fn n(v: i64) -> JsValue {
    JsValue::from_f64(v as f64)
}
fn b(v: bool) -> JsValue {
    n(v as i64)
}
fn opt(v: Option<String>) -> JsValue {
    v.map(|v| s(&v)).unwrap_or(JsValue::NULL)
}

impl D1Store {
    fn stmt(&self, sql: &str, args: &[JsValue]) -> StoreResult<D1PreparedStatement> {
        self.db.prepare(sql).bind(args).map_err(err)
    }
    async fn run(&self, sql: &str, args: &[JsValue]) -> StoreResult<()> {
        self.stmt(sql, args)?.run().await.map_err(err)?;
        Ok(())
    }
    async fn all<T: for<'a> Deserialize<'a>>(
        &self,
        sql: &str,
        args: &[JsValue],
    ) -> StoreResult<Vec<T>> {
        self.stmt(sql, args)?
            .all()
            .await
            .map_err(err)?
            .results::<T>()
            .map_err(err)
    }
    async fn first<T: for<'a> Deserialize<'a>>(
        &self,
        sql: &str,
        args: &[JsValue],
    ) -> StoreResult<Option<T>> {
        self.stmt(sql, args)?.first::<T>(None).await.map_err(err)
    }
    /// The statements that make a [`StatusMove`]; the last one changes the status.
    fn move_statements(&self, m: &StatusMove<'_>) -> StoreResult<Vec<D1PreparedStatement>> {
        let guard = move_guard(m);
        let from = s(m.from.as_str());
        let mut stmts = Vec::new();
        if let Some(kind) = m.clear_proof_type {
            stmts.push(self.stmt(
                &format!(
                    "UPDATE proofs SET data = X'', size = 0 \
                     WHERE order_id = ?1 AND content_type = ?3 AND {guard}"
                ),
                &[n(m.order_id), from.clone(), s(kind)],
            )?);
        }
        stmts.push(self.stmt(
            &format!("UPDATE orders SET status = ?3, updated_at = ?4 WHERE id = ?1 AND {guard}"),
            &[n(m.order_id), from, s(m.to.as_str()), s(m.now)],
        )?);
        Ok(stmts)
    }
    async fn insert_returning_id(&self, sql: &str, args: &[JsValue]) -> StoreResult<i64> {
        self.stmt(sql, args)?
            .first::<i64>(Some("id"))
            .await
            .map_err(err)?
            .ok_or_else(|| StoreError::Other("insert returned no id".into()))
    }
    /// Runs an UPDATE that ends in `RETURNING id` and says whether it matched a row.
    async fn replace_row(&self, sql: &str, args: &[JsValue]) -> StoreResult<bool> {
        let id = self
            .stmt(sql, args)?
            .first::<i64>(Some("id"))
            .await
            .map_err(err)?;
        Ok(id.is_some())
    }
}

const ORDER_COLS: &str = "o.id, o.order_number, o.kind, o.status, o.created_at, o.updated_at, o.needed_by, o.occasion, \
    o.banner_size, o.ball_type, o.buy_ball, o.print_material, o.print_colors, o.print_size, o.rush, o.delivery, o.payment, \
    o.name_enc, o.email_enc, o.phone_enc, o.address_enc, o.design_enc, o.admin_notes_enc, o.email_hmac, \
    o.photo_permission, o.invoice_enc, o.invoice_sent_at, o.invoice_attempt, o.signature_enc, o.signed_at";

#[derive(Deserialize)]
struct RawOrder {
    id: i64,
    order_number: String,
    kind: String,
    status: String,
    created_at: String,
    updated_at: String,
    needed_by: String,
    occasion: String,
    banner_size: Option<String>,
    ball_type: Option<String>,
    buy_ball: i64,
    print_material: String,
    print_colors: String,
    print_size: String,
    rush: i64,
    delivery: String,
    payment: String,
    name_enc: String,
    email_enc: String,
    phone_enc: String,
    address_enc: String,
    design_enc: String,
    admin_notes_enc: String,
    email_hmac: String,
    photo_permission: Option<i64>,
    invoice_enc: String,
    invoice_sent_at: Option<String>,
    invoice_attempt: Option<String>,
    signature_enc: String,
    signed_at: Option<String>,
}

impl RawOrder {
    fn into_row(self) -> StoreResult<OrderRow> {
        Ok(OrderRow {
            id: self.id,
            updated_at: self.updated_at,
            signed_at: self.signed_at,
            invoice_sent_at: self.invoice_sent_at,
            invoice_attempt: self.invoice_attempt,
            order: NewOrder {
                order_number: self.order_number,
                kind: parse_enum(&self.kind)?,
                status: parse_enum(&self.status)?,
                created_at: self.created_at,
                needed_by: self.needed_by,
                occasion: parse_enum(&self.occasion)?,
                banner_size: self.banner_size.as_deref().map(parse_enum).transpose()?,
                ball_type: self.ball_type.as_deref().map(parse_enum).transpose()?,
                buy_ball: self.buy_ball != 0,
                print_material: self.print_material,
                print_colors: serde_json::from_str(&self.print_colors).unwrap_or_default(),
                print_size: self.print_size,
                rush: self.rush != 0,
                delivery: parse_enum(&self.delivery)?,
                payment: parse_enum(&self.payment)?,
                photo_permission: self.photo_permission.map(|v| v != 0),
                pii: OrderPii {
                    name_enc: self.name_enc,
                    email_enc: self.email_enc,
                    phone_enc: self.phone_enc,
                    address_enc: self.address_enc,
                    design_enc: self.design_enc,
                    admin_notes_enc: self.admin_notes_enc,
                    email_hmac: self.email_hmac,
                    invoice_enc: self.invoice_enc,
                    signature_enc: self.signature_enc,
                },
            },
        })
    }
}

#[derive(Deserialize)]
struct RawProof {
    id: i64,
    order_id: i64,
    created_at: String,
    note: String,
    state: String,
    content_type: String,
    size: i64,
}

impl RawProof {
    fn into_meta(self) -> StoreResult<ProofMeta> {
        Ok(ProofMeta {
            id: self.id,
            order_id: self.order_id,
            created_at: self.created_at,
            note: self.note,
            state: parse_enum(&self.state)?,
            content_type: self.content_type,
            size: self.size,
        })
    }
}

#[derive(Deserialize)]
struct RawMessage {
    id: i64,
    order_id: i64,
    created_at: String,
    author: String,
    proof_id: Option<i64>,
    body_enc: String,
}

impl RawMessage {
    fn into_row(self) -> StoreResult<MessageRow> {
        Ok(MessageRow {
            id: self.id,
            order_id: self.order_id,
            created_at: self.created_at,
            author: parse_enum::<Author>(&self.author)?,
            proof_id: self.proof_id,
            body_enc: self.body_enc,
        })
    }
}

#[derive(Deserialize)]
struct RawInquiry {
    id: i64,
    reference: String,
    created_at: String,
    updated_at: String,
    status: String,
    name_enc: String,
    email_enc: String,
    company_enc: String,
    website_enc: String,
    budget_enc: String,
    timeline_enc: String,
    message_enc: String,
    admin_notes_enc: String,
}

impl RawInquiry {
    fn into_row(self) -> StoreResult<InquiryRow> {
        Ok(InquiryRow {
            id: self.id,
            updated_at: self.updated_at,
            inquiry: NewInquiry {
                reference: self.reference,
                created_at: self.created_at,
                status: parse_enum(&self.status)?,
                pii: InquiryPii {
                    name_enc: self.name_enc,
                    email_enc: self.email_enc,
                    company_enc: self.company_enc,
                    website_enc: self.website_enc,
                    budget_enc: self.budget_enc,
                    timeline_enc: self.timeline_enc,
                    message_enc: self.message_enc,
                    admin_notes_enc: self.admin_notes_enc,
                },
            },
        })
    }
}

/// The statuses as an SQL list: 'confirmed', 'in_progress'. Fixed names, never input.
fn status_list(statuses: &[OrderStatus]) -> String {
    statuses
        .iter()
        .map(|st| format!("'{}'", st.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a [`StatusMove`] may happen, as SQL over ?1 (order id) and ?2 (the status it was read
/// with). Every statement of the move's batch repeats it, and the one that changes the status
/// comes last, so it holds for all of them or none.
fn move_guard(m: &StatusMove<'_>) -> String {
    let free_day = if m.needs_free_day {
        format!(
            " AND NOT EXISTS (SELECT 1 FROM orders held WHERE held.id <> o.id \
             AND held.needed_by = o.needed_by AND held.status IN ({})) \
             AND NOT EXISTS (SELECT 1 FROM blocked_days b WHERE b.day = o.needed_by)",
            status_list(&DATE_HOLDING)
        )
    } else {
        String::new()
    };
    format!("EXISTS (SELECT 1 FROM orders o WHERE o.id = ?1 AND o.status = ?2{free_day})")
}

const PROOF_COLS: &str = "id, order_id, created_at, note, state, content_type, size";
const MESSAGE_COLS: &str = "id, order_id, created_at, author, proof_id, body_enc";
const INQUIRY_COLS: &str = "id, reference, created_at, updated_at, status, name_enc, email_enc, company_enc, \
    website_enc, budget_enc, timeline_enc, message_enc, admin_notes_enc";

/// Whether the batch's last statement changed a row.
fn last_changed(results: &[worker::D1Result]) -> bool {
    results.last().is_some_and(changed)
}

/// Whether the statement changed a row.
fn changed(result: &worker::D1Result) -> bool {
    let meta = result.meta().ok().flatten();
    meta.and_then(|m| m.changes).unwrap_or(0) > 0
}

#[async_trait(?Send)]
impl Store for D1Store {
    async fn insert_order(&self, o: &NewOrder) -> StoreResult<i64> {
        let p = &o.pii;
        self.insert_returning_id(
            "INSERT INTO orders (order_number, kind, status, created_at, updated_at, needed_by, occasion, banner_size, \
             ball_type, buy_ball, print_colors, print_size, rush, delivery, payment, name_enc, email_enc, phone_enc, \
             address_enc, design_enc, admin_notes_enc, email_hmac, photo_permission, invoice_enc, signature_enc, print_material) \
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25) \
             RETURNING id",
            &[
                s(&o.order_number),
                s(&enum_str(&o.kind)),
                s(o.status.as_str()),
                s(&o.created_at),
                s(&o.needed_by),
                s(&enum_str(&o.occasion)),
                opt(o.banner_size.as_ref().map(enum_str)),
                opt(o.ball_type.as_ref().map(enum_str)),
                b(o.buy_ball),
                s(&serde_json::to_string(&o.print_colors).unwrap_or_else(|_| "[]".into())),
                s(&o.print_size),
                b(o.rush),
                s(&enum_str(&o.delivery)),
                s(&enum_str(&o.payment)),
                s(&p.name_enc),
                s(&p.email_enc),
                s(&p.phone_enc),
                s(&p.address_enc),
                s(&p.design_enc),
                s(&p.admin_notes_enc),
                s(&p.email_hmac),
                o.photo_permission.map_or(JsValue::NULL, b),
                s(&p.invoice_enc),
                s(&p.signature_enc),
                s(&o.print_material),
            ],
        )
        .await
    }
    async fn order_by_number(&self, num: &str) -> StoreResult<Option<OrderRow>> {
        self.first::<RawOrder>(
            &format!("SELECT {ORDER_COLS} FROM orders o WHERE o.order_number = ?1"),
            &[s(num)],
        )
        .await?
        .map(RawOrder::into_row)
        .transpose()
    }
    async fn order_by_token_hash(&self, h: &str, now: &str) -> StoreResult<Option<OrderRow>> {
        self.first::<RawOrder>(
            &format!(
                "SELECT {ORDER_COLS} FROM order_tokens t JOIN orders o ON o.id = t.order_id \
                      WHERE t.token_hash = ?1 AND t.expires_at > ?2"
            ),
            &[s(h), s(now)],
        )
        .await?
        .map(RawOrder::into_row)
        .transpose()
    }
    async fn list_orders(&self, status: Option<OrderStatus>) -> StoreResult<Vec<OrderRow>> {
        let rows: Vec<RawOrder> = match status {
            Some(st) => {
                self.all(&format!("SELECT {ORDER_COLS} FROM orders o WHERE o.status = ?1 ORDER BY o.created_at DESC, o.id DESC"), &[s(st.as_str())])
                    .await?
            }
            None => self.all(&format!("SELECT {ORDER_COLS} FROM orders o ORDER BY o.created_at DESC, o.id DESC"), &[]).await?,
        };
        rows.into_iter().map(RawOrder::into_row).collect()
    }
    async fn move_order(&self, m: &StatusMove<'_>) -> StoreResult<bool> {
        let results = self.db.batch(self.move_statements(m)?).await.map_err(err)?;
        Ok(last_changed(&results))
    }
    async fn set_admin_notes(&self, id: i64, enc: &str, now: &str) -> StoreResult<()> {
        self.run(
            "UPDATE orders SET admin_notes_enc = ?1, updated_at = ?2 WHERE id = ?3",
            &[s(enc), s(now), n(id)],
        )
        .await
    }
    async fn replace_order_pii(
        &self,
        id: i64,
        old: &OrderPii,
        new: &OrderPii,
    ) -> StoreResult<bool> {
        let fields = |p: &OrderPii| {
            [
                s(&p.name_enc),
                s(&p.email_enc),
                s(&p.phone_enc),
                s(&p.address_enc),
                s(&p.design_enc),
                s(&p.admin_notes_enc),
                s(&p.email_hmac),
                s(&p.invoice_enc),
                s(&p.signature_enc),
            ]
        };
        self.replace_row(
            "UPDATE orders SET name_enc = ?1, email_enc = ?2, phone_enc = ?3, address_enc = ?4, \
             design_enc = ?5, admin_notes_enc = ?6, email_hmac = ?7, invoice_enc = ?8, \
             signature_enc = ?9 \
             WHERE id = ?19 AND name_enc = ?10 AND email_enc = ?11 AND phone_enc = ?12 \
             AND address_enc = ?13 AND design_enc = ?14 AND admin_notes_enc = ?15 \
             AND email_hmac = ?16 AND invoice_enc = ?17 AND signature_enc = ?18 RETURNING id",
            &[&fields(new)[..], &fields(old)[..], &[n(id)]].concat(),
        )
        .await
    }
    async fn orders_by_email_hmac(&self, h: &str) -> StoreResult<Vec<OrderRow>> {
        let rows: Vec<RawOrder> = self
            .all(
                &format!(
                    "SELECT {ORDER_COLS} FROM orders o WHERE o.email_hmac = ?1 \
                     ORDER BY o.created_at DESC, o.id DESC LIMIT 50"
                ),
                &[s(h)],
            )
            .await?;
        rows.into_iter().map(RawOrder::into_row).collect()
    }
    async fn save_prices(&self, w: &PriceWrite<'_>) -> StoreResult<bool> {
        let m = &w.order;
        // Every statement repeats the guard, and the one that changes what it checks comes last.
        let guard = format!(
            "{} AND EXISTS (SELECT 1 FROM orders WHERE id = ?1 AND invoice_enc = ?3 \
             AND signature_enc = ?4)",
            move_guard(m)
        );
        let read = [
            n(m.order_id),
            s(m.from.as_str()),
            s(w.invoice_was),
            s(w.signature_was),
        ];
        let with = |args: &[JsValue]| [&read[..], args].concat();
        let mut stmts = Vec::new();
        if let Some(kind) = m.clear_proof_type {
            stmts.push(self.stmt(
                &format!(
                    "UPDATE proofs SET data = X'', size = 0 \
                     WHERE order_id = ?1 AND content_type = ?5 AND {guard}"
                ),
                &with(&[s(kind)]),
            )?);
        }
        if let Some(pid) = w.sign_again.and_then(|a| a.proof_id) {
            stmts.push(self.stmt(
                &format!(
                    "UPDATE proofs SET state = 'pending' \
                     WHERE id = ?5 AND order_id = ?1 AND state = 'approved' AND {guard}"
                ),
                &with(&[n(pid)]),
            )?);
        }
        let signature = if w.sign_again.is_some() {
            ", signature_enc = '', signed_at = NULL, invoice_sent_at = NULL, invoice_attempt = NULL"
        } else {
            ""
        };
        stmts.push(self.stmt(
            &format!(
                "UPDATE orders SET invoice_enc = ?5, status = ?6, updated_at = ?7, \
                 admin_notes_enc = COALESCE(?8, admin_notes_enc){signature} \
                 WHERE id = ?1 AND {guard}"
            ),
            &with(&[
                s(w.invoice_enc),
                s(m.to.as_str()),
                s(m.now),
                w.admin_notes_enc.map_or(JsValue::NULL, s),
            ]),
        )?);
        let results = self.db.batch(stmts).await.map_err(err)?;
        Ok(last_changed(&results))
    }
    async fn release_invoice(&self, id: i64, attempt: &str) -> StoreResult<bool> {
        let args = [n(id), s(attempt)];
        let stmts = vec![
            self.stmt(
                "UPDATE orders SET (invoice_sent_at, invoice_attempt) = \
                 (SELECT sent_at, attempt FROM earlier_invoices WHERE order_id = ?1 \
                  ORDER BY id DESC LIMIT 1) \
                 WHERE id = ?1 AND invoice_attempt = ?2 AND invoice_sent_at IS NOT NULL RETURNING id",
                &args,
            )?,
            // The one that took its place back, or `attempt` itself if a newer one had replaced it.
            self.stmt(
                "DELETE FROM earlier_invoices WHERE order_id = ?1 AND (attempt = ?2 \
                 OR attempt IS (SELECT invoice_attempt FROM orders WHERE id = ?1))",
                &args,
            )?,
        ];
        let results = self.db.batch(stmts).await.map_err(err)?;
        Ok(results.first().is_some_and(changed))
    }
    async fn claim_invoice(
        &self,
        id: i64,
        attempt: &str,
        at: &str,
        again: bool,
    ) -> StoreResult<bool> {
        let stmts = vec![
            // An invoice that doesn't count as sent has none before it that would: they failed, or
            // were for an agreement that was signed anew.
            self.stmt(
                "DELETE FROM earlier_invoices WHERE order_id = ?1 \
                 AND EXISTS (SELECT 1 FROM orders WHERE id = ?1 AND invoice_sent_at IS NULL)",
                &[n(id)],
            )?,
            self.stmt(
                "INSERT INTO earlier_invoices (order_id, attempt, sent_at) \
                 SELECT id, invoice_attempt, invoice_sent_at FROM orders \
                 WHERE id = ?1 AND ?2 AND invoice_sent_at IS NOT NULL",
                &[n(id), b(again)],
            )?,
            self.stmt(
                "UPDATE orders SET invoice_sent_at = ?1, invoice_attempt = ?4 \
                 WHERE id = ?2 AND (?3 OR invoice_sent_at IS NULL) RETURNING id",
                &[s(at), n(id), b(again), s(attempt)],
            )?,
        ];
        let results = self.db.batch(stmts).await.map_err(err)?;
        Ok(last_changed(&results))
    }
    async fn held_days(&self, from: &str) -> StoreResult<Vec<(String, String)>> {
        #[derive(Deserialize)]
        struct Held {
            needed_by: String,
            order_number: String,
        }
        let holding = status_list(&DATE_HOLDING);
        let rows: Vec<Held> = self
            .all(
                &format!(
                    "SELECT needed_by, order_number FROM orders \
                     WHERE status IN ({holding}) AND needed_by >= ?1 ORDER BY needed_by, order_number"
                ),
                &[s(from)],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|h| (h.needed_by, h.order_number))
            .collect())
    }
    async fn blocked_days(&self, from: &str) -> StoreResult<Vec<String>> {
        #[derive(Deserialize)]
        struct Day {
            day: String,
        }
        let rows: Vec<Day> = self
            .all(
                "SELECT day FROM blocked_days WHERE day >= ?1 ORDER BY day",
                &[s(from)],
            )
            .await?;
        Ok(rows.into_iter().map(|d| d.day).collect())
    }
    async fn block_day(&self, day: &str, now: &str) -> StoreResult<()> {
        self.run(
            "INSERT INTO blocked_days (day, created_at) VALUES (?1, ?2) ON CONFLICT (day) DO NOTHING",
            &[s(day), s(now)],
        )
        .await
    }
    async fn unblock_day(&self, day: &str) -> StoreResult<()> {
        self.run("DELETE FROM blocked_days WHERE day = ?1", &[s(day)])
            .await
    }
    async fn setting(&self, key: &str) -> StoreResult<Option<String>> {
        #[derive(Deserialize)]
        struct Value {
            value: String,
        }
        let row: Option<Value> = self
            .first("SELECT value FROM settings WHERE key = ?1", &[s(key)])
            .await?;
        Ok(row.map(|r| r.value))
    }
    async fn insert_gallery_image(
        &self,
        created_at: &str,
        content_type: &str,
        data: &[u8],
    ) -> StoreResult<i64> {
        let bytes = js_sys::Uint8Array::from(data);
        self.insert_returning_id(
            "INSERT INTO gallery_images (created_at, content_type, size, data) \
             VALUES (?1, ?2, ?3, ?4) RETURNING id",
            &[
                s(created_at),
                s(content_type),
                n(data.len() as i64),
                bytes.buffer().into(),
            ],
        )
        .await
    }
    async fn gallery_image(&self, id: i64) -> StoreResult<Option<(String, Vec<u8>)>> {
        #[derive(Deserialize)]
        struct Meta {
            content_type: String,
        }
        let Some(meta) = self
            .first::<Meta>(
                "SELECT content_type FROM gallery_images WHERE id = ?1",
                &[n(id)],
            )
            .await?
        else {
            return Ok(None);
        };
        // The BLOB as one JS value, as in proof_data.
        let stmt = self.stmt("SELECT data FROM gallery_images WHERE id = ?1", &[n(id)])?;
        let promise = stmt
            .inner()
            .first(Some("data"))
            .map_err(|e| StoreError::Other(format!("{e:?}")))?;
        let v = JsFuture::from(promise)
            .await
            .map_err(|e| StoreError::Other(format!("{e:?}")))?;
        if v.is_null() || v.is_undefined() {
            return Ok(None);
        }
        Ok(Some((
            meta.content_type,
            js_sys::Uint8Array::new(&v).to_vec(),
        )))
    }
    async fn gallery_image_ids(&self) -> StoreResult<Vec<i64>> {
        #[derive(Deserialize)]
        struct Id {
            id: i64,
        }
        let rows: Vec<Id> = self
            .all("SELECT id FROM gallery_images ORDER BY id", &[])
            .await?;
        Ok(rows.into_iter().map(|r| r.id).collect())
    }
    async fn delete_gallery_image(&self, id: i64) -> StoreResult<()> {
        self.run("DELETE FROM gallery_images WHERE id = ?1", &[n(id)])
            .await
    }
    async fn set_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()> {
        self.run(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            &[s(key), s(value), s(now)],
        )
        .await
    }
    async fn insert_token(
        &self,
        order_id: i64,
        h: &str,
        now: &str,
        expires_at: &str,
    ) -> StoreResult<()> {
        self.run(
            "INSERT INTO order_tokens (token_hash, order_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
            &[s(h), n(order_id), s(now), s(expires_at)],
        )
        .await
    }
    async fn revoke_tokens(&self, order_id: i64) -> StoreResult<()> {
        self.run(
            "DELETE FROM order_tokens WHERE order_id = ?1",
            &[n(order_id)],
        )
        .await
    }
    async fn add_proof(
        &self,
        meta: &ProofMeta,
        data: &[u8],
        replaces: &[i64],
        m: &StatusMove<'_>,
    ) -> StoreResult<Option<i64>> {
        #[derive(Deserialize)]
        struct Added {
            id: i64,
        }
        let guard = move_guard(m);
        let from = s(m.from.as_str());
        let bytes = js_sys::Uint8Array::from(data);
        let mut stmts = vec![self.stmt(
            &format!(
                "INSERT INTO proofs (order_id, created_at, note, state, content_type, size, data) \
                 SELECT ?1, ?3, ?4, ?5, ?6, ?7, ?8 WHERE {guard} RETURNING id"
            ),
            &[
                n(meta.order_id),
                from.clone(),
                s(&meta.created_at),
                s(&meta.note),
                s(&enum_str(&meta.state)),
                s(&meta.content_type),
                n(meta.size),
                bytes.buffer().into(),
            ],
        )?];
        let ids = serde_json::to_string(replaces).map_err(|e| StoreError::Other(e.to_string()))?;
        // Also the earlier ones of the new proof's kind (see `same_proof_kind`) that aren't in
        // `replaces`: another upload added them meanwhile. The new proof is the order's newest.
        let doomed = format!(
            "SELECT id FROM proofs WHERE order_id = ?1 AND state != 'approved' \
             AND (id IN (SELECT value FROM json_each(?3)) OR EXISTS (\
             SELECT 1 FROM proofs added WHERE added.id = (SELECT MAX(id) FROM proofs WHERE order_id = ?1) \
             AND added.id > proofs.id AND (added.content_type = proofs.content_type \
             OR (added.content_type LIKE 'image/%' AND proofs.content_type LIKE 'image/%')))) \
             AND {guard}"
        );
        for sql in [
            format!("UPDATE messages SET proof_id = NULL WHERE proof_id IN ({doomed})"),
            format!("DELETE FROM proofs WHERE id IN ({doomed})"),
        ] {
            stmts.push(self.stmt(&sql, &[n(meta.order_id), from.clone(), s(&ids)])?);
        }
        stmts.extend(self.move_statements(m)?);
        let results = self.db.batch(stmts).await.map_err(err)?;
        let added = match results.first() {
            Some(r) => r.results::<Added>().map_err(err)?,
            None => Vec::new(),
        };
        Ok(added.first().map(|a| a.id))
    }
    async fn proofs_for_order(&self, order_id: i64) -> StoreResult<Vec<ProofMeta>> {
        let rows: Vec<RawProof> = self
            .all(
                &format!("SELECT {PROOF_COLS} FROM proofs WHERE order_id = ?1 ORDER BY id"),
                &[n(order_id)],
            )
            .await?;
        rows.into_iter().map(RawProof::into_meta).collect()
    }
    async fn proof_meta(&self, id: i64) -> StoreResult<Option<ProofMeta>> {
        self.first::<RawProof>(
            &format!("SELECT {PROOF_COLS} FROM proofs WHERE id = ?1"),
            &[n(id)],
        )
        .await?
        .map(RawProof::into_meta)
        .transpose()
    }
    async fn proof_data(&self, id: i64) -> StoreResult<Option<Vec<u8>>> {
        // Read the BLOB as a JS value and copy it in one go (D1 hands BLOBs back as an array of
        // numbers or an ArrayBuffer; going through serde would touch every byte separately).
        let stmt = self.stmt("SELECT data FROM proofs WHERE id = ?1", &[n(id)])?;
        let promise = stmt
            .inner()
            .first(Some("data"))
            .map_err(|e| StoreError::Other(format!("{e:?}")))?;
        let v = JsFuture::from(promise)
            .await
            .map_err(|e| StoreError::Other(format!("{e:?}")))?;
        if v.is_null() || v.is_undefined() {
            return Ok(None);
        }
        Ok(Some(js_sys::Uint8Array::new(&v).to_vec()))
    }
    async fn all_proofs(&self) -> StoreResult<Vec<ProofMeta>> {
        let rows: Vec<RawProof> = self
            .all(&format!("SELECT {PROOF_COLS} FROM proofs ORDER BY id"), &[])
            .await?;
        rows.into_iter().map(RawProof::into_meta).collect()
    }
    async fn remove_proof(&self, order_id: i64, proof_id: i64, now: &str) -> StoreResult<bool> {
        let ids = [n(order_id), n(proof_id)];
        let stmts = vec![
            // First, while the proof can still be seen waiting.
            self.stmt(
                "UPDATE orders SET status = 'confirmed', updated_at = ?3 \
                 WHERE id = ?1 AND status = 'awaiting_feedback' \
                 AND EXISTS (SELECT 1 FROM proofs WHERE id = ?2 AND order_id = ?1 AND state = 'pending') \
                 AND NOT EXISTS (SELECT 1 FROM proofs WHERE id <> ?2 AND order_id = ?1 AND state = 'pending')",
                &[ids[0].clone(), ids[1].clone(), s(now)],
            )?,
            self.stmt(
                "UPDATE messages SET proof_id = NULL WHERE proof_id IN \
                 (SELECT id FROM proofs WHERE id = ?2 AND order_id = ?1 AND state != 'approved')",
                &ids,
            )?,
            self.stmt(
                "DELETE FROM proofs WHERE id = ?2 AND order_id = ?1 AND state != 'approved'",
                &ids,
            )?,
        ];
        let results = self.db.batch(stmts).await.map_err(err)?;
        Ok(last_changed(&results))
    }
    async fn replace_proof_crypto(
        &self,
        id: i64,
        old_len: usize,
        note_enc: &str,
        data_enc: &[u8],
    ) -> StoreResult<bool> {
        let bytes = js_sys::Uint8Array::from(data_enc);
        self.replace_row(
            "UPDATE proofs SET note = ?1, data = ?2 WHERE id = ?3 AND length(data) = ?4 RETURNING id",
            &[s(note_enc), bytes.buffer().into(), n(id), n(old_len as i64)],
        )
        .await
    }
    async fn apply_feedback(&self, w: &FeedbackWrite<'_>) -> StoreResult<bool> {
        // Every statement repeats the same guard, and the batch runs as one transaction, so the
        // guard holds for all of them or none. The two updates that change what the guard reads
        // come last: the proof's, then the order's, which checks that the proof's went through.
        let blocked = status_list(w.blocking());
        let pid = w.proof.map_or(JsValue::NULL, |(id, _)| n(id));
        // ?6 is the saved prices as checked, or NULL; every statement binds six values, with
        // NULL in the places it doesn't use.
        let inv = w.invoice_enc.map_or(JsValue::NULL, s);
        let guard = format!(
            "EXISTS (SELECT 1 FROM orders WHERE id = ?1 AND status NOT IN ({blocked}) \
             AND (?6 IS NULL OR invoice_enc = ?6)) \
             AND (?2 IS NULL OR EXISTS (SELECT 1 FROM proofs WHERE id = ?2 AND order_id = ?1 AND state = 'pending'))"
        );
        // Nothing is written once the order has left the status it was read with.
        let unmoved = w.status.map_or(String::new(), |(from, _)| {
            format!(
                " AND EXISTS (SELECT 1 FROM orders WHERE id = ?1 AND status = '{}')",
                from.as_str()
            )
        });
        let mut stmts = Vec::new();
        if let Some(m) = w.message {
            stmts.push(self.stmt(
                &format!(
                    "INSERT INTO messages (order_id, created_at, author, proof_id, body_enc) \
                     SELECT ?1, ?3, ?4, ?2, ?5 WHERE {guard}{unmoved}"
                ),
                &[
                    n(w.order_id),
                    pid.clone(),
                    s(&m.created_at),
                    s(&enum_str(&m.author)),
                    s(&m.body_enc),
                    inv.clone(),
                ],
            )?);
        }
        if let Some(sig) = w.signature_enc {
            // An invoice sent before the first signature still counts, one for an earlier signature
            // doesn't.
            stmts.push(self.stmt(
                &format!(
                    "UPDATE orders SET signature_enc = ?3, signed_at = ?4, \
                     invoice_sent_at = CASE signature_enc WHEN '' THEN invoice_sent_at END, \
                     invoice_attempt = CASE signature_enc WHEN '' THEN invoice_attempt END \
                     WHERE id = ?1 AND {guard}{unmoved}"
                ),
                &[
                    n(w.order_id),
                    pid.clone(),
                    s(sig),
                    s(w.now),
                    JsValue::NULL,
                    inv.clone(),
                ],
            )?);
        }
        if let Some(kind) = w.clear_proof_type {
            // Before the status update, which changes what the guard reads; like that update, only
            // while the order still has the status it was read with.
            let from = w.status.map_or(JsValue::NULL, |(from, _)| s(from.as_str()));
            stmts.push(self.stmt(
                &format!(
                    "UPDATE proofs SET data = X'', size = 0 WHERE order_id = ?1 AND content_type = ?3 \
                     AND (?5 IS NULL OR EXISTS (SELECT 1 FROM orders WHERE id = ?1 AND status = ?5)) \
                     AND {guard}"
                ),
                &[
                    n(w.order_id),
                    pid.clone(),
                    s(kind),
                    JsValue::NULL,
                    from,
                    inv.clone(),
                ],
            )?);
        }
        if let Some((id, state)) = w.proof {
            stmts.push(self.stmt(
                &format!(
                    "UPDATE proofs SET state = ?3 WHERE id = ?2 AND order_id = ?1 AND {guard}{unmoved}"
                ),
                &[
                    n(w.order_id),
                    n(id),
                    s(&enum_str(&state)),
                    JsValue::NULL,
                    JsValue::NULL,
                    inv.clone(),
                ],
            )?);
        }
        if let Some((from, to)) = w.status {
            // With a proof, this comes right after the proof's own update: `changes()` says whether
            // that one went through. The proof's state alone doesn't, because another request may
            // have set the same one before.
            let guard = match w.proof {
                Some((_, state)) => guard.replace(
                    "state = 'pending'",
                    &format!("state = '{}'", enum_str(&state)),
                ),
                None => guard,
            };
            stmts.push(self.stmt(
                &format!(
                    "UPDATE orders SET status = ?3, updated_at = ?4 WHERE id = ?1 AND status = ?5 \
                     AND (?2 IS NULL OR changes() > 0) AND {guard}"
                ),
                &[
                    n(w.order_id),
                    pid.clone(),
                    s(to.as_str()),
                    s(w.now),
                    s(from.as_str()),
                    inv.clone(),
                ],
            )?);
        }
        if stmts.is_empty() {
            return Ok(true);
        }
        let results = self.db.batch(stmts).await.map_err(err)?;
        Ok(last_changed(&results))
    }
    async fn insert_message(&self, m: &MessageRow) -> StoreResult<i64> {
        self.insert_returning_id(
            "INSERT INTO messages (order_id, created_at, author, proof_id, body_enc) VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
            &[n(m.order_id), s(&m.created_at), s(&enum_str(&m.author)), m.proof_id.map(n).unwrap_or(JsValue::NULL), s(&m.body_enc)],
        )
        .await
    }
    async fn messages_for_order(&self, order_id: i64) -> StoreResult<Vec<MessageRow>> {
        let rows: Vec<RawMessage> = self
            .all(
                &format!("SELECT {MESSAGE_COLS} FROM messages WHERE order_id = ?1 ORDER BY id"),
                &[n(order_id)],
            )
            .await?;
        rows.into_iter().map(RawMessage::into_row).collect()
    }
    async fn all_messages(&self) -> StoreResult<Vec<MessageRow>> {
        let rows: Vec<RawMessage> = self
            .all(
                &format!("SELECT {MESSAGE_COLS} FROM messages ORDER BY id"),
                &[],
            )
            .await?;
        rows.into_iter().map(RawMessage::into_row).collect()
    }
    async fn set_message_body(&self, id: i64, enc: &str) -> StoreResult<()> {
        self.run(
            "UPDATE messages SET body_enc = ?1 WHERE id = ?2",
            &[s(enc), n(id)],
        )
        .await
    }
    async fn insert_inquiry(&self, q: &NewInquiry) -> StoreResult<i64> {
        let p = &q.pii;
        self.insert_returning_id(
            "INSERT INTO inquiries (reference, created_at, updated_at, status, name_enc, email_enc, company_enc, \
             website_enc, budget_enc, timeline_enc, message_enc, admin_notes_enc) \
             VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) RETURNING id",
            &[
                s(&q.reference),
                s(&q.created_at),
                s(q.status.as_str()),
                s(&p.name_enc),
                s(&p.email_enc),
                s(&p.company_enc),
                s(&p.website_enc),
                s(&p.budget_enc),
                s(&p.timeline_enc),
                s(&p.message_enc),
                s(&p.admin_notes_enc),
            ],
        )
        .await
    }
    async fn inquiry_by_reference(&self, r: &str) -> StoreResult<Option<InquiryRow>> {
        self.first::<RawInquiry>(
            &format!("SELECT {INQUIRY_COLS} FROM inquiries WHERE reference = ?1"),
            &[s(r)],
        )
        .await?
        .map(RawInquiry::into_row)
        .transpose()
    }
    async fn list_inquiries(&self, status: Option<InquiryStatus>) -> StoreResult<Vec<InquiryRow>> {
        let rows: Vec<RawInquiry> = match status {
            Some(st) => {
                self.all(&format!("SELECT {INQUIRY_COLS} FROM inquiries WHERE status = ?1 ORDER BY created_at DESC, id DESC"), &[s(st.as_str())])
                    .await?
            }
            None => self.all(&format!("SELECT {INQUIRY_COLS} FROM inquiries ORDER BY created_at DESC, id DESC"), &[]).await?,
        };
        rows.into_iter().map(RawInquiry::into_row).collect()
    }
    async fn set_inquiry_status(
        &self,
        id: i64,
        status: InquiryStatus,
        now: &str,
    ) -> StoreResult<()> {
        self.run(
            "UPDATE inquiries SET status = ?1, updated_at = ?2 WHERE id = ?3",
            &[s(status.as_str()), s(now), n(id)],
        )
        .await
    }
    async fn set_inquiry_admin_notes(&self, id: i64, enc: &str, now: &str) -> StoreResult<()> {
        self.run(
            "UPDATE inquiries SET admin_notes_enc = ?1, updated_at = ?2 WHERE id = ?3",
            &[s(enc), s(now), n(id)],
        )
        .await
    }
    async fn replace_inquiry_pii(
        &self,
        id: i64,
        old: &InquiryPii,
        new: &InquiryPii,
    ) -> StoreResult<bool> {
        let fields = |p: &InquiryPii| {
            [
                s(&p.name_enc),
                s(&p.email_enc),
                s(&p.company_enc),
                s(&p.website_enc),
                s(&p.budget_enc),
                s(&p.timeline_enc),
                s(&p.message_enc),
                s(&p.admin_notes_enc),
            ]
        };
        self.replace_row(
            "UPDATE inquiries SET name_enc = ?1, email_enc = ?2, company_enc = ?3, \
             website_enc = ?4, budget_enc = ?5, timeline_enc = ?6, message_enc = ?7, \
             admin_notes_enc = ?8 \
             WHERE id = ?17 AND name_enc = ?9 AND email_enc = ?10 AND company_enc = ?11 \
             AND website_enc = ?12 AND budget_enc = ?13 AND timeline_enc = ?14 \
             AND message_enc = ?15 AND admin_notes_enc = ?16 RETURNING id",
            &[&fields(new)[..], &fields(old)[..], &[n(id)]].concat(),
        )
        .await
    }
    async fn delete_order(&self, order_id: i64) -> StoreResult<()> {
        let args = [n(order_id)];
        let stmts = vec![
            self.stmt("DELETE FROM messages WHERE order_id = ?1", &args)?,
            self.stmt("DELETE FROM proofs WHERE order_id = ?1", &args)?,
            self.stmt("DELETE FROM order_tokens WHERE order_id = ?1", &args)?,
            self.stmt("DELETE FROM orders WHERE id = ?1", &args)?,
        ];
        self.db.batch(stmts).await.map_err(err)?;
        Ok(())
    }
    async fn delete_inquiry(&self, id: i64) -> StoreResult<()> {
        self.run("DELETE FROM inquiries WHERE id = ?1", &[n(id)])
            .await
    }
    async fn purge(&self, b: &PurgeBefore) -> StoreResult<PurgeReport> {
        // ?1 closed-order cut-off, ?2 any-order cut-off
        let doomed = "SELECT id FROM orders WHERE (status IN ('completed', 'cancelled') AND updated_at < ?1) \
                      OR updated_at < ?2";
        let o = [s(&b.closed_orders), s(&b.any_order)];
        let stmts = vec![
            self.stmt(
                &format!("DELETE FROM messages WHERE order_id IN ({doomed})"),
                &o,
            )?,
            self.stmt(
                &format!("DELETE FROM proofs WHERE order_id IN ({doomed})"),
                &o,
            )?,
            self.stmt(
                &format!("DELETE FROM order_tokens WHERE order_id IN ({doomed})"),
                &o,
            )?,
            self.stmt(&format!("DELETE FROM orders WHERE id IN ({doomed})"), &o)?,
            self.stmt(
                "DELETE FROM inquiries WHERE updated_at < ?1",
                &[s(&b.inquiries)],
            )?,
            self.stmt(
                "DELETE FROM order_tokens WHERE expires_at IS NULL OR expires_at <= ?1",
                &[s(&b.now)],
            )?,
            // Days blocked by hand that have passed.
            self.stmt(
                "DELETE FROM blocked_days WHERE day < substr(?1, 1, 10)",
                &[s(&b.now)],
            )?,
        ];
        let results = self.db.batch(stmts).await.map_err(err)?;
        let changes = |i: usize| -> u32 {
            results
                .get(i)
                .and_then(|r| r.meta().ok().flatten())
                .and_then(|m| m.changes)
                .unwrap_or(0) as u32
        };
        Ok(PurgeReport {
            orders: changes(3),
            inquiries: changes(4),
            tokens: changes(5),
        })
    }
    async fn rate_limit_hit(&self, key: &str, window_start: i64) -> StoreResult<u32> {
        let c = self
            .stmt(
                "INSERT INTO rate_limits (key, window_start, count) VALUES (?1, ?2, 1) \
                 ON CONFLICT (key, window_start) DO UPDATE SET count = count + 1 RETURNING count",
                &[s(key), n(window_start)],
            )?
            .first::<i64>(Some("count"))
            .await
            .map_err(err)?
            .unwrap_or(1);
        Ok(c.clamp(0, u32::MAX as i64) as u32)
    }
    async fn rate_limit_prune(&self, before: i64) -> StoreResult<()> {
        self.run(
            "DELETE FROM rate_limits WHERE window_start < ?1",
            &[n(before)],
        )
        .await
    }
}

fn f(v: f64) -> JsValue {
    JsValue::from_f64(v)
}

#[derive(Deserialize)]
struct RawAccount {
    platform: String,
    account_id: String,
    username: String,
    source: String,
    connected_at: String,
    last_sync_at: Option<String>,
    last_error: String,
}

#[derive(Deserialize)]
struct RawPost {
    post_id: String,
    kind: String,
    posted_at: String,
    permalink: String,
    caption: String,
    metrics_json: String,
}

/// Creator analytics on its own D1 database (binding ANALYTICS_DB, migrations-analytics/).
pub struct D1Analytics {
    pub db: D1Database,
}

impl D1Analytics {
    fn stmt(&self, sql: &str, args: &[JsValue]) -> StoreResult<D1PreparedStatement> {
        self.db.prepare(sql).bind(args).map_err(err)
    }
    async fn run(&self, sql: &str, args: &[JsValue]) -> StoreResult<()> {
        self.stmt(sql, args)?.run().await.map_err(err)?;
        Ok(())
    }
    async fn all<T: for<'a> Deserialize<'a>>(
        &self,
        sql: &str,
        args: &[JsValue],
    ) -> StoreResult<Vec<T>> {
        self.stmt(sql, args)?
            .all()
            .await
            .map_err(err)?
            .results::<T>()
            .map_err(err)
    }
    async fn first<T: for<'a> Deserialize<'a>>(
        &self,
        sql: &str,
        args: &[JsValue],
    ) -> StoreResult<Option<T>> {
        self.stmt(sql, args)?.first::<T>(None).await.map_err(err)
    }
    /// Runs `stmts` and makes the change `c`, in one transaction. `None`, with nothing written,
    /// when the connection changed since it was read.
    async fn batch(
        &self,
        c: &ConnectionChange<'_>,
        stmts: Vec<D1PreparedStatement>,
    ) -> StoreResult<Option<Vec<worker::D1Result>>> {
        let platform = s(c.platform.key());
        let revision = setting_key(c.platform, "revision");
        let oauth_state = setting_key(c.platform, "oauth_state");
        // When the setting isn't the expected one, this inserts a NULL that the table refuses, and
        // a failed statement undoes the whole batch. So the others needn't repeat the check.
        let check = |key: &str, expected: &str| {
            self.stmt(
                "INSERT INTO analytics_settings (key, value, updated_at) SELECT ?1, NULL, '' \
                 WHERE COALESCE((SELECT value FROM analytics_settings WHERE key = ?1), '') <> ?2",
                &[s(key), s(expected)],
            )
        };
        let mut batch = vec![check(&revision, c.was)?];
        if let Some(attempt) = c.attempt {
            batch.push(check(&oauth_state, attempt)?);
        }
        if c.delete_figures {
            for table in ["analytics_daily", "analytics_posts", "analytics_audience"] {
                batch.push(self.stmt(
                    &format!("DELETE FROM {table} WHERE platform = ?1"),
                    std::slice::from_ref(&platform),
                )?);
            }
        }
        let theirs = batch.len()..batch.len() + stmts.len();
        batch.extend(stmts);
        match c.account {
            Change::Keep => {}
            Change::Set(a) => batch.push(self.stmt(
                "INSERT OR REPLACE INTO analytics_accounts \
                 (platform, account_id, username, source, connected_at, last_sync_at, last_error) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                &[
                    platform,
                    s(&a.account_id),
                    s(&a.username),
                    s(&a.source),
                    s(&a.connected_at),
                    opt(a.last_sync_at.clone()),
                    s(&a.last_error),
                ],
            )?),
            Change::Remove => batch.push(self.stmt(
                "DELETE FROM analytics_accounts WHERE platform = ?1",
                &[platform],
            )?),
        }
        for (what, change) in c.settings() {
            let key = s(&setting_key(c.platform, what));
            match change {
                Change::Keep => {}
                Change::Set(value) => batch.push(self.stmt(
                    "INSERT OR REPLACE INTO analytics_settings (key, value, updated_at) \
                     VALUES (?1, ?2, ?3)",
                    &[key, s(value), s(c.now)],
                )?),
                Change::Remove => {
                    batch.push(self.stmt("DELETE FROM analytics_settings WHERE key = ?1", &[key])?)
                }
            }
        }
        match self.db.batch(batch).await {
            Ok(mut results) => Ok(Some(results.drain(theirs).collect())),
            // Refused by a check above, or another failure. Only the first is an answer, and
            // neither is a change that went through while its reply got lost.
            Err(e) => {
                let now = self.analytics_setting(&revision).await?.unwrap_or_default();
                let refused = if now == c.was {
                    let current = self.analytics_setting(&oauth_state).await?;
                    c.attempt.is_some_and(|a| current.as_deref() != Some(a))
                } else {
                    now != c.revision
                };
                if refused { Ok(None) } else { Err(err(e)) }
            }
        }
    }
    /// When `values` set a period, the statement that removes the day's other period figures if
    /// the period stored for that day (28 when none is) differs: the rule of [`superseded`](crate::analytics::store::superseded),
    /// decided inside the batch that writes `values`, so two writes can't both act on a stale
    /// read. It returns the names it removed.
    fn period_cleanup(
        &self,
        platform: Platform,
        day: &str,
        values: &[(String, f64)],
    ) -> StoreResult<Option<D1PreparedStatement>> {
        let Some((others, period)) = other_period_figures(values)? else {
            return Ok(None);
        };
        self.stmt(
            "DELETE FROM analytics_daily WHERE platform = ?1 AND day = ?2 \
             AND metric IN (SELECT value FROM json_each(?3)) \
             AND COALESCE((SELECT value FROM analytics_daily \
                 WHERE platform = ?1 AND day = ?2 AND metric = ?4), ?5) <> ?6 \
             RETURNING metric",
            &[
                s(platform.key()),
                s(day),
                s(&others),
                s(metric::PERIOD),
                f(f64::from(PERIOD_DAYS)),
                f(period),
            ],
        )
        .map(Some)
    }
}

/// Whether a collection's connection is still the current one, as SQL over the values of
/// [`collected_by`].
const COLLECTED: &str = "EXISTS (SELECT 1 FROM analytics_accounts \
    WHERE platform = ?1 AND account_id = ?2 AND source = 'api') \
    AND COALESCE((SELECT value FROM analytics_settings WHERE key = ?3), '') = ?4";

/// Whether the platform `?1` holds any figures, as SQL.
const HAS_FIGURES: &str = "(EXISTS (SELECT 1 FROM analytics_daily WHERE platform = ?1) \
    OR EXISTS (SELECT 1 FROM analytics_posts WHERE platform = ?1) \
    OR EXISTS (SELECT 1 FROM analytics_audience WHERE platform = ?1))";

fn collected_by(by: Collected<'_>) -> [JsValue; 4] {
    [
        s(by.platform.key()),
        s(by.account_id),
        s(&setting_key(by.platform, "sign_in_id")),
        s(by.sign_in_id),
    ]
}

/// When `values` set a period: the period figures they don't set (as JSON), and that period.
fn other_period_figures(values: &[(String, f64)]) -> StoreResult<Option<(String, f64)>> {
    let Some((_, period)) = values.iter().find(|(m, _)| m == metric::PERIOD) else {
        return Ok(None);
    };
    let others: Vec<&str> = metric::PERIOD_FIGURES
        .into_iter()
        .filter(|m| !values.iter().any(|(n, _)| n == m))
        .collect();
    if others.is_empty() {
        return Ok(None);
    }
    Ok(Some((
        serde_json::to_string(&others).map_err(err)?,
        *period,
    )))
}

/// Posts as one JSON value, for a statement that writes them all.
fn posts_json(posts: &[PostRow]) -> String {
    let rows = posts
        .iter()
        .map(|p| {
            let metrics: serde_json::Map<String, serde_json::Value> = p
                .metrics
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                .collect();
            serde_json::json!({
                "id": p.post_id,
                "kind": p.kind,
                "posted_at": p.posted_at,
                "permalink": p.permalink,
                "caption": p.caption,
                "metrics": metrics,
            })
        })
        .collect();
    serde_json::Value::Array(rows).to_string()
}

/// The metric names that the batch's period cleanups removed, sorted, each once.
fn removed_metrics(results: &[worker::D1Result]) -> StoreResult<Vec<String>> {
    #[derive(Deserialize)]
    struct Removed {
        metric: String,
    }
    let mut names = Vec::new();
    for r in results {
        names.extend(
            r.results::<Removed>()
                .map_err(err)?
                .into_iter()
                .map(|r| r.metric),
        );
    }
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

#[async_trait(?Send)]
impl AnalyticsStore for D1Analytics {
    async fn analytics_accounts(&self) -> StoreResult<Vec<AccountRow>> {
        let rows: Vec<RawAccount> = self
            .all(
                "SELECT platform, account_id, username, source, connected_at, last_sync_at, last_error \
                 FROM analytics_accounts",
                &[],
            )
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                Some(AccountRow {
                    platform: Platform::from_key(&r.platform)?,
                    account_id: r.account_id,
                    username: r.username,
                    source: r.source,
                    connected_at: r.connected_at,
                    last_sync_at: r.last_sync_at,
                    last_error: r.last_error,
                })
            })
            .collect())
    }
    async fn connection(&self, p: Platform) -> StoreResult<Connection> {
        #[derive(Deserialize)]
        struct Raw {
            revision: Option<String>,
            sign_in_id: Option<String>,
            token: Option<String>,
            pending: Option<String>,
            figures_of: Option<String>,
            has_figures: i64,
            platform: Option<String>,
            account_id: Option<String>,
            username: Option<String>,
            source: Option<String>,
            connected_at: Option<String>,
            last_sync_at: Option<String>,
            last_error: Option<String>,
        }
        let setting = |what| s(&setting_key(p, what));
        // One statement, so that the parts belong together.
        let raw: Raw = self
            .stmt(
                &format!(
                    "SELECT (SELECT value FROM analytics_settings WHERE key = ?2) AS revision, \
                 (SELECT value FROM analytics_settings WHERE key = ?3) AS sign_in_id, \
                 (SELECT value FROM analytics_settings WHERE key = ?4) AS token, \
                 (SELECT value FROM analytics_settings WHERE key = ?5) AS pending, \
                 (SELECT value FROM analytics_settings WHERE key = ?6) AS figures_of, \
                 {HAS_FIGURES} AS has_figures, \
                 a.platform, a.account_id, a.username, a.source, a.connected_at, a.last_sync_at, \
                 a.last_error \
                 FROM (SELECT 1) LEFT JOIN analytics_accounts a ON a.platform = ?1"
                ),
                &[
                    s(p.key()),
                    setting("revision"),
                    setting("sign_in_id"),
                    setting("token"),
                    setting("pending"),
                    setting("figures_of"),
                ],
            )?
            .first(None)
            .await
            .map_err(err)?
            .ok_or_else(|| StoreError::Other("no connection row".into()))?;
        let account = raw.platform.map(|_| AccountRow {
            platform: p,
            account_id: raw.account_id.unwrap_or_default(),
            username: raw.username.unwrap_or_default(),
            source: raw.source.unwrap_or_default(),
            connected_at: raw.connected_at.unwrap_or_default(),
            last_sync_at: raw.last_sync_at,
            last_error: raw.last_error.unwrap_or_default(),
        });
        Ok(Connection {
            revision: raw.revision.unwrap_or_default(),
            account,
            sign_in_id: raw.sign_in_id.unwrap_or_default(),
            token: raw.token,
            pending: raw.pending,
            figures_of: raw.figures_of,
            has_figures: raw.has_figures != 0,
        })
    }
    async fn change_connection(&self, c: &ConnectionChange<'_>) -> StoreResult<bool> {
        Ok(self.batch(c, Vec::new()).await?.is_some())
    }
    async fn set_analytics_sync(
        &self,
        by: Collected<'_>,
        collected_at: Option<&str>,
        error: &str,
    ) -> StoreResult<()> {
        self.run(
            &format!(
                "UPDATE analytics_accounts SET last_sync_at = COALESCE(?5, last_sync_at), \
                 last_error = ?6 WHERE platform = ?1 AND {COLLECTED}"
            ),
            &[
                &collected_by(by)[..],
                &[collected_at.map_or(JsValue::NULL, s), s(error)],
            ]
            .concat(),
        )
        .await
    }
    async fn store_figures(
        &self,
        by: Collected<'_>,
        figures: &Figures,
        day: &str,
        now: &str,
    ) -> StoreResult<bool> {
        // One transaction. Every statement checks that `by` is still the connection.
        let connection = collected_by(by);
        let with = |args: &[JsValue]| [&connection[..], args].concat();
        let mut stmts = Vec::new();
        if !figures.is_empty() {
            // Before the inserts, while it can still tell that these are the first.
            stmts.push(self.stmt(
                &format!(
                    "INSERT OR REPLACE INTO analytics_settings (key, value, updated_at) \
                     SELECT ?5, COALESCE((SELECT value FROM analytics_settings WHERE key = ?5), '') \
                     || ?6, ?7 WHERE {COLLECTED} AND NOT {HAS_FIGURES}"
                ),
                &with(&[
                    s(&setting_key(by.platform, "revision")),
                    s(FIRST_FIGURES),
                    s(now),
                ]),
            )?);
        }
        for (day, values) in figures.daily.iter().filter(|(_, v)| !v.is_empty()) {
            // The rule of `period_cleanup`.
            if let Some((others, period)) = other_period_figures(values)? {
                stmts.push(self.stmt(
                    &format!(
                        "DELETE FROM analytics_daily WHERE platform = ?1 AND {COLLECTED} AND day = ?5 \
                         AND metric IN (SELECT value FROM json_each(?6)) \
                         AND COALESCE((SELECT value FROM analytics_daily \
                             WHERE platform = ?1 AND day = ?5 AND metric = ?7), ?8) <> ?9"
                    ),
                    &with(&[
                        s(day),
                        s(&others),
                        s(metric::PERIOD),
                        f(f64::from(PERIOD_DAYS)),
                        f(period),
                    ]),
                )?);
            }
            stmts.push(self.stmt(
                &format!(
                    "INSERT OR REPLACE INTO analytics_daily \
                     (platform, day, metric, value, source, fetched_at) \
                     SELECT ?1, ?5, json_extract(j.value, '$[0]'), json_extract(j.value, '$[1]'), \
                     'api', ?6 FROM json_each(?7) AS j WHERE {COLLECTED}"
                ),
                &with(&[
                    s(day),
                    s(now),
                    s(&serde_json::to_string(values).map_err(err)?),
                ]),
            )?);
        }
        for chunk in figures.posts.chunks(JSON_ROWS_PER_STATEMENT) {
            stmts.push(self.stmt(
                &format!(
                    "INSERT INTO analytics_posts \
                     (platform, post_id, kind, posted_at, permalink, caption, metrics_json, fetched_at) \
                     SELECT ?1, json_extract(j.value, '$.id'), json_extract(j.value, '$.kind'), \
                     json_extract(j.value, '$.posted_at'), json_extract(j.value, '$.permalink'), \
                     json_extract(j.value, '$.caption'), json(json_extract(j.value, '$.metrics')), ?5 \
                     FROM json_each(?6) AS j WHERE {COLLECTED} \
                     ON CONFLICT (platform, post_id) DO UPDATE SET kind = excluded.kind, \
                     posted_at = excluded.posted_at, permalink = excluded.permalink, \
                     caption = excluded.caption, fetched_at = excluded.fetched_at, \
                     metrics_json = json_patch(metrics_json, excluded.metrics_json)"
                ),
                &with(&[s(now), s(&posts_json(chunk))]),
            )?);
        }
        if !figures.audience.is_empty() {
            let rows = s(&serde_json::to_string(&figures.audience).map_err(err)?);
            stmts.push(self.stmt(
                &format!(
                    "DELETE FROM analytics_audience WHERE platform = ?1 AND {COLLECTED} \
                     AND breakdown IN (SELECT json_extract(value, '$[0]') FROM json_each(?5))"
                ),
                &with(std::slice::from_ref(&rows)),
            )?);
            stmts.push(self.stmt(
                &format!(
                    "INSERT OR REPLACE INTO analytics_audience \
                     (platform, breakdown, bucket, value, day) \
                     SELECT ?1, json_extract(j.value, '$[0]'), json_extract(j.value, '$[1]'), \
                     json_extract(j.value, '$[2]'), ?6 FROM json_each(?5) AS j WHERE {COLLECTED}"
                ),
                &with(&[rows, s(day)]),
            )?);
        }
        // Last: its answer says whether the others wrote.
        stmts.push(self.stmt(
            &format!(
                "UPDATE analytics_accounts SET username = CASE ?5 WHEN '' THEN username ELSE ?5 END \
                 WHERE platform = ?1 AND {COLLECTED} RETURNING platform"
            ),
            &with(&[s(&figures.username)]),
        )?);
        let results = self.db.batch(stmts).await.map_err(err)?;
        let connected: Vec<serde_json::Value> = match results.last() {
            Some(r) => r.results().map_err(err)?,
            None => Vec::new(),
        };
        Ok(!connected.is_empty())
    }
    async fn put_daily(
        &self,
        day: &str,
        values: &[(String, f64)],
        source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>> {
        // One batch, so the period check, the removal and the new figures land together.
        let mut stmts: Vec<D1PreparedStatement> = self
            .period_cleanup(c.platform, day, values)?
            .into_iter()
            .collect();
        let cleanups = stmts.len();
        for (m, v) in values {
            stmts.push(self.stmt(
                "INSERT OR REPLACE INTO analytics_daily (platform, day, metric, value, source, fetched_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                &[s(c.platform.key()), s(day), s(m), f(*v), s(source), s(c.now)],
            )?);
        }
        let Some(results) = self.batch(c, stmts).await? else {
            return Ok(None);
        };
        removed_metrics(&results[..cleanups]).map(Some)
    }
    async fn daily_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<DailyValue>> {
        #[derive(Deserialize)]
        struct Raw {
            day: String,
            metric: String,
            value: f64,
        }
        let rows: Vec<Raw> = self
            .all(
                "SELECT day, metric, value FROM analytics_daily \
                 WHERE platform = ?1 AND day >= ?2 ORDER BY day",
                &[s(platform.key()), s(from)],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| DailyValue {
                day: r.day,
                metric: r.metric,
                value: r.value,
            })
            .collect())
    }
    async fn put_posts(&self, posts: &[PostRow], c: &ConnectionChange<'_>) -> StoreResult<bool> {
        // One statement per chunk, the rows passed as one JSON value, so a large import stays
        // within D1's per-request query limit.
        let stmts = posts
            .chunks(JSON_ROWS_PER_STATEMENT)
            .map(|chunk| {
                self.stmt(
                    "INSERT INTO analytics_posts \
                     (platform, post_id, kind, posted_at, permalink, caption, metrics_json, fetched_at) \
                     SELECT ?1, json_extract(j.value, '$.id'), json_extract(j.value, '$.kind'), \
                     json_extract(j.value, '$.posted_at'), json_extract(j.value, '$.permalink'), \
                     json_extract(j.value, '$.caption'), json(json_extract(j.value, '$.metrics')), ?2 \
                     FROM json_each(?3) AS j WHERE true \
                     ON CONFLICT (platform, post_id) DO UPDATE SET kind = excluded.kind, \
                     posted_at = excluded.posted_at, permalink = excluded.permalink, \
                     caption = excluded.caption, fetched_at = excluded.fetched_at, \
                     metrics_json = json_patch(metrics_json, excluded.metrics_json)",
                    &[s(c.platform.key()), s(c.now), s(&posts_json(chunk))],
                )
            })
            .collect::<StoreResult<Vec<_>>>()?;
        Ok(self.batch(c, stmts).await?.is_some())
    }
    async fn put_daily_rows(
        &self,
        rows: &[(String, String, f64)],
        source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>> {
        // Days that set a period lose their other period figures, as in `put_daily`, in the same
        // batch as the new rows.
        let mut stmts = Vec::new();
        for (day, values) in &by_day(rows) {
            stmts.extend(self.period_cleanup(c.platform, day, values)?);
        }
        let cleanups = stmts.len();
        for chunk in rows.chunks(JSON_ROWS_PER_STATEMENT * 5) {
            let json = serde_json::to_string(chunk).map_err(err)?;
            stmts.push(self.stmt(
                "INSERT OR REPLACE INTO analytics_daily (platform, day, metric, value, source, fetched_at) \
                 SELECT ?1, json_extract(j.value, '$[0]'), json_extract(j.value, '$[1]'), \
                 json_extract(j.value, '$[2]'), ?2, ?3 FROM json_each(?4) AS j",
                &[s(c.platform.key()), s(source), s(c.now), s(&json)],
            )?);
        }
        let Some(results) = self.batch(c, stmts).await? else {
            return Ok(None);
        };
        removed_metrics(&results[..cleanups]).map(Some)
    }
    async fn posts_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<PostRow>> {
        let rows: Vec<RawPost> = self
            .all(
                "SELECT post_id, kind, posted_at, permalink, caption, metrics_json FROM analytics_posts \
                 WHERE platform = ?1 AND posted_at >= ?2 ORDER BY posted_at DESC LIMIT 500",
                &[s(platform.key()), s(from)],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| PostRow {
                post_id: r.post_id,
                kind: r.kind,
                posted_at: r.posted_at,
                permalink: r.permalink,
                caption: r.caption,
                metrics: serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
                    &r.metrics_json,
                )
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(k, v)| Some((k, v.as_f64()?)))
                .collect(),
            })
            .collect())
    }
    async fn audience(&self, platform: Platform) -> StoreResult<Vec<(String, String, f64)>> {
        #[derive(Deserialize)]
        struct Raw {
            breakdown: String,
            bucket: String,
            value: f64,
        }
        let rows: Vec<Raw> = self
            .all(
                "SELECT breakdown, bucket, value FROM analytics_audience WHERE platform = ?1 \
                 ORDER BY breakdown, value DESC",
                &[s(platform.key())],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.breakdown, r.bucket, r.value))
            .collect())
    }
    async fn replace_analytics_setting(
        &self,
        key: &str,
        old: &str,
        new: &str,
        now: &str,
    ) -> StoreResult<bool> {
        let replaced = self
            .stmt(
                "UPDATE analytics_settings SET value = ?1, updated_at = ?2 \
                 WHERE key = ?3 AND value = ?4 RETURNING key",
                &[s(new), s(now), s(key), s(old)],
            )?
            .first::<String>(Some("key"))
            .await
            .map_err(err)?;
        Ok(replaced.is_some())
    }
    async fn analytics_setting(&self, key: &str) -> StoreResult<Option<String>> {
        #[derive(Deserialize)]
        struct Value {
            value: String,
        }
        let row: Option<Value> = self
            .first(
                "SELECT value FROM analytics_settings WHERE key = ?1",
                &[s(key)],
            )
            .await?;
        Ok(row.map(|r| r.value))
    }
    async fn set_analytics_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()> {
        self.run(
            "INSERT INTO analytics_settings (key, value, updated_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            &[s(key), s(value), s(now)],
        )
        .await
    }
    async fn delete_analytics_setting(&self, key: &str) -> StoreResult<()> {
        self.run("DELETE FROM analytics_settings WHERE key = ?1", &[s(key)])
            .await
    }
}
