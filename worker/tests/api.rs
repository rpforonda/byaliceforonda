//! End-to-end tests of the `/api/*` handlers with the in-memory store and fakes.

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use orders::api::*;
use orders::form::*;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde_json::{Value, json};
use sha2::Sha256;
use std::sync::OnceLock;
use worker_api::access::{JwksCache, JwksSource};
use worker_api::confirm::{Confirmation, Mailer};
use worker_api::crypto::Keyring;
use worker_api::handlers::{self, Config, Ctx};
use worker_api::http::{ApiRequest, ApiResponse};
use worker_api::memory::MemoryStore;
use worker_api::notify::{Notice, Notifier};
use worker_api::time::FixedClock;
use worker_api::turnstile::FakeTurnstile;

const TEAM: &str = "hoksi.cloudflareaccess.com";
const AUD: &str = "aud-tag-123";
const PASS: &str = "turnstile-ok";
/// 2026-12-02T09:00:00Z
const NOW_MS: i64 = 1_796_202_000_000;

fn keypair() -> &'static (RsaPrivateKey, RsaPrivateKey) {
    static K: OnceLock<(RsaPrivateKey, RsaPrivateKey)> = OnceLock::new();
    K.get_or_init(|| {
        let mut rng = rand_core::OsRng;
        (
            RsaPrivateKey::new(&mut rng, 2048).unwrap(),
            RsaPrivateKey::new(&mut rng, 2048).unwrap(),
        )
    })
}

struct FakeJwks {
    calls: std::cell::Cell<u32>,
}

#[async_trait(?Send)]
impl JwksSource for FakeJwks {
    async fn fetch(&self, url: &str) -> Result<String, String> {
        assert_eq!(url, format!("https://{TEAM}/cdn-cgi/access/certs"));
        self.calls.set(self.calls.get() + 1);
        let public = RsaPublicKey::from(&keypair().0);
        let b = |v: &rsa::BigUint| URL_SAFE_NO_PAD.encode(v.to_bytes_be());
        Ok(json!({ "keys": [
            { "kid": "other", "kty": "RSA", "alg": "RS256", "n": "AQAB", "e": "AQAB" },
            { "kid": "k1", "kty": "RSA", "alg": "RS256", "n": b(public.n()), "e": b(public.e()) }
        ]})
        .to_string())
    }

    /// What Web Crypto does in the Worker, with the rsa crate.
    async fn verify_rs256(
        &self,
        n: &str,
        e: &str,
        data: &[u8],
        sig: &[u8],
    ) -> Result<bool, String> {
        use rsa::pkcs1v15::{Signature, VerifyingKey};
        use rsa::signature::Verifier;
        let d = |s: &str| URL_SAFE_NO_PAD.decode(s).map_err(|e| e.to_string());
        let key = RsaPublicKey::new(
            rsa::BigUint::from_bytes_be(&d(n)?),
            rsa::BigUint::from_bytes_be(&d(e)?),
        )
        .map_err(|e| e.to_string())?;
        Ok(Signature::try_from(sig)
            .is_ok_and(|s| VerifyingKey::<Sha256>::new(key).verify(data, &s).is_ok()))
    }
}

fn jwt_with(key: &RsaPrivateKey, kid: &str, claims: Value) -> String {
    let h = URL_SAFE_NO_PAD.encode(json!({ "alg": "RS256", "kid": kid, "typ": "JWT" }).to_string());
    let p = URL_SAFE_NO_PAD.encode(claims.to_string());
    let sig = SigningKey::<Sha256>::new(key.clone()).sign(format!("{h}.{p}").as_bytes());
    format!("{h}.{p}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
}

fn claims() -> Value {
    let now = NOW_MS / 1000;
    json!({ "aud": [AUD], "iss": format!("https://{TEAM}"), "exp": now + 600, "nbf": now - 10, "iat": now - 10, "email": "studio@example.com" })
}

fn good_jwt() -> String {
    jwt_with(&keypair().0, "k1", claims())
}

struct TestEnv {
    store: MemoryStore,
    turnstile: FakeTurnstile,
    jwks: FakeJwks,
    cache: JwksCache,
    clock: FixedClock,
    config: Config,
    notices: Recorder,
    mails: MailRecorder,
    http: FakeHttp,
}

/// Answers requests whose URL (and form) contains every needle of a route; records each URL.
#[derive(Default)]
struct FakeHttp {
    routes: std::cell::RefCell<Vec<(Vec<&'static str>, u16, String)>>,
    seen: std::cell::RefCell<Vec<String>>,
}

impl FakeHttp {
    fn on(&self, needles: &[&'static str], status: u16, body: Value) {
        self.routes
            .borrow_mut()
            .push((needles.to_vec(), status, body.to_string()));
    }
}

#[async_trait(?Send)]
impl worker_api::analytics::HttpClient for FakeHttp {
    async fn request(
        &self,
        r: worker_api::analytics::HttpRequest<'_>,
    ) -> Result<(u16, String), String> {
        use worker_api::analytics::Body;
        let mut full = format!("{} {}", r.method, r.url);
        match &r.body {
            Body::None => {}
            Body::Form(f) => full.push_str(&format!(" {}", worker_api::analytics::enc_query(f))),
            Body::Json(j) => full.push_str(&format!(" {j}")),
        }
        if let Some(t) = r.bearer {
            full.push_str(&format!(" bearer={t}"));
        }
        self.seen.borrow_mut().push(full.clone());
        self.routes
            .borrow()
            .iter()
            .find(|(needles, _, _)| needles.iter().all(|n| full.contains(n)))
            .map(|(_, status, body)| (*status, body.clone()))
            .ok_or_else(|| format!("no fake for {full}"))
    }
}

#[derive(Default)]
struct Recorder(std::cell::RefCell<Vec<Notice>>);
impl Notifier for Recorder {
    fn notify(&self, n: Notice) {
        self.0.borrow_mut().push(n);
    }
}

#[derive(Default)]
struct MailRecorder(std::cell::RefCell<Vec<(String, Confirmation)>>);
impl Mailer for MailRecorder {
    fn confirm(&self, to: &str, c: Confirmation) {
        self.0.borrow_mut().push((to.to_string(), c));
    }
}

struct DroppingMailer;
impl Mailer for DroppingMailer {
    fn confirm(&self, _to: &str, _c: Confirmation) {}
}

fn sig_for(approve: bool) -> Option<SignatureInput> {
    approve.then(|| SignatureInput {
        mode: SignatureMode::Drawn,
        name: "Samira Test".into(),
        strokes: vec![vec![[10, 10], [40, 60], [90, 20]]],
    })
}

/// A random 32-byte key per slot, drawn once per test run, so no key is written in the source.
/// The same slot always gives the same key within a run.
fn test_key(slot: u8) -> [u8; 32] {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static KEYS: OnceLock<Mutex<HashMap<u8, [u8; 32]>>> = OnceLock::new();
    *KEYS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(slot)
        .or_insert_with(|| worker_api::crypto::random_bytes().unwrap())
}

fn ring(id: &str, slot: u8) -> Keyring {
    Keyring::new(id, &test_key(slot)).unwrap()
}

impl TestEnv {
    fn new() -> Self {
        TestEnv {
            store: MemoryStore::new(),
            turnstile: FakeTurnstile::accepting(PASS),
            jwks: FakeJwks {
                calls: Default::default(),
            },
            cache: JwksCache::new(),
            clock: FixedClock::new(NOW_MS),
            config: Config {
                keyring: Some(ring("1", 1)),
                hmac_key: Some(test_key(2).to_vec()),
                turnstile_site_key: "site-key".into(),
                access_aud: Some(AUD.into()),
                access_team_domain: Some(TEAM.into()),
                admin_emails: Vec::new(),
                seller: None,
                instagram: None,
                tiktok: None,
            },
            notices: Recorder::default(),
            mails: MailRecorder::default(),
            http: FakeHttp::default(),
        }
    }
    async fn call_with_mailer(&self, req: ApiRequest, mailer: &dyn Mailer) -> ApiResponse {
        let ctx = Ctx {
            store: &self.store,
            turnstile: &self.turnstile,
            jwks: &self.jwks,
            jwks_cache: &self.cache,
            clock: &self.clock,
            config: &self.config,
            notifier: &self.notices,
            mailer,
            analytics: Some(&self.store),
            http: &self.http,
            origin: "https://site.test",
        };
        let public_cache = req.method == "GET" && req.path == "/api/stats";
        let gallery_image = req.method == "GET" && req.path.starts_with("/api/gallery/");
        let res = handlers::handle(&ctx, &req.header("cf-connecting-ip", "203.0.113.7")).await;
        assert_eq!(res.get_header("x-content-type-options"), Some("nosniff"));
        let cache = res.get_header("cache-control").unwrap();
        if public_cache {
            assert_eq!(cache, "public, max-age=600");
        } else if gallery_image && res.status == 200 {
            assert_eq!(cache, "public, max-age=31536000, immutable");
        } else {
            assert!(cache.contains("no-store"));
        }
        res
    }
    async fn call(&self, req: ApiRequest) -> ApiResponse {
        self.call_with_mailer(req, &self.mails).await
    }
    async fn admin(&self, req: ApiRequest) -> ApiResponse {
        // as the admin page sends it; a header set by the test itself comes first and wins
        self.call(
            req.header("cf-access-jwt-assertion", &good_jwt())
                .header("sec-fetch-site", "same-origin"),
        )
        .await
    }
    async fn submit(&self, order: &OrderRequest) -> ApiResponse {
        self.call(ApiRequest::new("POST", "/api/orders").json(order))
            .await
    }
    async fn place(&self) -> OrderCreated {
        let r = self.submit(&banner()).await;
        assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
        serde_json::from_slice(&r.body).unwrap()
    }
    async fn status(&self, token: &str) -> ApiResponse {
        self.call(
            ApiRequest::new("POST", "/api/orders/status").json(&StatusRequest {
                token: token.into(),
            }),
        )
        .await
    }
    async fn purge(&self) -> worker_api::store::PurgeReport {
        let ctx = Ctx {
            store: &self.store,
            turnstile: &self.turnstile,
            jwks: &self.jwks,
            jwks_cache: &self.cache,
            clock: &self.clock,
            config: &self.config,
            notifier: &self.notices,
            mailer: &self.mails,
            analytics: Some(&self.store),
            http: &self.http,
            origin: "https://site.test",
        };
        handlers::purge(&ctx).await.unwrap()
    }
    fn dump(&self) -> String {
        format!("{:?}", self.store.state.borrow())
    }
}

fn banner() -> OrderRequest {
    OrderRequest {
        kind: Some(OrderKind::Banner),
        name: "Samira Testperson".into(),
        email: "Samira@Example.com".into(),
        phone: "+49 170 5550123".into(),
        address: "Musterstrasse 9, Stuttgart".into(),
        needed_by: "2027-01-20".into(),
        occasion: Some(Occasion::Birthday),
        banner_size: Some(BannerSize::M),
        design: "Dinosaurs, green and orange".into(),
        delivery: Some(Delivery::Delivery),
        payment: Some(Payment::Cash),
        photo_permission: Some(true),
        turnstile_token: PASS.into(),
        ..Default::default()
    }
}

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
];

fn proof_req(order: &str, content_type: &str, data: &[u8], note: &str) -> ApiRequest {
    use base64::Engine as _;
    ApiRequest::new("POST", &format!("/api/admin/orders/{order}/proofs")).json(&AdminProofUpload {
        note: note.into(),
        content_type: content_type.into(),
        data: base64::engine::general_purpose::STANDARD.encode(data),
    })
}

async fn upload(env: &TestEnv, order: &str) -> i64 {
    let r = env
        .admin(proof_req(order, "image/png", PNG, "First draft"))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    d.view.proofs.last().unwrap().id
}

#[tokio::test]
async fn config_endpoint() {
    let env = TestEnv::new();
    let r = env.call(ApiRequest::new("GET", "/api/config")).await;
    let c: PublicConfig = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        c,
        PublicConfig {
            turnstile_site_key: "site-key".into(),
            max_3d_print_colors: orders::MAX_3D_PRINT_COLORS
        }
    );
    assert_eq!(
        env.call(ApiRequest::new("DELETE", "/api/config"))
            .await
            .status,
        405
    );
    assert_eq!(
        env.call(ApiRequest::new("GET", "/api/nope")).await.status,
        404
    );
}

#[tokio::test]
async fn turnstile_rejection_stores_nothing() {
    let env = TestEnv::new();
    let r = env
        .submit(&OrderRequest {
            turnstile_token: "wrong".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(env.store.order_count(), 0);
    let r = env
        .submit(&OrderRequest {
            turnstile_token: "".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(env.store.order_count(), 0);
}

#[tokio::test]
async fn honeypot_pretends_and_stores_nothing() {
    let env = TestEnv::new();
    let r = env
        .submit(&OrderRequest {
            website: "http://spam".into(),
            turnstile_token: "".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 201);
    let c: OrderCreated = serde_json::from_slice(&r.body).unwrap();
    assert!(c.order_number.starts_with("HH-"));
    assert_eq!(env.store.order_count(), 0);
    assert_eq!(env.turnstile.calls.get(), 0);
    assert_eq!(env.status(&c.status_token).await.status, 404);
    assert!(env.notices.0.borrow().is_empty());
    assert!(env.mails.0.borrow().is_empty());
}

#[tokio::test]
async fn new_order_sends_one_notice_without_pii() {
    let env = TestEnv::new();
    let created = env.place().await;
    let notices = env.notices.0.borrow();
    assert_eq!(
        *notices,
        vec![Notice::NewOrder {
            order_number: created.order_number.clone(),
            kind: OrderKind::Banner,
        }]
    );
    let body = notices[0].body("https://example.workers.dev");
    let b = banner();
    for pii in [b.name.as_str(), b.email.as_str()] {
        assert!(!body.contains(pii), "notice leaks {pii}");
    }
}

#[tokio::test]
async fn new_order_sends_the_customer_one_confirmation() {
    let env = TestEnv::new();
    let created = env.place().await;
    let mails = env.mails.0.borrow();
    assert_eq!(
        *mails,
        vec![(
            banner().email.trim().to_string(),
            Confirmation::Order {
                order_number: created.order_number.clone(),
                kind: OrderKind::Banner,
                token: created.status_token.clone(),
            }
        )]
    );
}

#[tokio::test]
async fn valid_order_is_encrypted_and_status_hides_pii() {
    let env = TestEnv::new();
    let created = env.place().await;
    assert!(created.order_number.starts_with("HH-") && created.order_number.len() == 11);
    assert_eq!(env.store.order_count(), 1);
    let dump = env.dump();
    for plain in [
        "Samira",
        "amira@",
        "5550123",
        "Musterstrasse",
        "Dinosaurs",
        &created.status_token,
    ] {
        assert!(
            !dump.to_lowercase().contains(&plain.to_lowercase()),
            "{plain} stored in the clear"
        );
    }
    let row = env.store.state.borrow().orders[0].clone();
    assert!(row.order.pii.name_enc.starts_with("v1.1."));
    assert_eq!(
        row.order.pii.email_hmac,
        worker_api::crypto::email_hmac(&test_key(2), "samira@example.com")
    );

    let r = env.status(&created.status_token).await;
    assert_eq!(r.status, 200);
    let text = String::from_utf8_lossy(&r.body).to_string();
    for plain in [
        "Samira",
        "example.com",
        "5550123",
        "Musterstrasse",
        "Dinosaurs",
    ] {
        assert!(!text.contains(plain), "status view shows {plain}");
    }
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.order_number, created.order_number);
    assert_eq!(v.status, OrderStatus::Received);
    assert_eq!(v.created_at, "2026-12-02T09:00:00Z");
    assert_eq!(v.banner_size, Some(BannerSize::M));
    assert_eq!(env.status("not-a-token").await.status, 404);

    let d: AdminOrderDetail = serde_json::from_slice(
        &env.admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", created.order_number),
        ))
        .await
        .body,
    )
    .unwrap();
    assert_eq!(d.name, "Samira Testperson");
    assert_eq!(d.email, "Samira@Example.com");
    assert_eq!(d.address, "Musterstrasse 9, Stuttgart");
}

#[tokio::test]
async fn lookup_answers_alike_and_emails_additional_link() {
    let env = TestEnv::new();
    let created = env.place().await;
    let look = |n: &str, e: &str| {
        ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
            order_number: n.into(),
            email: e.into(),
            turnstile_token: PASS.into(),
        })
    };
    let mails_before = env.mails.0.borrow().len();
    let wrong_email = env
        .call(look(&created.order_number, "other@example.com"))
        .await;
    let wrong_number = env.call(look("HH-00000000", "samira@example.com")).await;
    let garbage = env.call(look("nonsense", "samira@example.com")).await;
    let ok = env
        .call(look(
            &created.order_number.to_lowercase(),
            "  SAMIRA@example.COM ",
        ))
        .await;
    for r in [&wrong_email, &wrong_number, &garbage, &ok] {
        assert_eq!(r.status, 200);
        assert_eq!(r.body, ok.body, "every lookup answers the same");
    }
    let t: LookupResponse = serde_json::from_slice(&ok.body).unwrap();
    assert!(t.emailed);
    assert!(!String::from_utf8_lossy(&ok.body).contains(&created.status_token));

    let (count, last) = {
        let mails = env.mails.0.borrow();
        (mails.len(), mails.last().cloned().unwrap())
    };
    assert_eq!(count, mails_before + 1, "only the match gets a mail");
    let (to, c) = last;
    assert_eq!(to, "Samira@Example.com", "sent to the address on the order");
    let Confirmation::StatusLinks { links } = c else {
        panic!("expected a status link, got {c:?}");
    };
    assert_eq!(links.len(), 1);
    let token = links[0].1.clone();
    assert_ne!(token, created.status_token);
    assert_eq!(env.status(&token).await.status, 200);
    assert_eq!(
        env.status(&created.status_token).await.status,
        200,
        "recovery must not revoke an existing link"
    );

    let bad_turnstile = env
        .call(
            ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
                order_number: created.order_number.clone(),
                email: "samira@example.com".into(),
                turnstile_token: "no".into(),
            }),
        )
        .await;
    assert_eq!(bad_turnstile.status, 403);
}

#[tokio::test]
async fn lookup_keeps_existing_link_when_mail_is_dropped() {
    let env = TestEnv::new();
    let created = env.place().await;
    let response = env
        .call_with_mailer(
            ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
                order_number: created.order_number.clone(),
                email: "samira@example.com".into(),
                turnstile_token: PASS.into(),
            }),
            &DroppingMailer,
        )
        .await;

    assert_eq!(response.status, 200);
    assert_eq!(env.status(&created.status_token).await.status, 200);
}

#[tokio::test]
async fn overlapping_lookups_keep_every_link_valid() {
    let env = TestEnv::new();
    let created = env.place().await;
    let look = || {
        ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
            order_number: created.order_number.clone(),
            email: "samira@example.com".into(),
            turnstile_token: PASS.into(),
        })
    };
    let mails_before = env.mails.0.borrow().len();

    let (first, second) = tokio::join!(env.call(look()), env.call(look()));

    assert_eq!(first.status, 200);
    assert_eq!(second.status, 200);
    let tokens: Vec<String> = env
        .mails
        .0
        .borrow()
        .iter()
        .skip(mails_before)
        .flat_map(|(_, confirmation)| match confirmation {
            Confirmation::StatusLinks { links } => {
                links.iter().map(|(_, token)| token.clone()).collect()
            }
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(tokens.len(), 2);
    assert_eq!(env.status(&created.status_token).await.status, 200);
    for token in tokens {
        assert_eq!(env.status(&token).await.status, 200);
    }
}

#[tokio::test]
async fn print_colour_limit_enforced() {
    let env = TestEnv::new();
    let r = env
        .submit(&OrderRequest {
            kind: Some(OrderKind::Print3d),
            banner_size: None,
            print_tier: Some(PrintTier::Small),
            print_colors: vec!["red".into(), "blue".into(), "green".into()],
            ..banner()
        })
        .await;
    assert_eq!(r.status, 400);
    let e: ApiError = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        e.fields
            .iter()
            .map(|f| f.field.as_str())
            .collect::<Vec<_>>(),
        ["print_colors"]
    );
    assert_eq!(env.store.order_count(), 0);
    let ok = env
        .submit(&OrderRequest {
            kind: Some(OrderKind::Print3d),
            print_tier: Some(PrintTier::Small),
            print_colors: vec!["red".into(), " ".into(), "blue".into()],
            ..banner()
        })
        .await;
    assert_eq!(ok.status, 201);
    let row = env.store.state.borrow().orders[0].clone();
    assert_eq!(row.order.print_colors, ["red", "blue"]);
    assert!(
        row.order
            .print_size
            .starts_with("Small custom piece: Up to 6 × 6 × 4 cm")
    );
    assert_eq!(row.order.banner_size, None);
}

#[tokio::test]
async fn past_dates_and_bad_json_rejected() {
    let env = TestEnv::new();
    let r = env
        .submit(&OrderRequest {
            needed_by: "2026-12-01".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 400);
    let r = env
        .call(ApiRequest::new("POST", "/api/orders").body("{not json"))
        .await;
    assert_eq!(r.status, 400);
    let r = env
        .call(ApiRequest::new("POST", "/api/orders").body(vec![b' '; 40_000]))
        .await;
    assert_eq!(r.status, 413);
    assert_eq!(env.store.order_count(), 0);
}

#[tokio::test]
async fn access_jwt_checks() {
    let env = TestEnv::new();
    let list = || ApiRequest::new("GET", "/api/admin/orders");
    assert_eq!(env.call(list()).await.status, 403, "missing header");
    let (_, other_key) = keypair();
    let bad_sig = jwt_with(other_key, "k1", claims());
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &bad_sig))
            .await
            .status,
        403,
        "bad signature"
    );
    let mut c = claims();
    c["aud"] = json!(["someone-else"]);
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
            .await
            .status,
        403,
        "wrong aud"
    );
    let mut c = claims();
    c["iss"] = json!("https://evil.cloudflareaccess.com");
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
            .await
            .status,
        403,
        "wrong iss"
    );
    let mut c = claims();
    c["exp"] = json!(NOW_MS / 1000 - 3600);
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
            .await
            .status,
        403,
        "expired"
    );
    let mut c = claims();
    c["nbf"] = json!(NOW_MS / 1000 + 3600);
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
            .await
            .status,
        403,
        "not yet valid"
    );
    assert_eq!(
        env.call(list().header(
            "cf-access-jwt-assertion",
            &jwt_with(&keypair().0, "nope", claims())
        ))
        .await
        .status,
        403,
        "unknown kid"
    );
    let mut tampered = good_jwt();
    tampered.insert(tampered.find('.').unwrap() + 2, 'x');
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &tampered))
            .await
            .status,
        403,
        "tampered"
    );
    let none_alg = format!(
        "{}.{}.",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"none","kid":"k1"}"#),
        URL_SAFE_NO_PAD.encode(claims().to_string())
    );
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &none_alg))
            .await
            .status,
        403,
        "alg none"
    );

    let ok = env.admin(list()).await;
    assert_eq!(ok.status, 200);
    let mut c = claims();
    c["aud"] = json!(AUD);
    assert_eq!(
        env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
            .await
            .status,
        200,
        "aud as string"
    );
    let calls = env.jwks.calls.get();
    env.admin(list()).await;
    assert_eq!(env.jwks.calls.get(), calls, "JWKS cached");
    env.clock.advance_secs(2 * 3600);
    let mut c = claims();
    c["exp"] = json!(NOW_MS / 1000 + 3 * 3600);
    env.call(list().header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
        .await;
    assert_eq!(env.jwks.calls.get(), calls + 1, "refetched after an hour");

    // Cross-site writes are refused even with a valid token.
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/rotate-keys")
                .header("sec-fetch-site", "cross-site"),
        )
        .await;
    assert_eq!(r.status, 403);
}

