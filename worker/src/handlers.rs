//! The `/api/*` endpoints, platform-independent. See `orders::api` for the contract.

use crate::access::{self, JwksCache, JwksSource};
use crate::confirm::{Confirmation, Mailer};
use crate::crypto::{self, Keyring};
use crate::http::{ApiRequest, ApiResponse};
use crate::notify::{FeedbackKind, Notice, Notifier};
use crate::store::*;
use crate::time::{Clock, add_days, rfc3339, utc_date};
use crate::turnstile::Turnstile;
use orders::api::*;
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

    /// Builds the invoice PDF and emails it to the address on the order. `Ok(false)` when it
    /// can't go yet: no prices, no seller details, or no usable address.
    async fn send_invoice(&self, row: &OrderRow) -> R<bool> {
        let Some(seller) = &self.config.seller else {
            return Ok(false);
        };
        let p = &row.order.pii;
        let items = self.invoice_items(p)?;
        if items.is_empty() {
            return Ok(false);
        }
        let email = self.dec(&p.email_enc)?;
        let Some(to) = crate::confirm::safe_recipient(&email) else {
            return Ok(false);
        };
        let o = &row.order;
        let signature = self.signature(p)?;
        let now = self.now();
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
            invoice_date: &now,
            photo_permission: o.photo_permission,
            signature: signature.as_ref(),
        });
        self.mailer.confirm(
            to,
            Confirmation::Invoice {
                order_number: o.order_number.clone(),
                pdf,
            },
        );
        self.store
            .set_invoice_sent(row.id, &now)
            .await
            .map_err(store_err)?;
        Ok(true)
    }

    /// An order just moved to In progress (the customer approved the final proof): the invoice
    /// goes out once, or the admin hears that it's waiting for prices.
    async fn started(&self, order_number: &str) -> R<()> {
        let row = self.reload(order_number).await?;
        if row.invoice_sent_at.is_some() {
            return Ok(());
        }
        if !self.send_invoice(&row).await? {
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

    async fn status_view(&self, row: &OrderRow) -> R<OrderStatusView> {
        let o = &row.order;
        let proofs = self
            .store
            .proofs_for_order(row.id)
            .await
            .map_err(store_err)?;
        // A print proof shows only the price saved for it: a revised one starts unpriced.
        let print_price = match latest_print_proof(&proofs) {
            Some(pid) => self.quote(&o.pii)?.for_proof(pid),
            None => Quote::default(),
        };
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
    /// Email fresh status links for the orders a lookup matched, if any.
    StatusLinks(LinkRequest),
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

// ---- public endpoints ------------------------------------------------------------------------

async fn submit(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: OrderRequest = parse_json(req)?;
    if !r.website.trim().is_empty() {
        // Honeypot: a bot filled the hidden field. Look successful, store nothing.
        let fake = OrderCreated {
            order_number: crypto::new_order_number().map_err(|e| internal("random", e))?,
            status_token: crypto::new_status_token().map_err(|e| internal("random", e))?,
        };
        return Ok(json(201, &fake));
    }
    let today = utc_date(ctx.clock.now_ms());
    r.validate(Some(&today)).map_err(field_error)?;
    let (_, hk) = ctx.keys()?;
    // Counted before the Turnstile check, so a flood never reaches Cloudflare's siteverify.
    ctx.rate_limit(req, "submit", LIMIT_SUBMIT).await?;
    ctx.turnstile(req, &r.turnstile_token, orders::turnstile_action::ORDER)
        .await?;
    if ctx
        .unavailable_days()
        .await?
        .iter()
        .any(|d| d == r.needed_by.trim())
    {
        return Err(one_field(
            "needed_by",
            "That day is already booked. Please choose another day.",
        ));
    }

    let kind = r
        .kind
        .ok_or_else(|| one_field("kind", "Please choose what you'd like to order."))?;
    let delivery = r
        .delivery
        .ok_or_else(|| one_field("delivery", "Please choose pick-up or delivery."))?;
    let prices = ctx.price_list().await?;
    let now = ctx.now();
    let address = if delivery == Delivery::Delivery {
        r.address.trim()
    } else {
        ""
    };
    let pii = OrderPii {
        name_enc: ctx.enc(r.name.trim())?,
        email_enc: ctx.enc(r.email.trim())?,
        phone_enc: ctx.enc(r.phone.trim())?,
        address_enc: ctx.enc(address)?,
        design_enc: ctx.enc(r.design.trim())?,
        admin_notes_enc: ctx.enc("")?,
        email_hmac: crypto::email_hmac(hk, &r.email),
        invoice_enc: String::new(),
        signature_enc: String::new(),
    };
    let mut order = NewOrder {
        order_number: String::new(),
        kind,
        status: OrderStatus::Received,
        created_at: now.clone(),
        needed_by: r.needed_by.trim().to_string(),
        occasion: r
            .occasion
            .ok_or_else(|| one_field("occasion", "Please choose what you're celebrating."))?,
        banner_size: if kind == OrderKind::Banner {
            r.banner_size
        } else {
            None
        },
        ball_type: if kind == OrderKind::PaintedBall {
            r.ball_type
        } else {
            None
        },
        buy_ball: kind == OrderKind::PaintedBall && r.buy_ball,
        print_colors: if kind == OrderKind::Print3d {
            r.print_colors
                .iter()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .collect()
        } else {
            vec![]
        },
        print_size: if kind == OrderKind::Print3d {
            match r.print_tier {
                Some(tier) => format!("{}: {}", tier.label(), tier.summary(&prices)),
                None => r.print_size.trim().to_string(),
            }
        } else {
            String::new()
        },
        rush: r.rush,
        delivery,
        payment: r
            .payment
            .ok_or_else(|| one_field("payment", "Please choose how you'd like to pay."))?,
        photo_permission: r.photo_permission,
        pii,
    };
    let mut id = None;
    for _ in 0..5 {
        order.order_number = crypto::new_order_number().map_err(|e| internal("random", e))?;
        match ctx.store.insert_order(&order).await {
            Ok(i) => {
                id = Some(i);
                break;
            }
            Err(StoreError::Conflict) => continue,
            Err(e) => return Err(store_err(e)),
        }
    }
    let id = id.ok_or_else(|| internal("order number", "five collisions in a row"))?;
    let token = ctx.issue_token(id).await?;
    ctx.notifier.notify(Notice::NewOrder {
        order_number: order.order_number.clone(),
        kind,
    });
    if let Some(to) = crate::confirm::safe_recipient(&r.email) {
        ctx.mailer.confirm(
            to,
            Confirmation::Order {
                order_number: order.order_number.clone(),
                kind,
                token: token.clone(),
            },
        );
    }
    Ok(json(
        201,
        &OrderCreated {
            order_number: order.order_number,
            status_token: token,
        },
    ))
}

async fn status(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: StatusRequest = parse_json(req)?;
    ctx.keys()?;
    ctx.rate_limit(req, "status", LIMIT_STATUS).await?;
    let row = ctx.order_by_token(&r.token).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}

/// Checks the request and answers at once. The answer is the same whether or not anything
/// matched, and the search and any email happen after it has gone out (see [`Job`]), so neither
/// the answer nor its timing tells the caller whether the email has orders here.
async fn lookup(ctx: &Ctx<'_>, req: &ApiRequest) -> R<(ApiResponse, Option<Job>)> {
    let r: LookupRequest = parse_json(req)?;
    let (_, hk) = ctx.keys()?;
    ctx.rate_limit(req, "lookup", LIMIT_LOOKUP).await?;
    ctx.turnstile(
        req,
        &r.turnstile_token,
        orders::turnstile_action::ORDER_STATUS,
    )
    .await?;
    let answer = json(200, &LookupResponse { emailed: true });
    let order_number = if r.order_number.trim().is_empty() {
        None
    } else {
        match crypto::normalize_order_number(&r.order_number) {
            Some(n) => Some(n),
            // No order can match a malformed number.
            None => return Ok((answer, None)),
        }
    };
    let job = Job::StatusLinks(LinkRequest {
        email_hmac: crypto::email_hmac(hk, &r.email),
        order_number,
    });
    Ok((answer, Some(job)))
}

/// Fresh status links go only to the email on the orders, so whoever asked gets nothing.
async fn send_status_links(ctx: &Ctx<'_>, r: LinkRequest) -> R<()> {
    let given = r.email_hmac;
    let rows: Vec<OrderRow> = match &r.order_number {
        None => ctx
            .store
            .orders_by_email_hmac(&given)
            .await
            .map_err(store_err)?
            .into_iter()
            .filter(|row| !FeedbackWrite::CLOSED.contains(&row.order.status))
            .take(MAX_LOOKUP_ORDERS)
            .collect(),
        Some(n) => ctx
            .store
            .order_by_number(n)
            .await
            .map_err(store_err)?
            .into_iter()
            .collect(),
    };
    let rows: Vec<OrderRow> = rows
        .into_iter()
        .filter(|row| crypto::ct_eq(row.order.pii.email_hmac.as_bytes(), given.as_bytes()))
        .collect();
    let Some(first) = rows.first() else {
        return Ok(());
    };
    // Per address, so nobody can flood a customer's inbox.
    if ctx
        .rate_limit_key(
            &format!("email:{given}:lookup-mail"),
            LIMIT_LOOKUP_MAIL_PER_ORDER,
        )
        .await
        .is_err()
    {
        return Ok(());
    }
    let on_file = ctx.dec(&first.order.pii.email_enc)?;
    let Some(to) = crate::confirm::safe_recipient(&on_file) else {
        return Ok(());
    };
    let mut links = Vec::new();
    for row in &rows {
        // A new link replaces the old ones, so a link that went astray stops working.
        ctx.store.revoke_tokens(row.id).await.map_err(store_err)?;
        links.push((
            row.order.order_number.clone(),
            ctx.issue_token(row.id).await?,
        ));
    }
    ctx.mailer.confirm(to, Confirmation::StatusLinks { links });
    Ok(())
}

/// Saved prices, as stored (encrypted) on the order.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredInvoice {
    /// Rows saved before prices named their print proof.
    Items(Vec<InvoiceItem>),
    Quote(Quote),
}

/// Saved prices, with the print proof they were saved for (custom 3D prints only).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Quote {
    items: Vec<InvoiceItem>,
    proof_id: Option<i64>,
}

impl Quote {
    /// These prices if they were saved for this print proof, otherwise none.
    fn for_proof(self, proof_id: i64) -> Quote {
        if self.proof_id == Some(proof_id) && !self.items.is_empty() {
            self
        } else {
            Quote::default()
        }
    }
}

/// What a proof shows, for replacing an earlier proof with a new version.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProofKind {
    Picture,
    Model,
    Print,
}

