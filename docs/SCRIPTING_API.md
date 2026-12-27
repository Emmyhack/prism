# Scripting API proposal

Python, JavaScript, and TypeScript SDKs are projections of one versioned schema.
They expose equivalent objects and errors while preserving language idioms. The
wire boundary uses JSON initially for debuggability; MessagePack may be added
only after profiling. Protocol DTOs convert to strongly typed Rust commands.

Every transaction carries API version, request ID, expected project revision,
label, dry-run intent, ordered operations, and capability context. Time values
are exact numerator/timescale pairs rather than floating-point seconds. Responses
carry either typed result or structured error
with stable code, message, optional field path, and diagnostics. Mutation batches
run in one command transaction. Dry-run returns planned affected IDs without
committing. Filesystem/network side effects are separate, explicitly authorized
operations and cannot be rolled back with project state.

JavaScript is provisionally a supervised `deno_core` worker with a custom module
loader and no ambient Deno/Node APIs. TypeScript compiles before execution using
a pinned compiler; remote imports are denied. Python is a supervised isolated
worker and SDK client; virtual environments are explicit and capability-scoped.
No runtime is described as fully sandboxed.

## Executable protocol example

The checked-in `examples/script-transaction-dry-run.json` fixture demonstrates
the version-1 transaction envelope. It can be submitted with:

```sh
cargo run -p prism-cli -- script-transaction \
  --project ./edit.prism \
  --request ./examples/script-transaction-dry-run.json
```

The `expectedRevision` must match the loaded project. Set `dryRun` to `false`
only after reviewing the validated operation; committed requests are persisted
through the same command engine used by the visual editor.

The initial Python SDK slice in `packages/prism-python-sdk` builds this envelope
with exact `RationalTime` values. It is a protocol authoring layer; execution,
permissions, and worker isolation remain Prism application responsibilities.

The JavaScript SDK slice in `packages/prism-js-sdk` exposes equivalent
`RationalTime`, `moveClip`, and `transaction` helpers as an ESM package. Both
SDKs intentionally emit the same protocol objects rather than maintaining
separate editing semantics.

The TypeScript module and declarations in `packages/prism-typescript-definitions` expose
the same operation and transaction types, including literal API-version and
operation discriminants for editor autocomplete and compiler diagnostics. Its
typed authoring helpers cover media import, sequence/track creation, clip insert,
track locking/reordering, visibility/mute state, move, trim, split, and delete
operations. The CLI TypeScript path accepts an explicit `tsc` executable, uses
fixed NodeNext/ES2022 compiler settings, and runs the compiled module through
the same bounded Node worker; the checked-in module remains a pure protocol
builder for editor tooling.

Recipe requests pass through the same Rust scripting boundary: manifest and
input validation produces an execution plan without starting a worker, and
declared parameter defaults are materialized into the plan for every language.
`run-recipe` authorizes the manifest, resolves a contained entry path, injects
the materialized values as `PRISM_RECIPE_INPUTS`, starts the declared language
worker, and routes its stdout transaction through the normal command engine.
Runtime startup, capability enforcement, and command execution remain separate
stages.
The Python, JavaScript, and TypeScript SDKs expose equivalent recipe-request
builders that emit the same `{ manifest, inputs }` envelope; they do not grant
permissions or bypass host validation.

Scripts never see storage. When the host grants `project.read`, it writes a
read-only project snapshot in protocol shape (`ProjectSnapshotDto`, version 1)
to a temporary file and passes its path as `PRISM_PROJECT_SNAPSHOT`: media
paths; each sequence's frame rate, canvas, duration and master gain; tracks
with their lock, visibility, mute, gain, pan and solo state; clips with exact
timing, speed, transform, fades and keyframes; markers; full titles in `addTitle`
shape; dissolves with their alignment; and link groups. IDs are the ones
operations accept, and the file is removed after the run. Applying a recipe's
transaction also requires `project.read`, because the host checks it against
the current revision.

Each SDK has a recipe module with the same helpers: read the inputs (decimals
stay exact), read the snapshot, the expected revision, exact rational time
(`Fraction` in Python, a `BigInt`-backed `Rational` in JavaScript and
TypeScript), fresh IDs, the configured `ffmpeg`/`ffprobe`, a media probe, and
`emit`, which prints one transaction and an optional export:
`packages/prism-python-sdk/src/prism/recipe.py`,
`packages/prism-js-sdk/src/recipe.js` and
`packages/prism-typescript-definitions/src/recipe.ts` (typed snapshot
interfaces). TypeScript recipes can run directly on Node 23.6 or later, which
strips types; they must use erasable TypeScript syntax and `.ts` import paths.

`setSequenceFrameRate` sets a sequence's exact frames per second (positive, at
most 1000) from scripts.

`setSequenceTimecode` sets whether a sequence counts in drop-frame timecode
(`{sequenceId, dropFrame}`); only 29.97 and 59.94 fps sequences can. Snapshot
sequences give `dropFrame: true` when they do (`docs/QUESTIONS.md`,
"Drop-frame timecode").