#[tokio::test]
async fn admin_fails_closed_without_config() {
    let mut env = TestEnv::new();
    env.config.access_aud = None;
    assert_eq!(
        env.admin(ApiRequest::new("GET", "/api/admin/orders"))
            .await
            .status,
        403
    );
    let mut env = TestEnv::new();
    env.config.access_team_domain = Some("".into());
    assert_eq!(
        env.admin(ApiRequest::new("GET", "/api/admin/orders"))
            .await
            .status,
        403
    );
    assert_eq!(env.jwks.calls.get(), 0);
}

#[tokio::test]
async fn proofs_upload_fetch_and_feedback() {
    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;

    let too_big = vec![0xFFu8; orders::MAX_PROOF_BYTES + 1];
    let r = env
        .admin(proof_req(&a.order_number, "image/jpeg", &too_big, ""))
        .await;
    assert_eq!(r.status, 413, "{}", String::from_utf8_lossy(&r.body));
    assert!(
        r.json_value()["error"]
            .as_str()
            .unwrap()
            .contains("at most 1.5 MB")
    );
    let r = env
        .admin(proof_req(&a.order_number, "image/jpeg", PNG, ""))
        .await;
    assert_eq!(r.status, 400, "PNG bytes labelled JPEG");
    let r = env
        .admin(proof_req(&a.order_number, "image/gif", b"GIF89a", ""))
        .await;
    assert_eq!(r.status, 415);
    assert!(env.store.state.borrow().proofs.is_empty());

    let pid = upload(&env, &a.order_number).await;
    let v: OrderStatusView =
        serde_json::from_slice(&env.status(&a.status_token).await.body).unwrap();
    assert_eq!(v.status, OrderStatus::AwaitingFeedback);
    assert_eq!(v.proofs[0].note, "First draft");
    assert_eq!(v.proofs[0].state, ProofState::Pending);
    {
        let st = env.store.state.borrow();
        let (meta, data) = &st.proofs[0];
        assert!(
            !meta.note.contains("First draft"),
            "note stored in the clear"
        );
        assert_ne!(data.as_slice(), PNG, "image stored in the clear");
    }

    let fetch = |token: &str| {
        ApiRequest::new("GET", &format!("/api/orders/proofs/{pid}")).header("x-order-token", token)
    };
    let r = env.call(fetch(&a.status_token)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, PNG);
    assert_eq!(r.get_header("content-type"), Some("image/png"));
    assert_eq!(r.get_header("cache-control"), Some("private, no-store"));
    assert_eq!(
        env.call(fetch(&b.status_token)).await.status,
        404,
        "other order's token"
    );
    assert_eq!(
        env.call(ApiRequest::new("GET", &format!("/api/orders/proofs/{pid}")))
            .await
            .status,
        404,
        "no token"
    );
    assert_eq!(
        env.admin(ApiRequest::new("GET", &format!("/api/admin/proofs/{pid}")))
            .await
            .body,
        PNG
    );

    let fb = |token: &str, proof_id: Option<i64>, approve: bool, message: &str| {
        ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
            token: token.into(),
            proof_id,
            approve,
            message: message.into(),
            signature: sig_for(approve),
            turnstile_token: PASS.into(),
        })
    };
    assert_eq!(
        env.call(fb(&a.status_token, Some(pid), false, "  "))
            .await
            .status,
        400,
        "empty change request"
    );
    assert_eq!(
        env.call(fb(
            &a.status_token,
            Some(pid),
            false,
            &"x".repeat(MAX_MESSAGE_CHARS + 1)
        ))
        .await
        .status,
        400
    );
    assert_eq!(
        env.call(fb(&b.status_token, Some(pid), true, ""))
            .await
            .status,
        404,
        "proof of another order"
    );
    let mut bad = fb(&a.status_token, Some(pid), true, "");
    bad.body = serde_json::to_vec(&FeedbackRequest {
        token: a.status_token.clone(),
        proof_id: Some(pid),
        approve: true,
        message: "".into(),
        signature: sig_for(true),
        turnstile_token: "x".into(),
    })
    .unwrap();
    assert_eq!(env.call(bad).await.status, 403);

    let r = env
        .call(fb(
            &a.status_token,
            Some(pid),
            false,
            "Bigger dinosaur please",
        ))
        .await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.proofs[0].state, ProofState::ChangesRequested);
    assert_eq!(v.messages[0].body, "Bigger dinosaur please");
    assert_eq!(
        env.call(fb(&a.status_token, Some(pid), true, ""))
            .await
            .status,
        409,
        "a decided proof can't be decided again"
    );
    assert_eq!(v.messages[0].author, Author::Customer);
    assert!(
        !env.dump().contains("Bigger dinosaur"),
        "message stored in the clear"
    );

    let pid2 = upload(&env, &a.order_number).await;
    let r = env.call(fb(&a.status_token, Some(pid2), true, "")).await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.proofs.len(), 1, "the superseded photo is removed");
    assert_eq!(v.proofs[0].id, pid2);
    assert_eq!(v.proofs[0].state, ProofState::Approved);
    assert_eq!(v.status, OrderStatus::InProgress);
    assert_eq!(v.messages.len(), 1);
    assert_eq!(v.messages[0].body, "Bigger dinosaur please");
    assert_eq!(v.messages[0].proof_id, None);
    assert_eq!(env.call(fetch(&a.status_token)).await.status, 404);

    // Studio reply and status change.
    let r = env
        .admin(
            ApiRequest::new(
                "POST",
                &format!("/api/admin/orders/{}/messages", a.order_number),
            )
            .json(&AdminMessage {
                body: "On it!".into(),
            }),
        )
        .await;
    assert_eq!(r.status, 200);
    let r = env
        .admin(
            ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", a.order_number)).json(
                &AdminUpdate {
                    status: Some(OrderStatus::Ready),
                    admin_notes: Some("Paid in cash".into()),
                    ..Default::default()
                },
            ),
        )
        .await;
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(d.view.status, OrderStatus::Ready);
    assert_eq!(d.admin_notes, "Paid in cash");
    assert_eq!(d.view.messages.last().unwrap().author, Author::Studio);
    assert!(!env.dump().contains("Paid in cash"));
    let pid3 = upload(&env, &a.order_number).await;
    let r = env.status(&a.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.proofs.len(), 2, "an approved photo is retained");
    assert!(
        v.proofs
            .iter()
            .any(|p| p.id == pid2 && p.state == ProofState::Approved)
    );
    assert!(
        v.proofs
            .iter()
            .any(|p| p.id == pid3 && p.state == ProofState::Pending)
    );

    env.admin(
        ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", a.order_number)).json(
            &AdminUpdate {
                status: Some(OrderStatus::Ready),
                admin_notes: None,
                ..Default::default()
            },
        ),
    )
    .await;
    assert_eq!(
        env.call(fb(&a.status_token, Some(pid3), true, ""))
            .await
            .status,
        409,
        "no proof decisions once the order is ready"
    );
    let r = env
        .admin(
            ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", a.order_number)).body("{}"),
        )
        .await;
    assert_eq!(r.status, 415, "admin JSON needs its content type");

    let list: Vec<AdminOrderSummary> = serde_json::from_slice(
        &env.admin(ApiRequest::new("GET", "/api/admin/orders?status=ready"))
            .await
            .body,
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Samira Testperson");
    assert_eq!(
        env.admin(ApiRequest::new("GET", "/api/admin/orders?status=bogus"))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn rate_limits() {
    let env = TestEnv::new();
    for _ in 0..handlers::LIMIT_SUBMIT {
        env.place().await;
    }
    let r = env.submit(&banner()).await;
    assert_eq!(r.status, 429);
    assert!(r.get_header("retry-after").is_some());
    assert_eq!(env.store.order_count(), handlers::LIMIT_SUBMIT as usize);
    // Another client still gets through; the same client after the window ends too.
    let other = env
        .call(
            ApiRequest::new("POST", "/api/orders")
                .json(&banner())
                .header("cf-connecting-ip", "198.51.100.1"),
        )
        .await;
    // (the TestEnv adds its own IP header after; first header wins)
    assert_eq!(other.status, 201);
    env.clock.advance_secs(3600);
    assert_eq!(env.submit(&banner()).await.status, 201);
    // IPs are stored only as HMACs.
    assert!(!env.dump().contains("203.0.113.7"));
}

#[tokio::test]
async fn key_rotation_reencrypts_everything() {
    let mut env = TestEnv::new();
    let a = env.place().await;
    let pid = upload(&env, &a.order_number).await;
    env.call(
        ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
            token: a.status_token.clone(),
            proof_id: Some(pid),
            approve: false,
            message: "Change the font".into(),
            signature: sig_for(false),
            turnstile_token: PASS.into(),
        }),
    )
    .await;
    let inq = env
        .call(ApiRequest::new("POST", "/api/inquiries").json(&inquiry()))
        .await;
    assert_eq!(inq.status, 201);

    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    env.config.hmac_key = Some(test_key(3).to_vec());
    let r = env
        .admin(ApiRequest::new("POST", "/api/admin/rotate-keys"))
        .await;
    assert_eq!(r.status, 200);
    let rep: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        rep,
        RotateReport {
            orders: 1,
            messages: 1,
            proofs: 1,
            inquiries: 1,
            done: true,
        }
    );
    let again: RotateReport = serde_json::from_slice(
        &env.admin(ApiRequest::new("POST", "/api/admin/rotate-keys"))
            .await
            .body,
    )
    .unwrap();
    assert_eq!(
        again,
        RotateReport {
            orders: 0,
            messages: 0,
            proofs: 0,
            inquiries: 0,
            done: true,
        }
    );

    // The old key can go now.
    env.config.keyring = Some(ring("2", 9));
    assert!(!env.dump().contains("v1.1."));
    let d: AdminOrderDetail = serde_json::from_slice(
        &env.admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", a.order_number),
        ))
        .await
        .body,
    )
    .unwrap();
    assert_eq!(d.email, "Samira@Example.com");
    assert_eq!(d.view.messages[0].body, "Change the font");
    // Lookup works with the new HMAC key.
    let r = env
        .call(
            ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
                order_number: a.order_number.clone(),
                email: "samira@example.com".into(),
                turnstile_token: PASS.into(),
            }),
        )
        .await;
    assert_eq!(r.status, 200);
}

#[tokio::test]
async fn missing_keys_fail_closed() {
    let mut env = TestEnv::new();
    env.config.keyring = None;
    assert_eq!(env.submit(&banner()).await.status, 503);
    assert_eq!(
        env.turnstile.calls.get(),
        0,
        "no token is spent when orders are off"
    );
    assert_eq!(env.store.order_count(), 0);
}

fn inquiry() -> InquiryRequest {
    InquiryRequest {
        name: "Jordan Brandperson".into(),
        email: "jordan@brand.example".into(),
        company: "Toyco GmbH".into(),
        website: "https://toyco.example".into(),
        budget: "800 EUR".into(),
        timeline: "January".into(),
        message: "Three reels about our wooden trains".into(),
        turnstile_token: PASS.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn inquiries() {
    let env = TestEnv::new();
    let post = |q: &InquiryRequest| ApiRequest::new("POST", "/api/inquiries").json(q);

    assert_eq!(
        env.call(post(&InquiryRequest {
            turnstile_token: "bad".into(),
            ..inquiry()
        }))
        .await
        .status,
        403
    );
    assert_eq!(env.store.inquiry_count(), 0);
    let r = env
        .call(post(&InquiryRequest {
            honeypot: "x".into(),
            ..inquiry()
        }))
        .await;
    assert_eq!(r.status, 201);
    assert_eq!(env.store.inquiry_count(), 0);
    let r = env
        .call(post(&InquiryRequest {
            company: "".into(),
            ..inquiry()
        }))
        .await;
    assert_eq!(r.status, 400);
    assert_eq!(
        serde_json::from_slice::<ApiError>(&r.body).unwrap().fields[0].field,
        "company"
    );

    let r = env.call(post(&inquiry())).await;
    assert_eq!(r.status, 201);
    let c: InquiryCreated = serde_json::from_slice(&r.body).unwrap();
    assert!(c.reference.starts_with("IQ-") && c.reference.len() == 11);
    assert_eq!(env.store.inquiry_count(), 1);
    assert_eq!(
        *env.mails.0.borrow(),
        vec![(
            inquiry().email.trim().to_string(),
            Confirmation::Inquiry {
                reference: c.reference.clone(),
            }
        )]
    );
    let dump = env.dump();
    for plain in [
        "Jordan",
        "brand.example",
        "Toyco",
        "800 EUR",
        "January",
        "wooden trains",
    ] {
        assert!(!dump.contains(plain), "{plain} stored in the clear");
    }

    assert_eq!(
        env.call(ApiRequest::new("GET", "/api/admin/inquiries"))
            .await
            .status,
        403
    );
    let bad = jwt_with(&keypair().1, "k1", claims());
    assert_eq!(
        env.call(
            ApiRequest::new("GET", "/api/admin/inquiries").header("cf-access-jwt-assertion", &bad)
        )
        .await
        .status,
        403
    );
    let list: Vec<AdminInquirySummary> = serde_json::from_slice(
        &env.admin(ApiRequest::new("GET", "/api/admin/inquiries?status=new"))
            .await
            .body,
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].company, "Toyco GmbH");

    let r = env
        .admin(
            ApiRequest::new("PATCH", &format!("/api/admin/inquiries/{}", c.reference)).json(
                &AdminInquiryUpdate {
                    status: Some(InquiryStatus::Replied),
                    admin_notes: Some("Sent rates".into()),
                },
            ),
        )
        .await;
    assert_eq!(r.status, 200);
    let d: AdminInquiryDetail = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        (d.status, d.admin_notes.as_str(), d.message.as_str()),
        (
            InquiryStatus::Replied,
            "Sent rates",
            "Three reels about our wooden trains"
        )
    );
    let d: AdminInquiryDetail = serde_json::from_slice(
        &env.admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/inquiries/{}", c.reference.to_lowercase()),
        ))
        .await
        .body,
    )
    .unwrap();
    assert_eq!(d.email, "jordan@brand.example");
    assert_eq!(
        env.admin(ApiRequest::new("GET", "/api/admin/inquiries/IQ-00000000"))
            .await
            .status,
        404
    );

    // the refused Turnstile try above counts too: limits are counted before the check
    for _ in 2..handlers::LIMIT_INQUIRY {
        assert_eq!(env.call(post(&inquiry())).await.status, 201);
    }
    assert_eq!(env.call(post(&inquiry())).await.status, 429);
}

#[tokio::test]
async fn links_expire_and_can_be_revoked() {
    let env = TestEnv::new();
    let a = env.place().await;
    assert_eq!(env.status(&a.status_token).await.status, 200);
    env.call(
        ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
            order_number: a.order_number.clone(),
            email: "samira@example.com".into(),
            turnstile_token: PASS.into(),
        }),
    )
    .await;
    let recovered = match &env.mails.0.borrow().last().unwrap().1 {
        Confirmation::StatusLinks { links } => links[0].1.clone(),
        other => panic!("expected status links, got {other:?}"),
    };
    assert_eq!(env.status(&a.status_token).await.status, 200);
    assert_eq!(env.status(&recovered).await.status, 200);

    let r = env
        .admin(ApiRequest::new(
            "POST",
            &format!("/api/admin/orders/{}/revoke-links", a.order_number),
        ))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(env.status(&a.status_token).await.status, 404);
    assert_eq!(env.status(&recovered).await.status, 404);

    let b = env.place().await;
    env.clock
        .advance_secs((handlers::TOKEN_TTL_DAYS * 86_400) + 1);
    assert_eq!(env.status(&b.status_token).await.status, 404, "expired");
}

#[tokio::test]
async fn closed_orders_take_no_messages() {
    let env = TestEnv::new();
    let a = env.place().await;
    env.admin(
        ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", a.order_number)).json(
            &AdminUpdate {
                status: Some(OrderStatus::Completed),
                admin_notes: None,
                ..Default::default()
            },
        ),
    )
    .await;
    let r = env
        .call(
            ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
                token: a.status_token.clone(),
                proof_id: None,
                approve: false,
                message: "Hello?".into(),
                signature: sig_for(false),
                turnstile_token: PASS.into(),
            }),
        )
        .await;
    assert_eq!(r.status, 409);
    assert_eq!(
        env.admin(proof_req(&a.order_number, "image/png", PNG, ""))
            .await
            .status,
        409,
        "no proofs on a closed order"
    );
}

#[tokio::test]
async fn admin_deletes_and_retention() {
    let env = TestEnv::new();
    let a = env.place().await;
    upload(&env, &a.order_number).await;
    let r = env
        .admin(ApiRequest::new(
            "DELETE",
            &format!("/api/admin/orders/{}", a.order_number),
        ))
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(env.status(&a.status_token).await.status, 404);
    {
        let st = env.store.state.borrow();
        assert!(st.orders.is_empty() && st.proofs.is_empty() && st.tokens.is_empty());
    }

    let inq: InquiryCreated = serde_json::from_slice(
        &env.call(ApiRequest::new("POST", "/api/inquiries").json(&inquiry()))
            .await
            .body,
    )
    .unwrap();
    let r = env
        .admin(ApiRequest::new(
            "DELETE",
            &format!("/api/admin/inquiries/{}", inq.reference),
        ))
        .await;
    assert_eq!(r.status, 204);
    assert!(env.store.state.borrow().inquiries.is_empty());

    // Retention: a completed order goes after RETAIN_CLOSED_ORDER_DAYS, an open one stays until
    // RETAIN_ANY_ORDER_DAYS; inquiries after RETAIN_INQUIRY_DAYS.
    let done = env.place().await;
    let open = env.place().await;
    env.call(ApiRequest::new("POST", "/api/inquiries").json(&inquiry()))
        .await;
    env.admin(
        ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", done.order_number)).json(
            &AdminUpdate {
                status: Some(OrderStatus::Completed),
                admin_notes: None,
                ..Default::default()
            },
        ),
    )
    .await;
    let day = 86_400;
    env.clock.advance_secs(day);
    let r = env.purge().await;
    assert_eq!((r.orders, r.inquiries), (0, 0));
    env.clock
        .advance_secs(handlers::RETAIN_CLOSED_ORDER_DAYS * day);
    let r = env.purge().await;
    assert_eq!(r.orders, 1);
    assert_eq!(env.status(&done.status_token).await.status, 404);
    assert_eq!(env.store.order_count(), 1);
    env.clock.advance_secs(handlers::RETAIN_INQUIRY_DAYS * day);
    assert_eq!(env.purge().await.inquiries, 1);
    env.clock
        .advance_secs(handlers::RETAIN_ANY_ORDER_DAYS * day);
    assert_eq!(env.purge().await.orders, 1);
    assert_eq!(env.store.order_count(), 0);
    let _ = open;
}

fn patch(n: &str, u: &AdminUpdate) -> ApiRequest {
    ApiRequest::new("PATCH", &format!("/api/admin/orders/{n}")).json(u)
}

fn set_status(s: OrderStatus) -> AdminUpdate {
    AdminUpdate {
        status: Some(s),
        ..Default::default()
    }
}

async fn unavailable(env: &TestEnv) -> Vec<String> {
    let a: Availability = serde_json::from_slice(
        &env.call(ApiRequest::new("GET", "/api/availability"))
            .await
            .body,
    )
    .unwrap();
    a.unavailable
}

#[tokio::test]
async fn one_order_per_day_and_blocked_days() {
    let env = TestEnv::new();
    assert!(unavailable(&env).await.is_empty());
    let a = env.place().await;
    let b = env.place().await;
    assert!(
        unavailable(&env).await.is_empty(),
        "a new request reserves nothing"
    );

    let r = env
        .admin(patch(&a.order_number, &set_status(OrderStatus::Confirmed)))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(unavailable(&env).await, vec!["2027-01-20".to_string()]);

    let r = env.submit(&banner()).await;
    assert_eq!(r.status, 400, "a held day can't be ordered");
    assert!(String::from_utf8_lossy(&r.body).contains("already booked"));

    let d: AdminOrderDetail = serde_json::from_slice(
        &env.admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", b.order_number),
        ))
        .await
        .body,
    )
    .unwrap();
    assert_eq!(d.date_taken_by.as_deref(), Some(a.order_number.as_str()));

    let r = env
        .admin(patch(&b.order_number, &set_status(OrderStatus::Confirmed)))
        .await;
    assert_eq!(r.status, 409);
    assert!(String::from_utf8_lossy(&r.body).contains(&a.order_number));
    let r = env
        .admin(patch(
            &b.order_number,
            &AdminUpdate {
                status: Some(OrderStatus::Confirmed),
                allow_double_booking: true,
                ..Default::default()
            },
        ))
        .await;
    assert_eq!(r.status, 200, "confirm anyway");

    // Cancelling frees the day again only once neither order holds it.
    env.admin(patch(&a.order_number, &set_status(OrderStatus::Cancelled)))
        .await;
    env.admin(patch(&b.order_number, &set_status(OrderStatus::Cancelled)))
        .await;
    assert!(unavailable(&env).await.is_empty());

    // Blocked days.
    let day = |m: &str, d: &str| ApiRequest::new(m, &format!("/api/admin/blocked-days/{d}"));
    let r = env.admin(day("PUT", "2027-02-01")).await;
    assert_eq!(r.status, 200);
    let list: Vec<String> = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(list, vec!["2027-02-01".to_string()]);
    assert_eq!(unavailable(&env).await, vec!["2027-02-01".to_string()]);
    assert_eq!(
        env.admin(day("PUT", "2026-11-30")).await.status,
        400,
        "past"
    );
    assert_eq!(env.admin(day("PUT", "2027-13-01")).await.status, 400);
    assert_eq!(
        env.call(day("PUT", "2027-02-02")).await.status,
        403,
        "admin only"
    );
    let r = env
        .submit(&OrderRequest {
            needed_by: "2027-02-01".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 400, "blocked day can't be ordered");

    let c = env
        .submit(&OrderRequest {
            needed_by: "2027-02-03".into(),
            ..banner()
        })
        .await;
    let c: OrderCreated = serde_json::from_slice(&c.body).unwrap();
    env.admin(day("PUT", "2027-02-03")).await;
    let r = env
        .admin(patch(&c.order_number, &set_status(OrderStatus::Confirmed)))
        .await;
    assert_eq!(r.status, 409);
    assert!(String::from_utf8_lossy(&r.body).contains("blocked"));

    let r = env.admin(day("DELETE", "2027-02-01")).await;
    let list: Vec<String> = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(list, vec!["2027-02-03".to_string()]);
}

#[tokio::test]
async fn lookup_by_email_alone_lists_open_orders() {
    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;
    let c = env.place().await;
    env.admin(patch(&c.order_number, &set_status(OrderStatus::Cancelled)))
        .await;
    let look = |e: &str| {
        ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
            order_number: "".into(),
            email: e.into(),
            turnstile_token: PASS.into(),
        })
    };
    let before = env.mails.0.borrow().len();
    let none = env.call(look("nobody@example.com")).await;
    assert_eq!(env.mails.0.borrow().len(), before);
    let ok = env.call(look("samira@example.com")).await;
    assert_eq!(none.body, ok.body, "same answer either way");
    let (to, c_mail) = env.mails.0.borrow().last().cloned().unwrap();
    assert_eq!(to, "Samira@Example.com");
    let Confirmation::StatusLinks { links } = c_mail else {
        panic!("expected status links");
    };
    let mut numbers: Vec<&str> = links.iter().map(|(n, _)| n.as_str()).collect();
    numbers.sort();
    let mut want = vec![a.order_number.as_str(), b.order_number.as_str()];
    want.sort();
    assert_eq!(numbers, want, "cancelled orders are left out");
    for (_, t) in &links {
        assert_eq!(env.status(t).await.status, 200);
    }
    assert_eq!(env.status(&a.status_token).await.status, 200);
    assert_eq!(env.status(&b.status_token).await.status, 200);
}