impl ProofKind {
    fn of(content_type: &str) -> Self {
        match content_type {
            orders::MODEL_PROOF_TYPE => Self::Model,
            orders::PRINT_PROOF_TYPE => Self::Print,
            _ => Self::Picture,
        }
    }
}

/// The newest print proof of an order.
fn latest_print_proof(proofs: &[ProofMeta]) -> Option<i64> {
    proofs
        .iter()
        .filter(|p| p.content_type == orders::PRINT_PROOF_TYPE)
        .map(|p| p.id)
        .max()
}

async fn feedback(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: FeedbackRequest = parse_json_up_to(req, MAX_FEEDBACK_BYTES)?;
    let message = r.message.trim();
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(one_field(
            "message",
            &format!("Please keep this under {MAX_MESSAGE_CHARS} characters."),
        ));
    }
    if !r.approve && message.is_empty() {
        return Err(one_field("message", "Please write your feedback."));
    }
    if r.approve && r.proof_id.is_none() {
        return Err(one_field(
            "proof_id",
            "Please choose the proof you're approving.",
        ));
    }
    // Approving is signing the sales agreement, except for a 3D model: its print proof is
    // signed later, and only once the studio has saved its price. The proof's type is known only after the lookup below, so the signature is
    // checked there.
    let mut signature = if r.approve { r.signature.clone() } else { None };
    // The saved prices a print approval was checked against.
    let mut checked_invoice = None;
    ctx.keys()?;
    ctx.rate_limit(req, "feedback", LIMIT_FEEDBACK).await?;
    ctx.turnstile(
        req,
        &r.turnstile_token,
        orders::turnstile_action::ORDER_STATUS,
    )
    .await?;
    let row = ctx.order_by_token(&r.token).await?;
    let status = row.order.status;
    if FeedbackWrite::CLOSED.contains(&status) {
        return Err(error(
            409,
            "This order is closed, so it can't take new messages. Please reply to our email instead.",
        ));
    }
    let mut model_only = false;
    if let Some(pid) = r.proof_id {
        match ctx.store.proof_meta(pid).await.map_err(store_err)? {
            Some(p) if p.order_id == row.id && p.state == ProofState::Pending => {
                if r.approve && p.content_type == orders::MODEL_PROOF_TYPE {
                    // Approving the model only: the print proof, with the price, comes next.
                    model_only = true;
                    signature = None;
                } else if r.approve
                    && row.order.kind == OrderKind::Print3d
                    && p.content_type != orders::PRINT_PROOF_TYPE
                {
                    // A 3D print is signed only on its print proof, once the price is shown.
                    return Err(error(
                        409,
                        "This order is signed on the print proof, once its details and price are ready. You can approve the model now.",
                    ));
                } else if r.approve {
                    let problems = signature
                        .as_ref()
                        .map_or_else(|| SignatureInput::default().validate(), |s| s.validate());
                    if !problems.is_empty() {
                        return Err(field_error(problems));
                    }
                    if p.content_type == orders::PRINT_PROOF_TYPE {
                        // The model comes first: the print is sliced from the approved model.
                        let model_approved = ctx
                            .store
                            .proofs_for_order(row.id)
                            .await
                            .map_err(store_err)?
                            .iter()
                            .any(|m| {
                                m.content_type == orders::MODEL_PROOF_TYPE
                                    && m.state == ProofState::Approved
                            });
                        if !model_approved {
                            return Err(error(
                                409,
                                "Please approve the model first. You sign on the print proof after that.",
                            ));
                        }
                        // The customer signs for the price saved for this very proof.
                        if ctx.quote(&row.order.pii)?.for_proof(pid).items.is_empty() {
                            return Err(error(
                                409,
                                "The price for this print isn't ready yet. Please check back soon.",
                            ));
                        }
                        checked_invoice = Some(row.order.pii.invoice_enc.as_str());
                    }
                }
            }
            Some(p) if p.order_id == row.id => {
                return Err(error(409, "That proof has already been answered."));
            }
            _ => return Err(error(404, "We couldn't find that proof.")),
        }
        if FeedbackWrite::DECIDED.contains(&status) {
            return Err(error(
                409,
                "Your order is already finished, so proofs can't be changed now. Send us a message instead.",
            ));
        }
    }
    let now = ctx.now();
    let msg = (!message.is_empty())
        .then(|| -> R<MessageRow> {
            Ok(MessageRow {
                id: 0,
                order_id: row.id,
                created_at: now.clone(),
                author: Author::Customer,
                proof_id: r.proof_id,
                body_enc: ctx.enc(message)?,
            })
        })
        .transpose()?;
    let proof = r.proof_id.map(|pid| {
        let state = if r.approve {
            ProofState::Approved
        } else {
            ProofState::ChangesRequested
        };
        (pid, state)
    });
    // Approving starts production (In progress, which sends the invoice). Asking for changes
    // on a proof that was waiting moves the order back to Confirmed while the studio revises.
    let next = proof.and(match status {
        // The studio slices the approved model next, so it's back with them.
        OrderStatus::AwaitingFeedback if model_only => Some(OrderStatus::Confirmed),
        _ if model_only => None,
        _ if r.approve => Some(OrderStatus::InProgress),
        OrderStatus::AwaitingFeedback => Some(OrderStatus::Confirmed),
        _ => None,
    });
    let signature_enc = signature
        .map(|sig| -> R<String> {
            let rec = SignatureRecord {
                mode: sig.mode,
                name: sig.name.trim().to_string(),
                strokes: if sig.mode == SignatureMode::Drawn {
                    sig.strokes
                } else {
                    vec![]
                },
                signed_at: now.clone(),
                proof_id: r.proof_id,
            };
            ctx.enc(&serde_json::to_string(&rec).map_err(|e| internal("json", e))?)
        })
        .transpose()?;
    let moved = next.filter(|s| *s != status).map(|to| (status, to));
    let write = FeedbackWrite {
        order_id: row.id,
        message: msg.as_ref(),
        proof,
        status: moved,
        signature_enc: signature_enc.as_deref(),
        invoice_enc: checked_invoice,
        clear_proof_type: None,
        now: &now,
    };
    if !ctx.store.apply_feedback(&write).await.map_err(store_err)? {
        return Err(error(
            409,
            "Your order changed while you were writing. Please reload the page and try again.",
        ));
    }
    ctx.notifier.notify(Notice::Feedback {
        order_number: row.order.order_number.clone(),
        what: match (r.proof_id, r.approve) {
            (Some(_), true) => FeedbackKind::Approved,
            (Some(_), false) => FeedbackKind::ChangesRequested,
            (None, _) => FeedbackKind::Message,
        },
    });
    if matches!(moved, Some((_, OrderStatus::InProgress))) {
        ctx.started(&row.order.order_number).await?;
    }
    let row = ctx.reload(&row.order.order_number).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}

