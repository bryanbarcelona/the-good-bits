#!/usr/bin/env bash
# Fetches the pinned FFmpeg build for 64-bit Linux into .tools/ffmpeg-linux,
# with the licence that has to travel with it.
set -euo pipefail

# The last build of a month is kept upstream for two years; others are pruned.
release="autobuild-2026-11-30-12-45"
name="ffmpeg-n9.1-7-gb19b76de55-linux64-gpl-9.1"
url="https://github.com/BtbN/FFmpeg-Builds/releases/download/$release/$name.tar.xz"
sha256=1baa4ab43583a6c9882e7c7e61ed3bf16f8f09254c9a4265d616c30fe1fdf173

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/.tools/ffmpeg-linux"
mkdir -p "$out"
cd "$out"

curl --fail --location --silent --show-error --retry 3 -o ffmpeg.tar.xz "$url"
echo "$sha256  ffmpeg.tar.xz" | sha256sum -c -
tar -xf ffmpeg.tar.xz --strip-components=1 "$name/bin/ffmpeg" "$name/bin/ffprobe" "$name/LICENSE.txt"
rm ffmpeg.tar.xz
mv bin/ffmpeg bin/ffprobe .
rmdir bin
mv LICENSE.txt LICENSE-FFmpeg.txt

# The app needs these parts, and a "nonfree" build may not be passed on.
config="$(./ffmpeg -hide_banner -buildconf)"
for flag in gpl version3 libx264 libzimg libfreetype; do
  grep -q -- "--enable-$flag" <<<"$config" || { echo "FFmpeg lacks $flag" >&2; exit 1; }
done
if grep -q -- "--enable-nonfree" <<<"$config"; then
  echo "this FFmpeg build may not be redistributed" >&2
  exit 1
fi

{
  echo "FFmpeg for Linux (x86_64), built by BtbN."
  echo "Binaries: $url"
  echo "Build scripts: https://github.com/BtbN/FFmpeg-Builds"
  echo "FFmpeg source: https://github.com/FFmpeg/FFmpeg (commit b19b76de55)"
  echo
  ./ffmpeg -version
} >README-FFmpeg.txt
