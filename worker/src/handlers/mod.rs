//! The `/api/*` endpoints, platform-independent. See `orders::api` for the contract.

mod admin;
mod gallery;
mod inquiries;
mod maintenance;
mod proofs;
mod public;

use admin::*;
use gallery::*;
use inquiries::*;
pub use maintenance::purge;
use maintenance::*;
use proofs::*;
use public::*;

use crate::access::{self, JwksCache, JwksSource};
use crate::confirm::{Confirmation, Mailer, UpdateKind};
use crate::crypto::{self, Keyring};
use crate::http::{ApiRequest, ApiResponse};
use crate::notify::{FeedbackKind, Notice, Notifier};
use crate::store::*;
use crate::time::{Clock, add_days, rfc3339, utc_date};
use crate::turnstile::Turnstile;
use orders::api::*;
use orders::filament::FilamentList;
use orders::form::{Delivery, FieldError, OrderKind, OrderRequest};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Largest JSON body the public and admin JSON endpoints read.
pub const MAX_JSON_BYTES: usize = 32 * 1024;
/// Feedback can carry a drawn signature (up to [`orders::api::MAX_SIGNATURE_POINTS`] points,
/// about 40 KB as JSON) beside a full message, so it gets more room.
pub const MAX_FEEDBACK_BYTES: usize = 96 * 1024;
pub const MAX_ADMIN_NOTES_CHARS: usize = 10_000;
/// Settings key of the price list.
const PRICE_LIST_KEY: &str = "price_list";
/// Settings key of the filament list (JSON `FilamentList`); unset until first saved.
const FILAMENTS_KEY: &str = "filaments";
/// Settings key of the gallery list (JSON `Vec<GalleryPhoto>`); unset until first edited.
const GALLERY_KEY: &str = "gallery";
pub const MAX_PROOF_NOTE_CHARS: usize = 500;
/// Rows re-encrypted per rotate-keys call, so one call stays inside D1's per-invocation query
/// limit on the free plan. Call again until every count is 0.
pub const ROTATE_BATCH: usize = 40;

/// Requests per hour per client IP (HMAC) and route.
pub const LIMIT_SUBMIT: u32 = 5;
pub const LIMIT_LOOKUP: u32 = 10;
pub const LIMIT_FEEDBACK: u32 = 20;
pub const LIMIT_PROOF_FETCH: u32 = 120;
/// Status page loads per hour from one network: a customer reloading often stays well under.
pub const LIMIT_STATUS: u32 = 120;
pub const LIMIT_INQUIRY: u32 = 5;
/// Recovery emails per order per hour, so nobody can flood a customer's inbox.
pub const LIMIT_LOOKUP_MAIL_PER_ORDER: u32 = 3;
/// Update emails to a customer per order per hour (a new message or proof): one, so a few
/// messages in a row don't each send an email. The status page shows everything new.
pub const LIMIT_UPDATE_MAIL_PER_ORDER: u32 = 1;
/// Most orders one "email me my links" message lists.
pub const MAX_LOOKUP_ORDERS: usize = 10;
const WINDOW_SECS: i64 = 3600;

/// A status link works for this many days after it was issued; after that the customer asks
/// for a fresh one, which goes to the email on the order.
pub const TOKEN_TTL_DAYS: i64 = orders::TOKEN_TTL_DAYS;
/// Retention (also stated on the privacy page): completed or cancelled orders are deleted this
/// many days after their last change...
pub const RETAIN_CLOSED_ORDER_DAYS: i64 = orders::RETAIN_CLOSED_ORDER_DAYS;
/// ...any order this many days after its last change, as a backstop for orders nobody closed...
pub const RETAIN_ANY_ORDER_DAYS: i64 = orders::RETAIN_ANY_ORDER_DAYS;
/// ...and inquiries this many days after their last change.
pub const RETAIN_INQUIRY_DAYS: i64 = orders::RETAIN_INQUIRY_DAYS;
/// Largest admin proof upload body: the image as base64 plus the note.
pub const MAX_PROOF_UPLOAD_BYTES: usize = orders::MAX_PROOF_BYTES * 4 / 3 + 16 * 1024;
const DAY_MS: i64 = 86_400_000;