#[tokio::test]
async fn approval_needs_a_signature_and_sends_the_invoice() {
    let mut env = TestEnv::new();
    env.config.seller = Some(worker_api::invoice::Seller {
        name: "Test Seller".into(),
        address: "Teststr. 1, 12345 Teststadt".into(),
        iban: "DE00 0000 0000 0000 0000 00".into(),
        ..Default::default()
    });
    let a = env.place().await;
    let pid = upload(&env, &a.order_number).await;
    let fb = |signature: Option<SignatureInput>| {
        ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
            token: a.status_token.clone(),
            proof_id: Some(pid),
            approve: true,
            message: "".into(),
            signature,
            turnstile_token: PASS.into(),
        })
    };
    assert_eq!(env.call(fb(None)).await.status, 400, "no signature");
    let typed = |name: &str, strokes: Vec<Vec<[u16; 2]>>| SignatureInput {
        mode: SignatureMode::Typed,
        name: name.into(),
        strokes,
    };
    assert_eq!(
        env.call(fb(Some(typed(
            "Samira Testperson",
            vec![vec![[1, 1], [2, 2]]]
        ))))
        .await
        .status,
        400,
        "typed signature carries no strokes"
    );
    assert_eq!(
        env.call(fb(Some(typed("  ", vec![])))).await.status,
        400,
        "typed signature needs the name"
    );
    let r = env.call(fb(Some(typed("Samira Testperson", vec![])))).await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::InProgress);
    assert!(v.signed_at.is_some());
    assert!(
        !env.dump().contains("Samira Testperson\""),
        "signature stored in the clear"
    );

    // No prices yet: the studio hears about it, the customer gets nothing.
    assert!(env.notices.0.borrow().iter().any(
        |n| matches!(n, Notice::InvoiceWaiting { order_number } if *order_number == a.order_number)
    ));
    let invoices = |env: &TestEnv| {
        env.mails
            .0
            .borrow()
            .iter()
            .filter(|(_, c)| matches!(c, Confirmation::Invoice { .. }))
            .count()
    };
    assert_eq!(invoices(&env), 0);

    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", a.order_number),
        ))
        .await;
    assert_eq!(r.status, 200);
    let signed: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let bad_price = env
        .admin(patch(
            &a.order_number,
            &AdminUpdate {
                agreement_was: Some(signed.agreement.clone()),
                invoice_items: Some(vec![InvoiceItem {
                    description: "".into(),
                    quantity: 1,
                    unit_price_cents: 100,
                }]),
                ..Default::default()
            },
        ))
        .await;
    assert_eq!(bad_price.status, 400);

    let r = env
        .admin(patch(
            &a.order_number,
            &AdminUpdate {
                agreement_was: Some(signed.agreement.clone()),
                invoice_items: Some(vec![InvoiceItem {
                    description: "Medium banner".into(),
                    quantity: 1,
                    unit_price_cents: 3500,
                }]),
                ..Default::default()
            },
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(d.invoice_sent_at.is_some());
    assert_eq!(d.invoice_items.len(), 1);
    let sig = d.signature.unwrap();
    assert_eq!(sig.mode, SignatureMode::Typed);
    assert_eq!(sig.name, "Samira Testperson");
    assert_eq!(sig.proof_id, Some(pid));
    assert_eq!(invoices(&env), 1);
    {
        let mails = env.mails.0.borrow();
        let (to, Confirmation::Invoice { order_number, pdf }) = mails
            .iter()
            .rev()
            .find(|(_, c)| matches!(c, Confirmation::Invoice { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(to, "Samira@Example.com");
        assert_eq!(order_number, &a.order_number);
        assert!(pdf.starts_with(b"%PDF"));
    }
    assert!(
        !env.dump().contains("Medium banner"),
        "prices stored in the clear"
    );

    // Saving the same prices again sends nothing new; the button resends.
    env.admin(patch(&a.order_number, &AdminUpdate::default()))
        .await;
    assert_eq!(invoices(&env), 1);
    let r = env
        .admin(ApiRequest::new(
            "POST",
            &format!("/api/admin/orders/{}/invoice", a.order_number),
        ))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(invoices(&env), 2);

    // Changes requested on a waiting proof put the order back to confirmed.
    let b = env
        .submit(&OrderRequest {
            needed_by: "2027-01-22".into(),
            ..banner()
        })
        .await;
    assert_eq!(b.status, 201, "{}", String::from_utf8_lossy(&b.body));
    let b: OrderCreated = serde_json::from_slice(&b.body).unwrap();
    let pid_b = upload(&env, &b.order_number).await;
    let r = env
        .call(
            ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
                token: b.status_token.clone(),
                proof_id: Some(pid_b),
                approve: false,
                message: "Smaller text".into(),
                signature: None,
                turnstile_token: PASS.into(),
            }),
        )
        .await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Confirmed);
}

#[tokio::test]
async fn invoice_needs_seller_details() {
    let env = TestEnv::new();
    let a = env.place().await;
    let r = env
        .admin(ApiRequest::new(
            "POST",
            &format!("/api/admin/orders/{}/invoice", a.order_number),
        ))
        .await;
    assert_eq!(r.status, 409);
    assert!(String::from_utf8_lossy(&r.body).contains("SELLER_NAME"));
}

#[tokio::test]
async fn own_ball_orders_can_be_cancelled() {
    let env = TestEnv::new();
    let r = env
        .submit(&OrderRequest {
            kind: Some(OrderKind::PaintedBall),
            banner_size: None,
            buy_ball: false,
            ball_type: Some(BallType::Volleyball),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    let c: OrderCreated = serde_json::from_slice(&r.body).unwrap();
    let v: OrderStatusView =
        serde_json::from_slice(&env.status(&c.status_token).await.body).unwrap();
    assert_eq!(v.photo_permission, Some(true));
    assert!(v.can_cancel);
    let r = env.call(cancel_order_request(&c.status_token, PASS)).await;
    assert_eq!(r.status, 200);
    let cancelled: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(cancelled.status, OrderStatus::Cancelled);
    assert!(!cancelled.can_cancel);
    assert_eq!(
        env.call(cancel_order_request(&c.status_token, PASS))
            .await
            .status,
        409
    );
}

#[tokio::test]
async fn price_list_is_public_and_edited_by_the_admin() {
    let env = TestEnv::new();
    let get = |path: &str| ApiRequest::new("GET", path);
    let read = |r: &ApiResponse| serde_json::from_slice::<PriceList>(&r.body).unwrap();
    let r = env.call(get("/api/prices")).await;
    assert_eq!(r.status, 200);
    assert_eq!(read(&r), PriceList::default());

    let put = |p: &PriceList| ApiRequest::new("PUT", "/api/admin/prices").json(p);
    let new = PriceList {
        banner_cents: [1800, 2200, 3500, 5500, 6500],
        rush_fee_cents: 2000,
        ..PriceList::default()
    };
    // Customers can't change prices.
    assert_eq!(env.call(put(&new)).await.status, 403);
    let bad = PriceList {
        detail_from_cents: 5000,
        ..new.clone()
    };
    assert_eq!(env.admin(put(&bad)).await.status, 400);
    assert_eq!(
        read(&env.call(get("/api/prices")).await),
        PriceList::default()
    );

    let r = env.admin(put(&new)).await;
    assert_eq!(r.status, 200);
    assert_eq!(read(&env.call(get("/api/prices")).await), new);
    assert_eq!(read(&env.admin(get("/api/admin/prices")).await), new);

    // A banner order without prices gets lines from the list; once saved, none are offered.
    let o = env.place().await;
    let detail = |r: ApiResponse| serde_json::from_slice::<AdminOrderDetail>(&r.body).unwrap();
    let d = detail(
        env.admin(get(&format!("/api/admin/orders/{}", o.order_number)))
            .await,
    );
    assert_eq!(d.suggested_items.len(), 1);
    assert_eq!(d.suggested_items[0].unit_price_cents, 3500);
    assert!(d.suggested_items[0].description.contains("size M"));
    let d = detail(
        env.admin(patch(
            &o.order_number,
            &AdminUpdate {
                invoice_items: Some(d.suggested_items.clone()),
                ..Default::default()
            },
        ))
        .await,
    );
    assert!(d.suggested_items.is_empty());
    assert_eq!(d.invoice_items[0].unit_price_cents, 3500);
}

// ---- analytics -------------------------------------------------------------------------------

const IG_USER: &str = "17841400000000001";

fn fake_instagram(http: &FakeHttp) {
    http.on(
        &[
            "POST https://api.instagram.com/oauth/access_token",
            "&code=abc",
        ],
        200,
        json!({ "access_token": "short-token", "user_id": 17841400000000001u64 }),
    );
    http.on(
        &[
            "https://graph.instagram.com/access_token?",
            "grant_type=ig_exchange_token",
            "access_token=short-token",
        ],
        200,
        json!({ "access_token": "long-token", "token_type": "bearer", "expires_in": 5_184_000 }),
    );
    http.on(
        &["/v26.0/me?", "fields=user_id"],
        200,
        json!({ "user_id": IG_USER, "username": "alice.draws", "followers_count": 1200, "follows_count": 300, "media_count": 45 }),
    );
    http.on(
        &[
            "/insights?",
            "metric=reach%2Cviews%2Ctotal_interactions%2Caccounts_engaged",
            "metric_type=total_value",
        ],
        200,
        json!({ "data": [
            { "name": "reach", "period": "day", "total_value": { "value": 5000 } },
            { "name": "views", "period": "day", "total_value": { "value": 20000 } },
            { "name": "total_interactions", "period": "day", "total_value": { "value": 400 } },
            { "name": "accounts_engaged", "period": "day", "total_value": { "value": 350 } }
        ]}),
    );
    http.on(
        &["/insights?", "metric=reach%2Cviews&"],
        200,
        json!({ "data": [
            { "name": "reach", "total_value": { "value": 310 } },
            { "name": "views", "total_value": { "value": 950 } }
        ]}),
    );
    http.on(
        &["/insights?", "follower_demographics", "breakdown=age"],
        200,
        json!({ "data": [{ "name": "follower_demographics", "total_value": { "breakdowns": [{
            "dimension_keys": ["age"],
            "results": [
                { "dimension_values": ["18-24"], "value": 300 },
                { "dimension_values": ["25-34"], "value": 900 }
            ]
        }]}}]}),
    );
    http.on(
        &["/insights?", "follower_demographics"],
        200,
        json!({ "data": [] }),
    );
    http.on(
        &["/v26.0/me/media?"],
        200,
        json!({ "data": [
            { "id": "m1", "media_type": "IMAGE", "permalink": "https://www.instagram.com/p/one/", "timestamp": "2026-11-30T10:00:00+0000", "caption": "First", "like_count": 40, "comments_count": 2 },
            { "id": "m2", "media_type": "VIDEO", "permalink": "https://www.instagram.com/reel/two/", "timestamp": "2026-11-28T10:00:00+0000", "caption": "Second", "like_count": 90, "comments_count": 9 }
        ]}),
    );
    http.on(
        &["/v26.0/m1/insights?"],
        200,
        json!({ "data": [{ "name": "reach", "values": [{ "value": 800 }] }, { "name": "likes", "values": [{ "value": 40 }] }] }),
    );
    http.on(
        &["/v26.0/m2/insights?"],
        200,
        json!({ "data": [{ "name": "reach", "values": [{ "value": 2500 }] }, { "name": "views", "values": [{ "value": 7000 }] }] }),
    );
}

fn instagram_app() -> Option<worker_api::analytics::instagram::App> {
    Some(worker_api::analytics::instagram::App {
        app_id: "1234".into(),
        app_secret: "app-secret".into(),
    })
}

impl TestEnv {
    async fn analytics(&self) -> orders::analytics::AdminAnalytics {
        let r = self
            .admin(ApiRequest::new("GET", "/api/admin/analytics"))
            .await;
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        serde_json::from_slice(&r.body).unwrap()
    }
    async fn connect(&self) -> String {
        let r = self
            .admin(
                ApiRequest::new("POST", "/api/admin/analytics/instagram/connect")
                    .header("sec-fetch-site", "same-origin"),
            )
            .await;
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let url = r.json_value()["url"].as_str().unwrap().to_string();
        assert!(url.starts_with("https://www.instagram.com/oauth/authorize?client_id=1234&"));
        assert!(url.contains(
            "redirect_uri=https%3A%2F%2Fsite.test%2Fapi%2Fadmin%2Fanalytics%2Finstagram%2Fcallback"
        ));
        assert!(
            url.contains("scope=instagram_business_basic%2Cinstagram_business_manage_insights")
        );
        url.split("state=").nth(1).unwrap().to_string()
    }
    async fn callback(&self, query: &str) -> ApiResponse {
        let r = self
            .admin(ApiRequest::new(
                "GET",
                &format!("/api/admin/analytics/instagram/callback?{query}"),
            ))
            .await;
        assert_eq!(r.status, 303);
        r
    }
}

#[tokio::test]
async fn analytics_needs_the_instagram_app_before_connecting() {
    let env = TestEnv::new();
    let a = env.analytics().await;
    assert_eq!(
        a.platforms.iter().map(|p| p.platform).collect::<Vec<_>>(),
        [
            orders::analytics::Platform::Instagram,
            orders::analytics::Platform::Tiktok
        ]
    );
    assert!(a.platforms.iter().all(|p| !p.connected && !p.can_connect));
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/instagram/connect")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 409);
    // Nobody outside Access gets in.
    let r = env
        .call(ApiRequest::new("GET", "/api/admin/analytics"))
        .await;
    assert_eq!(r.status, 403);
    // The public figures are empty, not an error.
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json_value()["platforms"], json!([]));
    assert!(r.json_value().get("combined_followers").is_none());
}

#[tokio::test]
async fn instagram_connects_collects_and_feeds_both_views() {
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);

    // A wrong state is refused without consuming the valid callback.
    let state = env.connect().await;
    let r = env.callback("code=abc&state=nope").await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=failed&platform=instagram")
    );
    let ig = env.analytics().await.platforms[0].clone();
    assert!(!ig.connected && ig.can_connect);
    assert_eq!(ig.last_error, "");

    let r = env.callback(&format!("code=abc%23_&state={state}")).await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=instagram")
    );
    // The state works once.
    let r = env.callback(&format!("code=abc&state={state}")).await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=failed&platform=instagram")
    );
    // The token is stored encrypted, and never appears in the stored rows otherwise.
    assert!(!env.dump().contains("long-token"));
    assert!(!env.dump().contains("app-secret"));
    // The app secret goes only to Instagram's token endpoints.
    for u in env.http.seen.borrow().iter() {
        if u.contains("app-secret") {
            assert!(
                u.contains("api.instagram.com/oauth/access_token")
                    || u.contains("graph.instagram.com/access_token?"),
                "{u}"
            );
        }
    }

    let a = env.analytics().await;
    let ig = &a.platforms[0];
    assert_eq!(ig.platform, orders::analytics::Platform::Instagram);
    assert!(ig.connected);
    assert_eq!(ig.username, "alice.draws");
    assert_eq!(ig.last_error, "");
    let get = |k: &str| ig.latest.iter().find(|s| s.key == k).map(|s| s.value);
    assert_eq!(get("followers"), Some(1200.0));
    assert_eq!(get("reach_28d"), Some(5000.0));
    assert_eq!(get("views_28d"), Some(20000.0));
    assert_eq!(get("engagement_rate"), Some(0.08));
    let reach = ig.series.iter().find(|s| s.metric == "reach").unwrap();
    assert_eq!(reach.points, vec![("2026-12-01".to_string(), 310.0)]);
    assert_eq!(ig.top_posts[0].post_id, "m2");
    assert_eq!(ig.top_posts.len(), 2);
    assert_eq!(ig.top_posts[0].metrics[0].label, "Reach");
    assert_eq!(ig.audience[0].breakdown, "age");
    assert_eq!(ig.audience[0].buckets[0], ("25-34".to_string(), 0.75));
    assert!(!a.platforms[1].connected);

    // Brands see followers, reach and engagement rate, never views added to reach.
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    let s: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    // Each platform's followers stand alone; nothing adds them across platforms.
    assert!(!String::from_utf8_lossy(&r.body).contains("combined"));
    assert_eq!(s.as_of.as_deref(), Some("2026-12-02"));
    let keys: Vec<&str> = s.platforms[0]
        .stats
        .iter()
        .map(|x| x.key.as_str())
        .collect();
    assert_eq!(keys, ["followers", "reach_28d", "engagement_rate"]);
    assert_eq!(s.platforms[0].username, "alice.draws");

    // Disconnecting forgets the token; the numbers stay.
    let r = env
        .admin(
            ApiRequest::new("DELETE", "/api/admin/analytics/instagram")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 200);
    let a: orders::analytics::AdminAnalytics = serde_json::from_slice(&r.body).unwrap();
    assert!(!a.platforms[0].connected);
    assert!(a.platforms[0].latest.iter().any(|s| s.key == "followers"));
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/sync")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 200);
}

#[tokio::test]
async fn invalid_oauth_callbacks_leave_pending_state_and_errors_unchanged() {
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    let state = env.connect().await;
    let saved = env
        .store
        .state
        .borrow()
        .analytics
        .settings
        .get("instagram_oauth_state")
        .cloned()
        .unwrap();
    env.store.state.borrow_mut().analytics.settings.insert(
        "instagram_connect_error".into(),
        "Previous legitimate failure".into(),
    );

    for query in ["error=access_denied", "error=access_denied&state=wrong"] {
        let r = env.callback(query).await;
        assert_eq!(
            r.get_header("location"),
            Some("/admin/?view=analytics&connected=failed&platform=instagram")
        );
        {
            let stored = env.store.state.borrow();
            let settings = &stored.analytics.settings;
            assert_eq!(settings.get("instagram_oauth_state"), Some(&saved));
            assert_eq!(
                settings.get("instagram_connect_error").map(String::as_str),
                Some("Previous legitimate failure")
            );
        }
    }

    let r = env
        .admin(ApiRequest::new(
            "HEAD",
            &format!("/api/admin/analytics/instagram/callback?code=abc&state={state}"),
        ))
        .await;
    assert_eq!(r.status, 405);
    {
        let stored = env.store.state.borrow();
        let settings = &stored.analytics.settings;
        assert_eq!(settings.get("instagram_oauth_state"), Some(&saved));
        assert_eq!(
            settings.get("instagram_connect_error").map(String::as_str),
            Some("Previous legitimate failure")
        );
    }

    for at in [NOW_MS - 16 * 60 * 1000, NOW_MS + 1] {
        let invalid = format!("{state}|{at}");
        env.store
            .state
            .borrow_mut()
            .analytics
            .settings
            .insert("instagram_oauth_state".into(), invalid.clone());
        let r = env.callback(&format!("code=abc&state={state}")).await;
        assert_eq!(
            r.get_header("location"),
            Some("/admin/?view=analytics&connected=failed&platform=instagram")
        );
        {
            let stored = env.store.state.borrow();
            let settings = &stored.analytics.settings;
            assert_eq!(settings.get("instagram_oauth_state"), Some(&invalid));
            assert_eq!(
                settings.get("instagram_connect_error").map(String::as_str),
                Some("Previous legitimate failure")
            );
        }
    }
}

#[tokio::test]
async fn instagram_problems_are_kept_per_platform() {
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);
    let state = env.connect().await;
    env.callback(&format!("code=abc&state={state}")).await;
    // The token is revoked: the next collection records why, and earlier numbers stay.
    env.http.routes.borrow_mut().insert(
        0,
        (
            vec!["/v26.0/me?"],
            400,
            json!({ "error": { "message": "Error validating access token", "type": "OAuthException", "code": 190 } }).to_string(),
        ),
    );
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/sync")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 200);
    let a: orders::analytics::AdminAnalytics = serde_json::from_slice(&r.body).unwrap();
    assert!(a.platforms[0].connected);
    assert!(
        a.platforms[0]
            .last_error
            .contains("Connect Instagram again"),
        "{}",
        a.platforms[0].last_error
    );
    assert_eq!(
        a.platforms[0].last_sync_at.as_deref(),
        Some("2026-12-02T09:00:00Z")
    );
    assert!(a.platforms[0].latest.iter().any(|s| s.key == "followers"));
}

fn fake_tiktok(http: &FakeHttp) {
    http.on(
        &["POST https://open.tiktokapis.com/v2/oauth/token/", "grant_type=authorization_code", "code=tt-code"],
        200,
        // Under an hour left, so the first collection renews it.
        json!({ "access_token": "tt-access", "expires_in": 1800, "refresh_token": "tt-refresh", "refresh_expires_in": 31_536_000, "open_id": "oid-1", "scope": "user.info.basic", "token_type": "Bearer" }),
    );
    http.on(
        &["POST https://open.tiktokapis.com/v2/oauth/token/", "grant_type=refresh_token", "refresh_token=tt-refresh"],
        200,
        json!({ "access_token": "tt-access-2", "expires_in": 86_400, "refresh_token": "tt-refresh-2", "refresh_expires_in": 31_536_000, "open_id": "oid-1" }),
    );
    http.on(
        &["GET https://open.tiktokapis.com/v2/user/info/?fields="],
        200,
        json!({ "data": { "user": { "open_id": "oid-1", "username": "alice.paints", "follower_count": 3000, "following_count": 120, "likes_count": 90000, "video_count": 60 } }, "error": { "code": "ok", "message": "" } }),
    );
    http.on(
        &["POST https://open.tiktokapis.com/v2/video/list/?fields=", "{\"max_count\":20}"],
        200,
        json!({ "data": { "videos": [
            // 2 and 10 days old: in the 28 days.
            { "id": "v1", "create_time": 1_796_029_200i64, "share_url": "https://www.tiktok.com/@alice.paints/video/v1", "video_description": "Painting", "view_count": 10000, "like_count": 800, "comment_count": 40, "share_count": 60 },
            { "id": "v2", "create_time": 1_795_338_000i64, "share_url": "https://www.tiktok.com/@alice.paints/video/v2", "video_description": "Sketch", "view_count": 5000, "like_count": 300, "comment_count": 20, "share_count": 30 }
        ], "cursor": 123, "has_more": true }, "error": { "code": "ok", "message": "" } }),
    );
    http.on(
        &["POST https://open.tiktokapis.com/v2/video/list/?fields=", "\"cursor\":123"],
        200,
        json!({ "data": { "videos": [
            // 40 days old: kept as a post, not in the 28-day figures.
            { "id": "v3", "create_time": 1_792_746_000i64, "share_url": "https://www.tiktok.com/@alice.paints/video/v3", "video_description": "Old", "view_count": 50000, "like_count": 4000, "comment_count": 100, "share_count": 200 },
            // Older than 90 days: ends the reading.
            { "id": "v4", "create_time": 1_786_000_000i64, "share_url": "https://www.tiktok.com/@alice.paints/video/v4", "view_count": 1, "like_count": 1, "comment_count": 0, "share_count": 0 }
        ], "cursor": 456, "has_more": true }, "error": { "code": "ok", "message": "" } }),
    );
}

