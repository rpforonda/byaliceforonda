# catchupwithalice.com

Site for artist and author **Alice Foronda**: brand collaborations and media inquiries, the
book (sold on Amazon), and **Hoksi Haus** custom art and 3D print orders (ornaments, and custom pieces in three sizes).

The site is built in **Leptos** (Rust) with a small **Rust Cloudflare Worker** backed by **D1**
for orders and inquiries, on Cloudflare's free plan. It has been live on Cloudflare at
catchupwithalice.com since December 5, 2026. `claude/leptos-cloudflare` is the live branch:
a push with deployable changes runs `.github/workflows/cloudflare-build.yml`, which pushes a
build to `cloudflare-deploy`, and Cloudflare Workers Builds deploys that (pushes that only
touch docs or Markdown files are skipped). `main` was brought up to date with the live branch
on December 6, 2026 (PR #23); the old SvelteKit site is only in `main`'s history before that
merge. GitHub Pages no longer serves the site.

## Stack

| Concern    | Choice |
| ---------- | ------ |
| Pages      | Leptos 0.8, prerendered to one HTML file per route at build time, then hydrated (WASM) |
| Browser bundles | Two, from `scripts/build.sh`: `hydrate` for most pages, `full` for admin, order status and Cosmic Dash |
| Styling    | Tailwind CSS v4 (standalone CLI), self-hosted @fontsource fonts |
| Backend    | `worker/`: Rust on Cloudflare Workers (`workers-rs`), only for `/api/*` |
| Data       | Cloudflare D1 `DB` (orders, proofs, messages, inquiries, prices, filaments, gallery, blocked days, rate limits) and a second D1, `ANALYTICS_DB`, for social stats (both in `wrangler.toml`) |
| Static     | Workers Static Assets serve `dist/`; the Worker only runs for `/api/*` |
| Spam       | Cloudflare Turnstile, verified by the Worker before an order or inquiry is stored, plus honeypots and per-network rate limits |
| Admin auth | Cloudflare Access in front of `/admin` and `/api/admin/*`; the Worker also verifies the Access JWT on every admin call |
| Email      | Resend: customer confirmations, status links, invoices and owner notices (Email Routing `send_email` is supported but off) |

No payments are taken on the site. There are no customer accounts: orders are guest orders.

## Repository layout

```
app/                  Leptos site (pages, components, layout, SEO) + `prerender` binary
orders/               Shared types: order form, validation, API shapes, limits, filaments
worker/               Cloudflare Worker (handlers are platform-independent and unit-tested)
migrations/           D1 schema for orders
migrations-analytics/ D1 schema for analytics
public/               Images, favicons, game assets (copied into dist/)
styles/               Tailwind entry and per-page CSS
scripts/              build.sh, ensure-tools.sh (build tools), tailwind.sh (Tailwind download)
cosmic-dash/          The Cosmic Dash game (Rust, compiled into the site)
deploy/               Pinned Wrangler (package-lock.json) for local runs and deploys
docs/                 DESIGN.md: colours, type, layout
qa/                   Standalone QA checks and runbooks from past PRs
```

## Requirements

- Rust (stable) and the build tools. `bash scripts/ensure-tools.sh` installs whatever is
  missing: Rust itself, the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 (it
  must match the pinned `wasm-bindgen`; a checksum-checked release on Linux x86_64, otherwise
  `cargo install --locked`) and `worker-build` 0.9.0.
- Tailwind: none to install; `scripts/tailwind.sh` downloads its standalone CLI and checks it
  against a pinned SHA-256
- Node 22.12 or newer (what the pinned Wrangler needs), only to run Wrangler locally:
  `(cd deploy && npm ci)`

## Build, test, run locally

```sh
bash scripts/ensure-tools.sh            # build tools, pinned
bash scripts/build.sh                   # -> dist/ (size-first `site` profile, erased views)
cargo test --workspace --exclude app    # orders/ and worker/ (no Cloudflare needed)
cargo test -p app --lib --features ssr  # the site's plain-function tests (rules, mesh, calendar)

(cd deploy && npm ci)                   # wrangler only, from deploy/package-lock.json
cp .dev.vars.example .dev.vars          # dev-only keys and Turnstile's always-pass test keys
deploy/node_modules/.bin/wrangler d1 migrations apply catchupwithalice-orders --local
deploy/node_modules/.bin/wrangler d1 migrations apply catchupwithalice-analytics --local
deploy/node_modules/.bin/wrangler dev   # site + API on http://localhost:8787
```

CI (`.github/workflows/ci.yml`) runs these tests plus formatting and Clippy on pushes to `main`
and `claude/leptos-cloudflare` and on pull requests, skipping changes that touch only docs or
Markdown:

```sh
cargo fmt --all --check
cargo clippy --workspace --exclude app --all-targets -- -D warnings
cargo clippy -p app --lib --features hydrate --target wasm32-unknown-unknown -- -D warnings
cargo clippy -p app --lib --features full --target wasm32-unknown-unknown -- -D warnings
cargo clippy -p app --features ssr --bin prerender -- -D warnings
cargo clippy -p worker-api --target wasm32-unknown-unknown -- -D warnings
```

The admin API refuses every call without a valid Access JWT, so `/admin` shows its "sign in
through Cloudflare Access" message locally. That is expected.

## How orders work

1. A customer fills in the form on `/hoksi-haus`: painted banner, painted ball, custom 3D
   print or custom artwork. Days that orders hold or that the owner blocked can't be picked
   (`GET /api/availability`), and the Worker refuses them too. 3D prints are limited to
   `MAX_3D_PRINT_COLORS` (2) colours (`orders/src/lib.rs`). Once at least one filament
   colour on the admin page is marked in stock, the 3D form offers only the types and colours in
   stock, and the Worker accepts only those. Until then the form takes colours as free text.
2. The Worker counts the request against a rate limit (the counter is written even if the
   Turnstile check then fails), verifies Turnstile, validates, encrypts the personal fields and
   stores the order.
   It returns an order number and a status link (`/hoksi-haus/order-status#t=<token>`). Only a
   hash of the token is stored, and a link stops working after `TOKEN_TTL_DAYS` (90).
3. A customer without a working link asks on the status page with their email and, optionally,
   an order number (rate-limited, Turnstile). A request that passes both checks always gets
   `{"emailed": true}`, whether or not anything matched; it doesn't mean an email was delivered.
   With the email alone, the Worker looks only at open orders, up to `MAX_LOOKUP_ORDERS`; with a
   matching order number it also finds a closed order. For each match it revokes the old links,
   then emails fresh ones to the address on the order (`worker/src/handlers/public.rs`).
4. In `/admin` the owner sees orders, changes status, writes notes and messages, and uploads
   proofs. A new proof replaces the earlier proofs of its kind that weren't approved, and a new
   model also the print sliced from the old one. Removing the last proof that waits for the
   customer puts the order back to Confirmed. Every
   status change goes through only from the status the order was read with, so a page left open
   can't undo what the customer did meanwhile.
   - Banners, balls and custom artwork take photos. They are resized in the browser before
     upload; a proof may be at most 1.5 MB (`MAX_PROOF_BYTES`; D1 values are capped at 2 MB)
     and 2000 px on its longest side.
   - 3D print orders take an STL first. The admin page packs it into a compact mesh
     (`app/src/mesh.rs`, `MODEL_PROOF_TYPE`; positions quantized to 16 bits within the bounding
     box, indices delta-encoded), so a 5 to 10 MB STL usually fits in 1.5 MB. The status page
     draws it with WebGL 2 (`components/model_viewer.rs`, no libraries). Then a sliced
     `.gcode` or `.bgcode`: the admin page reads PrusaSlicer's filament weight and print time
     from it (`app/src/gcode.rs`) and uploads only those as a print proof
     (`PRINT_PROOF_TYPE`), which the customer sees with the price saved for it. The admin can
     upload the print proof before the customer approves the model.
   - Only the mesh is wiped when the order is completed or cancelled.
5. The customer sees the proof on the status page and approves it or asks for changes.
   Approving signs the sales agreement (`orders/src/agreement.rs`) with a drawn or typed
   signature and moves the order to In progress. A 3D print is signed on its print proof: the
   customer must have approved the newest model (no signature) and the print proof's price must be
   saved before they can sign it. That order is enforced at signing.
6. When an order moves to In progress (or its prices are saved while it is), the Worker queues
   an email with the invoice PDF and the signed agreement, once, and again when
   the customer signs a second time. It records the invoice as sent. If Resend doesn't take the email, the invoice counts as not sent again and
   the owner gets a notice. Without prices or the `SELLER_*` details it
   waits, and the owner gets a notice. The admin page can also send it by hand. Saving another
   total after the customer signed takes the signature back: the signed proof waits again, and the
   customer signs for the new price. The admin page asks first, as it does before In progress on
   an order without a signature.
7. The customer can cancel on the status page at any time before signing, and for
   `CANCELLATION_DAYS` (14) after; not once the order is completed. The day it held is free
   again.
8. Media inquiries from `/collaborate` are stored the same way and listed in `/admin`.

The admin page also keeps the calendar of blocked days, the price list (shown on `/hoksi-haus`
and offered as invoice lines), the filament list and the Hoksi Haus gallery (`/api/gallery`;
uploaded photos are stored in D1).

Its analytics tab shows Instagram and TikTok figures from `ANALYTICS_DB`, each platform on its
own. Figures come from each platform's API once connected (collected daily by the cron or with
"update now"), from an insights export (CSV) imported on the page, or typed in by hand with the
period they cover. Figures from two accounts of one platform never mix: signing in with another
one waits until the owner switches, which deletes the stored figures, or keeps them. "In numbers"
on `/collaborate` shows a few of them (`GET /api/stats`), with their date, for `PUBLIC_DAYS` (45)
after the last update.

