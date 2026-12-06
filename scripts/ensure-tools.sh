#!/usr/bin/env bash
# Installs the Rust build tools when they're missing (Cloudflare Workers Builds starts from a
# clean image). On a machine that already has them this does nothing.
set -euo pipefail

WASM_BINDGEN_VERSION=0.2.130   # must match the pinned wasm-bindgen in Cargo.toml
# SHA-256 of that release's x86_64 Linux tarball. The project publishes no checksums, so this was
# taken from the release download on Dec 4 2026; update it together with the version.
WASM_BINDGEN_SHA256=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f
WORKER_BUILD_VERSION=0.9.0

export PATH="$HOME/.cargo/bin:$PATH"

if ! command -v cargo >/dev/null 2>&1; then
  echo "==> installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
rustup target add wasm32-unknown-unknown >/dev/null

if ! wasm-bindgen --version 2>/dev/null | grep -q "$WASM_BINDGEN_VERSION"; then
  echo "==> installing wasm-bindgen-cli $WASM_BINDGEN_VERSION"
  tmp="$(mktemp -d)"
  url="https://github.com/rustwasm/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-x86_64-unknown-linux-musl.tar.gz"
  if [ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] \
     && curl --proto '=https' --tlsv1.2 -sSfL "$url" -o "$tmp/wb.tgz"; then
    if [ "$(sha256sum "$tmp/wb.tgz" | cut -d' ' -f1)" != "$WASM_BINDGEN_SHA256" ]; then
      rm -rf "$tmp"
      echo "wasm-bindgen download doesn't match its checksum; not installing it." >&2
      exit 1
    fi
    tar -xzf "$tmp/wb.tgz" -C "$tmp"
    install -m 755 "$tmp"/wasm-bindgen-*/wasm-bindgen "$HOME/.cargo/bin/wasm-bindgen"
  else
    # other platforms, or the release is unreachable: build it from crates.io, locked
    cargo install wasm-bindgen-cli --version "$WASM_BINDGEN_VERSION" --locked
  fi
  rm -rf "$tmp"
fi

if ! worker-build --version >/dev/null 2>&1; then
  echo "==> installing worker-build $WORKER_BUILD_VERSION"
  cargo install worker-build --version "$WORKER_BUILD_VERSION" --locked
fi