#[tokio::test]
async fn tiktok_connects_collects_and_never_adds_views_to_reach() {
    let mut env = TestEnv::new();
    env.config.tiktok = Some(worker_api::analytics::tiktok::App {
        client_key: "ck-1".into(),
        client_secret: "tt-secret".into(),
    });
    fake_tiktok(&env.http);
    let a = env.analytics().await;
    assert!(a.platforms[1].can_connect && !a.platforms[0].can_connect);

    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/tiktok/connect")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let url = r.json_value()["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://www.tiktok.com/v2/auth/authorize/?client_key=ck-1&"));
    assert!(
        url.contains("scope=user.info.basic%2Cuser.info.profile%2Cuser.info.stats%2Cvideo.list")
    );
    assert!(url.contains(
        "redirect_uri=https%3A%2F%2Fsite.test%2Fapi%2Fadmin%2Fanalytics%2Ftiktok%2Fcallback"
    ));
    let state = url.split("state=").nth(1).unwrap().to_string();

    // Declining on TikTok shows on the TikTok card.
    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/analytics/tiktok/callback?error=access_denied&state={state}"),
        ))
        .await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=failed&platform=tiktok")
    );
    let a = env.analytics().await;
    assert!(
        a.platforms[1]
            .last_error
            .contains("TikTok access wasn't allowed"),
        "{}",
        a.platforms[1].last_error
    );
    assert_eq!(a.platforms[0].last_error, "");
    {
        let stored = env.store.state.borrow();
        let settings = &stored.analytics.settings;
        assert!(!settings.contains_key("tiktok_oauth_state"));
        assert!(settings.contains_key("tiktok_connect_error"));
    }

    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/tiktok/connect")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    let url = r.json_value()["url"].as_str().unwrap().to_string();
    let state = url.split("state=").nth(1).unwrap().to_string();
    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/analytics/tiktok/callback?code=tt-code&state={state}"),
        ))
        .await;
    assert_eq!(r.status, 303);
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=tiktok")
    );

    // The short-lived token was renewed and the new one used; none are stored readable.
    let seen = env.http.seen.borrow().clone();
    assert!(seen.iter().any(|u| u.contains("grant_type=refresh_token")));
    assert!(
        seen.iter()
            .rfind(|u| u.contains("/user/info/"))
            .unwrap()
            .ends_with("bearer=tt-access-2")
    );
    assert!(
        seen.iter()
            .filter(|u| u.contains("/video/list/"))
            .all(|u| u.ends_with("bearer=tt-access-2"))
    );
    assert!(
        seen.iter()
            .all(|u| !u.contains("tt-secret") || u.contains("/v2/oauth/token/"))
    );
    let dump = env.dump();
    assert!(
        !dump.contains("tt-access") && !dump.contains("tt-refresh") && !dump.contains("tt-secret")
    );

    let a = env.analytics().await;
    let tt = &a.platforms[1];
    assert_eq!(tt.platform, orders::analytics::Platform::Tiktok);
    assert!(tt.connected);
    assert_eq!(tt.username, "alice.paints");
    assert_eq!(tt.last_error, "");
    let get = |k: &str| tt.latest.iter().find(|s| s.key == k).map(|s| s.value);
    assert_eq!(get("followers"), Some(3000.0));
    assert_eq!(get("likes_total"), Some(90000.0));
    assert_eq!(get("views_28d"), Some(15000.0));
    assert_eq!(get("interactions_28d"), Some(1250.0));
    assert_eq!(get("reach_28d"), None);
    assert_eq!(get("engagement_rate"), Some(1250.0 / 15000.0));
    let ids: Vec<&str> = tt.top_posts.iter().map(|p| p.post_id.as_str()).collect();
    assert_eq!(ids, ["v3", "v1", "v2"]);
    assert_eq!(tt.top_posts[1].posted_at, "2026-11-30T09:00:00Z");

    // Public: TikTok's views stay labelled as views; nothing is called reach.
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    let s: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    let keys: Vec<&str> = s.platforms[0]
        .stats
        .iter()
        .map(|x| x.key.as_str())
        .collect();
    assert_eq!(keys, ["followers", "views_28d", "engagement_rate"]);
    assert!(!String::from_utf8_lossy(&r.body).contains("reach"));
}

impl TestEnv {
    async fn import(&self, platform: &str, name: &str, body: Vec<u8>) -> ApiResponse {
        self.admin(
            ApiRequest::new(
                "POST",
                &format!("/api/admin/analytics/{platform}/import?name={name}"),
            )
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "text/csv")
            .body(body),
        )
        .await
    }
}

fn utf16_file(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend(u.to_le_bytes());
    }
    bytes
}

/// The 28 days up to 1 December 2026 (the test clock's yesterday), oldest first.
fn last_28_days() -> Vec<String> {
    (0..28)
        .rev()
        .map(|back| {
            let d = worker_api::analytics::import::days_from_civil(2026, 12, 1) - back;
            worker_api::time::utc_date(d * 86_400_000)
        })
        .collect()
}

#[tokio::test]
async fn imports_exports_and_typed_figures_into_the_same_model() {
    let env = TestEnv::new();

    // Meta Business Suite: one UTF-16 file per figure, named after it.
    let r = env
        .import(
            "instagram",
            "Reach.csv",
            utf16_file(
                "sep=,\n\"Instagram reach\"\n\"Date\",\"Primary\"\n\"2026-11-29T00:00:00\",\"300\"\n\"2026-11-30T00:00:00\",\"320\"\n\"2026-12-01T00:00:00\",\"1,250\"\n",
            ),
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let res: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    assert_eq!((res.kind.as_str(), res.days), ("daily", 3));
    assert_eq!(
        (res.from.as_str(), res.to.as_str()),
        ("2026-11-29", "2026-12-01")
    );
    assert_eq!(res.stored, vec!["Reach per day"]);
    assert!(res.notes[0].contains("28-day reach"), "{:?}", res.notes);
    let ig = &res.analytics.platforms[0];
    assert!(ig.imported && !ig.connected);
    let reach = ig.series.iter().find(|s| s.metric == "reach").unwrap();
    assert_eq!(
        reach.points.last(),
        Some(&("2026-12-01".to_string(), 1250.0))
    );
    assert!(
        ig.latest.iter().all(|s| s.key != "reach_28d"),
        "daily reach must never be added up"
    );

    let mut csv = String::from("sep=,\n\"Content interactions\"\n\"Date\",\"Primary\"\n");
    for d in last_28_days() {
        csv.push_str(&format!("\"{d}T00:00:00\",\"10\"\n"));
    }
    let r = env
        .import("instagram", "Content%20interactions.csv", utf16_file(&csv))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));

    // The 28-day reach only shows on the insights screen, so it's typed in.
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/instagram/manual")
                .header("sec-fetch-site", "same-origin")
                .header("content-type", "application/json")
                .body(
                    r#"{"day":"2026-12-01","username":"@aliceforonda","followers":1200,"reach_28d":5600}"#,
                ),
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let a = env.analytics().await;
    let ig = &a.platforms[0];
    let get = |k: &str| ig.latest.iter().find(|s| s.key == k).map(|s| s.value);
    assert_eq!(ig.username, "aliceforonda");
    assert_eq!(get("interactions_28d"), Some(280.0));
    assert_eq!(get("reach_28d"), Some(5600.0));
    assert_eq!(get("engagement_rate"), Some(0.05));

    // TikTok Studio overview: dates without a year, interactions from likes, comments, shares.
    let mut csv = String::from("Date,Video views,Profile views,Likes,Comments,Shares\n");
    for d in last_28_days() {
        let (m, day) = (&d[5..7], d[8..].trim_start_matches('0'));
        let month = if m == "11" { "November" } else { "December" };
        csv.push_str(&format!("\"{month} {day}\",100,4,5,2,1\n"));
    }
    let r = env.import("tiktok", "Overview.csv", csv.into_bytes()).await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let res: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(res.days, 28);
    let tt = &res.analytics.platforms[1];
    let get = |k: &str| tt.latest.iter().find(|s| s.key == k).map(|s| s.value);
    assert_eq!(get("views_28d"), Some(2800.0));
    assert_eq!(get("interactions_28d"), Some(224.0));
    assert_eq!(get("engagement_rate"), Some(0.08));
    assert!(get("reach_28d").is_none());

    // TikTok Studio content: the video's id comes from its link.
    let r = env
        .import(
            "tiktok",
            "Content.csv",
            b"Video title,Video link,Post time,Total likes,Total comments,Total shares,Total views\n\
              \"Painting a ball, part 2\",https://www.tiktok.com/@aliceforonda/video/7301234567890,Nov 20,\"1,200\",30,12,\"25,000\"\n"
                .to_vec(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let res: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    let post = &res.analytics.platforms[1].top_posts[0];
    assert_eq!(post.post_id, "7301234567890");
    assert_eq!(post.posted_at, "2026-11-20");
    assert_eq!(post.caption, "Painting a ball, part 2");
    let views = post.metrics.iter().find(|m| m.key == "views").unwrap();
    assert_eq!((views.label.as_str(), views.value), ("Views", 25000.0));

    // Excel files and empty uploads are refused with a reason.
    let r = env
        .import("instagram", "x.xlsx", b"PK\x03\x04data".to_vec())
        .await;
    assert_eq!(r.status, 422);
    assert!(String::from_utf8_lossy(&r.body).contains("CSV"));
    let r = env.import("instagram", "x.csv", vec![]).await;
    assert_eq!(r.status, 400);

    // Imported figures reach the public stats; the daily collection leaves imports alone.
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    let stats: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(stats.platforms[0].stats[0].value, 1200.0);
    let r = env
        .admin(
            ApiRequest::new("POST", "/api/admin/analytics/sync")
                .header("sec-fetch-site", "same-origin"),
        )
        .await;
    assert_eq!(r.status, 200);
    assert!(
        env.http.seen.borrow().is_empty(),
        "imports aren't collected from the API"
    );
}

impl TestEnv {
    async fn manual(&self, platform: &str, body: &str) -> ApiResponse {
        self.admin(
            ApiRequest::new("POST", &format!("/api/admin/analytics/{platform}/manual"))
                .header("sec-fetch-site", "same-origin")
                .header("content-type", "application/json")
                .body(body.to_string()),
        )
        .await
    }
}

#[tokio::test]
async fn typed_figures_name_the_period_they_cover() {
    let env = TestEnv::new();

    // Instagram's Edits export covers 30 days and rounds its figures ("3.2K").
    let r = env
        .manual(
            "instagram",
            r#"{"day":"2026-12-01","username":"ketchupmitalice","followers":3200,"reach_28d":50000,"interactions_28d":5569,"period_days":30}"#,
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let res: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        res.stored,
        ["Followers", "Reach, 30 days", "Interactions, 30 days"]
    );
    let ig = &res.analytics.platforms[0];
    let label = |k: &str| {
        ig.latest
            .iter()
            .find(|s| s.key == k)
            .map(|s| (s.label.clone(), s.value))
    };
    assert_eq!(label("followers"), Some(("Followers".into(), 3200.0)));
    assert_eq!(label("reach_28d"), Some(("Reach, 30 days".into(), 50000.0)));
    let rate = ig
        .latest
        .iter()
        .find(|s| s.key == "engagement_rate")
        .unwrap();
    assert_eq!(rate.label, "Engagement rate, 30 days");
    assert!(rate.note.ends_with("last 30 days"), "{}", rate.note);
    // The period is how the figures are labelled, never a figure of its own.
    assert!(ig.latest.iter().all(|s| s.key != "period_days"));

    // Brands see the same period on the public page.
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    let s: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    let labels: Vec<&str> = s.platforms[0]
        .stats
        .iter()
        .map(|x| x.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["Followers", "Reach, 30 days", "Engagement rate, 30 days"]
    );

    // Typing 28-day figures for the same day puts the 28-day labels back.
    let r = env
        .manual(
            "instagram",
            r#"{"day":"2026-12-01","reach_28d":48000,"interactions_28d":5000}"#,
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let a = env.analytics().await;
    let reach = a.platforms[0]
        .latest
        .iter()
        .find(|s| s.key == "reach_28d")
        .unwrap();
    assert_eq!(reach.label, "Reach, 28 days");

    // A period the insights screens don't offer is refused, and nothing is stored.
    let r = env
        .manual(
            "tiktok",
            r#"{"day":"2026-12-01","views_28d":900,"period_days":29}"#,
        )
        .await;
    assert_eq!(r.status, 400);
    assert!(String::from_utf8_lossy(&r.body).contains("30"));
    let a = env.analytics().await;
    assert!(a.platforms[1].latest.is_empty());

    // An imported TikTok Studio file adds up 28 days, so it labels its day 28 days again.
    let r = env
        .manual(
            "tiktok",
            r#"{"day":"2026-12-01","views_28d":900,"period_days":30}"#,
        )
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let mut csv = String::from("Date,Video views,Likes,Comments,Shares\n");
    for d in last_28_days() {
        csv.push_str(&format!("{d},100,5,2,1\n"));
    }
    let r = env.import("tiktok", "Overview.csv", csv.into_bytes()).await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let res: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    assert!(
        res.stored.iter().all(|l| l != "Days covered"),
        "{:?}",
        res.stored
    );
    let views = res.analytics.platforms[1]
        .latest
        .iter()
        .find(|s| s.key == "views_28d")
        .unwrap();
    assert_eq!(
        (views.label.as_str(), views.value),
        ("Views, 28 days", 2800.0)
    );
}

/// A tetrahedron in the 3D proof format: 4 vertices, 4 triangles.
fn tetra_mesh() -> Vec<u8> {
    let mut b = b"HHM1".to_vec();
    b.extend_from_slice(&4u32.to_le_bytes());
    b.extend_from_slice(&4u32.to_le_bytes());
    for v in [0f32, 0., 0., 10., 10., 10.] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in [[0u16, 0, 0], [65535, 0, 0], [0, 65535, 0], [0, 0, 65535]] {
        for c in v {
            b.extend_from_slice(&c.to_le_bytes());
        }
    }
    // 0 1 2, 0 3 1, 1 3 2, 2 3 0 as zigzag deltas
    for d in [0i8, 1, 1, -2, 3, -2, 1, 2, -1, 2, 1, -3] {
        b.push(((d << 1) ^ (d >> 7)) as u8);
    }
    b
}

#[tokio::test]
async fn model_proofs_are_wiped_when_the_order_closes() {
    let mut env = TestEnv::new();
    let a = place_custom_print(&env).await;
    let photo = env
        .submit(&OrderRequest {
            needed_by: "2027-01-21".into(),
            ..banner()
        })
        .await;
    assert_eq!(photo.status, 201);
    let photo_order: OrderCreated = serde_json::from_slice(&photo.body).unwrap();
    let mesh = tetra_mesh();
    let r = env
        .admin(proof_req(
            &a.order_number,
            "model/x-hoksi-mesh",
            &mesh[..40],
            "",
        ))
        .await;
    assert_eq!(r.status, 400, "cut short");
    let r = env
        .admin(proof_req(&a.order_number, "model/x-hoksi-mesh", PNG, ""))
        .await;
    assert_eq!(r.status, 400, "not a mesh");
    let r = env
        .admin(proof_req(
            &a.order_number,
            orders::MODEL_PROOF_TYPE,
            &mesh,
            "3D draft",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let pid = d.view.proofs.last().unwrap().id;
    let photo = upload(&env, &photo_order.order_number).await;

    let fetch = |id: i64| {
        ApiRequest::new("GET", &format!("/api/orders/proofs/{id}"))
            .header("x-order-token", &a.status_token)
    };
    let r = env.call(fetch(pid)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, mesh);
    assert_eq!(r.get_header("content-type"), Some(orders::MODEL_PROOF_TYPE));

    let r = env
        .admin(patch(&a.order_number, &set_status(OrderStatus::Completed)))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let r = env
        .admin(ApiRequest::new("GET", &format!("/api/admin/proofs/{pid}")))
        .await;
    assert_eq!(r.status, 410);
    assert!(
        env.store
            .state
            .borrow()
            .proofs
            .iter()
            .any(|(m, d)| m.id == pid && d.is_empty())
    );
    // Closing a photo-only order retains its photo.
    let r = env
        .admin(patch(
            &photo_order.order_number,
            &set_status(OrderStatus::Completed),
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/proofs/{photo}"),
        ))
        .await;
    assert_eq!(r.body, PNG);

    // Key rotation skips the emptied proof instead of failing on it.
    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    let r = env
        .admin(ApiRequest::new("POST", "/api/admin/rotate-keys"))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
}

fn gallery_upload(content_type: &str, data: &str) -> ApiRequest {
    ApiRequest::new("POST", "/api/admin/gallery/images").json(&GalleryUpload {
        content_type: content_type.into(),
        data: data.into(),
    })
}

fn gallery_photo(src: String) -> GalleryPhoto {
    GalleryPhoto {
        src,
        title: "Synthetic sample".into(),
        alt: "A synthetic test image".into(),
        width: 1,
        height: 1,
    }
}

fn save_gallery(photos: &[GalleryPhoto]) -> ApiRequest {
    ApiRequest::new("PUT", "/api/admin/gallery").json(&photos)
}

async fn upload_gallery_png(env: &TestEnv) -> String {
    let png = base64::engine::general_purpose::STANDARD.encode(PNG);
    let response = env.admin(gallery_upload("image/png", &png)).await;
    assert_eq!(response.status, 201);
    let image: GalleryImageCreated = serde_json::from_slice(&response.body).unwrap();
    assert!(image.src.starts_with("/api/admin/gallery/images/"));
    image.src
}

fn public_gallery_src(draft_src: &str) -> String {
    format!(
        "/api/gallery/{}",
        draft_src
            .strip_prefix("/api/admin/gallery/images/")
            .unwrap()
    )
}

async fn read_gallery(env: &TestEnv) -> Option<Vec<GalleryPhoto>> {
    let response = env.call(ApiRequest::new("GET", "/api/gallery")).await;
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

#[tokio::test]
async fn gallery_requires_admin_for_both_mutations() {
    let env = TestEnv::new();
    let png = base64::engine::general_purpose::STANDARD.encode(PNG);
    assert_eq!(read_gallery(&env).await, None);
    assert_eq!(
        env.call(gallery_upload("image/png", &png)).await.status,
        403
    );
    assert_eq!(env.call(save_gallery(&[])).await.status, 403);
    assert_eq!(read_gallery(&env).await, None);
    assert_eq!(env.admin(save_gallery(&[])).await.status, 200);
    assert_eq!(read_gallery(&env).await, Some(vec![]));
}

#[tokio::test]
async fn gallery_upload_stays_private_until_saved_then_serves_publicly() {
    let env = TestEnv::new();
    let png = base64::engine::general_purpose::STANDARD.encode(PNG);
    for (declared, bytes) in [("image/jpeg", png.as_str()), ("image/png", "!")] {
        assert_eq!(env.admin(gallery_upload(declared, bytes)).await.status, 400);
    }
    let draft_src = upload_gallery_png(&env).await;
    let public_src = public_gallery_src(&draft_src);
    assert_eq!(read_gallery(&env).await, None);
    assert_eq!(
        env.call(ApiRequest::new("GET", &public_src)).await.status,
        404
    );
    assert_eq!(
        env.call(ApiRequest::new("GET", &draft_src)).await.status,
        403
    );
    let preview = env.admin(ApiRequest::new("GET", &draft_src)).await;
    assert_eq!(preview.status, 200);
    assert_eq!(preview.get_header("content-type"), Some("image/png"));
    assert_eq!(preview.body, PNG);

    let response = env.admin(save_gallery(&[gallery_photo(draft_src)])).await;
    assert_eq!(response.status, 200);
    let saved: Vec<GalleryPhoto> = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(saved[0].src, public_src);
    assert_eq!(read_gallery(&env).await, Some(saved.clone()));
    let image = env.call(ApiRequest::new("GET", &public_src)).await;
    assert_eq!(image.status, 200);
    assert_eq!(image.get_header("content-type"), Some("image/png"));
    assert_eq!(image.body, PNG);
}

#[tokio::test]
async fn gallery_rejects_invalid_saves_without_changing_saved_list_or_uploads() {
    let env = TestEnv::new();
    let draft_src = upload_gallery_png(&env).await;
    let kept = gallery_photo(draft_src);
    let site = gallery_photo("/assets/hoksi/gallery/birthday-bunting.jpg".into());
    let response = env.admin(save_gallery(&[site, kept])).await;
    assert_eq!(response.status, 200);
    let saved: Vec<GalleryPhoto> = serde_json::from_slice(&response.body).unwrap();
    let kept = saved[1].clone();
    let src = kept.src.clone();
    let mut blank_alt = kept.clone();
    blank_alt.alt = " \t ".into();
    for invalid in [
        vec![kept.clone(), kept],
        vec![blank_alt],
        vec![gallery_photo("/assets/other/image.png".into())],
        vec![gallery_photo("/api/gallery/9223372036854775807".into())],
    ] {
        assert_eq!(env.admin(save_gallery(&invalid)).await.status, 400);
        assert_eq!(read_gallery(&env).await.as_ref(), Some(&saved));
        assert_eq!(env.call(ApiRequest::new("GET", &src)).await.status, 200);
    }
}

#[tokio::test]
async fn gallery_accepts_40_and_rejects_41_then_removes_omitted_uploads() {
    let env = TestEnv::new();
    let mut photos = Vec::new();
    for _ in 0..MAX_GALLERY_PHOTOS {
        photos.push(gallery_photo(upload_gallery_png(&env).await));
    }
    let response = env.admin(save_gallery(&photos)).await;
    assert_eq!(response.status, 200);
    let mut photos: Vec<GalleryPhoto> = serde_json::from_slice(&response.body).unwrap();
    let extra = gallery_photo(upload_gallery_png(&env).await);
    let extra_draft_src = extra.src.clone();
    let extra_src = public_gallery_src(&extra_draft_src);
    let mut too_many = photos.clone();
    too_many.push(extra);
    assert_eq!(env.admin(save_gallery(&too_many)).await.status, 400);
    assert_eq!(read_gallery(&env).await.as_ref(), Some(&photos));
    assert_eq!(
        env.call(ApiRequest::new("GET", &extra_src)).await.status,
        404,
        "a refused save must not publish an upload"
    );
    assert_eq!(
        env.admin(ApiRequest::new("GET", &extra_draft_src))
            .await
            .status,
        200,
        "a refused save must retain the admin's draft preview"
    );

    let omitted = photos.remove(0);
    assert_eq!(env.admin(save_gallery(&photos)).await.status, 200);
    assert_eq!(read_gallery(&env).await.as_ref(), Some(&photos));
    for removed in [&omitted.src, &extra_src] {
        assert_eq!(env.call(ApiRequest::new("GET", removed)).await.status, 404);
    }
    assert_eq!(
        env.admin(ApiRequest::new("GET", &extra_draft_src))
            .await
            .status,
        404
    );
    assert_eq!(
        env.call(ApiRequest::new("GET", &photos[0].src))
            .await
            .status,
        200
    );
}

// Independent cross-checks for sliced-file quotes and the model/print proof workflow.
fn update_mail_quote(
    order: &OrderCreated,
    description: &str,
    status: Option<OrderStatus>,
) -> ApiRequest {
    let items = if description.is_empty() {
        Vec::new()
    } else {
        vec![InvoiceItem {
            description: description.into(),
            quantity: 1,
            unit_price_cents: 3143,
        }]
    };
    patch(
        &order.order_number,
        &AdminUpdate {
            status,
            invoice_items: Some(items),
            ..Default::default()
        },
    )
}

async fn update_mail_put_slice(env: &TestEnv, order: &OrderCreated, grams: f64) {
    let proof = PrintProof::new(grams, 2400).unwrap();
    let data = serde_json::to_vec(&proof).unwrap();
    let req = proof_req(&order.order_number, orders::PRINT_PROOF_TYPE, &data, "");
    assert_eq!(env.admin(req).await.status, 200);
}

#[tokio::test]
async fn update_mail_price_ignores_same_and_cleared_items() {
    use worker_api::confirm::UpdateKind;

    let env = TestEnv::new();
    env.clock.advance_secs(-1);
    let order = place_custom_print(&env).await;
    env.mails.0.borrow_mut().clear();
    update_mail_put_slice(&env, &order, 10.0).await;
    let save = |description| update_mail_quote(&order, description, None);
    let description = "Synthetic private quote line";
    assert_eq!(env.admin(save(description)).await.status, 200);
    {
        let mails = env.mails.0.borrow();
        assert!(matches!(
            mails.as_slice(),
            [(
                _,
                Confirmation::Update {
                    what: UpdateKind::Proof,
                    ..
                }
            )]
        ));
    }
    env.clock.advance_secs(1);
    env.mails.0.borrow_mut().clear();
    assert_eq!(
        env.admin(save("  Synthetic private quote line  "))
            .await
            .status,
        200
    );
    assert_eq!(env.admin(save("")).await.status, 200);
    assert!(env.mails.0.borrow().is_empty());
    assert_eq!(env.admin(save(description)).await.status, 200);
    let mails = env.mails.0.borrow();
    let [(to, mail)] = mails.as_slice() else {
        panic!("expected one price update");
    };
    assert!(matches!(
        mail,
        Confirmation::Update { order_number, what: UpdateKind::Price }
            if order_number == &order.order_number
    ));
    let body = worker_api::confirm::confirmation_body(
        "studio@example.com",
        to,
        None,
        Some("archive@example.com"),
        mail,
        "https://site.test",
    );
    for private in [
        description,
        "3143",
        "31.43",
        "31,43",
        order.status_token.as_str(),
    ] {
        assert!(!body.contains(private));
    }
}

async fn update_mail_status(env: &TestEnv, order: &OrderCreated) -> OrderStatusView {
    let res = env.status(&order.status_token).await;
    assert_eq!(res.status, 200);
    serde_json::from_slice(&res.body).unwrap()
}

#[tokio::test]
async fn update_mail_rebinding_an_identical_quote_notifies_when_it_becomes_visible() {
    use worker_api::confirm::UpdateKind;

    let env = TestEnv::new();
    env.clock.advance_secs(-1);
    let order = place_custom_print(&env).await;
    let save = || update_mail_quote(&order, "Synthetic print", None);
    update_mail_put_slice(&env, &order, 10.0).await;
    assert_eq!(env.admin(save()).await.status, 200);
    let status = || update_mail_status(&env, &order);
    let old_proof = status().await.print_price_proof.unwrap();
    update_mail_put_slice(&env, &order, 11.0).await;
    assert!(status().await.print_price.is_empty());
    env.clock.advance_secs(1);
    env.mails.0.borrow_mut().clear();
    assert_eq!(env.admin(save()).await.status, 200);
    let view = status().await;
    assert_ne!(view.print_price_proof.unwrap(), old_proof);
    assert_eq!(view.print_price[0].unit_price_cents, 3143);
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(
            _,
            Confirmation::Update {
                what: UpdateKind::Price,
                ..
            }
        )]
    ));
}

#[tokio::test]
async fn update_mail_does_not_duplicate_the_invoice() {
    let mut env = TestEnv::new();
    env.config.seller = Some(worker_api::invoice::Seller {
        name: "Test Seller".into(),
        address: "Teststr. 1, 12345 Teststadt".into(),
        iban: "DE00 0000 0000 0000 0000 00".into(),
        ..Default::default()
    });
    let order = env.place().await;
    env.mails.0.borrow_mut().clear();
    let req = update_mail_quote(&order, "Synthetic banner", Some(OrderStatus::InProgress));
    let res = env.admin(req).await;
    assert_eq!(res.status, 200);
    let detail: AdminOrderDetail = serde_json::from_slice(&res.body).unwrap();
    assert!(detail.invoice_sent_at.is_some());
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(_, Confirmation::Invoice { order_number, .. })] if order_number == &order.order_number
    ));
}

