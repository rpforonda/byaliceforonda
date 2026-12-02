#!/usr/bin/env bash
# Installs the Rust build tools when they're missing (Cloudflare Workers Builds starts from a
# clean image). On a machine that already has them this does nothing.
set -euo pipefail

WASM_BINDGEN_VERSION=0.2.130   # must match the pinned wasm-bindgen in Cargo.toml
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
  if curl -sSfL "$url" -o "$tmp/wb.tgz"; then
    tar -xzf "$tmp/wb.tgz" -C "$tmp"
    install -m 755 "$tmp"/wasm-bindgen-*/wasm-bindgen "$HOME/.cargo/bin/wasm-bindgen"
  else
    cargo install wasm-bindgen-cli --version "$WASM_BINDGEN_VERSION" --locked
  fi
fi

if ! worker-build --version >/dev/null 2>&1; then
  echo "==> installing worker-build $WORKER_BUILD_VERSION"
  cargo install worker-build --version "$WORKER_BUILD_VERSION" --locked
fi