/// The customer's cancellation period runs [`orders::agreement::CANCELLATION_DAYS`] from
/// signing the sales agreement (approving a proof); before that they may cancel at any time.
/// Returns (may cancel now, when the period ends once signed). A closed order can't be
/// cancelled, and neither can one whose signing time isn't RFC 3339 (only by email then).
fn cancel_window(row: &OrderRow, now: &str) -> (bool, Option<String>) {
    if FeedbackWrite::CLOSED.contains(&row.order.status) {
        return (false, None);
    }
    match &row.signed_at {
        None => (true, None),
        Some(signed) => {
            let until = add_days(signed, orders::agreement::CANCELLATION_DAYS);
            (until.as_deref().is_some_and(|u| now < u), until)
        }
    }
}

/// The customer cancels their order within the cancellation period.
async fn cancel(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: CancelRequest = parse_json(req)?;
    ctx.keys()?;
    ctx.rate_limit(req, "feedback", LIMIT_FEEDBACK).await?;
    ctx.turnstile(
        req,
        &r.turnstile_token,
        orders::turnstile_action::ORDER_STATUS,
    )
    .await?;
    let row = ctx.order_by_token(&r.token).await?;
    let status = row.order.status;
    if FeedbackWrite::CLOSED.contains(&status) {
        return Err(error(
            409,
            "This order is already closed, so it can't be cancelled.",
        ));
    }
    let now = ctx.now();
    match cancel_window(&row, &now) {
        (true, _) => {}
        (false, Some(until)) => {
            return Err(error(
                409,
                &format!(
                    "The cancellation period for this order ended on {}. Please send us a message instead.",
                    orders::agreement::long_date(&until[..10])
                ),
            ));
        }
        (false, None) => {
            return Err(error(
                409,
                "This order can't be cancelled here. Please send us a message instead.",
            ));
        }
    }
    let write = FeedbackWrite {
        order_id: row.id,
        message: None,
        proof: None,
        status: Some((status, OrderStatus::Cancelled)),
        signature_enc: None,
        invoice_enc: None,
        // 3D proofs are the customer's design files: they go as soon as the order closes, in the
        // same write, so a cancelled order never keeps them.
        clear_proof_type: Some(orders::MODEL_PROOF_TYPE),
        now: &now,
    };
    if !ctx.store.apply_feedback(&write).await.map_err(store_err)? {
        return Err(error(
            409,
            "Your order changed in the meantime. Please reload the page and try again.",
        ));
    }
    ctx.notifier.notify(Notice::Cancelled {
        order_number: row.order.order_number.clone(),
    });
    let row = ctx.reload(&row.order.order_number).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}