A recipe's answer may carry one `export` or an `exports` list (at most eight),
run in order after its transaction; every preset is validated before the
transaction applies. The SDK `emit` helpers write the list form. Each export is
`{sequenceId, output, preset}` with an optional `loudness` that normalises the
mix (`docs/QUESTIONS.md`, "Loudness in scripts"): `"web"` (-14 LUFS),
`"broadcast"` (-23 LUFS) or `{"lufs": -40 to -5, "truePeakDbtp": -12 to 0,
default -1}`; an unknown or out-of-range target is refused before the
transaction applies. `"loudnessReport": true` (it needs `loudness`) also writes
`<name>.loudness.txt` beside the output (`docs/QUESTIONS.md`, "Export loudness
report"); an existing report is refused before the transaction applies.
`"limiter": true` (it also needs `loudness`) lets a true-peak limiter turn
brief peaks down, up to 12 dB, so the mix reaches the target instead of the
ceiling holding it back (`docs/QUESTIONS.md`, "Limiter on export").
`"captions": {"burnIn": true, "file": "srt" | "vtt", "embed": true}` (each
optional) burns the shown caption tracks into the picture in the sequence's
caption style, writes a caption file per track beside the output, and/or
embeds each track as a subtitle stream (`docs/QUESTIONS.md`, "Captions on
scripted exports"); an unknown option or format is refused before the
transaction applies, and so is a caption file that already exists. Add
`"tracks": [0, 2]` to write and embed only those caption tracks, numbered from
0 as in the snapshot's `captionTracks` (`docs/QUESTIONS.md`, "Caption tracks on
export"); an empty list or a repeated track is refused before the transaction
applies, and a track the sequence does not have before the export renders.
`"format"` chooses what to write (`docs/QUESTIONS.md`, "Export formats"):
`"h264"` (the default), `"h265"`, `"av1"`, `"prores-4444xq"`,
`"prores-4444"`, `"prores-hq"`, `"prores"`, `"prores-lt"`,
`"prores-proxy"`, `"dnxhr-hqx"`, `"dnxhr-hq"`, `"dnxhr-sq"`, `"dnxhr-lb"`,
`"dnxhr-444"`, `"vp9"`, `"wav"` or `"mp3"`, as `export-sequence --format`
in `docs/CLI.md`; the output must end in the format's extension, and an
unknown format or a mismatched extension is refused before the transaction
applies. Python `EXPORT_FORMATS` and JavaScript/TypeScript `EXPORT_FORMATS`
map each format to its extension.
Python `export_request(sequence_id, output, preset, loudness=None,
loudness_report=False, limiter=False, captions=None, format=None)`, JavaScript
and TypeScript `exportRequest({sequenceId, output, preset, loudness,
loudnessReport, limiter, captions, format})` build and check one. The TypeScript
SDK's `reframe` helper copies a sequence to a new canvas with cover framing.

First-party recipes live in `recipes/`, each with a manifest, entry and short
README: `podcast-folder` (Python), `podcast-cleanup` (Python),
`youtube-starter` (JavaScript), `vertical-conversion` (TypeScript) and
`social-export-pack` (TypeScript). Each
runs on real media in an ignored integration test.
Worker hosts must call the authorization-aware planning path with an explicit
permission grant set; manifest declarations alone never grant access.
An authorized recipe may return `{ transaction, export }` instead of a bare
transaction. The host commits the transaction through the same command engine,
requires the manifest and review to grant `export.create`, then sends the named
sequence to the complete-sequence exporter. The first-party
`recipes/podcast-folder` Python recipe uses this boundary to turn an ordered,
trimmed folder of A/V clips, optional intro, and dissolve duration into a saved
project and MP4 in one `run-recipe` command.
The Rust host boundary also enforces serialized-payload and operation-count
limits, supports cancellation before mutation, and uses one dry-run/commit path
for all command execution. Versioned runtime-bundle manifests resolve only
contained Python, Node, and TypeScript compiler paths, allowing distributions
to package reviewed runtime components without ambient PATH discovery. This is
host supervision, not a claim of OS-level sandboxing.

The `run-python-script` and `run-javascript-script` CLI paths now supervise
explicit Python or Node executables,
injects the current project revision as `PRISM_PROJECT_REVISION`, bounds wall
clock and captured output, and parses the script's stdout as one transaction
envelope before invoking `ScriptWorker`. A non-zero exit, timeout, cancellation,
oversized stream, malformed JSON response, stale revision, or command validation
failure prevents project persistence. This is intentionally a trusted-process
boundary; OS-level sandboxing remains future work. The optional `--permissions` sidecar contains
`requested` and `granted` capability arrays; the host rejects missing grants
before spawning and derives `project.read`, `project.write`, and
`media.import` requirements again from the decoded transaction before mutation.
Timeline markers are exposed through shared `addMarker` and `deleteMarker` operations. Marker times use exact rational values, and the core validates labels, ordering, and unique IDs.

Captions are exposed through `addCaption` and `updateCaption` (`sequenceId`,
`caption`: `{id, start, duration, text}`, lines separated by `\n`),
`deleteCaption` (`sequenceId`, `captionId`) and `replaceCaptions`
(`sequenceId`, `captions`), which swaps every caption of a sequence in one
step (for example from a transcript). Captions on a sequence may not overlap;
text must not be empty. Each sequence in the project snapshot lists its
`captions` in time order. Python: `CaptionValue`, `AddCaption`,
`UpdateCaption`, `DeleteCaption`, `ReplaceCaptions`; JavaScript: `caption`,
`addCaption`, `updateCaption`, `deleteCaption`, `replaceCaptions`;
TypeScript: `CaptionValue` and the same builders.

Caption tracks (`docs/QUESTIONS.md`, "Caption track scripting") are
numbered from 0: `addCaptionTrack` (`sequenceId`, `name`; made active),
`selectCaptionTrack` and `deleteCaptionTrack` (`sequenceId`, `index`),
`renameCaptionTrack` (`sequenceId`, `index`, `name`),
`showCaptionTrackWith` (`sequenceId`, `index` or null),
`setCaptionTrackLanguage` (`sequenceId`, `index`, `language`: an ISO 639-2
code such as `"eng"`, or null; codes not on the ISO 639-2 list are refused;
`docs/QUESTIONS.md`, "Caption track languages" and "Caption language codes") and `replaceTrackCaptions` (`sequenceId`,
`index`, `captions`). The caption operations above edit the active track.
Snapshots add `captionTracks` (`{name, language, style, captions}`),
`activeCaptionTrack` and `captionTrackShownWith`.
Python: `AddCaptionTrack`, `SelectCaptionTrack`, `RenameCaptionTrack`,
`DeleteCaptionTrack`, `ShowCaptionTrackWith`, `SetCaptionTrackLanguage`,
`ReplaceTrackCaptions`; JavaScript and TypeScript: `addCaptionTrack`,
`selectCaptionTrack`, `renameCaptionTrack`, `deleteCaptionTrack`,
`showCaptionTrackWith`, `setCaptionTrackLanguage`, `replaceTrackCaptions`.

Caption styles (`docs/QUESTIONS.md`, "Caption style scripting"):
`setCaptionStyle` (`sequenceId`, `style` or null for the standard look)
and `setCaptionTrackStyle` (`sequenceId`, `index`, `style` or null to use
the sequence's). A style is `{size (0.02 to 0.12 of the picture height),
bold, italic, allCaps, fill, outline: {color, width (0.01 to 0.3 of the
text size)}, background, shadow, alignment ("left" | "center" | "right"),
placement ("bottom" | "middle" | "top"), font ("Inter" | "Montserrat" |
"Oswald" | "Merriweather" | "JetBrains Mono"; `docs/QUESTIONS.md`, "Caption
and title fonts")}`; settings left out take the Standard preset's value, null turns an outline, box or shadow off, and
unknown settings are refused. Snapshots add `captionStyle` per sequence and
`style` per caption track. A caption may carry its own `style` in
`addCaption`, `updateCaption` and the caption lists (`docs/QUESTIONS.md`,
"Caption styles for one caption"); null or left out uses its track's, so an
`updateCaption` without it clears the caption's own style. Snapshots list
each caption's `style` (null when it has none); the SDKs' caption values
take an optional style. Python: `CaptionStyle`, `CaptionOutline`,
`CAPTION_STYLE_PRESETS`, `SetCaptionStyle`, `SetCaptionTrackStyle`;
JavaScript: `captionStyleValue`, `CAPTION_STYLE_PRESETS`, `setCaptionStyle`,
`setCaptionTrackStyle`; TypeScript: `CaptionStyle`, `setCaptionStyle`,
`setCaptionTrackStyle`.

`setClipSource` (`sequenceId`, `trackId`, `clipId`, `mediaId`,
`sourceStart`) points a clip at other media and a new source start, keeping
its timing, speed, transform, keyframes, fades and links. Studio's Reverse
uses it with a reversed render it makes in the background; rendering is host
work, so scripts point clips at media they already have. Python:
`SetClipSource`; JavaScript and TypeScript: `setClipSource`.

Frame hold is exposed through `setClipHold` (`sequenceId`, `trackId`,
`clipId`, `hold`): a video clip on an unlocked track shows the frame at source
time `hold` for its whole length, and `hold: null` releases it. Splits,
duplicates and pastes keep the hold; each clip in the project snapshot reports
`hold` when it has one, and clipboard clips carry an optional `hold`. Python:
`SetClipHold`; JavaScript and TypeScript: `setClipHold`.

Multicam (`docs/QUESTIONS.md`, "Multicam (#508)") is exposed through four
operations:

- `createMulticamSource` (`id`, `name`, `angles`, optional `soundAngle`) adds
  a source of 2 to 9 angles. Each angle is `{"mediaId": M, "delay": T}`: at
  shared time `t`, file `M` shows its own time `t − T`, so the first camera to
  roll has delay zero. `soundAngle`, counted from 0, keeps the sound on one
  angle; without it the sound follows the picture.
- `removeMulticamSource` (`id`) removes a source no clip uses.
- `setMulticamSound` (`id`, `soundAngle` or null) changes where the sound
  comes from.
- `setClipAngle` (`sequenceId`, `trackId`, `clipId`, `multicamId`, `angle`)
  plays an angle, counted from 0, in a clip at the same moment.
  - The clip keeps its place and length. Its source start, hold and time
    remap move by the difference between the delays.
  - A clip of one of the source's files becomes a multicam clip.
  - Sound linked to a picture clip switches with it unless the source keeps
    its sound on one angle.
  - An angle that was not recording at the clip's start is refused.

Snapshots list `multicamSources`, a multicam clip reports its `angle`
(`{"multicamId", "angle"}`), and clipboard clips carry it. Syncing angles by
timecode or sound needs FFmpeg, so scripts give the delays themselves.
Python: `MulticamAngle`, `CreateMulticamSource`, `RemoveMulticamSource`,
`SetMulticamSound` and `SetClipAngle`. JavaScript: `multicamAngle`,
`createMulticamSource`, `removeMulticamSource`, `setMulticamSound` and
`setClipAngle`. TypeScript has the same functions except `multicamAngle`.

Time remapping is exposed through `setClipTimeRemap` (`sequenceId`,
`trackId`, `clipId`, `points`): each point is `{"time": T, "source": S}`, where
clip-local timeline time `T` plays source time `S` measured from the clip's
source start. A remap keeps the clip's length and footage, so the first point
is at zero and zero and the last at the clip's timeline length and source
duration; times increase, source times never go back, and between two points
the source plays at 10% to 1000% speed or holds a frame (equal source times).
A remap has 2 to 64 points, applies to video clips on unlocked tracks, and
cannot be combined with a frame hold. `points: null` removes it. An edit that
changes the clip's length or source range (trim, split, speed) removes the
remap, and undo restores it; duplicates and pastes keep it. Snapshot and
clipboard clips report an optional `timeRemap` list. Sequence export
renders remaps; a dissolve touching a remapped clip is refused
(`docs/QUESTIONS.md`, "Time remapping"). Python: `SetClipTimeRemap` with `TimeRemapPoint`; JavaScript:
`setClipTimeRemap` with `timeRemapPoint`; TypeScript: `setClipTimeRemap`.

Blend modes are exposed through `setClipBlendMode` (`sequenceId`, `trackId`,
`clipId`, `mode`): `mode` is `normal`, `multiply`, `screen`, `add` or
`overlay`, and applies to video clips on unlocked tracks. Splits, duplicates
and pastes keep it; snapshot and clipboard clips report `blendMode` when it is
not `normal`. Export and paused Program preview apply blend modes; playback preview does
not yet (`docs/FEATURE_STATUS.md`, "Blend modes"). Python: `SetClipBlendMode` and
`BLEND_MODES`; JavaScript: `setClipBlendMode` and `BLEND_MODES`; TypeScript:
`setClipBlendMode` and the `BlendMode` type.

Frame sampling (`docs/QUESTIONS.md`, "Smooth slow motion (#565)") is
exposed through `setClipFrameSampling` (`sequenceId`, `trackId`, `clipId`,
`sampling`): `sampling` is `nearest`, `blend` or `opticalFlow`, and applies
to video clips on unlocked tracks. It changes how a clip at a speed other
than 100% makes the frames between its source frames, in export and in
playback. Splits, duplicates and pastes keep it; snapshot and clipboard clips
report `frameSampling` when it is not `nearest`. Python:
`SetClipFrameSampling` and `FRAME_SAMPLINGS`; JavaScript:
`setClipFrameSampling` and `FRAME_SAMPLINGS`; TypeScript:
`setClipFrameSampling` and the `FrameSampling` type.

Maintain Audio Pitch (`docs/QUESTIONS.md`, "Maintain Audio Pitch (#572)") is
exposed through `setClipMaintainPitch` (`sequenceId`, `trackId`, `clipId`,
`maintain`). It applies to audio clips on unlocked tracks. `maintain` is
`true` (the default) to keep a re-timed clip's pitch, or `false` to let the
pitch follow the speed like tape, in export and in playback. A linked video
clip is not changed: set it on the audio clip. Splits, duplicates and pastes
keep it. Snapshot and clipboard clips report `maintainPitch: false` and leave
it out when pitch is kept. Python: `SetClipMaintainPitch`; JavaScript and
TypeScript: `setClipMaintainPitch`.

Audio clip types are exposed through `setClipAudioType` (`sequenceId`,
`trackId`, `clipId`, `audioType`): `audioType` is `dialogue`, `music`, `sfx`
or `ambience`, or `null` to clear it, and applies to audio clips on unlocked
tracks. Splits, duplicates and pastes keep it; snapshot and clipboard clips
report `audioType` when one is set. The type changes nothing in the mix by
itself; it tells the Sound panel which controls to offer (`docs/QUESTIONS.md`,
"Sound panel"). Python: `SetClipAudioType` and `AUDIO_TYPES`; JavaScript:
`setClipAudioType` and `AUDIO_TYPES`; TypeScript: `setClipAudioType` and the
`AudioType` type.

Audio clip effects are exposed through `setClipAudioEffects` (`sequenceId`,
`trackId`, `clipId`, `effects`), which replaces an audio clip's whole stack in
the order the effects apply; `[]` removes them. Each effect is
`{type, enabled, ...settings}` with `enabled` defaulting to true:
`highPass` (`cutoffHz` 20 to 1000), `equalizer` (`lowDb`, `midDb`, `highDb`,
-15 to 15, each default 0; shelf at 120 Hz, bell at 1 kHz, shelf at 8 kHz)
`compressor` (`thresholdDb` -60 to 0, `ratio` 1 to 20, `makeupDb` 0 to
24, default 0), `noiseReduction` (`reductionDb` 0 to 40, default 12;
`sensitivityDb` 0 to 20, default 6), `humRemoval` (`frequencyHz` 40 to
70, default 50; `harmonics` 1 to 8, rounded, default 4; `reductionDb` 0 to
60, default 30), `deEsser` (`frequencyHz` 3000 to 10000, default 6000;
`thresholdDb` -60 to 0, default -30; `reductionDb` 0 to 24, default 8),
`reverb` (`size` 0 to 1, default 0.5; `damping` 0 to 1, default 0.5; `mix`
0 to 100 %, default 20), `enhanceSpeech` (`amount` 0 to 100 %, default
70: less rumble, noise and room on a voice, and a speech tone) and `plugin`
(`plugin`: the id of an entry `setAudioPlugin` lists; `docs/QUESTIONS.md`,
"CLAP audio plugins"). `setAudioPlugin` (`id`, `path`, `pluginId`, optional
`name` and `params`, a list of `{id, value}` in the plugin's own ids and
units) lists or changes a plugin entry; each plugin effect needs an entry of
its own, set in the same transaction, and entries no effect uses are dropped.
Snapshots and clipboard payloads list `audioPlugins`. Python:
`AudioEffect("plugin", plugin=id)` and `SetAudioPlugin`; JavaScript:
`audioEffect("plugin", { plugin })` and `setAudioPlugin`; TypeScript:
`AudioPlugin` and `setAudioPlugin`. A clip carries at most 8; video clips, locked tracks and
out-of-range settings are refused. Snapshot clips report `audioEffects` and
clipboard clips carry an optional `audioEffects`. Python: `AudioEffect`,
`SetClipAudioEffects`; JavaScript: `audioEffect`, `setClipAudioEffects`;
TypeScript: `AudioEffect` and `setClipAudioEffects` (the reframe helper
keeps them).

Track inserts (`docs/QUESTIONS.md`, "Track inserts") are exposed through
`setTrackAudioEffects` (`sequenceId`, `trackId`, `effects`), which replaces
an audio track's insert stack with the same effect objects; they run on the
sum of the track's clips, after stereo width and polarity and before the
limiter, ducking, fader and pan. A track carries at most 5; video tracks and
out-of-range settings are refused, and locked tracks accept them like other
mix settings. Snapshot tracks report `audioEffects`. Python:
`SetTrackAudioEffects`; JavaScript: `setTrackAudioEffects`; TypeScript:
`setTrackAudioEffects` (the reframe helper keeps them).

Video effects are exposed through `setClipEffects` (`sequenceId`,
`trackId`, `clipId`, `effects`), which replaces a video clip's whole stack in
the order the effects apply; `[]` removes them. Each effect is
`{type, enabled, ...settings}` with `enabled` defaulting to true (false
bypasses it). A `mask` or `pathMask` may also set `limitsNext: true`
(`docs/QUESTIONS.md`, "Masks that limit an effect"): instead of cutting the
clip it limits the next effect below it that is not itself a limiting mask,
which then applies only inside the mask; limiting masks in a row combine.
Other effects refuse it. The effects: `basicColor` (`exposure` -4 to 4 stops; `contrast`,
`saturation`, `temperature`, `tint` -1 to 1; each defaults to 0),
`gaussianBlur` (`radius` 0 to 100 sequence-frame pixels), `sharpen`
(`amount` 0 to 3), `blackAndWhite`, `vignette` (`amount` 0 to 1),
`tone` (`highlights`, `shadows`, `whites`, `blacks`, each -1 to 1, default 0),
`antiFlicker` (`amount` 0 to 1, a vertical-only blur up to sigma 1 pixel),
`colourMatch` (`gain`, three values 0.25 to 4, default 1; `offset`, three
values -1 to 1, default 0; per-channel `out = gain × in + offset`),
`hslSecondary` (`keyHue` 0 to 360, `keySaturation` and `keyLightness` 0 to 1,
`range` 0.01 to 1 and `softness` 0 to 1 for the key, then `hue` -180 to 180,
`saturation` and `brightness` -1 to 1 for the correction; the key defaults
to a mid red with range 0.2 and softness 0.1, the correction to none),
`hueSaturation` (`reds`, `yellows`, `greens`, `cyans`, `blues`, `magentas`,
each `{hue, saturation, luminance}` with hue -180 to 180 and the others -1
to 1, each default 0; Python and JavaScript export `HUE_RANGES`),
`mask` (`centerX`, `centerY` 0 to 1, default 0.5; `width`, `height` 0 to 2
picture sizes, default 0.5; `roundness` 0 rectangle to 1 ellipse, default 1;
`feather` 0 to 1, default 0.1; `invert` 0 to 1, default 0; the clip shows
inside the shape and the tracks beneath outside it, or the reverse when
inverted),
`pathMask` (`points`: 3 to 16 points in order around a closed shape, each
`{x, y}` from -1 to 2 as fractions of the picture, with optional bezier
handles `inX`, `inY`, `outX`, `outY` from -2 to 2 as offsets from the point,
default 0 for a sharp corner, and an optional `feather` 0 to 0.5 picture,
default 0 and not sent back when 0, added to the mask's feather at that
point and blended along the edge to the next point's; `feather` 0 to 0.5 picture, default 0.02, a
soft edge inside the path; `expansion` -0.5 to 0.5 picture, default 0, grows
or shrinks the shape; `invert` 0 to 1, default 0; keyframes may name its
settings by index: 0 feather, 1 expansion, 2 invert, then six per point in
the order `x`, `y`, `inX`, `inY`, `outX`, `outY`, then each point's
`feather` in point order (for a path of `n` points, point `i`'s feather is
setting `3 + 6n + i`); optional `shapes` splits
the points, in order, into up to 4 closed shapes, each
`{points, mode}` with at least 3 points and `mode` `add`, `subtract` or
`intersect` for how it combines with the shapes before it, the first
`add`, together using every point; the feather and expansion apply to
each shape's edge and `invert` to the whole; left out, and not sent back,
for a mask of one shape),
`shapedVignette` (`amount`, `midpoint`, `roundness`, `feather`, each 0 to 1,
default 0.5; shown as Vignette, while `vignette` is shown as Lens Vignette),
`colorWheels` (`shadows`, `midtones`, `highlights`, each `{hue, amount}`
with `hue` 0 to 360 degrees from red through green at 120 and blue at 240,
and `amount` 0 to 1; each defaults to neutral) and `curves` (`master`,
`red`, `green`, `blue`, each five outputs 0 to 1 at inputs 0, 0.25, 0.5,
0.75 and 1; each defaults to straight) and `lut` (`lutId`, a LUT listed
with `addLut`, and `intensity` 0 to 1, default 1). `addLut` (`id`, `sourcePath`, a `.cube` or `.3dl` file)
lists a LUT and `relinkLut` (`id`, `sourcePath`) points it at another file;
a LUT no effect uses is dropped when the transaction commits, so add it in
the same transaction as the `setClipEffects` that uses it. Snapshots list
the project's `luts` (`id`, `sourcePath`) when there are any. Clipboard
payloads include the LUT references used by the copied clips. A clip
carries at most 16; audio clips, locked tracks and out-of-range settings are
refused. Splits, duplicates and pastes keep the stack; each clip in the
project snapshot reports `effects` when it has any, and clipboard clips carry
an optional `effects`. Python: `VideoEffect`, `SetClipEffects`, `AddLut`, `RelinkLut`,
`COLOR_WHEELS`, `CURVES`; JavaScript: `videoEffect`, `setClipEffects`,
`addLut`, `relinkLut`, `COLOR_WHEELS`, `CURVES`; TypeScript: `VideoEffect`,
`ColorWheel`, `ToneCurve`, `setClipEffects`, `addLut` and `relinkLut` (the reframe helper keeps each clip's effects).

The wider effect library (`docs/QUESTIONS.md`, "Effect library") adds these
`setClipEffects` types; every setting may be left out for its default:
`invert` (`amount` 0 to 1, default 1), `posterize` (`levels` 2 to 32,
default 6), `mosaic` (`size` 2 to 200 sequence pixels, default 20),
`directionalBlur` (`angle` 0 to 360 degrees, default 0; `length` 0 to 100
pixels, default 10), `tint` (`black` and `white`, three values 0 to 1 each,
default black and white; `amount` 0 to 1, default 1), `flip` (`horizontal`
and `vertical`, 0 or 1 in effect, default 1 and 0), `crop` (`left`, `top`,
`right`, `bottom`, 0 to 1 of the picture, default 0; cropped areas are
transparent), `findEdges`, `emboss`, `lensDistortion` (`curvature` -1 to 1,
default 0.2), `gamma` (`gamma` 0.1 to 10, default 1), `cornerPin`
(`corners`, eight values -1 to 2: top-left, top-right, bottom-left and
bottom-right x, y pairs as picture fractions, default the picture's own
corners), `vibrance` (`amount` -2 to 2, default 0.5) and
`chromaticAberration` (`amount` 0 to 50 pixels, default 5).

Three mask effects work on the clip's transparency and combine with the
masks above them in the stack (`docs/QUESTIONS.md`, "Masks, step 12"):
`refineEdge` (`choke` -20 to 20 sequence pixels, positive shrinking the
edge and negative spreading it, default 0; `soften` 0 to 30 pixels,
default 2; `contrast` 0 to 1, default 0), `lumaMask` (`low` and `high` 0 to
1 with `low` at most `high`, default 0.5 and 1; `softness` 0 to 1, default
0.1; `invert` 0 to 1, default 0) and `colourMask` (`keyHue`,
`keySaturation`, `keyLightness`, `range` and `softness` as `hslSecondary`'s
key, then `invert` 0 to 1, default 0).

`chromaKey` makes a green or blue screen transparent and combines with
masks the same way (`docs/QUESTIONS.md`, "Compositing (#505)"): `keyHue`
default 120, `keySaturation` default 0.6, `keyLightness` default 0.45,
`range` (similarity, 0.01 to 1) default 0.1 and `softness` 0 to 1 default
0.05, all matched on colour rather than brightness; `spill` 0 to 1, default
0.5, takes a green or blue key's colour out of what remains.

`stabilise` steadies a shaky clip (`docs/QUESTIONS.md`, "Stabilise"):
`smoothing` 0 to 1, default 0.5, is how much of the camera's movement is
smoothed away (1 spreads it over about two seconds), and `crop` 0 to 1,
default 1, zooms in just enough that the picture's edges never show (on
from 0.5). It moves the picture on top of Motion rather than filtering it,
so its place in the stack does not matter. Its source is analysed once;
Studio analyses in the background and saves the analysis with the project,
and an export analyses any stabilised source that has none, so a script can
add `stabilise` and export straight away. Snapshots do not carry analyses.

Clip markers live on source media at an exact source time, so they show on
every clip that uses that footage and survive splits, trims and speed
changes. `addClipMarker` takes `id`, `mediaId`, a non-negative `time` and a
non-empty `label`; the ID must be unused by every sequence and clip marker.
`renameClipMarker` (`markerId`, `label`) and `deleteClipMarker` (`markerId`)
change one. Each media entry in the project snapshot lists its `markers`
(`id`, `time`, `label`, `color`) in source-time order. Python: `AddClipMarker`,
`RenameClipMarker`, `DeleteClipMarker`; JavaScript and TypeScript:
`addClipMarker`, `renameClipMarker`, `deleteClipMarker`.

Marker colours are set with `setMarkerColor` (`markerId`, `color`), which
works for sequence and clip markers alike. `color` is one of `"amber"` (the
default), `"red"`, `"rose"`, `"violet"`, `"blue"`, `"cyan"`, `"green"` or
`"yellow"`; any other name is refused. Sequence and clip markers in project
snapshots report their `color`. Python: `SetMarkerColor` and
`MARKER_COLORS`; JavaScript: `setMarkerColor` and `MARKER_COLORS`;
TypeScript: `MarkerColor` and `setMarkerColor` (the reframe helper keeps
each marker's colour).

Use `setMarkerDuration` with `markerId` and an exact, non-negative
`duration` for either kind of marker. Set the duration to zero to restore
a point marker. Snapshots include `duration` for range markers, and the
TypeScript reframe helper preserves it. Use `SetMarkerDuration` in Python
and `setMarkerDuration` in JavaScript and TypeScript.

Use `setMarkerComment` with `markerId` and `comment` to update either kind
of marker. An empty string clears it. Comments accept up to 4096 UTF-8 bytes
and exclude NUL. Snapshots include nonempty comments, and reframe preserves
them on copied sequence markers. The Python builder is `SetMarkerComment`.

Timed text overlays are exposed through `addTitle`, `updateTitle`, and
`deleteTitle`. A title carries its stable ID, text, font family, positive pixel
size, `regular` or `bold` weight, horizontal alignment, normalized RGBA fill,
optional positive-width stroke, optional background, and exact rational start
and duration. SDK validation provides early feedback; the command engine remains
the authoritative validation and undo boundary.

`setTitleStyle` (`sequenceId`, `titleId`, `style`) styles a title's text
(`docs/QUESTIONS.md`, "Title text styles and layers"). Every style setting
may be left out for its default: `italic`, `allCaps` and `underline`
(booleans, default false), `tracking` (extra letter spacing, -0.2 to 1 em,
default 0), `leading` (line height multiple, 0.5 to 3, default 1), `offset`
(`[x, y]`, each -1 to 1 of the frame, default `[0, 0]`) and `shadow`
(`{color, distance, angle, softness}`: normalized RGBA, 0 to 200 output
pixels, 0 to 360 degrees clockwise from right, and 0 to 50 pixels, default
0), `shapes` (`docs/QUESTIONS.md`, "Shapes in titles"; at most 8, drawn
under the text, the first at the back) and `animation` (below; none when
left out). Each shape has `kind` (`rectangle`, `ellipse` or `line`),
`center` (`[x, y]`, each -0.5 to 1.5 of the frame from its top left), `size`
(`[width, height]`, each above 0 and up to 2 of the frame), `rotation` (-360
to 360 degrees clockwise, default 0), `cornerRadius` (0 to 0.5 of the
shorter side, rectangles only, default 0), a `fill` colour, a `stroke`
(`{color, width}`, width above 0 and up to 200 output pixels, drawn just
inside the edge) or both, and `opacity` (0 to 1, default 1, fading fill and
stroke together). A `line` runs across its box's width through the centre,
drawn with its stroke's colour and width, so it needs a stroke; its height
and fill are unused. The default style removes the stored one; deleting a
title removes its style. Python: `SetTitleStyle`, `TitleStyle`,
`TitleShadow`, `TitleShape`; JavaScript: `setTitleStyle`, `titleStyleValue`,
`titleShapeValue`; TypeScript: `setTitleStyle`, `TitleStyle`, `TitleShadow`,
`TitleShape`.

`setTitleAnimation` (`sequenceId`, `titleId`, `animation`) animates a title
and keeps the rest of its style (`docs/QUESTIONS.md`, "Animated titles and
credit rolls"); `setTitleStyle` replaces the animation with the rest. An
animation has an `entrance` and an `exit` (each optional) and a `motion`:
`still` (the default), `roll` (from just below the frame to just above it
over the whole title, as credits do) or `crawl` (from just past the right
edge to just past the left). A move has `kind` (`fade`, `slide`, `scale` or
`typewriter`), an `edge` (`left`, `right`, `top` or `bottom`) for a slide
only, a `unit` (`character` or `word`) for a typewriter only, a `duration`
(exact time above 0 and at most 60 seconds) and an `ease` (`linear`, the
default, `easeIn`, `easeOut` or `easeInOut`). A slide travels one frame
width or height; a scale grows from or shrinks to nothing about the text's
centre; a typewriter types the text on, or takes it back off from the end,
and leaves shapes and backgrounds in place. When the moves together outlast
the title, both shorten in proportion. A move with an edge or unit it does
not take, or without one it needs, is refused as `InvalidTitleAnimation`.
Preview and export draw each frame with the same renderer. Python:
`SetTitleAnimation`, `TitleAnimation`, `TitleMove`; JavaScript:
`setTitleAnimation`, `titleAnimationValue`, `titleMoveValue`; TypeScript:
`setTitleAnimation`, `TitleAnimation`, `TitleMove`.

Sequences are renamed with `renameSequence` (`sequenceId`, a non-empty
`name`) and removed with `deleteSequence` (`sequenceId`). Deleting removes the
sequence's tracks (locked ones too), clips, markers, titles, captions, frame
rate, frame size and master gain, and everything stored for its clips and
tracks; imported media stays. `duplicateSequence` (`sequenceId`, the copy's
`id`, a non-empty `name`) copies a sequence with everything stored for it:
frame rate, frame size, master gain, captions, markers (with colours, lengths
and comments), titles, transitions, tracks with their mix and sync-lock
settings, and clips with their keyframes, effects, fades, holds, time remaps,
blend modes, audio types and links. Media is shared. The copy's tracks, clips
and other parts get IDs derived from `id` (each original ID XOR `id`), so a
replay produces the same IDs; an `id` already used, or one whose derived IDs
are, is refused. All three are ordinary undoable transactions. The SDKs
provide `renameSequence`/`duplicateSequence`/`deleteSequence` (JavaScript,
TypeScript) and `RenameSequence`/`DuplicateSequence`/`DeleteSequence` (Python).

`nestSequence` (`id` for a new media asset, `sequenceId`) makes a sequence
usable as media, so `insertClip` and the other clip operations can place it
inside another sequence (`docs/QUESTIONS.md`, "Nested sequences"). Each
sequence has one nest; the asset's `sourcePath` is `prism-sequence:<id>` and
snapshots report its `nestedSequenceId`. An edit that would make a sequence
contain itself is refused, as are importing, relinking or proxying a nest, and
deleting a sequence while clips nest it. Sequence export renders nests (a clip
showing past the end of its nested sequence is refused); single-track and
still-frame export refuse them. SDKs: `nestSequence` (JavaScript, TypeScript) and `NestSequence`
(Python).

`addAdjustmentLayer` (`id` for a new media asset) adds an adjustment layer
(`docs/QUESTIONS.md`, "Adjustment layers"): media with no picture whose
clips, placed on video tracks with `insertClip` and the other clip
operations like any media and of any length, apply their effects and opacity
(keyframes included) to every video track beneath them during their span.
The asset's `sourcePath` is `prism-adjustment:<id>` and snapshots report
`adjustmentLayer: true`. Importing that path, relinking or proxying the
asset, placing it on an audio track, or a transition touching one of its
clips at export is refused. Sequence export and still-frame export render
adjustment layers; single-track export refuses them. SDKs:
`addAdjustmentLayer` (JavaScript, TypeScript) and `AddAdjustmentLayer`
(Python).

Sequence output geometry is exposed through `setSequenceCanvas`. Width and
height are positive integer pixels, persist with the project, and define the
coordinate space used by transforms, titles, preview, and export. Existing and
new sequences default to 1920x1080; alpha complete-sequence exports must match
the persisted canvas exactly.

Clip animation is exposed through `setClipKeyframe` and `deleteClipKeyframe`.
Keyframe time is exact and must fall within the clip’s half-open local timeline range.
The scalar properties are `positionX`, `positionY`, `scaleX`, `scaleY`,
`rotation`, `opacity`, and `audioGain`; visual properties are valid only on
video clips and audio gain only on audio clips. An audio or video effect setting is
`{"effect": {"index": E, "setting": S}}`: setting `S` of the clip's effect at
stack position `E`, settings in the order the effect lists them (Python
`effect_property(E, S)`, JavaScript and TypeScript `effectProperty(E, S)`).
Its value must be in the setting's range; keyframes on an effect are removed
when that effect is removed or another kind takes its position. Interpolation belongs to the
outgoing key and is one of `hold`, `linear`, `easeIn`, `easeOut`, or
`easeInOut`, or a custom ease `{"bezier": {"outX", "outY", "inX", "inY"}}`:
the curve leaves through (`outX`, `outY`) and arrives through (`inX`,
`inY`), each a fraction 0 to 1 of the segment's time and value change, kept
to thousandths (`docs/QUESTIONS.md`, "Keyframe graphs"; Python
`bezier_ease`, JavaScript and TypeScript `bezierEase`). Setting the same
property and time replaces that key atomically.
Deleting a missing key is rejected. Both operations use the command engine and
therefore participate in transaction validation, undo, redo, persistence, and
dry-run behavior.

Tracks are removed with `deleteTrack` (`sequenceId`, `trackId`): the track's
clips go with it, along with transitions that used them, their link
membership and the track's mix settings, in one step that undo restores.
Locked tracks are rejected. `moveClipToTrack` (`sequenceId`, `clipId`,
`fromTrackId`, `toTrackId`, `timelineStart`) moves one clip to another track of
the same kind at an exact start, keeping its ID, links, keyframes and fades;
transitions that joined it are removed. A move onto the other kind of track,
onto or off a locked track, or over another clip is rejected. Both are in the
Python, JavaScript and TypeScript SDKs (`DeleteTrack`/`deleteTrack`,
`MoveClipToTrack`/`moveClipToTrack`).

`setClipSpeed` (`sequenceId`, `trackId`, `clipId`, `speed`) plays a clip at an
exact speed from 1/10 to 10 (`{"value": 1, "timescale": 2}` is half speed).
The start and source range are kept, so the clip lasts `sourceDuration /
speed` on the timeline; linked partners change with it, keyframes and fades
scale so each stays on the same source frame, and a clip in the way, a locked
track or a speed outside the range is rejected. Sound keeps its pitch. Every
other edit works in timeline time and moves the source by the timeline change
times the speed. It is `SetClipSpeed`/`setClipSpeed` in the SDKs.

Linked clips are exposed through `linkClips` and `unlinkClips`. A link group
has a script-chosen `linkId` and two or more distinct `clipIds`, each on a
different track of the same sequence; a clip belongs to at most one group.
Groups persist with the project (storage schema v13; older projects migrate
with no links). Linking or unlinking a group with a member on a locked track is
rejected. `unlinkClips` dissolves the group and leaves its clips unchanged.
Both operations participate in transaction validation, undo, redo and dry runs.

Edits to a linked clip follow its group inside the command engine, so scripts
and Studio behave identically:

- `moveClip` moves every member by the same delta;
- `deleteClip` deletes every member, and `rippleDelete` ripple-deletes every
  member, each member closing the gap on its own track;
- `trimClip` applies the same edge trim to members whose start or end matched
  the edited edge before the trim; members with different edges are unchanged;
- `slipClip`, `slideEdit` and `rollEdit` affect only the named clip.

Every member is validated: an overlap or a locked track on any member rejects
the whole operation.

`splitClip` and `duplicateClip` on a linked clip also act on the group, and
the caller supplies every new identifier, because commands never invent IDs:

- `linkedIds` is a list of `{clipId, newClipId}` entries. For `splitClip` it
  names exactly the other members that strictly contain `timelinePosition`,
  each with the ID of its new right half. For `duplicateClip` it names every
  other member, each with the ID of its duplicate.
- `newLinkId` names the group the new clips form. A split keeps left halves
  and members wholly before the position in the original group, and puts right
  halves and members at or after it in the new group. Either side with fewer
  than two clips forms no group, and `newLinkId` must then be omitted.
  Duplicates are placed at the same offset as the named clip and always form a
  new group, so `duplicateClip` on a linked clip requires `newLinkId`.

A missing, extra or repeated member, or a missing or unexpected `newLinkId`,
rejects the operation with a linked-ID mismatch error. A new ID that is
already used, or a `newLinkId` that names an existing group, is rejected as
a duplicate ID. On an unlinked clip both fields must be omitted, so requests
written before they existed are unchanged.

Multiselection edits are exposed through `moveClips` and `deleteClips`. Each
takes `clips`, a non-empty list of distinct `{trackId, clipId}` pairs; linked
partners of every selected clip are added automatically. `moveClips` shifts the
whole selection by one exact `delta` on each clip's own track and validates the
final layout, so adjacent selected clips can move together even where moving
them one at a time would collide. Any overlap with an unselected clip, a
position before sequence start, or a locked track holding any affected clip
rejects the whole operation. `deleteClips` removes the selection and partners
with their keyframes and leaves gaps.

Track sync-lock is exposed through `setTrackSyncLock` (`syncLocked`: boolean),
and each track in the project snapshot reports `syncLocked`. Every track is
sync-locked unless turned off; the setting may change on a locked track. The
ripple rule below shifts the edited tracks plus every other unlocked,
sync-locked track, so a track with sync-lock off stays where it is when another
track's edit ripples.

Ripple trimming is exposed through `rippleTrim` with `edge` set to `start` or
`end` and an exact non-zero `delta`; a positive delta moves the edge later. A
start-edge trim keeps the clip's timeline start and trims or restores source at
its head; an end-edge trim shortens or extends its tail. Material starting at
or after the clip's original end on the clip's track, its linked partners'
tracks and **every other unlocked, sync-locked track**, plus sequence
markers and titles starting there, shifts by the change in the clip's duration.
Linked partners that share the edited edge are trimmed with it. Locked tracks
never shift. If the shift would overlap a clip that straddles the edit point,
move material before sequence start, or touch a locked member, the whole
operation is rejected.

Insert and overwrite edits are exposed through `insertEdit` and
`overwriteEdit`. Both take an exact `time` and `placements`, a non-empty list
of `{trackId, clipId, mediaId, sourceStart, sourceDuration}` entries on
distinct unlocked target tracks. All placements share one duration. `clipId`
is the new clip's ID, and an optional `linkId` links the placed clips as one
new group.

- `insertEdit` splits every clip that strictly contains `time` on the target
  tracks and every other unlocked, sync-locked track. `splitIds`
  (`[{clipId, newClipId}]`) must name exactly those clips, each with the ID of
  its right half. Everything starting at or after `time` on those tracks, plus
  markers and titles, then shifts later by the
  placement duration, and the new clips fill the gap. A link group with a
  split member keeps its ID for the material before `time`. The material after
  it forms a new group under the matching `splitLinkIds`
  (`[{linkId, newLinkId}]`) entry, which is required exactly when that side
  keeps two or more clips. Locked tracks are neither split nor shifted.
- `overwriteEdit` changes only the target tracks over
  [`time`, `time + duration`), without ripple. Clips there are shortened or
  removed. A clip that spans the whole range keeps its ID for the part before
  it, and its part after the range takes its `splitIds` entry. That trailing
  part is not linked. Keyframes in removed material are discarded, and a
  removed clip leaves its link group.

Lift and extract are exposed through `liftRange` and `extractRange`. Each
takes `trackIds`, a non-empty list of distinct unlocked target tracks, and an
exact range with `start` before `end`. `liftRange` removes the material in
[`start`, `end`) on the target tracks and leaves a gap. It splits, shortens and
removes clips exactly as overwrite does, so `splitIds` names each clip that
spans the whole range. `extractRange` lifts, then closes the gap under the
ripple rule: everything starting at or after `end` on the target tracks and
every other unlocked, sync-locked track, plus markers and titles, moves earlier
by the range duration. Markers and titles inside the range stay where they
are. If an untargeted sync-locked track
has material that the moved clips would then overlap, the extract is
rejected. Locked tracks never move.

Clipboard paste is exposed through `pasteClips`. Copy only reads the project,
so it is not a protocol operation: hosts call `prism_commands::copy_clips`,
which expands the selection with linked partners. It returns a version 1
payload that is never saved in the project. Hosts serialize it with
`ClipboardPayloadDto`, which carries each clip's `sourceId`, `trackOffset`
(relative to the topmost copied track), `trackKind`, `offset` (relative to the
earliest copied clip), source range, transform, keyframes and optional audio `fadeIn`/`fadeOut`
(omitted when zero), plus `links` among the copied clips. Cut is copy followed by `deleteClips` in the same
transaction.

`pasteClips` takes the `payload`, an exact `time` for the earliest clip, a
`baseTrackId` for track offset zero, and `mode` set to `insert` or
`overwrite`.

- **IDs:** `clipIds` and `linkIds` give every payload clip and link exactly one
  new ID.
- **Insert mode:** splits and ripples every unlocked track by the payload's
  extent (the end of its latest clip), as `insertEdit` does, with `splitIds`
  and `splitLinkIds`.
- **Overwrite mode:** clears [`time`, `time + extent`) on the target tracks,
  as `overwriteEdit` does, with `splitIds`.
- **Rejections:** each clip's target track must exist, be unlocked and match
  its `trackKind`. A different payload version, invalid contents, or
  keyframes that do not fit the clip or its track are rejected, and the paste
  changes nothing.

A missing or extra `splitIds` or `splitLinkIds` entry rejects with a linked-ID
mismatch. A reused ID rejects as a duplicate. An edit that would separate the
two clips of a transition is rejected. Nothing changes when an edit is
rejected.

Audio mix controls (Task 8) apply to audio tracks only; a video track is
rejected. Gains are linear amplitude factors from 0 to 4, and pan runs from -1
(left) to 1 (right).

- `setTrackGain`, `setTrackPan` and `setTrackSolo` change one audio track. Like
  `setTrackMuted`, they are mix settings and stay editable on locked tracks.
- `setTrackEffects` takes `sequenceId`, `trackId`, `stereoWidth` (0 to 2,
  with 1 neutral) and `invertPolarity` (boolean). Playback and export apply
  both before track gain and pan. Track snapshots include non-neutral values.
- `setTrackLimiter` takes `sequenceId`, `trackId` and `ceilingDb`
  (-40 to 0 dBFS, or null to bypass). The stereo-linked look-ahead peak limiter
  (5 ms look-ahead, linear attack, 100 ms linear release from full attenuation;
  sample peaks, not true peaks) runs before track gain and pan. Enabled tracks include `limiterDb` in snapshots.
- `setTrackDucking` takes `sequenceId`, `trackId`, `voice` (boolean,
  default false) and `ducking` (null, the default, or an object with
  `depthDb` 1 to 40, `thresholdDb` -70 to -10 dBFS and `fadeMs` 10 to 2000,
  each optional with defaults 12, -40 and 250). A track with `ducking` turns
  down while any unmuted voice track is speaking, measured before the voice
  faders; it starts falling `fadeMs` before speech, holds 250 ms after it
  and rises over `fadeMs`. A voice track cannot also duck, and is rejected.
  Snapshots include `voice: true` on voice tracks and `ducking` when set.
- `setClipFades` sets exact `fadeIn` and `fadeOut` lengths on an audio clip.
  Both must be non-negative and together fit inside the clip, and the clip's
  track must be unlocked. Later trims keep the stored fades.
- `setMasterGain` sets a sequence's master gain.

Fades follow clip edges. A split or a lift leaves the fade-in on the part that
keeps the clip's start and the fade-out on the part that keeps its end, and a
fade whose edge is cut away is dropped. Duplicate and paste copy fades.
Deleting a clip removes its fades. Neutral values (gain 1, pan 0, no solo, zero
fades, master gain 1) are not stored, and saved projects from before these
controls open with neutral values.

Studio exposes a typed scripting workspace model combining the script catalog,
permission decisions, and runtime-bundle status. Permission grants can only be
changed for capabilities the script requested. Its transaction debugger first
validates the complete atomic command batch, then exposes step and breakpoint
snapshots without mutating the project; committing remains an explicit separate
action.

Clip duplication is exposed through `duplicateClip`; it reuses the original
media/source range while requiring a new clip ID and exact destination time.
`rippleDelete` removes a clip (and its linked partners), and each of their
tracks shifts later clips left by the removed duration using checked
rational-time arithmetic. Every other unlocked, sync-locked track closes the
same range; if one of them has a clip inside it, the delete is rejected (turn
off that track's sync-lock or delete that clip too). `rippleDeleteClips` does
the same for a whole selection (`clips`, a non-empty list of
`{trackId, clipId}`) in one step, so the same range cut from two speakers'
tracks stays in sync. Markers and titles do not move.
`rippleDeleteGap` (`sequenceId`, `trackId`, `start`, `end`) closes an empty
range on a track: clips from `end` onward move back by its length there and on
every other unlocked, sync-locked track. It is rejected when the track is
locked, a clip overlaps the range, nothing follows it, or another sync-locked
track has a clip in it (`docs/QUESTIONS.md`, "Ripple deleting gaps").

Transitions use `addTransition` and `deleteTransition`. `dissolve`,
`dipToBlack`, `dipToWhite`, `dipToColor`, `wipe`, `push`, `slide`,
`irisRound`, `irisBox` and `clockWipe` join adjacent video clips
(`docs/QUESTIONS.md`, "Dip transitions", "Wipe, push and slide transitions"
and "Iris and clock wipes"); `constantPower`, `constantGain` and `exponentialFade`
crossfade adjacent audio clips. The command layer requires adjacent clips on
a track of the matching kind and a positive duration that fits both source
ranges.

`setTransitionStyle` (`sequenceId`, `transitionId`, `kind`, optional
`direction`, `softness` and `color`) changes a video transition to another
video kind in one undo step, keeping its duration and alignment. `direction`
(`left`, `right`, `up` or `down`; default `left`) applies to `wipe`, `push`
and `slide`; `softness` (a whole percentage from 0 to 50; default 0, a hard
edge) to `wipe`, `irisRound`, `irisBox` and `clockWipe`; and `color`
(`#rrggbb`; default black) to `dipToColor` only. Anything else is refused
with `InvalidTransitionStyle`. The snapshot reports each transition's
`kind`, and `direction`, `softness` and `color` (lower-case `#rrggbb`) where
they apply. The SDKs build it with
`SetTransitionStyle` (Python) and `setTransitionStyle` (JavaScript and
TypeScript).
