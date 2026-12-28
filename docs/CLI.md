# Prism command-line reference

This catalog documents the current headless commands. Every project mutation is
validated through the same command engine used by Studio and scripting. Run
`cargo run -p prism-cli -- --help` for the authoritative command-name list.

Exact times use `value/timescale`, such as `15/1` or `1001/30000`. Media and
export commands take explicit FFmpeg/FFprobe paths while production codec
packaging remains under review.

## Project and timeline commands

Create an empty validated project without overwriting an existing file:

```sh
cargo run -p prism-cli -- create-project \
  --project ./edit.prism --name "My edit"
```

Inspect real media and create the first video sequence through one validated
command transaction:

```sh
cargo run -p prism-cli -- create-video-sequence \
  --project ./edit.prism --media ./source.mp4 --sequence-name Main \
  --source-start 0/1 --duration 10/1 --ffprobe /path/to/ffprobe
```

Inspect a saved project to discover stable object IDs and exact clip timing:

```sh
cargo run -p prism-cli -- inspect --project ./edit.prism
```

Append another trimmed source range to an existing video track:

```sh
cargo run -p prism-cli -- add-video-clip \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --media ./source.mp4 \
  --source-start 10/1 --timeline-start 10/1 --duration 5/1 \
  --ffprobe /path/to/ffprobe
```

Move an existing video clip without changing its source range:

```sh
cargo run -p prism-cli -- move-video-clip \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 33333333-3333-4333-8333-333333333333 \
  --timeline-start 15/1
```

Trim and reposition an existing video clip:

```sh
cargo run -p prism-cli -- trim-video-clip \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 33333333-3333-4333-8333-333333333333 \
  --timeline-start 15/1 --source-start 2/1 --duration 5/1
```

Split an existing clip at an exact timeline position:

```sh
cargo run -p prism-cli -- split-video-clip \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 33333333-3333-4333-8333-333333333333 \
  --timeline-position 13/16
```

Delete an existing video clip by stable IDs:

```sh
cargo run -p prism-cli -- delete-video-clip \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 33333333-3333-4333-8333-333333333333
```

Validate a language-neutral script transaction without changing the project:

```sh
cargo run -p prism-cli -- script-transaction \
  --project ./edit.prism --request ./transaction.json
```

Set `dryRun` to `false` in the versioned JSON request to commit through the
same validated command engine.

See [the example transaction](../examples/script-transaction-dry-run.json) for
the complete wire shape used by future Python, JavaScript, and TypeScript SDKs.

Run a trusted Python authoring script through the supervised host. The script
must print one JSON transaction envelope to stdout; its mutations still pass
through the same protocol validation, revision checks, and command engine:

```sh
cargo run -p prism-cli -- run-python-script \
  --project ./edit.prism --script ./scripts/organize.py --python python3 \
  --permissions ./scripts/organize.permissions.json
```

The host injects `PRISM_PROJECT_REVISION`, bounds wall-clock execution and
stdout/stderr size, and terminates cancelled or timed-out workers. This is a
trusted-process boundary, not an OS-level sandbox; JavaScript and TypeScript
runtime adapters remain separate milestones.

JavaScript files can use the equivalent Node boundary and produce the same
transaction envelope:

```sh
cargo run -p prism-cli -- run-javascript-script \
  --project ./edit.prism --script ./scripts/organize.mjs --node node \
  --permissions ./scripts/organize.permissions.json
```

TypeScript uses an explicit compiler followed by the same Node worker. Compiler
output is isolated in a temporary directory and removed after execution:

```sh
cargo run -p prism-cli -- run-typescript-script \
  --project ./edit.prism --script ./scripts/organize.ts \
  --tsc /path/to/tsc --node node \
  --permissions ./scripts/organize.permissions.json
```

Execute a validated recipe entry relative to its manifest. The permission
review must match the manifest request, and materialized inputs are exposed to
the worker as `PRISM_RECIPE_INPUTS`:

