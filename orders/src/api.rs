//! JSON shapes for the Worker's endpoints. The site's pages and the Worker share these, so a
//! field can't be renamed on one side only.
//!
//! Public (every post is rate-limited; orders, inquiries, lookup, feedback and cancel also need a
//! Turnstile token, while status and proof fetches are authorized by the status link's token):
//! - `POST /api/orders` [`crate::form::OrderRequest`] → 201 [`OrderCreated`] | 400 [`ApiError`] with `fields`
//! - `POST /api/orders/status` [`StatusRequest`] → 200 [`OrderStatusView`] | 404
//! - `POST /api/orders/lookup` [`LookupRequest`] → 200 [`LookupResponse`] (the same answer
//!   whether or not anything matched; a match gets an additional link by email)
//! - `POST /api/orders/feedback` [`FeedbackRequest`] → 200 [`OrderStatusView`]
//! - `POST /api/orders/cancel` [`CancelRequest`] → 200 [`OrderStatusView`] (within the
//!   cancellation period)
//! - `GET  /api/orders/proofs/{proof_id}` with header `x-order-token` → the proof's data
//! - `GET  /api/config` → [`PublicConfig`]
//! - `GET  /api/availability` → [`Availability`] (days from today on that take no new orders)
//! - `GET  /api/prices` → [`PriceList`] (without the admin-only fields)
//! - `GET  /api/filaments` → [`crate::filament::FilamentList`] (only what's in stock)
//! - `GET  /api/gallery` → `Vec<`[`GalleryPhoto`]`>`, or `null` until the admin page saves one;
//!   `GET /api/gallery/{id}` → an uploaded photo's bytes
//! - `GET  /api/stats` → [`crate::analytics::PublicStats`] (see [`crate::analytics`])
//!
//! Admin (behind Cloudflare Access; the Worker checks the Access JWT on every call):
//! - `GET   /api/admin/orders?status=` → `Vec<`[`AdminOrderSummary`]`>`
//! - `GET   /api/admin/orders/{number}` → [`AdminOrderDetail`]
//! - `PATCH /api/admin/orders/{number}` [`AdminUpdate`] → [`AdminOrderDetail`]
//! - `POST  /api/admin/orders/{number}/messages` [`AdminMessage`] → [`AdminOrderDetail`]
//! - `POST  /api/admin/orders/{number}/proofs` [`AdminProofUpload`] → [`AdminOrderDetail`]: a
//!   photo (JPEG, PNG or WebP), a 3D model ([`crate::MODEL_PROOF_TYPE`]) or a print's details
//!   ([`crate::PRINT_PROOF_TYPE`], [`PrintProof`] as JSON), base64 in JSON, at most
//!   [`crate::MAX_PROOF_BYTES`] decoded; note and data are stored encrypted. 3D print orders take
//!   only models and prints, other orders only photos.
//! - `DELETE /api/admin/orders/{number}/proofs/{proof_id}` → [`AdminOrderDetail`] (not an
//!   approved proof)
//! - `POST  /api/admin/orders/{number}/revoke-links` → [`AdminOrderDetail`] (every status link stops working)
//! - `DELETE /api/admin/orders/{number}` → 204 (the order, its proofs, messages and links)
//! - `GET   /api/admin/proofs/{proof_id}` → the proof's data
//! - `POST  /api/admin/orders/{number}/invoice` → [`AdminOrderDetail`] (emails the invoice PDF now)
//! - `GET   /api/admin/blocked-days` → `Vec<String>` (YYYY-MM-DD, from today on)
//! - `PUT   /api/admin/blocked-days/{day}` / `DELETE /api/admin/blocked-days/{day}` → `Vec<String>`
//! - `GET   /api/admin/prices` / `PUT /api/admin/prices` [`PriceList`] → [`PriceList`]
//! - `GET   /api/admin/filaments` / `PUT /api/admin/filaments` [`crate::filament::FilamentList`]
//!   → [`crate::filament::FilamentList`]
//! - `PUT   /api/admin/gallery` `Vec<`[`GalleryPhoto`]`>` → `Vec<`[`GalleryPhoto`]`>`
//! - `POST  /api/admin/gallery/images` [`GalleryUpload`] → [`GalleryImageCreated`]
//! - `POST  /api/admin/rotate-keys` → [`RotateReport`] (re-encrypts at most a batch of rows per
//!   call; the JSON also has an `inquiries` count. Call again until `done`.)
//! - `/api/admin/analytics/...`: see [`crate::analytics`]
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
//! retention constants in [`crate`]), then collects the day's analytics snapshot.

