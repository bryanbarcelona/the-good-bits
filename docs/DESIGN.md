# Design

## Parts

| Where           | Job |
|-----------------|-----|
| `src/media`     | Find files, read size, rotation, capture time, HDR; say why a file is skipped |
| `src/analyze`   | Score each quarter second of a clip |
| `src/library`   | Import on several threads, cache analysis |
| `src/music`     | Tempo and phase from spectral flux |
| `src/stock`     | Stock music catalog, download, attribution |
| `src/places`    | City names from GPS, offline |
| `src/plan`      | Automatic edit, the editable timeline, frame plan |
| `src/render`    | FFmpeg filter graphs, joining the pieces |
| `src/ffmpeg`    | The only module that starts FFmpeg |
| `src/main`      | `goodbits` command line |
| `app/src-tauri` | Commands the window calls |
| `app/ui`        | The window: plain HTML, CSS and JavaScript, no build step |

## Decisions

**Rust and Tauri.** One native engine, a web interface with its own title bar.

**Timeline in beats.** Shot lengths are whole beats, so any edit keeps every cut
on the music. Frames are derived from the running time, and the joined frame
count is checked against the plan.

**FFmpeg runs as a separate program and ships beside the app.** Linking it would
need its development libraries and put the app under FFmpeg's licence. The
installer pins one build; users can point the program at another.

**Installer: NSIS, per user.** No administrator rights. No portable archive.

**Shots are rendered separately**, then split into bodies and transitions and
joined without re-encoding, so memory stays flat for long montages.

**30 fps.** Every filter chain that resets timestamps must also set `fps`,
otherwise FFmpeg assumes 25 and drops frames.

**Command line and window are separate programs.** A windowed program has no
console handles to hand to the processes it starts.

**Stock music is fetched, not shipped.** Every catalog track is CC BY 4.0, but
not every composer allows the files to be handed on by themselves, so each is
downloaded from the composer's site on first use. The catalog holds metadata only
(`uv run scripts/update_catalog.py` rebuilds it). Exports get a `.credits.txt`,
a metadata comment and, by default, an on-screen credit on the last shot.

**Shot lengths follow the footage.** A clip stays on screen while it remains
nearly as good as its best moment (up to three times the style's pace), dull
clips get less, and clips under a second are left out. A length limit first cuts
long shots back to the pace, then drops the weakest.

**Preview parts are cached.** Each rendered piece is named after everything that
goes into it, so changing the music (cuts stay where they are) or one shot
re-renders only what changed. Exports are never cached. The window removes old
previews, parts and work folders at start-up.

**No hardware decoding when rendering.** Starting it costs more than it saves on
the short stretches each shot reads.

**Place names are looked up offline.** A list of cities is compiled in
(`uv run scripts/update_cities.py` rebuilds it), so no position ever leaves the
computer. The largest city within 30 km wins, which names a suburb after its
city.

## Versioning

The git tag is the version. Release with `uvx --from commitizen cz bump`, then
push the tag; CI attaches the installer to the release.
