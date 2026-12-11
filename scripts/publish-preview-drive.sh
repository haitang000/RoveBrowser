#!/usr/bin/env bash
set -euo pipefail

config=$1 assets=$2 tag=$3
shift 3
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]
[[ $# == 2 ]]
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

links='{}'
for file; do
  [[ "$file" == "Rove-${tag#v}-windows-x64-setup.exe" || "$file" == "Rove-${tag#v}-windows-x64.zip" ]]
  digest="sha256:$(sha256sum -- "$assets/$file" | cut -d ' ' -f 1)"
  url=$(rclone --config "$config" link "gdrive:RoveBrowser/releases/$tag/$file")
  [[ "$url" =~ ^https://drive\.google\.com/open\?id=[a-zA-Z0-9_-]+$ ]]
  links=$(jq -c --arg file "$file" --arg digest "$digest" --arg url "$url" '. + {($file):{digest:$digest,url:$url}}' <<<"$links")
done

gh release view "$tag" --json body | jq -r '.body // ""' |
  sed '/^<!-- rove-preview-drive: .* -->\r*$/d' > "$tmp/notes"
printf '\n<!-- rove-preview-drive: %s -->\n' "$links" >> "$tmp/notes"
gh release edit "$tag" --notes-file "$tmp/notes"