```sh
cargo run -p prism-cli -- run-recipe \
  --project ./edit.prism --manifest ./recipes/organize/recipe.json \
  --inputs ./recipes/organize/inputs.json \
  --permissions ./recipes/organize/permissions.json \
  --python /path/to/python
```

JavaScript recipes use `--node`. TypeScript recipes use either `--node` alone
(Node 23.6 or later runs them directly by stripping types) or
`--tsc /path/to/tsc --node /path/to/node` to compile first. Recipes granted
`project.read` receive a read-only project snapshot through
`PRISM_PROJECT_SNAPSHOT`.
All recipe languages can instead use a reviewed runtime bundle:

```sh
cargo run -p prism-cli -- run-recipe \
  --project ./edit.prism --manifest ./recipes/organize/recipe.json \
  --inputs ./recipes/organize/inputs.json \
  --permissions ./recipes/organize/permissions.json \
  --runtime-bundle ./runtimes/runtime.json
```

Studio can inspect the combined scripting workspace and produce validated
breakpoint snapshots for a transaction without changing the project:

```sh
cargo run -p prism-studio -- \
  --script-workspace ./scripts ./scripts/permissions.json ./runtimes/runtime.json
cargo run -p prism-studio -- \
  --debug-transaction ./edit.prism ./transaction.json 1,3
```

The Studio binary launches the native professional editing workspace when
started without arguments. Headless inspection remains available through the
same binary for automation and diagnostics:

```sh
cargo run -p prism-studio
cargo run -p prism-studio -- --open-project ./edit.prism
cargo run -p prism-studio -- --project ./edit.prism
cargo run -p prism-studio -- --list-media ./edit.prism /usr/local/bin/ffprobe
```

`--list-media` probes every project source reference and returns deterministic
browser data including media kind, duration, offline state, and diagnostics.

Inspect the same typed command registry consumed by menus, tools, and shortcut
adapters with:

```sh
cargo run -p prism-studio -- --list-commands
```

Lock or unlock a track through the same validated command engine:

```sh
cargo run -p prism-cli -- set-track-locked \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --locked true
```

Track lock state is persisted in the project and prevents future timeline
mutations that target the locked track.

Reorder tracks by stable ID through the same command path:

```sh
cargo run -p prism-cli -- reorder-track \
  --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --index 0
```

Track visibility and mute state are also persisted through validated commands:

```sh
cargo run -p prism-cli -- set-track-visible --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 --visible false
cargo run -p prism-cli -- set-track-muted --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 --muted true
```

Add and remove exact-time sequence markers through the same command engine:

```sh
cargo run -p prism-cli -- add-marker --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --marker 33333333-3333-4333-8333-333333333333 \
  --time 3/2 --label "Beat"
cargo run -p prism-cli -- delete-marker --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --marker 33333333-3333-4333-8333-333333333333
```

Duplicate a video clip at an exact timeline position without altering source media:

```sh
cargo run -p prism-cli -- duplicate-video-clip --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 44444444-4444-4444-8444-444444444444 \
  --new-clip 55555555-5555-4555-8555-555555555555 \
  --timeline-start 12/1
```

Ripple-delete a clip and close the gap on its track:

```sh
cargo run -p prism-cli -- ripple-delete-video-clip --project ./edit.prism \
  --track 22222222-2222-4222-8222-222222222222 \
  --clip 44444444-4444-4444-8444-444444444444
```

Audio clips use the same exact-time command path and require an inspected audio
stream before the transaction is committed:

```sh
cargo run -p prism-cli -- add-audio-clip --project ./edit.prism \
  --track 77777777-7777-4777-8777-777777777777 \
  --media ./interview.wav --source-start 0/1 \
  --timeline-start 0/1 --duration 30/1 --ffprobe /path/to/ffprobe
```

