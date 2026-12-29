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
need its development libraries and put the app under FFmpeg's licence. Each
package pins one build; users can point the program at another. The Mac and Linux
builds are checked for the parts the app needs and against "nonfree" code, and CI runs the
tests with them.

**Installer: NSIS, per user.** No administrator rights. No portable archive.

**Mac: a disk image for Apple Silicon only, ad-hoc signed.** The app is free, so
there is no paid Apple developer account and no notarisation: macOS warns on
first start and the person allows it once. Intel Macs are not built.

**Linux: an AppImage for x86_64.** One file that needs no installing. It is built
on the oldest runner for the sake of older distributions, and carries the media
framework the preview plays through.

**One window, two title bars.** Windows and Linux get the app's own window buttons; macOS
keeps its own, drawn over the app's title bar (`tauri.macos.conf.json`).

**Hardware encoders are tried, not assumed.** NVENC, then VideoToolbox on a Mac,
then x264. VideoToolbox is probed with the arguments a render uses.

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
Audionautix refuses playback from outside its own pages, so its tracks are
downloaded before they play; that refusal is respected rather than worked
around.

**Shot lengths follow the footage.** A clip stays on screen while it remains
nearly as good as its best moment, long clips get a little more, dull ones less,
and no automatic shot is shorter than 1.4 s unless its clip is. A silent clip
that never stops moving is taken for a time-lapse and shown for at least 6 s.
Clips under a second are left out. A length limit first cuts long shots back to
the style's pace and then drops the weakest. The video stops with the music
unless the person lets it run past.

**Place names are edited once.** Renaming or removing the caption that names a
place changes that place everywhere, including the second title line. The edit
is kept with the timeline, so undo covers it.

**Background layers add up.** A slow idle drift, the pointer and the bass of
whatever plays all act at once; none switches another off.

**Preview parts are cached.** Each rendered piece is named after everything that
goes into it, so changing the music (cuts stay where they are) or one shot
re-renders only what changed. Exports are never cached. The window removes old
previews and parts at start-up.

**Nothing rebuildable outlives the app.** A render holds a lock in its work
folder, so the next start removes a crashed render's folder at once without
touching one still in use. Uninstalling removes the caches and work folders;
settings and downloaded music go only when "delete app data" is ticked. Mac and
Linux run no uninstaller, so there the caches stay until cleared in the About
window; the README lists the folders.

**No hardware decoding when rendering.** Starting it costs more than it saves on
the short stretches each shot reads.

**Place names are looked up offline.** A list of cities is compiled in
(`uv run scripts/update_cities.py` rebuilds it), so no position ever leaves the
computer. The largest city within 30 km wins, which names a suburb after its
city.

## Versioning

The git tag is the version. Release with `uvx --from commitizen cz bump`, then
push the tag; CI attaches the Windows installer, the Mac disk image and the
Linux AppImage to the release.