async fn place_custom_print(env: &TestEnv) -> OrderCreated {
    let r = env
        .submit(&OrderRequest {
            kind: Some(OrderKind::Print3d),
            banner_size: None,
            print_tier: Some(PrintTier::Medium),
            print_colors: vec!["red".into(), "blue".into()],
            ..banner()
        })
        .await;
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    serde_json::from_slice(&r.body).unwrap()
}

fn approve_print_step(token: &str, id: i64, signature: Option<SignatureInput>) -> ApiRequest {
    ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
        token: token.into(),
        proof_id: Some(id),
        approve: true,
        message: String::new(),
        signature,
        turnstile_token: PASS.into(),
    })
}

#[test]
fn print_quotes_pin_rounding_optional_fees_minimum_and_input_bounds() {
    let rates = PrintRates::default();
    assert_eq!(rates.print_price_cents(10.0, 2400, 15), 795);
    assert_eq!(rates.print_price_cents(60.0, 14_400, 30), 2172);
    assert_eq!(rates.print_price_cents(300.0, 36_000, 48), 4995);
    for grams in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(
            rates.print_price_cents(grams, 60, 900),
            rates.print_price_cents(0.0, 60, 600)
        );
    }
    let list = PriceList::default();
    let custom = list.print_quote(Some(PrintTier::Medium), 2.0, 300, 0, false);
    assert_eq!(custom.len(), 2);
    assert_eq!(custom[1].description, "Design fee, medium");
    assert_eq!(custom[1].unit_price_cents, 5000);
    let raised = PriceList {
        print_minimum_cents: 8000,
        ..PriceList::default()
    }
    .print_quote(Some(PrintTier::Medium), 2.0, 300, 0, false);
    assert_eq!(raised[0].unit_price_cents, 3000);
    for (tier, reorder) in [
        (None, false),
        (Some(PrintTier::Ornament), false),
        (Some(PrintTier::Medium), true),
    ] {
        let quote = list.print_quote(tier, 2.0, 300, 0, reorder);
        assert_eq!(quote.len(), 1);
        assert_eq!(quote[0].unit_price_cents, 1500);
    }
    assert_eq!(
        PrintTier::from_print_size("Medium custom piece: synthetic"),
        Some(PrintTier::Medium)
    );
    assert_eq!(PrintTier::from_print_size("Unknown custom piece"), None);
    assert_eq!(PrintProof::new(61.26, 14_703).unwrap().grams_tenths, 613);
    assert!(PrintProof::new(5000.0, 7 * 86_400).is_ok());
    assert!(PrintProof::new(5000.1, 7 * 86_400).is_err());
    assert!(PrintProof::new(5000.0, 7 * 86_400 + 1).is_err());
    assert!(PrintProof::new(-0.1, 0).is_err());
    assert!(PrintProof::new(f64::NAN, 0).is_err());
}

#[tokio::test]
async fn print_rates_round_trip_only_through_admin_and_bad_save_leaves_old_value() {
    let env = TestEnv::new();
    let rates = PrintRates {
        filament_cents_per_kg: 0,
        machine_cents_per_hour: MAX_LIST_PRICE_CENTS,
        hands_on_cents_per_hour: 4500,
        markup_percent: 500,
    };
    let put = |rates| {
        ApiRequest::new("PUT", "/api/admin/prices").json(&PriceList {
            print_rates: Some(rates),
            ..PriceList::default()
        })
    };
    let get = |path| ApiRequest::new("GET", path);
    assert!(
        serde_json::from_value::<PriceList>(json!({}))
            .unwrap()
            .print_rates
            .is_none()
    );
    assert_eq!(env.admin(put(rates)).await.status, 200);
    for bad in [
        PrintRates {
            filament_cents_per_kg: -1,
            ..rates
        },
        PrintRates {
            machine_cents_per_hour: MAX_LIST_PRICE_CENTS + 1,
            ..rates
        },
        PrintRates {
            hands_on_cents_per_hour: -1,
            ..rates
        },
        PrintRates {
            markup_percent: -1,
            ..rates
        },
        PrintRates {
            markup_percent: 501,
            ..rates
        },
    ] {
        assert_eq!(env.admin(put(bad)).await.status, 400);
    }
    let admin = env.admin(get("/api/admin/prices")).await;
    assert_eq!(admin.status, 200);
    assert_eq!(admin.json_value()["print_rates"], json!(rates));
    let public = env.call(get("/api/prices")).await;
    assert_eq!(public.status, 200);
    assert!(public.json_value().get("print_rates").is_none());
}

#[tokio::test]
async fn print_proof_upload_rejects_bad_inputs_and_stores_only_normalized_metadata() {
    let env = TestEnv::new();
    let custom = place_custom_print(&env).await;
    let banner = env.place().await;
    let p = PrintProof::new(60.1, 14_703).unwrap();
    let data = serde_json::to_vec(&p).unwrap();
    for (number, bytes) in [
        (custom.order_number.as_str(), &b"not JSON"[..]),
        (
            custom.order_number.as_str(),
            &b"{\"grams_tenths\":50001,\"seconds\":60}"[..],
        ),
        (banner.order_number.as_str(), data.as_slice()),
    ] {
        assert_eq!(
            env.admin(proof_req(number, orders::PRINT_PROOF_TYPE, bytes, ""))
                .await
                .status,
            400
        );
    }
    assert!(env.store.state.borrow().proofs.is_empty());
    let padded = format!("  {}  ", String::from_utf8(data.clone()).unwrap());
    let r = env
        .admin(proof_req(
            &custom.order_number,
            orders::PRINT_PROOF_TYPE,
            padded.as_bytes(),
            "Synthetic slice",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let r = env.status(&custom.status_token).await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.proofs[0].print, Some(p));
    assert!(r.json_value().get("print_price").is_none());
    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/proofs/{}", v.proofs[0].id),
        ))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, data);
}

#[tokio::test]
async fn model_approval_does_not_start_production_then_priced_print_approval_does() {
    let mut env = TestEnv::new();
    env.config.seller = Some(worker_api::invoice::Seller {
        name: "Test Seller".into(),
        address: "Teststr. 1, 12345 Teststadt".into(),
        iban: "DE00 0000 0000 0000 0000 00".into(),
        ..Default::default()
    });
    let o = place_custom_print(&env).await;
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "Synthetic model",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let model = d.view.proofs.last().unwrap().id;
    let r = env
        .call(approve_print_step(&o.status_token, model, None))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Confirmed);
    assert!(v.signed_at.is_none());
    assert_eq!(
        v.proofs.iter().find(|p| p.id == model).unwrap().state,
        ProofState::Approved
    );
    let invoice_notices = || {
        env.notices.0.borrow().iter().filter(|n| matches!(n, Notice::InvoiceWaiting{order_number} if *order_number == o.order_number)).count()
    };
    let invoice_mails = || {
        env.mails
            .0
            .borrow()
            .iter()
            .filter(|(_, c)| matches!(c, Confirmation::Invoice { .. }))
            .count()
    };
    assert_eq!((invoice_notices(), invoice_mails()), (0, 0));
    let bytes = serde_json::to_vec(&PrintProof::new(60.0, 14_400).unwrap()).unwrap();
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::PRINT_PROOF_TYPE,
            &bytes,
            "Synthetic slice",
        ))
        .await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let print = d.view.proofs.iter().find(|p| p.print.is_some()).unwrap().id;
    let before = env.status(&o.status_token).await.json_value();
    assert_eq!(
        env.call(approve_print_step(&o.status_token, print, sig_for(true)))
            .await
            .status,
        409
    );
    assert_eq!(env.status(&o.status_token).await.json_value(), before);
    assert_eq!((invoice_notices(), invoice_mails()), (0, 0));
    let items = vec![InvoiceItem {
        description: "Synthetic print".into(),
        quantity: 1,
        unit_price_cents: 2172,
    }];
    let r = env
        .admin(patch(
            &o.order_number,
            &AdminUpdate {
                invoice_items: Some(items.clone()),
                ..Default::default()
            },
        ))
        .await;
    assert_eq!(r.status, 200);
    let r = env.status(&o.status_token).await;
    assert_eq!(r.json_value()["print_price"], json!(items));
    assert_eq!(r.json_value()["print_price_proof"], json!(print));

    // A revised slice replaces the pending print, not the approved model.
    // It must not show or accept the quote saved for the old slice.
    let revised = PrintProof::new(65.0, 15_300).unwrap();
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::PRINT_PROOF_TYPE,
            &serde_json::to_vec(&revised).unwrap(),
            "Revised synthetic slice",
        ))
        .await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(d.view.proofs.len(), 2);
    assert!(
        d.view
            .proofs
            .iter()
            .any(|p| p.id == model && p.state == ProofState::Approved)
    );
    assert!(!d.view.proofs.iter().any(|p| p.id == print));
    let print = d
        .view
        .proofs
        .iter()
        .find(|p| p.print == Some(revised))
        .unwrap()
        .id;
    let r = env.status(&o.status_token).await;
    let before = r.json_value();
    assert!(before.get("print_price").is_none());
    assert!(before.get("print_price_proof").is_none());
    assert_eq!(
        env.call(approve_print_step(&o.status_token, print, sig_for(true)))
            .await
            .status,
        409
    );
    assert_eq!(env.status(&o.status_token).await.json_value(), before);
    assert_eq!((invoice_notices(), invoice_mails()), (0, 0));

    let revised_items = vec![InvoiceItem {
        description: "Revised synthetic print".into(),
        quantity: 1,
        unit_price_cents: 2400,
    }];
    assert_eq!(
        env.admin(patch(
            &o.order_number,
            &AdminUpdate {
                invoice_items: Some(revised_items.clone()),
                ..Default::default()
            }
        ))
        .await
        .status,
        200
    );
    let r = env.status(&o.status_token).await;
    assert_eq!(r.json_value()["print_price"], json!(revised_items));
    assert_eq!(r.json_value()["print_price_proof"], json!(print));
    assert_eq!(
        env.call(approve_print_step(&o.status_token, print, None))
            .await
            .status,
        400
    );
    let r = env
        .call(approve_print_step(&o.status_token, print, sig_for(true)))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::InProgress);
    assert!(v.signed_at.is_some());
    assert_eq!(
        v.proofs.iter().find(|p| p.id == print).unwrap().state,
        ProofState::Approved
    );
    assert_eq!(invoice_mails(), 1);
    let r = env
        .admin(ApiRequest::new(
            "GET",
            &format!("/api/admin/orders/{}", o.order_number),
        ))
        .await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(d.signature.unwrap().proof_id, Some(print));
    assert_eq!(d.invoice_items, revised_items);
    assert!(d.invoice_sent_at.is_some());
}

#[tokio::test]
async fn model_approval_ignores_an_unused_signature() {
    let env = TestEnv::new();
    let o = place_custom_print(&env).await;
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "Synthetic model",
        ))
        .await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let model = d.view.proofs.last().unwrap().id;
    let r = env
        .call(approve_print_step(
            &o.status_token,
            model,
            Some(SignatureInput::default()),
        ))
        .await;
    assert_eq!(
        r.status, 200,
        "optional signature must be ignored for model approval"
    );
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Confirmed);
}

#[tokio::test]
async fn proof_removal_checks_admin_order_and_approval_before_changing_anything() {
    let env = TestEnv::new();
    let first = env.place().await;
    let second = env.place().await;
    let pid = upload(&env, &first.order_number).await;
    let remove = |number: &str, id: &str| {
        ApiRequest::new("DELETE", &format!("/api/admin/orders/{number}/proofs/{id}"))
    };
    let id = pid.to_string();
    let fetch = || ApiRequest::new("GET", &format!("/api/admin/proofs/{pid}"));
    assert_eq!(env.call(remove(&first.order_number, &id)).await.status, 403);
    assert_eq!(
        env.admin(remove(&first.order_number, &id).header("sec-fetch-site", "cross-site"))
            .await
            .status,
        403
    );
    assert_eq!(env.admin(remove("HH-NOTFOUND", &id)).await.status, 404);
    for (number, bad_id) in [
        (first.order_number.as_str(), "not-a-number"),
        (second.order_number.as_str(), id.as_str()),
    ] {
        let r = env.admin(remove(number, bad_id)).await;
        assert_eq!(r.status, 404);
        assert_eq!(r.json_value()["error"], "No such proof.");
    }
    assert_eq!(env.admin(fetch()).await.body, PNG);
    assert_eq!(
        env.call(approve_print_step(&first.status_token, pid, sig_for(true)))
            .await
            .status,
        200
    );
    assert_eq!(
        env.admin(remove(&first.order_number, &id)).await.status,
        409
    );
    let r = env.admin(fetch()).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, PNG);
    let r = env.status(&first.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::InProgress);
    assert_eq!(v.proofs[0].state, ProofState::Approved);
}

#[tokio::test]
async fn removing_last_waiting_proof_returns_to_confirmed_and_keeps_feedback_text() {
    for changes in [false, true] {
        let env = TestEnv::new();
        let order = env.place().await;
        let pid = upload(&env, &order.order_number).await;
        if changes {
            let r = env
                .call(
                    ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
                        token: order.status_token.clone(),
                        proof_id: Some(pid),
                        approve: false,
                        message: "A synthetic change request".into(),
                        signature: None,
                        turnstile_token: PASS.into(),
                    }),
                )
                .await;
            assert_eq!(r.status, 200);
        }
        let before: OrderStatusView =
            serde_json::from_slice(&env.status(&order.status_token).await.body).unwrap();
        assert_eq!(before.proofs.len(), 1);
        assert_eq!(
            before.proofs[0].state,
            if changes {
                ProofState::ChangesRequested
            } else {
                ProofState::Pending
            }
        );
        let remove = || {
            ApiRequest::new(
                "DELETE",
                &format!("/api/admin/orders/{}/proofs/{pid}", order.order_number),
            )
        };
        let r = env.admin(remove()).await;
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(d.view.status, OrderStatus::Confirmed);
        assert!(d.view.proofs.is_empty());
        assert_eq!(env.admin(remove()).await.status, 404);
        for (path, admin) in [
            (format!("/api/admin/proofs/{pid}"), true),
            (format!("/api/orders/proofs/{pid}"), false),
        ] {
            let request = ApiRequest::new("GET", &path);
            let r = if admin {
                env.admin(request).await
            } else {
                env.call(request.header("x-order-token", &order.status_token))
                    .await
            };
            assert_eq!(r.status, 404);
        }
        let after: OrderStatusView =
            serde_json::from_slice(&env.status(&order.status_token).await.body).unwrap();
        assert_eq!(after.status, OrderStatus::Confirmed);
        assert!(after.proofs.is_empty());
        assert_eq!(after.messages.len(), usize::from(changes));
        if changes {
            assert_eq!(before.messages[0].proof_id, Some(pid));
            assert_eq!(after.messages[0].body, before.messages[0].body);
            assert_eq!(after.messages[0].proof_id, None);
        }
    }
}

#[tokio::test]
async fn removing_the_priced_print_requires_a_new_quote_for_its_replacement() {
    let env = TestEnv::new();
    let o = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &o).await;
    assert_eq!(
        env.call(approve_print_step(&o.status_token, model, None))
            .await
            .status,
        200
    );
    let upload_print = |p: PrintProof| {
        proof_req(
            &o.order_number,
            orders::PRINT_PROOF_TYPE,
            &serde_json::to_vec(&p).unwrap(),
            "Synthetic print",
        )
    };
    let items = |cents| {
        vec![InvoiceItem {
            description: "Synthetic print".into(),
            quantity: 1,
            unit_price_cents: cents,
        }]
    };
    let price = |cents| {
        patch(
            &o.order_number,
            &AdminUpdate {
                invoice_items: Some(items(cents)),
                ..Default::default()
            },
        )
    };
    let first = PrintProof::new(60.0, 14_400).unwrap();
    let r = env.admin(upload_print(first)).await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let old = d.view.proofs.iter().find(|p| p.print.is_some()).unwrap().id;
    assert_eq!(env.admin(price(2172)).await.status, 200);
    let v: OrderStatusView =
        serde_json::from_slice(&env.status(&o.status_token).await.body).unwrap();
    assert_eq!(v.print_price_proof, Some(old));
    assert_eq!(v.print_price, items(2172));
    let remove = ApiRequest::new(
        "DELETE",
        &format!("/api/admin/orders/{}/proofs/{old}", o.order_number),
    );
    let r = env.admin(remove).await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::AwaitingFeedback);
    assert_eq!(d.view.status, OrderStatus::Confirmed);
    assert!(d.view.print_price_proof.is_none() && d.view.print_price.is_empty());
    let r = env
        .call(approve_print_step(&o.status_token, old, sig_for(true)))
        .await;
    assert_eq!(r.status, 404, "removed proof no longer exists");

    let revised = PrintProof::new(65.0, 15_300).unwrap();
    let r = env.admin(upload_print(revised)).await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let new = d
        .view
        .proofs
        .iter()
        .find(|p| p.print == Some(revised))
        .unwrap()
        .id;
    assert_ne!(new, old);
    assert!(d.view.print_price_proof.is_none() && d.view.print_price.is_empty());
    let r = env
        .call(approve_print_step(&o.status_token, new, sig_for(true)))
        .await;
    assert_eq!(r.status, 409, "replacement has no saved price yet");
    assert_eq!(env.admin(price(2400)).await.status, 200);
    let v: OrderStatusView =
        serde_json::from_slice(&env.status(&o.status_token).await.body).unwrap();
    assert_eq!(v.print_price_proof, Some(new));
    assert_eq!(v.print_price, items(2400));
    let r = env
        .call(approve_print_step(&o.status_token, new, sig_for(true)))
        .await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::InProgress);
    assert_eq!(
        v.proofs.iter().find(|p| p.id == new).unwrap().state,
        ProofState::Approved
    );
}

#[tokio::test]
async fn proof_type_matches_the_order_and_refusals_do_not_store_or_change_status() {
    let mesh = tetra_mesh();
    let print = serde_json::to_vec(&PrintProof::new(60.0, 14_400).unwrap()).unwrap();
    let photo_rejection =
        "3D print orders take an STL model or a sliced .gcode or .bgcode file, not photos.";
    let slice_rejection =
        "STL and G-code proofs are only for 3D print orders. This order takes photos.";
    for kind in OrderKind::ALL {
        let env = TestEnv::new();
        let created = if kind == OrderKind::Print3d {
            place_custom_print(&env).await
        } else {
            let request = OrderRequest {
                kind: Some(kind),
                banner_size: (kind == OrderKind::Banner).then_some(BannerSize::M),
                ball_type: (kind == OrderKind::PaintedBall).then_some(BallType::Volleyball),
                ..banner()
            };
            let r = env.submit(&request).await;
            assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
            serde_json::from_slice::<OrderCreated>(&r.body).unwrap()
        };
        let post = |mime, data| {
            env.admin(proof_req(
                &created.order_number,
                mime,
                data,
                "Synthetic proof",
            ))
        };
        let is_print = kind == OrderKind::Print3d;
        let types = [
            ("image/png", PNG, !is_print, photo_rejection),
            (
                orders::MODEL_PROOF_TYPE,
                mesh.as_slice(),
                is_print,
                slice_rejection,
            ),
            (
                orders::PRINT_PROOF_TYPE,
                print.as_slice(),
                is_print,
                slice_rejection,
            ),
        ];
        for (mime, data, _, error) in types.into_iter().filter(|(_, _, allowed, _)| !allowed) {
            let r = post(mime, data).await;
            assert_eq!(r.status, 400, "{kind:?} {mime}");
            assert_eq!(r.json_value()["error"], error);
        }
        assert!(env.store.state.borrow().proofs.is_empty());
        let r = env.status(&created.status_token).await;
        let view: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(view.status, OrderStatus::Received);
        for (mime, data, _, _) in types.into_iter().filter(|(_, _, allowed, _)| *allowed) {
            let r = post(mime, data).await;
            assert_eq!(
                r.status,
                200,
                "{kind:?} {mime}: {}",
                String::from_utf8_lossy(&r.body)
            );
            let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
            assert_eq!(d.view.status, OrderStatus::AwaitingFeedback);
            assert!(d.view.proofs.iter().any(|p| p.content_type == mime));
        }
    }
}

#[tokio::test]
async fn upload_format_and_closed_order_errors_precede_the_kind_rule() {
    let env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let post = |mime, bytes| {
        env.admin(proof_req(
            &order.order_number,
            mime,
            bytes,
            "Synthetic proof",
        ))
    };
    assert_eq!(post("image/gif", b"GIF89a").await.status, 415);
    let bad = post("image/png", b"not a photo").await;
    assert_eq!(bad.status, 400);
    assert!(
        !bad.json_value()["error"]
            .as_str()
            .unwrap()
            .contains("not photos")
    );
    let r = env
        .admin(patch(
            &order.order_number,
            &set_status(OrderStatus::Completed),
        ))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(post("image/png", PNG).await.status, 409);
    assert!(env.store.state.borrow().proofs.is_empty());
}

fn cancel_order_request(token: &str, turnstile: &str) -> ApiRequest {
    ApiRequest::new("POST", "/api/orders/cancel").json(&CancelRequest {
        token: token.into(),
        turnstile_token: turnstile.into(),
    })
}

