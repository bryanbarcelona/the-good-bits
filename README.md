# The Good Bits

Turns a folder of holiday clips and photos into a short montage cut to music,
then lets you fine-tune it on a timeline. It runs entirely on your computer.

## What it does

- Picks the best moment of each clip (sharpness, movement, exposure, loudness).
- Cuts on the beat of your own music, or of 1,700 stock tracks by Scott Buckley,
  Kevin MacLeod and Jason Shaw (CC BY 4.0), with the credit filled in for you.
- Eleven styles, each with its own colour look and transitions: clean, minimal,
  modern, happy, neon, dreamy, dark, vintage, cinematic, energetic, mono.
- Timeline: reorder, lengthen, swap clips, choose the moment, set transitions,
  split screens, undo and redo.
- Lists every file it could not use, and why.
- Portrait clips side by side, slow zoom on photos, shot lengths that follow the
  footage, an intro title with the trip's dates, and optional original sound.
- Optional place names from your clips' GPS positions, looked up offline
  ([GeoNames](https://www.geonames.org), CC BY 4.0).
- 16:9, 9:16 or 1:1, up to 4K, HDR footage converted to SDR.
- Uses the NVIDIA or Apple hardware encoder when present.

## Install

Download from the
[releases page](https://github.com/bryanbarcelona/the-good-bits/releases). All
packages include FFmpeg.

**Windows:** run the installer. It needs no administrator rights. It is not
code-signed, so Windows may warn before running it.

**Mac (Apple Silicon, macOS 12 or newer):** open the `.dmg` and drag the app to
Applications. It is not notarised by Apple, so macOS refuses the first start:
open System Settings, then Privacy & Security, and choose "Open Anyway". If it
still cannot run FFmpeg, run this in Terminal:

```sh
xattr -dr com.apple.quarantine "/Applications/The Good Bits.app"
```

To remove it, clear the files in the About window, then move the app to the
Trash. What remains is in `~/Library/Caches/io.github.bryanbarcelona.goodbits`
and `~/Library/Application Support/io.github.bryanbarcelona.goodbits`.

**Linux (x86_64):** download the `.AppImage`, make it executable
(`chmod +x`) and run it; if it does not start, install `libfuse2`. It needs the DejaVu fonts for titles, which most
distributions already have. To remove it, clear the files in the About window,
then delete the file. What remains is in
`~/.cache/io.github.bryanbarcelona.goodbits` and
`~/.local/share/io.github.bryanbarcelona.goodbits`.

This is an early release: expect rough edges.

## Command line

`goodbits` does the same without a window. It needs `ffmpeg` and `ffprobe` next
to it, on `PATH`, or in `GOODBITS_FFMPEG_DIR`.

```sh
goodbits make ~/Pictures/crete --theme happy --music song.mp3 --title "Crete"
goodbits themes
```

## Build

Rust 1.92 or newer, and Node (for the Tauri bundler).

```powershell
cargo test --workspace
cargo run -p the-good-bits-app
.\scripts\package.ps1 -FfmpegDir C:\path\to\ffmpeg-build
```

On a Mac, the package is built with:

```sh
bash scripts/fetch-ffmpeg-macos.sh
bash scripts/package-macos.sh
```

On Linux, with the Tauri build libraries and `xvfb` installed:

```sh
bash scripts/fetch-ffmpeg-linux.sh
bash scripts/package-linux.sh
```

The app needs FFmpeg 6 or newer with the `drawtext` and `zscale` filters. On
Windows with the GNU toolchain, build the app from PowerShell: the resource
compiler fails under Git Bash.

## Not there yet

- Music is downloaded on first use, so a new track needs an internet connection.
- HEIC photos are not read. Export them as JPEG.
- No face or smile detection.
- Developed on Windows. The Mac and Linux versions are built and tested
  automatically but have had little use on real computers.
- No Intel Mac or ARM Linux package.

MIT licence. The packages also carry FFmpeg, which is under the GPL; its
licence is installed with it.
