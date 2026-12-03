#!/usr/bin/env bash
# Builds the whole site into dist/: hydration wasm, prerendered HTML, CSS, fonts, static files.
# Needs: rustup target wasm32-unknown-unknown and wasm-bindgen-cli matching Cargo.toml
# (scripts/ensure-tools.sh). Tailwind's standalone CLI is fetched by scripts/tailwind.sh. No npm.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=dist

rm -rf "$OUT"
mkdir -p "$OUT/pkg"
TAILWIND="$(bash scripts/tailwind.sh)"

echo "==> wasm (hydration + Cosmic Dash)"
cargo build --release -p app --lib --features hydrate --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" --out-name app \
  target/wasm32-unknown-unknown/release/app.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int -o "$OUT/pkg/app_bg.wasm" "$OUT/pkg/app_bg.wasm"
fi

echo "==> static files"
cp -R public/. "$OUT/"

echo "==> css"
# Fonts are self-hosted (public/fonts/, styles/fonts.css), so no visitor IPs go to Google.
"$TAILWIND" -i styles/app.css -o "$OUT/tailwind.css" --minify
cat styles/fonts.css "$OUT/tailwind.css" > "$OUT/app.css"
rm "$OUT/tailwind.css"

echo "==> prerender pages"
SITE_BUILD_YEAR="$(date +%Y)" cargo run --profile prerender -p app --features ssr --bin prerender -- "$OUT" app.css

echo "Built $OUT/ ($(du -sh "$OUT" | cut -f1)); wasm: $(du -h "$OUT/pkg/app_bg.wasm" | cut -f1)"