pub struct Config {
    /// `None` when PII_ENC_KEY is missing or invalid: anything that stores or reads personal data
    /// answers 503.
    pub keyring: Option<Keyring>,
    pub hmac_key: Option<Vec<u8>>,
    pub turnstile_site_key: String,
    pub access_aud: Option<String>,
    pub access_team_domain: Option<String>,
    /// ADMIN_EMAILS, lower-cased: the only Access logins the admin API accepts. Empty when the
    /// variable is unset, and then any login the Access application lets in is accepted.
    pub admin_emails: Vec<String>,
    /// The seller details printed on invoices; `None` when SELLER_NAME, SELLER_ADDRESS or
    /// SELLER_IBAN is missing (invoices then wait, and the admin is told).
    pub seller: Option<crate::invoice::Seller>,
    /// The Meta app for Instagram analytics; `None` without INSTAGRAM_APP_ID and the
    /// INSTAGRAM_APP_SECRET secret (the dashboard then can't connect Instagram).
    pub instagram: Option<crate::analytics::instagram::App>,
    pub tiktok: Option<crate::analytics::tiktok::App>,
}

pub struct Ctx<'a> {
    pub store: &'a dyn Store,
    pub turnstile: &'a dyn Turnstile,
    pub jwks: &'a dyn JwksSource,
    pub jwks_cache: &'a JwksCache,
    pub clock: &'a dyn Clock,
    pub config: &'a Config,
    pub notifier: &'a dyn Notifier,
    pub mailer: &'a dyn Mailer,
    /// The analytics database; `None` without the ANALYTICS_DB binding.
    pub analytics: Option<&'a dyn crate::analytics::store::AnalyticsStore>,
    pub http: &'a dyn crate::analytics::HttpClient,
    /// The site's origin as the request saw it ("" in the cron).
    pub origin: &'a str,
}

/// How often an invoice is made again when the order changes meanwhile.
const INVOICE_TRIES: usize = 3;

/// What became of an order's invoice email.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InvoiceMail {
    Sent,
    /// It went out before and wasn't asked for again, or another request is sending it now.
    AlreadySent,
    /// It can't go yet: no prices, no seller details, or no usable address.
    Waiting,
    /// The order changed while the invoice was made, so it isn't due any more.
    Outdated,
}

pub(crate) type R<T> = Result<T, ApiResponse>;

// ---- responses ------------------------------------------------------------------------------

fn base_headers(content_type: &str) -> Vec<(String, String)> {
    vec![
        ("content-type".into(), content_type.into()),
        ("cache-control".into(), "no-store".into()),
        ("x-content-type-options".into(), "nosniff".into()),
        ("referrer-policy".into(), "no-referrer".into()),
        ("x-frame-options".into(), "DENY".into()),
        ("content-security-policy".into(), API_CSP.into()),
        ("strict-transport-security".into(), crate::http::HSTS.into()),
    ]
}

/// The API serves data, never pages: nothing in a response may load, run or be framed.
const API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'";

/// Replaces the value of a header that [`base_headers`] set.
fn set_header(headers: &mut [(String, String)], name: &str, value: &str) {
    if let Some(h) = headers.iter_mut().find(|(n, _)| n == name) {
        h.1 = value.into();
    }
}

pub fn json<T: Serialize>(status: u16, v: &T) -> ApiResponse {
    ApiResponse {
        status,
        headers: base_headers("application/json; charset=utf-8"),
        body: serde_json::to_vec(v).unwrap_or_default(),
    }
}

pub fn error(status: u16, msg: &str) -> ApiResponse {
    json(
        status,
        &ApiError {
            error: msg.into(),
            fields: vec![],
        },
    )
}

fn field_error(fields: Vec<FieldError>) -> ApiResponse {
    json(
        400,
        &ApiError {
            error: "Please check the highlighted fields.".into(),
            fields,
        },
    )
}

fn one_field(field: &str, message: &str) -> ApiResponse {
    field_error(vec![FieldError {
        field: field.into(),
        message: message.into(),
    }])
}

fn image(content_type: &str, data: Vec<u8>) -> ApiResponse {
    let mut headers = base_headers(content_type);
    set_header(&mut headers, "cache-control", "private, no-store");
    set_header(
        &mut headers,
        "content-security-policy",
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; sandbox",
    );
    headers.push(("content-disposition".into(), "inline".into()));
    ApiResponse {
        status: 200,
        headers,
        body: data,
    }
}