Transitions are persisted as validated sequence objects. The CLI adds
exact-duration transitions between adjacent clips: `--kind dissolve`,
`dip_to_black`, `dip_to_white`, `dip_to_color`, `wipe`, `push`, `slide`,
`iris_round`, `iris_box` or `clock_wipe` for video (a wipe, push or slide
moves left, edges are hard and Dip to Colour dips through black; scripts
and Studio change these settings), and `constant_power`,
`constant_gain` or `exponential_fade` for audio crossfades:

```sh
cargo run -p prism-cli -- add-transition --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --transition 66666666-6666-4666-8666-666666666666 \
  --outgoing-clip 44444444-4444-4444-8444-444444444444 \
  --incoming-clip 55555555-5555-4555-8555-555555555555 \
  --duration 1/2 --kind dissolve
```

Remove a transition by its stable sequence and transition IDs:

```sh
cargo run -p prism-cli -- delete-transition --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --transition 66666666-6666-4666-8666-666666666666
```

Validate a recipe manifest and its inputs without starting a script worker:

```sh
cargo run -p prism-cli -- validate-recipe \
  --manifest ./recipe.json --inputs ./recipe-inputs.json
```

Recipe validation checks the declared language, capabilities, parameter types,
defaults, and numeric bounds before an execution plan can be created.

Generate a validated proxy through an explicitly selected FFmpeg executable. The
source is never modified and the destination must not already exist:

```sh
cargo run -p prism-cli -- generate-proxy \
  --source ./camera.mp4 --output ./cache/camera-proxy.mp4 \
  --width 1280 --height 720 --video-codec libx264 \
  --audio-codec aac --ffmpeg /path/to/ffmpeg
```

The command uses the same cancellable proxy generator and profile validation as
the media library; packaging, background scheduling, and automatic proxy
management remain separate milestones.

Create a no-clobber recovery backup of a saved project:

```sh
cargo run -p prism-cli -- backup-project \
  --project ./edit.prism --output ./backups/edit-revision-1.prism
```

Create the deterministic autosave for the current project revision:

```sh
cargo run -p prism-cli -- autosave-project --project ./edit.prism
```

List revision-scoped autosaves and recover a selected candidate into a new
project without replacing an existing destination:

```sh
cargo run -p prism-cli -- list-autosaves --project ./edit.prism
cargo run -p prism-cli -- recover-autosave \
  --source ./edit.prism.autosave.7 --output ./recovered.prism
```

The command emits deterministic, versioned JSON. Use the reported sequence and
track IDs with the export command:

The current CLI exports one video track from a validated saved project. IDs are
the stable UUIDs stored in the project. Encoder and probe paths are explicit
because the distributable codec configuration is not yet approved.

```sh
cargo run -p prism-cli -- export-track \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --track 22222222-2222-4222-8222-222222222222 \
  --output ./finish.mp4 \
  --width 1920 --height 1080 --fps 30000/1001 \
  --video-bitrate-kbps 8000 \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

The synchronized `export-video-audio` command accepts the same video bitrate
option plus `--audio-bitrate-kbps` for explicit AAC bitrate control.

Use a named single-track preset (`youtube-1080p` or `youtube-4k`) with an
optional bitrate override:

```sh
cargo run -p prism-cli -- export-preset-track \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --track 22222222-2222-4222-8222-222222222222 \
  --preset youtube-1080p --video-bitrate-kbps 8000 \
  --output ./finish.mp4 \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

Export a complete sequence (every visible video track and the full mix)
with a named preset, optionally normalised to a loudness target: `web`
(-14 LUFS), `broadcast` (-23 LUFS) or a number of LUFS from -40 to -5, with
`--true-peak` setting the ceiling (-12 to 0 dBTP, default -1):

