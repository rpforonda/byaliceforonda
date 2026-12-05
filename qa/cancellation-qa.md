# PR #26: customer cancellation QA

Source: ea2ccf81acf14c8828d194b5a2fcea614d4bb813. Baseline API blob:
0d11eedebb7de3330085b863da21fdd0116bd1ea. Updated API blob:
335063efcb72c8281edbd333d7d04ce4cb172d09.

On a clean checkout of that source, apply `qa/cancellation-tests.patch` if using
this bundle rather than the tests-only branch. Run:

```sh
cargo test --locked -p worker-api --test api
python3 qa/cancellation_sql_test.py
rustc --edition 2024 --test qa/cancellation_time.rs -o /tmp/hoksi-cancel-time
/tmp/hoksi-cancel-time
```

The five Worker cases cover the signing-based boundary, unsigned model-only
approval at 30 days, booking release, retired model data, a single cancellation
notice, request refusals including closed orders, the shared feedback budget
and stale cancellation preserving the model. The standalone checks passed:
calendar 3/3 and SQLite 3/3. Removing the proof cleanup's stale-status
condition in a scratch copy failed only the stale-status SQLite test. SQLite
replays source statements with synthetic rows and does not test D1 bindings
or runtime. Independently verify the deployed adapter in disposable D1 before
UAT. The new Worker tests were not executed in the reviewer environment.
No production requests, real orders, or email.