async fn customer_proof(ctx: &Ctx<'_>, req: &ApiRequest, id: &str) -> R<ApiResponse> {
    ctx.keys()?;
    ctx.rate_limit(req, "proof", LIMIT_PROOF_FETCH).await?;
    let not_found = || error(404, "We couldn't find that proof.");
    let id: i64 = id.parse().map_err(|_| not_found())?;
    let row = ctx
        .order_by_token(req.get_header("x-order-token").unwrap_or(""))
        .await
        .map_err(|_| not_found())?;
    let meta = match ctx.store.proof_meta(id).await.map_err(store_err)? {
        Some(m) if m.order_id == row.id => m,
        _ => return Err(not_found()),
    };
    ctx.proof_image(&meta).await
}

async fn submit_inquiry(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: InquiryRequest = parse_json(req)?;
    if !r.honeypot.trim().is_empty() {
        let reference = crypto::new_inquiry_reference().map_err(|e| internal("random", e))?;
        return Ok(json(201, &InquiryCreated { reference }));
    }
    let problems = r.validate();
    if !problems.is_empty() {
        return Err(field_error(problems));
    }
    ctx.keys()?;
    ctx.rate_limit(req, "inquiry", LIMIT_INQUIRY).await?;
    ctx.turnstile(req, &r.turnstile_token, orders::turnstile_action::INQUIRY)
        .await?;
    let now = ctx.now();
    let mut q = NewInquiry {
        reference: String::new(),
        created_at: now,
        status: InquiryStatus::New,
        pii: InquiryPii {
            name_enc: ctx.enc(r.name.trim())?,
            email_enc: ctx.enc(r.email.trim())?,
            company_enc: ctx.enc(r.company.trim())?,
            website_enc: ctx.enc(r.website.trim())?,
            budget_enc: ctx.enc(r.budget.trim())?,
            timeline_enc: ctx.enc(r.timeline.trim())?,
            message_enc: ctx.enc(r.message.trim())?,
            admin_notes_enc: ctx.enc("")?,
        },
    };
    for _ in 0..5 {
        q.reference = crypto::new_inquiry_reference().map_err(|e| internal("random", e))?;
        match ctx.store.insert_inquiry(&q).await {
            Ok(_) => {
                ctx.notifier.notify(Notice::NewInquiry {
                    reference: q.reference.clone(),
                });
                if let Some(to) = crate::confirm::safe_recipient(&r.email) {
                    ctx.mailer.confirm(
                        to,
                        Confirmation::Inquiry {
                            reference: q.reference.clone(),
                        },
                    );
                }
                return Ok(json(
                    201,
                    &InquiryCreated {
                        reference: q.reference,
                    },
                ));
            }
            Err(StoreError::Conflict) => continue,
            Err(e) => return Err(store_err(e)),
        }
    }
    Err(internal("inquiry reference", "five collisions in a row"))
}

// ---- admin -------------------------------------------------------------------------------------

/// "https://example.com:8787" -> "example.com".
fn host_of(origin: &str) -> &str {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    rest.split([':', '/']).next().unwrap_or(rest)
}

/// Whether this Access login may use the admin API. With no ADMIN_EMAILS set, the Access
/// application's own policy is the only check, and each call says so in the log.
fn is_listed_admin(admins: &[String], email: Option<&str>) -> bool {
    if admins.is_empty() {
        log("ADMIN_EMAILS is not set; accepting any login Cloudflare Access lets in");
        return true;
    }
    email
        .map(|e| e.trim().to_ascii_lowercase())
        .is_some_and(|e| admins.contains(&e))
}

/// Whether a state-changing admin call came from this site's own pages. Browsers send
/// Sec-Fetch-Site; older ones send at least Origin. A request with neither is refused.
fn same_site_request(req: &ApiRequest, origin: &str) -> bool {
    match req.get_header("sec-fetch-site") {
        Some(site) => site == "same-origin",
        None => req
            .get_header("origin")
            .is_some_and(|o| !origin.is_empty() && o == origin),
    }
}