```sh
cargo run -p prism-cli -- export-sequence \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --preset youtube-1080p --loudness -16 --true-peak -1.5 --limit --loudness-report \
  --output ./episode.mp4 \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

With `--loudness` it prints a second line, for example `Loudness: measured
-23.4 LUFS, true peak -6.1 dBTP, range 5.2 LU; gain +7.4 dB to -16.0 LUFS`,
noting when the true-peak ceiling held the gain back. `--limit` (it needs `--loudness`) lets a true-peak
limiter turn brief peaks down, up to 12 dB, so a peaky mix reaches the target
instead of the ceiling holding it back; the summary then notes `(peaks limited
by up to … dB)`. `--loudness-report`
(it needs `--loudness`) also writes `episode.loudness.txt` beside the video:
the target, the measured loudness, true peak and range, the gain and the
result. Like caption sidecars it never replaces a file; an existing report
stops the export before it starts.

Captions come with the export when asked (`docs/QUESTIONS.md`, "Captions on
scripted exports"): `--burn-captions` draws the active caption track, and any
track shown with it, into the picture in the sequence's caption style;
`--caption-file srt` or `--caption-file vtt` writes one caption file per track
beside the video (for example `episode.srt`, then `episode.Español.srt`), never
replacing one; and `--embed-captions` adds each track as a named subtitle
stream, the active one on by default. `--caption-tracks 0,2` limits the caption
files and subtitle streams to those tracks, numbered from 0 in the Captions
panel's order (`docs/QUESTIONS.md`, "Caption tracks on export"); a list that is
empty or names a track twice is refused, and so is a track the sequence does not
have, before the export renders.

`--format` chooses what to write (`docs/QUESTIONS.md`, "Export formats"):
`h264` (the default, H.264 and AAC in MP4), `h265` (H.265 and AAC in MP4),
`av1` (AV1 and AAC in MP4; `docs/QUESTIONS.md`, "AV1 and ProRes 4444 export
(#638)"), `prores-4444xq` or `prores-4444` (ProRes 4444 and 24-bit PCM in
MOV), `prores-hq`, `prores`, `prores-lt` or `prores-proxy` (ProRes 422 and
24-bit PCM in MOV), `dnxhr-hqx`, `dnxhr-hq`, `dnxhr-sq`, `dnxhr-lb` or `dnxhr-444`
(Avid DNxHR and 24-bit PCM in MOV; `docs/QUESTIONS.md`, "DNxHR export"),
`vp9` (VP9 and Opus in WebM), `wav` (the mix alone as 24-bit PCM) or
`mp3` (the mix alone at 320 kb/s). With `--format` the output must end in the
format's extension (`.mp4`, `.mov`, `.webm`, `.wav` or `.mp3`). Each encoder is
picked from what the configured FFmpeg offers (H.265: `libx265`, then
VideoToolbox; ProRes: `prores_ks`, then VideoToolbox; DNxHR: `dnxhd`); a format whose encoders
are all missing is refused before any work, naming them. `wav` and `mp3`
refuse `--burn-captions` and `--embed-captions` but write caption files, and a
sequence with nothing audible is refused.

```sh
cargo run -p prism-cli -- export-sequence \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --preset youtube-1080p --format prores-hq \
  --output ./episode.mov \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

Clips decode in software unless `PRISM_HWACCEL=auto` is set, which decodes
them with the platform's hardware decoder (VideoToolbox, D3D11VA or DXVA2,
VA-API or CUDA) when the FFmpeg lists it; codecs the hardware cannot decode
stay in software (`docs/QUESTIONS.md`, "Hardware decoding").

`--render-on-gpu` composites the picture on the graphics card, as Studio's
Export › Render on GPU does: FFmpeg still decodes and encodes, and the result
matches the standard export within 1/255. A sequence with an adjustment layer,
or a machine with no GPU, uses the standard export instead. It is off unless
given, so scripts keep their behaviour.

`--alpha` keeps transparency, with `--format prores-4444` or
`--format prores-4444xq` only (any other format is refused). Gaps,
letterbox bands and frames no clip covers come out clear, so the file can
be composited elsewhere. Transparency renders with FFmpeg, so
`--render-on-gpu` steps aside and the result says why (`docs/QUESTIONS.md`,
"Transparency in ProRes 4444 exports (#648)").

