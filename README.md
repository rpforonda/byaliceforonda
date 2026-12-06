# catchupwithalice.com

Site for artist and author **Alice Foronda**: brand collaborations and media inquiries, the
book (sold on Amazon), and **Hoksi Haus** custom art and 3D print orders (ornaments, and custom pieces in three sizes).

The site is built in **Leptos** (Rust) with a small **Rust Cloudflare Worker** backed by **D1**
for orders and inquiries, on Cloudflare's free plan. It has been live at catchupwithalice.com
since December 2026. `claude/leptos-cloudflare` is the live branch: each push with
deployable changes is built by GitHub Actions and deployed from `cloudflare-deploy`
(pushes that only touch docs or Markdown files are skipped). The old SvelteKit site is
still on `main`, no longer served.

## Stack

| Concern    | Choice |
| ---------- | ------ |
| Pages      | Leptos 0.8, prerendered to one HTML file per route at build time, then hydrated (WASM) |
| Styling    | Tailwind CSS v4 (CLI), self-hosted @fontsource fonts |
| Backend    | `worker/`: Rust on Cloudflare Workers (`workers-rs`), only for `/api/*` |
| Data       | Cloudflare D1 (orders, inquiries, proofs as images, messages, rate limits) |
| Static     | Workers Static Assets serve `dist/`; the Worker only runs for `/api/*` |
| Spam       | Cloudflare Turnstile, verified by the Worker before anything is stored, plus honeypots and per-IP rate limits |
| Admin auth | Cloudflare Access in front of `/admin` and `/api/admin/*`; the Worker also verifies the Access JWT on every admin call |
| Email      | Resend: customer confirmations, invoices and owner notices (Email Routing `send_email` is supported but off) |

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
scripts/              build.sh, tool checks, Tailwind download
cosmic-dash/          The Cosmic Dash game (Rust, compiled into the site)
deploy/               Pinned Wrangler (package-lock.json) for local runs and deploys
docs/                 DESIGN.md: colours, type, layout
qa/                   Standalone QA checks and runbooks from past PRs
```

## Requirements

- Rust (stable) with `rustup target add wasm32-unknown-unknown`
- `cargo install wasm-bindgen-cli --version 0.2.130` (must match the pinned `wasm-bindgen`)
- `cargo install worker-build`
- Tailwind: none to install; `scripts/tailwind.sh` downloads its standalone CLI and checks it
  against a pinned SHA-256
- Node 20+, only to run Wrangler locally: `(cd deploy && npm ci)`

## Build, test, run locally

```sh
bash scripts/build.sh                   # -> dist/
cargo test --workspace --exclude app    # orders/ and worker/ (no Cloudflare needed)

(cd deploy && npm ci)                   # wrangler only, from deploy/package-lock.json
cp .dev.vars.example .dev.vars          # dev-only keys and Turnstile's always-pass test keys
deploy/node_modules/.bin/wrangler d1 migrations apply catchupwithalice-orders --local
deploy/node_modules/.bin/wrangler dev   # site + API on http://localhost:8787
```

The admin API refuses every call without a valid Access JWT, so `/admin` shows its "sign in
through Cloudflare Access" message locally. That is expected.

## How orders work

1. A customer fills in the form on `/hoksi-haus`: painted banner, painted ball or custom 3D
   print. 3D prints are limited to `MAX_3D_PRINT_COLORS` (2) colours, checked in the form and
   again in the Worker (`orders/src/lib.rs`).
2. The Worker verifies Turnstile, validates, encrypts the personal fields and stores the order.
   It returns an order number and a status link (`/hoksi-haus/order-status#t=<token>`). Only a
   hash of the token is stored.
3. The customer can also find the order by order number and email (rate-limited, Turnstile, the
   same answer whether the number or the email is wrong).
4. In `/admin` the owner sees orders, changes status, writes notes and messages, and uploads
   proofs. Photos are resized in the browser before upload; a proof may be at most 1.5 MB
   (`MAX_PROOF_BYTES`; D1 values are capped at 2 MB) and 2000 px on its longest side.
   A 3D proof is an STL that the admin page packs into a compact mesh (`app/src/mesh.rs`,
   `MODEL_PROOF_TYPE`; positions quantized to 16 bits within the bounding box, indices
   delta-encoded), so a 5 to 10 MB STL usually fits in 1.5 MB. The status page draws it with
   WebGL 2 (`components/model_viewer.rs`, no libraries). Its data is wiped when the order is
   completed or cancelled.