use serde::{Deserialize, Serialize};

use crate::form::{
    BallType, BannerSize, Delivery, FieldError, Occasion, OrderKind, Payment, PrintTier,
};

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
    /// Optional: empty means every open order under this email.
    pub order_number: String,
    pub email: String,
    pub turnstile_token: String,
}

/// Always the same answer: if the email (and the order number, when given) matched, additional
/// status links went to the email on the order. Existing links remain valid until expiry or an
/// administrator revokes them.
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
    /// Required to approve a proof: the customer signs the sales agreement.
    #[serde(default)]
    pub signature: Option<SignatureInput>,
    pub turnstile_token: String,
}

/// The customer cancels their order within the cancellation period.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelRequest {
    pub token: String,
    pub turnstile_token: String,
}

/// Signature pad size: points are in this coordinate space, origin top left.
pub const SIGNATURE_WIDTH: u16 = 600;
pub const SIGNATURE_HEIGHT: u16 = 200;
/// Most points in one signature, all strokes together.
pub const MAX_SIGNATURE_POINTS: usize = 4000;
pub const MAX_SIGNATURE_STROKES: usize = 200;
pub const MAX_SIGNATURE_NAME_CHARS: usize = 100;

/// How the customer signed: drew on the pad, or typed their name (shown in a script font).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureMode {
    #[default]
    Drawn,
    Typed,
}

/// A signature plus the signer's printed name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignatureInput {
    pub mode: SignatureMode,
    pub name: String,
    /// Drawn only: each stroke is a list of [x, y] points inside the signature pad.
    pub strokes: Vec<Vec<[u16; 2]>>,
}

impl SignatureInput {
    /// Field errors keyed "signature_name" and "signature".
    pub fn validate(&self) -> Vec<FieldError> {
        let mut e = Vec::new();
        let name = self.name.trim();
        if name.is_empty() {
            e.push(FieldError::new(
                "signature_name",
                "Please type your full name.",
            ));
        } else if name.chars().count() > MAX_SIGNATURE_NAME_CHARS {
            e.push(FieldError::new(
                "signature_name",
                "Please keep your name under 100 characters.",
            ));
        }
        if self.mode == SignatureMode::Typed {
            if !self.strokes.is_empty() {
                e.push(FieldError::new("signature", "Please choose draw or type."));
            }
            return e;
        }
        let points: usize = self.strokes.iter().map(Vec::len).sum();
        let in_pad = self
            .strokes
            .iter()
            .flatten()
            .all(|[x, y]| *x <= SIGNATURE_WIDTH && *y <= SIGNATURE_HEIGHT);
        if points < 2 {
            e.push(FieldError::new("signature", "Please sign in the box."));
        } else if points > MAX_SIGNATURE_POINTS
            || self.strokes.len() > MAX_SIGNATURE_STROKES
            || !in_pad
        {
            e.push(FieldError::new(
                "signature",
                "That signature is too detailed. Please clear it and sign again.",
            ));
        }
        e
    }
}

/// A signature as stored with the order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignatureRecord {
    pub mode: SignatureMode,
    pub name: String,
    pub strokes: Vec<Vec<[u16; 2]>>,
    /// RFC 3339 UTC.
    pub signed_at: String,
    /// The proof that was approved with it.
    pub proof_id: Option<i64>,
}

/// One line on the invoice. Prices in euro cents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InvoiceItem {
    pub description: String,
    pub quantity: u32,
    pub unit_price_cents: i64,
}

pub const MAX_INVOICE_ITEMS: usize = 20;
pub const MAX_INVOICE_DESCRIPTION_CHARS: usize = 120;

impl InvoiceItem {
    pub fn total_cents(&self) -> i64 {
        self.unit_price_cents.saturating_mul(self.quantity as i64)
    }
}

/// Whether saving `new` prices over the `saved` ones undoes a signature: the customer signed for
/// a price, so another total has to be signed again. The first prices on an order that was signed
/// without any don't count, and neither does rewording a line.
pub fn price_needs_new_signature(saved: &[InvoiceItem], new: &[InvoiceItem]) -> bool {
    let total = |items: &[InvoiceItem]| -> i64 {
        items
            .iter()
            .fold(0, |sum, i| sum.saturating_add(i.total_cents()))
    };
    !saved.is_empty() && (new.is_empty() || total(saved) != total(new))
}

