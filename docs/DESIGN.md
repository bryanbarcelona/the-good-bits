# Design

## Parts

| Where           | Job |
|-----------------|-----|
| `src/media`     | Find files, read size, rotation, capture time, HDR; say why a file is skipped |
| `src/analyze`   | Score each quarter second of a clip |
| `src/library`   | Import on several threads, cache analysis |
| `src/music`     | Tempo and phase from spectral flux |
| `src/stock`     | Stock music catalog, download, attribution |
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

## Versioning

The git tag is the version. Release with `uvx --from commitizen cz bump`, then
push the tag; CI attaches the installer to the release.