5. The customer sees the proof on the status page and approves it or asks for changes.
6. Media inquiries from `/collaborate` are stored the same way and listed in `/admin`.

Endpoints are listed at the top of `orders/src/api.rs`.

### Personal data

- Name, email, phone, address, design notes, inquiry fields, messages and admin notes are
  encrypted with **AES-256-GCM** before they reach D1. The key (`PII_ENC_KEY`) is a Worker
  secret and never in the repo. Ciphertexts carry a key id so keys can be rotated.
- The email is also stored as an **HMAC-SHA256** (`PII_HMAC_KEY`) so an order can be found by
  email without decrypting anything. IPs used for rate limiting are stored only as HMACs.
- Not encrypted today: order number, type, size, ball type, 3D print colour count and size,
  dates, status, and the note on a proof. See "Open decisions".

### Confirmation emails

With Resend configured (setup step 7a), the customer gets one email right after an order (order
number and the private status link) or a media inquiry (its reference). Replies go to
`EMAIL_REPLY_TO`. This is the only place a customer's email address leaves the Worker; it is sent
to Resend once, for that email, and is not logged. A failed send never fails the request, and the
confirmation screen shows the same details.

### Notification emails

When `NOTIFY_EMAIL = "on"`, the Worker sends the owner one short email per new order, new
inquiry or customer reply: the reference, what happened and a link to `/admin`. It carries no
customer details, and a failed send never fails the customer's request. Replies to customers are
written by hand; the admin page has a "copy contact details" button for that. Sending needs
Email Routing on the domain (setup step 7), so it stays `off` until that is set up. Without
Email Routing, the same notices go through Resend when `NOTIFY_TO` is set (setup step 7a).

## Cloudflare setup

These are the steps that set up the live site. They are kept for rebuilding it on a new
account; the current account is already set up.

1. **Account.** Create or sign in to a Cloudflare account (free plan).
2. **D1.** `npx wrangler d1 create catchupwithalice-orders`, put the printed id in
   `wrangler.toml` (`database_id`), then
   `npx wrangler d1 migrations apply catchupwithalice-orders --remote`.
3. **Secrets.** Generate keys with `openssl rand -base64 32` and set them. They never go in the
   repo:
   ```sh
   npx wrangler secret put PII_ENC_KEY       # paste a fresh key
   npx wrangler secret put PII_ENC_KEY_ID    # e.g. 1
   npx wrangler secret put PII_HMAC_KEY      # paste a different fresh key
   ```
   Keep a copy of both keys in a password manager. Losing `PII_ENC_KEY` makes stored personal
   data unreadable.
4. **Deploy to workers.dev.** `npx wrangler deploy`. Note the
   `catchupwithalice.<your-subdomain>.workers.dev` hostname.
   Cloudflare's free build machine can't compile the Rust site inside its 20-minute limit, so
   GitHub Actions builds it (`.github/workflows/cloudflare-build.yml`) and pushes the finished
   output to the `cloudflare-deploy` branch. With automatic builds (Workers & Pages → Create →
   Continue with GitHub), use Worker name `catchupwithalice`, no build command, production
   branch `cloudflare-deploy`, and this deploy command, which also refuses to deploy any other
   branch:
   ```sh
   test "$WORKERS_CI_BRANCH" = cloudflare-deploy && npx wrangler d1 migrations apply catchupwithalice-orders --remote && npx wrangler deploy
   ```
   Preview builds can stay off to save build minutes. To deploy by hand instead, run
   `npx wrangler deploy` here: it builds first through `[build].command`.
5. **Turnstile.** Dashboard → Turnstile → Add widget (Managed). Hostnames: the workers.dev
   hostname now, `catchupwithalice.com` at cutover. Put the site key in `wrangler.toml`
   (`TURNSTILE_SITE_KEY`) and the secret in with `npx wrangler secret put TURNSTILE_SECRET_KEY`.
   Redeploy.
6. **Cloudflare Access** (Zero Trust, free plan). Pick a team name.
   - Testing on workers.dev: in the Worker's settings under Domains & Routes, turn on Cloudflare
     Access for the workers.dev hostname and allow only your own email. This puts the whole test
     site behind sign-in, which is fine before launch.
   - Custom domain (at cutover): Access → Applications → Add → Self-hosted, hostname
     `catchupwithalice.com`, paths `admin` and `api/admin/*`, policy "Allow" for your email.
   - Copy the application's **Audience (AUD) tag** into `ACCESS_AUD` and the team domain
     (`<team>.cloudflareaccess.com`) into `ACCESS_TEAM_DOMAIN` in `wrangler.toml`. Redeploy.
     The Worker refuses admin calls while either is a placeholder.
