#!/usr/bin/env bash
# Prints the path of Tailwind's standalone CLI, downloading it from Tailwind's GitHub release on
# first use and checking it against the SHA-256 written here every time. No npm needed.
# To update: change TAILWIND_VERSION and the checksums from that release's sha256sums.txt.
set -euo pipefail

TAILWIND_VERSION=4.3.5

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)  asset=tailwindcss-linux-x64;   sum=e47695cee3f0d90623a91f3939b08bdee610eb5ad99340adff9d4145b284d6cc ;;
  Linux-aarch64) asset=tailwindcss-linux-arm64; sum=ffcd0d21dbd7c605dc12743ff0c0b47debc963c86b399674084c1c8f2c96ecad ;;
  Darwin-arm64)  asset=tailwindcss-macos-arm64; sum=f3f4f5d1727e2b693b8f1c9a1492b5dd87008c86ea286bee1589cb458e6235fc ;;
  Darwin-x86_64) asset=tailwindcss-macos-x64;   sum=a63702686a3ed048b3135d84a73be49ea9d47f880c9b20e54b3ef60934ad8cdf ;;
  *) echo "No Tailwind build for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

dir="${XDG_CACHE_HOME:-$HOME/.cache}/tailwindcss"
bin="$dir/$asset-$TAILWIND_VERSION"
check() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

if [ ! -x "$bin" ] || [ "$(check "$bin")" != "$sum" ]; then
  mkdir -p "$dir"
  echo "==> downloading Tailwind $TAILWIND_VERSION ($asset)" >&2
  curl --proto '=https' --tlsv1.2 -sSfL -o "$bin.part" \
    "https://github.com/tailwindlabs/tailwindcss/releases/download/v$TAILWIND_VERSION/$asset"
  if [ "$(check "$bin.part")" != "$sum" ]; then
    rm -f "$bin.part"
    echo "Tailwind download doesn't match its checksum; not using it." >&2
    exit 1
  fi
  chmod +x "$bin.part"
  mv "$bin.part" "$bin"
fi
echo "$bin"
