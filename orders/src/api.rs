//! JSON shapes for the Worker's endpoints. The site's pages and the Worker share these, so a
//! field can't be renamed on one side only.
//!
//! Public (Turnstile-protected, rate-limited):
//! - `POST /api/orders` [`crate::form::OrderRequest`] → 201 [`OrderCreated`] | 400 [`ApiError`] with `fields`
//! - `POST /api/orders/status` [`StatusRequest`] → 200 [`OrderStatusView`] | 404
//! - `POST /api/orders/lookup` [`LookupRequest`] → 200 [`LookupResponse`] (the same answer
//!   whether or not anything matched; a match gets a fresh link by email)
//! - `POST /api/orders/feedback` [`FeedbackRequest`] → 200 [`OrderStatusView`]
//! - `GET  /api/orders/proofs/{proof_id}` with header `x-order-token` → image bytes
//! - `GET  /api/config` → [`PublicConfig`]
//!
//! Admin (behind Cloudflare Access; the Worker checks the Access JWT on every call):
//! - `GET   /api/admin/orders?status=` → `Vec<`[`AdminOrderSummary`]`>`
//! - `GET   /api/admin/orders/{number}` → [`AdminOrderDetail`]
//! - `PATCH /api/admin/orders/{number}` [`AdminUpdate`] → [`AdminOrderDetail`]
//! - `POST  /api/admin/orders/{number}/messages` [`AdminMessage`] → [`AdminOrderDetail`]
//! - `POST  /api/admin/orders/{number}/proofs` [`AdminProofUpload`] (the image base64 in JSON,
//!   at most [`crate::MAX_PROOF_BYTES`] decoded; note and image are stored encrypted) → [`AdminOrderDetail`]
//! - `POST  /api/admin/orders/{number}/revoke-links` → [`AdminOrderDetail`] (every status link stops working)
//! - `DELETE /api/admin/orders/{number}` → 204 (the order, its proofs, messages and links)
//! - `GET   /api/admin/proofs/{proof_id}` → image bytes
//! - `POST  /api/admin/rotate-keys` → [`RotateReport`] (re-encrypts at most a batch of rows per
//!   call; the JSON also has an `inquiries` count. Call again until every count is 0.)
//!
//! Collaboration inquiries (companies asking about social media content):
//! - `POST  /api/inquiries` [`InquiryRequest`] → 201 [`InquiryCreated`] | 400 [`ApiError`] with `fields`
//!   (Turnstile-protected, rate-limited)
//! - `GET   /api/admin/inquiries?status=` → `Vec<`[`AdminInquirySummary`]`>`
//! - `GET   /api/admin/inquiries/{reference}` → [`AdminInquiryDetail`]
//! - `PATCH /api/admin/inquiries/{reference}` [`AdminInquiryUpdate`] → [`AdminInquiryDetail`]
//! - `DELETE /api/admin/inquiries/{reference}` → 204
//!
//! A daily cron deletes closed orders, stale orders, old inquiries and expired links (see the
//! retention constants in the Worker's handlers).

use serde::{Deserialize, Serialize};

use crate::form::{BallType, BannerSize, Delivery, FieldError, Occasion, OrderKind, Payment};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Request received; nothing is reserved yet.
    Received,
    /// Accepted; the date is reserved.
    Confirmed,
    InProgress,
    /// A proof is waiting for the customer's feedback.
    AwaitingFeedback,
    /// Ready for pick-up or delivery.
    Ready,
    Completed,
    /// Declined or cancelled.
    Cancelled,
}