#[tokio::test]
async fn customer_cancel_releases_booking_wipes_model_and_notifies_once() {
    let env = TestEnv::new();
    let o = place_custom_print(&env).await;
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "Synthetic model",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let id = d.view.proofs[0].id;
    // Model-only approval reserves the day but is not the signed agreement.
    let r = env
        .call(approve_print_step(&o.status_token, id, None))
        .await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Confirmed);
    assert!(v.signed_at.is_none());
    assert_eq!(unavailable(&env).await, ["2027-01-20"]);
    let fetch = || ApiRequest::new("GET", &format!("/api/admin/proofs/{id}"));
    assert_eq!(env.admin(fetch()).await.body, tetra_mesh());
    env.clock.advance_secs(30 * 86_400);
    let r = env.status(&o.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert!(v.can_cancel && v.cancel_until.is_none());

    let r = env.call(cancel_order_request(&o.status_token, PASS)).await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Cancelled);
    assert!(v.cancel_until.is_none());
    assert!(!v.can_cancel);
    assert!(unavailable(&env).await.is_empty());
    let r = env
        .call(
            ApiRequest::new("GET", &format!("/api/orders/proofs/{id}"))
                .header("x-order-token", &o.status_token),
        )
        .await;
    assert_eq!(r.status, 410);
    assert!(
        env.store
            .state
            .borrow()
            .proofs
            .iter()
            .any(|(m, data)| m.id == id && data.is_empty())
    );
    assert_eq!(
        env.call(cancel_order_request(&o.status_token, PASS))
            .await
            .status,
        409
    );
    let notices = env.notices.0.borrow();
    assert_eq!(
        notices
            .iter()
            .filter(|n| matches!(
                n, Notice::Cancelled { order_number } if order_number == &o.order_number
            ))
            .count(),
        1
    );
}

#[tokio::test]
async fn signed_cancellation_deadline_starts_at_signing_and_is_exclusive() {
    let env = TestEnv::new();
    assert_eq!(orders::agreement::CANCELLATION_DAYS, 14);
    let before = env.place().await;
    let r = env
        .submit(&OrderRequest {
            needed_by: "2027-01-21".into(),
            ..banner()
        })
        .await;
    assert_eq!(r.status, 201);
    let exact: OrderCreated = serde_json::from_slice(&r.body).unwrap();
    let prior_proof = upload(&env, &before.order_number).await;
    let exact_proof = upload(&env, &exact.order_number).await;

    let status = |r: ApiResponse| serde_json::from_slice::<OrderStatusView>(&r.body).unwrap();
    let v = status(env.status(&exact.status_token).await);
    assert!(v.cancel_until.is_none() && v.can_cancel);
    // Sign on day 2, so a creation-based calculation can't pass.
    env.clock.advance_secs(2 * 86_400);
    for (order, proof) in [(&before, prior_proof), (&exact, exact_proof)] {
        let r = env
            .call(approve_print_step(
                &order.status_token,
                proof,
                sig_for(true),
            ))
            .await;
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let v = status(r);
        assert_eq!(v.signed_at.as_deref(), Some("2026-12-04T09:00:00Z"));
        assert_eq!(v.cancel_until.as_deref(), Some("2026-12-18T09:00:00Z"));
        assert!(v.can_cancel);
    }
    env.clock.advance_secs(14 * 86_400 - 1);
    assert!(status(env.status(&exact.status_token).await).can_cancel);
    assert_eq!(
        env.call(cancel_order_request(&before.status_token, PASS))
            .await
            .status,
        200
    );
    env.clock.advance_secs(1);
    let v = status(env.status(&exact.status_token).await);
    assert!(!v.can_cancel);
    assert_eq!(v.cancel_until.as_deref(), Some("2026-12-18T09:00:00Z"));
    assert_eq!(
        env.call(cancel_order_request(&exact.status_token, PASS))
            .await
            .status,
        409
    );
    env.clock.advance_secs(1);
    assert!(!status(env.status(&exact.status_token).await).can_cancel);
    assert_eq!(
        env.call(cancel_order_request(&exact.status_token, PASS))
            .await
            .status,
        409
    );
    assert_eq!(
        status(env.status(&exact.status_token).await).status,
        OrderStatus::InProgress
    );
}

#[tokio::test]
async fn cancellation_refuses_closed_orders_invalid_tokens_and_failed_turnstile() {
    let env = TestEnv::new();
    let o = env.place().await;
    for token in ["", "invalid-synthetic-token"] {
        assert_eq!(
            env.call(cancel_order_request(token, PASS)).await.status,
            404
        );
    }
    assert_eq!(
        env.call(cancel_order_request(&o.status_token, "wrong"))
            .await
            .status,
        403
    );
    let r = env.status(&o.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Received);
    let r = env
        .admin(patch(&o.order_number, &set_status(OrderStatus::Completed)))
        .await;
    assert_eq!(r.status, 200);
    let r = env.status(&o.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert!(!v.can_cancel && v.cancel_until.is_none());
    assert_eq!(
        env.call(cancel_order_request(&o.status_token, PASS))
            .await
            .status,
        409
    );
    assert!(
        !env.notices
            .0
            .borrow()
            .iter()
            .any(|n| matches!(n, Notice::Cancelled { .. }))
    );
}

#[tokio::test]
async fn cancellation_and_feedback_share_one_request_budget() {
    let env = TestEnv::new();
    let o = env.place().await;
    for _ in 0..handlers::LIMIT_FEEDBACK {
        let feedback = ApiRequest::new("POST", "/api/orders/feedback").json(&FeedbackRequest {
            token: o.status_token.clone(),
            proof_id: None,
            approve: false,
            message: "Synthetic comment".into(),
            signature: None,
            turnstile_token: PASS.into(),
        });
        assert_eq!(env.call(feedback).await.status, 200);
    }
    let tc = env.turnstile.calls.get();
    let r = env.call(cancel_order_request(&o.status_token, PASS)).await;
    assert_eq!(r.status, 429);
    assert_eq!(
        env.turnstile.calls.get(),
        tc,
        "limit must be checked before Turnstile"
    );
    let r = env.status(&o.status_token).await;
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::Received);
}

#[tokio::test]
async fn stale_cancellation_guard_reports_no_transition_after_an_open_status_change() {
    use worker_api::store::{FeedbackWrite, Store};

    let env = TestEnv::new();
    let o = place_custom_print(&env).await;
    let r = env
        .admin(proof_req(
            &o.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "Synthetic pending model",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let detail: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let model = detail.view.proofs[0].id;
    let fetch = || ApiRequest::new("GET", &format!("/api/admin/proofs/{model}"));
    assert_eq!(env.admin(fetch()).await.body, tetra_mesh());
    let before = env
        .store
        .order_by_number(&o.order_number)
        .await
        .unwrap()
        .unwrap();
    let r = env
        .admin(patch(&o.order_number, &set_status(OrderStatus::Confirmed)))
        .await;
    assert_eq!(r.status, 200);
    let stale = FeedbackWrite {
        order_id: before.id,
        message: None,
        proof: None,
        status: Some((before.order.status, OrderStatus::Cancelled)),
        signature_enc: None,
        invoice_enc: None,
        clear_proof_type: Some(orders::MODEL_PROOF_TYPE),
        now: "2026-12-02T09:00:01Z",
    };
    let changed = env.store.apply_feedback(&stale).await.unwrap();
    let after = env
        .store
        .order_by_number(&o.order_number)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.order.status, OrderStatus::Confirmed);
    assert_eq!(env.admin(fetch()).await.body, tetra_mesh());
    assert!(
        !changed,
        "a stale write must not report cancellation success"
    );
}

fn assert_period_stats(stats: &[orders::analytics::Stat], expected: &[(&str, &str, f64)]) {
    for &(key, label, value) in expected {
        let item = stats
            .iter()
            .find(|s| s.key == key)
            .unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!((item.label.as_str(), item.value), (label, value), "{key}");
    }
    assert!(stats.iter().all(|s| s.key != "period_days"));
}

#[tokio::test]
async fn legacy_analytics_rows_default_to_28_independently_of_newer_days() {
    let env = TestEnv::new();
    {
        let mut store = env.store.state.borrow_mut();
        for (key, value) in [
            ("followers", 300.0),
            ("reach_28d", 80.0),
            ("interactions_28d", 10.0),
        ] {
            store
                .analytics
                .daily
                .insert(("instagram", "2026-12-01".into(), key.into()), value);
        }
    }
    // A more recent day has a different period but no matching reach/interactions pair.
    let r = env
        .manual(
            "instagram",
            r#"{"day":"2026-12-02","views_28d":160,"period_days":60}"#,
        )
        .await;
    assert_eq!(r.status, 200);
    let a = env.analytics().await;
    assert_period_stats(
        &a.platforms[0].latest,
        &[
            ("reach_28d", "Reach, 28 days", 80.0),
            ("views_28d", "Views, 60 days", 160.0),
            ("engagement_rate", "Engagement rate, 28 days", 0.125),
        ],
    );
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_period_stats(
        &p.platforms[0].stats,
        &[
            ("reach_28d", "Reach, 28 days", 80.0),
            ("engagement_rate", "Engagement rate, 28 days", 0.125),
        ],
    );
    assert_eq!(
        p.platforms[0]
            .stats
            .iter()
            .find(|s| s.key == "engagement_rate")
            .unwrap()
            .note,
        "interactions ÷ accounts reached, last 28 days"
    );
}

#[tokio::test]
async fn accepted_periods_replace_the_same_day_but_invalid_periods_write_nothing() {
    let env = TestEnv::new();
    for days in [7, 14, 28, 30, 60, 90] {
        let body = json!({"day":"2026-12-02","followers":300,"reach_28d":days*8,
            "interactions_28d":days,"accounts_engaged_28d":days*2,"period_days":days});
        let r = env.manual("instagram", &body.to_string()).await;
        assert_eq!(
            r.status,
            200,
            "period {days}: {}",
            String::from_utf8_lossy(&r.body)
        );
        let result: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
        assert!(result.stored.contains(&format!("Reach, {days} days")));
        assert!(
            result
                .stored
                .contains(&format!("Accounts engaged, {days} days"))
        );
        assert!(!result.stored.iter().any(|s| s == "Days covered"));
        assert_period_stats(
            &result.analytics.platforms[0].latest,
            &[
                (
                    "reach_28d",
                    &format!("Reach, {days} days"),
                    f64::from(days * 8),
                ),
                (
                    "engagement_rate",
                    &format!("Engagement rate, {days} days"),
                    0.125,
                ),
            ],
        );
    }
    let snapshot = env.store.state.borrow().analytics.daily.clone();
    for days in [0, 29, 91] {
        let body = json!({"day":"2026-12-02","followers":1,"reach_28d":1,"period_days":days});
        assert_eq!(env.manual("instagram", &body.to_string()).await.status, 400);
        assert_eq!(env.store.state.borrow().analytics.daily, snapshot);
    }
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_period_stats(
        &p.platforms[0].stats,
        &[
            ("reach_28d", "Reach, 90 days", 720.0),
            ("engagement_rate", "Engagement rate, 90 days", 0.125),
        ],
    );
}

#[tokio::test]
async fn csv_overwrites_an_explicit_tiktok_period_on_its_own_day() {
    let env = TestEnv::new();
    let r = env.manual("tiktok", r#"{"day":"2026-12-01","followers":50,"views_28d":64,"interactions_28d":8,"period_days":30}"#).await;
    assert_eq!(r.status, 200);
    let r = env
        .manual(
            "tiktok",
            r#"{"day":"2026-12-02","views_28d":96,"period_days":7}"#,
        )
        .await;
    assert_eq!(r.status, 200);
    let mut csv = String::from("Date,Video views,Likes,Comments,Shares\n");
    for day in last_28_days() {
        csv.push_str(&format!("{day},64,5,2,1\n"));
    }
    let r = env.import("tiktok", "Overview.csv", csv.into_bytes()).await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    {
        let state = env.store.state.borrow();
        let period = |day: &str| {
            state
                .analytics
                .daily
                .get(&("tiktok", day.into(), "period_days".into()))
                .copied()
        };
        assert_eq!(period("2026-12-01"), Some(28.0));
        assert_eq!(period("2026-12-02"), Some(7.0));
    }
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_period_stats(
        &p.platforms[0].stats,
        &[
            ("views_28d", "Views, 7 days", 96.0),
            ("engagement_rate", "Engagement rate, 28 days", 0.125),
        ],
    );
}

#[tokio::test]
async fn instagram_collector_stores_its_own_period_on_the_snapshot_day() {
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);
    let r = env
        .manual(
            "instagram",
            r#"{"day":"2026-12-02","reach_28d":64,"interactions_28d":8,"period_days":30}"#,
        )
        .await;
    assert_eq!(r.status, 200);
    let state = env.connect().await;
    let r = env.callback(&format!("code=abc&state={state}")).await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=instagram")
    );
    assert_eq!(
        env.store
            .state
            .borrow()
            .analytics
            .daily
            .get(&("instagram", "2026-12-02".into(), "period_days".into()))
            .copied(),
        Some(28.0),
    );
    let a = env.analytics().await;
    assert_period_stats(
        &a.platforms[0].latest,
        &[
            ("reach_28d", "Reach, 28 days", 5000.0),
            ("engagement_rate", "Engagement rate, 28 days", 0.08),
        ],
    );
}

#[tokio::test]
async fn changing_manual_period_removes_only_stale_figures() {
    let env = TestEnv::new();
    let first = r#"{"day":"2026-12-02","followers":50,"reach_28d":800,"interactions_28d":100,"views_28d":900,"accounts_engaged_28d":60,"period_days":30}"#;
    assert_eq!(env.manual("instagram", first).await.status, 200);
    let second = r#"{"day":"2026-12-02","reach_28d":200,"period_days":7}"#;
    let r = env.manual("instagram", second).await;
    assert_eq!(r.status, 200);
    let result: orders::analytics::ImportResult = serde_json::from_slice(&r.body).unwrap();
    let latest = &result.analytics.platforms[0].latest;
    assert_period_stats(
        latest,
        &[
            ("reach_28d", "Reach, 7 days", 200.0),
            ("followers", "Followers", 50.0),
        ],
    );
    let removed = ["interactions_28d", "views_28d", "accounts_engaged_28d"];
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    let public = &p.platforms[0].stats;
    assert_period_stats(public, &[("reach_28d", "Reach, 7 days", 200.0)]);
    for stats in [latest, public] {
        assert!(
            !stats
                .iter()
                .any(|s| removed.contains(&s.key.as_str()) || s.key == "engagement_rate"),
            "{stats:?}"
        );
    }
    for figure in ["Interactions", "Views", "Accounts engaged"] {
        assert!(
            result
                .notes
                .iter()
                .any(|note| note.contains("Removed the stored") && note.contains(figure)),
            "{:?}",
            result.notes
        );
    }
    let state = env.store.state.borrow();
    for key in removed {
        assert!(
            !state
                .analytics
                .daily
                .contains_key(&("instagram", "2026-12-02".into(), key.into())),
            "{key}"
        );
    }
}

async fn import_instagram_interactions_for_28_days(
    env: &TestEnv,
) -> orders::analytics::ImportResult {
    let mut csv = String::from("sep=,\n\"Content interactions\"\n\"Date\",\"Primary\"\n");
    for day in last_28_days() {
        csv.push_str(&format!("\"{day}T00:00:00\",\"10\"\n"));
    }
    let r = env
        .import("instagram", "Content%20interactions.csv", utf16_file(&csv))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    serde_json::from_slice(&r.body).unwrap()
}

#[tokio::test]
async fn instagram_interactions_csv_does_not_relabel_30_day_reach() {
    let env = TestEnv::new();
    let typed = r#"{"day":"2026-12-01","followers":50,"reach_28d":800,"period_days":30}"#;
    assert_eq!(env.manual("instagram", typed).await.status, 200);
    let result = import_instagram_interactions_for_28_days(&env).await;
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_period_stats(
        &result.analytics.platforms[0].latest,
        &[("interactions_28d", "Interactions, 28 days", 280.0)],
    );
    for stats in [&result.analytics.platforms[0].latest, &p.platforms[0].stats] {
        assert!(
            !stats
                .iter()
                .any(|s| matches!(s.key.as_str(), "reach_28d" | "engagement_rate")),
            "{stats:?}"
        );
    }
    assert!(
        result
            .notes
            .iter()
            .any(|note| note.contains("Removed the stored Reach")),
        "{:?}",
        result.notes
    );
    assert!(!env.store.state.borrow().analytics.daily.contains_key(&(
        "instagram",
        "2026-12-01".into(),
        "reach_28d".into()
    )));
}

#[tokio::test]
async fn instagram_interactions_csv_combines_with_28_day_reach() {
    let env = TestEnv::new();
    let typed = r#"{"day":"2026-12-01","followers":50,"reach_28d":800,"period_days":28}"#;
    assert_eq!(env.manual("instagram", typed).await.status, 200);
    let result = import_instagram_interactions_for_28_days(&env).await;
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let p: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_period_stats(
        &result.analytics.platforms[0].latest,
        &[("interactions_28d", "Interactions, 28 days", 280.0)],
    );
    for stats in [&result.analytics.platforms[0].latest, &p.platforms[0].stats] {
        assert_period_stats(
            stats,
            &[
                ("reach_28d", "Reach, 28 days", 800.0),
                ("engagement_rate", "Engagement rate, 28 days", 0.35),
            ],
        );
    }
    assert!(
        !result
            .notes
            .iter()
            .any(|note| note.contains("Removed the stored")),
        "{:?}",
        result.notes
    );
}

async fn put_sequence_model(env: &TestEnv, order: &OrderCreated) -> i64 {
    let r = env
        .admin(proof_req(
            &order.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "Synthetic model",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    d.view
        .proofs
        .iter()
        .find(|p| p.content_type == orders::MODEL_PROOF_TYPE)
        .unwrap()
        .id
}

fn sequence_invoice_events(env: &TestEnv) -> (usize, usize) {
    let waiting = env
        .notices
        .0
        .borrow()
        .iter()
        .filter(|n| matches!(n, Notice::InvoiceWaiting { .. }))
        .count();
    let sent = env
        .mails
        .0
        .borrow()
        .iter()
        .filter(|(_, c)| matches!(c, Confirmation::Invoice { .. }))
        .count();
    (waiting, sent)
}

async fn put_sequence_print(env: &TestEnv, order: &OrderCreated) -> i64 {
    let raw = serde_json::to_vec(&PrintProof::new(60.0, 14_400).unwrap()).unwrap();
    let r = env
        .admin(proof_req(
            &order.order_number,
            orders::PRINT_PROOF_TYPE,
            &raw,
            "Synthetic slice",
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    d.view.proofs.iter().find(|p| p.print.is_some()).unwrap().id
}

async fn quote_sequence_print(env: &TestEnv, order: &OrderCreated) -> Vec<InvoiceItem> {
    let items = vec![InvoiceItem {
        description: "Synthetic print".into(),
        quantity: 1,
        unit_price_cents: 2172,
    }];
    assert_eq!(
        env.admin(patch(
            &order.order_number,
            &AdminUpdate {
                invoice_items: Some(items.clone()),
                ..Default::default()
            }
        ))
        .await
        .status,
        200
    );
    items
}

#[tokio::test]
async fn approving_model_does_not_sign_but_visible_current_slice_quote_does() {
    let mut env = TestEnv::new();
    env.config.seller = Some(worker_api::invoice::Seller {
        name: "Synthetic Seller".into(),
        address: "Teststr. 1, 12345 Teststadt".into(),
        iban: "DE00 0000 0000 0000 0000 00".into(),
        ..Default::default()
    });
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    let r = env
        .call(approve_print_step(
            &order.status_token,
            model,
            sig_for(true),
        ))
        .await;
    assert_eq!(
        r.status, 200,
        "a model approval ignores an unused signature"
    );
    let approved: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        approved
            .proofs
            .iter()
            .find(|p| p.id == model)
            .unwrap()
            .state,
        ProofState::Approved
    );
    assert!(approved.signed_at.is_none() && approved.can_cancel && approved.cancel_until.is_none());
    assert!(approved.print_price_proof.is_none() && approved.print_price.is_empty());
    assert_eq!(sequence_invoice_events(&env), (0, 0));

    let print = put_sequence_print(&env, &order).await;
    let before = env.status(&order.status_token).await.json_value();
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            print,
            sig_for(true)
        ))
        .await
        .status,
        409
    );
    assert_eq!(env.status(&order.status_token).await.json_value(), before);
    assert_eq!(sequence_invoice_events(&env), (0, 0));

    let items = quote_sequence_print(&env, &order).await;
    let visible: OrderStatusView =
        serde_json::from_slice(&env.status(&order.status_token).await.body).unwrap();
    assert_eq!(visible.print_price_proof, Some(print));
    assert_eq!(visible.print_price, items);
    assert!(visible.signed_at.is_none() && visible.cancel_until.is_none());

    env.clock.advance_secs(86_400);
    let r = env
        .call(approve_print_step(
            &order.status_token,
            print,
            sig_for(true),
        ))
        .await;
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let signed: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(signed.status, OrderStatus::InProgress);
    assert_eq!(signed.signed_at.as_deref(), Some("2026-12-03T09:00:00Z"));
    assert_eq!(signed.cancel_until.as_deref(), Some("2026-12-17T09:00:00Z"));
    assert!(signed.can_cancel);
    assert_eq!(sequence_invoice_events(&env), (0, 1));
}

#[tokio::test]
async fn a_priced_slice_does_not_replace_model_approval() {
    let env = TestEnv::new();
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
    // Make this a persisted out-of-order case without assuming the admin may upload
    // or price a new slice early once the production rule is in place.
    {
        let mut state = env.store.state.borrow_mut();
        state
            .proofs
            .iter_mut()
            .find(|(p, _)| p.id == model)
            .unwrap()
            .0
            .state = ProofState::Pending;
    }
    let before = env.status(&order.status_token).await.json_value();
    let r = env
        .call(approve_print_step(
            &order.status_token,
            print,
            sig_for(true),
        ))
        .await;
    assert_eq!(
        r.status, 409,
        "a saved print price does not replace model approval"
    );
    assert_eq!(env.status(&order.status_token).await.json_value(), before);
    assert_eq!(sequence_invoice_events(&env), (0, 0));
}

#[tokio::test]
async fn legacy_photo_on_print_order_cannot_start_signing() {
    let env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    assert_eq!(
        env.call(approve_print_step(&order.status_token, model, None))
            .await
            .status,
        200
    );
    let id = put_sequence_print(&env, &order).await;
    // Simulate a pending photo retained from before proof kinds were restricted.
    {
        let mut state = env.store.state.borrow_mut();
        let (p, data) = state.proofs.iter_mut().find(|(p, _)| p.id == id).unwrap();
        p.content_type = "image/png".into();
        p.size = i64::try_from(PNG.len()).unwrap();
        *data = PNG.to_vec();
    }
    let before = env.status(&order.status_token).await.json_value();
    let r = env
        .call(approve_print_step(&order.status_token, id, sig_for(true)))
        .await;
    assert_eq!(
        r.status, 409,
        "pending photo cannot be used to sign a 3D print order"
    );
    assert_eq!(env.status(&order.status_token).await.json_value(), before);
    assert_eq!(sequence_invoice_events(&env), (0, 0));
}

fn filament_fixture() -> orders::filament::FilamentList {
    serde_json::from_value(json!({"types":[
        {"name":" PLA ","colors":[
            {"name":" Ocean Blue ","hex":"#ABCDEF","in_stock":true},
            {"name":"Sold Out","hex":"#000000","in_stock":false}
        ]},
        {"name":"PETG","colors":[{"name":"Copper","hex":"#BB7755","in_stock":true}]},
        {"name":"TPU","colors":[{"name":"White","hex":"#FFFFFF","in_stock":false}]}
    ]}))
    .unwrap()
}

fn filament_order(material: &str, colors: &[&str]) -> OrderRequest {
    OrderRequest {
        kind: Some(OrderKind::Print3d),
        banner_size: None,
        print_tier: Some(PrintTier::Medium),
        print_material: material.into(),
        print_colors: colors.iter().map(|c| (*c).into()).collect(),
        ..banner()
    }
}

