# Reelsmith

Turns a folder of holiday clips and photos into a short montage cut to music. It
runs entirely on your computer.

## What it does

- Picks the best moment of each clip (sharpness, movement, exposure, loudness).
- Cuts on the beat of a music track you choose.
- Nine themes: clean, minimal, modern, happy, dark, vintage, cinematic,
  energetic, mono.
- Shows portrait clips side by side in landscape videos (and stacks landscape
  clips in portrait videos).
- Slow zoom on photos, title card, optional original clip sound.
- Favourites, excluding, reordering and hand-picking the moment.
- 16:9, 9:16 or 1:1, up to 4K, HDR footage converted to SDR.
- Uses the NVIDIA hardware encoder when present.

## Requirements

FFmpeg 6 or newer (`ffmpeg` and `ffprobe`), built with the `drawtext` and
`zscale` filters. Put both next to the program, on `PATH`, or set
`REELSMITH_FFMPEG_DIR`.

## Use

Start the program without arguments to open the window: add a folder, pick a
style and a track, press **Quick preview**, then **Create video**.

From a terminal:

```sh
reelsmith make ~/Pictures/crete --theme happy --music song.mp3 --title "Crete" --duration 150
reelsmith themes
```

## Build

```sh
cargo build --release
cargo test
```

## Not there yet

- No music is included; bring your own track.
- HEIC photos are skipped. Export them as JPEG.
- No face or smile detection.
- Developed and tested on Windows. Linux and macOS are built by CI but have not
  been tried by hand.

Licensed under the MIT licence.
