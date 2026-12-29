#!/usr/bin/env bash
# Builds the AppImage for 64-bit Linux, with FFmpeg included, and checks it.
# Run scripts/fetch-ffmpeg-linux.sh first. Needs xvfb for the check.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
# The git tag is the version; before the first release it is 0.0.0.
tag="$(git -C "$root" tag --list 'v*' --sort=-v:refname | head -n 1)"
version="${tag#v}"
version="${version:-0.0.0}"

resources=""
for file in ffmpeg ffprobe LICENSE-FFmpeg.txt README-FFmpeg.txt; do
  resources="$resources${resources:+, }\"../../.tools/ffmpeg-linux/$file\": \"ffmpeg/$file\""
done
config="$root/.tools/bundle-linux.json"
printf '{ "version": "%s", "bundle": { "resources": { %s } } }\n' "$version" "$resources" >"$config"

cd "$root/app/src-tauri"
# The packaging tools are AppImages themselves, and stripping breaks them on new systems.
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true npx --yes '@tauri-apps/cli@2' build --config "$config"

images=("$root"/target/release/bundle/appimage/*.AppImage)
image="${images[0]}"

# FFmpeg must be where the app looks for it, and still run after packaging.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
(cd "$work" && "$image" --appimage-extract >/dev/null)
"$work/squashfs-root/usr/lib/The Good Bits/ffmpeg/ffmpeg" -hide_banner -version

# The window must at least open and stay open: only the time limit may end it.
status=0
APPIMAGE_EXTRACT_AND_RUN=1 timeout 15 xvfb-run -a "$image" || status=$?
[ "$status" -eq 124 ] || { echo "the app stopped right after starting ($status)" >&2; exit 1; }

ls -lh "$image"
