#!/usr/bin/env bash
# Fetches the pinned FFmpeg build for Apple Silicon into .tools/ffmpeg-macos,
# with the licence that has to travel with it.
set -euo pipefail

version=9.1
base="https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_$version"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/.tools/ffmpeg-macos"
mkdir -p "$out"
cd "$out"

fetch() {
  curl --fail --location --silent --show-error --retry 3 -o "$1.zip" "$base/$1.zip"
  echo "$2  $1.zip" | shasum -a 256 -c -
  unzip -o -q "$1.zip"
  rm "$1.zip"
  chmod +x "$1"
}
fetch ffmpeg 1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1
fetch ffprobe 6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd

# The app needs these parts, and a "nonfree" build may not be passed on.
config="$(./ffmpeg -hide_banner -buildconf)"
for flag in gpl version3 libx264 libzimg libfreetype; do
  grep -q -- "--enable-$flag" <<<"$config" || { echo "FFmpeg lacks $flag" >&2; exit 1; }
done
if grep -q -- "--enable-nonfree" <<<"$config"; then
  echo "this FFmpeg build may not be redistributed" >&2
  exit 1
fi

curl --fail --location --silent --show-error --retry 3 -o LICENSE-FFmpeg.txt \
  "https://raw.githubusercontent.com/FFmpeg/FFmpeg/n$version/COPYING.GPLv3"
{
  echo "FFmpeg $version for macOS (arm64), built by Martin Riedl."
  echo "Binaries: $base/"
  echo "Build scripts: https://git.martin-riedl.de/ffmpeg/build-script"
  echo "FFmpeg source: https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
  echo
  ./ffmpeg -version
} >README-FFmpeg.txt
