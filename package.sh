#!/usr/bin/env bash
# Builds the plugin for this machine and packs dist/soulshop-<version>.soul.
set -euo pipefail
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' plugin.toml)
target=$(rustc -vV | sed -n 's/^host: //p')
cargo build --locked --release
case "$target" in
  *windows*) lib=soulshop.dll ;;
  *apple*) lib=libsoulshop.dylib ;;
  *) lib=libsoulshop.so ;;
esac
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/native/$target" dist
cp "target/release/$lib" "$out/native/$target/"
cp plugin.toml README.md CHANGELOG.md LICENSE "$out/"
file="$PWD/dist/soulshop-$version.soul"
rm -f "$file"
(cd "$out" && zip -X -q -r -9 "$file" .)
echo "$file"
