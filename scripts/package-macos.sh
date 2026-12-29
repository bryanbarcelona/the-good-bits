#!/usr/bin/env bash
# Builds the disk image for Apple Silicon, with FFmpeg included, and checks it.
# Run scripts/fetch-ffmpeg-macos.sh first.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
# The git tag is the version; before the first release it is 0.0.0.
tag="$(git -C "$root" tag --list 'v*' --sort=-v:refname | head -n 1)"
version="${tag#v}"
version="${version:-0.0.0}"

resources=""
for file in ffmpeg ffprobe LICENSE-FFmpeg.txt README-FFmpeg.txt; do
  resources="$resources${resources:+, }\"../../.tools/ffmpeg-macos/$file\": \"ffmpeg/$file\""
done
config="$root/.tools/bundle-macos.json"
printf '{ "version": "%s", "bundle": { "resources": { %s } } }\n' "$version" "$resources" >"$config"

cd "$root/app/src-tauri"
npx --yes '@tauri-apps/cli@2' build --config "$config"

app="$root/target/release/bundle/macos/The Good Bits.app"
codesign --verify --deep --strict "$app"
"$app/Contents/Resources/ffmpeg/ffmpeg" -hide_banner -version

# The window must at least open and stay open.
"$app/Contents/MacOS/The Good Bits" &
pid=$!
sleep 10
kill -0 "$pid" || { echo "the app stopped right after starting" >&2; exit 1; }
kill "$pid"

ls -lh "$root"/target/release/bundle/dmg/*.dmg