#[tokio::test]
async fn filament_admin_saves_tidies_and_public_stock_omits_unavailable_choices() {
    let env = TestEnv::new();
    let get = |path: &str| ApiRequest::new("GET", path);
    let read = |r: ApiResponse| {
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        serde_json::from_slice::<orders::filament::FilamentList>(&r.body).unwrap()
    };
    assert!(read(env.call(get("/api/filaments")).await).types.is_empty());
    let admin = "/api/admin/filaments";
    let fixture = filament_fixture();
    assert_eq!(env.call(get(admin)).await.status, 403);
    assert_eq!(
        env.call(ApiRequest::new("PUT", admin).json(&fixture))
            .await
            .status,
        403
    );
    assert_eq!(env.admin(ApiRequest::new("PUT", admin)).await.status, 415);
    assert_eq!(
        env.admin(ApiRequest::new("PUT", admin).json(&fixture))
            .await
            .status,
        200
    );
    let saved = read(env.admin(get(admin)).await);
    assert_eq!(saved.types.len(), 3);
    assert_eq!(saved.types[0].name, "PLA");
    assert_eq!(saved.types[0].colors[0].name, "Ocean Blue");
    assert_eq!(saved.types[0].colors[0].hex, "#abcdef");
    assert!(!saved.types[0].colors[1].in_stock);
    let public = read(env.call(get("/api/filaments")).await);
    assert_eq!(
        public
            .types
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["PLA", "PETG"]
    );
    assert_eq!(public.types[0].colors, saved.types[0].colors[..1]);
    assert_eq!(public.types[1].colors, saved.types[1].colors);

    let mut invalid = fixture;
    invalid.types[0].colors[0].hex = "#nothex".into();
    let r = env
        .admin(ApiRequest::new("PUT", admin).json(&invalid))
        .await;
    assert_eq!(r.status, 400);
    let problem: ApiError = serde_json::from_slice(&r.body).unwrap();
    assert!(problem.error.contains("swatch"), "{}", problem.error);
    assert_eq!(read(env.admin(get(admin)).await), saved);
}

#[tokio::test]
async fn filament_order_rejects_unavailable_choices_and_retains_catalog_spelling() {
    let env = TestEnv::new();
    assert_eq!(
        env.admin(ApiRequest::new("PUT", "/api/admin/filaments").json(&filament_fixture()))
            .await
            .status,
        200
    );
    for (material, colors, field) in [
        ("", &["Ocean Blue"][..], "print_material"),
        ("TPU", &["White"][..], "print_material"),
        ("PLA", &["Copper"][..], "print_colors"),
        ("PLA", &["Sold Out"][..], "print_colors"),
        ("PLA", &["Ocean Blue", " ocean blue "][..], "print_colors"),
    ] {
        let r = env.submit(&filament_order(material, colors)).await;
        assert_eq!(
            r.status,
            400,
            "{material:?} {colors:?}: {}",
            String::from_utf8_lossy(&r.body)
        );
        let error: ApiError = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(
            error
                .fields
                .iter()
                .map(|e| e.field.as_str())
                .collect::<Vec<_>>(),
            [field]
        );
        assert_eq!(env.store.order_count(), 0);
    }

    // Use a fresh environment: submission rate limits are intentional and independent of stock.
    let env = TestEnv::new();
    assert_eq!(
        env.admin(ApiRequest::new("PUT", "/api/admin/filaments").json(&filament_fixture()))
            .await
            .status,
        200
    );
    let r = env
        .submit(&filament_order(" pLa ", &[" ocean BLUE "]))
        .await;
    assert_eq!(r.status, 201);
    let created: OrderCreated = serde_json::from_slice(&r.body).unwrap();
    {
        let db = env.store.state.borrow();
        assert_eq!(db.orders[0].order.print_material, "PLA");
        assert_eq!(db.orders[0].order.print_colors, ["Ocean Blue"]);
    }
    let r = env.status(&created.status_token).await;
    assert_eq!(r.status, 200);
    let status: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(status.print_material, "PLA");
    assert_eq!(status.print_colors, ["Ocean Blue"]);
}

#[tokio::test]
async fn filament_order_accepts_free_text_without_stock_and_limits_material_length() {
    let env = TestEnv::new();
    let too_long = "é".repeat(41);
    let form = filament_order(&too_long, &[" hand-mixed blue "]);
    assert!(
        form.validate(Some("2026-12-02"))
            .unwrap_err()
            .iter()
            .any(|e| e.field == "print_material")
    );
    let r = env
        .submit(&filament_order("unlisted material", &[" hand-mixed blue "]))
        .await;
    assert_eq!(r.status, 201);
    let created: OrderCreated = serde_json::from_slice(&r.body).unwrap();
    {
        let db = env.store.state.borrow();
        assert!(db.orders[0].order.print_material.is_empty());
        assert_eq!(db.orders[0].order.print_colors, ["hand-mixed blue"]);
    }
    let r = env.status(&created.status_token).await;
    assert_eq!(r.status, 200);
    let status: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert!(status.print_material.is_empty());
}

fn update_mail_message(order: &str, body: &str) -> ApiRequest {
    ApiRequest::new("POST", &format!("/api/admin/orders/{order}/messages"))
        .json(&AdminMessage { body: body.into() })
}

fn assert_update_mail(
    env: &TestEnv,
    order: &OrderCreated,
    what: worker_api::confirm::UpdateKind,
    forbidden: &str,
) {
    use worker_api::confirm::confirmation_body;

    let mails = env.mails.0.borrow();
    assert_eq!(mails.len(), 1);
    let (to, mail) = &mails[0];
    assert_eq!(to.as_str(), banner().email.trim());
    assert!(matches!(
        mail,
        Confirmation::Update { order_number, what: actual }
            if order_number == &order.order_number && *actual == what
    ));
    let wire: Value = serde_json::from_str(&confirmation_body(
        "studio@example.com",
        to,
        None,
        Some("archive@example.com"),
        mail,
        "https://site.test",
    ))
    .unwrap();
    assert_eq!(wire["to"], json!([to]));
    assert!(wire.get("bcc").is_none());
    assert!(wire.get("attachments").is_none());
    let subject = wire["subject"].as_str().unwrap();
    let body = wire["text"].as_str().unwrap();
    assert!(subject.contains(&order.order_number));
    assert!(body.contains("https://site.test/hoksi-haus/order-status"));
    for s in [subject, body] {
        assert!(!s.contains(forbidden));
        assert!(!s.contains(&order.status_token));
        assert!(!s.contains("#t="));
    }
}

#[tokio::test]
async fn update_mail_is_private_and_message_and_proof_share_the_hourly_slot() {
    use worker_api::confirm::UpdateKind;

    let env = TestEnv::new();
    env.clock.advance_secs(-1);
    let a = env.place().await;
    let b = env.place().await;
    env.mails.0.borrow_mut().clear();
    let tokens_before = env.store.state.borrow().tokens.clone();

    let private_message = "Private message fixture 8349";
    let private_note = "Private proof note fixture 0267";
    let message = |order: &str| update_mail_message(order, private_message);
    let proof = || proof_req(&a.order_number, "image/png", PNG, private_note);
    assert_eq!(env.admin(message(&a.order_number)).await.status, 200);
    assert_update_mail(&env, &a, UpdateKind::Message, private_message);

    assert_eq!(env.admin(proof()).await.status, 200);
    assert_update_mail(&env, &a, UpdateKind::Message, private_message);
    let first: OrderStatusView =
        serde_json::from_slice(&env.status(&a.status_token).await.body).unwrap();
    assert_eq!(first.proofs.len(), 1, "suppression must not prevent saving");
    assert_eq!(first.proofs[0].note, private_note);

    env.mails.0.borrow_mut().clear();
    assert_eq!(env.admin(message(&b.order_number)).await.status, 200);
    assert_update_mail(&env, &b, UpdateKind::Message, private_message);

    env.mails.0.borrow_mut().clear();
    env.clock.advance_secs(1);
    assert_eq!(env.admin(proof()).await.status, 200);
    assert_update_mail(&env, &a, UpdateKind::Proof, private_note);
    let next: OrderStatusView =
        serde_json::from_slice(&env.status(&a.status_token).await.body).unwrap();
    assert_eq!(next.proofs.len(), 1);
    assert_ne!(next.proofs[0].id, first.proofs[0].id);
    assert_eq!(env.store.state.borrow().tokens, tokens_before);
}

#[tokio::test]
async fn update_mail_is_not_queued_for_rejected_proofs() {
    use worker_api::confirm::UpdateKind;

    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;
    env.mails.0.borrow_mut().clear();

    let bad = proof_req(&a.order_number, "image/gif", b"GIF89a", "Rejected");
    assert_eq!(env.admin(bad).await.status, 415);
    assert_eq!(
        env.admin(
            ApiRequest::new("PATCH", &format!("/api/admin/orders/{}", b.order_number)).json(
                &AdminUpdate {
                    status: Some(OrderStatus::Completed),
                    ..Default::default()
                },
            ),
        )
        .await
        .status,
        200
    );
    let note = "Private proof note fixture 1930";
    let closed = proof_req(&b.order_number, "image/png", PNG, note);
    assert_eq!(env.admin(closed).await.status, 409);
    assert!(env.mails.0.borrow().is_empty());
    assert!(env.store.state.borrow().proofs.is_empty());

    let valid = proof_req(&a.order_number, "image/png", PNG, note);
    assert_eq!(env.admin(valid).await.status, 200);
    assert_update_mail(&env, &a, UpdateKind::Proof, note);
}

#[test]
fn kdot_https_redirect_preserves_target_and_method() {
    use worker_api::http::https_redirect;
    let host = "catchupwithalice.com";
    let path = "/api/admin/a%2Fb/%e2%82%ac";
    let query = "x=a%2Bb&x=%2f+z&flag&blank=";
    for (method, status) in [
        ("GET", 301),
        ("HEAD", 301),
        ("POST", 308),
        ("PATCH", 308),
        ("OPTIONS", 308),
        ("get", 308),
    ] {
        let r = https_redirect("http", host, path, Some(query), method).unwrap();
        assert_eq!(r.status, status, "{method}");
        assert_eq!(r.location, format!("https://{host}{path}?{query}"));
    }
    for (query, suffix) in [(None, ""), (Some(""), "?")] {
        let r = https_redirect("http", host, path, query, "GET").unwrap();
        assert_eq!(r.location, format!("https://{host}{path}{suffix}"));
    }
    assert!(https_redirect("https", host, path, None, "POST").is_none());
    for host in ["", "localhost", "LOCALHOST", "127.0.0.1", "[::1]"] {
        assert!(https_redirect("http", host, path, None, "GET").is_none());
    }
}

#[tokio::test]
async fn kdot_api_errors_carry_the_exact_hsts_header() {
    let env = TestEnv::new();
    for (request, expected) in [
        (
            ApiRequest::new("POST", "/api/orders").body("{not json"),
            400,
        ),
        (
            ApiRequest::new("POST", "/api/orders").body(vec![b' '; 40_000]),
            413,
        ),
        (ApiRequest::new("GET", "/api/no-such-route"), 404),
    ] {
        let r = env.call(request).await;
        assert_eq!(r.status, expected);
        assert_eq!(
            r.get_header("strict-transport-security"),
            Some("max-age=31536000"),
            "status {expected}"
        );
    }
    assert_eq!(env.store.order_count(), 0);
}

// Independent order-state regression checks (#50 / #51).

async fn order_flow_row(env: &TestEnv, order: &OrderCreated) -> worker_api::store::OrderRow {
    use worker_api::store::Store;
    env.store
        .order_by_number(&order.order_number)
        .await
        .unwrap()
        .unwrap()
}

fn order_flow_seller() -> worker_api::invoice::Seller {
    worker_api::invoice::Seller {
        name: "Synthetic Seller".into(),
        address: "Teststr. 1, 12345 Teststadt".into(),
        iban: "DE00 0000 0000 0000 0000 00".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn stale_admin_status_refuses_the_entire_edit() {
    let env = TestEnv::new();
    let order = env.place().await;
    let initial = AdminUpdate {
        status: Some(OrderStatus::Confirmed),
        status_was: Some(OrderStatus::Received),
        admin_notes: Some("original notes".into()),
        invoice_items: Some(vec![InvoiceItem {
            description: "Original quote".into(),
            quantity: 1,
            unit_price_cents: 1000,
        }]),
        ..Default::default()
    };
    assert_eq!(
        env.admin(patch(&order.order_number, &initial)).await.status,
        200
    );
    let before = order_flow_row(&env, &order).await;
    let mail_count = env.mails.0.borrow().len();
    let notices = env.notices.0.borrow().len();
    let stale = AdminUpdate {
        status: Some(OrderStatus::InProgress),
        status_was: Some(OrderStatus::Received),
        admin_notes: Some("stale notes".into()),
        invoice_items: Some(vec![InvoiceItem {
            description: "Stale quote".into(),
            quantity: 1,
            unit_price_cents: 2000,
        }]),
        ..Default::default()
    };
    assert_eq!(
        env.admin(patch(&order.order_number, &stale)).await.status,
        412
    );
    assert_eq!(order_flow_row(&env, &order).await, before);
    assert_eq!(env.mails.0.borrow().len(), mail_count);
    assert_eq!(env.notices.0.borrow().len(), notices);
    let mut fresh = stale;
    fresh.status_was = Some(OrderStatus::Confirmed);
    assert_eq!(
        env.admin(patch(&order.order_number, &fresh)).await.status,
        200
    );
    let after = order_flow_row(&env, &order).await;
    assert_eq!(after.order.status, OrderStatus::InProgress);
    assert_ne!(
        after.order.pii.admin_notes_enc,
        before.order.pii.admin_notes_enc
    );
    assert_ne!(after.order.pii.invoice_enc, before.order.pii.invoice_enc);
}

#[tokio::test]
async fn stale_store_moves_leave_every_order_and_proof_field_untouched() {
    use worker_api::store::{FeedbackWrite, MessageRow, StatusMove, Store};

    let env = TestEnv::new();
    let order = env.place().await;
    let pid = upload(&env, &order.order_number).await;
    let row = order_flow_row(&env, &order).await;
    let proofs = env.store.state.borrow().proofs.clone();
    let messages = env.store.state.borrow().messages.clone();
    let snapshot = env.dump();
    let stale = StatusMove {
        order_id: row.id,
        from: OrderStatus::Received,
        to: OrderStatus::Cancelled,
        needs_free_day: false,
        clear_proof_type: Some("image/png"),
        now: "2026-12-02T09:01:00Z",
    };
    assert!(!env.store.move_order(&stale).await.unwrap());
    assert_eq!(env.dump(), snapshot);

    let mut meta = env.store.proof_meta(pid).await.unwrap().unwrap();
    meta.id = 0;
    let upload_move = StatusMove {
        to: OrderStatus::AwaitingFeedback,
        clear_proof_type: None,
        ..stale.clone()
    };
    assert_eq!(
        env.store
            .add_proof(&meta, b"synthetic replacement", &[pid], &upload_move)
            .await
            .unwrap(),
        None
    );
    assert_eq!(env.dump(), snapshot);

    let msg = MessageRow {
        id: 0,
        order_id: row.id,
        created_at: stale.now.into(),
        author: Author::Customer,
        proof_id: Some(pid),
        body_enc: "synthetic ciphertext".into(),
    };
    let feedback = FeedbackWrite {
        order_id: row.id,
        message: Some(&msg),
        proof: Some((pid, ProofState::Approved)),
        status: Some((stale.from, OrderStatus::InProgress)),
        signature_enc: Some("synthetic signature ciphertext"),
        invoice_enc: Some(&row.order.pii.invoice_enc),
        clear_proof_type: None,
        now: stale.now,
    };
    assert!(!env.store.apply_feedback(&feedback).await.unwrap());
    assert_eq!(order_flow_row(&env, &order).await, row);
    assert_eq!(env.store.state.borrow().proofs, proofs);
    assert_eq!(env.store.state.borrow().messages, messages);
    assert_eq!(env.dump(), snapshot);
    let fresh = FeedbackWrite {
        status: Some((OrderStatus::AwaitingFeedback, OrderStatus::InProgress)),
        ..feedback
    };
    assert!(env.store.apply_feedback(&fresh).await.unwrap());
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::InProgress
    );
    assert_eq!(
        env.store.proof_meta(pid).await.unwrap().unwrap().state,
        ProofState::Approved
    );
    assert_eq!(env.store.state.borrow().messages.len(), messages.len() + 1);
}

#[tokio::test]
async fn signing_refuses_a_quote_changed_since_the_check() {
    use worker_api::store::{FeedbackWrite, MessageRow, Store};

    let env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    assert_eq!(
        env.call(approve_print_step(&order.status_token, model, None))
            .await
            .status,
        200
    );
    let proof = put_sequence_print(&env, &order).await;
    quote_sequence_print(&env, &order).await;
    let old = order_flow_row(&env, &order).await;
    assert_eq!(
        env.admin(update_mail_quote(&order, "Changed quote", None))
            .await
            .status,
        200
    );
    let current = order_flow_row(&env, &order).await;
    assert_ne!(old.order.pii.invoice_enc, current.order.pii.invoice_enc);
    let msg = MessageRow {
        id: 0,
        order_id: old.id,
        created_at: "2026-12-02T09:01:00Z".into(),
        author: Author::Customer,
        proof_id: Some(proof),
        body_enc: "synthetic message ciphertext".into(),
    };
    let w = FeedbackWrite {
        order_id: old.id,
        message: Some(&msg),
        proof: Some((proof, ProofState::Approved)),
        status: Some((old.order.status, OrderStatus::InProgress)),
        signature_enc: Some("synthetic signature ciphertext"),
        invoice_enc: Some(&old.order.pii.invoice_enc),
        clear_proof_type: None,
        now: &msg.created_at,
    };
    let snapshot = env.dump();
    assert!(!env.store.apply_feedback(&w).await.unwrap());
    assert_eq!(env.dump(), snapshot, "no partial approval or signature");
    assert_eq!(
        env.store.proof_meta(proof).await.unwrap().unwrap().state,
        ProofState::Pending
    );
    let fresh = FeedbackWrite {
        invoice_enc: Some(&current.order.pii.invoice_enc),
        ..w
    };
    assert!(env.store.apply_feedback(&fresh).await.unwrap());
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::InProgress
    );
}

#[tokio::test]
async fn proof_upload_respects_held_and_blocked_days_including_ready() {
    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;
    let c = env
        .submit(&OrderRequest {
            needed_by: "2027-01-21".into(),
            ..banner()
        })
        .await;
    assert_eq!(c.status, 201);
    let c: OrderCreated = serde_json::from_slice(&c.body).unwrap();
    assert_eq!(
        env.admin(patch(&a.order_number, &set_status(OrderStatus::Ready)))
            .await
            .status,
        200
    );
    assert_eq!(unavailable(&env).await, ["2027-01-20"]);
    assert_eq!(
        env.admin(ApiRequest::new("PUT", "/api/admin/blocked-days/2027-01-21"))
            .await
            .status,
        200
    );
    for order in [&b, &c] {
        let before = order_flow_row(&env, order).await;
        let proofs = env.store.state.borrow().proofs.clone();
        let mail_count = env.mails.0.borrow().len();
        assert_eq!(
            env.admin(proof_req(&order.order_number, "image/png", PNG, "refused"))
                .await
                .status,
            409
        );
        assert_eq!(order_flow_row(&env, order).await, before);
        assert_eq!(env.store.state.borrow().proofs, proofs);
        assert_eq!(env.mails.0.borrow().len(), mail_count);
    }
    let _pid = upload(&env, &a.order_number).await;
    assert_eq!(
        order_flow_row(&env, &a).await.order.status,
        OrderStatus::AwaitingFeedback
    );
}

#[tokio::test]
async fn two_prechecked_same_date_confirmations_have_only_one_winner() {
    use worker_api::store::{StatusMove, Store};

    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;
    let ar = order_flow_row(&env, &a).await;
    let br = order_flow_row(&env, &b).await;
    assert!(unavailable(&env).await.is_empty());
    let movement = |id| StatusMove {
        order_id: id,
        from: OrderStatus::Received,
        to: OrderStatus::Confirmed,
        needs_free_day: true,
        clear_proof_type: None,
        now: "2026-12-02T09:01:00Z",
    };
    // Both requests read the same free day before either writes.
    assert!(env.store.move_order(&movement(ar.id)).await.unwrap());
    let snapshot = env.dump();
    assert!(!env.store.move_order(&movement(br.id)).await.unwrap());
    assert_eq!(env.dump(), snapshot);
    assert_eq!(
        order_flow_row(&env, &a).await.order.status,
        OrderStatus::Confirmed
    );
    assert_eq!(order_flow_row(&env, &b).await, br);
    assert_eq!(unavailable(&env).await, ["2027-01-20"]);
}

#[tokio::test]
async fn new_model_retires_old_slice_and_pending_new_slice_keeps_awaiting_feedback() {
    let env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let old_model = put_sequence_model(&env, &order).await;
    assert_eq!(
        env.call(approve_print_step(&order.status_token, old_model, None))
            .await
            .status,
        200
    );
    let print = put_sequence_print(&env, &order).await;
    quote_sequence_print(&env, &order).await;
    let r = env
        .admin(proof_req(
            &order.order_number,
            orders::MODEL_PROOF_TYPE,
            &tetra_mesh(),
            "New model",
        ))
        .await;
    assert_eq!(r.status, 200);
    let d: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    let model = d
        .view
        .proofs
        .iter()
        .filter(|p| p.content_type == orders::MODEL_PROOF_TYPE)
        .max_by_key(|p| p.id)
        .unwrap()
        .id;
    assert_ne!(model, old_model);
    assert!(!d.view.proofs.iter().any(|p| p.id == print));
    let before = order_flow_row(&env, &order).await;
    let proofs = env.store.state.borrow().proofs.clone();
    let messages = env.store.state.borrow().messages.clone();
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            print,
            sig_for(true)
        ))
        .await
        .status,
        404
    );
    assert_eq!(order_flow_row(&env, &order).await, before);
    assert_eq!(env.store.state.borrow().proofs, proofs);
    assert_eq!(env.store.state.borrow().messages, messages);
    assert_eq!(sequence_invoice_events(&env), (0, 0));

    // Replacement print must not delete even an unapproved model.
    let raw = serde_json::to_vec(&PrintProof::new(61.0, 14_500).unwrap()).unwrap();
    let r = env
        .admin(proof_req(
            &order.order_number,
            orders::PRINT_PROOF_TYPE,
            &raw,
            "New slice",
        ))
        .await;
    assert_eq!(r.status, 200);
    let detail: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(
        detail
            .view
            .proofs
            .iter()
            .any(|p| p.id == model && p.state == ProofState::Pending)
    );
    assert!(
        detail
            .view
            .proofs
            .iter()
            .any(|p| p.id == old_model && p.state == ProofState::Approved)
    );
    assert!(!detail.view.proofs.iter().any(|p| p.id == print));
    let new_print = detail
        .view
        .proofs
        .iter()
        .find(|p| p.content_type == orders::PRINT_PROOF_TYPE)
        .unwrap()
        .id;
    let r = env
        .call(approve_print_step(&order.status_token, model, None))
        .await;
    assert_eq!(r.status, 200);
    let v: OrderStatusView = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.status, OrderStatus::AwaitingFeedback);
    assert!(v.signed_at.is_none());
    assert!(
        v.proofs
            .iter()
            .any(|p| p.id == model && p.state == ProofState::Approved)
    );
    assert!(
        v.proofs
            .iter()
            .any(|p| p.id == new_print && p.state == ProofState::Pending)
    );
    assert_eq!(sequence_invoice_events(&env), (0, 0));
    quote_sequence_print(&env, &order).await;
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            new_print,
            sig_for(true)
        ))
        .await
        .status,
        200
    );
}

#[tokio::test]
async fn invoice_claim_is_once_unless_explicitly_requested_again() {
    use worker_api::store::Store;
    let env = TestEnv::new();
    let order = env.place().await;
    let id = order_flow_row(&env, &order).await.id;
    let one = "2026-12-02T09:00:00Z";
    let two = "2026-12-02T09:01:00Z";
    let three = "2026-12-02T09:02:00Z";
    assert!(
        env.store
            .claim_invoice(id, "attempt-one", one, false)
            .await
            .unwrap()
    );
    assert!(
        !env.store
            .claim_invoice(id, "attempt-two", two, false)
            .await
            .unwrap()
    );
    assert_eq!(
        order_flow_row(&env, &order)
            .await
            .invoice_sent_at
            .as_deref(),
        Some(one)
    );
    assert!(
        env.store
            .claim_invoice(id, "attempt-two", two, true)
            .await
            .unwrap()
    );
    assert!(
        env.store
            .claim_invoice(id, "attempt-three", three, true)
            .await
            .unwrap()
    );
    assert!(
        !env.store
            .claim_invoice(id, "attempt-one", one, false)
            .await
            .unwrap()
    );
    assert_eq!(
        order_flow_row(&env, &order)
            .await
            .invoice_sent_at
            .as_deref(),
        Some(three)
    );
}

