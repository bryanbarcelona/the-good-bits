# Design

## Modules

| Module    | Job |
|-----------|-----|
| `media`   | Find files, read size, rotation, capture time, HDR |
| `analyze` | Score each quarter second of a clip |
| `music`   | Tempo and phase from spectral flux |
| `plan`    | Choose moments, group clips, place cuts on beats |
| `render`  | Build FFmpeg filter graphs and join the pieces |
| `ffmpeg`  | The only module that starts FFmpeg |
| `gui`     | The window (egui) |

## Decisions

**Rust.** One native program with nothing else to install besides FFmpeg.

**FFmpeg as a separate program, not linked in.** Linking needs FFmpeg's
development libraries and a much longer build, and ties the program's licence to
the FFmpeg build (GPL with x264). Running the executables keeps this project MIT
and lets users choose their build. The cost is two extra files to ship. A linked
version means replacing `ffmpeg.rs` and the filter-graph calls in `render.rs`.

**Shots are rendered separately.** Each is split into a body and transition
pieces, joined without re-encoding. Memory stays flat for long montages. Cut
points are computed from the running time, and the joined frame count is checked
against the plan, so cuts cannot drift off the beat unnoticed.

**Frame rate is fixed at 30 fps.** Every filter chain that resets timestamps must
also set `fps`, otherwise FFmpeg assumes 25 and drops frames.

## Versioning

The git tag is the version. Release with `uvx --from commitizen cz bump`, then
push the tag; CI attaches the binaries to the release.
