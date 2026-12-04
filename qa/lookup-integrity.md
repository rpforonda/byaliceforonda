# Independent lookup-job, image-policy and build-integrity checks

Pinned baseline: 04db6f1fe1fd2243bd8295524f9f4897eebf4a1d.

- With this tests-only branch applied to a clean checkout of the pinned
  candidate, run cargo test --locked -p worker-api --test api. The added
  cases separate response from side effects, require the same public answer
  for matches and misses, verify mail/token deferral and both successful and
  no-op jobs, reject queuing for refused requests, and match the exact proof
  and gallery CSP with their distinct caching rules. This does not measure
  timing and does not prove the deployed Worker correctly continues waitUntil.
- Run bash qa/check_wasm_bindgen_checksum.sh scripts/ensure-tools.sh.
  Uses synthetic local bytes and stubs only; no download or real installer.
  The wrong-hash refusal and corrected fixture control independently passed.
  Reversing the hash comparison in a scratch copy made the harness fail.
- Rigour: report the candidate and pinned test SHAs, exact commands, tool
  versions, raw sanitized pass/fail/skip output, and separately check that
  verify-and-send work actually runs after the response in an approved isolated
  Worker and test mailbox. No production data, mail, deployment, or UAT approval.