/// "20,00 €"
pub fn fmt_euro(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.unsigned_abs();
    let euros = (c / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in euros.chars().enumerate() {
        if i > 0 && (euros.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{sign}{grouped},{:02} €", c % 100)
}

/// Parses "20", "20,5", "20.50", "1.234,50" or "20 €" into cents.
pub fn parse_euro(s: &str) -> Option<i64> {
    let t: String = s
        .trim()
        .trim_end_matches('€')
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if t.is_empty() || t.starts_with('-') {
        return None;
    }
    // The last separator followed by 1-2 digits is the decimal point; others group thousands.
    let (whole, frac) = match t.rfind([',', '.']) {
        Some(i) if t.len() - i - 1 <= 2 && t.len() - i > 1 => (&t[..i], &t[i + 1..]),
        Some(i) if t.len() - i - 1 == 3 => (t.as_str(), ""),
        Some(_) => return None,
        None => (t.as_str(), ""),
    };
    // The decimal mark can't also group thousands ("2,345,6").
    if !frac.is_empty() && whole.contains(&t[whole.len()..whole.len() + 1]) {
        return None;
    }
    // Thousands groups after the first must be exactly three digits.
    let groups: Vec<&str> = whole.split([',', '.']).collect();
    if groups.len() > 1
        && (groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3))
    {
        return None;
    }
    let whole: String = groups.concat();
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let w: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let f: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse().ok()?,
    };
    w.checked_mul(100)?
        .checked_add(f)
        .filter(|v| *v <= 100_000_000)
}

/// Problems with an admin's invoice lines, as one message each.
pub fn validate_invoice_items(items: &[InvoiceItem]) -> Vec<String> {
    let mut e = Vec::new();
    if items.len() > MAX_INVOICE_ITEMS {
        e.push(format!("At most {MAX_INVOICE_ITEMS} lines."));
    }
    for (i, it) in items.iter().enumerate() {
        let n = i + 1;
        let d = it.description.trim();
        if d.is_empty() {
            e.push(format!("Line {n}: please describe the item."));
        } else if d.chars().count() > MAX_INVOICE_DESCRIPTION_CHARS {
            e.push(format!(
                "Line {n}: keep the description under {MAX_INVOICE_DESCRIPTION_CHARS} characters."
            ));
        }
        if it.quantity == 0 || it.quantity > 999 {
            e.push(format!("Line {n}: quantity must be 1 to 999."));
        }
        if it.unit_price_cents < 0 || it.unit_price_cents > 10_000_000 {
            e.push(format!("Line {n}: check the price."));
        }
    }
    e
}

/// The studio's price list, set on the admin page. Prices in euro cents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PriceList {
    /// Banner prices in [`BannerSize::ALL`] order (XS, S, M, L, XL).
    pub banner_cents: [i64; 5],
    pub rush_fee_cents: i64,
    /// "Detailed characters or borders" add-on, from and to.
    pub detail_from_cents: i64,
    pub detail_to_cents: i64,
    /// Painted balls "from" this price; `None`: confirmed by email after the request.
    pub ball_from_cents: Option<i64>,
    /// 3D-printed ornaments "from" this price; `None`: confirmed by email after the request.
    pub ornament_from_cents: Option<i64>,
    /// Design fees for custom 3D prints, small, medium and large ([`PrintTier::CUSTOM`]).
    pub design_fee_cents: [i64; 3],
    /// Smallest 3D print order.
    pub print_minimum_cents: i64,
    /// What a print costs to make; `None` until saved on the admin page ([`PrintRates::default`]).
    /// Admin only: [`PriceList::public`] leaves it out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_rates: Option<PrintRates>,
}

impl Default for PriceList {
    /// The prices before anything was saved on the admin page.
    fn default() -> Self {
        PriceList {
            banner_cents: [1500, 2000, 3000, 5000, 6000],
            rush_fee_cents: 1500,
            detail_from_cents: 1000,
            detail_to_cents: 2000,
            ball_from_cents: None,
            ornament_from_cents: None,
            design_fee_cents: [2000, 5000, 9000],
            print_minimum_cents: 1500,
            print_rates: None,
        }
    }
}