impl OrderStatus {
    pub const ALL: [OrderStatus; 7] = [
        OrderStatus::Received,
        OrderStatus::Confirmed,
        OrderStatus::InProgress,
        OrderStatus::AwaitingFeedback,
        OrderStatus::Ready,
        OrderStatus::Completed,
        OrderStatus::Cancelled,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            OrderStatus::Received => "received",
            OrderStatus::Confirmed => "confirmed",
            OrderStatus::InProgress => "in_progress",
            OrderStatus::AwaitingFeedback => "awaiting_feedback",
            OrderStatus::Ready => "ready",
            OrderStatus::Completed => "completed",
            OrderStatus::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
    /// What the customer reads on the status page.
    pub fn label(self) -> &'static str {
        match self {
            OrderStatus::Received => "Request received. We'll confirm your date soon.",
            OrderStatus::Confirmed => "Confirmed. Your date is reserved.",
            OrderStatus::InProgress => "In progress",
            OrderStatus::AwaitingFeedback => "A proof is ready for your feedback",
            OrderStatus::Ready => "Ready for pick-up or delivery",
            OrderStatus::Completed => "Completed",
            OrderStatus::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofState {
    Pending,
    Approved,
    ChangesRequested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    Customer,
    Studio,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicConfig {
    pub turnstile_site_key: String,
    pub max_3d_print_colors: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderCreated {
    /// e.g. "HH-7K3M9Q2D"
    pub order_number: String,
    /// Secret for the status page, shown once: `/hoksi-haus/order-status#t={status_token}`.
    /// Only its hash is stored.
    pub status_token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusRequest {
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupRequest {
    pub order_number: String,
    pub email: String,
    pub turnstile_token: String,
}

/// Always the same answer: if the order number and email matched, a fresh status link went to
/// the email on the order (and older links stopped working).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupResponse {
    pub emailed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackRequest {
    pub token: String,
    /// The proof this is about, if any.
    pub proof_id: Option<i64>,
    /// true: approve the proof; false: ask for changes / leave a comment.
    pub approve: bool,
    pub message: String,
    pub turnstile_token: String,
}

/// Longest feedback or studio message, in characters.
pub const MAX_MESSAGE_CHARS: usize = 2000;

/// What the customer sees: no name, email, phone or address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderStatusView {
    pub order_number: String,
    pub kind: OrderKind,
    pub status: OrderStatus,
    pub status_label: String,
    pub created_at: String,
    pub needed_by: String,
    pub banner_size: Option<BannerSize>,
    pub ball_type: Option<BallType>,
    pub print_colors: Vec<String>,
    pub rush: bool,
    pub proofs: Vec<ProofView>,
    pub messages: Vec<MessageView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofView {
    pub id: i64,
    pub created_at: String,
    pub note: String,
    pub state: ProofState,
    pub content_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageView {
    pub id: i64,
    pub created_at: String,
    pub author: Author,
    pub proof_id: Option<i64>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminOrderSummary {
    pub order_number: String,
    pub kind: OrderKind,
    pub status: OrderStatus,
    pub created_at: String,
    pub needed_by: String,
    pub name: String,
    pub rush: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdminOrderDetail {
    pub view: OrderStatusView,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    pub design: String,
    pub occasion: Occasion,
    pub buy_ball: bool,
    pub print_size: String,
    pub delivery: Delivery,
    pub payment: Payment,
    pub admin_notes: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUpdate {
    pub status: Option<OrderStatus>,
    pub admin_notes: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminMessage {
    pub body: String,
}

/// A proof image from the admin page. `data` is standard base64.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdminProofUpload {
    pub note: String,
    pub content_type: String,
    pub data: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RotateReport {
    pub orders: u32,
    pub messages: u32,
    pub proofs: u32,
    pub inquiries: u32,
    /// False while rows under the previous key remain: call again.
    pub done: bool,
}

// ---- Collaboration inquiries -------------------------------------------------------------

/// A company's media/brand collaboration inquiry. Everything personal is encrypted by the Worker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InquiryRequest {
    pub name: String,
    pub email: String,
    pub company: String,
    /// The company's website (optional).
    pub website: String,
    /// Optional free text.
    pub budget: String,
    /// Optional free text.
    pub timeline: String,
    pub message: String,
    /// Hidden field real visitors never fill in; bots do. (`website` is the company's site here.)
    #[serde(rename = "hp")]
    pub honeypot: String,
    /// Cloudflare Turnstile response token.
    pub turnstile_token: String,
}

/// Longest inquiry message, in characters.
pub const MAX_INQUIRY_MESSAGE_CHARS: usize = 4000;
const MAX_INQUIRY_SHORT: usize = 200;

impl InquiryRequest {
    /// Every problem at once, keyed by field (empty when the inquiry is fine).
    pub fn validate(&self) -> Vec<FieldError> {
        let mut e = Vec::new();
        let mut push = |field: &str, message: String| {
            e.push(FieldError {
                field: field.into(),
                message,
            })
        };
        for (field, value, what) in [
            ("name", &self.name, "your name"),
            ("company", &self.company, "your company or brand"),
        ] {
            if value.trim().is_empty() {
                push(field, format!("Please enter {what}."));
            } else if value.chars().count() > MAX_INQUIRY_SHORT {
                push(
                    field,
                    format!("Please keep this under {MAX_INQUIRY_SHORT} characters."),
                );
            }
        }
        if self.email.trim().is_empty() {
            push("email", "Please enter your email address.".into());
        } else if !crate::form::looks_like_email(&self.email) {
            push("email", "Please check your email address.".into());
        }
        for (field, value) in [
            ("website", &self.website),
            ("budget", &self.budget),
            ("timeline", &self.timeline),
        ] {
            if value.chars().count() > MAX_INQUIRY_SHORT {
                push(
                    field,
                    format!("Please keep this under {MAX_INQUIRY_SHORT} characters."),
                );
            }
        }
        if self.message.trim().is_empty() {
            push("message", "Please tell us about the collaboration.".into());
        } else if self.message.chars().count() > MAX_INQUIRY_MESSAGE_CHARS {
            push(
                "message",
                format!("Please keep this under {MAX_INQUIRY_MESSAGE_CHARS} characters."),
            );
        }
        e
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InquiryCreated {
    /// e.g. "IQ-7K3M9Q2D"
    pub reference: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InquiryStatus {
    New,
    Replied,
    Archived,
}

impl InquiryStatus {
    pub const ALL: [InquiryStatus; 3] = [
        InquiryStatus::New,
        InquiryStatus::Replied,
        InquiryStatus::Archived,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            InquiryStatus::New => "new",
            InquiryStatus::Replied => "replied",
            InquiryStatus::Archived => "archived",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminInquirySummary {
    pub reference: String,
    pub created_at: String,
    pub company: String,
    pub name: String,
    pub status: InquiryStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminInquiryDetail {
    pub reference: String,
    pub created_at: String,
    pub company: String,
    pub name: String,
    pub status: InquiryStatus,
    pub email: String,
    pub website: String,
    pub budget: String,
    pub timeline: String,
    pub message: String,
    pub admin_notes: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminInquiryUpdate {
    pub status: Option<InquiryStatus>,
    pub admin_notes: Option<String>,
}

#[cfg(test)]
mod inquiry_tests {
    use super::*;

    #[test]
    fn inquiry_validation() {
        let ok = InquiryRequest {
            name: "Sam".into(),
            email: "sam@brand.example".into(),
            company: "Brand".into(),
            message: "A reel about our new toy".into(),
            ..Default::default()
        };
        assert!(ok.validate().is_empty());
        let fields: Vec<String> = InquiryRequest::default()
            .validate()
            .into_iter()
            .map(|f| f.field)
            .collect();
        assert_eq!(fields, ["name", "company", "email", "message"]);
        let long = InquiryRequest {
            budget: "x".repeat(201),
            ..ok.clone()
        };
        assert_eq!(long.validate()[0].field, "budget");
        let json = serde_json::to_value(InquiryRequest {
            honeypot: "bot".into(),
            ..ok
        })
        .unwrap();
        assert_eq!(json["hp"], "bot");
        assert_eq!(
            InquiryStatus::parse("replied"),
            Some(InquiryStatus::Replied)
        );
    }
}