`--stems tracks` also writes one 24-bit 48 kHz WAV per audio track heard
in the master, and `--stems submixes` one per submix bus (plus `Master`
for tracks routed straight to the master), beside the output as
`<output name> <stem name>.wav`. Stems are taken before loudness
normalisation, and an existing stem file is refused before any work
(`docs/QUESTIONS.md`, "Audio stems (#674)"). With `--stems-in-file` the
stems go inside the export instead, as audio streams after the mix, in
the format's audio codec and titled with their names; WAV and MP3 hold one
mix, so they refuse it (`docs/QUESTIONS.md`, "Stems inside the export
(#676)").

To check a sequence's loudness without exporting it, `measure-loudness`
renders the same full mix, measures it and prints one line. With
`--loudness` (and optionally `--true-peak` and `--limit`, as above) it adds
the gain an export normalised to that target would apply:

```sh
cargo run -p prism-cli -- measure-loudness \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --loudness broadcast \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

```text
Loudness: -18.2 LUFS integrated, true peak -2.4 dBTP, range 6.1 LU
To reach -23.0 LUFS (ceiling -1.0 dBTP): gain -4.8 dB to -23.0 LUFS
```

A silent mix prints `Loudness: the mix is silent`. Nothing is written.

`export-track` emits H.264 High Profile video in an MP4 container. It does not
mix audio. The synchronized `export-video-audio` command below emits the same
H.264 video with one AAC audio track, preserving trims and explicit silence
gaps after duration validation. Multitrack mixing, effects, overwrite, and a
reviewed production codec bundle remain later milestones. Studio runs these
exports in a cancellable background job; the headless CLI runs synchronously.

For a synchronized single video track and audio track, use the combined CLI
command (both tracks must have the same validated timeline duration):

```sh
cargo run -p prism-cli -- export-video-audio \
  --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --video-track 22222222-2222-4222-8222-222222222222 \
  --audio-track 33333333-3333-4333-8333-333333333333 \
  --output ./finish-with-audio.mp4 \
  --width 1920 --height 1080 --fps 30000/1001 \
  --ffmpeg /path/to/ffmpeg --ffprobe /path/to/ffprobe
```

## Timeline interchange

Write a sequence for another editor, colourist or mixer. The output's
extension picks the format: `.otio` (OpenTimelineIO), `.fcpxml` (Final Cut
Pro XML 1.10), `.xml` (Final Cut Pro 7 XML, which Premiere Pro and DaVinci
Resolve import; `docs/QUESTIONS.md`, "Premiere and Resolve XML") or `.edl`
(CMX 3600, the first video track only). An existing
file is never replaced. What the format cannot carry is printed beneath, one
line each:

```sh
cargo run -p prism-cli -- export-timeline --project ./edit.prism \
  --sequence 11111111-1111-4111-8111-111111111111 \
  --output ./cut.fcpxml
```

Add an `.otio`, `.fcpxml` or `.xml` timeline to a project as a new sequence, in one
revision. Media already in the project is reused by path. Relative paths
resolve against the file's folder, and files that are not found are added
offline, to relink. The new sequence's ID is printed, then what was left out
or changed:

```sh
cargo run -p prism-cli -- import-timeline --project ./edit.prism \
  --input ./from-resolve.otio
```

## Prerequisites

Install Rust 1.94.1 with rustfmt and Clippy. Media development will additionally
require an approved FFmpeg build; its distribution configuration is not yet
locked because codec patent and license review remains open.

```sh
rustup toolchain install 1.94.1 --profile minimal --component rustfmt,clippy
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-targets
```

See the [feature status](FEATURE_STATUS.md) for current evidence and limitations,
and the [release checklist](RELEASE_CHECKLIST.md) for packaging requirements.