/// A public gallery image. Its URL is never reused, so browsers and Cloudflare may keep it.
fn public_image(content_type: &str, data: Vec<u8>) -> ApiResponse {
    let mut r = image(content_type, data);
    set_header(
        &mut r.headers,
        "cache-control",
        "public, max-age=31536000, immutable",
    );
    r
}

pub(crate) fn internal(what: &str, e: impl std::fmt::Display) -> ApiResponse {
    log(&format!("{what}: {e}"));
    error(
        500,
        "Something went wrong on our side. Please try again later.",
    )
}

pub(crate) fn log(msg: &str) {
    #[cfg(target_arch = "wasm32")]
    worker::console_error!("{msg}");
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{msg}");
}

const NOT_FOUND_ORDER: &str = "We couldn't find that order. Please check the link.";
const TURNSTILE_FAILED: &str = "The anti-spam check didn't pass. Please try again.";
const NOT_CONFIGURED: &str = "Orders can't be taken online right now. Please try again later.";

// ---- request helpers -------------------------------------------------------------------------

fn parse_json<T: DeserializeOwned>(req: &ApiRequest) -> R<T> {
    parse_json_up_to(req, MAX_JSON_BYTES)
}

fn parse_json_up_to<T: DeserializeOwned>(req: &ApiRequest, max_bytes: usize) -> R<T> {
    if req.body.len() > max_bytes {
        return Err(error(413, "The request is too large."));
    }
    serde_json::from_slice(&req.body).map_err(|_| error(400, "We couldn't read the request."))
}