async fn admin(ctx: &Ctx<'_>, req: &ApiRequest, m: &str, segs: &[&str]) -> R<ApiResponse> {
    let cfg = ctx.config;
    let claims = match access::verify(
        req.get_header("cf-access-jwt-assertion"),
        cfg.access_aud.as_deref(),
        cfg.access_team_domain.as_deref(),
        ctx.clock.now_ms(),
        ctx.jwks,
        ctx.jwks_cache,
    )
    .await
    {
        Ok(claims) => claims,
        Err(e) => {
            if e == access::AccessError::NotConfigured {
                log("admin refused: ACCESS_AUD or ACCESS_TEAM_DOMAIN is not set");
            }
            return Err(error(403, "Forbidden."));
        }
    };
    if !is_listed_admin(&cfg.admin_emails, claims.email.as_deref()) {
        log("admin refused: the Access login is not in ADMIN_EMAILS");
        return Err(error(403, "Forbidden."));
    }
    // Belt and braces against cross-site requests riding on the Access cookie.
    if m != "GET" && !same_site_request(req, ctx.origin) {
        return Err(error(403, "Forbidden."));
    }
    ctx.keys()?;
    let is_json = || {
        req.get_header("content-type").is_some_and(|c| {
            c.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
    };
    match (m, segs) {
        (_, ["analytics", rest @ ..]) => crate::analytics::admin(ctx, req, m, rest).await,
        ("GET", ["orders"]) => admin_list(ctx, req).await,
        ("GET", ["orders", n]) => Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?)),
        ("PATCH", ["orders", n]) if is_json() => admin_update(ctx, req, n).await,
        ("POST", ["orders", n, "messages"]) if is_json() => admin_message(ctx, req, n).await,
        ("POST", ["orders", n, "proofs"]) if is_json() => admin_upload_proof(ctx, req, n).await,
        ("DELETE", ["orders", n, "proofs", id]) => admin_remove_proof(ctx, n, id).await,
        ("POST", ["orders", n, "revoke-links"]) => {
            let row = ctx.reload(n).await?;
            ctx.store.revoke_tokens(row.id).await.map_err(store_err)?;
            Ok(json(200, &ctx.admin_detail(&row).await?))
        }
        ("DELETE", ["orders", n]) => {
            let row = ctx.reload(n).await?;
            ctx.store.delete_order(row.id).await.map_err(store_err)?;
            Ok(ApiResponse {
                status: 204,
                headers: base_headers("text/plain; charset=utf-8"),
                body: Vec::new(),
            })
        }
        ("GET", ["proofs", id]) => {
            let id: i64 = id.parse().map_err(|_| error(404, "No such proof."))?;
            let meta = ctx
                .store
                .proof_meta(id)
                .await
                .map_err(store_err)?
                .ok_or_else(|| error(404, "No such proof."))?;
            ctx.proof_image(&meta).await
        }
        ("POST", ["orders", n, "invoice"]) => {
            let row = ctx.reload(n).await?;
            if ctx.config.seller.is_none() {
                return Err(error(
                    409,
                    "Set the SELLER_NAME, SELLER_ADDRESS and SELLER_IBAN secrets in Cloudflare first.",
                ));
            }
            if !ctx.send_invoice(&row).await? {
                return Err(error(
                    409,
                    "Add the prices first (and check the customer's email address).",
                ));
            }
            Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
        }
        ("GET", ["blocked-days"]) => Ok(json(
            200,
            &ctx.store
                .blocked_days(&ctx.today())
                .await
                .map_err(store_err)?,
        )),
        ("PUT" | "DELETE", ["blocked-days", day]) => {
            let day = day.trim();
            if day.len() != 10 || orders::form::parse_date(day).is_none() {
                return Err(error(400, "Use a date like 2026-12-24."));
            }
            if m == "PUT" {
                if day < ctx.today().as_str() {
                    return Err(error(400, "That day is in the past."));
                }
                ctx.store
                    .block_day(day, &ctx.now())
                    .await
                    .map_err(store_err)?;
            } else {
                ctx.store.unblock_day(day).await.map_err(store_err)?;
            }
            Ok(json(
                200,
                &ctx.store
                    .blocked_days(&ctx.today())
                    .await
                    .map_err(store_err)?,
            ))
        }
        ("GET", ["prices"]) => Ok(json(200, &ctx.price_list().await?)),
        ("PUT", ["prices"]) if is_json() => {
            let p: PriceList = parse_json(req)?;
            let problems = p.validate();
            if !problems.is_empty() {
                return Err(error(400, &problems.join(" ")));
            }
            let v = serde_json::to_string(&p).map_err(|e| internal("json", e))?;
            ctx.store
                .set_setting(PRICE_LIST_KEY, &v, &ctx.now())
                .await
                .map_err(store_err)?;
            Ok(json(200, &p))
        }
        ("PUT", ["gallery"]) if is_json() => admin_save_gallery(ctx, req).await,
        ("POST", ["gallery", "images"]) if is_json() => admin_upload_gallery_image(ctx, req).await,
        ("POST", ["rotate-keys"]) => rotate(ctx).await,
        ("GET", ["inquiries"]) => admin_list_inquiries(ctx, req).await,
        ("GET", ["inquiries", r]) => Ok(json(
            200,
            &inquiry_detail(ctx, &reload_inquiry(ctx, r).await?)?,
        )),
        ("PATCH", ["inquiries", r]) if is_json() => admin_update_inquiry(ctx, req, r).await,
        ("DELETE", ["inquiries", r]) => {
            let row = reload_inquiry(ctx, r).await?;
            ctx.store.delete_inquiry(row.id).await.map_err(store_err)?;
            Ok(ApiResponse {
                status: 204,
                headers: base_headers("text/plain; charset=utf-8"),
                body: Vec::new(),
            })
        }
        ("PUT", ["prices"] | ["gallery"])
        | ("POST", ["gallery", "images"])
        | ("PATCH", ["orders", _] | ["inquiries", _])
        | ("POST", ["orders", _, "messages"] | ["orders", _, "proofs"]) => Err(error(
            415,
            "Please send JSON (content-type: application/json).",
        )),
        _ => Err(error(404, "Not found.")),
    }
}

async fn admin_list(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let status = match req.query_param("status").filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => Some(OrderStatus::parse(&s).ok_or_else(|| error(400, "Unknown status."))?),
    };
    let mut out = Vec::new();
    for row in ctx.store.list_orders(status).await.map_err(store_err)? {
        let o = &row.order;
        out.push(AdminOrderSummary {
            order_number: o.order_number.clone(),
            kind: o.kind,
            status: o.status,
            created_at: o.created_at.clone(),
            needed_by: o.needed_by.clone(),
            name: ctx.dec(&o.pii.name_enc)?,
            rush: o.rush,
        });
    }
    Ok(json(200, &out))
}