#[tokio::test]
async fn invoice_sent_by_admin_is_not_sent_again_by_admin_or_approval() {
    let mut env = TestEnv::new();
    env.config.seller = Some(order_flow_seller());
    let order = env.place().await;
    env.mails.0.borrow_mut().clear();
    let save = || update_mail_quote(&order, "Synthetic banner", Some(OrderStatus::InProgress));
    assert_eq!(env.admin(save()).await.status, 200);
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(_, Confirmation::Invoice { .. })]
    ));
    let sent_at = order_flow_row(&env, &order).await.invoice_sent_at;
    env.clock.advance_secs(1);
    assert_eq!(env.admin(save()).await.status, 200);
    assert_eq!(sequence_invoice_events(&env), (0, 1));

    let proof = upload(&env, &order.order_number).await;
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::AwaitingFeedback
    );
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            proof,
            sig_for(true)
        ))
        .await
        .status,
        200
    );
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::InProgress
    );
    assert_eq!(sequence_invoice_events(&env), (0, 1));
    assert_eq!(order_flow_row(&env, &order).await.invoice_sent_at, sent_at);
    assert_eq!(
        env.admin(ApiRequest::new(
            "POST",
            &format!("/api/admin/orders/{}/invoice", order.order_number)
        ))
        .await
        .status,
        200
    );
    assert_eq!(sequence_invoice_events(&env), (0, 2));
}

async fn order_flow_admin_at_clock(env: &TestEnv, req: ApiRequest) -> ApiResponse {
    use worker_api::time::Clock;

    let now = env.clock.now_ms() / 1000;
    let mut c = claims();
    c["iat"] = json!(now);
    c["nbf"] = json!(now - 10);
    c["exp"] = json!(now + 600);
    env.admin(req.header("cf-access-jwt-assertion", &jwt_with(&keypair().0, "k1", c)))
        .await
}

#[tokio::test]
async fn closed_order_price_changes_send_no_customer_email() {
    use worker_api::confirm::UpdateKind;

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
    env.clock.advance_secs(3600);
    env.mails.0.borrow_mut().clear();
    // The same fixture can send a real price notice: proof-upload limits no
    // longer mask it and the current printable proof has a visible quote.
    assert_eq!(
        order_flow_admin_at_clock(&env, update_mail_quote(&order, "Open quote", None))
            .await
            .status,
        200
    );
    let open = update_mail_status(&env, &order).await;
    assert_eq!(open.print_price_proof, Some(print));
    assert_eq!(open.print_price[0].description, "Open quote");
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(
            _,
            Confirmation::Update {
                what: UpdateKind::Price,
                ..
            }
        )]
    ));

    // A closed order still has the print proof and can have its price edited.
    // Advance another hour so the absence of mail tests the closed guard,
    // rather than the per-order update limiter.
    let closed = order_flow_row(&env, &order).await;
    assert_eq!(
        order_flow_admin_at_clock(
            &env,
            patch(
                &order.order_number,
                &AdminUpdate {
                    status: Some(OrderStatus::Completed),
                    status_was: Some(closed.order.status),
                    ..Default::default()
                }
            )
        )
        .await
        .status,
        200
    );
    env.clock.advance_secs(3600);
    env.mails.0.borrow_mut().clear();
    assert_eq!(
        order_flow_admin_at_clock(&env, update_mail_quote(&order, "Closed quote", None))
            .await
            .status,
        200
    );
    let saved = update_mail_status(&env, &order).await;
    assert_eq!(saved.status, OrderStatus::Completed);
    assert_eq!(saved.print_price_proof, Some(print));
    assert_eq!(saved.print_price[0].description, "Closed quote");
    assert!(env.mails.0.borrow().is_empty());
}

#[tokio::test]
async fn visible_print_price_and_invoice_same_save_send_only_invoice() {
    use worker_api::confirm::UpdateKind;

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
    env.clock.advance_secs(3600);
    env.mails.0.borrow_mut().clear();
    assert_eq!(
        order_flow_admin_at_clock(&env, update_mail_quote(&order, "Old visible price", None))
            .await
            .status,
        200
    );
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(
            _,
            Confirmation::Update {
                what: UpdateKind::Price,
                ..
            }
        )]
    ));
    let old = update_mail_status(&env, &order).await;
    assert_eq!(old.print_price_proof, Some(print));
    env.clock.advance_secs(3600);
    env.mails.0.borrow_mut().clear();
    let r = order_flow_admin_at_clock(
        &env,
        patch(
            &order.order_number,
            &AdminUpdate {
                status: Some(OrderStatus::InProgress),
                status_was: Some(old.status),
                invoice_items: Some(vec![InvoiceItem {
                    description: "New visible price".into(),
                    quantity: 1,
                    unit_price_cents: 4000,
                }]),
                ..Default::default()
            },
        ),
    )
    .await;
    assert_eq!(r.status, 200);
    let saved = update_mail_status(&env, &order).await;
    assert_eq!(saved.status, OrderStatus::InProgress);
    assert_eq!(saved.print_price_proof, Some(print));
    assert_eq!(saved.print_price[0].unit_price_cents, 4000);
    assert!(order_flow_row(&env, &order).await.invoice_sent_at.is_some());
    assert!(matches!(
        env.mails.0.borrow().as_slice(),
        [(_, Confirmation::Invoice { order_number, .. })] if order_number == &order.order_number
    ));
}

#[tokio::test]
async fn invoice_waiting_is_reported_once_across_repeated_unpriced_saves() {
    let mut env = TestEnv::new();
    env.config.seller = Some(order_flow_seller());
    let order = env.place().await;
    let start = || patch(&order.order_number, &set_status(OrderStatus::InProgress));
    assert_eq!(env.admin(start()).await.status, 200);
    assert_eq!(sequence_invoice_events(&env), (1, 0));
    for _ in 0..3 {
        assert_eq!(env.admin(start()).await.status, 200);
        assert_eq!(
            env.admin(update_mail_quote(&order, "", None)).await.status,
            200
        );
    }
    assert_eq!(sequence_invoice_events(&env), (1, 0));
    assert!(order_flow_row(&env, &order).await.invoice_sent_at.is_none());
}

#[tokio::test]
async fn status_link_mail_limit_is_three_per_address_each_hour() {
    let env = TestEnv::new();
    let a = env.place().await;
    let b = env.place().await;
    env.mails.0.borrow_mut().clear();
    let lookup = |n: &str| {
        ApiRequest::new("POST", "/api/orders/lookup").json(&LookupRequest {
            order_number: n.into(),
            email: "samira@example.com".into(),
            turnstile_token: PASS.into(),
        })
    };
    for _ in 0..3 {
        assert_eq!(env.call(lookup(&a.order_number)).await.status, 200);
    }
    assert_eq!(env.mails.0.borrow().len(), 3);
    assert_eq!(env.call(lookup(&a.order_number)).await.status, 200);
    assert_eq!(env.call(lookup(&b.order_number)).await.status, 200);
    assert_eq!(env.mails.0.borrow().len(), 3);
    env.clock.advance_secs(3600);
    assert_eq!(env.call(lookup(&b.order_number)).await.status, 200);
    assert_eq!(env.mails.0.borrow().len(), 4);
    assert!(
        env.mails
            .0
            .borrow()
            .iter()
            .all(|(_, c)| matches!(c, Confirmation::StatusLinks { .. }))
    );
}

#[tokio::test]
async fn key_rotation_is_not_done_when_more_rows_remain() {
    use worker_api::store::Store;
    let mut env = TestEnv::new();
    let a = env.place().await;
    let template = order_flow_row(&env, &a).await.order;
    for n in 0..handlers::ROTATE_BATCH {
        let mut synthetic = template.clone();
        synthetic.order_number = format!("synthetic-{n}");
        env.store.insert_order(&synthetic).await.unwrap();
    }
    env.config.keyring = Some(ring("2", 9).with_previous("1", &test_key(1)).unwrap());
    let rotate = || ApiRequest::new("POST", "/api/admin/rotate-keys");
    let r = env.admin(rotate()).await;
    assert_eq!(r.status, 200);
    let first: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(first.orders as usize, handlers::ROTATE_BATCH);
    assert!(!first.done);
    let left = env
        .store
        .list_orders(None)
        .await
        .unwrap()
        .into_iter()
        .filter(|row| {
            env.config
                .keyring
                .as_ref()
                .unwrap()
                .needs_rotation(&row.order.pii.name_enc)
        })
        .count();
    assert_eq!(left, 1);
    let r = env.admin(rotate()).await;
    assert_eq!(r.status, 200);
    let second: RotateReport = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(second.orders, 1);
    assert!(second.done);
    assert!(
        env.store
            .list_orders(None)
            .await
            .unwrap()
            .iter()
            .all(|row| !env
                .config
                .keyring
                .as_ref()
                .unwrap()
                .needs_rotation(&row.order.pii.name_enc))
    );
}

#[tokio::test]
async fn unknown_kid_refetch_is_rate_limited_within_the_cache_interval() {
    let env = TestEnv::new();
    let get = || ApiRequest::new("GET", "/api/admin/orders");
    let unknown = || {
        get().header(
            "cf-access-jwt-assertion",
            &jwt_with(&keypair().0, "unknown", claims()),
        )
    };
    assert_eq!(env.admin(get()).await.status, 200);
    assert_eq!(env.jwks.calls.get(), 1);
    env.clock.advance_secs(59);
    assert_eq!(env.call(unknown()).await.status, 403);
    assert_eq!(env.jwks.calls.get(), 1);
    env.clock.advance_secs(1);
    assert_eq!(env.call(unknown()).await.status, 403);
    assert_eq!(env.jwks.calls.get(), 2);
    assert_eq!(env.call(unknown()).await.status, 403);
    assert_eq!(env.jwks.calls.get(), 2);
    env.clock.advance_secs(60);
    assert_eq!(env.call(unknown()).await.status, 403);
    assert_eq!(env.jwks.calls.get(), 3);
    assert_eq!(env.admin(get()).await.status, 200);
    assert_eq!(env.jwks.calls.get(), 3);
}

#[tokio::test]
async fn already_decided_model_cannot_commit_stale_feedback_at_same_status() {
    use worker_api::store::{FeedbackWrite, MessageRow, Store};

    let env = TestEnv::new();
    let order = place_custom_print(&env).await;
    let model = put_sequence_model(&env, &order).await;
    let _print = put_sequence_print(&env, &order).await;
    let old = order_flow_row(&env, &order).await;
    assert_eq!(old.order.status, OrderStatus::AwaitingFeedback);
    assert_eq!(
        env.call(approve_print_step(&order.status_token, model, None))
            .await
            .status,
        200
    );
    assert_eq!(
        order_flow_row(&env, &order).await.order.status,
        OrderStatus::AwaitingFeedback
    );
    let msg = MessageRow {
        id: 0,
        order_id: old.id,
        created_at: "2026-12-02T09:01:00Z".into(),
        author: Author::Customer,
        proof_id: Some(model),
        body_enc: "synthetic feedback".into(),
    };
    let w = FeedbackWrite {
        order_id: old.id,
        message: Some(&msg),
        proof: Some((model, ProofState::Approved)),
        status: Some((old.order.status, old.order.status)),
        signature_enc: None,
        invoice_enc: None,
        clear_proof_type: None,
        now: &msg.created_at,
    };
    let before = env.dump();
    assert!(!env.store.apply_feedback(&w).await.unwrap());
    assert_eq!(env.dump(), before);
}

#[tokio::test]
async fn overlapping_same_status_proofs_leave_only_one_pending_version() {
    use worker_api::store::{StatusMove, Store};

    let env = TestEnv::new();
    let order = env.place().await;
    let original = upload(&env, &order.order_number).await;
    let row = order_flow_row(&env, &order).await;
    let mut meta = env.store.proof_meta(original).await.unwrap().unwrap();
    meta.id = 0;
    let movement = StatusMove {
        order_id: row.id,
        from: row.order.status,
        to: OrderStatus::AwaitingFeedback,
        needs_free_day: false,
        clear_proof_type: None,
        now: "2026-12-02T09:01:00Z",
    };
    assert!(
        env.store
            .add_proof(&meta, b"first replacement", &[original], &movement)
            .await
            .unwrap()
            .is_some()
    );
    // Second upload was prepared against the same old proof and status. It must
    // either refuse or replace the current pending version, not leave two.
    env.store
        .add_proof(&meta, b"second replacement", &[original], &movement)
        .await
        .unwrap();
    let pending = env
        .store
        .proofs_for_order(row.id)
        .await
        .unwrap()
        .into_iter()
        .filter(|p| p.state == ProofState::Pending && p.content_type == meta.content_type)
        .count();
    assert_eq!(pending, 1);
}

#[path = "support/order_flow_price_race.rs"]
mod order_flow_price_race;

#[tokio::test]
async fn public_as_of_includes_the_day_of_the_displayed_engagement_rate() {
    let env = TestEnv::new();
    for body in [
        r#"{"day":"2026-11-22","followers":1000,"reach_28d":2000,"interactions_28d":100}"#,
        r#"{"day":"2026-12-01","followers":1200,"reach_28d":3000}"#,
    ] {
        assert_eq!(env.manual("instagram", body).await.status, 200);
    }
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    let stats: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    let ig = &stats.platforms[0];
    let figure = |key| ig.stats.iter().find(|s| s.key == key).unwrap().value;
    assert_eq!(figure("followers"), 1200.0);
    assert_eq!(figure("reach_28d"), 3000.0);
    assert_eq!(figure("engagement_rate"), 0.05);
    assert_eq!(stats.as_of.as_deref(), Some("2026-11-22"));
}

#[tokio::test]
async fn public_window_includes_45_day_boundary_but_not_older_figures() {
    let env = TestEnv::new();
    assert_eq!(
        env.manual("instagram", r#"{"day":"2026-10-17","followers":111}"#)
            .await
            .status,
        200
    );
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json_value()["platforms"], json!([]));
    assert_eq!(
        env.manual("instagram", r#"{"day":"2026-10-18","followers":222}"#)
            .await
            .status,
        200
    );
    let r = env.call(ApiRequest::new("GET", "/api/stats")).await;
    let stats: orders::analytics::PublicStats = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(stats.as_of.as_deref(), Some("2026-10-18"));
    assert_eq!(stats.platforms[0].stats[0].value, 222.0);
}

#[tokio::test]
async fn manual_figures_refuse_impossible_and_future_days_without_writes() {
    use worker_api::analytics::store::AnalyticsStore;
    let env = TestEnv::new();
    for day in ["2026-02-31", "2026-11-31", "2026-12-03"] {
        let data = json!({"day":day,"followers":500}).to_string();
        assert_eq!(env.manual("instagram", &data).await.status, 400, "{day}");
        assert!(
            env.store
                .daily_since(orders::analytics::Platform::Instagram, "")
                .await
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(
        env.manual("instagram", r#"{"day":"2026-12-02","followers":500}"#)
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn expired_instagram_token_does_not_collect_or_advance_last_sync() {
    use worker_api::analytics::store::AnalyticsStore;
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);
    let state = env.connect().await;
    let r = env.callback(&format!("code=abc&state={state}")).await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=instagram")
    );
    let old = env.analytics().await.platforms[0].last_sync_at.clone();
    assert!(old.is_some());
    let expired = json!({"t":"expired-synthetic","exp":NOW_MS,"got":NOW_MS-1000});
    let encrypted = env
        .config
        .keyring
        .as_ref()
        .unwrap()
        .encrypt(&expired.to_string())
        .unwrap();
    env.store
        .set_analytics_setting("instagram_token", &encrypted, "test")
        .await
        .unwrap();
    env.http.seen.borrow_mut().clear();
    env.clock.advance_secs(1);
    let r = env
        .admin(ApiRequest::new("POST", "/api/admin/analytics/sync"))
        .await;
    assert_eq!(r.status, 200);
    assert!(env.http.seen.borrow().is_empty());
    let account = &env.analytics().await.platforms[0];
    assert_eq!(account.last_sync_at, old);
    assert!(account.last_error.contains("expired"));
}

#[tokio::test]
async fn profile_failure_during_connect_never_persists_token() {
    use worker_api::analytics::store::AnalyticsStore;
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    env.http.on(
        &["/v26.0/me?", "fields=user_id"],
        500,
        json!({"error":{"message":"synthetic profile failure"}}),
    );
    fake_instagram(&env.http);
    let state = env.connect().await;
    let r = env.callback(&format!("code=abc&state={state}")).await;
    assert_eq!(
        r.get_header("location"),
        Some("/admin/?view=analytics&connected=failed&platform=instagram")
    );
    assert!(
        env.store
            .analytics_setting("instagram_token")
            .await
            .unwrap()
            .is_none()
    );
    assert!(env.store.analytics_accounts().await.unwrap().is_empty());
    let view = env.analytics().await;
    assert!(!view.platforms[0].connected);
    assert!(!view.platforms[0].last_error.is_empty());
}

#[tokio::test]
async fn stale_signed_price_draft_cannot_replace_a_new_signed_agreement() {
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
    assert_eq!(env.admin(price(4000, None)).await.status, 200);
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            proof,
            sig_for(true)
        ))
        .await
        .status,
        200
    );
    let detail = || ApiRequest::new("GET", &format!("/api/admin/orders/{}", order.order_number));
    let r = env.admin(detail()).await;
    assert_eq!(r.status, 200);
    let a: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(a.signature.is_some());
    assert_eq!(a.view.status, OrderStatus::InProgress);

    let r = env.admin(price(4500, Some(a.agreement.clone()))).await;
    assert_eq!(r.status, 200);
    let new: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(new.signature.is_none());
    assert_eq!(new.view.status, OrderStatus::AwaitingFeedback);
    assert_eq!(
        env.call(approve_print_step(
            &order.status_token,
            proof,
            sig_for(true)
        ))
        .await
        .status,
        200
    );
    let r = env.admin(detail()).await;
    assert_eq!(r.status, 200);
    let b: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(b.signature.is_some());
    assert_eq!(b.view.status, a.view.status);
    assert_ne!(a.agreement, b.agreement);
    let row = order_flow_row(&env, &order).await;
    let proofs = env.store.state.borrow().proofs.clone();
    let messages = env.store.state.borrow().messages.clone();
    let mails = env.mails.0.borrow().len();
    let notices = env.notices.0.borrow().len();
    let request = patch(
        &order.order_number,
        &AdminUpdate {
            status: Some(OrderStatus::InProgress),
            status_was: Some(OrderStatus::InProgress),
            admin_notes: Some("stale draft notes".into()),
            invoice_items: Some(vec![InvoiceItem {
                description: "Synthetic stale price".into(),
                quantity: 1,
                unit_price_cents: 5000,
            }]),
            agreement_was: Some(a.agreement),
            ..Default::default()
        },
    );
    assert_eq!(env.admin(request).await.status, 412);
    assert_eq!(order_flow_row(&env, &order).await, row);
    assert_eq!(env.store.state.borrow().proofs, proofs);
    assert_eq!(env.store.state.borrow().messages, messages);
    assert_eq!(env.mails.0.borrow().len(), mails);
    assert_eq!(env.notices.0.borrow().len(), notices);

    // Contrast the exact same total from a fresh draft.
    let r = env.admin(price(5000, Some(b.agreement))).await;
    assert_eq!(r.status, 200);
    let current: AdminOrderDetail = serde_json::from_slice(&r.body).unwrap();
    assert!(current.signature.is_none());
    assert_eq!(current.view.status, OrderStatus::AwaitingFeedback);
}

#[tokio::test]
async fn disconnect_invalidates_an_unconsumed_oauth_callback() {
    use orders::analytics::Platform;
    use worker_api::analytics::store::AnalyticsStore;
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);
    let state = env.connect().await;
    assert_eq!(
        env.admin(ApiRequest::new("DELETE", "/api/admin/analytics/instagram"))
            .await
            .status,
        200
    );
    let disconnected = env.store.connection(Platform::Instagram).await.unwrap();
    let seen = env.http.seen.borrow().len();
    let _ = env.callback(&format!("code=abc&state={state}")).await;
    let after = env.store.connection(Platform::Instagram).await.unwrap();
    assert_eq!(after, disconnected);
    assert!(after.account.is_none());
    assert!(after.token.is_none());
    assert!(after.pending.is_none());
    assert_eq!(env.http.seen.borrow().len(), seen);
}

struct CallbackRace<'a> {
    env: &'a TestEnv,
    reconnect: bool,
    after: std::cell::RefCell<Option<worker_api::analytics::store::Connection>>,
}

#[async_trait(?Send)]
impl worker_api::analytics::HttpClient for CallbackRace<'_> {
    async fn request(
        &self,
        r: worker_api::analytics::HttpRequest<'_>,
    ) -> Result<(u16, String), String> {
        use orders::analytics::Platform;
        use worker_api::analytics::store::AnalyticsStore;
        // Run the competing real admin handler before the old callback's profile returns.
        if r.url.contains("/v26.0/me?") && self.after.borrow().is_none() {
            if self.reconnect {
                let newer = self.env.connect().await;
                let result = self.env.callback(&format!("code=abc&state={newer}")).await;
                assert_eq!(
                    result.get_header("location"),
                    Some("/admin/?view=analytics&connected=instagram")
                );
            } else {
                assert_eq!(
                    self.env
                        .admin(ApiRequest::new("DELETE", "/api/admin/analytics/instagram"))
                        .await
                        .status,
                    200
                );
            }
            let snapshot = self
                .env
                .store
                .connection(Platform::Instagram)
                .await
                .unwrap();
            *self.after.borrow_mut() = Some(snapshot);
        }
        worker_api::analytics::HttpClient::request(&self.env.http, r).await
    }
}

#[tokio::test]
async fn old_callback_cannot_undo_newer_disconnect_or_reconnect() {
    use orders::analytics::Platform;
    use worker_api::analytics::store::AnalyticsStore;
    for reconnect in [false, true] {
        let mut env = TestEnv::new();
        env.config.instagram = instagram_app();
        fake_instagram(&env.http);
        let state = env.connect().await;
        let race = CallbackRace {
            env: &env,
            reconnect,
            after: Default::default(),
        };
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
            http: &race,
            origin: "https://site.test",
        };
        let request = ApiRequest::new(
            "GET",
            &format!("/api/admin/analytics/instagram/callback?code=abc&state={state}"),
        )
        .header("cf-access-jwt-assertion", &good_jwt())
        .header("sec-fetch-site", "same-origin")
        .header("cf-connecting-ip", "203.0.113.7");
        let result = handlers::handle(&ctx, &request).await;
        assert_eq!(result.status, 303);
        let expected = race.after.into_inner().expect("profile race not exercised");
        let current = env.store.connection(Platform::Instagram).await.unwrap();
        assert_eq!(
            current, expected,
            "older callback overwrote completed newer intent"
        );
        assert_eq!(current.account.is_some(), reconnect);
        assert_eq!(current.token.is_some(), reconnect);
    }
}

#[tokio::test]
async fn disconnect_after_completed_callback_removes_sign_in_but_keeps_figures() {
    use orders::analytics::Platform;
    use worker_api::analytics::store::AnalyticsStore;
    let mut env = TestEnv::new();
    env.config.instagram = instagram_app();
    fake_instagram(&env.http);
    let state = env.connect().await;
    let result = env.callback(&format!("code=abc&state={state}")).await;
    assert_eq!(
        result.get_header("location"),
        Some("/admin/?view=analytics&connected=instagram")
    );
    let connected = env.store.connection(Platform::Instagram).await.unwrap();
    assert!(connected.token.is_some() && connected.has_figures);
    assert_eq!(
        env.admin(ApiRequest::new("DELETE", "/api/admin/analytics/instagram"))
            .await
            .status,
        200
    );
    let disconnected = env.store.connection(Platform::Instagram).await.unwrap();
    assert!(disconnected.account.is_none() && disconnected.token.is_none());
    assert!(disconnected.has_figures);
    assert!(disconnected.pending.is_none());
}