Endpoints are listed at the top of `orders/src/api.rs` (analytics in `orders/src/analytics.rs`).

### Personal data

- Name, email, phone, address, design notes, inquiry fields, messages, admin notes, proof notes
  and proof data, saved prices and the signature are encrypted with **AES-256-GCM** before they
  reach D1. The key (`PII_ENC_KEY`) is a Worker secret and never in the repo. Ciphertexts carry
  a key id so keys can be rotated.
- The email is also stored as an **HMAC-SHA256** (`PII_HMAC_KEY`) so an order can be found by
  email without decrypting anything. IPs used for rate limiting are stored only as HMACs.
- Not encrypted today: order number, type, occasion, banner size, ball type and whether a ball
  is bought, 3D print material, colours and size, rush, delivery and payment choices, photo
  permission, status, and dates (including when the agreement was signed and the invoice
  sent). See "Open decisions".

### Customer emails

With Resend configured (setup step 7), the customer gets an email right after an order (order
number and the private status link) or a media inquiry (its reference), the fresh status links
they ask for, and the invoice PDF. Replies go to `EMAIL_REPLY_TO`. The customer's address goes
to Resend only for these emails and is not logged. A failed send never fails the request, and
the confirmation screen shows the order number and status link anyway.

When `NOTIFY_TO` is set to a valid address, each invoice email also goes to it as a hidden
copy (Bcc). That copy carries the customer's name, email, phone and address. Nothing checks that
an email or its copy was delivered or kept.