async fn admin_update(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    let u: AdminUpdate = parse_json(req)?;
    let row = ctx.reload(n).await?;
    let now = ctx.now();
    if let Some(notes) = &u.admin_notes
        && notes.chars().count() > MAX_ADMIN_NOTES_CHARS
    {
        return Err(one_field(
            "admin_notes",
            &format!("Please keep notes under {MAX_ADMIN_NOTES_CHARS} characters."),
        ));
    }
    if let Some(items) = &u.invoice_items {
        let problems = validate_invoice_items(items);
        if !problems.is_empty() {
            return Err(field_error(
                problems
                    .into_iter()
                    .map(|m| FieldError::new("invoice_items", m))
                    .collect(),
            ));
        }
    }
    // One order a day: confirming onto a day another order holds (or a blocked day) needs a
    // deliberate second click.
    if let Some(s) = u.status
        && DATE_HOLDING.contains(&s)
        && !DATE_HOLDING.contains(&row.order.status)
        && !u.allow_double_booking
        && let Some(other) = ctx
            .day_taken_by(&row.order.needed_by, &row.order.order_number)
            .await?
    {
        let msg = if other == "blocked" {
            format!(
                "{} is blocked in the calendar. Confirm anyway?",
                orders::agreement::long_date(&row.order.needed_by)
            )
        } else {
            format!(
                "Order {other} already holds {}. Confirm anyway?",
                orders::agreement::long_date(&row.order.needed_by)
            )
        };
        return Err(error(409, &msg));
    }
    if let Some(notes) = &u.admin_notes {
        ctx.store
            .set_admin_notes(row.id, &ctx.enc(notes)?, &now)
            .await
            .map_err(store_err)?;
    }
    if let Some(items) = &u.invoice_items {
        let items: Vec<InvoiceItem> = items
            .iter()
            .map(|it| InvoiceItem {
                description: it.description.trim().to_string(),
                ..it.clone()
            })
            .collect();
        // A custom print's prices are for its latest print proof.
        let proof_id = if row.order.kind == OrderKind::Print3d {
            latest_print_proof(
                &ctx.store
                    .proofs_for_order(row.id)
                    .await
                    .map_err(store_err)?,
            )
        } else {
            None
        };
        let enc = if items.is_empty() {
            String::new()
        } else {
            let stored = StoredInvoice::Quote(Quote { items, proof_id });
            ctx.enc(&serde_json::to_string(&stored).map_err(|e| internal("json", e))?)?
        };
        ctx.store
            .set_invoice(row.id, &enc, &now)
            .await
            .map_err(store_err)?;
    }
    if let Some(s) = u.status {
        ctx.store
            .set_order_status(row.id, s, &now)
            .await
            .map_err(store_err)?;
        if FeedbackWrite::CLOSED.contains(&s) {
            // 3D proofs are the customer's design files: they go as soon as the order closes.
            ctx.store
                .clear_proof_data(row.id, orders::MODEL_PROOF_TYPE)
                .await
                .map_err(store_err)?;
        }
    }
    let status = u.status.unwrap_or(row.order.status);
    let became_started = status == OrderStatus::InProgress
        && (row.order.status != OrderStatus::InProgress || u.invoice_items.is_some());
    if became_started {
        // Moved to In progress, or prices added while it was: the invoice goes out once. Prices
        // saved without a status change don't nag the admin again.
        let fresh = ctx.reload(n).await?;
        if fresh.invoice_sent_at.is_none()
            && !ctx.send_invoice(&fresh).await?
            && row.order.status != OrderStatus::InProgress
        {
            ctx.notifier.notify(Notice::InvoiceWaiting {
                order_number: fresh.order.order_number.clone(),
            });
        }
    }
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}

async fn admin_message(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    let m: AdminMessage = parse_json(req)?;
    let body = m.body.trim();
    if body.is_empty() {
        return Err(one_field("body", "Please write a message."));
    }
    if body.chars().count() > MAX_MESSAGE_CHARS {
        return Err(one_field(
            "body",
            &format!("Please keep this under {MAX_MESSAGE_CHARS} characters."),
        ));
    }
    let row = ctx.reload(n).await?;
    let msg = MessageRow {
        id: 0,
        order_id: row.id,
        created_at: ctx.now(),
        author: Author::Studio,
        proof_id: None,
        body_enc: ctx.enc(body)?,
    };
    ctx.store.insert_message(&msg).await.map_err(store_err)?;
    Ok(json(200, &ctx.admin_detail(&row).await?))
}

