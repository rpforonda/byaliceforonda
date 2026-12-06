# Proof replacement and print pricing QA

Source base: 379ab452b4f24d1114df1e751412a6bebcc752b6 (PR #24).
These tests are merged into `claude/leptos-cloudflare`. From a checkout of
that branch, run `cargo test --locked -p worker-api --test api`.
Run the unchanged standalone parser with
`rustc --edition 2024 --test qa/print_gcode.rs -o /tmp/hoksi-proof24-gcode && /tmp/hoksi-proof24-gcode`.

The tests supply the synthetic seller used by the earlier invoice
test. They cover unapproved same-kind replacement, preserved approvals and
comment text, detached old proof references, retirement of Facebook test
fixtures without dropping Instagram/TikTok coverage, and one invoice
bound to the signed quote for the revised print. Do not count the earlier
scratch run as evidence for this batch. Run this batch on its exact head.

An isolated browser check is still needed: select a synthetic MK4S binary
slice and its plain conversion, check the displayed weight/time, adjust
finishing time and add a synthetic consumables line, then confirm the
same revision and total are shown on the customer page and invoice.
Use disposable Worker/D1 and a test mailbox. Do not use real customer data.
