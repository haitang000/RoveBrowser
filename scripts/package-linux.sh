#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
if [[ ! -s dist/index.html ]]; then
  printf '%s\n' 'dist/index.html is missing. Build the frontend with npm run build first.' >&2
  exit 1
fi

target=x86_64-unknown-linux-gnu
target_dir=${CARGO_TARGET_DIR:-native/target}
manifest=native/Cargo.toml
cargo build --locked --release --manifest-path "$manifest" --target "$target" --target-dir "$target_dir"
package_id=$(cargo pkgid --locked --manifest-path "$manifest")
version=${package_id##*[#@]}
bundle="Rove-$version-linux-x64"
archive="$bundle.tar.gz"

staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT
install -D -m 0755 -- "$target_dir/$target/release/rove" "$staging/$bundle/rove"
cp -- LICENSE README.md THIRD_PARTY_NOTICES.md "$staging/$bundle/"
printf 'rove-linux-x64-v1\n' > "$staging/$bundle/.rove-linux-portable"
cp -r -- docs licenses "$staging/$bundle/"
node scripts/collect-licenses.mjs --target "$target" --output "$staging/$bundle/licenses" --rust-only

(
  cd -- "$staging"
  tar -czf "$archive" -- "$bundle"
  sha256sum "$archive" > "$archive.sha256"
)
mkdir -p release
mv -- "$staging/$archive" "$staging/$archive.sha256" release/
printf '%s\n' "release/$archive" "release/$archive.sha256"
