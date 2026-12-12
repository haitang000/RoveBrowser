#!/usr/bin/env bash
set -euo pipefail

packages=$1
linux_packages=$2
feed_script="$(dirname "$0")/publish-update-feed.sh"
version=$(jq -er '.version' package.json)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]
[[ "$GITHUB_SHA" =~ ^[0-9a-f]{40}$ && "$GITHUB_RUN_NUMBER" =~ ^[0-9]+$ && "$GITHUB_RUN_ATTEMPT" =~ ^[0-9]+$ ]]
build="$GITHUB_RUN_NUMBER.$GITHUB_RUN_ATTEMPT"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

setup="Rove-$version-canary.$build-windows-x64-setup.exe"
portable="Rove-$version-canary.$build-windows-x64.zip"
linux="Rove-$version-canary.$build-linux-x64.tar.gz"
test -s "$linux_packages/Rove-$version-linux-x64.tar.gz"
cp -- "$linux_packages/Rove-$version-linux-x64.tar.gz" "$tmp/$linux"
for suffix in -setup.exe .zip; do
  test -s "$packages/Rove-$version-windows-x64$suffix"
  cp -- "$packages/Rove-$version-windows-x64$suffix" "$tmp/Rove-$version-canary.$build-windows-x64$suffix"
done

previous_run=0
previous_attempt=0
if previous=$(gh release view canary --json isDraft,isPrerelease,body 2>"$tmp/gh-error"); then
  if [[ $(jq -r '.isPrerelease' <<<"$previous") != true ]]; then
    echo 'Canary must be a pre-release.' >&2
    exit 1
  fi
  manifest=$(jq -r '.body' <<<"$previous" | sed -n 's/^<!-- rove-canary: \(.*\) -->$/\1/p')
  if [[ -n "$manifest" ]]; then
    previous_run=$(jq -er '.run | numbers' <<<"$manifest")
    previous_attempt=$(jq -er '.attempt | numbers' <<<"$manifest")
  fi
else
  if ! grep -qx 'release not found' "$tmp/gh-error"; then
    cat "$tmp/gh-error" >&2
    exit 1
  fi
  gh release create canary --target "$GITHUB_SHA" --draft --prerelease --latest=false --title 'Rove Canary' --notes ''
fi
if (( previous_run > GITHUB_RUN_NUMBER || (previous_run == GITHUB_RUN_NUMBER && previous_attempt >= GITHUB_RUN_ATTEMPT) )); then
  echo 'This run has already been published or superseded.'
  unset RCLONE_CONFIG_CONTENT
  bash "$feed_script"
  exit 0
fi

gh release upload canary "$tmp/$setup" "$tmp/$portable" "$tmp/$linux" --clobber

# Verify all platform assets before advertising the new build to updaters.
assets=$(gh release view canary --json assets)
for file in "$setup" "$portable" "$linux"; do
  digest=$(sha256sum "$tmp/$file" | cut -d ' ' -f 1)
  jq -e --arg name "$file" --arg digest "sha256:$digest" \
    '.assets | any(.name == $name and .state == "uploaded" and .digest == $digest)' <<<"$assets" >/dev/null
done

publish_drive() {
  local source=$1 remote=$2 link
  if ! "$tmp/rclone" --config "$tmp/rclone.conf" copyto --checksum "$source" "$remote" ||
     ! link=$("$tmp/rclone" --config "$tmp/rclone.conf" link "$remote") ||
     [[ ! "$link" =~ ^https://drive\.google\.com/open\?id=[a-zA-Z0-9_-]+$ ]]; then
    echo '::warning::Could not publish a Google Drive link for a Canary package.' >&2
    return 1
  fi
  printf '%s' "$link"
}

setup_drive='' portable_drive=''
if [[ -n ${RCLONE_CONFIG_CONTENT:-} ]]; then
  (umask 077; printf '%s\n' "$RCLONE_CONFIG_CONTENT" > "$tmp/rclone.conf")
  unset RCLONE_CONFIG_CONTENT
  archive=rclone-v1.76.0-linux-amd64.zip
  if curl --fail --silent --show-error --location --retry 3 "https://downloads.rclone.org/v1.76.0/$archive" --output "$tmp/$archive" &&
     printf 'b00f00b3266c3764413afe599d3ec316f6f43b3e0ea8a0bc1d186d2133e46df7  %s\n' "$tmp/$archive" | sha256sum --check --status &&
     unzip -q -j "$tmp/$archive" '*/rclone' -d "$tmp"; then
    setup_drive=$(publish_drive "$tmp/$setup" 'gdrive:RoveBrowser/canary/Rove-Canary-windows-x64-setup.exe') || setup_drive=''
    portable_drive=$(publish_drive "$tmp/$portable" 'gdrive:RoveBrowser/canary/Rove-Canary-windows-x64.zip') || portable_drive=''
  else
    echo '::warning::Could not install rclone. GitHub downloads are available.'
  fi
else
  echo '::warning::RCLONE_CONFIG is unavailable. GitHub downloads are available.'
fi

manifest=$(jq -cn --arg commit "$GITHUB_SHA" --arg version "$version" \
  --argjson run "$GITHUB_RUN_NUMBER" --argjson attempt "$GITHUB_RUN_ATTEMPT" \
  --arg setupDrive "$setup_drive" --arg portableDrive "$portable_drive" \
  '{commit:$commit, version:$version, run:$run, attempt:$attempt, setupDrive:$setupDrive, portableDrive:$portableDrive}')
{
  printf 'Windows and Linux builds from the latest packaged push to main.\n\n'
  printf 'Build [%.8s](%s/%s/actions/runs/%s) · %s\n\n' "$GITHUB_SHA" "$GITHUB_SERVER_URL" "$GITHUB_REPOSITORY" "$GITHUB_RUN_ID" "$version"
  if [[ -n "$setup_drive" ]]; then printf '[Google Drive installer](%s)\n\n' "$setup_drive"; fi
  if [[ -n "$portable_drive" ]]; then printf '[Google Drive portable ZIP](%s)\n\n' "$portable_drive"; fi
  printf '<!-- rove-canary: %s -->\n' "$manifest"
} > "$tmp/notes"
gh release edit canary --draft=false --prerelease --latest=false --notes-file "$tmp/notes"
bash "$feed_script"

# Keep the previous GitHub build available for download requests already in flight.
jq -r '.assets[].name' <<<"$assets" | while IFS= read -r file; do
  if [[ "$file" =~ ^Rove-[0-9A-Za-z.-]+-canary\.[0-9]+\.[0-9]+-(windows-x64(-setup\.exe|\.zip)|linux-x64\.tar\.gz)$ &&
        "$file" != *"-canary.$build-"* &&
        "$file" != *"-canary.$previous_run.$previous_attempt-"* ]]; then
    gh release delete-asset canary "$file" --yes || echo '::warning::Could not remove an obsolete Canary asset.'
  fi
done