/// What a custom 3D print costs to make, for pricing it from PrusaSlicer's filament weight and
/// print time: (material + machine time) with allowances for waste and failed prints, plus
/// hands-on time, then the markup. Euro cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintRates {
    pub filament_cents_per_kg: i64,
    pub machine_cents_per_hour: i64,
    pub hands_on_cents_per_hour: i64,
    /// Added on top of the cost: 30 means × 1.3.
    pub markup_percent: i64,
}

impl Default for PrintRates {
    /// Prusament PETG at €30.85/kg, €1 per machine hour, €20 per hands-on hour, × 1.3.
    fn default() -> Self {
        PrintRates {
            filament_cents_per_kg: 3085,
            machine_cents_per_hour: 100,
            hands_on_cents_per_hour: 2000,
            markup_percent: 30,
        }
    }
}

/// Extra filament for purge and supports beyond what the slicer counts, in percent.
pub const PRINT_WASTE_PERCENT: f64 = 10.0;
/// Allowance for failed prints: the cost is divided by (1 − this / 100).
pub const PRINT_FAILURE_PERCENT: f64 = 10.0;
pub const MAX_MARKUP_PERCENT: i64 = 500;
/// Most hands-on time for one print (design is the design fee, not this).
pub const MAX_HANDS_ON_MINUTES: u32 = 600;
/// Suggested hands-on time: preparing, colour change, cleaning up and packing.
pub const DEFAULT_HANDS_ON_MINUTES: u32 = 15;

impl PrintRates {
    pub fn validate(&self) -> Vec<String> {
        let mut e = Vec::new();
        let ok = |c: i64| (0..=MAX_LIST_PRICE_CENTS).contains(&c);
        if !ok(self.filament_cents_per_kg) {
            e.push("Filament per kg: check the price.".into());
        }
        if !ok(self.machine_cents_per_hour) {
            e.push("Printer per hour: check the price.".into());
        }
        if !ok(self.hands_on_cents_per_hour) {
            e.push("Hands-on time per hour: check the price.".into());
        }
        if !(0..=MAX_MARKUP_PERCENT).contains(&self.markup_percent) {
            e.push(format!(
                "Markup: use a whole number from 0 to {MAX_MARKUP_PERCENT} percent."
            ));
        }
        e
    }

    /// The print's price before any design fee, rounded to the cent. `grams` and the time
    /// come from the slicer; negative or non-finite grams count as 0.
    pub fn print_price_cents(&self, grams: f64, seconds: u64, hands_on_minutes: u32) -> i64 {
        let grams = if grams.is_finite() {
            grams.max(0.0)
        } else {
            0.0
        };
        let material =
            grams * (1.0 + PRINT_WASTE_PERCENT / 100.0) * self.filament_cents_per_kg as f64
                / 1000.0;
        let machine = seconds as f64 / 3600.0 * self.machine_cents_per_hour as f64;
        let hands_on = f64::from(hands_on_minutes.min(MAX_HANDS_ON_MINUTES)) / 60.0
            * self.hands_on_cents_per_hour as f64;
        let cost = (material + machine) / (1.0 - PRINT_FAILURE_PERCENT / 100.0) + hands_on;
        // `as` saturates, so an absurd slicer value can't wrap around.
        (cost * (100 + self.markup_percent) as f64 / 100.0).round() as i64
    }
}

