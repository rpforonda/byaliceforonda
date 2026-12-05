# Proof kind, removal and model confirmation QA

Pinned source: a072808d90cb629c8688b6ec3bb9351475ae09fc (PR #25).
On a clean checkout apply proof25-tests.patch, then run:
`cargo test --locked -p worker-api --test api`.
The patch is already applied on the tests-only branch.
All data for this suite is synthetic and in memory.

Tests pin the proof-type matrix for all four order kinds, content and
closed-order validation precedence, closing separate photo and model
orders, proof removal, and quote re-binding after removal. The original
retention/key-rotation assertions still apply.

Model confirmation UI: serve the pinned site build on loopback and run
`python3 qa/model_popover_test.py --base http://127.0.0.1:8787`.
The browser script is read-only except for local fake API responses. It
checks opening, cancellation and Escape without early feedback. On a
separately approved isolated Worker/D1/browser setup, verify positive
confirmation sends one model approval, no signature or invoice, and later
priced print approval still asks for a signature. Do not submit to production.

Static checks passed. Neither the new Rust suite nor Chromium test ran
locally; send exact source and test heads, commands, results and skips.
