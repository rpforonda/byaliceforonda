# Independent regression batch

Pin: b73cdda72345a813afe4ea00268decea7ed90064. Generated HTML inspected from
cloudflare-deploy artifact 46caa52f1e00af2a0de7e7b621b909174a1b2861.

- check_release_assets.py: run with --root <candidate checkout> and --dist
  <generated artifact matching candidate>. Four tests verified independently on
  b73cdda, all green. A throwaway migration changed to 91 days and a temporary CSP
  with unsafe-inline made both relevant assertions fail. No browser interaction.
- worker-regressions.patch: apply on a clean exact candidate (git apply --check
  first). Formatting and application checked. Rust compile/run not verified
  here. Does not alter production handlers or fixtures outside worker/tests/api.rs.
  Enforce read-only test comparison using both SHAs and raw cargo output.
- Known source mismatch: image() omits base-uri 'none'; expected header test
  should stay strict. Do not rewrite the assertion to match that omission.
- Still separate checks: real local D1 and cron entry point, deployed request body
  caps (these Rust tests reach the handler only), legitimate Access/Turnstile
  bindings, normal browser order-to-invoice, storage fault atomicity, configured
  Access allow-list parsing at runtime, and live-test inbox. Run only against
  approved isolated data/config, never production. No UAT or deploy sign-off.
