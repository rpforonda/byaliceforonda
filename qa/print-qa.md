# Custom print pricing and proofs QA

Pinned source: cb95a305be5c1ae2d702e256cdfe1c203782e589.
These tests use only synthetic metadata and the existing in-memory fixtures.
No production orders, actual print files, or network requests.

From the pinned checkout, with this `qa` folder at its root:

1. `rustc --edition 2024 --test qa/print_gcode.rs -o /tmp/hoksi-print-gcode && /tmp/hoksi-print-gcode`
2. `cargo test --locked -p worker-api --test api`

The parser suite passed 5/5 against the exact source blob. Reversing the
total/per-extruder precedence in a scratch copy failed two expected tests.
The handler patch formats and applies. Cargo dependency resolution was blocked
locally, so those tests are not run. The model-signature case pins the agreed
behavior, not an observed pass: source currently validates the unused signature
before identifying the model proof.

For the isolated browser run, select synthetic plain and binary files in the
admin UI. Verify that only normalized weight/time data is uploaded, not raw
G-code; the quote remains editable before saving; customer model approval
does not request a signature or invoice; print approval shows the saved price,
requires a signature and produces just one test invoice. Exercise desktop
and mobile. Report the exact source/test heads and all checks not run.
