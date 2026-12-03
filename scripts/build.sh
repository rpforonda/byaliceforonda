#!/usr/bin/env bash
# Builds the whole site into dist/: hydration wasm, prerendered HTML, CSS, fonts, static files.
# Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching Cargo.toml, Node (Tailwind).
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=dist

rm -rf "$OUT"
mkdir -p "$OUT/pkg" "$OUT/fonts"

[ -d node_modules ] || npm ci

echo "==> wasm (hydration + Cosmic Dash)"
cargo build --release -p app --lib --features hydrate --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" --out-name app \
  target/wasm32-unknown-unknown/release/app.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int -o "$OUT/pkg/app_bg.wasm" "$OUT/pkg/app_bg.wasm"
fi

echo "==> static files"
cp -R public/. "$OUT/"

echo "==> fonts (self-hosted, so no visitor IPs go to Google)"
: > "$OUT/fonts.css"
for f in nunito/400 nunito/600 nunito/700 poppins/400 lora/400 lora/400-italic ms-madi/400 momo-signature/latin-400 playwrite-tz/400; do
  pkg="${f%%/*}"
  mkdir -p "$OUT/fonts/$pkg"
  css="node_modules/@fontsource/$f.css"
  # copy only the files this weight's CSS refers to
  grep -o "files/[^)]*" "$css" | sed 's#^files/##' | while read -r file; do
    cp "node_modules/@fontsource/$pkg/files/$file" "$OUT/fonts/$pkg/"
  done
  sed "s#url(./files/#url(/fonts/$pkg/#g" "$css" >> "$OUT/fonts.css"
done

echo "==> css"
npx @tailwindcss/cli -i styles/app.css -o "$OUT/tailwind.css" --minify
cat "$OUT/fonts.css" "$OUT/tailwind.css" > "$OUT/app.css"
rm "$OUT/fonts.css" "$OUT/tailwind.css"

echo "==> prerender pages"
SITE_BUILD_YEAR="$(date +%Y)" cargo run --profile prerender -p app --features ssr --bin prerender -- "$OUT" app.css

echo "Built $OUT/ ($(du -sh "$OUT" | cut -f1)); wasm: $(du -h "$OUT/pkg/app_bg.wasm" | cut -f1)"