fn client_ip(req: &ApiRequest) -> Option<&str> {
    req.get_header("cf-connecting-ip")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn store_err(e: StoreError) -> ApiResponse {
    internal("store", e)
}

impl Ctx<'_> {
    pub(crate) fn now(&self) -> String {
        rfc3339(self.clock.now_ms())
    }

    /// RFC 3339 time `days` from now (negative: in the past).
    fn days_from_now(&self, days: i64) -> String {
        rfc3339(self.clock.now_ms() + days * DAY_MS)
    }

    /// A new status link for the order, valid for [`TOKEN_TTL_DAYS`].
    async fn issue_token(&self, order_id: i64) -> R<String> {
        let token = crypto::new_status_token().map_err(|e| internal("random", e))?;
        self.store
            .insert_token(
                order_id,
                &crypto::token_hash(&token),
                &self.now(),
                &self.days_from_now(TOKEN_TTL_DAYS),
            )
            .await
            .map_err(store_err)?;
        Ok(token)
    }

    fn enc_bytes(&self, b: &[u8]) -> R<Vec<u8>> {
        self.keys()?
            .0
            .encrypt_bytes(b)
            .map_err(|e| internal("encrypt", e))
    }

    fn dec_bytes(&self, b: &[u8]) -> R<Vec<u8>> {
        self.keys()?
            .0
            .decrypt_bytes(b)
            .map_err(|e| internal("decrypt", e))
    }

    /// A proof's image, decrypted.
    async fn proof_image(&self, meta: &ProofMeta) -> R<ApiResponse> {
        let data = self
            .store
            .proof_data(meta.id)
            .await
            .map_err(store_err)?
            .ok_or_else(|| error(404, "We couldn't find that proof."))?;
        if data.is_empty() {
            return Err(error(
                410,
                "This 3D proof was removed when the order closed.",
            ));
        }
        Ok(image(&meta.content_type, self.dec_bytes(&data)?))
    }

    pub(crate) fn keys(&self) -> R<(&Keyring, &[u8])> {
        match (&self.config.keyring, &self.config.hmac_key) {
            (Some(k), Some(h)) => Ok((k, h.as_slice())),
            _ => {
                log("PII_ENC_KEY or PII_HMAC_KEY is missing or invalid");
                Err(error(503, NOT_CONFIGURED))
            }
        }
    }

    pub(crate) fn enc(&self, s: &str) -> R<String> {
        self.keys()?
            .0
            .encrypt(s)
            .map_err(|e| internal("encrypt", e))
    }

    pub(crate) fn dec(&self, s: &str) -> R<String> {
        self.keys()?
            .0
            .decrypt(s)
            .map_err(|e| internal("decrypt", e))
    }

    /// Like [`Self::dec`], with "" meaning "nothing stored".
    fn dec_opt(&self, s: &str) -> R<String> {
        if s.is_empty() {
            Ok(String::new())
        } else {
            self.dec(s)
        }
    }

    /// The saved prices and, for a custom 3D print, the print proof they were saved for.
    fn quote(&self, pii: &OrderPii) -> R<Quote> {
        let json = self.dec_opt(&pii.invoice_enc)?;
        if json.is_empty() {
            return Ok(Quote::default());
        }
        match serde_json::from_str(&json).map_err(|e| internal("invoice json", e))? {
            StoredInvoice::Quote(q) => Ok(q),
            StoredInvoice::Items(items) => Ok(Quote {
                items,
                proof_id: None,
            }),
        }
    }

    fn invoice_items(&self, pii: &OrderPii) -> R<Vec<InvoiceItem>> {
        Ok(self.quote(pii)?.items)
    }

    fn signature(&self, pii: &OrderPii) -> R<Option<SignatureRecord>> {
        let json = self.dec_opt(&pii.signature_enc)?;
        if json.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&json)
            .map(Some)
            .map_err(|e| internal("signature json", e))
    }

    fn today(&self) -> String {
        utc_date(self.clock.now_ms())
    }

    /// Days from today on that take no new order: held by a confirmed order, or blocked by hand.
    async fn unavailable_days(&self) -> R<Vec<String>> {
        let today = self.today();
        let mut days: Vec<String> = self
            .store
            .held_days(&today)
            .await
            .map_err(store_err)?
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        days.extend(self.store.blocked_days(&today).await.map_err(store_err)?);
        days.sort();
        days.dedup();
        Ok(days)
    }

    /// Who else holds `day`: another order's number, or "blocked" for a day blocked by hand.
    async fn day_taken_by(&self, day: &str, except_order: &str) -> R<Option<String>> {
        let day = day.trim();
        if day.is_empty() {
            return Ok(None);
        }
        let held = self.store.held_days(day).await.map_err(store_err)?;
        if let Some((_, n)) = held
            .into_iter()
            .find(|(d, n)| d == day && n != except_order)
        {
            return Ok(Some(n));
        }
        let blocked = self.store.blocked_days(day).await.map_err(store_err)?;
        Ok(blocked
            .iter()
            .any(|d| d == day)
            .then(|| "blocked".to_string()))
    }

    /// Who else holds this order's day, as a sentence for the admin; `None` when it's free.
    async fn day_taken(&self, row: &OrderRow) -> R<Option<String>> {
        let o = &row.order;
        let day = orders::agreement::long_date(&o.needed_by);
        Ok(self
            .day_taken_by(&o.needed_by, &o.order_number)
            .await?
            .map(|by| match by.as_str() {
                "blocked" => format!("{day} is blocked in the calendar."),
                other => format!("Order {other} already holds {day}."),
            }))
    }

    /// The address on the order and the invoice PDF for it, or `None` while the prices, the
    /// seller details or a usable address are missing.
    fn invoice(&self, row: &OrderRow) -> R<Option<(String, Vec<u8>)>> {
        let Some(seller) = &self.config.seller else {
            return Ok(None);
        };
        let p = &row.order.pii;
        let items = self.invoice_items(p)?;
        if items.is_empty() {
            return Ok(None);
        }
        let email = self.dec(&p.email_enc)?;
        let Some(to) = crate::confirm::safe_recipient(&email) else {
            return Ok(None);
        };
        let o = &row.order;
        let signature = self.signature(p)?;
        let pdf = crate::invoice::render(&crate::invoice::InvoiceInput {
            seller,
            order_number: &o.order_number,
            kind: o.kind,
            buy_ball: o.buy_ball,
            created_at: &o.created_at,
            needed_by: &o.needed_by,
            delivery: o.delivery,
            payment: o.payment,
            customer_name: &self.dec(&p.name_enc)?,
            customer_email: &email,
            customer_phone: &self.dec(&p.phone_enc)?,
            customer_address: &self.dec(&p.address_enc)?,
            items: &items,
            invoice_date: &self.now(),
            photo_permission: o.photo_permission,
            signature: signature.as_ref(),
        });
        Ok(Some((to.to_string(), pdf)))
    }

    /// Emails the invoice PDF to the address on the order. By itself it goes out once; `again` is
    /// the admin's button, which sends it every time.
    ///
    /// The order is read once more between the claim and the queue, and that read decides. A
    /// cancellation, new prices, a signature or another sending that it sees stops this one. What
    /// comes after it finds the invoice sent: an email that is queued can't be called back.
    async fn send_invoice(&self, row: &OrderRow, again: bool) -> R<InvoiceMail> {
        let was_cancelled = row.order.status == OrderStatus::Cancelled;
        let due = |status| match status {
            OrderStatus::InProgress => true,
            OrderStatus::Cancelled => again && was_cancelled,
            _ => again,
        };
        let mut row = row.clone();
        for _ in 0..INVOICE_TRIES {
            if !due(row.order.status) {
                return Ok(InvoiceMail::Outdated);
            }
            let Some((to, pdf)) = self.invoice(&row)? else {
                return Ok(InvoiceMail::Waiting);
            };
            // Claimed before it's queued: two requests can both find it unsent.
            let attempt = crypto::hex(
                &crypto::random_bytes::<16>().map_err(|e| internal("invoice attempt", e))?,
            );
            let claimed = self
                .store
                .claim_invoice(row.id, &attempt, &self.now(), again)
                .await
                .map_err(store_err)?;
            if !claimed {
                return Ok(InvoiceMail::AlreadySent);
            }
            let fresh = self.reload(&row.order.order_number).await?;
            if !fresh.invoice_sent_by(&attempt) {
                // The admin's button took over: that sending makes its own PDF and checks it. This
                // one never went out, so it mustn't count if that one fails.
                self.store
                    .release_invoice(row.id, &attempt)
                    .await
                    .map_err(store_err)?;
                return Ok(InvoiceMail::AlreadySent);
            }
            // The PDF holds what was read before the claim.
            let (made, current) = (&row.order.pii, &fresh.order.pii);
            if due(fresh.order.status)
                && made.invoice_enc == current.invoice_enc
                && made.signature_enc == current.signature_enc
            {
                let order_number = row.order.order_number;
                self.mailer.invoice(&to, order_number, pdf, &attempt);
                return Ok(InvoiceMail::Sent);
            }
            self.store
                .release_invoice(row.id, &attempt)
                .await
                .map_err(store_err)?;
            row = fresh;
        }
        Ok(InvoiceMail::Outdated)
    }

    /// Tells the customer by email that something is new on their order's status page. Never
    /// fails the request it follows: the change is saved either way, and the email is a nudge.
    async fn tell_customer(&self, row: &OrderRow, what: UpdateKind) {
        let key = format!("order:{}:update-mail", row.order.order_number);
        if self
            .rate_limit_key(&key, LIMIT_UPDATE_MAIL_PER_ORDER)
            .await
            .is_err()
        {
            return;
        }
        let Ok(email) = self.dec(&row.order.pii.email_enc) else {
            log("update email: couldn't read the address on the order");
            return;
        };
        if let Some(to) = crate::confirm::safe_recipient(&email) {
            self.mailer.confirm(
                to,
                Confirmation::Update {
                    order_number: row.order.order_number.clone(),
                    what,
                },
            );
        }
    }

    /// The customer just signed: the invoice goes out, unless it did before the first signature, or
    /// the admin hears that it's waiting for prices.
    async fn signed(&self, order_number: &str) -> R<()> {
        let row = self.reload(order_number).await?;
        if self.send_invoice(&row, false).await? == InvoiceMail::Waiting
            && row.invoice_sent_at.is_none()
        {
            self.notifier.notify(Notice::InvoiceWaiting {
                order_number: order_number.to_string(),
            });
        }
        Ok(())
    }

    /// Checks the form's Turnstile token. `action` is the widget's, one of
    /// [`orders::turnstile_action`].
    async fn turnstile(&self, req: &ApiRequest, token: &str, action: &str) -> R<()> {
        let expect = crate::turnstile::Expected {
            hostname: host_of(self.origin),
            action,
        };
        if self
            .turnstile
            .verify(token.trim(), client_ip(req), &expect)
            .await
        {
            Ok(())
        } else {
            Err(error(403, TURNSTILE_FAILED))
        }
    }

    /// Fixed one-hour windows keyed by HMAC(client IP) and route.
    async fn rate_limit(&self, req: &ApiRequest, route: &str, limit: u32) -> R<()> {
        let (_, hk) = self.keys()?;
        let key = format!(
            "{}:{route}",
            crypto::ip_hmac(hk, client_ip(req).unwrap_or("unknown"))
        );
        self.rate_limit_key(&key, limit).await
    }

    /// Fixed one-hour windows for any key.
    async fn rate_limit_key(&self, key: &str, limit: u32) -> R<()> {
        let now = self.clock.now_ms().div_euclid(1000);
        let window = now - now.rem_euclid(WINDOW_SECS);
        let count = self
            .store
            .rate_limit_hit(key, window)
            .await
            .map_err(store_err)?;
        // Now and then, drop windows that have ended.
        if crypto::random_bytes::<1>().is_ok_and(|b| b[0] < 16)
            && let Err(e) = self.store.rate_limit_prune(window).await
        {
            log(&format!("rate limit prune: {e}"));
        }
        if count > limit {
            let mut r = error(429, "Too many requests. Please wait a while and try again.");
            r.headers.push((
                "retry-after".into(),
                (window + WINDOW_SECS - now).max(1).to_string(),
            ));
            return Err(r);
        }
        Ok(())
    }

    async fn order_by_token(&self, token: &str) -> R<OrderRow> {
        let token = token.trim();
        if token.is_empty() || token.len() > 128 {
            return Err(error(404, NOT_FOUND_ORDER));
        }
        self.store
            .order_by_token_hash(&crypto::token_hash(token), &self.now())
            .await
            .map_err(store_err)?
            .ok_or_else(|| error(404, NOT_FOUND_ORDER))
    }

    /// The prices the customer sees on the status page. Only a 3D print order's latest print
    /// proof has them, and only when they were saved for that proof: a revised one starts
    /// unpriced. Other orders show no prices there; their invoice carries them.
    fn visible_quote(&self, pii: &OrderPii, proofs: &[ProofMeta]) -> R<Quote> {
        Ok(match latest_print_proof(proofs) {
            Some(pid) => self.quote(pii)?.for_proof(pid),
            None => Quote::default(),
        })
    }

    async fn status_view(&self, row: &OrderRow) -> R<OrderStatusView> {
        let o = &row.order;
        let proofs = self
            .store
            .proofs_for_order(row.id)
            .await
            .map_err(store_err)?;
        let print_price = self.visible_quote(&o.pii, &proofs)?;
        let (can_cancel, cancel_until) = cancel_window(row, &self.now());
        let mut messages = Vec::new();
        for m in self
            .store
            .messages_for_order(row.id)
            .await
            .map_err(store_err)?
        {
            messages.push(MessageView {
                id: m.id,
                created_at: m.created_at,
                author: m.author,
                proof_id: m.proof_id,
                body: self.dec(&m.body_enc)?,
            });
        }
        Ok(OrderStatusView {
            order_number: o.order_number.clone(),
            kind: o.kind,
            status: o.status,
            status_label: o.status.label().into(),
            created_at: o.created_at.clone(),
            needed_by: o.needed_by.clone(),
            banner_size: o.banner_size,
            ball_type: o.ball_type,
            print_material: o.print_material.clone(),
            print_colors: o.print_colors.clone(),
            rush: o.rush,
            signed_at: row.signed_at.clone(),
            delivery: Some(o.delivery),
            photo_permission: o.photo_permission,
            print_price: print_price.items,
            print_price_proof: print_price.proof_id,
            cancel_until,
            can_cancel,
            proofs: {
                let mut v = Vec::with_capacity(proofs.len());
                for p in proofs {
                    let print = if p.content_type == orders::PRINT_PROOF_TYPE {
                        self.print_proof(p.id).await?
                    } else {
                        None
                    };
                    v.push(ProofView {
                        id: p.id,
                        created_at: p.created_at,
                        note: self.dec(&p.note)?,
                        state: p.state,
                        content_type: p.content_type,
                        print,
                    });
                }
                v
            },
            messages,
        })
    }

    /// A print proof's numbers, or `None` if its data is gone or unreadable.
    async fn print_proof(&self, proof_id: i64) -> R<Option<PrintProof>> {
        let data = self
            .store
            .proof_data(proof_id)
            .await
            .map_err(store_err)?
            .filter(|d| !d.is_empty());
        let Some(data) = data else {
            return Ok(None);
        };
        Ok(
            serde_json::from_slice::<PrintProof>(&self.dec_bytes(&data)?)
                .ok()
                .filter(PrintProof::is_valid),
        )
    }

    /// The saved gallery, or `None` when it was never edited (the site's own photos show).
    async fn gallery(&self) -> R<Option<Vec<GalleryPhoto>>> {
        let saved = self.store.setting(GALLERY_KEY).await.map_err(store_err)?;
        Ok(saved.and_then(|v| serde_json::from_str(&v).ok()))
    }

    /// The saved filament list, or an empty one when none is saved (or it can't be read).
    async fn filaments(&self) -> R<FilamentList> {
        let saved = self.store.setting(FILAMENTS_KEY).await.map_err(store_err)?;
        Ok(saved
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// The saved price list, or the defaults when none is saved (or it can't be read).
    async fn price_list(&self) -> R<PriceList> {
        let saved = self
            .store
            .setting(PRICE_LIST_KEY)
            .await
            .map_err(store_err)?;
        Ok(saved
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    async fn admin_detail(&self, row: &OrderRow) -> R<AdminOrderDetail> {
        let o = &row.order;
        let invoice_items = self.invoice_items(&o.pii)?;
        let suggested_items = if invoice_items.is_empty() {
            self.price_list()
                .await?
                .suggested_items(o.kind, o.banner_size, o.rush)
        } else {
            Vec::new()
        };
        Ok(AdminOrderDetail {
            view: self.status_view(row).await?,
            name: self.dec(&o.pii.name_enc)?,
            email: self.dec(&o.pii.email_enc)?,
            phone: self.dec(&o.pii.phone_enc)?,
            address: self.dec(&o.pii.address_enc)?,
            design: self.dec(&o.pii.design_enc)?,
            occasion: o.occasion,
            buy_ball: o.buy_ball,
            print_size: o.print_size.clone(),
            delivery: o.delivery,
            payment: o.payment,
            admin_notes: self.dec(&o.pii.admin_notes_enc)?,
            photo_permission: o.photo_permission,
            invoice_ready: self.config.seller.is_some() && !invoice_items.is_empty(),
            invoice_items,
            suggested_items,
            invoice_sent_at: row.invoice_sent_at.clone(),
            signature: self.signature(&o.pii)?,
            agreement: agreement_revision(&o.pii),
            date_taken_by: if DATE_HOLDING.contains(&o.status) {
                None
            } else {
                self.day_taken_by(&o.needed_by, &o.order_number).await?
            },
        })
    }

    async fn reload(&self, order_number: &str) -> R<OrderRow> {
        self.store
            .order_by_number(order_number)
            .await
            .map_err(store_err)?
            .ok_or_else(|| error(404, "No such order."))
    }
}

/// See [`AdminOrderDetail::agreement`]. Encrypting uses a new nonce each time, so prices saved again
/// or an order signed again never have an earlier name, even when they say the same.
fn agreement_revision(pii: &OrderPii) -> String {
    let stored = [pii.invoice_enc.as_str(), pii.signature_enc.as_str()].join("\n");
    crypto::sha256_hex(stored.as_bytes())
}

// ---- router ------------------------------------------------------------------------------------

/// Answers `req` and then does any work it left for later, before returning. Tests and other
/// callers that don't care when the answer goes out use this; the Worker uses [`respond`] and
/// runs the [`Job`] after the response has been sent.
pub async fn handle(ctx: &Ctx<'_>, req: &ApiRequest) -> ApiResponse {
    let (response, job) = respond(ctx, req).await;
    if let Some(job) = job {
        // A failed job changes nothing the caller sees, exactly as in the Worker.
        let _ = run_job(ctx, job).await;
    }
    response
}

/// Answers `req`, and returns the work that must wait until the answer has gone out.
pub async fn respond(ctx: &Ctx<'_>, req: &ApiRequest) -> (ApiResponse, Option<Job>) {
    let routed = if is_lookup(req) {
        lookup(ctx, req).await
    } else {
        route(ctx, req).await.map(|r| (r, None))
    };
    let (mut response, job) = routed.unwrap_or_else(|r| (r, None));
    if req.method.eq_ignore_ascii_case("HEAD") {
        response.body.clear();
    }
    (response, job)
}

fn is_lookup(req: &ApiRequest) -> bool {
    req.method.eq_ignore_ascii_case("POST")
        && req.path.trim_end_matches('/') == "/api/orders/lookup"
}

/// Work done after the response has been sent, so how long the response takes says nothing
/// about the data behind it.
#[derive(Debug)]
pub enum Job {
    /// Email additional status links for the orders a lookup matched, if any.
    StatusLinks(LinkRequest),
    /// The invoice email was refused: it no longer counts as sent, though an earlier one of the
    /// same agreement still does, and the admin hears about it.
    /// `attempt` is the claim it was sent under, here and below: once the invoice was sent again,
    /// what became of an earlier email is no news.
    InvoiceFailed {
        order_number: String,
        attempt: String,
    },
    /// Nobody knows whether the invoice email was taken: it still counts as sent, so that it
    /// can't go out twice by itself, and the admin hears about it.
    InvoiceUnconfirmed {
        order_number: String,
        attempt: String,
    },
}

/// A lookup that passed the spam check and the rate limit. Holds the email's HMAC, never the
/// address itself.
#[derive(Debug)]
pub struct LinkRequest {
    email_hmac: String,
    /// `None`: every open order under the email.
    order_number: Option<String>,
}

pub async fn run_job(ctx: &Ctx<'_>, job: Job) -> R<()> {
    match job {
        Job::StatusLinks(r) => send_status_links(ctx, r).await,
        Job::InvoiceFailed {
            order_number,
            attempt,
        } => {
            let row = ctx.reload(&order_number).await?;
            let released = ctx
                .store
                .release_invoice(row.id, &attempt)
                .await
                .map_err(store_err)?;
            if released {
                ctx.notifier.notify(Notice::InvoiceFailed { order_number });
            }
            Ok(())
        }
        Job::InvoiceUnconfirmed {
            order_number,
            attempt,
        } => {
            let row = ctx.reload(&order_number).await?;
            if row.invoice_sent_by(&attempt) {
                ctx.notifier
                    .notify(Notice::InvoiceUnconfirmed { order_number });
            }
            Ok(())
        }
    }
}

async fn route(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let path = req.path.trim_end_matches('/');
    let segs: Vec<&str> = path.split('/').skip(1).collect();
    // HEAD is answered as GET; `respond` then drops the body.
    let mut m = req.method.to_ascii_uppercase();
    if m == "HEAD" {
        m = "GET".into();
    }
    if segs.get(1) == Some(&"admin") {
        return admin(ctx, req, &m, &segs[2..]).await;
    }
    match (m.as_str(), &segs[..]) {
        ("GET", ["api", "config"]) => Ok(json(
            200,
            &PublicConfig {
                turnstile_site_key: ctx.config.turnstile_site_key.clone(),
                max_3d_print_colors: orders::MAX_3D_PRINT_COLORS,
            },
        )),
        ("GET", ["api", "availability"]) => Ok(json(
            200,
            &Availability {
                unavailable: ctx.unavailable_days().await?,
            },
        )),
        ("GET", ["api", "prices"]) => Ok(json(200, &ctx.price_list().await?.public())),
        ("GET", ["api", "filaments"]) => Ok(json(200, &ctx.filaments().await?.public())),
        ("GET", ["api", "gallery"]) => Ok(json(200, &ctx.gallery().await?)),
        ("GET", ["api", "gallery", id]) => gallery_image(ctx, id).await,
        ("GET", ["api", "stats"]) => crate::analytics::public(ctx).await,
        ("POST", ["api", "orders"]) => submit(ctx, req).await,
        ("POST", ["api", "orders", "status"]) => status(ctx, req).await,
        ("POST", ["api", "orders", "feedback"]) => feedback(ctx, req).await,
        ("POST", ["api", "orders", "cancel"]) => cancel(ctx, req).await,
        ("GET", ["api", "orders", "proofs", id]) => customer_proof(ctx, req, id).await,
        ("POST", ["api", "inquiries"]) => submit_inquiry(ctx, req).await,
        (
            _,
            ["api", "config"]
            | ["api", "availability"]
            | ["api", "prices"]
            | ["api", "filaments"]
            | ["api", "gallery"]
            | ["api", "gallery", _]
            | ["api", "stats"]
            | ["api", "orders"]
            | ["api", "orders", "status" | "lookup" | "feedback" | "cancel"],
        )
        | (_, ["api", "orders", "proofs", _])
        | (_, ["api", "inquiries"]) => Err(error(405, "Method not allowed.")),
        _ => Err(error(404, "Not found.")),
    }
}
