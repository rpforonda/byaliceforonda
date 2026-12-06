#!/usr/bin/env bash
# From the repository root: bash qa/wasm_bundle_deps.sh
set -euo pipefail

deps() {
  cargo tree --locked -p app --target wasm32-unknown-unknown \
    --edges normal --prefix none --format '{p}' --features "$1"
}

public="$(deps hydrate)"
full="$(deps full)"
if grep -Eq '^cosmic-dash v' <<< "$public"; then
  echo 'FAIL: the hydrate bundle depends on cosmic-dash' >&2
  exit 1
fi
if ! grep -Eq '^cosmic-dash v' <<< "$full"; then
  echo 'FAIL: the full bundle lost cosmic-dash' >&2
  exit 1
fi
echo 'OK: only the full WASM bundle depends on cosmic-dash'