### Notification emails

The owner gets one short email per new order, new inquiry, customer reply (approval, changes
or a message), invoice waiting for prices or seller details, and cancellation by the customer:
the reference, what happened and a link to `/admin`. It carries no customer details, and a
failed send never fails the customer's request. Replies to customers are written by hand; the
admin page has a "copy contact details" button for that. With `NOTIFY_EMAIL = "on"` the notices
go through Email Routing (setup step 8); otherwise they go through Resend when Resend is set up
and `NOTIFY_TO` is set.

## Cloudflare setup

This is how the live site is set up, kept for rebuilding it on a new account; the current
account is already set up.

1. **Account.** A Cloudflare account on the free plan, with `catchupwithalice.com` as a zone.
2. **D1.** Two databases, each id in `wrangler.toml` (`database_id`):
   ```sh
   npx wrangler d1 create catchupwithalice-orders
   npx wrangler d1 create catchupwithalice-analytics
   npx wrangler d1 migrations apply catchupwithalice-orders --remote
   npx wrangler d1 migrations apply catchupwithalice-analytics --remote
   ```
3. **Secrets.** Generate keys with `openssl rand -base64 32` and set them. They never go in the
   repo:
   ```sh
   npx wrangler secret put PII_ENC_KEY       # paste a fresh key
   npx wrangler secret put PII_ENC_KEY_ID    # e.g. 1
   npx wrangler secret put PII_HMAC_KEY      # paste a different fresh key
   ```
   Keep a copy of both keys in a password manager. Losing `PII_ENC_KEY` makes stored personal
   data unreadable.
