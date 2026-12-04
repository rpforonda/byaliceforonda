# Hoksi Haus pre-UAT checks (independent QA)

Initial contracts pinned from implementation 40c2ad4c9fe4eb44fe27222a8eadeed2955807ef.
Run on a clean isolated release candidate, with this test batch unchanged.
Verify test and implementation SHAs against the separately published refs;
capture git status, hashes, exact commands, runtime versions, PASS/FAIL/NOT RUN,
and raw sanitized logs. No customer data, live secrets, shared databases or
production submissions. Do not change tests to fit the implementation. Temporary
negative controls must not be committed to the implementation branch.

1. Run the repository's Rust suite, including the four gallery tests once imported,
   on the final candidate with cargo test --locked --workspace --exclude app.
   Confirm no regression in intake, Turnstile refusal, encrypted storage and lookup,
   expiry/revocation, admin policy, proof/feedback, invoices, booking, prices,
   retention, and rate limits. Run CI clippy/build separately; build is not a test pass.
2. From the candidate repo:
   python /path/to/qa/schema_test.py --root .
   This is supplementary SQLite evidence only, not proof of D1 runtime behavior.
   Negative control: on a throwaway copy of the migration files only, remove
   AUTOINCREMENT from gallery_images, and confirm the ID reuse test fails.
3. Run the actual built Worker with pinned Wrangler and an empty local D1
   directory. Apply every candidate migration locally. Disable live mail and
   unrelated third-party services. Use Cloudflare's documented test Turnstile
   config and an approved local Access fixture. Then run:
   python /path/to/qa/worker_test.py --base http://127.0.0.1:8787 --disposable
   HOKSI_QA_TURNSTILE is required; HOKSI_QA_ACCESS_ASSERTION comes from the
   approved local test harness if available. Do not log environment variables
   or record order tokens. An unavailable Access test is NOT RUN (exit nonzero).
   Repeat the parallel booking check with fresh disposable D1 (single stable run
   does not prove atomicity); independently verify the write is atomic.
4. Against this same local build using Python Playwright and Chromium:
   python /path/to/qa/browser_test.py --base http://127.0.0.1:8787
   The automated run covers desktop/mobile route loads, limited keyboard and
   layout smoke, and the public status recovery control. It deliberately blocks
   external requests. It is not a full accessibility audit or staging check.
5. Finish these separate release checks in an approved isolated staging environment
   using only synthetic inputs. Do not treat this section as executed by the scripts:
   - Complete desktop and mobile guest intake -> status link -> studio proof ->
     customer feedback/signature -> expected invoice and test-mailbox delivery.
     Verify two distinct orders; each customer's view shows only its own material.
   - Confirm valid and rejected Turnstile configurations; Access permits the
     designated QA account and denies signed-out/unauthorized accounts at both page
     and API. Check status links after expiry, reissue and revocation.
   - Trigger scheduled retention on disposable fixture records around each cutoff.
     Inspect surviving records and cascade deletion; confirm the intended cron binding.
   - Simulate a controlled storage error in fixture-only stores during an admin update
     and a gallery save. Compare before/after records and verify retry behavior. No
     ad hoc faults or traffic against production.
   - Verify confidential data and synthetic link tokens are not exposed in app/Worker
     logs, analytics, caches or referrers. Exercise poor connectivity, keyboard-only use,
     focus/error cues and major links. Capture sanitized evidence.
   - Repeat any security-specific regression only after its expected behavior is pinned.

Final verdict requires independent reproduction of release-critical checks at the
same candidate SHA. Any skipped or unexplained result remains open. These tests
do not authorize merging, deployment, UAT, or collecting real orders.