7. **Email Routing** (optional notices; the domain's DNS is already on Cloudflare, so this can
   be done before the cutover). Email → Email Routing on `catchupwithalice.com`. Enabling it changes the domain's
   MX records, so check first whether the domain already receives mail somewhere else. Add and
   verify your address as a destination, uncomment the `[[send_email]]` binding in `wrangler.toml`, set `NOTIFY_FROM` (an address on the domain)
   and `NOTIFY_TO` (the verified address) in the Worker's dashboard settings, and set
   `NOTIFY_EMAIL = "on"` in `wrangler.toml`. Redeploy.
7a. **Resend** (customer confirmations; free plan: 3,000 emails a month, 100 a day). Create a
   Resend account, add the domain `mail.catchupwithalice.com` (the `EMAIL_FROM` domain in
   `wrangler.toml`), and add the DNS records Resend lists in Cloudflare DNS for
   `catchupwithalice.com` (DNS only, not proxied). They sit on the `mail` subdomain, so the
   site and any mail on the root domain are untouched. Once Resend shows the domain as
   verified, create an API key with sending access and set the secrets `RESEND_API_KEY`,
   `EMAIL_REPLY_TO` and optionally `NOTIFY_TO` (Worker → Settings → Variables and Secrets, type
   Secret). They take effect on the next request, no redeploy needed.
8. **Cutover** (last, once the workers.dev site is approved): add `catchupwithalice.com` as a
   custom domain on the Worker, add it to the Turnstile widget and the Access application, and
   only then move DNS away from GitHub Pages. Done on December 5, 2026: `catchupwithalice.com`
   and `www` (a 301 to the bare domain) point at the Worker, and the old GitHub Pages DNS
   records are gone.

### Rotating the encryption key

1. `npx wrangler secret put PII_ENC_KEY_PREV` with the current key, and `PII_ENC_KEY_PREV_ID`
   with its id.
2. Set a new `PII_ENC_KEY` and a new `PII_ENC_KEY_ID`.
3. In `/admin`, run the encryption key rotation (it calls `POST /api/admin/rotate-keys` until
   every count is 0).
4. Delete `PII_ENC_KEY_PREV` and `PII_ENC_KEY_PREV_ID`.

Don't rotate `PII_HMAC_KEY`: email lookups for existing orders would stop matching.

## Configuration

| Name | Where | Purpose |
| ---- | ----- | ------- |
| `TURNSTILE_SITE_KEY` | `wrangler.toml` vars | Public Turnstile key |
| `TURNSTILE_SECRET_KEY` | secret | Turnstile verification |
| `PII_ENC_KEY`, `PII_ENC_KEY_ID` | secret | AES-256-GCM key and its id |
| `PII_ENC_KEY_PREV`, `PII_ENC_KEY_PREV_ID` | secret | Only during a key rotation |
| `PII_HMAC_KEY` | secret | Email lookup and IP hashing |
| `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD` | vars | Access JWT verification |
| `NOTIFY_EMAIL` | `wrangler.toml` vars | Owner notices through Email Routing (`on`) or Resend (anything else) |
| `NOTIFY_FROM`, `NOTIFY_TO` | dashboard (secret preferred) | Owner notices: sender (Email Routing only) and recipient; kept across deploys by `keep_vars` |
| `EMAIL_FROM` | vars | Sender for Resend emails, on the domain verified there |
| `RESEND_API_KEY`, `EMAIL_REPLY_TO` | secret | Customer confirmation emails; reply address |
| `MAX_3D_PRINT_COLORS`, `MAX_PROOF_BYTES`, `RUSH_DAYS`, ... | `orders/src/lib.rs` | Shared limits |

## Open decisions

- The old Google Form's full option lists for ball type, delivery and payment weren't visible;
  the form offers the values seen in past responses, plus "Other" for the ball.
- Status links never expire, and each successful lookup issues a new one.
- Whether proof notes and 3D print details should also be encrypted.
- Responsive image `srcset` from the SvelteKit build was not ported; images are served as-is.
- `TODO(privacy)` and `TODO(copy)` comments mark text that needs the owner's wording.
