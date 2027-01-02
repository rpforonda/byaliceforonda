//! Storage the handlers need, as a trait: D1 in the Worker ([`crate::d1`]), memory in tests
//! ([`crate::memory`]). Personal fields arrive here already encrypted (`*_enc`).

use async_trait::async_trait;
use orders::api::{Author, InquiryStatus, OrderStatus, ProofState};
use orders::form::{BallType, BannerSize, Delivery, Occasion, OrderKind, Payment};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// A unique constraint failed (an order number that's already taken).
    Conflict,
    Other(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Conflict => f.write_str("unique constraint failed"),
            StoreError::Other(m) => f.write_str(m),
        }
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

/// The encrypted personal fields of an order, plus the email's keyed hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderPii {
    pub name_enc: String,
    pub email_enc: String,
    pub phone_enc: String,
    pub address_enc: String,
    pub design_enc: String,
    pub admin_notes_enc: String,
    pub email_hmac: String,
    /// The saved prices as encrypted JSON (see `StoredInvoice` in the handlers); "" when none
    /// yet.
    pub invoice_enc: String,
    /// JSON `SignatureRecord`, encrypted; "" when not signed.
    pub signature_enc: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewOrder {
    pub order_number: String,
    pub kind: OrderKind,
    pub status: OrderStatus,
    pub created_at: String,
    pub needed_by: String,
    pub occasion: Occasion,
    pub banner_size: Option<BannerSize>,
    pub ball_type: Option<BallType>,
    pub buy_ball: bool,
    /// 3D print only: the filament type chosen, "" when none was listed.
    pub print_material: String,
    pub print_colors: Vec<String>,
    pub print_size: String,
    pub rush: bool,
    pub delivery: Delivery,
    pub payment: Payment,
    pub photo_permission: Option<bool>,
    pub pii: OrderPii,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderRow {
    pub id: i64,
    pub updated_at: String,
    pub order: NewOrder,
    pub signed_at: Option<String>,
    pub invoice_sent_at: Option<String>,
    /// The [`Store::claim_invoice`] behind `invoice_sent_at`. Means nothing without it.
    pub invoice_attempt: Option<String>,
}

impl OrderRow {
    /// Whether the order's invoice counts as sent, and by this attempt.
    pub fn invoice_sent_by(&self, attempt: &str) -> bool {
        self.invoice_sent_at.is_some() && self.invoice_attempt.as_deref() == Some(attempt)
    }
}

/// Statuses whose order holds its date: the studio makes at most one order a day.
pub const DATE_HOLDING: [OrderStatus; 4] = [
    OrderStatus::Confirmed,
    OrderStatus::InProgress,
    OrderStatus::AwaitingFeedback,
    OrderStatus::Ready,
];

/// Whether two proofs, by content type, show the same thing, so that the newer one takes the
/// other's place: two pictures, two 3D models or two prints.
pub fn same_proof_kind(a: &str, b: &str) -> bool {
    a == b || (a.starts_with("image/") && b.starts_with("image/"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofMeta {
    pub id: i64,
    pub order_id: i64,
    pub created_at: String,
    pub note: String,
    pub state: ProofState,
    pub content_type: String,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub id: i64,
    pub order_id: i64,
    pub created_at: String,
    pub author: Author,
    pub proof_id: Option<i64>,
    pub body_enc: String,
}

/// A collaboration inquiry; every free-text field is encrypted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InquiryPii {
    pub name_enc: String,
    pub email_enc: String,
    pub company_enc: String,
    pub website_enc: String,
    pub budget_enc: String,
    pub timeline_enc: String,
    pub message_enc: String,
    pub admin_notes_enc: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewInquiry {
    pub reference: String,
    pub created_at: String,
    pub status: InquiryStatus,
    pub pii: InquiryPii,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InquiryRow {
    pub id: i64,
    pub updated_at: String,
    pub inquiry: NewInquiry,
}

/// One move of an order from the status it was read with to the next. See [`Store::move_order`].
#[derive(Debug, Clone)]
pub struct StatusMove<'a> {
    pub order_id: i64,
    /// The status the order had when it was read.
    pub from: OrderStatus,
    pub to: OrderStatus,
    /// Only while no other order holds this order's day and the day isn't blocked: the studio
    /// makes at most one order a day.
    pub needs_free_day: bool,
    /// Proofs of this content type lose their data in the same write: the customer's 3D model
    /// files when the move closes the order.
    pub clear_proof_type: Option<&'a str>,
    pub now: &'a str,
}

/// New prices for an order, and what the admin changed with them. See [`Store::save_prices`].
#[derive(Debug, Clone)]
pub struct PriceWrite<'a> {
    /// The order, the status it was read with and the one it gets, often the same.
    pub order: StatusMove<'a>,
    /// New admin notes (encrypted), or `None` to leave them.
    pub admin_notes_enc: Option<&'a str>,
    /// The new prices (encrypted), empty for none.
    pub invoice_enc: &'a str,
    /// The prices and the signed agreement (both encrypted) as read, empty if there were none: the
    /// write only goes through while they're still the ones on the order.
    pub invoice_was: &'a str,
    pub signature_was: &'a str,
    /// The customer signed for another price and has to sign again.
    pub sign_again: Option<SignAgain>,
}

/// Takes an order's signature back, so that the customer signs again. The invoice that went out
/// with it no longer counts as sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignAgain {
    /// The approved proof that waits for the customer again.
    pub proof_id: Option<i64>,
}

/// What one piece of customer feedback writes. See [`Store::apply_feedback`].
#[derive(Debug, Clone)]
pub struct FeedbackWrite<'a> {
    pub order_id: i64,
    pub message: Option<&'a MessageRow>,
    /// The proof and its new state; only while it's still pending and the order is still open
    /// for decisions (not ready, completed or cancelled).
    pub proof: Option<(i64, ProofState)>,
    /// (status the order had when read, status to leave it with; the same one to stay). With it,
    /// nothing is written unless the order still has the status it was read with.
    pub status: Option<(OrderStatus, OrderStatus)>,
    /// The signed agreement (encrypted JSON) that comes with an approval. When it takes the place
    /// of an earlier one, the invoice sent before it no longer counts and a new one goes out.
    pub signature_enc: Option<&'a str>,
    /// The saved prices (encrypted) as read when an approval was checked against them: the
    /// write only goes through if they haven't changed since.
    pub invoice_enc: Option<&'a str>,
    /// Proofs of this content type lose their data in the same write: the customer's 3D model
    /// files when the write closes the order.
    pub clear_proof_type: Option<&'a str>,
    pub now: &'a str,
}

impl FeedbackWrite<'_> {
    /// Order statuses that take no more messages.
    pub const CLOSED: [OrderStatus; 2] = [OrderStatus::Completed, OrderStatus::Cancelled];
    /// Order statuses that take no more proof decisions.
    pub const DECIDED: [OrderStatus; 3] = [
        OrderStatus::Ready,
        OrderStatus::Completed,
        OrderStatus::Cancelled,
    ];
    /// The statuses that block this write.
    pub fn blocking(&self) -> &'static [OrderStatus] {
        if self.proof.is_some() {
            &Self::DECIDED
        } else {
            &Self::CLOSED
        }
    }
}