/// The image type the bytes start with.
pub fn sniff_image(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Whether a 3D proof has the mesh header and at least the bytes its header promises (each
/// vertex 6 bytes, each triangle index at least 1). The viewer checks the rest as it reads.
pub fn mesh_looks_whole(data: &[u8]) -> bool {
    const HEADER: usize = 36;
    if data.len() < HEADER || &data[..4] != b"HHM1" {
        return false;
    }
    let u = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64;
    let (nv, nt) = (u(4), u(8));
    nv >= 3 && nt >= 1 && HEADER as u64 + nv * 6 + nt * 3 <= data.len() as u64
}

async fn admin_upload_proof(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    use base64::Engine as _;
    if req.body.len() > MAX_PROOF_UPLOAD_BYTES {
        return Err(error(413, "The image is too large."));
    }
    // Not parse_json: its cap is for small forms, and this carries an image.
    let up: AdminProofUpload = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    let max = orders::MAX_PROOF_BYTES;
    let declared = up.content_type.trim().to_ascii_lowercase();
    let model = declared == orders::MODEL_PROOF_TYPE;
    let print = declared == orders::PRINT_PROOF_TYPE;
    if !model && !print && !matches!(declared.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return Err(error(
            415,
            "Proofs must be JPEG, PNG or WebP images, an STL model, or a sliced G-code file.",
        ));
    }
    let data = base64::engine::general_purpose::STANDARD
        .decode(up.data.trim())
        .map_err(|_| error(400, "We couldn't read the image."))?;
    // A print proof is only the slicer's numbers: stored in one fixed form.
    let data = if print {
        let p = serde_json::from_slice::<PrintProof>(&data)
            .ok()
            .filter(PrintProof::is_valid)
            .ok_or_else(|| {
                error(
                    400,
                    "The print details are damaged. Choose the G-code again.",
                )
            })?;
        serde_json::to_vec(&p).map_err(|e| internal("json", e))?
    } else {
        data
    };
    if data.len() > max {
        return Err(error(
            413,
            &format!(
                "The image is {:.1} MB; proofs can be at most {:.1} MB. Please shrink it (the admin page does this automatically) and try again.",
                data.len() as f64 / 1_000_000.0,
                max as f64 / 1_000_000.0
            ),
        ));
    }
    if data.is_empty() {
        return Err(error(400, "The image is empty."));
    }
    if print {
        // Checked above.
    } else if model {
        if !mesh_looks_whole(&data) {
            return Err(error(
                400,
                "The 3D proof is damaged. Please choose the STL again.",
            ));
        }
    } else if sniff_image(&data) != Some(declared.as_str()) {
        return Err(error(
            400,
            "The file isn't a valid image of the type it claims to be.",
        ));
    }
    let note = up.note.trim().to_string();
    if note.chars().count() > MAX_PROOF_NOTE_CHARS {
        return Err(one_field(
            "note",
            &format!("Please keep the note under {MAX_PROOF_NOTE_CHARS} characters."),
        ));
    }
    let row = ctx.reload(n).await?;
    if FeedbackWrite::CLOSED.contains(&row.order.status) {
        return Err(error(409, "This order is closed."));
    }
    // 3D print orders are checked as a model, then a sliced print; every other order as photos.
    match (
        row.order.kind == OrderKind::Print3d,
        ProofKind::of(&declared),
    ) {
        (true, ProofKind::Picture) => {
            return Err(error(
                400,
                "3D print orders take an STL model or a sliced .gcode or .bgcode file, not photos.",
            ));
        }
        (false, ProofKind::Model | ProofKind::Print) => {
            return Err(error(
                400,
                "STL and G-code proofs are only for 3D print orders. This order takes photos.",
            ));
        }
        _ => {}
    }
    let now = ctx.now();
    // The new proof replaces the earlier ones of its kind that weren't approved: one version
    // to look at, and less space used.
    let kind = ProofKind::of(&declared);
    let replaced: Vec<i64> = ctx
        .store
        .proofs_for_order(row.id)
        .await
        .map_err(store_err)?
        .into_iter()
        .filter(|p| p.state != ProofState::Approved && ProofKind::of(&p.content_type) == kind)
        .map(|p| p.id)
        .collect();
    let meta = ProofMeta {
        id: 0,
        order_id: row.id,
        created_at: now.clone(),
        note: ctx.enc(&note)?,
        state: ProofState::Pending,
        content_type: declared,
        size: data.len() as i64,
    };
    // Added before the old ones go, so a failure part-way leaves both rather than neither.
    ctx.store
        .insert_proof(&meta, &ctx.enc_bytes(&data)?)
        .await
        .map_err(store_err)?;
    ctx.store
        .delete_proofs(row.id, &replaced)
        .await
        .map_err(store_err)?;
    ctx.store
        .set_order_status(row.id, OrderStatus::AwaitingFeedback, &now)
        .await
        .map_err(store_err)?;
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}

/// Removes one of the order's proofs that the customer hasn't approved. Approved proofs are the
/// signed record and stay.
async fn admin_remove_proof(ctx: &Ctx<'_>, n: &str, id: &str) -> R<ApiResponse> {
    let row = ctx.reload(n).await?;
    let id: i64 = id.parse().map_err(|_| error(404, "No such proof."))?;
    let proof = ctx
        .store
        .proofs_for_order(row.id)
        .await
        .map_err(store_err)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| error(404, "No such proof."))?;
    if proof.state == ProofState::Approved {
        return Err(error(
            409,
            "The customer approved this proof, so it stays as the signed record.",
        ));
    }
    ctx.store
        .delete_proofs(row.id, &[id])
        .await
        .map_err(store_err)?;
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}

// ---- gallery -----------------------------------------------------------------------------------

/// The id in `/api/gallery/{id}`.
fn gallery_image_id(src: &str) -> Option<i64> {
    let id = src.strip_prefix("/api/gallery/")?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// A photo that ships with the site: `/assets/hoksi/gallery/` and a plain file name.
fn is_site_gallery_photo(src: &str) -> bool {
    let Some(name) = src.strip_prefix("/assets/hoksi/gallery/") else {
        return false;
    };
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && matches!(ext, "jpg" | "jpeg" | "png" | "webp")
}

async fn gallery_image(ctx: &Ctx<'_>, id: &str) -> R<ApiResponse> {
    let not_found = || error(404, "No such photo.");
    let id = gallery_image_id(&format!("/api/gallery/{id}")).ok_or_else(not_found)?;
    let (content_type, data) = ctx
        .store
        .gallery_image(id)
        .await
        .map_err(store_err)?
        .ok_or_else(not_found)?;
    Ok(public_image(&content_type, data))
}

async fn admin_upload_gallery_image(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    use base64::Engine as _;
    if req.body.len() > MAX_PROOF_UPLOAD_BYTES {
        return Err(error(413, "The image is too large."));
    }
    let up: GalleryUpload = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    let declared = up.content_type.trim().to_ascii_lowercase();
    let data = base64::engine::general_purpose::STANDARD
        .decode(up.data.trim())
        .map_err(|_| error(400, "We couldn't read the image."))?;
    if data.len() > orders::MAX_PROOF_BYTES {
        return Err(error(
            413,
            &format!(
                "Gallery photos can be at most {:.1} MB. Please shrink it (the admin page does this automatically).",
                orders::MAX_PROOF_BYTES as f64 / 1_000_000.0
            ),
        ));
    }
    if data.is_empty() || sniff_image(&data) != Some(declared.as_str()) {
        return Err(error(400, "The file isn't a JPEG, PNG or WebP image."));
    }
    let id = ctx
        .store
        .insert_gallery_image(&ctx.now(), &declared, &data)
        .await
        .map_err(store_err)?;
    Ok(json(
        201,
        &GalleryImageCreated {
            src: format!("/api/gallery/{id}"),
        },
    ))
}

/// Saves the whole gallery (order, titles, descriptions) and deletes uploaded images it no
/// longer lists.
async fn admin_save_gallery(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    // Not parse_json: 40 photos with long descriptions can pass its cap for small forms.
    if req.body.len() > 128 * 1024 {
        return Err(error(413, "The request is too large."));
    }
    let photos: Vec<GalleryPhoto> = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    if photos.len() > MAX_GALLERY_PHOTOS {
        return Err(error(
            400,
            &format!("The gallery can hold at most {MAX_GALLERY_PHOTOS} photos."),
        ));
    }
    let stored = ctx.store.gallery_image_ids().await.map_err(store_err)?;
    let mut problems = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut kept = std::collections::HashSet::new();
    for (i, p) in photos.iter().enumerate() {
        let n = i + 1;
        problems.extend(p.problems(n));
        if !seen.insert(p.src.as_str()) {
            problems.push(format!("Photo {n} is in the gallery twice."));
        }
        match gallery_image_id(&p.src) {
            Some(id) if stored.contains(&id) => {
                kept.insert(id);
            }
            Some(_) => problems.push(format!("Photo {n}: that upload is gone. Upload it again.")),
            None if is_site_gallery_photo(&p.src) => {}
            None => problems.push(format!("Photo {n}: unknown photo.")),
        }
    }
    if !problems.is_empty() {
        return Err(error(400, &problems.join(" ")));
    }
    let photos: Vec<GalleryPhoto> = photos
        .into_iter()
        .map(|p| GalleryPhoto {
            title: p.title.trim().to_string(),
            alt: p.alt.trim().to_string(),
            ..p
        })
        .collect();
    let v = serde_json::to_string(&photos).map_err(|e| internal("json", e))?;
    ctx.store
        .set_setting(GALLERY_KEY, &v, &ctx.now())
        .await
        .map_err(store_err)?;
    for id in stored.into_iter().filter(|id| !kept.contains(id)) {
        ctx.store
            .delete_gallery_image(id)
            .await
            .map_err(store_err)?;
    }
    Ok(json(200, &photos))
}

async fn reload_inquiry(ctx: &Ctx<'_>, r: &str) -> R<InquiryRow> {
    let not_found = || error(404, "No such inquiry.");
    let r = crypto::normalize_inquiry_reference(r).ok_or_else(not_found)?;
    ctx.store
        .inquiry_by_reference(&r)
        .await
        .map_err(store_err)?
        .ok_or_else(not_found)
}

fn inquiry_detail(ctx: &Ctx<'_>, row: &InquiryRow) -> R<AdminInquiryDetail> {
    let q = &row.inquiry;
    Ok(AdminInquiryDetail {
        reference: q.reference.clone(),
        created_at: q.created_at.clone(),
        company: ctx.dec(&q.pii.company_enc)?,
        name: ctx.dec(&q.pii.name_enc)?,
        status: q.status,
        email: ctx.dec(&q.pii.email_enc)?,
        website: ctx.dec(&q.pii.website_enc)?,
        budget: ctx.dec(&q.pii.budget_enc)?,
        timeline: ctx.dec(&q.pii.timeline_enc)?,
        message: ctx.dec(&q.pii.message_enc)?,
        admin_notes: ctx.dec(&q.pii.admin_notes_enc)?,
    })
}

async fn admin_list_inquiries(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let status = match req.query_param("status").filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => Some(InquiryStatus::parse(&s).ok_or_else(|| error(400, "Unknown status."))?),
    };
    let mut out = Vec::new();
    for row in ctx.store.list_inquiries(status).await.map_err(store_err)? {
        let q = &row.inquiry;
        out.push(AdminInquirySummary {
            reference: q.reference.clone(),
            created_at: q.created_at.clone(),
            company: ctx.dec(&q.pii.company_enc)?,
            name: ctx.dec(&q.pii.name_enc)?,
            status: q.status,
        });
    }
    Ok(json(200, &out))
}

async fn admin_update_inquiry(ctx: &Ctx<'_>, req: &ApiRequest, r: &str) -> R<ApiResponse> {
    let u: AdminInquiryUpdate = parse_json(req)?;
    let row = reload_inquiry(ctx, r).await?;
    let now = ctx.now();
    if let Some(notes) = &u.admin_notes {
        if notes.chars().count() > MAX_ADMIN_NOTES_CHARS {
            return Err(one_field(
                "admin_notes",
                &format!("Please keep notes under {MAX_ADMIN_NOTES_CHARS} characters."),
            ));
        }
        ctx.store
            .set_inquiry_admin_notes(row.id, &ctx.enc(notes)?, &now)
            .await
            .map_err(store_err)?;
    }
    if let Some(s) = u.status {
        ctx.store
            .set_inquiry_status(row.id, s, &now)
            .await
            .map_err(store_err)?;
    }
    Ok(json(
        200,
        &inquiry_detail(ctx, &reload_inquiry(ctx, r).await?)?,
    ))
}

/// Re-encrypts rows that aren't on the current key (or whose email HMAC isn't from the current
/// HMAC key), at most [`ROTATE_BATCH`] per call. Returns how many rows it rewrote.
async fn rotate(ctx: &Ctx<'_>) -> R<ApiResponse> {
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
            ctx.store
                .set_order_pii(row.id, &new)
                .await
                .map_err(store_err)?;
            orders_n += 1;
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
                ctx.store
                    .set_proof_crypto(p.id, &note_enc, &data_enc)
                    .await
                    .map_err(store_err)?;
                proofs_n += 1;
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
                ctx.store
                    .set_inquiry_pii(row.id, &new)
                    .await
                    .map_err(store_err)?;
                inquiries_n += 1;
                budget -= 1;
            }
        }
    }
    Ok(json(
        200,
        &RotateReport {
            orders: orders_n,
            messages: messages_n,
            proofs: proofs_n,
            inquiries: inquiries_n,
            done: budget > 0,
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