/// "4 h 5 min", or "40 min" under an hour.
pub fn fmt_print_time(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Highest price the admin can set for one item: €10,000.
pub const MAX_LIST_PRICE_CENTS: i64 = 1_000_000;

impl PriceList {
    pub fn banner(&self, size: BannerSize) -> i64 {
        let i = BannerSize::ALL.iter().position(|s| *s == size).unwrap_or(0);
        self.banner_cents[i]
    }

    /// Lowest and highest banner price.
    pub fn banner_range(&self) -> (i64, i64) {
        let min = self.banner_cents.iter().copied().min().unwrap_or(0);
        let max = self.banner_cents.iter().copied().max().unwrap_or(0);
        (min, max)
    }

    /// "+€10–20", or "+€15" when both ends are the same.
    pub fn detail_label(&self) -> String {
        if self.detail_from_cents == self.detail_to_cents {
            format!("+{}", price_label(self.detail_from_cents))
        } else {
            format!(
                "+{}–{}",
                price_label(self.detail_from_cents),
                price_label(self.detail_to_cents).trim_start_matches('€')
            )
        }
    }

    pub fn validate(&self) -> Vec<String> {
        let mut e = Vec::new();
        let ok = |c: i64| (0..=MAX_LIST_PRICE_CENTS).contains(&c);
        for (size, c) in BannerSize::ALL.iter().zip(self.banner_cents) {
            if !ok(c) {
                e.push(format!("Banner {}: check the price.", size.code()));
            }
        }
        if !ok(self.rush_fee_cents) {
            e.push("Rush fee: check the price.".into());
        }
        if !ok(self.detail_from_cents) || !ok(self.detail_to_cents) {
            e.push("Detailed characters or borders: check the prices.".into());
        } else if self.detail_from_cents > self.detail_to_cents {
            e.push("Detailed characters or borders: the first price must not be higher than the second.".into());
        }
        if !self.ball_from_cents.is_none_or(ok) {
            e.push("Painted balls: check the price.".into());
        }
        if !self.ornament_from_cents.is_none_or(ok) {
            e.push("Ornaments: check the price.".into());
        }
        for (t, c) in PrintTier::CUSTOM.iter().zip(self.design_fee_cents) {
            if !ok(c) {
                e.push(format!(
                    "Design fee, {}: check the price.",
                    t.label().to_lowercase()
                ));
            }
        }
        if !ok(self.print_minimum_cents) {
            e.push("3D print minimum order: check the price.".into());
        }
        if let Some(r) = self.print_rates {
            e.extend(r.validate());
        }
        e
    }

    /// The print rates, or the defaults if none were saved.
    pub fn rates(&self) -> PrintRates {
        self.print_rates.unwrap_or_default()
    }

    /// The list without the admin-only print rates, for the public site.
    pub fn public(mut self) -> Self {
        self.print_rates = None;
        self
    }

    /// Invoice lines for a 3D print from its sliced file: the print, then the tier's design
    /// fee (not for ornaments, reorders or an order without a size). The print line is raised
    /// so the two together reach the minimum order.
    pub fn print_quote(
        &self,
        tier: Option<PrintTier>,
        grams: f64,
        seconds: u64,
        hands_on_minutes: u32,
        reorder: bool,
    ) -> Vec<InvoiceItem> {
        let print = self
            .rates()
            .print_price_cents(grams, seconds, hands_on_minutes);
        let fee_index = tier
            .filter(|_| !reorder)
            .and_then(|t| PrintTier::CUSTOM.iter().position(|c| *c == t));
        let fee = fee_index.map_or(0, |i| self.design_fee_cents[i]);
        let what = match tier {
            Some(PrintTier::Ornament) => "3D printed ornament".to_owned(),
            Some(t) => format!("3D print, {}", t.size_word()),
            None => "3D print".to_owned(),
        };
        let shown_grams = if grams.is_finite() {
            grams.max(0.0)
        } else {
            0.0
        };
        let mut v = vec![InvoiceItem {
            description: format!("{what} ({shown_grams:.0} g, {})", fmt_print_time(seconds)),
            quantity: 1,
            unit_price_cents: print.max(self.print_minimum_cents - fee),
        }];
        if let (Some(i), Some(t)) = (fee_index, tier) {
            v.push(InvoiceItem {
                description: format!("Design fee, {}", t.size_word()),
                quantity: 1,
                unit_price_cents: self.design_fee_cents[i],
            });
        }
        v
    }

    /// Invoice lines for an order, from this list: the banner and, for rush orders, the fee.
    /// The admin adds the rest (details, delivery) by hand.
    pub fn suggested_items(
        &self,
        kind: OrderKind,
        size: Option<BannerSize>,
        rush: bool,
    ) -> Vec<InvoiceItem> {
        let mut v = Vec::new();
        if let (OrderKind::Banner, Some(size)) = (kind, size) {
            v.push(InvoiceItem {
                description: format!(
                    "Hand-painted banner, size {} ({})",
                    size.code(),
                    size.dimensions()
                ),
                quantity: 1,
                unit_price_cents: self.banner(size),
            });
        }
        if rush {
            v.push(InvoiceItem {
                description: "Rush order".into(),
                quantity: 1,
                unit_price_cents: self.rush_fee_cents,
            });
        }
        v
    }
}

/// One work photo in the Hoksi Haus gallery, as `/api/gallery` lists it. `src` is either a
/// photo that ships with the site (`/assets/hoksi/gallery/...`) or one uploaded on the admin
/// page (`/api/gallery/{id}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryPhoto {
    pub src: String,
    /// Not shown; labels the photo's button and full-size view for screen readers.
    pub title: String,
    /// What the photo shows, for screen readers.
    pub alt: String,
    /// Pixel size (its shape sets the photo's width in the carousel).
    pub width: u32,
    pub height: u32,
}