4. **Builds.** Cloudflare's free build machine can't compile the Rust site inside its 20-minute
   limit, so GitHub Actions builds it (`.github/workflows/cloudflare-build.yml`) and pushes the
   finished output to the `cloudflare-deploy` branch. Workers Builds (Workers & Pages → Create →
   Continue with GitHub) uses Worker name `catchupwithalice`, no build command, production
   branch `cloudflare-deploy`, and this deploy command, which also refuses to deploy any other
   branch:
   ```sh
   test "$WORKERS_CI_BRANCH" = cloudflare-deploy && npx wrangler d1 migrations apply catchupwithalice-orders --remote && npx wrangler deploy
   ```
   The command applies only `migrations/`; `migrations-analytics/` is applied by hand (step 2).
   Preview builds can stay off to save build minutes. To deploy by hand instead, run
   `npx wrangler deploy` here: it builds first through `[build].command`.
5. **Domains.** `wrangler.toml` serves the Worker on the custom domains `catchupwithalice.com`
   and `www.catchupwithalice.com`, with `workers_dev = false` and `preview_urls = false`, so the
   site has one address. A zone Redirect Rule sends `www` to the bare domain with a 301. Until
   December 5, 2026 the domain pointed at GitHub Pages; those DNS records are gone.
6. **Turnstile.** Dashboard → Turnstile → Add widget (Managed), hostname
   `catchupwithalice.com`. The site key goes in `wrangler.toml` (`TURNSTILE_SITE_KEY`), the
   secret in with `npx wrangler secret put TURNSTILE_SECRET_KEY`. The Worker accepts a token only
   if it was solved on the request's own hostname, in the widget of the form it came with.
7. **Resend** (customer emails; free plan: 3,000 emails a month, 100 a day). Create a Resend
   account, add the domain `mail.catchupwithalice.com` (the `EMAIL_FROM` domain in
   `wrangler.toml`), and add the DNS records Resend lists in Cloudflare DNS for
   `catchupwithalice.com` (DNS only, not proxied). They sit on the `mail` subdomain, so the
   site and any mail on the root domain are untouched. Once Resend shows the domain as
   verified, create an API key with sending access and set the secrets `RESEND_API_KEY`,
   `EMAIL_REPLY_TO` and optionally `NOTIFY_TO` (Worker → Settings → Variables and Secrets, type
   Secret). They take effect on the next request, no redeploy needed.
8. **Email Routing** (optional, off today). Email → Email Routing on `catchupwithalice.com`.
   Enabling it changes the domain's MX records, so check first whether the domain already
   receives mail somewhere else. Add and verify your address as a destination, uncomment the
   `[[send_email]]` binding in `wrangler.toml`, set `NOTIFY_FROM` (an address on the domain)
   and `NOTIFY_TO` (the verified address) in the Worker's dashboard settings, and set
   `NOTIFY_EMAIL = "on"` in `wrangler.toml`. Redeploy.
9. **Cloudflare Access** (Zero Trust, free plan) in front of the admin. Access → Applications →
   Add → Self-hosted, hostname `catchupwithalice.com`, paths `admin` and `api/admin/*`, policy
   "Allow" for the admins' emails. Copy the application's **Audience (AUD) tag** into
   `ACCESS_AUD` and the team domain (`<team>.cloudflareaccess.com`) into `ACCESS_TEAM_DOMAIN` in
   `wrangler.toml`, and set the secret `ADMIN_EMAILS` (the same logins, comma-separated). The
   Worker refuses admin calls while `ACCESS_AUD` or `ACCESS_TEAM_DOMAIN` is a placeholder, and
   with `ADMIN_EMAILS` set it accepts only those logins.
10. **Invoices.** Set the secrets `SELLER_NAME`, `SELLER_ADDRESS` (lines separated by commas)
    and `SELLER_IBAN`, and optionally `SELLER_PHONE`, `SELLER_EMAIL`, `SELLER_BIC` and
    `SELLER_TAX_NOTE`. Without the first three, invoices wait and are never emailed.
