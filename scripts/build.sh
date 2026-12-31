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

# Hashed names let browsers keep these files for a year (the cache rules at the end):
# a new build gets new names, so nobody runs a stale copy.
short_hash() { sha256sum "$1" | cut -c1-12; }

# Leptos's erased views (`--cfg erase_components`) roughly halve the wasm. They also change the
# prerendered HTML, so the bundles and the prerender below must all be built with it, or
# hydration fails.
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--cfg erase_components"

# Two browser bundles: `hydrate` for most pages, `full` for admin, order status and Cosmic Dash
# (app/Cargo.toml), built with the size-first `site` profile (Cargo.toml). wasm-opt isn't run:
# -Os and -Oz make the compressed download larger here, and -O1 saves under 2%.
# Prints "<js path> <wasm path>" under $OUT.
bundle() {
  local features="$1" name="$2"
  cargo build --profile site -p app --lib --features "$features" --target wasm32-unknown-unknown >&2
  wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" --out-name "$name" \
    target/wasm32-unknown-unknown/site/app.wasm >&2
  local wasm="pkg/${name}_bg.$(short_hash "$OUT/pkg/${name}_bg.wasm").wasm"
  mv "$OUT/pkg/${name}_bg.wasm" "$OUT/$wasm"
  local js="pkg/${name}.$(short_hash "$OUT/pkg/${name}.js").js"
  mv "$OUT/pkg/${name}.js" "$OUT/$js"
  echo "$js $wasm"
}

echo "==> wasm (most pages)"
LITE="$(bundle hydrate app)"
read -r JS WASM <<< "$LITE"
echo "==> wasm (admin, order status, Cosmic Dash)"
FULL="$(bundle full app-full)"
read -r FULL_JS FULL_WASM <<< "$FULL"

echo "==> static files"
cp -R public/. "$OUT/"

echo "==> css"
# Fonts are self-hosted (public/fonts/, styles/fonts.css), so no visitor IPs go to Google.
"$TAILWIND" -i styles/app.css -o "$OUT/tailwind.css" --minify
cat styles/fonts.css "$OUT/tailwind.css" > "$OUT/pkg/app.css"
rm "$OUT/tailwind.css"
CSS="pkg/app.$(short_hash "$OUT/pkg/app.css").css"
mv "$OUT/pkg/app.css" "$OUT/$CSS"

echo "==> prerender pages"
SITE_BUILD_YEAR="$(date +%Y)" cargo run --profile prerender -p app --features ssr --bin prerender -- "$OUT" "$CSS" "$JS" "$WASM" "$FULL_JS" "$FULL_WASM"

echo "==> cache rules"
# One rule per built file, never /pkg/*: public/_headers says why.
{
  printf '\n# Added by scripts/build.sh: the built files of this version.\n'
  for file in "$OUT"/pkg/*; do
    printf '/%s\n  Cache-Control: public, max-age=31536000, immutable\n' "${file#"$OUT"/}"
  done
} >> "$OUT/_headers"

echo "Built $OUT/ ($(du -sh "$OUT" | cut -f1)); wasm: $(du -h "$OUT/$WASM" | cut -f1), full: $(du -h "$OUT/$FULL_WASM" | cut -f1)"