pub const MAX_GALLERY_PHOTOS: usize = 40;
pub const MAX_GALLERY_TITLE_CHARS: usize = 80;
pub const MAX_GALLERY_ALT_CHARS: usize = 600;

impl GalleryPhoto {
    /// What's wrong with the photo's text and size (not its `src`, which the Worker checks).
    pub fn problems(&self, n: usize) -> Vec<String> {
        let mut e = Vec::new();
        let title = self.title.trim();
        if title.is_empty() || title.chars().count() > MAX_GALLERY_TITLE_CHARS {
            e.push(format!(
                "Photo {n}: give it a title of up to {MAX_GALLERY_TITLE_CHARS} characters."
            ));
        }
        let alt = self.alt.trim();
        if alt.is_empty() || alt.chars().count() > MAX_GALLERY_ALT_CHARS {
            e.push(format!(
                "Photo {n}: describe it in up to {MAX_GALLERY_ALT_CHARS} characters, for people who can't see it."
            ));
        }
        if !(1..=8000).contains(&self.width) || !(1..=8000).contains(&self.height) {
            e.push(format!("Photo {n}: its size looks wrong."));
        }
        e
    }
}

/// A new gallery photo's image, from the admin page (shrunk to a JPEG in the browser).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryUpload {
    pub content_type: String,
    /// Base64.
    pub data: String,
}

/// Where an uploaded gallery image can be previewed before the gallery is saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryImageCreated {
    pub src: String,
}

/// "€15", or "€12.50" with cents (the site's English price style).
pub fn price_label(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.unsigned_abs();
    if c.is_multiple_of(100) {
        format!("{sign}€{}", c / 100)
    } else {
        format!("{sign}€{}.{:02}", c / 100, c % 100)
    }
}

/// Days that take no new orders (YYYY-MM-DD, sorted).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Availability {
    pub unavailable: Vec<String>,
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
    /// 3D print only: the filament type, e.g. "PETG"; empty when none was chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub print_material: String,
    pub print_colors: Vec<String>,
    pub rush: bool,
    pub proofs: Vec<ProofView>,
    pub messages: Vec<MessageView>,
    /// When the customer signed the sales agreement (approving a proof), if they have.
    #[serde(default)]
    pub signed_at: Option<String>,
    /// For the sales agreement shown before signing: pick-up or delivery, and the photo
    /// permission answer.
    #[serde(default)]
    pub delivery: Option<Delivery>,
    #[serde(default)]
    pub photo_permission: Option<bool>,
    /// The price the studio saved for the latest print proof. Empty until the studio has set
    /// it for that proof (a revised print proof starts unpriced), and for orders without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub print_price: Vec<InvoiceItem>,
    /// The print proof that [`Self::print_price`] is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_price_proof: Option<i64>,
    /// When the cancellation period ends ([`crate::agreement::CANCELLATION_DAYS`] after the
    /// customer signed the sales agreement). `None` before signing (they may cancel at any time
    /// then) and once the order is completed or cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_until: Option<String>,
    /// Whether the customer can still cancel: the order is open and unsigned, or the period
    /// hasn't ended.
    #[serde(default)]
    pub can_cancel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofView {
    pub id: i64,
    pub created_at: String,
    pub note: String,
    pub state: ProofState,
    pub content_type: String,
    /// For a print proof ([`crate::PRINT_PROOF_TYPE`]): what the print takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<PrintProof>,
}

/// What a 3D print takes, from PrusaSlicer's estimate. Stored as a print proof.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintProof {
    /// Filament weight in tenths of a gram.
    pub grams_tenths: u32,
    /// Estimated print time.
    pub seconds: u32,
}

/// Most filament one print proof can claim: 5 kg.
pub const MAX_PRINT_PROOF_GRAMS: f64 = 5000.0;
/// Longest print one print proof can claim: 7 days.
pub const MAX_PRINT_PROOF_SECONDS: u64 = 7 * 86_400;