/// RFC 3339 cut-offs for [`Store::purge`]: rows last changed before them are deleted.
#[derive(Debug, Clone)]
pub struct PurgeBefore {
    pub now: String,
    /// Completed or cancelled orders.
    pub closed_orders: String,
    /// Any order, as a backstop for orders nobody closed.
    pub any_order: String,
    pub inquiries: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PurgeReport {
    pub orders: u32,
    pub inquiries: u32,
    pub tokens: u32,
}

#[async_trait(?Send)]
pub trait Store {
    /// Inserts an order and returns its id; `Err(Conflict)` if the order number is taken.
    async fn insert_order(&self, order: &NewOrder) -> StoreResult<i64>;
    async fn order_by_number(&self, order_number: &str) -> StoreResult<Option<OrderRow>>;
    /// The order a status token belongs to, if the token hasn't expired by `now`.
    async fn order_by_token_hash(
        &self,
        token_hash: &str,
        now: &str,
    ) -> StoreResult<Option<OrderRow>>;
    /// Newest first; all orders when `status` is `None`.
    async fn list_orders(&self, status: Option<OrderStatus>) -> StoreResult<Vec<OrderRow>>;
    /// Moves an order to another status, all together or not at all. Returns `false`, having
    /// written nothing, when the order no longer has the status it was read with, or its day
    /// isn't free and has to be.
    async fn move_order(&self, m: &StatusMove<'_>) -> StoreResult<bool>;
    async fn set_admin_notes(
        &self,
        order_id: i64,
        admin_notes_enc: &str,
        now: &str,
    ) -> StoreResult<()>;
    /// Swaps an order's encrypted fields for `new`, only while they are still exactly `old`
    /// (key rotation). `false`: someone saved the order meanwhile, and nothing changed.
    async fn replace_order_pii(
        &self,
        order_id: i64,
        old: &OrderPii,
        new: &OrderPii,
    ) -> StoreResult<bool>;
    /// Every order whose email has this keyed hash, newest first.
    async fn orders_by_email_hmac(&self, email_hmac: &str) -> StoreResult<Vec<OrderRow>>;
    /// Saves an order's prices with the rest of a [`PriceWrite`], all together or not at all.
    /// `false`, having written nothing, when the prices changed, the customer signed, or the order
    /// moved (or its day was taken), in the meantime.
    async fn save_prices(&self, w: &PriceWrite<'_>) -> StoreResult<bool>;
    /// Records that the invoice goes out now, as `attempt`, a new name each time. Unless `again`,
    /// only the first caller gets `true`; `false` means it already went out, so whoever asked must
    /// not send it. What went out before is kept for [`release_invoice`](Self::release_invoice).
    async fn claim_invoice(
        &self,
        order_id: i64,
        attempt: &str,
        at: &str,
        again: bool,
    ) -> StoreResult<bool>;
    /// Takes back [`claim_invoice`](Self::claim_invoice), because the email of `attempt` failed or
    /// was never queued. An earlier sending of the same agreement that hasn't failed counts again;
    /// without one the invoice counts as not sent. `false` when the order's invoice isn't sent by
    /// `attempt` (any more): what the order shows stays then.
    async fn release_invoice(&self, order_id: i64, attempt: &str) -> StoreResult<bool>;
    /// (needed_by, order number) of orders in [`DATE_HOLDING`] statuses due on or after `from`.
    async fn held_days(&self, from: &str) -> StoreResult<Vec<(String, String)>>;
    /// Days blocked by hand, on or after `from`, sorted.
    async fn blocked_days(&self, from: &str) -> StoreResult<Vec<String>>;
    async fn block_day(&self, day: &str, now: &str) -> StoreResult<()>;
    async fn unblock_day(&self, day: &str) -> StoreResult<()>;
    /// A studio setting saved on the admin page, if any.
    async fn setting(&self, key: &str) -> StoreResult<Option<String>>;
    /// Stores an uploaded gallery image and returns its id.
    async fn insert_gallery_image(
        &self,
        created_at: &str,
        content_type: &str,
        data: &[u8],
    ) -> StoreResult<i64>;
    /// A gallery image's content type and bytes.
    async fn gallery_image(&self, id: i64) -> StoreResult<Option<(String, Vec<u8>)>>;
    async fn gallery_image_ids(&self) -> StoreResult<Vec<i64>>;
    async fn delete_gallery_image(&self, id: i64) -> StoreResult<()>;
    async fn set_setting(&self, key: &str, value: &str, now: &str) -> StoreResult<()>;

    async fn insert_token(
        &self,
        order_id: i64,
        token_hash: &str,
        now: &str,
        expires_at: &str,
    ) -> StoreResult<()>;
    /// Makes every status link of the order stop working.
    async fn revoke_tokens(&self, order_id: i64) -> StoreResult<()>;

    /// Adds a proof, deletes the ones it replaces and moves the order as `m` says, all together or
    /// not at all. It replaces `replaces` and any other of its kind (see [`same_proof_kind`]) that
    /// was uploaded meanwhile, except approved ones. `None`, having written nothing, when
    /// [`Store::move_order`] would refuse the move.
    async fn add_proof(
        &self,
        meta: &ProofMeta,
        data: &[u8],
        replaces: &[i64],
        m: &StatusMove<'_>,
    ) -> StoreResult<Option<i64>>;
    async fn proofs_for_order(&self, order_id: i64) -> StoreResult<Vec<ProofMeta>>;
    async fn proof_meta(&self, proof_id: i64) -> StoreResult<Option<ProofMeta>>;
    async fn proof_data(&self, proof_id: i64) -> StoreResult<Option<Vec<u8>>>;
    /// Every proof, without its image (for key rotation).
    async fn all_proofs(&self) -> StoreResult<Vec<ProofMeta>>;
    /// Deletes one of the order's proofs. Messages about it stay, no longer tied to a proof. When
    /// it was the last one waiting for the customer, an order in Awaiting feedback goes back to
    /// Confirmed. `false`, having written nothing, when the proof is gone or approved.
    async fn remove_proof(&self, order_id: i64, proof_id: i64, now: &str) -> StoreResult<bool>;
    /// Replaces a proof's encrypted note and file (key rotation), only while the stored file is
    /// still `old_len` bytes. `false`: the file was wiped or the proof removed meanwhile, and
    /// nothing changed.
    async fn replace_proof_crypto(
        &self,
        proof_id: i64,
        old_len: usize,
        note_enc: &str,
        data_enc: &[u8],
    ) -> StoreResult<bool>;

    /// A customer's feedback, written all together or not at all. Returns `false`, having
    /// written nothing, when the order moved or closed or the proof was decided in the meantime.
    async fn apply_feedback(&self, w: &FeedbackWrite<'_>) -> StoreResult<bool>;

    async fn insert_message(&self, msg: &MessageRow) -> StoreResult<i64>;
    async fn messages_for_order(&self, order_id: i64) -> StoreResult<Vec<MessageRow>>;
    async fn all_messages(&self) -> StoreResult<Vec<MessageRow>>;
    async fn set_message_body(&self, message_id: i64, body_enc: &str) -> StoreResult<()>;

    /// Inserts an inquiry and returns its id; `Err(Conflict)` if the reference is taken.
    async fn insert_inquiry(&self, inquiry: &NewInquiry) -> StoreResult<i64>;
    async fn inquiry_by_reference(&self, reference: &str) -> StoreResult<Option<InquiryRow>>;
    /// Newest first; all inquiries when `status` is `None`.
    async fn list_inquiries(&self, status: Option<InquiryStatus>) -> StoreResult<Vec<InquiryRow>>;
    async fn set_inquiry_status(
        &self,
        id: i64,
        status: InquiryStatus,
        now: &str,
    ) -> StoreResult<()>;
    async fn set_inquiry_admin_notes(
        &self,
        id: i64,
        admin_notes_enc: &str,
        now: &str,
    ) -> StoreResult<()>;
    /// [`Store::replace_order_pii`] for an inquiry.
    async fn replace_inquiry_pii(
        &self,
        id: i64,
        old: &InquiryPii,
        new: &InquiryPii,
    ) -> StoreResult<bool>;

    /// Deletes an order with its proofs, messages and status links.
    async fn delete_order(&self, order_id: i64) -> StoreResult<()>;
    async fn delete_inquiry(&self, id: i64) -> StoreResult<()>;
    /// Retention: deletes what [`PurgeBefore`] says is past its time, and expired status links.
    async fn purge(&self, before: &PurgeBefore) -> StoreResult<PurgeReport>;

    /// Adds one hit to the fixed window and returns the count including this hit.
    async fn rate_limit_hit(&self, key: &str, window_start: i64) -> StoreResult<u32>;
    /// Deletes windows that started before `before`.
    async fn rate_limit_prune(&self, before: i64) -> StoreResult<()>;
}

/// Enum ↔ the string stored in a TEXT column (its serde name, e.g. "awaiting_feedback", "XL").
pub fn enum_str<T: serde::Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

pub fn parse_enum<T: serde::de::DeserializeOwned>(s: &str) -> StoreResult<T> {
    serde_json::from_value(serde_json::Value::String(s.to_string()))
        .map_err(|_| StoreError::Other(format!("unexpected stored value {s:?}")))
}
