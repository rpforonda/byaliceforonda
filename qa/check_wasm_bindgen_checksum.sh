#!/usr/bin/env bash
# Run against the checked-out scripts/ensure-tools.sh. All installers and
# fetches are local fixture stubs: no downloads or real installations.
set -euo pipefail
script="${1:-scripts/ensure-tools.sh}"
test -f "$script"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp"/{bin,home,downloads}
cat > "$tmp/bin/commands" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "${0##*/}" in
  uname) case "$1" in -s) echo Linux ;; -m) echo x86_64 ;; *) exit 84 ;; esac ;;
  rustup) test "$*" = 'target add wasm32-unknown-unknown' ;;
  wasm-bindgen) exit 1 ;;
  worker-build) test "$*" = '--version' ;;
  cargo) printf '%s\n' 'unexpected cargo call' >> "$QA_TRACE"; exit 87 ;;
  curl)
    while (($#)); do
      if [[ "$1" = -o ]]; then printf '%s\n' 'synthetic archive bytes' > "$2"; printf '%s\n' downloaded >> "$QA_TRACE"; exit 0; fi
      shift
    done
    exit 85
    ;;
  tar) printf '%s\n' extracted >> "$QA_TRACE" ;;
  install) printf '%s\n' installed >> "$QA_TRACE" ;;
  *) exit 88 ;;
esac
STUB
chmod 755 "$tmp/bin/commands"
for cmd in uname rustup wasm-bindgen worker-build cargo curl tar install; do
  ln -s commands "$tmp/bin/$cmd"
done
run() {
  env -i PATH="$tmp/bin:/usr/bin:/bin" HOME="$tmp/home" TMPDIR="$tmp/downloads" QA_TRACE="$tmp/trace"     bash "$1" > "$tmp/output" 2>&1
}
: > "$tmp/trace"
result=0
run "$script" || result=$?
test "$result" -eq 1
grep -Fq "doesn't match its checksum; not installing it" "$tmp/output"
test "$(cat "$tmp/trace")" = downloaded
test -z "$(find "$tmp/downloads" -mindepth 1 -print -quit)"
echo 'PASS: wrong checksum exits before extraction or installation, and cleans scratch files.'

# Positive control: same bytes, correct hash in the throwaway copy only.
fixture_hash="$(printf '%s\n' 'synthetic archive bytes' | sha256sum | cut -d' ' -f1)"
sed -E "s/^WASM_BINDGEN_SHA256=[a-fA-F0-9]{64}$/WASM_BINDGEN_SHA256=$fixture_hash/"   "$script" > "$tmp/fixture-ensure-tools.sh"
: > "$tmp/trace"
run "$tmp/fixture-ensure-tools.sh"
test "$(cat "$tmp/trace")" = "$(printf '%s\n' downloaded extracted installed)"
echo 'PASS: the correct fixture checksum reaches only the stubbed extract and install.'