impl PrintProof {
    /// From the slicer's numbers, or what's out of range.
    pub fn new(grams: f64, seconds: u64) -> Result<Self, String> {
        if !grams.is_finite() || !(0.0..=MAX_PRINT_PROOF_GRAMS).contains(&grams) {
            return Err("The filament weight in that file doesn't look right.".into());
        }
        if seconds > MAX_PRINT_PROOF_SECONDS {
            return Err("The print time in that file is longer than this site accepts.".into());
        }
        Ok(PrintProof {
            // In range above, so these fit.
            grams_tenths: (grams * 10.0).round() as u32,
            seconds: seconds as u32,
        })
    }

    pub fn grams(&self) -> f64 {
        f64::from(self.grams_tenths) / 10.0
    }

    /// Whether the numbers are in range (for data from a request).
    pub fn is_valid(&self) -> bool {
        self.grams() <= MAX_PRINT_PROOF_GRAMS && u64::from(self.seconds) <= MAX_PRINT_PROOF_SECONDS
    }

    /// "60 g of filament, about 4 h 5 min of printing"
    pub fn summary(&self) -> String {
        format!(
            "{:.0} g of filament, about {} of printing",
            self.grams(),
            fmt_print_time(u64::from(self.seconds))
        )
    }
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
    /// None for orders placed before the question was on the form.
    #[serde(default)]
    pub photo_permission: Option<bool>,
    #[serde(default)]
    pub invoice_items: Vec<InvoiceItem>,
    /// When the invoice PDF was last handed over for sending, if ever: written before the email
    /// service answers, and taken back if it refuses. It doesn't prove that the email went out.
    #[serde(default)]
    pub invoice_sent_at: Option<String>,
    #[serde(default)]
    pub signature: Option<SignatureRecord>,
    /// Names the saved prices and signature as they stand; another one means that either changed.
    /// See [`AdminUpdate::agreement_was`].
    #[serde(default)]
    pub agreement: String,
    /// Another order already holds this order's date (only while this one isn't confirmed).
    #[serde(default)]
    pub date_taken_by: Option<String>,
    /// Whether the invoice can be emailed: prices set and the seller details configured.
    #[serde(default)]
    pub invoice_ready: bool,
    /// Lines from the price list for this order, offered while no prices are saved yet.
    #[serde(default)]
    pub suggested_items: Vec<InvoiceItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUpdate {
    pub status: Option<OrderStatus>,
    pub admin_notes: Option<String>,
    #[serde(default)]
    pub invoice_items: Option<Vec<InvoiceItem>>,
    /// The status the page showed when `status` was chosen or `invoice_items` were saved. The save
    /// is refused with 412 if the order has moved since; `None` skips the check.
    #[serde(default)]
    pub status_was: Option<OrderStatus>,
    /// The [`AdminOrderDetail::agreement`] that `invoice_items` were edited from. The save is
    /// refused with 412 if the prices or the signature changed since, so an old draft never
    /// replaces a price the customer signed later. Prices of a signed order need it.
    #[serde(default)]
    pub agreement_was: Option<String>,
    /// Confirm the order even though another order already holds its date (or the day is
    /// blocked). Without it, that answers 409.
    #[serde(default)]
    pub allow_double_booking: bool,
}

impl AdminUpdate {
    /// What "save" under status and notes sends: the notes always, the status only when it was
    /// changed from the one `shown`. Saving a note then never moves an order that a proof, the
    /// customer or another admin has moved since the page loaded.
    pub fn status_and_notes(selected: OrderStatus, shown: OrderStatus, notes: String) -> Self {
        let status = (selected != shown).then_some(selected);
        AdminUpdate {
            status,
            status_was: status.map(|_| shown),
            admin_notes: Some(notes),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminMessage {
    pub body: String,
}

/// A proof from the admin page: a photo, a 3D model or a print's details (see the endpoint list
/// above). `data` is standard base64.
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
    /// False while anything under the previous key may remain, the analytics sign-ins included:
    /// call again.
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
mod money_tests {
    use super::*;

    #[test]
    fn price_list_defaults_labels_and_checks() {
        let p = PriceList::default();
        assert_eq!(p.banner(BannerSize::M), 3000);
        assert_eq!(p.banner_range(), (1500, 6000));
        assert_eq!(p.detail_label(), "+€10–20");
        assert_eq!(price_label(1250), "€12.50");
        assert_eq!(price_label(1500), "€15");
        assert!(p.validate().is_empty());
        let bad = PriceList {
            detail_from_cents: 3000,
            banner_cents: [1500, -1, 3000, 5000, 6000],
            ..p.clone()
        };
        assert_eq!(bad.validate().len(), 2);
        let items = p.suggested_items(OrderKind::Banner, Some(BannerSize::L), true);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].unit_price_cents, 5000);
        assert_eq!(items[1].unit_price_cents, 1500);
        assert!(
            p.suggested_items(OrderKind::PaintedBall, None, false)
                .is_empty()
        );
        // An older or partial saved list still reads.
        let partial: PriceList = serde_json::from_str(r#"{"rush_fee_cents":2000}"#).unwrap();
        assert_eq!(partial.rush_fee_cents, 2000);
        assert_eq!(partial.banner_cents, p.banner_cents);
        // A list saved before 3D prices existed gets the defaults for them.
        assert_eq!(partial.design_fee_cents, [2000, 5000, 9000]);
        assert_eq!(partial.ball_from_cents, None);

        use crate::form::PrintTier;
        assert_eq!(PrintTier::Small.design_fee(&p).as_deref(), Some("€20"));
        assert_eq!(PrintTier::Large.design_fee(&p).as_deref(), Some("from €90"));
        assert_eq!(PrintTier::Ornament.design_fee(&p), None);
        let set = PriceList {
            ornament_from_cents: Some(800),
            design_fee_cents: [2500, 5000, 9000],
            ..p.clone()
        };
        assert!(PrintTier::Small.summary(&set).ends_with("Design fee €25"));
        assert_eq!(
            PrintTier::Ornament.summary(&set),
            "Made from a Hoksi Haus template, from €8"
        );
        let bad = PriceList {
            ball_from_cents: Some(-5),
            design_fee_cents: [2000, MAX_LIST_PRICE_CENTS + 1, 9000],
            ..p.clone()
        };
        assert_eq!(bad.validate().len(), 2);
    }

    #[test]
    fn euro_round_trip() {
        assert_eq!(fmt_euro(2000), "20,00 €");
        assert_eq!(fmt_euro(123456), "1.234,56 €");
        assert_eq!(fmt_euro(5), "0,05 €");
        for (s, want) in [
            ("20", Some(2000)),
            ("20,5", Some(2050)),
            ("20.50", Some(2050)),
            ("1.234,50", Some(123450)),
            ("1,234.50", Some(123450)),
            ("1.234", Some(123400)),
            ("20 €", Some(2000)),
            ("", None),
            ("-5", None),
            ("abc", None),
            ("2,345,6", None),
        ] {
            assert_eq!(parse_euro(s), want, "{s:?}");
        }
    }

    #[test]
    fn signature_rules() {
        let ok = SignatureInput {
            mode: SignatureMode::Drawn,
            name: "Sam Lee".into(),
            strokes: vec![vec![[1, 1], [20, 30]]],
        };
        let typed = SignatureInput {
            mode: SignatureMode::Typed,
            name: "Sam Lee".into(),
            strokes: vec![],
        };
        assert!(typed.validate().is_empty());
        assert_eq!(
            SignatureInput {
                name: String::new(),
                ..typed
            }
            .validate()
            .len(),
            1
        );
        assert!(ok.validate().is_empty());
        let fields = |s: &SignatureInput| -> Vec<String> {
            s.validate().into_iter().map(|f| f.field).collect()
        };
        assert_eq!(
            fields(&SignatureInput::default()),
            ["signature_name", "signature"]
        );
        let off_pad = SignatureInput {
            strokes: vec![vec![[1, 1], [SIGNATURE_WIDTH + 1, 3]]],
            ..ok.clone()
        };
        assert_eq!(fields(&off_pad), ["signature"]);
    }

    #[test]
    fn invoice_rules() {
        let ok = InvoiceItem {
            description: "Small banner".into(),
            quantity: 1,
            unit_price_cents: 2000,
        };
        assert!(validate_invoice_items(std::slice::from_ref(&ok)).is_empty());
        assert_eq!(ok.total_cents(), 2000);
        let bad = InvoiceItem { quantity: 0, ..ok };
        assert_eq!(validate_invoice_items(&[bad]).len(), 1);
    }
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