11. **Analytics** (optional). To connect Instagram, set the variable `INSTAGRAM_APP_ID` and the
    secret `INSTAGRAM_APP_SECRET`; for TikTok, the variable `TIKTOK_CLIENT_KEY` and the secret
    `TIKTOK_CLIENT_SECRET`. The platform's app needs the redirect URL
    `https://catchupwithalice.com/api/admin/analytics/{instagram|tiktok}/callback`. CSV import
    and typed figures work without them.

### Rotating the encryption key

1. `npx wrangler secret put PII_ENC_KEY_PREV` with the current key, and `PII_ENC_KEY_PREV_ID`
   with its id.
2. Set a new `PII_ENC_KEY` and a new `PII_ENC_KEY_ID`.
3. In `/admin`, run the encryption key rotation (it calls `POST /api/admin/rotate-keys` until
   the answer says `done`; TikTok and Instagram sign-ins are included).
4. Delete `PII_ENC_KEY_PREV` and `PII_ENC_KEY_PREV_ID`.

Don't rotate `PII_HMAC_KEY`: email lookups for existing orders would stop matching.

## Configuration

| Name | Where | Purpose |
| ---- | ----- | ------- |
| `DB`, `ANALYTICS_DB` | `wrangler.toml` D1 bindings | Orders and the rest; social stats |
| `ASSETS` | `wrangler.toml` assets binding | The built site (`dist/`); the Worker runs only for `/api/*` |
| Cron `17 3 * * *` | `wrangler.toml` triggers | Daily: retention deletes and expired links, then the analytics snapshot |
| `TURNSTILE_SITE_KEY` | `wrangler.toml` vars | Public Turnstile key |
| `TURNSTILE_SECRET_KEY` | secret | Turnstile verification |
| `PII_ENC_KEY`, `PII_ENC_KEY_ID` | secret | AES-256-GCM key and its id |
| `PII_ENC_KEY_PREV`, `PII_ENC_KEY_PREV_ID` | secret | Only during a key rotation |
| `PII_HMAC_KEY` | secret | Email lookup and IP hashing |
| `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD` | vars | Access JWT verification |
| `ADMIN_EMAILS` | secret | The Access logins allowed to use the admin API (unset: any login Access lets in) |
| `NOTIFY_EMAIL` | `wrangler.toml` vars | Owner notices through Email Routing (`on`) or Resend (anything else) |
| `NOTIFY_FROM`, `NOTIFY_TO` | dashboard (secret preferred) | Owner notices: sender (Email Routing only) and recipient, who also gets the invoice copies; kept across deploys by `keep_vars` |
| `EMAIL_FROM` | vars | Sender for Resend emails, on the domain verified there |
| `RESEND_API_KEY`, `EMAIL_REPLY_TO` | secret | Customer emails; reply address |
| `SELLER_NAME`, `SELLER_ADDRESS`, `SELLER_IBAN` | secret | Seller on the invoice PDF; invoices wait without them |
| `SELLER_PHONE`, `SELLER_EMAIL`, `SELLER_BIC`, `SELLER_TAX_NOTE` | secret | Optional invoice details |
| `INSTAGRAM_APP_ID`, `TIKTOK_CLIENT_KEY` | dashboard vars | Analytics apps (optional) |
| `INSTAGRAM_APP_SECRET`, `TIKTOK_CLIENT_SECRET` | secret | Analytics apps (optional) |
| `MAX_3D_PRINT_COLORS`, `MAX_PROOF_BYTES`, `RUSH_DAYS`, `TOKEN_TTL_DAYS`, ... | `orders/src/lib.rs` | Shared limits |

## Open decisions

- The old Google Form's full option lists for ball type, delivery and payment weren't visible;
  the form offers the values seen in past responses, plus "Other" for the ball.
- Status links expire after `TOKEN_TTL_DAYS` (90), and each successful lookup emails new ones.
- Whether 3D print details (material, colours, size) should also be encrypted.
- Responsive image `srcset` from the old site's build was not ported; images are served as-is.
- `TODO(copy)` comments mark text that needs the owner's wording.
