# Open questions

## Task 8 audio pipeline contract

Resolved 2026-11-30: the proposed contract below was approved as written, and
`cpal` was approved as the device-output dependency. It is now authoritative
for Task 8.

Which semantics should be authoritative for the Task 8 native audio pipeline?

Today export mixes audio inside an FFmpeg filtergraph (`volume` and `amix`,
centre pan only), Studio plays audio through an `FFplay` subprocess whose
reported position is the playback clock, and `prism-audio` holds offline mixing,
pan, fade and meter primitives that no device path uses. Tracks persist only
`muted`; there is no track gain, pan, solo or clip fade. The brief requires that
export uses the same mix as playback, so the mix must move out of the FFmpeg
graph into one Rust renderer shared by both paths.

Proposed contract:

1. **Format.** The mix runs at 48 kHz, interleaved stereo `f32`. Sources are
   resampled on decode; mono sources feed both channels equally.
2. **Decoded buffers.** Audio is decoded through the existing bounded `FFmpeg`
   subprocess path to raw 48 kHz stereo `f32le`, in chunks keyed by source
   fingerprint and output format and held in a bounded in-memory cache with
   prefetch ahead of the playhead, generation-based stale rejection and
   cooperative cancellation. No new decoder dependency; ADR-013's
   library decoder remains the later video path and does not block Task 8.
3. **One mix renderer** in `prism-audio`: `render(plan, start_sample, out)`
   fills any block of the timeline mix from decoded buffers. It is pure and
   deterministic, so playback and export produce bit-identical PCM for the
   same project and range. Signal order per clip: source samples, clip gain
   (the existing `AudioGain` keyframe automation, default 1, evaluated per
   sample by the existing curve rules), clip fade in/out; then per track: track gain, pan
   (the existing `StereoGainPan` law), mute/solo; then sum into the master bus,
   master gain. No limiter: overs are shown by the meters and clip at export
   encode only.
4. **Persisted controls** (schema migration; existing projects get neutral
   values): track `gain` (linear, 0 to 4, default 1), track `pan` (-1 to 1,
   default 0), track `solo` (default false), clip `fade_in` and `fade_out`
   (exact `RationalTime`, default zero, linear in amplitude, sum no longer than
   the clip), sequence `master_gain` (linear, default 1). Commands
   `SetTrackGain`, `SetTrackPan`, `SetTrackSolo`, `SetClipFades`,
   `SetMasterGain`, with protocol DTOs and Python/JavaScript/TypeScript
   builders. Video tracks ignore audio controls.
5. **Solo rule.** If any audio track is soloed, only soloed tracks are heard;
   mute always wins over solo.
6. **Export** feeds the rendered master mix to the encoder as raw PCM, replacing
   the `volume`/`amix` graph. Existing export audio gates (peak 0.184210 and
   -15.039 LUFS) must still pass, or any change must be explained in the PR.
7. **Realtime playback.** A dedicated output thread pulls fixed blocks from the
   renderer into the device callback through a bounded lock-free ring; the
   callback does no allocation, locking, I/O or logging (ADR-010). Control
   changes reach the renderer as project snapshots between blocks with a short
   gain ramp to avoid clicks. `FFplay` audio is removed from playback once this
   path passes its gates; subprocess video stays.
8. **Clock and A/V sync.** The audio master clock is samples handed to the
   device minus the device-reported output latency. Video presentation follows
   that clock (existing scheduler). Evidence: an exact test against a simulated
   device that consumes blocks at a fixed rate proves zero scheduling drift;
   an ignored real-device test logs drift and latency over ten minutes on this
   Mac. Speaker/display sync on approved hardware stays unqualified.
9. **Meters.** Per-track and master peak and RMS from the existing
   `StereoMeter`, published from the output thread through atomics about 30
   times a second and shown in Studio's mixer. Peaks hold for one second.
10. **Studio mixer UI.** Per-audio-track gain, pan, mute, solo and meter, a
    master fader and meter, and clip fade handles in the inspector. All edits go
    through the command engine.
11. **Done condition evidence.** (a) A real-media test plays three audio sources
    with video through the simulated device and checks sample-exact placement
    against the video frame clock. (b) The playback renderer's PCM for a whole
    sequence equals the export renderer's PCM exactly before encoding, and the
    decoded exported AAC matches it within 0.1 LU integrated loudness and 0.5 dB
    peak, with a null-test residual below -40 dBFS RMS after aligning the
    encoder delay.

**Dependency decision needed.** Realtime device output needs a cross-platform
audio I/O library. Proposed: `cpal` (Apache-2.0, CoreAudio/WASAPI/ALSA,
widely used). Alternatives: pipe the rendered mix into `FFplay` stdin (no new
dependency, but no reliable device latency or clock, so the A/V sync evidence in
item 8 would rest on `FFplay`'s reported position as today), or write native
per-platform adapters (macOS first; much larger).

Proposed order, one pull request each: persisted controls and commands with
SDKs; decoded-buffer cache; shared mix renderer; export on the renderer;
realtime output and clock; meters; Studio mixer UI; done-condition tests.

Implementation choices (2026-11-30), made where the contract left room:

- **Mono level.** Mono sources feed both channels at full level (FFmpeg's
  default upmix is 3 dB lower). Export loudness gates moved by +3 dB.
- **Fades after trims.** `setClipFades` requires the fades to fit; later trims
  keep them, and the renderer limits each fade to the clip's length.
- **Studio playback cache keys.** Studio's in-memory chunk cache keys sources by
  a SHA-256 of path, size and modification time instead of the full file, which
  would stall the UI on large media; a changed file gets a new key. Export keeps
  full content fingerprints.
- **No usable device.** Studio plays on a simulated device, silently, with a
  notice, so the clock and picture still work; tests always use it.
- **Offline media.** Plays as silence with a notice rather than blocking
  playback.
- **Meters.** Measured on the output thread as blocks are rendered, so they lead
  what is audible by at most the ring depth (about 85 ms), and refresh with the
  UI's poll timer.
- **Live edits.** Edits while playing send a new plan that crossfades over one
  1,024-frame block instead of restarting playback.
- **Single-track export.** The `export` CLI path renders its chosen audio track
  through the shared mix with the other audio tracks muted and solos cleared.
- **Device test.** The real-device drift test only runs with
  `PRISM_AUDIO_DEVICE_TEST=1`, so headless CI never opens audio hardware.

## Task 7 IDs for linked split and duplicate

Resolved 2026-11-30: option (a), explicit IDs. The user delegated the choice;
(a) needs no dependency change and keeps every created ID visible to the
caller before execution. Rules as implemented:

- `linkedIds` names exactly the affected other members: for split, those that
  strictly contain the split position; for duplicate, every other member.
- Split keeps left halves and members wholly before the position in the
  original group and forms a new group under `newLinkId` from right halves and
  members at or after it. A side with fewer than two clips forms no group, and
  `newLinkId` must then be omitted.
- Duplicate copies every member at the same offset into a new group, so
  `newLinkId` is required.
- Missing, extra or repeated entries reject with `LinkedIdsMismatch`; reused
  clip or link IDs reject with `DuplicateId`. Unlinked clips take neither
  field.

The same explicit-ID approach applies to later edits that create clips:
insert, overwrite, lift, extract and paste.

Original question:

How should split and duplicate assign identifiers to the other members of a
link group?

The approved Task 7 contract says split and duplicate of a linked clip apply to
the whole group, and duplicate creates a new group. `SplitClip` and
`DuplicateClip` each carry exactly one caller-chosen new clip ID, and duplicate
would also need a new link ID. Commands never invent identifiers today: scripts
choose every ID so transactions are deterministic, replayable and
dry-run-equivalent. Generating random IDs inside the engine would break that.

Options:

(a) **Explicit IDs (recommended).** Add an optional, backward-compatible
`linkedIds` list to `SplitClip` / `DuplicateClip` (and their protocol
operations) mapping each other member clip ID to its new clip ID, plus
`newLinkId` for duplicate. A linked split or duplicate without a complete
mapping is rejected with a clear error naming the missing members. Unlinked
clips need nothing new. Scripts and Studio already read link groups, so they
can supply the IDs.

(b) **Derived IDs.** Derive member IDs deterministically from the supplied ID
and each member ID (UUID v5). This keeps the command shape but enables a new
`uuid` crate feature (a dependency change under rule 7), and makes IDs
invisible to the caller until it reads the result.

Until this is decided, split and duplicate of a linked clip are rejected with
`LinkedEditNeedsIds` rather than silently affecting only one member. Move,
delete, ripple delete and shared-edge trims already follow the group.

## Task 7 editing semantics

Resolved 2026-11-30: the proposed contract below was approved as written. It is
now authoritative for Task 7.

Which semantics should be authoritative for the Task 7 editing operations?

The brief lists insert, overwrite, ripple trim, lift, extract, snapping rules,
linked A/V with persisted link and unlink, multiselection, track targeting and
clipboard, but does not define their scope. Today `InsertClip` only places a
clip into empty space, `RippleDelete` closes the gap on its own track only, and
Studio pairs audio with video by matching position heuristically
(`edit_aligned_av`) rather than by a persisted link. Each choice below changes
saved projects or script behavior, so none will be inferred.

Proposed contract:

1. **Track targeting** is a command parameter, not project state: every new
   operation takes an explicit ordered list of target track IDs. Studio keeps
   its target toggles as per-project view preferences. Locked tracks are never
   targeted and never shifted.
2. **Ripple scope.** Insert, extract and ripple trim shift material at or after
   the edit point on **every unlocked track** of the sequence, preserving sync.
   Sequence markers and titles starting at or after the edit point shift by the
   same amount. If a shift would make an untargeted unlocked track overlap, or
   would cut through a transition, the whole transaction is rejected. Existing
   `RippleDelete` keeps its single-track behavior for compatibility.
3. **Insert edit** (`InsertEdit`): places source ranges on the target tracks at
   one time, splitting any clip that straddles that time on every unlocked
   track, then ripples as above.
4. **Overwrite edit** (`OverwriteEdit`): places source ranges on the target
   tracks over [time, time + duration), trimming, splitting or removing
   whatever lies underneath on those tracks only. No ripple.
5. **Lift** (`LiftRange`): removes material in [in, out) on the target tracks,
   splitting straddling clips, and leaves a gap.
6. **Extract** (`ExtractRange`): lift, then close the gap with the ripple rule.
7. **Ripple trim** (`RippleTrim`): moves one clip edge by an exact delta and
   ripples later material by the same delta under the ripple rule.
8. **Linked A/V.** A persisted link group (`LinkId`, two or more clips on
   distinct tracks of one sequence) with `LinkClips` / `UnlinkClips` commands
   and a schema migration (existing projects have no links). Move, delete,
   ripple delete, split and duplicate of a linked clip apply to the whole group
   inside the engine, so scripts get the same behavior as Studio. Duplicating
   creates a new group. Trims follow only for linked clips that share the
   edited edge position. Slip, slide and roll do not follow. Deleting one
   member of a group of two dissolves the group.
9. **Multiselection** is Studio state (a set of clip IDs). Engine support is a
   group command (`MoveClips`, `DeleteClips`) validated against the final state,
   because sequential single-clip moves can collide transiently.
10. **Clipboard.** Copy produces a versioned, protocol-serializable payload:
    clips with offsets relative to the earliest copied clip and track indices
    relative to the topmost copied track, plus transforms, keyframes and links
    among copied clips. Cut is copy plus lift in one transaction. `PasteClips`
    takes the payload, a time, a base target track and mode `insert` or
    `overwrite`, assigns fresh IDs and is atomic. The clipboard is never saved
    in the project.
11. **Snapping** is presentation only: a pure function in `prism-timeline`
    snapping a candidate time to the playhead, clip edges on all tracks,
    markers, title edges and sequence start within a pixel tolerance converted
    to exact time. Ties go to the nearest target, then the earlier one. Scripts
    always pass exact times.
12. **Undo** stays snapshot-based. The Medium benchmark (see
    `docs/PERFORMANCE_BASELINES.md`) shows p95 0.025 ms per edit and about
    1.4 MiB for 50 snapshots, so the replacement condition is not met.
13. **Medium benchmark** for the done condition is structural: synthetic media
    paths with the section 8 shape, as in
    `crates/prism-persistence/tests/medium_benchmark.rs`. Task 0 rejected
    synthetic media for *playback* evidence; editing, save and undo do not
    depend on decoded content.

Proposed implementation order, one pull request each, following the feature
checklist: linked A/V; group move/delete; insert and overwrite; lift and
extract; ripple trim; clipboard; snapping; Studio targeting, multiselection and
clipboard wiring; Medium whole-session test.

## Task 6 title rendering semantics

Resolved 2026-11-29: the proposed minimal alpha contract below was approved. It
is now the authoritative layout contract for Task 6 titles.

What layout and font-resolution contract should be authoritative for persisted
titles and shared preview/export rendering?

The current title domain has text, font family, pixel size, regular/bold weight,
left/center/right alignment, fill, optional stroke and background, plus exact
start and duration. It does not define several appearance-critical semantics:

- the title box position, width, height, margins, or vertical alignment;
- whether horizontal alignment is relative to the full frame, a title-safe area,
  or a content-sized text box;
- multiline wrapping, explicit newline handling, line spacing, and overflow;
- whether the optional background covers the glyph bounds, line box, title box,
  or full frame, and what padding it uses;
- how a persisted font-family name resolves to a concrete font file on each
  platform, what happens when it is unavailable, and how regular/bold faces are
  selected; and
- whether font size and stroke width scale with output resolution or remain
  literal output pixels.

These choices must be fixed before preview/export rendering. FFmpeg `drawtext`
font discovery and native UI font discovery can otherwise select different files,
and platform fallback can make golden frames nondeterministic.

A proposed minimal alpha contract for approval is: one sequence-level title box
covering the title-safe rectangle (5% inset on every output edge); bottom vertical
alignment; left/center/right alignment within that box; explicit newlines with no
automatic wrapping; background covering the text line bounds with padding equal
to 0.25 times the font size; font size and stroke width in output pixels; and an
explicit resolved font-file path stored or embedded at project creation, with a
packaged OFL-licensed fallback used when the requested family cannot be resolved.
Preview and export would consume the same resolved layout/filter description.

## Task 6 title rasterizer dependency

Resolved 2026-11-29: approved. `prism-render` may use `ab_glyph` 0.2.32
and Prism may package the Inter regular/bold fallback faces with their OFL-1.1
license.

May `prism-render` add `ab_glyph` 0.2.32 as a direct dependency and may Prism
package static regular and bold Inter 4.1 font files under the SIL Open Font
License 1.1 as its deterministic fallback?

The approved title contract requires real font metrics, regular/bold face
selection, glyph rasterization, strokes, explicit multiline layout and identical
pixels in preview and export. Prism currently exposes no text rasterizer. The
local FFmpeg 9.0.2 build has neither `drawtext` nor `subtitles`/`ass`, so an
FFmpeg filter implementation is not portable even across the current supported
development environment. `ab_glyph` 0.2.32 is already present in `Cargo.lock` as
a transitive dependency, but declaring it in `prism-render` still changes the
dependency graph owned by that crate and therefore needs approval under operating
rule 7. The two font assets are also necessary to avoid platform font discovery
and nondeterministic fallback. No manifest or font asset will be changed until
this is approved.

## Task 6 sequence canvas for title preview

Resolved 2026-11-29: the proposed persisted 1920x1080 canvas and exact-match
alpha export rule were approved.

Should Task 6 add persisted sequence canvas width and height, with an explicit
migration default, so output-pixel title layout has one authoritative coordinate
space in both preview and export?

The approved title contract defines font size, stroke width, safe-area inset and
background padding in output pixels. Export has a width and height in
`SequenceMp4ExportRequest`, but `Sequence` persists only frame rate and has no
canvas dimensions. Studio still-frame preview uses decoded source dimensions,
while continuous playback scales each source to at most 960x540. Therefore a
48-pixel title cannot be layout-equivalent in Studio and a 1920x1080 export
without either a persisted sequence canvas or an undocumented scaling rule.

The proposed contract is: persist positive canvas width and height on every
sequence; migrate existing projects to 1920x1080; create new sequences at
1920x1080; render preview in that coordinate space and scale the completed frame
to the viewer; require export requests either to match the sequence canvas or to
use an explicit scale-to-output rule. For the current alpha, the simplest rule is
to require an exact canvas match and return a useful validation error otherwise.
This is a schema and protocol change and will not be inferred without approval.

## Task 6 clip-transform semantics

Resolved 2026-11-27: the proposed model below was approved. It is now the
authoritative compatibility contract for Task 6 transforms.

Which coordinate and evaluation model should be authoritative for persisted clip
transforms and shared preview/export rendering?

Task 6 requires position, scale, rotation, anchor point, opacity and crop, but the
brief and current architecture do not define the following compatibility-critical
semantics:

- whether position and anchor use output pixels, source pixels or normalized
  coordinates, and where their origins lie;
- whether scale is uniform or two-axis, whether `1` or `100` is identity, and
  whether aspect ratio is locked by default;
- whether positive rotation is clockwise or counterclockwise and which coordinate
  system it uses;
- whether crop values use pixels, percentages or normalized edges, and whether crop
  occurs before or after anchor/scale/rotation;
- the complete transform order and sampling/border policy; and
- whether an untouched clip defaults to fit, fill or source-size presentation when
  source and sequence dimensions differ.

These choices must be fixed before adding the domain object or schema migration:
changing them later would silently alter saved projects and could make preview and
export disagree. A proposed default for approval is output-pixel position with a
top-left origin; normalized source-space anchor and crop edges; two-axis scale with
`1.0` identity and aspect lock in the UI only; clockwise degrees; crop, anchor,
scale, rotation, then position; transparent borders with bilinear sampling; and the
existing fit-with-letterbox behavior for untouched clips.

## GitHub Actions billing lock

Can the repository owner clear the GitHub Actions billing lock so the Linux,
Windows and macOS CI matrix can run?

Task 1 PR #2 received no CI execution: GitHub attached the exact annotation
`The job was not started because your account is locked due to a billing issue.`
The jobs contain zero steps and no logs. The required format, Clippy, full
workspace test and ignored real-media gates passed locally on the documented
macOS environment, but cross-platform CI could not run for this external reason.

Task 3 PR #4 repeated the billing lock for Ubuntu and Windows. Its macOS job
also did not start and reported the exact independent annotation
`The configuration 'macos-14-arm64-us-default' is not supported`. Can the
repository owner select a supported macOS runner configuration while clearing
the billing lock? The Task 3 format, warnings-denied Clippy, full workspace,
SDK, and all ignored real-media gates passed locally.

## Task 6 reusable keyframe contract

Resolved 2026-11-29: approved. The proposed clip-local scalar-property model,
easing equations, endpoint behavior, static fallback, and internal
`prism-project` → `prism-effects` dependency are authoritative.

Which persisted property shape and easing equations should be authoritative for
Task 6 keyframes, and may `prism-project` add the existing internal
`prism-effects` crate as a dependency?

The brief requires keyframes with `property, time, value` and Hold, Linear,
Ease In, Ease Out and Ease In Out interpolation. It names position and scale as
properties, while the approved transform model stores independent X/Y scalar
components. Persisting one vector keyframe versus two scalar component curves is
a compatibility decision: it changes whether one axis can be animated without
creating a key on the other axis. The exact easing functions are likewise not
defined; quadratic easing and cubic smoothstep produce visibly different output
from the same saved project.

The proposed contract is:

- keyframe time is clip-local exact rational time in the half-open range
  `[0, clip.source_duration)`, so moving a clip preserves its animation;
- persisted scalar properties are `positionX`, `positionY`, `scaleX`, `scaleY`,
  `rotation`, `opacity`, and `audioGain`; the UI may present paired position and
  scale controls while the command/protocol remain explicit;
- interpolation belongs to the outgoing keyframe and evaluates Hold as `0`,
  Linear as `t`, Ease In as `t²`, Ease Out as `1-(1-t)²`, and Ease In Out as
  cubic smoothstep `3t²-2t³` over normalized segment progress;
- values before/after the keyed range clamp to the first/last keyframe; and
- unkeyed properties continue to use the clip's static transform or unity audio
  gain.

The existing `prism-effects` crate already owns ordered exact-time scalar curves,
but only supports linear interpolation and is not part of persisted project
state. Extending and reusing it from `prism-project` requires adding one internal
crate dependency. Operating rule 7 forbids dependency additions without
approval, so no keyframe schema or code will be added until this contract and
dependency are approved.

## Playback hardware qualification

What approved measurement method and hardware should define end-to-end Studio
scrub latency and ten-minute physical A/V drift?

The current automated acceptance gate uses FFplay with SDL's dummy audio driver.
It verifies monotonic clock behavior and exact decoded sample counts but cannot
observe speaker/display output. The Studio preview path also has no timestamp
probe spanning pointer input, scheduling, decode completion and presentation.
Task 0 now records request-to-decoded-frame latency through Studio's real preview
worker and a ten-minute FFplay audio-master drift measurement. It also verifies
that video timeline scheduling uses that exact audio-master position. These are
reproducible software-path baselines, but they do not replace speaker/display
measurement. This question is not a Task 0 blocker; it is a required playback
qualification decision for the Task 1 ADR and Task 8 design.

## Keyframed visual motion during continuous playback

Resolved 2026-11-30: option (b) approved. Animated visual playback is deferred
to Task 8; Task 6 is complete for paused/scrubbed preview and export.

Revisited 2026-12-23 (issue #503): the owner approved CPU motion through the
shared renderer. Two alternatives were measured and rejected: rendering
playback chunks through export's own graph (export renders a keyframed clip
as one filter segment per frame and managed 8.5 fps at 1080p, 16.5 s for 6 s
at 540p), and sending per-frame values to the stream's filters with
`sendcmd` (`rotate` refuses a frame whose size changes when `scale` does).
Linking FFmpeg in process (ADR-013) was set aside because ADR-012 keeps
FFmpeg a separate program pending legal review. What was approved:

- **Shared first half.** The continuous decoder runs the clip transform
  compiler's first half unchanged (crop, fit, the clip's effects, anchor
  padding: none of these animate) and streams that layer.
- **Per-frame second half on the CPU.** `prism-render` scales, rotates,
  fades and positions each layer with the transform keyframes evaluate to
  at that frame (`Project::evaluate_clip_transform`, as export), and
  composites it over black, following `FFmpeg`'s `scale`, `rotate`,
  `colorchannelmixer` and `overlay` arithmetic.
- **Checked against export.** A real-media test compares playback frames
  of a keyframed clip with export at the existing keyframed tolerance (mean
  pixel difference at most 6); frame-time budgets go in
  `docs/PERFORMANCE_BASELINES.md`.
- **Keyframed effect settings** animate during playback by decoding each
  frame as a paused frame would, which may drop frames; the transform path
  stays real time.

Should keyframed visual properties animate during continuous Program playback
in Task 6, or is that deferred to the Task 8 library-backed playback pipeline?

Paused and scrubbed Program preview now evaluates clip keyframes at the
clip-local playhead and matches export (`protocol_built_visual_timeline_preview_matches_export`,
1.967 mean absolute pixel error). Continuous playback reuses one FFmpeg stream
session whose filter graph bakes in a single transform, and reuse is keyed on
that transform. Passing a per-frame evaluated transform would restart FFmpeg on
every frame of an animated clip and make playback unusable, so playback keeps
showing the static transform. Animated audio gain is unaffected because audio
preview reuses the export plan's per-frame gain segments.

Options: (a) generate time-varying FFmpeg filter expressions so one stream
session animates the transform; (b) defer animated playback to Task 8, where the
ADR-013 library decoder makes per-frame CPU composition through the shared
renderer possible; (c) accept the limitation for alpha. Recommendation: (b),
because (a) adds a second expression-based rendering path that could drift from
export, which section 6 of the brief forbids.

## Recent projects on Home

Resolved 2026-12-01: option (a) approved and built (see
`apps/studio/src/recent_projects.rs`). The original question follows.

Other editors list recent projects on their start screen, and the UI
familiarity audit (`docs/development/UI_FAMILIARITY.md`, item 8) recommends
it. Prism has no app-level settings today: every saved preference lives with
its project. A recent list needs a small file outside any project, holding
absolute paths to the user's projects.

Options: (a) a JSON file in the platform config folder (macOS
`~/Library/Application Support/Prism`, Windows `%APPDATA%\Prism`, Linux
`$XDG_CONFIG_HOME/prism` or `~/.config/prism`), written atomically, capped at 10
entries, with entries for missing files shown as missing rather than removed;
(b) no persistent list, only the current project, as now. Recommendation: (a),
with a "Clear recent projects" item in the File menu, because a recent list is
expected and the paths stay on the user's machine. It needs no new dependency.

## Clip speed and the Rate Stretch tool

Resolved 2026-12-01: the recommendations are approved, with pitch kept
(choice 3a). The original question follows.

Opened 2026-12-01. Clip speed is the last large gap in the reference toolset:
the Rate Stretch tool (R in the standard keyboard layout, reserved today),
Clip › Speed/Duration, and slow or fast motion in export. Prism has no clip
speed at all, so this touches the saved project format, every edit command,
the exporter, playback, Program preview, the audio mix and the scripting
protocol. `source_duration` (today both the source range and the timeline
length of a clip) appears 317 times across 73 files. These choices shape all
of it, so they are settled before any code.

1. **How speed is stored.** (a) A `speed` field on each clip, an exact
   rational (1/2 for 50 %, 2 for 200 %), with the clip's timeline length
   derived as `source_duration / speed`; (b) a separate `timeline_duration`
   field, with speed implied. Recommendation: (a). It keeps one source of
   truth and exact arithmetic, and older projects migrate with speed 1, so
   they open unchanged. It is a project schema change (the version goes up).

2. **Range of speeds.** Recommendation: 10 % to 1000 % (1/10 to 10),
   forward only. Reverse playback is a separate feature with its own decoding
   cost.

3. **Audio pitch.** (a) Keep pitch (FFmpeg `atempo`, built into every
   standard FFmpeg build, LGPL, so ADR-012 is unaffected); (b) let pitch
   follow speed (resampling, the "tape" effect); (c) both, with a "Maintain
   pitch" toggle per clip. `rubberband` sounds better but is GPL and not in
   the usual builds. Recommendation: (a) now, (c) later if testers ask.
   Speech stays intelligible at podcast speed-ups, which is the common case.

4. **Picture at non-1× speeds.** (a) Nearest source frame (frames repeat when
   slowed, skip when sped up); (b) frame blending; (c) optical-flow
   interpolation. Recommendation: (a), as the default in other editors; (b)
   and (c) are later quality options.
   Done in #565: (b) and (c) are per-clip settings beside (a); see "Smooth
   slow motion (#565)".

5. **What the Rate Stretch tool changes.** Dragging a clip edge with it keeps
   the same source range and changes speed so the clip fills the new length,
   as in other editors. Recommendation: as described; later clips do not move
   (like Trim), and a gap or overlap is refused like any trim. Speed/Duration
   offers the same as a number, plus an optional "Ripple edit, shifting
   trailing clips".

6. **Keyframes, fades and transitions on a re-timed clip.** Keyframe times are
   clip-local timeline times today. Recommendation: scale them with the speed
   change so each keyframe stays on the same source frame; scale fades the
   same way; keep transitions but shorten them if the clip becomes shorter
   than the transition.

7. **Linked picture and sound.** Recommendation: changing one member's speed
   changes every linked member by the same amount, as other edits do, so sync
   holds.

8. **Order of work.** Recommendation, one PR each: (1) model, migration and
   engine commands (`SetClipSpeed`), with every edit and validation using the
   derived timeline length; (2) export of re-timed picture and audio, with a
   real-media test that a 2× clip exports at half length in sync; (3) playback
   and Program preview; (4) the Rate Stretch tool and Speed/Duration in
   Studio; (5) the scripting protocol and SDKs.

Your call on 1 to 7 (or "go with the recommendations") decides the design;
nothing is built until then.

Open point from step 4 (2026-12-02), resolved the same day: Speed/Duration's
"Ripple edit" now moves markers and titles at or after the clip's old end
with the later clips, in the same undoable step, as the Ripple Edit tool
does.

## Which clips edit together

Resolved 2026-12-02: option (a), links only. Studio used to pair picture and
sound clips that lined up exactly (same media, start, source range and speed)
even when they were not linked, a fallback for projects saved before link
groups existed. Unlink could not work while that held, so the choices were
(a) only linked clips edit together; (b) keep the fallback and save each pair
the user unlinks, a schema change; (c) add Link now and leave Unlink out.
With (a), import and append link the pairs they place, and clips that merely
line up in an older project or after a script edit edit on their own until
selected and linked with Clip › Link.

## Track sync-lock

Resolved 2026-12-02: full sync-lock, as recommended. Each track has a
sync-lock setting, on by default, saying whether it stays in sync when an
edit on another track shifts later material. Today Insert, Ripple Edit,
Extract and the Speed/Duration ripple shift every unlocked track, while
Ripple Delete closes the gap only on the clip's own track (and its linked
partners), so a music track drifts out of sync. With sync-lock:

1. Insert, Ripple Edit, Extract and the Speed/Duration ripple shift the
   edited tracks plus every other sync-locked, unlocked track.
2. Ripple Delete also shifts the other sync-locked tracks; if one of them has
   a clip in the deleted range, the delete is refused with a clear message.
3. Older projects open with every track sync-locked (storage schema v16
   stores only the tracks with it turned off).

Order of work, one PR each: (1) model, storage and the engine's
`SetTrackSyncLock`; (2) the edits above follow it; (3) a toggle on each
Studio track header; (4) the scripting protocol and SDKs.

## Clip markers

Resolved 2026-12-02: both recommendations approved.

1. **Where a clip marker lives.** On the source media at an exact source
   time, as in other editors, rather than on each timeline clip. It shows on
   every timeline clip whose source range covers it and in the Source
   monitor, and splits, trims, slips and speed changes need no extra logic
   because none of them moves source time. Storage schema v17.
2. **What M does.** With the Timeline focused and a clip selected, M marks
   that clip at the playhead (at the matching source time); with no clip
   selected it adds a sequence marker, as now. In the Source monitor, M marks
   the source at its playhead. Clip › Add Clip Marker and Markers › Add
   Sequence Marker are always available.

Order of work, one PR each: (1) model, storage and engine commands; (2)
Studio display and editing; (3) the scripting protocol and SDKs.

## Frame hold

Resolved 2026-12-02: a native hold, with all three commands.

1. **Model.** A video clip may hold one source frame: it shows the frame at
   that exact source time for its whole timeline length, keeping its
   transform, keyframes and timing. The hold lives in a per-clip map beside
   keyframes and fades (storage schema v18), so a split gives both halves the
   same hold, duplicate and paste copy it, and deleting the clip drops it.
   Only video clips hold; linked audio keeps playing.
2. **Commands.** Add Frame Hold (split at the playhead; the part after holds
   that frame), Insert Frame Hold Segment (split and insert a 2 s hold,
   rippling under sync-lock) and Frame Hold Options (hold the whole clip on
   its first, last or playhead frame, or turn the hold off). Each is one
   undoable step.

Order of work, one PR each: (1) model, storage and the engine's
`SetClipHold`; (2) export, preview and playback show the held frame; (3) the
Studio commands; (4) the scripting protocol and SDKs.

## Reverse clips

Resolved 2026-12-03: a cached reversed render, modelled as reversed media.
FFmpeg's `reverse` filter keeps every decoded frame in memory (about 2.4 GB
per 10 s of 1080p) and playback only decodes forwards, so reversing is done
once, ahead of time:

1. Studio renders the whole source reversed, picture and sound, in 1 s
   chunks so memory stays small, as a cancellable background job with
   progress, cached by the source's fingerprint.
2. The render joins the project as its own media item ("name (reversed)").
   Reverse points the clip and its linked partners at it with a mirrored
   source range (`start' = length - start - duration`); Reverse again points
   them back. A frame hold is mirrored the same way.
3. Because a reversed clip is ordinary media, every edit, preview, playback,
   export and save path works unchanged, with no schema change. The cost is
   one render per source, longer for longer files.

Order of work, one PR each: (1) the engine's `SetClipSource` (point one clip
at other media and a new source start, keeping everything else); (2) the
chunked reverse renderer with a real-media test; (3) Clip › Reverse in Studio;
(4) `setClipSource` in the scripting protocol and SDKs.

## Captions

Resolved 2026-12-03: captions come next, as recommended, with these defaults
(Prism's existing rules for titles and clips, so no new choices were needed):

1. **Model.** Each sequence has one caption track: captions with an exact
   start, a positive length and non-empty text (lines separated by a line
   break), kept per sequence beside its titles (storage schema v19).
2. **No overlaps.** Captions on a sequence may not overlap, like clips on a
   track; an SRT file with overlapping cues is refused with the cue named.
3. **Ripple.** Ripple edits move captions as they move titles. An Extract
   that would pull a caption into an earlier one spanning the cut is refused
   (known limit: Prism does not trim captions to make room).
4. **Export.** Burn captions into the picture with the title renderer, write
   a sidecar `.srt` beside the video, or both.

Order of work, one PR each: (1) model, storage and engine commands; (2) SRT
reading and writing; (3) export (burn-in and sidecar); (4) Studio (a Captions
panel, a caption lane, Import/Export SRT); (5) scripting.

## Video effects

Resolved 2026-12-03: the user chose the recommended scope for the first
effects browser:

1. **Effects.** Five video effects: Basic Colour (exposure in stops -4 to 4;
   contrast, saturation, temperature and tint each -1 to 1, 0 unchanged),
   Gaussian Blur (radius 0 to 100 sequence-frame pixels), Sharpen (0 to 3),
   Black & White (no settings) and Vignette (0 to 1).
2. **Static settings.** One value per setting for the whole clip.
   Keyframing effect settings is a later step.
3. **Video only.** Audio effects are a separate feature.

Decisions taken with them (Prism's existing rules, so no new choices were
needed):

- **Model.** Each video clip may carry an ordered stack of up to 16 effects,
  each with an on/off (bypass) switch, kept beside the clip like keyframes
  and holds (storage schema v20). Split, duplicate, copy and paste, and the
  tail of an Insert cut carry the stack; deleting a clip drops it. Effects
  are refused on audio clips.
- **One command.** `SetClipEffects` replaces a clip's whole stack, so apply,
  reorder, bypass, reset and remove are each one undoable step.
- **Order.** Effects apply in stack order to the clip's picture once it is
  cropped and fitted to the frame, before its anchor, scale, rotation,
  position and opacity, so a blur or vignette follows the clip's own picture,
  not the sequence frame. (Applying them at the fit means a blur radius is in
  sequence-frame pixels whatever the source resolution.)
- **Filters.** Each effect is a standard `FFmpeg` filter, and export,
  preview and playback share one compiler. Sharpen uses a fixed 5×5 kernel,
  so in a smaller preview it looks slightly stronger than in export.

Order of work, one PR each: (1) model, storage and engine command; (2)
export; (3) Program preview and playback; (4) Studio (an Effects browser and
the stack in Effect Controls); (5) scripting.

## Marker navigation and colours

Decided 2026-12-03, by default (no new choice needed from the user).

1. **Which markers navigation visits.** Go to Next Marker (Shift+M) and Go
   to Previous Marker (Ctrl/Cmd+Shift+M), also in the Markers menu and
   Commands, move the playhead to the nearest sequence marker strictly after
   or before it and select that marker in the Markers panel. Clip markers
   are not visited, as in other editors when the Timeline has focus; the
   Source monitor has no marker navigation yet. With no marker that way, the
   playhead stays and Studio says so. Markers at the same time go to the
   first one in the list.
2. **Colours.** Sequence and clip markers take one of eight colours (amber,
   red, rose, violet, blue, cyan, green, yellow), amber by default. Colours
   live in a map beside the markers keyed by marker ID, so the delete-and-add
   that renames a sequence marker keeps its colour; only colours of markers
   that exist are saved (schema v21). One engine command, `SetMarkerColor`,
   sets either kind as one undoable step.

Order of work, one PR each: (1) navigation in Studio; (2) colours in the
model, storage, engine and Studio; (3) colours in the scripting protocol and
SDKs.

## The Slint attribution

Resolved 2026-12-03 by the project owner: no third-party tag in the product.
Slint's free licence for an Apache-2.0 app requires a visible "Made with
Slint" attribution; the alternatives were a paid commercial licence or
shipping Studio under GPL-3.0. The owner chose to replace Slint with egui
(MIT OR Apache-2.0), accepting a staged rewrite of Studio's interface and the
new dependency. Plan and stages: `docs/decisions/ADR-015-egui.md`. Done
2026-12-03: Slint and its attribution are removed. Marker colours (above)
resume next.

## Saved workspaces

- **Where do your own workspaces live?** Resolved: in `workspaces.json` beside the recent-projects list in the config folder, not in the project, so they are offered in every project. The file is versioned (1), written atomically, and a newer version is refused rather than overwritten.
- **Can a saved workspace take a preset's name?** Resolved: no, so the menus never show two entries with the same name; a saved name used again (any case) replaces that workspace.
- **How many?** Resolved: 20, enough for the menu to stay readable.
- **Sharing workspaces** (resolved): Window › Workspaces › Export Current Workspace and Import Workspace exchange layouts as versioned JSON; an imported name already in use gets a numbered suffix.

## Colour panel

Resolved 2026-12-04 under the standing instruction to finish the partly
done items:

- **Built on effects.** The panel edits two new effects, Colour Wheels and
  Curves, plus the existing Basic Colour, so grading uses the stack's
  bypass, order, undo, storage, preview, export and scripting unchanged.
  Each section edits the clip's first effect of its kind and adds one on
  first use.
- **Wheels.** Each wheel is a hue (0 to 360 degrees, red 0, green 120,
  blue 240) and an amount (0 to 1), compiled to `colorbalance` offsets
  `amount × cos(hue − channel)`, which sum to zero. `colorbalance`'s
  preserve-lightness option is not used: in testing it pushed a strong blue
  setting toward yellow. There is no per-range brightness slider yet.
- **Curves.** Five fixed points per curve at 0, 25, 50, 75 and 100% input,
  outputs 0 to 1, so an effect stays a fixed-size value; FFmpeg's `curves`
  draws a natural cubic spline through them, and the panel draws the same.
  Free point placement would need a variable-length setting.
- **One step per gesture.** A drag shows at once and commits on release.
- **Storage.** Schema v22 adds `clip_effect.params` (space-separated
  numbers) for kinds with more than five values.
- **LUTs.** Resolved below ("LUTs").
- Built since: the wheels have separate shadows, midtones and highlights
  brightness, and HSL secondaries are their own section (see "Colour
  panel: HSL Secondary").

## LUTs

Resolved 2026-12-04 (the user said "go ahead" to the plan to reference LUT
files in place and relink them like media):

- **Referenced in place.** A LUT effect names a project LUT by ID; the
  project lists each LUT file once (schema v23 `lut` table), so relinking a
  moved file fixes every clip using it. Files are not copied into the
  project.
- **Kept tidy.** A LUT no effect uses is dropped when edits commit, so
  scripts add a LUT in the same transaction as the effect that uses it.
- **Formats.** Studio accepts 1D and 3D `.cube` files and 3D `.3dl` files
  up to 64 MB. Preview and export use `lut1d` with linear interpolation for
  1D tables and `lut3d` with tetrahedral interpolation for 3D tables.
  Filter paths support quotes, brackets, commas, semicolons and colons.
- **Missing files.** Effect Controls and the Colour panel name the file and
  mark it missing; export stops before `FFmpeg` runs and names it; preview
  shows the clip without the LUT.
- **One per clip from the panel.** Choosing a LUT replaces the clip's
  first LUT effect; scripts may stack more.
- **LUT intensity.** Resolved 2026-12-08: the LUT effect has one
  setting, intensity (0 to 1, default 1). Below 1 the picture is split,
  one branch takes the LUT, and `blend` mixes it back over the other at
  that opacity; at 1 the filter is exactly the earlier one, so existing
  projects render unchanged. Intensity is stored after the LUT's ID in the
  effect's `params` (rows with only the ID read as 1), so no schema change
  was needed. Being an ordinary setting, it appears in Effect Controls and
  can be keyframed; the Colour panel shows it as a slider under the LUT
  row.

## Media logs and dragging effects

Resolved 2026-12-04:

- **Log fields.** The Metadata panel's Logging section edits description,
  scene, take and notes for the selected source media. They belong to the
  media in this project, so every clip from that file shares them. Apply
  saves all four as one undoable edit; a log with every field empty is
  removed. They are saved in storage schema v24 and are not written into
  the media file.
- **Dragging an effect.** An effect dragged from the Effects browser onto a
  timeline video clip is added to that clip alone, as one undoable step.
  Audio clips do not accept the drop, and the target clip is outlined while
  the pointer is over it.
- Built since: the Project list's header menu shows the four log fields
  as columns, and its search matches their values.

## Effect presets

Resolved 2026-12-04:

- **A file, not a project item.** Save Preset… writes the selected clip's
  stack (order, bypass switches, settings) as a versioned JSON file
  (`.prism-effects.json`, up to 256 KB), so a look can move between
  projects. Saving never replaces an existing file.
- **Applying appends.** Apply Preset… adds the preset's effects to the end
  of each selected video clip's stack, as one undoable step; a stack would
  be refused past 16 effects.
- **LUTs travel by path.** A preset lists the files its LUT effects use.
  Applied in another project or on another computer, a file that is not
  there shows as missing and can be relinked from the Colour panel.
- **Paste Attributes.** Its new Effects option replaces each target
  video clip's stack with the copied clip's, LUTs included.
- Built since: the Effects browser lists built-in presets (Contrast
  Monochrome for video, Dialogue Cleanup for audio), and preset files hold
  audio effect stacks too (file version 2), applied to audio clips.
- **Your presets in the Effects browser** (resolved 2026-12-11, picked as
  the recommended next step while the user asked for work to continue
  without choosing). Every preset file you save or apply is remembered in
  `effect-presets.json` beside the recent-projects list (versioned, written
  atomically, up to 20, newest first; using one again moves it up), so the
  Presets tab lists them under "Your presets" in every project. The files
  stay where you put them: the list only points at them. A click applies
  one to the selected clips of its kind, as Apply Preset… does; right-click
  › Remove from list forgets it without touching the file; a file that has
  been moved or deleted is taken off the list with a message when clicked.
  Search matches names and paths. Tested: naming, ordering, the limit and
  storage; applying, a missing file and forgetting in the runtime; and the
  rendered list and a click offscreen.
- **Dragging** (resolved the same day): your presets drag onto a timeline
  clip of their kind like the built-in ones, applying to that clip alone;
  tested in the runtime with nothing selected.

## Track stereo width and polarity

Resolved 2026-12-04:

- **Per audio track, before the fader.** Each audio track has a stereo
  width (0 mono, 1 unchanged, 2 twice the left-right difference, by
  mid/side) and a polarity invert switch, applied before the track's gain
  and pan in both playback and export, which share one mix.
- **Where.** The Audio Track Mixer's FX menu on each strip; scripts use
  `setTrackEffects`. Saved in storage schema v25; neutral settings are not
  stored or reported in snapshots.
- **Each change is one undoable step.**
- These are track settings, not clip effects; audio effects on clips
  (EQ, compression, noise reduction and more) are built (see "Audio clip
  effects").

## Track peak ceiling

Resolved 2026-12-04:

- **What it is.** Each audio track can have a ceiling from -40 to 0 dBFS,
  off by default (schema v26), applied after width and polarity and before
  gain and pan. When either channel of a sample is over the ceiling, both
  channels of that sample are scaled down to it, so the stereo image holds.
- **What it is not.** It has no attack, release or look-ahead, so on
  material driven well past the ceiling it distorts like a clipper. Studio
  and the docs call it a peak ceiling (the mixer's FX menu, `setTrackLimiter`
  in scripts) and do not claim transparent limiting.
- **Open** (before the upgrade below): a look-ahead limiter with release,
  and a master-bus limiter.
- **Upgraded 2026-12-09** (the user chose it): the peak ceiling is now a
  look-ahead limiter, keeping the same control, saved setting and
  `setTrackLimiter` call. The gain at a frame is the lowest of each nearby
  peak's target (ceiling over peak), raised linearly with distance: reaching
  full gain 5 ms before a peak (attack) and 100 ms after it (release). The
  peak itself therefore lands exactly on the ceiling, with no overshoot and
  no clicks. Because the gain depends only on the signal 100 ms before to
  5 ms after each frame, it needs no state carried between mix windows:
  each track keeps that stretch of its signal, so contiguous blocks render
  every frame once and a seek renders a fresh window, with bit-identical
  results. Linear ramps in gain are simpler than exponential curves and
  sound clean at these lengths; release and look-ahead are fixed, not
  settings. Sample peaks only; a master-bus limiter and true-peak detection
  stay open.

## Keyframed effect settings

Resolved 2026-12-04:

- **Same keyframes as motion.** An effect setting is one more keyframe
  property, `Effect { effect, setting }` (stack position and setting
  position), in the clip's keyframe list, so splits, trims, speed changes,
  copy and paste and undo treat it exactly as motion. Stored in a separate
  table (schema v27) because the motion table limits property names.
- **Position, not identity.** Effects have no IDs, so a keyframe names its
  effect's position. Studio's move up, move down and remove carry the
  keyframes to their effect's new position in the same undoable step.
  Scripts that reorder a stack re-send the keyframes; the engine removes any
  that end up on a missing effect or a different kind.
- **Ranges.** A keyframe value must be in the setting's range; eased
  curves stay within their end values, so evaluated values do too.
- **Where it shows.** Export evaluates every frame; paused Program frames
  show evaluated values; continuous playback shows stored values, as it
  does for motion (the playback stream bakes in one look).
- **Cuts keep values.** Found while building this: a split, Insert,
  Overwrite or Lift through any animation used to drop the keyframes on the
  far side, so the piece jumped to another value (or to the clip's static
  value); trimming the end of an animated clip was refused. Each piece now
  gets a keyframe at its start with the value there and, when the
  animation continues, one on its last frame. Linear and hold curves are
  exact; eased curves keep their end values but not their exact shape.
- **Implemented:** dissolve sides evaluate animated effects. The selected
  clip shows the active property’s keyframes in the timeline.

## Audio clip effects

Resolved 2026-12-04 under the standing instruction to finish the effects
follow-ups; recorded before the mix changes so they can be reviewed:

- **Three effects first.** High-Pass Filter (cutoff 20 to 1000 Hz, 12 dB per
  octave), a three-band Equalizer (low shelf 120 Hz, bell 1 kHz, high shelf
  8 kHz, each -15 to 15 dB) and a Compressor (threshold -60 to 0 dBFS, ratio
  1 to 20, makeup 0 to 24 dB, fixed 10 ms attack and 120 ms release), up to
  8 per audio clip, each with a bypass switch. Settings are static for now.
- **Where in the chain.** Source samples, then the clip's audio effects in
  stack order, then clip gain automation and fades, then the track. Fades
  therefore fade the processed sound, and a compressor does not undo them.
- **Keeping the mix contract.** The approved contract (item 3) requires the
  mix to be pure: a sample depends only on the plan, the sources and its
  timeline position, so any split into blocks is bit-identical. Filters and
  compressors carry state, so each effect restarts from silence at fixed
  points every 2 s of clip time after 1 s of pre-roll read from the source,
  and a sample's output depends only on its position. A cache continues
  state between back-to-back blocks, which gives the same samples, so
  playback and export pay the pre-roll about once per 2 s. The restarts are
  not perfectly seamless: after 1 s of pre-roll the filters have settled to
  far below audibility, and the compressor's envelope to under 0.01 dB.
- **Order of work, one PR each:** (1) model, storage and engine; (2) the
  mix applies them, playback and export alike, with real-media tests;
  (3) Studio (Effects browser and Effect Controls for audio clips);
  (4) scripting; (5) keyframes on audio effect settings.
- Noise reduction, de-essing, reverb and audio effect presets are built
  (see "Noise reduction", "De-esser", "Reverb" and "Effect presets").

## Panel parity batch (PRs #254 to #260)

Recorded 2026-12-08 after review. These PRs were merged without decision
records; the decisions below are read from the code and
`docs/FEATURE_STATUS.md`, so they describe what was built rather than
options weighed beforehand.

- **Storage.** Schema v29 lets the effect keyframe table hold audio effect
  parameters; v30 adds per-range brightness to colour wheels (older
  six-value rows read as neutral brightness); v31 marker durations; v32
  marker comments; v33 Project bins and their members. Each is a separate,
  additive migration.
- **Audio effect keyframes.** The mix samples parameter curves every
  millisecond on a fixed clip-local grid and evaluates the same curves over
  the pre-roll on seeks, so the mix stays pure (approved contract item 3).
- **Bins.** Bins are project data (saved, undoable, nestable); Rename and
  Remove carry nested bins and members; removing a bin returns its media to
  the parent. Media belongs to at most one bin.
- **Project views.** List, Icon and Freeform share search, filters and the
  current bin. Thumbnail size, List View columns and Freeform positions are
  view preferences, not project data: Save Layout keeps them.
- **Source routing.** Patching a source stream to a track and Video Only or
  Audio Only edits are Studio session state, not saved, and act on top of
  track targeting; Use Automatic Source Routing returns to targeting.
- **Program monitor.** Loop repeats In to Out (one mark uses the sequence
  boundary on the other side; no marks loops the whole sequence) and
  restarts audio and video together. Playback resolution (Full, 1/2, 1/4)
  only affects continuous Program playback; paused frames, Source and
  export keep full resolution. Zoom is independent of playback resolution.
- **Reference and Compare.** The held reference frame lives for the Studio
  session and is not saved; Source and Program keep separate references.
- **Audio Clip Mixer.** Clip gain is set as a gain keyframe at the paused
  playhead, reusing the existing automation rather than adding a separate
  static clip gain.
- **Properties panel.** A context panel that reuses Effect Controls'
  sections for the selection (clip, audio clip, title or source media);
  audio gain edits there also set a keyframe at the playhead.
- **Captions.** Captions may hold line breaks, kept in SRT export; Split at
  Playhead and Merge with Next are single undoable steps; caption size,
  alignment and background are view settings that apply to preview and
  burn-in alike.
- **Transcripts.** Text panel transcript import reads timed WebVTT or SRT
  into editable captions. Speech recognition is local (see
  "Transcription").
- **Graphics templates.** Built-in Name and Role and Location templates
  scale to the sequence canvas; saved templates are versioned files of at
  most 256 KB holding one title's text, appearance and duration.
- **Effects browser.** Categories (Video Effects, Audio Effects, Video
  Transitions, Audio Transitions for fades, Presets) with search across names and
  categories; built-in presets can be applied or dragged onto clips.
- **Open:** source patches and the held reference frames are not saved
  with the project; whether they should be is a question for the user.

## Colour panel: Tone

Resolved 2026-12-08 under the standing instruction to finish the colour
items on the panel list:

- **A separate effect.** Tone (highlights, shadows, whites, blacks, each -1
  to 1) is its own effect rather than more Basic Colour settings, so Basic
  Colour's stored layout and existing projects are unchanged and Tone can be
  bypassed or reordered on its own. It has four values, so it uses the
  existing parameter columns and needs no schema change.
- **How it is built.** Whites and blacks set `colorlevels` black and white
  points (negative blacks crush by raising the input black point, positive
  ones lift the output black point; positive whites brighten by lowering
  the input white point, negative ones dim the output white point).
  Shadows and highlights move the 25% and 75% points of a master `curves`.
  A full setting moves a point by 15% of full scale. This is a fixed
  mapping, not an adaptive tone-mapping filter.
- **In the Colour panel** Tone sits under Basic Correction with the same
  sliders: a drag commits on release as one undoable step, double-click
  resets one, Reset makes the section neutral.

## Metadata panel: camera details

Resolved 2026-12-08 under the standing instruction to finish the panel
list:

- **Container tags only.** Camera details come from the container's tags,
  as ffprobe reports them: make, model, software, creation time, location
  and encoder, preferring QuickTime keys (`com.apple.quicktime.*`), then
  generic ones (`make`, `model`, `location`), then Android ones. Per-frame
  or EXIF-in-stream metadata (lens, ISO, shutter) is not read.
- **Shown as written, tidied.** Values are trimmed and capped at 200
  characters; QuickTime's repeated creation time shows once; ISO 6709
  locations show as latitude, longitude (and altitude). Absent details get
  no row, and the Camera section appears only when at least one exists.
- **Not stored.** Like the rest of the panel, this is read from the file
  each session and cached by path, not saved in the project.

## Colour panel: Vignette

Resolved 2026-12-08 under the standing instruction to finish the colour
items:

- **A new effect beside the old one.** Projects already use the existing
  Vignette, built on FFmpeg's lens `vignette` filter; changing its formula
  would change how they look. The full control is a new effect,
  `ShapedVignette` (amount, midpoint, roundness, feather, each 0 to 1,
  default 0.5), named Vignette; the old one is now shown as Lens Vignette,
  with its stored name unchanged, so existing projects are untouched.
- **How it is drawn.** Darkening is `amount × smoothstep` from `midpoint`
  out over a `feather`-wide edge (at least 0.01), on a distance blended
  from the frame's ellipse (roundness 0) to a circle (1). The mask is drawn
  with `geq` at 160 pixels wide in the frame's aspect, scaled to the frame
  and multiplied in. `geq` at full size was measured at about 2.5 frames a
  second at 1080p, far too slow for playback; the small mask runs 3 s of
  1080p in about 0.6 s, close to the lens filter's 0.5 s.
- **Graph links.** The mask needs a branch in the filter graph, so the
  effect compiler now takes a scope that names the branch's links; export
  passes each segment's label (and per run on animated dissolve sides),
  preview passes `fx`, `fxo` and `fxi`. `scale=rw:rh` sizes the mask
  (`scale2ref` is deprecated in FFmpeg 9).
- **Amount only darkens.** Lightening edges (a negative amount) is not
  offered.

## Colour panel: Hue/Saturation

Resolved 2026-12-08 under the standing instruction to finish the colour
items:

- **Six colour ranges, not free curves.** The panel list asks for
  hue/saturation curves. FFmpeg has no curve-shaped hue filter, but its
  `huesaturation` adjusts hue, saturation and intensity for each of six
  ranges (reds, yellows, greens, cyans, blues, magentas), so the effect
  holds one hue shift (-180 to 180 degrees), saturation change and
  luminance change (-1 to 1) per range: Hue vs Hue, Hue vs Saturation and
  Hue vs Luminance sampled at six hues. Between them the filter's own
  falloff decides how far a range reaches; finer points along the hue
  circle are not possible with this filter. Luma vs Saturation and
  Saturation vs Saturation curves are not built.
- **At the filter's default strength.** A full -1 saturation pulls a
  range a long way towards grey but not all the way (a saturated red goes
  from (192, 48, 48) to about (137, 74, 74)).
- **Storage.** Eighteen values in the effect's `params` (all hues, then
  saturations, then luminances); no schema change.
- **In the Colour panel** the section shows one graph at a time (Hue,
  Saturation, Luminance) with six points over a hue strip; a drag commits
  on release, double-click puts a point back to 0, Reset clears all three.

## Colour panel: HSL Secondary

Resolved 2026-12-08 under the standing instruction to finish the colour
items:

- **Key by colour distance.** The key is a colour given as hue,
  saturation and lightness (converted to RGB), selected with FFmpeg's
  `colorkey`: `range` is its similarity (an RGB distance where 1 spans
  black to white) and `softness` its blend. So the selection is "colours
  near this one", not separate hue, saturation and luminance ranges.
  Defaults are range 0.2 and softness 0.1: the first try at 0.3 and 0.2
  also caught some of a saturated blue against a red key in testing.
- **How it is applied.** One copy of the picture is corrected (`hue`
  shift and saturation, `eq` brightness at a quarter of the setting);
  `colorkey` makes the key colour transparent in the other copy, which is
  laid over the corrected one, so the correction shows only where the key
  matched. A neutral correction adds nothing.
- **In the Colour panel** it is a slider section with a swatch of the key
  colour; double-click restores each slider's default.
- **Eyedropper** (resolved 2026-12-11, picked as the recommended next
  step while the user asked for work to continue without choosing). Pick
  from Program, beside the key swatch, arms it; the next click on the
  Program picture sets Key hue, saturation and lightness to the mean colour
  of the 5 by 5 preview pixels there, as one undoable step, and stands it
  down (clicking the button again also does). The cursor is a crosshair
  over the picture while armed. It reads the picture as shown, after the
  clip's effects, so pick before correcting the clip heavily. Tested: the
  colour maths (pure, muted and grey colours, a stray pixel in the patch,
  points off the picture), and offscreen clicks picking red and blue
  halves of a frame, an unarmed click picking nothing and standing down.
- **Open:** a matte view of the selection, and corrections beyond hue,
  saturation and brightness (temperature, tint, contrast, sharpening).

## Colour panel: Colour Match

Resolved 2026-12-08 under the standing instruction to finish the colour
items:

- **Statistics, not a learned look.** Match to Reference compares the
  held reference frame with the Program frame at the playhead and sets,
  per channel, a gain and offset so the clip takes the reference's mean
  and standard deviation (Reinhard-style colour transfer done in RGB
  rather than a perceptual colour space). It matches overall colour and
  contrast; it does not match faces or skin tones specifically.
- **Repeatable.** The Program frame already includes the clip's present
  match, so it is undone on the measured statistics before the new match
  is worked out: matching twice gives the same settings, not a doubled
  correction (unit-tested). The Program frame does include the clip's
  other effects, so a match is made on top of them.
- **An ordinary effect.** The result is a Colour Match effect (gains 0.25
  to 4, offsets -1 to 1, in `params`; `lutrgb` in preview and export), so
  it can be bypassed, edited, reordered or keyframed like any other.
- **Open:** matching in a perceptual colour space, matching only a
  region (such as a face), and matching from a frame of another clip
  without holding it first.

## Blend modes

Resolved 2026-12-08 under the standing instruction to work through the
panel checklist:

- **Five modes, per clip.** A video clip is Normal (covers the tracks
  beneath, the default), Multiply, Screen, Add or Overlay. These are the
  modes the CPU compositor already implements and tests, so preview and
  export can share one definition. More modes (Darken, Lighten, Soft Light,
  Difference and so on) can be added later without a storage change, since
  the mode is stored by name.
- **Stored only when not Normal.** Projects keep a `clip_blend_mode` row
  only for clips with another mode (storage schema v34; older projects open
  with every clip Normal), and the engine's `SetClipBlendMode` refuses audio
  clips and locked tracks. Splits, duplicates and copy and paste carry the
  mode; deleting a clip drops it.
- **Built in steps.** Step 1 is the model, storage, engine command, the
  Blend Mode menu in Effect Controls' Opacity section and scripting. Step 2
  (2026-12-09) applies it in export. Step 3 (2026-12-09) applies it in
  paused and scrubbed Program frames, which now stack every visible track as
  export does (before, the monitor showed only the lowest track's clip).
  Playback still shows one clip; `docs/FEATURE_STATUS.md` says what is seen
  where.
- **Opacity scales the blended result** (resolved 2026-12-09), as in the CPU
  compositor: the clip's colour blends with the composite beneath, then
  covers it by the clip's alpha, so a 50% Multiply clip is halfway between
  the picture beneath and the full multiply.
- **Dissolves** (resolved 2026-12-09): a dissolve between two clips with the
  same mode blends with that mode; between clips with different modes it is
  Normal for its duration. A smoother hand-over between modes can come
  later if editors need it.
- **Open:** whether titles get blend modes too, and stacking layers during
  playback (each layer needs its own continuous decoder).

## Masks

Resolved 2026-12-09 under the standing instruction to work through the
panel checklist:

- **A Mask is an effect.** It lives in the clip's effect stack like any
  other, so it saves with the project, shows in Effect Controls, can be
  bypassed, reordered and keyframed, and is available to scripts without
  new storage or commands. Several Mask effects on one clip multiply
  (each removes more of the picture).
- **One parametric shape.** Centre, width, height, roundness (a
  superellipse from near-rectangle to ellipse), feather and invert. These
  cover the common uses (spotlight, picture cut-outs, hiding a corner, a
  soft oval) with settings that keyframe cleanly. Drawn bezier masks and
  tracking need an on-monitor editor and a tracker first.
- **Clip space.** Positions are fractions of the clip's fitted picture,
  applied before Motion, so a mask moves, scales and rotates with its clip.
- **Coverage, not colour.** The mask sets the clip's transparency, so what
  shows outside it is whatever is beneath: lower tracks, or black on the
  bottom track. Invert between 0 and 1 mixes the inside and outside.
- **Open:** bezier shapes, mask expansion separate from feather, and
  tracking.

### Masks on the monitor, step 1: adjusting the shape

Resolved 2026-12-09; the user chose masks on the Program monitor, with bezier
points to follow:

- **Which mask.** When playback is paused and the playhead is on the
  selected video clip, the Program monitor draws that clip's mask. It uses
  the effect selected in Effect Controls when that is an enabled Mask, and
  otherwise the clip's first enabled Mask. Bypassed masks are not drawn.
- **Where it is drawn.** The outline follows the renderer's steps: crop,
  fit into the frame, then anchor, scale, rotate and position, with Motion
  evaluated at the playhead. The edge is the same superellipse the renderer
  draws. A fainter line marks where the feather begins. The fit needs the
  source frame size, so Studio asks `ffprobe` once per file in the
  background; a quarter-turn rotation tag swaps width and height. A nest
  uses its sequence's frame size.
- **Handles.** The centre handle moves the mask. Side and corner handles
  size it about its centre, matching how the mask stores its size. Values
  stop at the effect's ranges.
- **One drag, one undo.** During a drag only the outline moves; the picture
  is not rendered again until the pointer is released. Then centre and size
  are saved as one undoable "Adjust mask" edit, through the same
  `SetClipEffects` command Effect Controls uses.
- **Keyframed masks were shown, not dragged.** When centre or size is
  keyframed, a drag could not tell which keyframe to change. Superseded
  by step 5: a drag now sets a keyframe at the playhead.
- **Not drawn:** during playback, and while the monitor is split for a
  comparison. Roundness, feather and invert are still set in Effect
  Controls. A video's pixel aspect ratio is ignored: square pixels are
  assumed.

### Masks, step 2: path masks

Resolved 2026-12-09, continuing the user's choice of masks on the monitor
with bezier points:

- **A second effect, Path Mask.** It sits in the effect stack beside Mask,
  so it saves, bypasses, reorders and keyframes like any effect, and
  scripts reach it through `setClipEffects`. Mask stays for the quick
  ellipse or rectangle.
- **3 to 16 points.** Each point has a position and two bezier handles,
  kept as offsets from the point so moving a point carries its handles.
  Handles of zero make a sharp corner. The effect holds a fixed array of 16
  points and a count, so it stays a plain copyable value. That makes it
  the largest effect, about 400 bytes, which is only spent on clips that
  carry one. Positions run from -1 to 2 so a shape can reach past the
  picture's edges.
- **Settings.** Feather (0 to 0.5 picture, inside the path, like Mask),
  expansion (-0.5 to 0.5 picture, grows or shrinks the shape) and invert.
  Effect Controls shows these three. The points are not typed in a row
  each: step 3 moves them on the Program monitor. Keyframes can still name
  every number by index (0 feather, 1 expansion, 2 invert, then six per
  point).
- **Rendered from a picture of the mask.** A path, with feather measured
  from its edge, has no short `geq` expression. Prism draws the coverage
  once into a 400 × 400 grey picture in picture fractions. It is saved in
  the temporary folder, named by a hash of the shape, so each shape is
  drawn once and reused. The filter graph reads it with `movie`, scales it
  to the clip's picture and multiplies it into the clip's alpha. FFmpeg
  holds the one frame for the whole clip. A keyframed shape makes one
  picture per distinct frame.
- **Stretched with the picture.** The coverage picture is square in
  picture fractions, so on a wide picture the feather is wider across than
  down, as Mask's feather is.
- **When the picture cannot be written** (no space or permission in the
  temporary folder), the mask adds nothing and the clip shows whole. There
  is no channel yet to report this from the filter compiler.
- **Open:** tracking.

### Masks, step 3: path points on the monitor

Resolved 2026-12-09:

- **Same conditions as Mask.** With playback paused on the selected video
  clip, the Program monitor draws its Path Mask when that is the effect
  selected in Effect Controls, or the clip's first enabled mask of either
  kind. The outline uses the same picture mapping as Mask, so it lands where
  the render cuts.
- **What you can do.** Drag a point (its handles move with it). Drag a
  handle: the opposite handle turns to stay in line and keeps its own
  length, so a smooth point stays smooth. A corner's zero-length handle
  stays zero. Click the edge where a ring appears under the pointer to add
  a point there. The curve is split at that place (de Casteljau), so the
  shape does not change. Double-click a point to turn a corner smooth
  (handles along the line between its neighbours, a third of the way to
  each) or a smooth point back to a corner. Right-click a point to remove
  it; a path keeps at least 3 points and at most 16. A line of help under
  the picture says all this.
- **One edit, one undo.** A drag is saved when the pointer is released;
  each add, remove and corner change is saved at once. Each goes through
  `SetClipEffects`, as Effect Controls does, named "Move mask point",
  "Adjust mask handle", "Add mask point", "Remove mask point" or "Change
  mask point".
- **Keyframed points were shown, not edited**, as for Mask. Superseded by
  step 5: edits set keyframes at the playhead.
- **Not built:** drawing a new path point by point (start from the circle
  and reshape it), moving several points at once, and dragging a handle
  out of a corner (double-click it smooth first).

### Masks, step 4: tracking

Resolved 2026-12-09; the user chose mask tracking next:

- **Track Forward.** When the Program monitor shows the selected clip's
  mask, a Track Forward button sits at the picture's top right. It follows
  what is under the mask's centre from the playhead to the clip's last
  frame. For a path mask the centre is the middle of its points. While it
  runs the button shows progress and Stop; stopping keeps what was tracked.
- **Moves only.** Tracking writes the mask's position, not its size or
  angle: Mask's centre, or every point of a path mask by the same amount.
  (Step 9 adds scale and rotation, as an option.)
- **In the mask's own picture.** The clip is decoded from the playhead in
  the background at the sequence frame rate, cropped as the clip is, scaled
  to 480 pixels wide and made grey. That is the picture the mask's
  fractions describe, so a track lines up however Motion later moves the
  clip. The tracker is Prism's block matcher: a 25-pixel square, searched
  up to 24 pixels each way per frame. It works to whole tracking pixels,
  so a track can step by about 0.2% of the picture. (Since step 9 each
  frame is matched against the frame where the point was last anchored,
  not the previous frame, so slow movement is not rounded away.)
- **Stops where it is lost.** A match less than 80% similar, or one that
  disagrees with the match back by more than 2 pixels, ends the track
  there. What was tracked until then is kept, and Studio says the subject
  was lost and after how long.
- **Keyframes, thinned.** Each tracked frame becomes a linear keyframe,
  except frames that lie within half a tracking pixel of the line between
  their neighbours. A steady pan therefore needs only its two ends.
  Keyframes the mask already had between the first and last tracked frames
  are replaced. Everything is one undoable "Track mask" edit.
- **Afterwards the mask is keyframed.** Since step 5, dragging it on the
  monitor corrects the track with a keyframe at the playhead.
- **Refused:** clips not at normal speed, frame holds and time remapping,
  since their frames do not follow the source in order; and a nested
  sequence until its preview render is ready.
- **Not built:** tracking scale and rotation, and tracking anything other
  than masks. (Tracking backward was added in step 6.)

### Masks, step 5: animating masks on the monitor

Resolved 2026-12-09; the user chose to let monitor edits animate a mask:

- **Each setting the way it is stored.** A monitor edit compares the new
  values with those the playhead shows. A changed setting that has
  keyframes gets a keyframe at the playhead, replacing one already there
  (which keeps its easing; a new one is linear). A changed setting without
  keyframes has its stored value changed, as before. So dragging a
  tracked mask corrects the track at that frame, and resizing it still
  resizes it everywhere when its size was never animated.
- **One undo.** The stored change and the keyframes are saved together as
  one edit with the action's name ("Adjust mask", "Move mask point", and so
  on).
- **A keyframed path keeps its points.** Keyframes name a path's numbers by
  place, so adding or removing a point would move every keyframe after it
  onto the wrong number. While any point number is keyframed, the edge
  offers no new point and a right-click says why it cannot remove one.
  Dragging points and handles, and switching corner and smooth, still work.
- **Starting an animation** is still done in Effect Controls (or by
  tracking): the monitor adds keyframes only to settings that already have
  them.

### Masks, step 6: tracking backward

Resolved 2026-12-09; the user chose tracking backward next:

- **Track Backward** sits beside Track Forward and follows the mask's
  centre from the playhead back to the clip's first frame, with the same
  progress, Stop, matching, loss rules, thinning and single "Track mask"
  undo as forward.
- **Decoded in runs from the end.** A decoder only plays forward, so the
  stretch before the playhead is decoded 60 frames at a time, starting with
  the last 60, and each run is read last frame first. Only one run is held
  at once (about 10 MB at 480 pixels wide), and Stop takes effect within
  one run. If a run comes back short, tracking ends there and the frames
  tracked so far are kept.
- **Keyframes in time order.** The tracked frames are saved by their clip
  times, so the keyframes are the same as if the stretch had been tracked
  forward; existing keyframes between the earliest and latest tracked
  frames are replaced.

### Masks, step 7: drawing a path

Resolved 2026-12-09; the user chose drawing a path next:

- **Draw Mask** sits at the Program picture's top left whenever a video
  clip is selected and the paused playhead is on it. When the clip's mask
  (the selected effect, or else its first mask) is a Path Mask, the button
  reads Redraw Mask and the drawing replaces that path's shape, keeping its
  feather, expansion and invert. Otherwise finishing adds a new Path Mask
  at the end of the clip's effects, with the edge a Path Mask from Effects
  starts with, and selects it.
- **Click for a corner, drag for a curve.** A drag places the point where
  it began and pulls its out handle to where it ends, with the in handle
  mirrored, as pen tools usually work. A drag of under 3 pixels is a click.
- **Finishing.** Clicking within 8 pixels of the first point, or Enter,
  closes the path once it has 3 points; the 16th point closes it too, as a
  path holds no more. Backspace or Delete takes back the last point and
  Escape abandons the drawing; while drawing, these keys go to the drawing
  rather than the timeline. Selecting another clip or playing ends it.
- **One undo, nothing before.** Points placed while drawing are not saved;
  the finished path is one "Draw mask" edit.
- **While drawing** the other mask handles and the track buttons are
  hidden, so every click on the picture places a point.
- **Refused:** redrawing a Path Mask whose points are keyframed, since the
  number of points may change and keyframes name points by place; the
  button is greyed and says why.

### Masks, step 8: moving several points

Resolved 2026-12-09; the user chose moving several path points next:

- **Selecting.** A click on a path point selects it alone; Shift-click
  adds it to the selection or takes it out. Dragging a box on the picture
  (starting off the points and handles) selects the points inside;
  Shift adds them to the selection. A click on the picture clears it.
  Selected points are drawn larger and lighter.
- **Moving.** Dragging a selected point moves every selected point by the
  same amount, with their handles, as one "Move mask points" edit.
  Dragging a point that is not selected selects it and moves it alone,
  as before. On a keyframed path each moved number gets a keyframe at the
  playhead, as step 5 describes.
- **Zoomed in.** When the picture is zoomed past the monitor, dragging it
  pans the view, so the box is not offered; Shift-click still selects.
- **Kept with its path.** The selection belongs to one path and is
  dropped when a point is added or removed, or another clip or mask is
  shown.

### Masks, step 9: tracking scale and rotation

Resolved 2026-12-09; the user chose tracking scale and rotation next:

- **An option under the track buttons.** A Scale & Rotation tick box (just
  Scale for a Mask) sits under Track Backward and Track Forward. Unticked,
  tracking moves the mask as before. Ticked, it follows two points either
  side of the mask's centre instead of one: their midpoint moves the mask,
  how far apart they are scales it, and how the line between them turns
  turns it. The box stays as set until it is changed.
- **Where the two points go.** On a horizontal line through the centre,
  60% of the way to the mask's sides (at least 24 tracking pixels out),
  pulled in to stay clear of the picture's edges. A mask too close to an
  edge to fit them is refused with a message.
- **What is keyframed.** A Path Mask is moved, scaled and turned about its
  centre as a whole: every point's place and handles get keyframes, so
  curves keep their shape. Turning is square on screen, however wide the
  picture. A Mask's width and height are scaled; it has no angle setting,
  so it cannot turn, which is why its box says only Scale. Keyframes are
  thinned on position, scale and turn together: a frame is dropped when
  none of them would move a followed point by more than half a tracking
  pixel.
- **Anchored matching.** Matching each frame against the previous one
  rounds away movement of under a pixel a frame, which the points beside a
  slowly turning subject always have: a decoded test of a 0.3 radian turn
  and 20% zoom over a second measured 0.365 radians and 1.17. Each point is
  now matched against the frame where it was last anchored, anchoring again
  once it has moved 6 pixels or after 10 frames (or from the previous frame
  when the anchor no longer matches). The same test now measures 0.311
  radians and 1.203. This applies to tracking position alone too.
- **Similarity only.** Perspective, skew and different scales across and
  down are not tracked; a planar tracker would be needed for them. (Added
  since; see "Planar tracking".)

### Masks, step 10: several shapes in one mask

Resolved 2026-12-09; the user chose several shapes per mask next:

- **One Path Mask, several shapes.** A Path Mask's points (still 16 at
  most) can be split, in order, into up to 4 closed shapes of at least 3
  points each. Each shape adds to, cuts from (subtract) or intersects the
  shapes before it; the first always adds. So a ring is a large shape and
  a smaller one subtracted, without a second effect.
- **The split is structure, not a setting.** Like the number of points it
  is not among the keyframeable values, which stay feather, expansion,
  invert and six numbers per point. Existing keyframes on points keep
  working, and the split cannot be animated.
- **Edges per shape.** Feather and expansion apply to each shape's own
  edge; the shapes are then combined (add takes the larger coverage,
  subtract the smaller of what is kept and the shape's outside, intersect
  the smaller of the two) and invert turns the whole around.
- **Stored (schema v37).** A path mask of several shapes starts its
  stored numbers with a word naming the shapes, as in
  `shapes=add:4,subtract:3`; a one-shape mask is stored exactly as before,
  so older projects need no change. Scripting takes and returns `shapes` on
  `pathMask`, in all three SDKs, and leaves it out for one shape.
- **Built in two parts.** The first part is the model, rendering,
  storage and scripting; on the monitor a mask of several shapes shows each
  outline, and its points and handles can be dragged and selected. The
  second part, editing shapes in Studio, is step 11.

### Masks, step 11: editing shapes on the monitor

Resolved 2026-12-09, as the second part of step 10:

- **Points belong to their shape.** A click on an edge adds a point to the
  shape that edge belongs to, and a right-click removes a point from its
  shape; each shape keeps at least 3 points and the path 16 in all.
- **A shape bar for the selection.** When the selected points all belong
  to one shape of a mask of several, a bar on the monitor names it
  ("Shape 2 of 3"), offers Add, Subtract and Intersect (fixed to Add for
  the first shape, which always adds) and Remove Shape. Removing the first
  shape makes the next one first, so it adds. A mode change keeps the
  points, so it works on a mask whose points are keyframed; adding and
  removing points or shapes is refused there, as before.
- **Add Shape beside Redraw Mask.** It draws a further shape with the pen,
  limited to the points the path has room for, and adds it as Add; its
  points are then selected, so the bar offers its mode straight away. The
  pen shows the mask's present shapes faintly while drawing. Redraw Mask
  replaces every shape with the one drawn.
- **One undo each.** Every edit (adding or removing a point, changing a
  mode, removing or adding a shape) stores the points and shapes together
  as one undo step.

### Masks, step 12: refining edges, luma and colour masks, following a track

Resolved 2026-12-11; the user asked for object tracking, refine-edge
workflows and HSL/luminance mask integration:

- **Refine Edge.** A Masks effect that tidies the transparent edge the
  masks and keys above it in the stack leave: Choke (-20 to 20 sequence
  pixels; positive shrinks the edge one pixel a pass, negative spreads it),
  Soften (0 to 30 pixels of blur on the edge) and Contrast (0 to 1, which
  steepens a soft edge about half coverage). It works on the clip's alpha
  only, so it refines any mask, path mask or key above it, and a neutral
  setting adds no filters.
- **Luma Mask.** Keeps the clip only where its brightness is from Low to
  High (0 to 1), fading over Softness either side; Invert keeps everything
  else, and values between mix the two, as Mask's Invert does.
- **Colour Mask.** HSL Secondary's selection as a mask: the clip shows only
  near the key colour (hue, saturation, lightness, range and softness, as
  HSL Secondary's key). Its Effect Controls row has "Pick from Program",
  which arms the Program monitor's eyedropper for that effect, so the next
  click on the picture sets its key colour in one undoable step.
- **They combine.** Each of the three multiplies the clip's existing alpha
  (Refine Edge replaces it with the refined one), so they stack with Mask
  and Path Mask in either order: a luma mask limited to a shape is a Mask
  followed by a Luma Mask.
- **Following a tracked mask.** Motion in Effect Controls has "Follow Mask
  Below": the selected clip gets position keyframes that move it with the
  tracked mask on the nearest overlapping clip on a lower video track (the
  mask must have keyframes, such as Track Forward leaves). It keeps where
  the clip sits relative to the object at the playhead (or at the first
  tracked frame when the playhead is outside the track), keys every
  tracked time while the clip is on screen, replaces its position
  keyframes in that span, and is one undoable step. A label, sticker or
  blurred copy stays on the subject this way.
- **Stored and scriptable.** The three effects are stored like the other
  effects (`refine_edge`, `luma_mask`, `colour_mask`; no schema change) and
  are `refineEdge`, `lumaMask` and `colourMask` in the protocol and SDKs.
- Tested: the filters each effect compiles to; real exports where a 20
  pixel choke moves a hard mask's edge in and a -20 choke moves it out, a
  luma mask clears dark blue (and keeps it inverted) and a blue colour mask
  keeps blue (and clears it inverted); Follow Mask keyframes a clip half
  the frame to the right as the mask beneath moves, refuses a clip with no
  tracked mask beneath, and replaces its own keyframes when run again.

## Sound panel

Resolved 2026-12-09 under the standing instruction to work through the
panel checklist:

- **Clips are typed first.** As in the classic editing layout, an audio
  clip is tagged Dialogue, Music, SFX or Ambience, and the panel then offers
  controls that suit that type. The type is stored (schema v35), so the
  panel shows the same controls when the clip is selected again, and later
  features (lowering music under dialogue, loudness targets per type) know
  which clips are which. Untyped is the default and is not stored.
- **The type itself changes nothing.** It never alters the mix. The panel's
  controls (step 2) set ordinary, visible audio effects and clip gain (the
  high-pass filter, equalizer and compressor that already exist), so
  everything the panel does can also be seen and changed in Effect Controls
  and by scripts.
- **Built in steps.** Step 1 is the model, storage, engine command and
  scripting. Step 2 is the Studio panel.
- **Controls per type** (resolved 2026-12-09): Dialogue gets Reduce Rumble
  (high-pass filter), Clarity (equalizer) and Even Out Levels (compressor);
  Music gets Even Out Levels; SFX and Ambience get Reduce Rumble. Each has
  one Amount from 0 to 10 that sets the effect's settings together, so a
  beginner moves one slider and an editor can still fine-tune the settings
  in Effect Controls (the Amount then follows the effect's main setting).
  Unticking a control bypasses its effect rather than deleting it, so
  turning it back on keeps its place in the stack.
- Loudness matching to a target is now Match Loudness (see "Match
  loudness"), with a target per audio type. Dialogue now also has Reduce Noise (see "Noise reduction"), and music
  can duck under voice tracks from the mixer (see "Auto-ducking").

## Sequence tabs

Resolved 2026-12-09 under the standing instruction to work through the
panel checklist:

- **One open sequence.** Studio edits one sequence at a time, the one whose
  Timeline tab is in front. Every panel, edit, Program frame and export
  uses it; before this, Studio always used the project's first sequence.
- **The open sequence is view state.** Like the playhead, it is not saved
  in the project, so opening a project shows its first sequence. If the
  open sequence goes away (undo of New Sequence), the first one opens.
- **Tabs are sorted by name**, case ignored, because the project stores
  sequences by ID and has no order of its own.
- **Switching clears the selection and In/Out marks** and stops playback:
  they belong to the sequence being left. Track targeting is kept per
  track, so it comes back with the sequence.
- **New sequences copy the open one's frame rate and frame size** and start
  with one video and one audio track, named Sequence 01, 02 and so on.
- **Built in steps.** Step 1 is the tabs, the open-sequence lookup and New
  Sequence. Step 2 is engine commands to rename and delete a sequence, with
  scripting, and remembering the open sequence in view preferences.
- **Deleting a sequence** (step 2, resolved 2026-12-09) removes everything
  that belonged only to it, locked tracks included, since the user asked for
  the whole sequence to go. Imported media stays. Studio asks first, says how
  many tracks and clips go with it, and opens the first remaining sequence;
  Undo restores it. Deleting the last sequence is allowed: the project is then
  like a new one, and importing media makes a sequence again.
- **The open sequence is remembered with the saved workspace.** Saving the
  workspace for a project (Window › Workspaces › Save Layout, and Save As) records the
  open sequence, and reopening the project opens it again. Without a saved
  workspace the first sequence opens, as before.
- **Duplicating a sequence** (resolved 2026-12-09; the user chose to finish
  the sequence work next) copies everything stored for it, as a real copy:
  editing the copy never changes the original. Media is shared, not copied.
  The copy's IDs are derived from the new sequence ID (each original ID XOR
  it), so one command carries one new ID however large the sequence, and
  replay stays deterministic; a derived ID that is already taken refuses the
  command rather than overwriting. Studio names the copy "`<name>` Copy" (then
  "Copy 2" and so on), opens it, and needs no dialog; Undo removes it.
- **Nesting** one sequence inside another is recorded under "Nested
  sequences".

## Time remapping

Resolved 2026-12-09 under the standing instruction to work through the
panel checklist:

- **A remap reshapes time inside a clip.** A video clip may carry control
  points relating its timeline time to its source time, giving speed ramps
  and freeze frames within one clip. The first point is the clip's first
  frame and the last its last frame, so the clip keeps its length and
  footage; constant Speed still sets the overall length, and the remap
  decides how the source flows inside it. This keeps every neighbouring clip,
  link and transition where it was.
- **Forward only, 10% to 1000%.** Between two points the source plays at
  10% to 1000% speed, the same range as clip Speed, or holds a frame. A
  remap never plays backwards: Clip › Reverse already does that, rendered
  properly. At most 64 points.
- **Picture only.** As in the classic editing layout, linked audio is not
  remapped. Because the clip keeps its length, picture and sound still start
  and end together; inside the clip they drift apart, which is the expected
  result of a ramp.
- **Edits that change the clip's length or source range remove the remap**
  (trim, split, speed change), since the points no longer fit; Undo restores
  it. Moving, duplicating, copying and pasting keep it. A frame hold and a
  remap cannot be combined; the engine asks for one to be removed first.
- **Built in steps.** Step 1 is the model, validation, storage (schema v36),
  engine command and scripting. Step 2 is export and the Program monitor.
  Step 3 is the Studio controls.
- **Rendering** (step 2, resolved 2026-12-09). Each stretch between two
  points plays at one speed or holds one frame, so export renders it as an
  ordinary speed or hold segment: the same exact, frame-accurate path as clip
  Speed and Frame Hold, with no new filter. The Program monitor shows the
  remapped frame when paused, and during playback steps through each stretch
  at its own speed, with freezes shown like a frame hold. A dissolve that
  touches a remapped clip is refused at export, as for held clips, because
  dissolve handles assume one speed. The older single-track export path
  (which also ignores holds and effects) refuses remapped clips.
- **Studio controls** (step 3, resolved 2026-12-09). Effect Controls gains
  a Time Remapping section for the selected video clip rather than a speed
  graph drawn on the timeline clip: it reuses the panel's typed-value rows
  and is exact. "Add Point at Playhead" splits the stretch under the
  playhead without changing playback. Each stretch shows its speed; typing a
  whole percentage (10 to 1000) sets it, moving where the stretch's source
  ends so the next stretch (the one before, for the last) takes up the
  difference and the clip keeps its length and footage. Freeze holds a
  stretch on its first frame; Remove drops the point that ends it; "Remove
  Time Remap" plays the clip at its constant speed again. A change the remap
  cannot take is refused with the engine's reason. Every change is one
  undoable step. A draggable speed graph on the timeline may follow later.

## Transcription

Decided 2026-12-08; the user left the choice to me ("make the best choice
for me"):

- **Local, not cloud.** Speech is recognised on this computer by whisper.cpp
  (MIT-licensed), run as a separate `whisper-cli` executable as Prism runs
  FFmpeg. Media never leaves the machine. There is no account, key or
  per-minute cost, and it works offline. Accuracy depends on the model the
  user picks: larger models are slower and more accurate.
- **The model is the user's choice.** Studio asks for a ggml model file on
  the first Transcribe and remembers it (`speech-model.txt` beside the
  recent-projects list). Right-click Transcribe to change it.
  `PRISM_WHISPER_MODEL` overrides it. Prism downloads nothing on its own;
  an in-app download, if wanted, would be a separate, explicit action.
- **What is transcribed.** The sequence's audible mix, exactly as export
  would render it (mutes, solos, gain and effects), downmixed to 16 kHz
  mono. Cue times are therefore sequence times.
- **Cue placement.** whisper.cpp starts a cue at the start of the audio it
  was given even when the words come later. Prism trims each cue to the
  sound inside it (10 ms frames above -42 dBFS, padded by 0.15 s) and drops
  markers such as `[BLANK_AUDIO]`. A real test checks that speech starting
  2 s in gets a cue at about 2 s.
- **Result.** The cues replace the sequence's captions in one undoable step,
  like importing an SRT.
- **Choosing the language** (resolved 2026-12-11, picked as the
  recommended next step while the user asked for work to continue without
  choosing). Right-click Transcribe › Language offers Detect automatically
  (the default) and 17 common languages, from English to Yoruba; the choice
  is passed to whisper.cpp (`-l`) and remembered in `speech-language.txt`
  beside the model setting (an unknown saved value reads as automatic).
  The tooltip names it. whisper.cpp's English-only models (`*.en.bin`)
  cannot hear other languages, so with one of those and another language
  chosen, Transcribe refuses before starting and says to choose a
  multilingual model. Tested in the runtime: the list, the message, the
  refusal and reading the saved choice.
- **Open:** a word-level transcript view that edits the timeline, speaker
  labels, more languages than the menu lists, transcribing one clip or a
  source file rather than the sequence, and packaging `whisper-cli` with
  Prism (it needs the same audit as FFmpeg).

## Capture and Review panels

Decided 2026-12-09 by the user: Prism does not build Capture or Review.
Capture records from tape decks and cameras, which few editors need now;
media comes in through Import. Review would need a server to gather
reviewers' comments, which conflicts with Prism keeping projects local.
Sequence markers with comments remain the way to note changes on a
timeline. The panel checklist is complete without them.

## Nested sequences

Resolved 2026-12-09; the user chose to finish the sequence work with
duplicating and nesting:

- **A nest is media.** Nesting adds a media asset whose source path names the
  sequence (`prism-sequence:<id>`). Clips use it like any media, so inserts,
  trims, speed, links, copy and paste, storage and scripting need no special
  cases, and the storage schema does not change. Each sequence has at most
  one nest asset.
- **No loops.** A sequence may not contain itself, directly or through
  other nests; validation refuses the edit that would make one.
- **Deleting.** A sequence nested anywhere cannot be deleted until the clips
  that show it go; deleting a sequence with an unused nest removes the nest.
  Nests have no file, so they cannot be imported, relinked or proxied.
- **The nest's length is the inner sequence's.** Clips may use any range of
  it up to its end; export refuses a clip that shows past the end (step 2),
  rather than inventing black frames.
- **Rendering (step 2, resolved 2026-12-09).** Sequence export renders each
  nested sequence first with the same exact sequence export, at the nested
  sequence's frame size and the export's frame rate, to a temporary H.264
  file at 60 Mb/s with 320 kb/s audio, then points the nest at it; nests
  within nests render inside those exports. The renders are deleted when the
  export ends. This reuses the tested export path rather than compositing
  sequences recursively in every renderer; the cost is a second lossy
  encode, kept small by the high bitrate. Single-track and still-frame
  export, which do not run this pass, refuse nests.
- **Built in steps.** Step 1 is the model, validation, engine command and
  scripting. Step 2 is export. Step 3 is the Studio commands. Step 4 is the
  Program monitor showing a nest from a cached render.
- **Studio commands** (step 3, resolved 2026-12-09). Sequence › Insert
  Sequence at Playhead lists the other sequences; choosing one overwrites
  its whole length at the playhead on the targeted tracks, with sound when
  it has audio clips, nesting it first in the same undoable edit. A menu
  stands in for dragging a sequence onto the timeline, which the Project
  panel does not offer. Clip › Open Nested Sequence opens the sequence a
  nest clip shows. Nest clips and Project panel items are named after the
  sequence, and a nest is never "offline". Until step 4 the Program monitor
  says a nest plays in export instead of waiting on a frame that never
  decodes.
- **Program monitor** (step 4, resolved 2026-12-09). The monitor draws a
  nest from a render of its sequence, made by the same sequence export on a
  worker thread at the sequence's frame size and frame rate (20 Mb/s), and
  kept as `<project>.prism-cache/nests/<sequence>-<fingerprint>.mp4`. The
  fingerprint hashes everything the project stores that shapes the
  sequence, including the sequences it nests, so edits inside it make a new
  render while edits elsewhere reuse the old one; it is computed once per
  project revision. One render runs at a time; the monitor says when one is
  running or failed. Playback audio reads the same render, so a nest's sound
  plays once it is ready. This reuses the tested export path instead of
  compositing nested sequences live; the cost is a wait after each edit
  inside a nested sequence. Stale renders stay in the cache folder until it
  is cleared.

## Noise reduction

Resolved 2026-12-10; the user chose noise reduction next:

- **A fourth audio clip effect.** Noise Reduction turns down steady
  background noise (hiss, hum, air conditioning, room tone) wherever the
  sound does not cover it. It has two settings: Reduction, the most the
  noise is turned down (0 to 40 dB, default 12), and Sensitivity, how far
  above the noise floor a sound still counts as noise (0 to 20 dB,
  default 6). Both keyframe like any audio effect setting.
- **No noise profile to capture.** Professional tools often ask for a
  stretch of noise alone to learn from. Prism finds the noise itself: the
  sound is split into seven bands (a shelf below 150 Hz, bells an octave
  apart from 300 Hz to 4.8 kHz, a shelf above 9.6 kHz), and each band's
  noise floor is the lowest level it has had in the last 1.5 s, as in the
  gaps between words (minimum statistics). A band within Sensitivity of
  its floor is turned down by Reduction, through a shelf or bell filter on
  that band; a band well above it passes unchanged. So nothing needs
  selecting first, and the noise is followed if it changes.
- **Gentle on the sound.** A band opens in about 5 ms and closes over about
  60 ms, so word onsets are not clipped and the noise does not flutter.
  A band beside an open one is held at least 70% open, since the sound
  masks noise there and a full cut would dull the sound through the
  filter's skirt. With Reduction at 0 the sound is untouched.
- **Time-domain, like the other effects.** It runs in the shared mix, so
  playback and export hear the same, and it restarts with the rest of the
  clip's chain every 2 s after 1 s of pre-roll, which is longer than it
  needs to find the floor, so block splits and seeks give identical
  samples. A spectral (FFT) denoiser removes more noise inside the sound,
  but needs look-ahead and buffering the mix does not have; it is left
  open.
- **In the Sound panel.** Dialogue clips get Reduce Noise: Amount 0 to 10
  sets Reduction from 0 to 30 dB at the default Sensitivity.
- **Stored** as `noise_reduction` in the audio effect table, with no schema
  change, as new effect kinds have been before. Scripting:
  `{"type": "noiseReduction", "reductionDb", "sensitivityDb"}`, both
  optional, in all three SDKs.
- **Open:** spectral noise reduction with a learned profile, and removing
  clicks. Mains hum has its own effect (see "Hum removal").

## Auto-ducking

Resolved 2026-12-10; the user chose auto-ducking next:

- **Set per track, in the mixer.** A track is marked Voice, or set to Duck
  under voice, in its strip's FX menu. Ducking acts on whole tracks
  because music and dialogue normally sit on their own tracks, and it
  needs no clip typing first. The Sound panel's Dialogue type does not
  mark a track; a voice-marked track counts wherever its clips came from.
  A track cannot be both, since it would duck under itself.
- **Three settings.** Depth, how far the track is turned down while speech
  plays (1 to 40 dB, default 12); Threshold, the voice level that counts
  as speech (-70 to -10 dBFS RMS over 10 ms, default -40); and Fade, how
  long the level takes to fall and to rise (10 to 2000 ms, default 250).
- **What counts as speech.** The voice tracks are summed before their
  faders (after their clip effects, stereo width and polarity) and
  measured as mean power over 10 ms ticks aligned to the timeline. So a
  voice track with its fader down still ducks the music, which lets an
  editor hear the bed alone as it will sound under the voice. A muted
  voice track does not duck anything. Soloing a ducking track keeps the
  voice tracks working as keys, silent, so the solo sounds as it does in
  the mix; export of a single track does the same.
- **The shape.** The level starts falling one Fade before speech, so the
  first syllable is already over a lowered bed; it stays down through
  speech and for 250 ms after it, so pauses between words do not make the
  bed pump; then it rises over one Fade. The attenuation in dB follows
  that ramp linearly. Each frame's gain depends only on the voice from
  250 ms plus one Fade before it to one Fade after it, so, like the track
  limiter, playback and export give the same samples however the mix is
  split into blocks.
- **Where in the chain.** After the track limiter and before the track
  fader and pan.
- **Stored** in `track_audio` (schema v38: `voice` and three nullable
  `duck_*` columns; older projects open with no voice tracks and no
  ducking). Scripting: `setTrackDucking` with `voice` and `ducking`
  (`depthDb`, `thresholdDb`, `fadeMs`, each optional), in all three SDKs;
  snapshots carry `voice` and `ducking` when set.
- **Open:** choosing which voice tracks key which ducking tracks (every
  voice track keys every ducking track now), ducking under a bus, and
  writing the ducked level into editable gain keyframes.

## Hum removal

Resolved 2026-12-10; the user chose hum removal next:

- **A fifth audio clip effect.** Hum Removal cuts the steady buzz that
  mains power puts into recordings: a narrow notch at the mains frequency
  and at each multiple of it, since hum is rich in harmonics. Noise
  Reduction only turns hum down between the sound; this removes it under
  the sound too, because the notches are too narrow to hear on music or
  speech.
- **Three settings.** Frequency (40 to 70 Hz, default 50; 60 in the
  Americas and parts of Asia, and fine-tunable for a recording whose
  clock ran slightly off), Harmonics, how many notches (1 to 8, default 4;
  rounded when keyframed), and Reduction, the cut at the centre of each
  (0 to 60 dB, default 30). All three keyframe.
- **Notch width.** Each notch is 4 Hz wide at -3 dB, at every harmonic and
  any depth. A plain cut bell filter's skirts widen as it deepens (by the
  inverse of its gain), which would dull the low end; its Q is narrowed by
  the same factor to keep the width fixed. Measured: notches at 50 to
  200 Hz change 75 Hz by under 1 dB and 250 Hz by under 0.1 dB.
- **Same chain as the other effects.** Biquads in the shared mix, so
  playback and export match and block splits give identical samples.
- **Not in the Sound panel yet**: its controls follow the clip type, and
  hum depends on where the recording was made rather than what it is.
- **Stored** as `hum_removal` in the audio effect table, with no schema
  change. Scripting: `{"type": "humRemoval", "frequencyHz", "harmonics",
  "reductionDb"}`, each optional, in all three SDKs.
- Finding the hum frequency automatically is Find Hum in the Sound panel
  (see "Hum detection").

## Loudness matching

Resolved 2026-12-10; the user chose loudness matching next:

- **On export, for the whole mix.** The Export panel's Loudness row offers
  Off (the default; the mix is exported as it is), Web (-14 LUFS, for
  streaming and podcast platforms) and Broadcast (-23 LUFS, EBU R128). With
  a target chosen, export renders the mix, measures its integrated
  loudness (BS.1770 / EBU R128, gated) and true peak, and scales every
  sample by one gain to reach the target. Nothing in the mix changes shape:
  no limiter or compressor is added.
- **Peak ceiling.** The gain never lifts the true peak above -1 dBTP. A
  mix too peaky to reach the target is exported as loud as the ceiling
  allows, and the measurement says so.
- **True peak** (added next, at the user's choice). The ceiling applies to
  the BS.1770 true peak rather than the sample peak: the signal is
  oversampled 4x with a 12-tap-per-phase windowed-sinc interpolator, which
  finds peaks between samples (up to about 3 dB above them; a quarter-rate
  sine sampled off its crests reads 0 dBTP within 0.3 dB, though its
  samples sit at -3 dBFS). Converters and AAC encoding reproduce those
  peaks, so a sample-peak ceiling could still clip after export. The
  Measure result reads "true peak … dBTP"; a capped real `FFmpeg` export
  decodes with its true peak at the ceiling (±0.3 dB).
- **Measure.** The panel's Measure button runs the same measurement on a
  worker thread and shows the loudness, the peak and the gain export will
  apply. A measurement is dropped when the target changes, and reports
  "measure again" when the sequence was edited while it ran.
- **Same samples as export.** Measuring renders the mix through the shared
  renderer exactly as export does, so the gain shown is the gain applied
  (tested with real FFmpeg: a Web export decodes to -14 ±0.3 LUFS, and a
  capped export's decoded true peak sits at its ceiling).
- **Silent or audio-free sequences** are left alone.
- **Custom targets** (added later, at the user's choice): see "Custom
  export target".
- True peak in the Mixer's live meter: see "Mixer loudness meter". Script exports take loudness targets: see
  "Loudness in scripts".

## Mixer loudness meter

Resolved 2026-12-10; the user chose a mixer loudness meter next:

- **A Loudness strip beside the Mix strip** in the Audio Track Mixer shows
  the EBU R128 loudness of what is playing, in LUFS: momentary (the last
  0.4 s), short-term (the last 3 s, or all of it while less has played)
  and integrated (gated, since playback started or last jumped). A dash
  means silence or not yet enough audio.
- **What is measured.** The output exactly as it goes to the speakers,
  after master gain, measured on the playback thread every 100 ms without
  allocating. Readings run up to about 85 ms ahead of what is heard, like
  the level meters.
- **Integrated** keeps the 400 ms blocks in a fixed histogram of 0.1 LU
  bins, as broadcast meters do, so memory stays fixed however long
  playback runs; it agrees with the exact export measurement within
  0.05 LU (tested). It starts again when playback starts or jumps.
- **Readings stay** after playback stops, so a play-through can be read
  afterwards.
- **Reset and target** (added next, at the user's choice): a Reset button
  starts the readings again, playing or not. Under Integrated the strip
  shows the Export panel's loudness target (Off, Web -14 or Broadcast
  -23) and how far integrated is from it: "On target" in green within
  1 LU, otherwise the signed gap in LU in amber. Export's own gain still
  decides the final level; the gap tells you how far it will move the mix.
- **Loudness range** (added next, at the user's choice): EBU Tech 3342
  LRA, how much the loudness varies. Short-term (3 s) loudness every
  100 ms, once 3 s have played, is gated at -70 LUFS and at 20 LU under
  its mean; the range is the 95th minus the 10th percentile of what
  remains. The Mixer's Loudness strip shows it under Integrated (from a
  fixed 0.1 LU histogram, within 0.2 LU of the exact value), and the Export
  panel's Measure result adds "range … LU" (exact; normalising does not
  change it). Tested on Tech 3342-style signals: 20 s at -20 then 20 s at
  -30 LUFS reads 10 LU within 1, a 5 LU step reads 5, and a steady level 0.
  To fit, the strip's export target is one line ("Target Web −14") with
  the gap under it.
- **True peak** (added next, at the user's choice): beside Range, the
  highest BS.1770 true peak of the output since playback started, jumped or
  was reset, in dBTP (the same 4x oversampled measurement export uses, run
  on the playback thread without allocating). It turns amber above the
  Export panel's true-peak ceiling (-1 dBTP when loudness is Off), where
  normalising would hold the gain back. Reset clears it. The strip is half
  as wide again as a track strip to fit Range and True peak side by side.
  Tested: a quarter-rate tone sampled off its crests reads its -6 dBTP
  peak, quieter audio keeps it, Reset clears it, and a hand-stepped
  playback session reports the played samples' true peak within 0.5 dB.
- **Loudness graph** (added next, at the user's choice): beside the
  Loudness strip, "Last minute" plots short-term (3 s) loudness every
  0.1 s of playback over the last 60 s, newest at the right, on a -50 to
  -5 LUFS scale with lines every 10 LU, and the Export panel's loudness
  target as a dashed amber line with its name. Readings follow playback
  frames, not the clock: pausing adds nothing, and a seek or jump of more
  than 2 s leaves a gap. Reset clears it. Tested: readings per 100 ms of
  playback from ~30 polls a second, pauses, gaps, the 60 s window, Reset,
  and the Mixer render.
- **Open:** a loudness-range target in export (it would need compression,
  not a single gain).

## De-esser

Resolved 2026-12-10; the user chose a de-esser next:

- **A sixth audio clip effect.** The De-esser softens sibilance, the harsh
  "s" and "sh" in speech, only while it is loud, so the rest of the voice
  keeps its brightness.
- **How it works.** A high-pass filter at Frequency feeds a detector with
  a 1 ms attack and 60 ms release (sibilants are short). While the
  detected level passes Threshold, a high shelf at the same frequency
  turns the top end down by 3 dB for every 4 dB over, up to Reduction.
  With no cut the shelf passes the input unchanged, so a quiet or dull
  recording is left exactly as it was.
- **Why a shelf.** Subtracting a filtered band from the input (a split-band
  de-esser) cut an 8 kHz tone by under 1 dB, because the filter shifts the
  band's phase. The shelf has no such loss: it reaches most of the cut
  just above Frequency (about 6 of 8 dB at 8 kHz with 6 kHz) and all of it
  an octave up.
- **Three settings.** Frequency (3000 to 10000 Hz, default 6000), Threshold
  (-60 to 0 dBFS, default -30) and Reduction (0 to 24 dB, default 8). All
  three keyframe.
- **Sound panel.** Dialogue clips get Reduce Sibilance: Amount 0 to 10 sets
  Threshold from -20 to -50 dBFS and Reduction from 0 to 12 dB, at 6 kHz.
- **Stored** as `de_esser` in the audio effect table, with no schema
  change. Scripting: `{"type": "deEsser", "frequencyHz", "thresholdDb",
  "reductionDb"}`, each optional, in all three SDKs.
- **Open:** listening to only the sibilance (a monitor of the detector).

## Reverb

Resolved 2026-12-11; picked as the recommended next step (the open item of
"Audio clip effects") while the user asked for work to continue without
choosing:

- **A seventh audio clip effect.** Reverb puts a clip in a room: the dry
  sound with a tail mixed under it, for voice-over that sounds too close or
  a sound effect that needs a space.
- **How it works.** Freeverb's design (Schroeder and Moorer): per channel
  eight comb filters with a low-pass in their feedback, in parallel, then
  four allpass filters in series, the right channel's delays 23 samples
  longer for width; delays are Freeverb's 44.1 kHz tuning scaled to 48 kHz.
  Both channels hear the sum of left and right.
- **Rooms, not halls.** Clip effects restart every 2 s after a 1 s
  pre-roll so a sample depends only on its position (see "Audio clip
  effects"); a tail longer than the pre-roll would step at each restart.
  Size is therefore capped: the tail falls 60 dB in about 0.4 s at size 0
  and 0.9 s at size 1, and a second on the largest is 72 dB down. Halls
  and plates would need a longer pre-roll or a different restart scheme.
- **Three settings.** Size (0 to 1, default 0.5), Damping (0 to 1, default
  0.5; how fast the tail loses its highs) and Mix (0 to 100 %, default 20;
  0 leaves the sound exactly as it was). All three keyframe.
- **The tail stops at the clip's end**, like every clip effect: the room
  rings on inside the clip, not past it. Extend the clip over silence for
  a longer ring-out.
- **Not in the Sound panel**: a room is a creative choice rather than a
  clean-up. It is in the Effects browser and Effect Controls.
- **Stored** as `reverb` in the audio effect table, with no schema change.
  Scripting: `{"type": "reverb", "size", "damping", "mix"}`, each optional,
  in all three SDKs.
- Tested: the largest room falls over 70 dB within the pre-roll and a
  smaller room sooner; Mix 0 is bit-exact dry; damping darkens the tail;
  a burst rings on after it stops and is gone a second later; the full
  chain with the largest room gives identical samples for any block split
  or seek and an inaudible restart; a real export rings on after a tone;
  the protocol and SDKs parse and refuse settings.
- **Open:** a ring-out past the clip's end, and longer spaces.

## Loudness in scripts

Resolved 2026-12-10; the user chose loudness targets for script exports
next:

- **On each recipe export.** An export in a recipe's answer may carry
  `loudness`: `"web"` (-14 LUFS), `"broadcast"` (-23 LUFS), or a custom
  `{"lufs": -40 to -5, "truePeakDbtp": -12 to 0}` (ceiling default -1). The
  CLI exports that sequence with the same normalisation as Studio's Export
  panel: one gain for the whole mix, never past the true-peak ceiling.
- **Checked first.** Like presets, every target is validated before the
  recipe's transaction applies, so a bad target changes nothing.
- **SDK helpers.** Python `export_request`, JavaScript and TypeScript
  `exportRequest` build an export and check its target; TypeScript types it
  as `LoudnessRequest`.
- **Podcast Cleanup** gains `normaliseExport` (default off): its export is
  normalised to its `targetLufs`, the level it already sets each speaker
  to. Tested on real media: an export at -20 LUFS decodes within 0.5 LU.
- **CLI** (added next, at the user's choice): see "CLI export loudness".

## CLI export loudness

Resolved 2026-12-10; the user chose loudness for CLI exports next:

- **A new `export-sequence` command.** The CLI's existing export commands
  write one track (`export-track`, `export-preset-track`) or one video and
  one audio track (`export-video-audio`); none exported a whole sequence,
  so loudness had nowhere to go. `export-sequence --project --sequence
  --preset --output --ffmpeg --ffprobe` runs the complete-sequence exporter
  that Studio and recipes use.
- **`--loudness web|broadcast|<LUFS>`** normalises the mix as Studio's
  Export panel does, and **`--true-peak <dBTP>`** sets the ceiling (default
  -1; it needs `--loudness`). Out-of-range or non-numeric values are
  refused before anything is read.
- **It reports** the measured loudness, true peak, loudness range, the gain
  and the result, and says when the ceiling held the gain back.
- Tested through the binary on real media: `--loudness -20 --true-peak -2`
  decodes within 0.3 LU of -20 LUFS.

## Custom export target

Resolved 2026-12-10; the user chose a custom target in Studio next:

- **A fourth Loudness choice, Custom,** after Off, Web -14 and Broadcast
  -23 in the Export panel. It shows two fields: the integrated loudness
  (-40 to -5 LUFS, default -16, the common podcast level) and the
  true-peak ceiling (-12 to 0 dBTP, default -1), dragged or typed in 0.1
  steps. The ceiling text under the choices follows the target in use.
- **Changing either value** drops any measurement in progress or shown,
  as changing the target does. Values outside the ranges are refused.
- **Remembered per project** with the rest of the view (Off is the
  default; older view files load with Off and the default Custom values).
  The custom values stay while another target is chosen.
- **The Mixer's Loudness strip** names it "Target Custom -16" and measures
  the gap from the custom level.

## Export loudness report

Resolved 2026-12-10; the user chose a loudness report for exports next:

- **A text file beside the export**, `<name>.loudness.txt` (for
  `Episode.mp4`, `Episode.loudness.txt`): the file it describes, the
  target and true-peak ceiling, what the mix measured (integrated LUFS,
  true peak, loudness range), the gain applied, and the result, with a
  note when the ceiling held the gain back. Plain text, so it can travel
  with a deliverable as proof of its level.
- **Only for normalised exports with audio.** It reports the
  normalisation, so it needs a loudness target; a silent mix is reported
  as silent and left alone.
- **Asked for, not automatic.** Studio's Export panel has "Write a
  loudness report beside the file" under the loudness target (remembered
  with the project view); the CLI's `export-sequence` takes
  `--loudness-report` (with `--loudness`).
- **Never replaces a file.** Like the caption sidecar, an existing report
  refuses the export before any work starts.
- **What it measures.** The numbers are export's own measurement of the
  mix before AAC encoding (BS.1770 / EBU R128), the same as the Measure
  button and the CLI's summary line.
- Tested: the report's text (including held and silent mixes) and when it
  is written or refused; real `FFmpeg` exports through the library, the
  CLI binary and the Studio vertical-short journey.
- **Recipe exports** (added next, at the user's choice): an export may set
  `"loudnessReport": true` beside its `loudness` (SDK `export_request(...,
  loudness_report=True)` / `exportRequest({..., loudnessReport: true})`).
  It is checked before the transaction applies: without a target, or with
  a report file already there, the run changes nothing. Podcast Cleanup
  gains a `loudnessReport` input (with `normaliseExport`); tested on real
  media, its report names the export and the -20 LUFS target.

## Limiter on export

Resolved 2026-12-10; the user chose a limiter for loudness normalisation
next:

- **Optional, off by default.** Studio's Export panel has "Limit peaks to
  reach the target" under the loudness target (remembered with the project
  view); the CLI's `export-sequence` takes `--limit` (with `--loudness`).
  Without it, normalising is one gain as before.
- **What it does.** When the true-peak ceiling would hold the gain back,
  export applies the full gain and a true-peak limiter turns the brief
  peaks down instead. The limiter looks 2 ms ahead (the gain falls before
  each peak), finds peaks between samples with the same 4x oversampling as
  the meter, turns both channels down together, and recovers over about
  80 ms. It keeps 0.1 dB under the ceiling for its own smoothing.
- **At most 12 dB of limiting.** A mix that would need more is held back
  by the ceiling as without the limiter (the report says so).
- **Still reaches the target.** Limiting peaks also lowers the loudness a
  little, so export tries the gain, measures the limited result and
  corrects (up to four trial passes over the rendered mix, before
  encoding) until it is within 0.05 LU of the target.
- **Reported.** The Measure result says how far the limiter will turn
  peaks down; the CLI summary notes `(peaks limited by up to … dB)`; the
  loudness report adds a "Limiter:" line and the result's measured
  loudness.
- Tested: the limiter holds a +3.9 dB burst under -1 dBTP, leaves quieter
  audio untouched and gives the same output however input is split; the
  plan's limits; and a real `FFmpeg` export of a tone with 24 dB bursts,
  which a Web export without the limiter holds below -16 LUFS, reaching
  -14 within 0.5 LU with its decoded true peak under -0.7 dBTP.
- **Recipe exports** (added next, at the user's choice): an export may set
  `"limiter": true` beside its `loudness` (SDK `export_request(...,
  limiter=True)` / `exportRequest({..., limiter: true})`), checked before
  the transaction applies (it needs a target). Podcast Cleanup gains a
  `limitPeaks` input (with `normaliseExport`); its real-media test exports
  with it on and still decodes within 0.5 LU of -20 LUFS.

## CLI loudness measurement

Resolved 2026-12-11; picked as the recommended next step while the user
asked for work to continue without choosing:

- **`measure-loudness`**, a separate command rather than an
  `export-sequence --dry-run`, since it takes no preset or output. It
  takes `--project`, `--sequence`, `--ffmpeg` and `--ffprobe`, renders the
  full mix through the export renderer (`measure_sequence_loudness`) and
  prints integrated loudness, true peak and loudness range. It writes
  nothing.
- **Optional target.** `--loudness`, `--true-peak` and `--limit` take the
  same values as `export-sequence` and add a second line: the gain an
  export to that target would apply and the loudness it reaches, noting
  when the ceiling holds it back or the limiter turns peaks down.
- Tested: option parsing (duplicates, unknown options, `--limit` or
  `--true-peak` without `--loudness`, out-of-range targets), the printed
  text, and with real FFmpeg that it reports the same measurement as
  `export-sequence --loudness` on the same project.

## Hum detection

Resolved 2026-12-11; picked as the recommended next step (the open item
of "Hum removal") while the user asked for work to continue without
choosing:

- **Find Hum in the Sound panel**, under Match Loudness, for any selected
  unlocked audio clip, typed or not. Hum Removal stays out of the typed
  controls, since hum comes from where a clip was recorded, but finding it
  is a one-click job a beginner can do.
- **What it listens to.** Each clip's source as the mix decodes it, with
  its gain but without its effects (so a Hum Removal already on it does not
  hide the hum) and without track or master controls, for up to its first
  30 seconds (`prism_export::detect_clip_hum`), on a worker thread.
- **How** (`prism_audio::HumDetector`). The audio is mixed to mono and
  averaged down to 2 kHz, Hann-windowed, and Goertzel filters read the power
  at the first four harmonics. For each of 50 and 60 Hz the exact line is
  searched 1.5 Hz either side in 0.05 Hz steps (recordings whose clock ran
  slightly off hum slightly off), scoring each harmonic against the level a
  few hertz around it; the family standing higher wins. Hum is found when
  at least two harmonics stand 10 dB above their neighbours: one alone
  could be a held note. Under a second of audio is not judged.
- **What it does.** A clip with hum gets a Hum Removal at the end of its
  stack, at the found frequency (to 0.05 Hz), at least 4 harmonics (more if
  more were heard) and 30 dB. A clip that already has one has it retuned
  and turned on, keeping its reduction. A keyframed frequency or harmonics
  is left alone, as is a clip with no room for another effect, and the
  panel says so. All the changes are one "Remove Hum" step; a result for a
  project that changed meanwhile is not applied.
- Tested: the detector on synthetic speech-like noise (50, 60, 49.6 and
  60.4 Hz found within 0.06 Hz; clean, short and silent audio have none);
  real decoding (60.3 and 50 Hz found, the latter through a 60 dB Hum
  Removal already on the clip; clean audio has none); the panel's add,
  retune, keyframed, full, stale and undo paths; its render and button;
  and the podcast journey, where neither speaker has hum although the
  host's voice sits on 120 Hz, a 60 Hz harmonic.
- **Open:** listening to what was removed, and finding other steady tones
  (a whine at a fixed frequency).

## Match loudness

Resolved 2026-12-11; picked as the recommended next step while the user
asked for work to continue without choosing:

- **In the Sound panel, for any audio clip.** "Match Loudness" sits under
  the type buttons: a target (-40 to -5 LUFS, default -23, EBU R128's level
  and a common one for dialogue before the mix) and a Match button. It
  works on every selected unlocked audio clip, typed or not.
- **Each clip on its own.** A clip is measured as it plays by itself: its
  source through its effects, gain automation and fades, through the same
  renderer as export, but without track gain, pan, master gain, ducking,
  mute or solo (`prism_export::measure_clip_loudness`). Other clips do not
  leak in, even when they overlap it.
- **Clip gain does the matching.** A clip without gain keyframes gets one
  gain at its start; a clip with gain keyframes has every one scaled by
  the same amount, so its automation keeps its shape. Gains stop at the
  4x (+12 dB) audio gain limit, and the panel says when one did. Silent
  clips are left alone.
- **On a worker thread, one undoable step.** Measuring decodes media, so
  it runs in the background (Match turns into Cancel); the result applies
  only if the project did not change meanwhile ("The clips changed; match
  again"). All the gains land as one "Match Loudness" step.
- Tested: the measurement on real media (two overlapping tones 18.06 dB
  apart, unaffected by track gain, master gain, mute and another track's
  solo, and 6.02 dB down at half clip gain); the panel's commands, gain
  scaling, the +12 dB limit, silent clips, stale results and undo; the
  Sound panel render; and the podcast journey, where the guest's clip is
  matched to -20 LUFS and measures within 0.5 LU of it.
- **A target per audio type** (resolved 2026-12-11, also picked as the
  recommended next step). Each type keeps its own target, starting where
  those sounds commonly sit in a mix: Dialogue -23 LUFS, Music -27 (beds
  under the voice), SFX -25, Ambience -30 (room tone well under it), and
  untyped clips -23. The panel's field shows and edits the target for the
  type the panel is showing, named beside the Match button. Matching a
  mixed selection takes each clip to its own type's target, and the panel
  then says "Matched N clips to their types' targets". The targets are
  saved with the project view (`matchTargets`, each -40 to -5 LUFS;
  older views get the defaults).
- Tested also: editing one type's target leaves the others alone and
  survives saving and reopening the view; invalid saved targets are
  refused; the mixed-target summary.
- **Target presets** (resolved 2026-12-11, the recommended next step).
  A "Targets" row under the field offers Broadcast (the defaults above,
  dialogue at EBU R128's -23) and Web (every type 7 LU louder: dialogue
  -16, Music -20, SFX -18, Ambience -23, as streaming and podcasts commonly
  play). Choosing one sets all five targets (`sound.match_preset.<name>`);
  the row highlights the preset the targets currently equal, so after a
  hand edit neither is lit. Tested: unknown names are refused, Web sets
  every target and Broadcast restores the defaults.
- **Open:** user-saved target presets.

## Faster shuttle

Resolved 2026-12-11, picked as the recommended next step while the user
asked for work to continue without choosing:

- **Doubling, as in other editors.** Pressing L while playing forward, or J
  while playing backward, doubles the speed: 1×, 2×, 4×, 8×. A further
  press says "Already at the fastest shuttle speed (8×)". J while going
  forward, or L while going backward, turns round at normal speed; K stops.
- **Picture only above normal speed.** The mix engine plays forward at
  normal speed, so forward 2× and faster, like backward play, moves the
  playhead on the clock and asks for each frame once the previous one has
  arrived, without sound. Pitch-corrected fast audio would be a separate
  change in the mix engine. (Since #586 the shuttle plays sound,
  tape-style: see "Shuttle sound (#586)".)
- **Ends.** A shuttle stops at the start or end of the sequence; starting
  one there is refused ("Already at the start" or "Already at the end").
- **Tested** in the offscreen workspace journey: L, L reaches 2× and moves
  the playhead forward; two more presses reach 8×
  and a fifth is refused; J turns round; J again plays backward at 2×.

## Effect library

Resolved 2026-12-11; the user asked for a broader effect library:

- **Fourteen more video effects**, grouped in the Effects browser as
  editors group them (Blur & Sharpen, Distort & Transform, Stylize, Masks,
  Colour) so a search for a group finds its members: Invert, Posterize,
  Mosaic, Directional Blur, Tint, Flip, Crop, Find Edges, Emboss, Lens
  Distortion, Gamma Correction, Corner Pin, Vibrance and Chromatic
  Aberration. With the three mask effects of "Masks, step 12" the browser
  lists 32.
- **One renderer.** Each compiles to FFmpeg filters shared by preview,
  playback and export, scaled by the picture's pixel scale where a setting
  is in pixels. Crop and Corner Pin leave transparency where the picture
  was, so the tracks beneath show through.
- **Settings and keyframes as before.** Every setting has a range, shows in
  Effect Controls, can be keyframed and is stored in the existing effect
  table (no schema change).
- Tested: every effect round-trips through storage and the protocol with
  its defaults; a real export of a moving test pattern where each effect
  changes the frame (the smallest change, Posterize, is still clear).

## Keyframe graphs

Resolved 2026-12-11; the user asked for bezier and velocity graphs and
property filtering in Effect Controls:

- **Custom eases.** A keyframe's outgoing ease can be a bezier curve with
  two handles, each 0 to 1 of the segment's time and value change and kept
  to thousandths. Playback, export and audio gain evaluate it the same way.
  It is stored beside the keyframe (schema v39); older projects keep their
  built-in eases, and an older Prism reading a newer project sees Ease In
  and Out.
- **The Graph section.** Under the keyframes in Effect Controls: the chosen
  property's value across the clip with its keyframes (a click picks one),
  its velocity, and an ease editor whose two handles drag. Releasing a
  handle saves the ease as one undoable step; the ease list offers
  "Custom".
- **Filtering.** A filter field narrows the effect stack to settings whose
  effect or name contains the words typed, and "Animated only" to settings
  with keyframes.
- **Scriptable.** `{"bezier": {"outX", "outY", "inX", "inY"}}` wherever an
  interpolation is taken (`docs/SCRIPTING_API.md`).
- Tested: the curve's ends and shape; storage round trips and the v38
  migration; the protocol; the offscreen workspace, where dragging the
  outgoing handle gives the first opacity keyframe a custom ease in one
  undo step.

## Title text styles and layers

Resolved 2026-12-11; the user asked for full text-style controls, graphics
layers, find and replace, and spell check in the Properties panel:

- **Text Style.** A title's Properties gain Italic, All Caps and
  Underline; Tracking (letter spacing, -0.2 to 1 em, shown in thousandths);
  Leading (0.5 to 3 times the line height); an Offset from the usual place
  (each -100% to 100% of the frame); and a drop Shadow with colour,
  distance (0 to 200 px), angle and softness (0 to 50 px). Apply Title
  saves text and style together as one undoable step. The style is stored
  beside the title (schema v40) and removed with it.
- **Drawn the same everywhere.** Preview, Program title editing and export
  draw styled titles with one renderer: one coverage mask for the whole
  title, the shadow (shifted and blurred) first, then any stroke, then the
  fill. Preview at reduced resolution scales the shadow with the picture.
- **Layers.** The Title section lists the sequence's titles, top of the
  list drawing on top, with those at the playhead marked; a click chooses
  one to edit.
- **Find and Replace in Properties.** The Text panel's Replace All, here
  too, across every title and caption as one undoable step, with Match
  Case (on by default, as Replace All has always matched case).
- **Spelling, on this computer.** Words in titles and captions are checked
  against the system word list (`/usr/share/dict/words`) and your own
  dictionary (`spelling-dictionary.txt` beside the recent projects list).
  Plain forms count ("titles", "fading", "stopped", "cities"), as do
  contractions; words in capitals are skipped as acronyms. Unknown words
  are listed with where they are and "Add to Dictionary". Without a system
  word list, spell check says it is unavailable rather than flag every
  word. Nothing leaves the computer.
- **Scriptable.** `setTitleStyle` (`docs/SCRIPTING_API.md`).
- Tested: the renderer (each style moves or marks what it should, and an
  export where a styled title's violet shadow appears and the plain one has
  none); storage round trip and the v38 migration; the protocol and SDKs;
  and the offscreen workspace, where a style applies with the text in one
  step, an out-of-range style is refused, Add to Dictionary clears a word
  and Replace All without matching case fixes a typo in one undoable step.
- **Found on the way.** Compositing white over partly covered white could
  round to just above 1 and be refused; the compositor now clamps rounding.
  And each line used to be drawn whole (background, outline, letters)
  before the next, so a lower line's background box dimmed the bottom of
  the line above; every background is now drawn first. The title export
  golden frame changed by those few pixels.

## Metadata sets

Resolved 2026-12-14:

- **Yours, in every project.** A metadata set is a name and a list of
  Metadata panel fields, kept in `metadata-sets.json` beside the
  recent-projects list (up to 20 sets of up to 64 fields). The built-in
  All, Camera, XMP and Logging sets stay and their names cannot be reused.
- **Fields by label.** A set names fields as the panel labels them: file
  and stream details ("Codec", "Frame size"), the logging fields
  (Description, Scene, Take, Notes, Label) and custom schema fields such as
  `client:shot`. The Sets… editor offers the selected media's fields plus
  every custom field in the project.
- **A set only shows.** Choosing your own set lists its fields read-only, in
  panel order with their section headings; logging fields are edited in the
  Logging or All set.

## Writing metadata to media

Resolved 2026-12-14:

- **Sidecars, never the media.** Prism does not rewrite media files. Write
  XMP Sidecar saves the selected asset's applied logging fields as
  `<name>.xmp` beside it, the sidecar Premiere, Bridge and Lightroom read.
- **Standard properties first.** Description is `dc:description`, scene
  `xmpDM:scene`, take `xmpDM:takeNumber` when it is a whole number (always
  also `prism:take`, as typed), notes `xmpDM:logComment`, the label
  `xmp:Label` (its colour name) and custom schema fields a bag in Prism's
  `urn:prism-editor:xmp:1.0` namespace.
- **Another app's sidecar is left alone.** Prism replaces only a sidecar it
  wrote (one using its namespace), atomically; any other `.xmp` file there
  is reported and kept.
- **Read back for display.** The Metadata panel's XMP set lists the simple
  properties of a sidecar it finds (up to 1 MB) under "XMP sidecar".
  Read XMP Sidecar brings a sidecar's values into the logging fields; see
  "Reading XMP sidecars (#732)".

## Moving markers

Resolved 2026-12-14:

- **Drag a flag.** Dragging a sequence marker's flag along the timeline
  ruler moves it to the frame under the pointer when it is let go; a violet
  line shows where it will land, and the playhead follows the marker.
- **Move to Playhead.** The Markers panel's Move to Playhead button, beside
  Rename and Delete, moves the selected sequence marker to the playhead. A
  clip marker moves on its source media to the source frame under the
  playhead on the clip it was selected on; with the playhead off that clip
  the move is refused, since the marker lives on the media, not the
  sequence.
- **One step, everything kept.** Each move is one undoable "Move marker"
  step (`MarkerCommand::Move`). Name, comment, duration and colour stay
  with the marker; sequence markers stay in time order.

## Filtering markers

Resolved 2026-12-14:

- The Markers panel's search matches clip markers as well as sequence
  markers, by name or comment.
- Show lists all markers, sequence markers only or clip markers only, and
  Colour lists only markers of one of the eight colours. Clear resets both.
- The search and filters last while Studio runs and are not saved with the
  project.

## Media intelligence search

Resolved 2026-12-14:

- **On this computer only.** Analyse Media (media right-click menu or the
  launcher) looks at the project's media with FFmpeg and, when a speech
  model is chosen, whisper.cpp. Nothing is uploaded and no account is
  needed, the same rule as transcription.
- **What it finds.** For pictures, three frames (10%, 50% and 90% through)
  reduced to 8 × 8 colour grids: the visual signature. From them come
  "dark" or "bright", "colourful" or "monochrome", and the main colour (red,
  orange, yellow, green, cyan, blue, purple or pink). For sound, the first
  ten minutes: "sound" or "silent", and with a speech model the words said
  and "speech".
- **Search finds it.** The Project panel's search matches those words and
  tags as well as names and logging fields, so "harbour" finds a clip where
  someone says it and "blue" a clip that is mostly blue. The Metadata
  panel's All set shows them under "Media intelligence".
- **Find Similar Visuals** lists the media whose signatures are closest to
  the selected media's (within 0.35 of the largest colour difference),
  nearest first, until Show All.
- **Kept beside Studio's settings.** Results are cached in
  `media-insights.json` (up to 5,000 files) by path, size and change time;
  a changed file is analysed again. Choosing a speech model later and
  analysing again adds the words to files analysed without them. Analysis
  runs in the background, one file at a time, and Analyse Media again
  cancels it.
- **Not done.** Recognising objects, faces or scenes by name would need a
  vision model; Prism ships none, so those searches are not offered.

## Saved libraries and credentials

Resolved 2026-12-15:

- **Saved libraries.** Save Library keeps a Nextcloud or `WebDAV`
  connection's name, HTTPS address and user name in `libraries.json`
  beside the recent-projects list (up to 32). Choosing one from the
  library picker fills the connection; Remove forgets it.
- **Favourites in every library.** Add Favourite keeps the folder being
  browsed in the saved library in use (up to 64 each); the Favourites menu
  opens one. Favourites must be inside their library's address.
- **Passwords stay out of files.** App passwords are never written to
  `libraries.json`. On macOS, Remember in Keychain keeps one in the login
  Keychain (service "Prism Studio WebDAV", account `user@host`); it is
  given to the `security` tool on its standard input as hex, so it never
  appears in a process list, and unticking or removing the library deletes
  it. Other systems keep the password only while Prism runs; Prism adds no
  credential-store dependency (operating rule 7).
- **What you may do.** Listings ask for Nextcloud's `oc:permissions` and
  the standard `current-user-privilege-set`, and each entry says "read
  only", "can edit" or "can share".
- **Sharing.** For entries the user may share, Copy Share Link creates a
  read-only public link with Nextcloud's sharing API and copies it.
  Changing other people's access, groups or expiry stays in Nextcloud
  itself: those settings belong to the server's administrators, not to an
  editor.

## Audio crossfades

Resolved 2026-12-15:

- **Three kinds, on audio cuts only.** Constant Power (equal-power sine
  curves, no dip in level between unrelated sounds), Constant Gain (linear,
  seamless when both sides are the same recording) and Exponential Fade
  (60 dB over the length, for a fade that sounds even). Cross Dissolve stays
  video only, and a crossfade cannot be put on a video cut.
- **Where they come from.** The Effects browser's Transitions tab lists them
  under Audio Transitions; Sequence > Apply Crossfade, the Effect Controls
  Crossfade button and the timeline menu add the default, Constant Power,
  when the selected clip is audio. Choosing another kind at a cut that has
  one replaces it in one undo step; choosing the same kind removes it.
- **Length and handles.** Like Cross Dissolve: up to 15 frames, no longer
  than either clip, centred on the cut when both sides have spare media,
  otherwise starting or ending at it. Each side plays on into its spare
  media under the other, so the clips are not shortened. With no media after
  the outgoing clip it fades out over silence.
- **Stored and scripted as transitions.** Project files (schema 45) store
  `constant_power`, `constant_gain` and `exponential_fade`; older projects
  open unchanged. Scripts and the CLI use `constantPower`, `constantGain` and
  `exponentialFade`. Playback and export mix them through the same mixer.

## Dip transitions

Resolved 2026-12-22 (issue #502, first part):

- **Two dips.** Dip to Black and Dip to White join two video clips at a
  cut: the outgoing clip fades into the colour, then the incoming clip
  fades up out of it. They use the same lengths, alignment and source
  handles as Cross Dissolve and replace one another (and a dissolve) at a
  cut in one undo step; choosing the one already there removes it.
- **One curve everywhere.** Export renders them with `FFmpeg`'s `xfade`
  `fadeblack` and `fadewhite`, mixed in RGB so black and white are exactly
  black and white (in limited-range YUV `xfade` dips past them). Program
  preview mixes with the same curve: with `p` the share of the transition
  still to come, the outgoing clip keeps `smoothstep(0.8, 1, p) * p`, the
  incoming clip has `(1 - smoothstep(0.2, 1, p)) * (1 - p)`, and the rest is
  the colour. Halfway through, about two thirds of the picture is the
  colour and none is the outgoing clip.
- **Where they come from.** The Effects browser's Transitions tab lists
  them under Video Transitions after Cross Dissolve, each with Apply to Cut
  for the selected video clip. Scripts use `dipToBlack` and `dipToWhite`,
  and the CLI `dip_to_black` and `dip_to_white`.
- **Saved** in projects (storage schema v56); older projects open
  unchanged.
- **Not yet.** Wipe, Push and Slide, and a choice of dip colour.

## Wipe, push and slide transitions

Resolved 2026-12-23 (issue #502, second part). Dip to Black and Dip to White
merged first as transition kinds (#514), so the moving transitions follow
them as kinds too:

- **Three kinds.** Wipe (an edge crosses the frame, revealing the incoming
  clip), Push (the incoming clip pushes the outgoing one off) and Slide
  (the incoming clip slides in over the outgoing one, which holds still).
  Each moves left, right, up or down (default left); a wipe's edge can be
  softened by 0 to 50 percent of the frame (default 0, a hard edge). They
  use Cross Dissolve's lengths, alignment and source handles.
- **Settings beside the transition.** Direction and softness are kept per
  transition and saved in their own table (storage schema v57); the
  defaults are not stored. Settings a kind does not take are refused.
- **Changing a transition.** `SetTransitionStyle` changes a video
  transition to any other video kind with its settings in one undo step,
  keeping its ID, duration and alignment. The Effects browser now changes
  one video kind into another in place this way (keeping the direction
  between moving kinds) instead of removing and re-adding it. Effect
  Controls shows a Transition section (Type, Direction, Softness) when the
  cut after the selected video clip has a transition.
- **One expression everywhere.** Export renders them with `xfade`'s custom
  expressions in planar RGB with alpha; Program preview evaluates the same
  expression on the CPU (`prism_render::apply_video_transition`), so frames
  match within the export's chroma subsampling. A moving transition costs
  about 3.4 s per second of window to export at 1080p; preview draws a
  1080p frame in 12 to 19 ms in release builds.
- **Not yet.** Other wipe shapes (iris, clock) and a choice of dip colour;
  added by #614 (see "Iris and clock wipes").

## Shapes in titles

Resolved 2026-12-15:

- **Shapes belong to a title.** As in other editors' graphics, a title
  holds its text and up to eight shapes. They are kept with the title's text
  style, so Apply Title saves them and undo takes them back with the rest of
  the title. Duplicate and graphics templates now carry the whole style,
  shapes included; templates saved earlier open plain as before. A title
  still needs text; graphics that are only shapes remain open.
- **Rectangles and ellipses.** Each has a position and size in fractions of
  the frame, so it keeps its place at any resolution or preview quality, a
  rotation, a fill colour, a stroke (drawn just inside the edge, in output
  pixels) or both. Rectangles also have Roundness, the corner radius as a
  share of the shorter side; at 50% the short ends are round.
- **Under the text, in order.** Shapes draw behind the text, its background
  and shadow, the first at the back. Back and Forward in the Shapes list
  change the order. The text's Offset moves only the text.
- **One renderer.** The Program monitor and export draw shapes with the same
  code, with smoothed edges, so what you see is what exports.
- **Stored and scripted.** Project files (schema 46) keep one row per shape;
  older projects open with no shapes. Scripts set them with `setTitleStyle`'s
  `shapes`.

## Animated titles and credit rolls

Resolved 2026-12-23 (issue #504); the user approved the proposal as made.
Shapes already existed ("Shapes in titles"), so this adds what was missing:

- **A move in and a move out.** Each title may have an In and an Out: Fade,
  Slide (from or to the left, right, top or bottom, one frame's width or
  height), Scale (grow from or shrink to nothing about the text's centre)
  or Typewriter (by letter or by word; letters keep their places, and
  shapes and backgrounds stay). Each has an exact length (up to 60 seconds)
  and an ease: Linear, Ease In, Ease Out or Ease In and Out. When the two
  together outlast the title, both shorten in proportion, so trimming a
  title never makes it invalid.
- **Rolls and crawls.** A title's Motion is Still, Roll Up (the text starts
  just below the frame and ends just above it, as credits do) or Crawl
  (from just past the right edge to just past the left). The whole title
  is the journey, so its length sets the speed. Lines out of frame are not
  drawn, which keeps long credit rolls quick.
- **Lines and opacity.** A shape may be a Line, drawn across its box's
  width with its stroke's colour and width, and every shape has an Opacity
  that fades its fill and stroke together.
- **Part of the title's style.** The animation is kept with the title's
  text style and shapes, so Apply Title saves it, Duplicate and graphics
  templates carry it, and undo takes it back with the rest. Project files
  (schema 58) keep one row per animated title and rebuild the shape table
  for lines and opacity; older projects open with still titles and opaque
  shapes.
- **One renderer, every frame.** The title renderer evaluates the
  animation at the frame's time. The Program monitor already draws titles
  at each frame's time, so it animates as it plays. Export draws a still
  title once, as before, but draws an animated title at every export frame
  in its window, keeps those frames as a lossless clip with transparency
  (FFV1) and overlays it from the title's first frame. Frames that look the
  same as the one before are drawn once. A real export of a fading and
  sliding title over a half-opaque line, with a credit roll beneath it,
  matches the renderer on every one of its 60 frames (worst mean difference
  0.17 of 255).
- **Scriptable.** `setTitleAnimation` changes only the animation;
  `setTitleStyle` takes an `animation` with the rest of the style. All
  three SDKs check the moves before sending them.
- **Later, as its own step.** Free keyframes on titles (position, scale,
  rotation and opacity over time), as clips have.

## Masks that limit an effect

Resolved 2026-12-15:

- **A mask's Mode.** A Mask or Path Mask either cuts the clip (Cut Clip, as
  before and the default) or limits an effect (Limit Next Effect). Limiting
  keeps the whole clip and applies the next effect below the mask only
  inside it, for blurring a face, grading one area or keying inside a
  garbage matte. Effect Controls names the effect it limits.
- **Which effect.** The next enabled effect below that is not itself a
  limiting mask. Several limiting masks in a row limit the same effect and
  combine: it shows inside any of them. A limiting mask with nothing below
  it changes nothing until an effect is added; bypassing the effect lets the
  mask wait for the next one.
- **Everything a mask already does still works.** Feather, invert,
  expansion, keyframes, tracking and drawing on the Program monitor all
  shape where the effect applies. Only Mask and Path Mask limit effects;
  Luma and Colour Masks are keys and keep cutting the clip.
- **Exact at the edge.** The effect runs on a copy of the picture and is
  merged back by the mask's coverage, colour and transparency alike, so a
  limited key only keys inside the mask and a feathered edge blends
  smoothly. Preview and export use the same filters.
- **Stored and scripted.** Project files (schema 47) keep the choice per
  effect; older projects' masks cut the clip. Scripts set `limitsNext` on a
  `mask` or `pathMask`; presets and Paste Attributes carry it.

## Planar tracking

Resolved 2026-12-15:

- **A third tracking choice.** Beside Scale (& Rotation) under the Program
  monitor's track buttons, a Perspective tick box follows the flat surface
  under the mask (a sign, a screen, a wall) as it moves, turns and tilts
  away. The two boxes exclude each other; with neither, only the position
  is tracked, as before. Track Forward and Track Backward both work.
- **Many points, one plane.** On the first frame up to 12 points are
  picked from a 6 by 5 grid over the mask's box: the ones with the most
  detail in both directions (corners and texture, not edges, which can
  slide along themselves). Fewer than 4 gives the message "There is not
  enough detail inside the mask to track its perspective". Each point is
  followed with the same anchored block matching as the other modes, and
  each frame the perspective transform that best carries the points from
  the first frame is fitted by least squares. No new library: the fit is a
  small linear solve in Prism's own code.
- **Points that stray are dropped.** A point the plane misses by more than
  3 tracking pixels (something passing in front, a reflection) is dropped
  for the rest of the run, as is a point the tracker loses. Tracking stops,
  keeping what it has, when fewer than 4 points remain or the plane folds
  over.
- **What is keyframed.** A Path Mask's points and handles are carried by
  the plane, so a shape drawn on the surface keeps to it in perspective. A
  Mask has no skew, so its centre goes where the plane takes it and its
  width and height to the length of its mapped middle lines. Keyframes are
  thinned on the movement of the mask box's four corners, half a tracking
  pixel as before, and saved as one undoable "Track mask" edit.
- **Checked against real decodes.** A noise picture tilted by FFmpeg's
  perspective filter is followed to within 1% of the picture across 30
  frames, and a rendered tilting surface to within 1.5 pixels.

## Automatic audio types

Resolved 2026-12-16:

- **Auto Tag in the Sound panel.** Beside the Audio Type buttons, Auto Tag
  listens to every selected, unlocked audio clip and sets its type to
  Dialogue, Music, SFX or Ambience, as one undoable "Auto Tag Audio" step.
  The panel then says what it found ("Tagged 3 clips: 2 Dialogue, 1
  Music"). A clip already of that type is left as it is; a silent clip, or
  one under half a second, is left untyped. The button turns into Cancel
  while it listens, and results for clips edited meanwhile are dropped.
- **Heard on this machine, without a model.** Like Find Hum, the clip's
  source is decoded as the mix hears it, before its own effects, for up to
  30 seconds. Prism measures each 20 ms frame's level and pitch and asks
  how they behave: speech dips in level a couple of times a second with a
  gliding pitch; music holds its notes, or repeats on a beat; ambience is a
  steady, unpitched bed; what is left (bursts, hits, whooshes, mostly
  silence) is sound effects. No new library and no download; nothing
  leaves the computer.
- **A guess, easily corrected.** The type only chooses which controls the
  Sound panel offers and the Match Loudness target, so a wrong guess costs
  a click: choose the right type, or undo. Speech over loud music, singing
  and sparse percussion are the likeliest to be heard wrongly.
- **Checked on real audio.** Three system text-to-speech voices are heard
  as dialogue; a tune, a chord progression and a drum loop as music; brown
  and pink noise beds as ambience; door slams and a whoosh as effects. The
  check decodes them through FFmpeg as the app does.

## Enhance Speech

Resolved 2026-12-16:

- **One control for a better-sounding voice.** Enhance Speech is an audio
  effect with one Amount (0 to 100 %, default 70) and the first control the
  Sound panel offers for Dialogue (its Amount slider runs 0 to 10, as the
  others do). It is also in the Effects browser, Effect Controls, where the
  Amount keyframes, and scripting (`enhanceSpeech`).
- **Signal processing, not a trained model.** Prism makes no network calls
  and adds no model or library, so Enhance Speech chains steps Prism already
  trusts and adds one: a high-pass for rumble (20 Hz at 0 to 80 Hz at
  100 %), Noise Reduction (up to 24 dB), a reverb reducer, a speech tone
  (less mud at 250 Hz, presence at 3 kHz, air above 9 kHz) and up to 3 dB
  of makeup so the voice keeps its level. The Amount scales every step, and
  0 leaves the sound as it was.
- **How the room is turned down.** In the noise reducer's seven bands, the
  room's tail is estimated as the band's power 50 ms earlier less the 3 dB
  a one-second room loses in that time (the late-reverberation model of
  Lebart and others). The band is cut by the share of its power that is
  tail, up to 15 dB, so the ring after each word falls away while the
  onsets of words, far above their tail, pass. Its state is 50 ms of
  history, so the effect restarts cleanly with the rest of the clip's chain.
- **No levelling inside.** A compressor after these steps would lift the
  noise and the tail they lowered; Even Out Levels, after it in the stack,
  does that job.
- **What it cannot do.** It turns down what lies between and after words;
  it cannot rebuild a voice that noise or echo has buried, as the trained
  model in other editors does. On a real decode of a text-to-speech voice
  in a 0.7 s room under pink noise, the silences between words fall about
  17 dB further below the voice, and the voice stays within 2 dB.

## Track inserts

Resolved 2026-12-16:

- **Effects on a whole track.** Each audio track can carry up to five
  insert effects, any of the eight audio effects, in the order they apply.
  They are the mixer's track chain: the sum of the track's clips (after
  their own effects, gain and fades) runs through them after stereo width
  and polarity and before the limiter, ducking, fader and pan. A bypassed
  insert keeps its settings. Five matches the slots editors usually give a
  track; clips keep their eight.
- **A mix setting.** Inserts sit with the other track controls: changing
  them is one undoable step, locked tracks accept them, deleting a track
  drops them, and duplicating a sequence copies them. Projects store them
  in their own table (schema v48); older projects open with none.
- **Pure like clip effects.** A track's chain restarts from silence every
  2 s of timeline time after 1 s of the track's own mix as pre-roll, the
  rule clip effects follow, so playback, export, any block size and any
  seek give the same samples. Because the chain runs on the track's
  timeline rather than inside a clip, a reverb or other tail rings on past
  the last clip.
- **In the Mixer.** Each strip's Inserts button names the first insert (and
  how many follow) and opens the list: bypass, Up, Down, Remove and each
  setting as a field, plus a button per audio effect while a slot is free.
  Scripts use `setTrackAudioEffects`.
- **Not yet.** Inserts cannot be keyframed, there are no sends, and a
  submix has no inserts of its own.

## Continuous fader automation

Resolved 2026-12-16:

- **Recording passes.** Pressing Play starts a pass for every audio track
  in Touch, Latch or Write mode. Each playback tick samples the fader.
  Write records from Play to Stop. Latch records from the first touch to
  Stop and holds the fader after release. Touch records only while the
  fader is held, then glides back to the existing curve over 250 ms. A
  +1/−1 step or a typed gain counts as a touch held for half a second.
  Read records nothing, and a mode change takes effect from the next Play.
- **Steps stay steps.** When the fader moves, the previous value is kept up
  to the previous tick and the new value starts at this tick, so a jump
  sounds like a jump and not a slow ramp. Written points use linear
  interpolation. Runs of equal values are thinned to their ends.
- **The rest is left alone.** A pass replaces only the range it wrote.
  When existing automation follows Stop, the pass glides back onto it over
  250 ms, using that segment's own interpolation, so everything later is
  unchanged. Without later points, the written value carries on.
- **One edit per pass.** Nothing is saved while playing; the playing mix
  follows a provisional copy instead. Stop, or a loop back to its start,
  commits every stretch of every track as one undoable "Write Track
  Automation" edit. Seeking back mid-pass closes the stretch so far and
  writes on from the new position. The engine command is
  `WriteTrackGainAutomation`. It is a mix setting, so locked tracks accept
  it.
- **The fader cap.** Each strip's fader has a cap you drag from silence to
  +12 dB, with a catch at 0 dB. Double-click resets it to 0 dB. When
  stopped, letting go sets the static gain as one edit.
- **Not yet.** There is no keyframe lane for editing written points on the
  timeline, and scripts cannot record passes.

## Track input recording

Resolved 2026-12-16:

- **Arm, then Record.** Each audio strip in the Mixer has a record-arm
  button. Arming is view state, like a selection, so it is not saved with
  the project. The mix strip's Record button starts a take from the
  playhead and plays the sequence. Recording carries on past the sequence
  end and does not loop. Pressing Record again (now Stop) or any other
  stop ends the take.
- **One input, many tracks.** A take captures the system's default input
  in stereo: a mono microphone is copied to both channels, and only the
  first two channels of a larger interface are kept. It records at 48 kHz
  when the device offers it and at the device's own rate otherwise; the mix
  converts it like any other source. Every armed, unlocked track gets the
  same take.
- **Originals beside the project.** Takes are source media, not cache, so
  they go in a "`<project>` Recorded Audio" folder next to the project file
  as "Take 001.wav", "Take 002.wav" and so on. They are 32-bit float WAV so
  no captured sample is rounded. Recording needs a saved project.
- **One edit per take.** Stop imports the file and overwrites it onto the
  armed tracks from where recording began, so earlier material there is
  replaced and nothing ripples. Import and placement are one undoable
  "Record Audio" edit. Undo removes the clips and the media entry but keeps
  the file. An empty take is deleted. Frames lost because the computer
  fell behind are counted and reported.
- **No new dependency.** Capture uses the `cpal` library playback already
  uses, and the WAV writer is a small piece of Prism. Tests and
  `PRISM_AUDIO_INPUT=simulated` use a simulated tone input.
- **Not yet.** There is no input monitoring, latency compensation,
  per-track input choice, punch-in between marks, or recording from
  scripts.

## Per-track loudness

Resolved 2026-12-16:

- **Measured where you hear it.** Each audible track is measured after its
  fader, automation and pan, before it joins the mix, with the same EBU
  R128 meter as the mix. The mix engine hands each track's block to the
  meter, so playback renders the same samples as before.
- **A reading follows its track.** Each track's meter is kept by track,
  not by position, so muting, soloing or moving another track keeps every
  reading. A muted or soloed-out track reads silence. A seek or Reset
  starts every reading again, as it does for the mix.
- **On the strip and on the panel.** Every Mixer strip shows its track's
  short-term loudness; hovering it shows the rest. Clicking it, or choosing
  the track in the Loudness panel's header, makes the panel read that track:
  momentary, short-term, integrated, range, true peak, the history graph
  (which starts again) and the gap to the Export panel's target. The choice
  is view state and falls back to the mix if the track goes.
- **Match.** When the panel reads a track that is more than 1 LU off the
  target, Match sets its fader by the gap, up to the +12 dB limit, as one
  undoable edit. It uses the last measurement, so play the track again to
  check. Tracks with fader automation are left alone, because their static
  fader does not play.
- **Not yet.** There is no multichannel metering, no per-track loudness in
  export reports, and scripts cannot read track loudness.

## Calibrated scopes

Resolved 2026-12-16:

- **Read as a signal.** The scopes read the Program frame as Rec.709 SDR,
  HDR PQ or HDR HLG, chosen in the Scopes panel. Luma and chroma use BT.709
  weights for SDR and BT.2020 for HDR. Nits come from the signal's EOTF:
  BT.1886 at 100 nits for SDR, ST 2084 for PQ, and the 1,000-nit HLG
  reference display.
- **Chosen, not detected.** Prism has no sequence colour space yet and the
  preview is not tone-mapped, so the frame carries the clip's own code
  values. The editor picks the signal the clip was mastered in.
- **Graticules.** SDR shows IRE or 8-bit (16 to 235) or 10-bit (64 to 940)
  video levels. PQ shows nits from 0.1 to 10,000 with 203-nit reference
  white and the 1,000-nit limit in amber. HLG shows percent with reference
  white at 75%. The vectorscope marks 75% and 100% colour bars for the
  signal's coefficients and the skin-tone line.
- **Every pixel when paused.** A paused frame is measured whole at 256
  columns and levels. Playback samples 65,536 pixels at 128, so it keeps
  up. Each measurement is cached by frame and signal and only made when a
  scope is on screen.
- **Not yet.** The scopes measure the 8-bit decoded preview, so 10-bit
  sources are rounded. There is no gamut warning, no false colour and no
  YUV (limited-range) parade.

## Colour mode

Resolved 2026-12-16:

- **A mode, not a preset.** Colour mode is a header tab beside Edit with
  its own screen: Clip Grid, Colour Monitor, Colour controls and the
  timeline. The Colour workspace preset in Edit stays for editors who
  grade in the editing layout.
- **Clip Grid.** Every video clip of the sequence, in time order then by
  track, with the source thumbnail, its track and how many enabled colour
  effects it has. A click selects the clip and moves to its middle frame,
  so the monitor and scopes show it. Thumbnails are of the source, not the
  graded picture, because Prism renders graded frames only at the playhead.
- **Comparison.** Single, Side by Side and Split, all against the held
  reference frame. Split draws the reference over the left of the picture
  up to a divider that drags. Choosing a comparison holds the current frame
  when none is held.
- **Scope HUDs.** Waveform, Parade, Vectorscope and Histogram can each be
  shown over the picture, together or alone. They use the Scopes panel's
  signal and units and its cached measurement, so they add no extra work.
- **Not yet.** Comparing against another clip's graded frame, copying a
  grade between grid cards, and grade versions are open.

## Text-based editing

Resolved 2026-12-16:

- **Words live on captions.** A transcribed caption keeps each word's
  offset and length from whisper.cpp's full JSON output. Storage schema
  v49 adds them, and older projects open without any. Captions without word
  timing (imported, typed or from scripts) still work. Their words are
  spread across the caption by length and shown as estimated.
- **Early words.** Whisper can time a word before the sound its cue was
  trimmed to. Such a word starts with the sound and keeps its length. If the
  words cannot fit in order, the caption falls back to estimated timing.
- **Cutting words cuts the sequence.** Delete extracts the selected words'
  time from the tracks Extract uses (the targeted ones, or every unlocked
  track) and closes the gap. Lift leaves the gap. Cuts snap to whole frames.
  The captions lose the cut words, and with Delete the later ones move back.
  Both happen in one undoable step.
- **Pauses and fillers.** Remove Pauses cuts every silence between words
  longer than 1 s down to 0.5 s (0.25 s kept on each side). Remove Fillers
  cuts every um, uh, erm, hmm and similar. Each is one step.
- **Caption edits keep timing where they can.** A respelling with the same
  number of words keeps the timing. Other text changes drop it. Retiming
  keeps the words that still fit, and split and merge divide or join them.
- **Not yet.** Speaker labels, inserting a transcript selection into
  another sequence, transcribing one source clip, and script access to
  word timing.

## Caption styles

Resolved 2026-12-17:

- **One style per sequence.** A sequence's captions share one style. It is
  saved with the project (storage schema v50), so Program preview, burn-in
  export from Studio or the CLI, and anyone opening the project see the
  same look. A sequence without a style uses Studio's older view preference
  (size, box and alignment), which still defaults to the standard look.
- **Relative sizes.** Text size is a share of the frame height (2 to 12%)
  and outline width a share of the text height (1 to 30%). A style looks the
  same at any resolution. The shadow falls down and right at a fixed share
  of the text size.
- **What a style holds.** Size, bold, italic, capitals, text colour, an
  optional outline, an optional box, an optional soft shadow, left, centre
  or right alignment, and bottom, middle or top placement inside the
  title-safe area.
- **Presets.** Standard (white bold text on a translucent box), Broadcast
  (regular weight, darker box), Outline (black outline and shadow, no box)
  and Social (large yellow capitals with an outline, in the middle).
- **Editing.** The Captions panel's Style popup edits the style. Each change
  is one undoable step, and a slider drag is saved when it is released.
  Use Standard clears the sequence's style. The older size, box and
  alignment commands now change the sequence's style.
- **Not yet.** Styles for single captions, a choice of font (only the
  bundled Inter is drawn; fonts came later, see "Caption and title fonts")
  and saving your own named styles. Script access
  came later; see "Caption style scripting".

## Single-word captions

Resolved 2026-12-17:

- **Regroup, not a display mode.** The Captions panel's Words menu
  (One, Two or Three Words Each) replaces the sequence's captions with
  shorter ones in one undoable step. The result is ordinary captions that
  can be edited, styled, exported as SRT and burned in like any others.
- **Word timing.** Recognised word timing places each group exactly.
  Captions without it (imported or typed) have their words spread by
  length, and their groups stay estimated.
- **Groups run on.** A group continues into the next caption unless a pause
  of half a second or more, or the end of a sentence, comes between them.
  This lets single words regroup back into pairs.
- **On screen until the next.** Each caption stays up after its last word
  until the next one starts, for at most half a second, so short words do
  not flash.
- **Ids.** The first group from a caption keeps that caption's id. The
  others are new.
- **Not yet.** Highlighting the spoken word inside a longer caption
  (karaoke style), a words-per-caption choice when transcribing, and
  script access.

## Caption translation

Resolved 2026-12-17:

- **Into English, while transcribing.** Translation stays on this computer
  and uses the tool Prism already runs. With Translate to English on (in the
  Transcribe button's right-click menu), whisper.cpp translates the speech
  as it recognises it (`--translate`). Nothing new is installed and nothing
  is sent anywhere.
- **Replaces, undoably.** The English captions replace the sequence's
  captions in one undoable step, named "Translate sequence into English".
  Keeping both languages side by side waits for multiple caption tracks.
- **Estimated word timing.** Translated text does not follow the spoken
  words one for one, so whisper's word times are not kept. The words are
  spread by length, and regrouping and text-based editing treat them as
  estimated.
- **Models.** Translation needs a multilingual model. English-only models
  (`.en`) are refused before anything starts. The turbo models were not
  trained to translate and may answer in the spoken language.
- **Remembered.** The choice is saved beside the transcription language.
- **Not yet.** Translating captions that already exist, translating into
  languages other than English (which needs a local translator besides
  whisper.cpp), and script access.

## WebVTT export

Resolved 2026-12-17:

- **Both formats, one button.** The Captions panel's Export… writes SRT or
  WebVTT, chosen by the file name's extension (`.vtt` is WebVTT, anything
  else SRT). The Export workspace's "Write a caption file beside the video"
  option has an SRT or WebVTT choice; the sidecar takes the video's name
  with `.srt` or `.vtt`. An existing file is never replaced.
- **Plain cues.** The file starts with `WEBVTT`, then numbered cues in time
  order with times to the millisecond (`00:00:01.000`). `&`, `<` and `>`
  are escaped, so the file reads back exactly. Blank lines inside a
  caption would end the cue, so they are left out, in SRT too.
- **No styling in the file.** The caption style is not written as WebVTT
  cue settings or `STYLE` blocks; players use their own look. Burn the
  captions in to keep Prism's style.
- **Not yet.** Script access. Embedded captions: see "Embedded
  captions".

## Caption tracks

Resolved 2026-12-17:

- **Named tracks, one active.** A sequence can have several caption
  tracks, for example one per language, each with a name of its own (up
  to 60 characters, case ignored). One track is active: caption edits,
  import, transcription and translation, regrouping, the Transcript view,
  the Program preview and burn-in all use it. The others keep their
  captions until chosen.
- **Track menu.** The Captions panel's footer shows the active track's
  name and caption count. Its menu chooses a track, adds one (Track 2,
  Track 3 and so on, made active), renames the active one and deletes it.
  A sequence keeps at least one track. Each change is one undoable step.
- **Every track moves.** Ripple edits move later captions on every track,
  and text-based cuts remove the cut words from every track and close the
  gap on each.
- **Sidecars per track.** A sequence with one track writes one sidecar as
  before. With several, each track with captions gets its own file named
  after it, such as `Film.English.vtt` (letters, digits, `-` and `_`, with
  spaces as `-`; clashing names are numbered). The Captions panel's
  Export… writes the active track.
- **Two languages.** To keep the spoken language and an English
  translation side by side, transcribe into one track, add a second and
  transcribe it again with Translate to English.
- **Storage.** Schema v51 stores the tracks; older projects open with one
  track called Captions.
- **Not yet.** A track per caption style. Embedded captions: see
  "Embedded captions". Showing two tracks at once: see "Two caption tracks
  at once". Script access: see "Caption track scripting".

## Two caption tracks at once

Resolved 2026-12-17:

- **One second track.** The track menu's Also show section picks one other
  track to show with the active one, or No Second Track. Program and
  burn-in draw both, for example the spoken language with its English
  translation. The choice is saved with the sequence (storage schema v52;
  older projects show the active track only) and is one undoable step.
- **Stacked beside the active track.** The second track's caption uses the
  same style. It sits just above the active track's caption (below it with
  top placement), clear of the tallest active caption on screen with it,
  with a gap of 0.3 em plus any box padding. When no active caption is on
  screen with it, it takes the usual place. A second-track caption that
  spans two active captions of different heights keeps one position for
  its whole time.
- **Swapping.** Choosing the second track as the active one swaps the two,
  so the previous active track is shown with it. Deleting either track
  stops showing a second one.
- **Captions only.** Editing, transcription, the Transcript view and the
  Captions panel's Export… still use the active track. Sidecars still
  write every track.
- **Not yet.** More than two tracks at once. A separate style for the
  second track came later; see "Caption track styles". Script access: see
  "Caption track scripting".

## Embedded captions

Resolved 2026-12-17:

- **Subtitle streams in the file.** The Export workspace's "Embed captions
  as subtitle tracks" adds one MP4 timed-text (`mov_text`) subtitle stream
  per caption track with captions. Players such as QuickTime, VLC and web
  players list them in their subtitle menu, and viewers turn them on and
  off. Burn-in and the sidecar file are separate options and can be used
  with it.
- **Named after the track.** Each stream's name (the MP4 handler name) is
  the track's name. The active track comes first and is on by default;
  the others follow in track order. Language codes are not set (`und`),
  since track names are free text.
- **A quick remux.** After encoding, the video is remuxed once with the
  subtitle streams added. Picture and sound are copied, not encoded again.
  The temporary caption files are removed.
- **Plain text.** Timed text carries the words and timing, not Prism's
  caption style. Burn the captions in to keep the style.
- **Not yet.** MOV and WebM output. Language codes and script access
  came later; see "Caption track languages" and "Captions on scripted
  exports".

## Caption track scripting

Resolved 2026-12-17:

- **Six operations.** `addCaptionTrack` (`sequenceId`, `name`; the new
  track becomes active), `selectCaptionTrack` and `deleteCaptionTrack`
  (`sequenceId`, `index`), `renameCaptionTrack` (`sequenceId`, `index`,
  `name`), `showCaptionTrackWith` (`sequenceId`, `index` or null) and
  `replaceTrackCaptions` (`sequenceId`, `index`, `captions`). Tracks are
  numbered from 0 in the snapshot's order. They run through the same
  engine commands as the Captions panel, so the same rules apply: names
  are unique (case ignored) and up to 60 characters, a sequence keeps one
  track, and captions on a track may not overlap.
- **Existing operations use the active track.** `addCaption`,
  `updateCaption`, `deleteCaption` and `replaceCaptions` are unchanged and
  edit the active track. `replaceTrackCaptions` fills any track without
  changing which is active.
- **Snapshot.** Each sequence keeps `captions` (the active track's) and
  adds `captionTracks` (`{name, captions}` for every track, active
  included), `activeCaptionTrack` and `captionTrackShownWith` (null for
  none).
- **Builders.** Python, JavaScript and TypeScript have a builder per
  operation, and the Python and JavaScript ones refuse an empty, padded or
  over-long name.
- **Not yet.** Caption options on scripted exports; see "Captions on
  scripted exports".

## Captions on scripted exports

Resolved 2026-12-17:

- **Same three choices as the Export workspace.** A recipe export may carry
  `captions: {burnIn, file, embed}`, each optional: `burnIn` draws the
  active track (and any track shown with it) into the picture, `file`
  (`"srt"` or `"vtt"`) writes a caption file per track beside the output,
  and `embed` adds each track as a named subtitle stream. `export-sequence`
  has the same as `--burn-captions`, `--caption-file srt|vtt` and
  `--embed-captions`.
- **The sequence's own style.** Burn-in uses the caption style saved with
  the sequence; scripts cannot pass a different one.
- **Refused early.** An unknown option, an unknown file format or a caption
  file that already exists stops the recipe before its transaction applies,
  and the command before it renders. The SDK builders check the options
  too.
- **Later.** Choosing which tracks to write or embed came later; see
  "Caption tracks on export".

## Caption track languages

Resolved 2026-12-17:

- **An ISO 639-2 code per track.** Each caption track may have a language:
  three lowercase letters, such as `eng`, `spa` or `fra`, as MP4 subtitle
  streams store it. A track has none until one is set; embedded streams
  without one are marked undetermined (`und`) by `FFmpeg`.
- **Where it shows.** Embedded subtitle streams carry the language, so
  players can label them and pick one by the viewer's language. Caption
  files are still named after the track (`Film.Español.srt`), not the
  code.
- **Studio.** The Captions panel's track menu has a Language list for the
  active track: None and twelve common languages (English, Spanish,
  French, German, Italian, Portuguese, Dutch, Russian, Arabic, Hindi,
  Japanese, Chinese). Each choice is one undoable step.
- **Scripts.** `setCaptionTrackLanguage` (`sequenceId`, `index`,
  `language` or null) accepts an ISO 639-2 code, and the snapshot's
  `captionTracks` entries carry `language`. Python, JavaScript and
  TypeScript builders refuse other shapes.
- **Saved** in projects (storage schema v53); older projects open with no
  languages set.
- **Later.** Checking codes against the ISO 639-2 list and typing a code
  in Studio came later; see "Caption language codes".

## Caption language codes

Resolved 2026-12-22:

- **The ISO 639-2 list.** Setting a caption track's language, from Studio,
  the engine command or a script, needs a code from the Library of
  Congress ISO 639-2 list: a bibliographic or terminologic code (both
  `ger` and `deu` for German) or the local-use range `qaa` to `qtz`. Other
  three-letter text, such as `xyz`, is refused, so embedded subtitle
  streams carry only codes players can name.
- **Older projects open.** A project saved earlier with an unlisted code
  still opens and keeps it; the code is shown as it is.
- **Studio.** Below the twelve languages, the Language menu has a Code
  field: typing a code names the language under it (or says it is not an
  ISO 639-2 code), and Set or Enter applies a listed one as one undoable
  step. Capitals are read as lowercase. The track menu and feedback name
  every listed language, such as Yoruba for `yor`.
- **Scripts.** `setCaptionTrackLanguage` is checked by the engine; the
  Python, JavaScript and TypeScript builders still check only the shape
  (three lowercase letters), so they need not carry the list.
- **Names.** Each code's English name is the list's first, such as
  Spanish for `spa` ("Spanish; Castilian").

## Caption track styles

Resolved 2026-12-17:

- **A track may have its own style.** Each caption track either uses the
  sequence's caption style or has a style of its own (the same settings:
  size, weight, colours, outline, box, shadow, alignment, placement).
  Program and burn-in draw each track in its style, so a second track
  shown with the active one can be smaller, italic or another colour.
- **Placement decides stacking.** A second track placed like the active
  one still stacks beside it; one placed elsewhere (for example at the
  top while the active track is at the bottom) keeps its own place.
- **Studio.** Once a sequence has two tracks, or the active track has a
  style of its own, the Style popup shows "Applies to: All Tracks /
  *Track* Only". Choosing the track starts its own style from how it
  looks now; edits and presets then change only that track, and Use
  Standard gives it the standard look. All Tracks makes it use the
  sequence's style again. Each change is one undoable step.
- **Saved** in projects (storage schema v54); older projects open with
  every track using its sequence's style.
- **Scripts** set a track's style with `setCaptionTrackStyle`; see
  "Caption style scripting".

## Caption style scripting

Resolved 2026-12-17:

- **Two operations.** `setCaptionStyle` (`sequenceId`, `style` or null
  for the standard look) and `setCaptionTrackStyle` (`sequenceId`,
  `index`, `style` or null to use the sequence's). They run through the
  same engine commands as the Style popup, so each is undoable and an
  out-of-range setting is refused.
- **The style.** `{size, bold, italic, allCaps, fill, outline: {color,
  width}, background, shadow, alignment, placement}`: size is the text
  height as a fraction of the picture (0.02 to 0.12), an outline's width a
  fraction of the text size (0.01 to 0.3), colours are normalised RGBA,
  alignment is `left`, `center` or `right` and placement `bottom`,
  `middle` or `top`. A setting left out takes the Standard preset's value
  and `null` turns an outline, box or shadow off; an unknown setting is
  refused.
- **Snapshot.** Each sequence has `captionStyle` (null for none) and each
  `captionTracks` entry has `style` (null when it uses the sequence's).
- **Builders.** Python `CaptionStyle` (defaults are Standard),
  `CaptionOutline`, `CAPTION_STYLE_PRESETS`, `SetCaptionStyle` and
  `SetCaptionTrackStyle`; JavaScript `captionStyleValue`,
  `CAPTION_STYLE_PRESETS`, `setCaptionStyle` and `setCaptionTrackStyle`;
  TypeScript the `CaptionStyle` type and both builders. Python and
  JavaScript check the ranges before sending.
- **Not yet.** Styles for single captions and fonts other than Inter, as
  in Studio. (Both came later; see "Caption and title fonts".)

## Caption lane

Resolved 2026-12-17:

- **Where.** Once the active caption track has captions, the timeline
  shows them in a lane between the ruler and the first track, labelled
  with the track's name; the tracks move down to make room. Each caption
  is a block showing its text; the selected one is filled.
- **Editing.** Clicking a caption selects it in the Captions panel and
  moves the playhead to it. Dragging a caption moves it, keeping its
  length; dragging its left or right edge changes where it starts or
  ends. Times land on the nearest frame, and a caption stops at its
  neighbours rather than overlapping them. Each drag is one undoable step
  through the same caption update the Captions panel uses.
- **One track.** The lane shows the active track; choose another in the
  Captions panel's track menu. Lanes for the other tracks came later
  (see "Caption lanes for every track").
- **Later.** The lane's menu and snapping came later (see "Caption lane
  menu and snapping"), and so did editing text in place (see "Caption
  text on the lane").

## Caption lane menu and snapping

Resolved 2026-12-18:

- **Snapping.** With Snap in Timeline on, a caption dragged on the lane
  is pulled to the playhead, clip edges, markers and titles within the
  same 8-point reach as clip drags: both edges for a move, the dragged
  edge for a trim. It lands exactly on the target, even between frames;
  otherwise it lands on the nearest frame. It still stops at the
  neighbouring captions. Other captions are not targets.
- **Menu.** Right-clicking a caption on the lane offers Split at Playhead,
  Merge with Next and Delete, the same actions as the Captions panel's
  rows, each one undoable step.

## Caption text on the lane

Resolved 2026-12-18:

- **Double-click to edit.** Double-clicking a caption on the timeline's
  caption lane selects it and opens a text field over it. Enter, or
  clicking elsewhere, saves; Escape cancels. A caption's lines show as
  `one / two` in the field and are saved as separate lines.
- **Same edit as the panel.** Saving runs the Captions panel's Apply on
  the selected caption, so it is one undoable step, an empty text is not
  saved, and a correction with the same number of words keeps their
  recognised timing.

## Caption lanes for every track

Resolved 2026-12-18:

- **Which lanes.** Once any caption track has captions, the timeline
  shows a lane for the active track and one for every other track that
  has captions, in the Captions panel's track order, each labelled with
  its track's name. The active track's label is brighter; an empty
  track other than the active one has no lane.
- **Editing.** Only the active track's lane is edited: clicking, dragging,
  trimming, the menu and double-click work there as before. Other tracks'
  captions are drawn faded; clicking one makes its track active (one
  undoable step, the same as choosing it in the track menu) and selects
  that caption.
- **No ruler strip.** The thin caption bars along the ruler's bottom edge
  are gone: the lanes directly below show the same captions.

## Caption styles for one caption

Resolved 2026-12-18:

- **Where.** A caption can have a style of its own, replacing its
  track's and the sequence's. In the Captions panel's Style popup, "Applies
  to" offers This Caption once a caption is selected, beside All Tracks
  and the track's own choice; choosing it starts from how the caption looks
  now, and the popup then edits only that caption. All Tracks or the
  track's choice makes it use the track's style again. Each change is one
  undoable step, saved with the project.
- **What it covers.** The whole style: size, weight, colour, outline, box,
  shadow, alignment and placement. Words inside a caption cannot be styled
  separately.
- **Seen.** Program and burn-in draw the caption in its own style. On the
  timeline, a caption with its own style has a dot in its block's corner.
  With a second track shown, only captions placed the same way stack.
- **Kept.** Splitting gives both parts the style; text-based cuts and
  regrouping into single words keep it; merging keeps the first caption's.
  Imported and transcribed captions have none.
- **Scripts.** `addCaption`, `updateCaption` and the caption lists take an
  optional `style`; snapshots list it per caption.

## Panel focus and maximize

Resolved 2026-12-20:

- **Focus keys.** In the Edit workspace, Shift+1 focuses the Project
  group, Shift+2 the Source group (Source monitor and the panels sharing
  it), Shift+3 the Timeline and Shift+4 the Program monitor, following
  Premiere's order. Space, I and O then act on the focused group as they
  do after a click. In Colour mode the keys switch to Edit first, and the
  Window menu lists the same four from any workspace.
- **Maximize.** The backquote key (`` ` ``), or Window › Maximize Frame,
  makes the focused group fill the Edit workspace; pressing it again
  restores the layout. A maximized Timeline keeps its tools and meters.
  Focusing another group while maximized shows that group maximized
  instead. The maximized state is not saved with the view.
- **Keyboards.** Digits and the backquote key go by where they sit on the
  keyboard, so Shift+1 is not read as `!` and other layouts reach them.
- **Later.** Focus keys for single panels came later (see "Focus keys for
  single panels"). Not yet: maximizing in other workspaces.

## Focus keys for single panels

Resolved 2026-12-21:

- **Keys.** Shift+5 brings Effect Controls to the front, Shift+6 the Audio
  Track Mixer, Shift+7 Effects, Shift+8 the Media Browser and Shift+9 the
  Audio Clip Mixer, following Premiere's defaults; each focuses the group
  the panel sits in. Shift+1 now brings the Project panel's Media tab to
  the front and Shift+2 the Source monitor, rather than leaving whichever
  tab was showing.
- **Maximized.** With a group maximized, the key maximizes the panel's
  group with that panel in front.
- **Menu.** The Window menu shows each panel's key beside it.

## Caption tracks on export

Resolved 2026-12-22:

- **Studio.** In the Export workspace, once a caption file or embedding is
  on and two or more caption tracks have captions, a Tracks row lists them
  with a checkbox each, all checked to begin with. An unchecked track gets
  no caption file and no subtitle stream. The choice is kept by track name
  (case ignored) for the session and for Retry, not saved with the project.
- **Scripts and the command line.** A recipe export's `captions` takes
  `tracks`, a list of track indices numbered from 0 as in the snapshot's
  `captionTracks`; `export-sequence` takes `--caption-tracks 0,2`. Left out,
  every track is included as before. An empty list or one naming a track
  twice is refused before anything runs; a track the sequence does not have
  is refused before the export renders.
- **Order and names.** Files and streams keep their usual order (track
  order for files, the active track first for streams) whatever the list's
  order, and keep their names: with several tracks a file is still named
  after its track (`Film.Español.srt`) even when it is the only one
  written. If the active track is left out, the first embedded stream is
  on by default.
- **Burn-in unchanged.** Burning in still draws the active track and any
  track shown with it.

## Export formats

Resolved 2026-12-22:

- **Formats.** A sequence export writes H.264 and AAC in MP4 (the default,
  unchanged), H.265 and AAC in MP4, ProRes 422 HQ, 422, LT or Proxy with
  24-bit PCM in MOV, VP9 and Opus in WebM, or the mix alone as 24-bit WAV
  or 320 kb/s MP3. AV1 and ProRes 4444 with transparency come later.
- **Encoders.** Each encoder is picked at run time from what the configured
  FFmpeg offers, so a build without GPL components still exports: H.265
  uses `libx265`, then VideoToolbox; ProRes uses `prores_ks`, then
  VideoToolbox; VP9 uses `libvpx-vp9`; MP3 uses `libmp3lame`. H.264 keeps
  its own choice (ADR-012). A format whose encoders are all missing is
  refused before any work, naming them.
- **Captions.** Embedded captions are `mov_text` streams in MP4 and MOV and
  WebVTT streams in WebM, named as before. WAV and MP3 take caption files
  only; burning in or embedding is refused for them.
- **Loudness.** Targets, the limiter and the report apply to every format.
  An audio-only export of a sequence with nothing audible is refused.
- **Studio.** The Export panel's Format menu lists the formats; choosing one
  gives the destination that format's extension, and the save dialog
  offers it. For WAV and MP3 the Video summary says there is no picture and
  the burn-in and embed checkboxes are greyed out (their settings come back
  for video formats). The choice lasts for the session.
- **Scripts and the command line.** `export-sequence --format prores-hq` and
  a recipe export's `"format"` take `h264`, `h265`, `prores-hq`, `prores`,
  `prores-lt`, `prores-proxy`, `vp9`, `wav` or `mp3`; the output must end in
  that format's extension. Left out, H.264 MP4 as before.

## AV1 and ProRes 4444 export (#638)

Resolved 2026-12-27 (the recommended design):

- **AV1 (MP4).** AV1 video with AAC audio in MP4, `av1` for scripts and
  the command line, listed after H.265.
  - Encoders are picked at run time: `libsvtav1` (SVT-AV1, BSD, preset 8),
    then `libaom-av1` (BSD). A build with neither refuses the format
    before any work, naming both.
  - It uses 8-bit 4:2:0 at the preset's bitrate. Embedded captions are
    `mov_text`.
- **ProRes 4444 XQ and ProRes 4444 (MOV).** 10-bit 4:4:4 with 24-bit PCM,
  listed above ProRes 422 HQ, as `prores-4444xq` and `prores-4444`.
  - They use `prores_ks` only. Prism drives VideoToolbox for the 4:2:2
    flavours.
  - `ffprobe` reports their profiles as "XQ" and "4444", and FFmpeg's
    decoder reads the picture as 12-bit 4:4:4.
- **Tests.** The real-media format test exports both, checking codec,
  profile, pixel format, size, rate, duration, embedded captions and
  loudness. Unit tests cover the encoder fallbacks.
- **Not yet:** transparency in ProRes 4444 (the renderer composites onto
  black) and MXF wrapping.

## DNxHR export

Resolved 2026-12-27 (#581):

- **Profiles.** Export adds Avid DNxHR HQX (10-bit 4:2:2), HQ, SQ and LB
  (8-bit 4:2:2) and 444 (10-bit 4:4:4), each with 24-bit PCM in MOV,
  listed after ProRes. They are `dnxhr-hqx`, `dnxhr-hq`, `dnxhr-sq`,
  `dnxhr-lb` and `dnxhr-444` for scripts and the command line.
- **No separate DNxHD.** DNxHR codes any frame size at a data rate set by
  its profile; DNxHD only allows fixed sizes, frame rates and bitrates, so
  it is not offered.
- **Encoder.** FFmpeg's own `dnxhd` encoder (LGPL), with the profile's
  pixel format. A build without it refuses the format before any work,
  naming `dnxhd`.
- **MXF.** Op-Atom and OP1a MXF wrapping, which Avid Media Composer
  prefers for direct linking, come later; Media Composer, Resolve and
  Premiere import DNxHR in MOV.

## Compositing (#505)

Resolved 2026-12-23. Four parts, each its own pull request.

- **Chroma key.** A Chroma Key effect in the Masks group makes a green or
  blue screen transparent. Its key colour (hue, saturation, lightness) is
  picked with the eyedropper from the Program monitor or typed;
  Similarity (0.01 to 1) says how close a colour must be and Softness (0 to
  1) how gradual the edge is. The match is on colour, not brightness, so a
  shaded part of the screen keys too. Spill (0 to 1, default 0.5) takes
  the screen's colour out of what remains: for a green key, green is held
  down toward the other channels; for a blue key, blue is. Spill does
  nothing for a key that is neither green nor blue. It uses FFmpeg's
  LGPL `chromakey` and `despill` filters. The key multiplies the clip's
  transparency, so it combines with masks above it in the stack. Defaults
  are a typical green screen.
- **Show Matte.** View › Show Matte, or the Show Matte button under a key
  in Effect Controls, shows the top clip at the playhead as its
  transparency in grey on the paused Program monitor: white is kept and
  black is keyed out. It is a view setting only, neither saved nor
  exported; during playback the picture shows as usual.
- **Per-point feather.** Each Path Mask point gets a feather added to the
  mask's own, blended along the edge between points, and keyframable.
- **Adjustment layers.** Project › New › Adjustment Layer makes a clip with
  no media whose effects and opacity apply to the tracks beneath it during
  its span, the same in paused preview and export.
- **Stabilise.** A clip action analyses the source once with Prism's own
  block matching (not the GPL vidstab) and caches the result by source
  fingerprint. Smoothing strength and an automatic crop-zoom are the
  settings. The correction is kept apart from the clip's Motion and
  keyframes and applied on top of them.

## Stabilise

Resolved 2026-12-23 (issue #505, part 4 of four; approved with the rest of
the compositing plan):

- **The effect.** Stabilise is an effect in the Effects browser's Repair
  group, with Smoothing (0 to 1, default 0.5) and Crop to fill (0 or 1,
  default on). It moves the picture rather than filtering it: its
  correction goes on top of the clip's Motion and keyframes as one
  transform, wherever it sits in the stack, so masks and other effects
  move with the picture. The first enabled Stabilise counts; its settings
  are not keyframed. Bypassing it turns it off.
- **Analysis.** Prism's own block matching, not the GPL vidstab
  (ADR-012). The source is decoded at its own frame rate, grey, 320
  pixels on its longer side. In each frame up to 48 spots, the most
  corner-like in each cell of a grid over the middle 80%, are matched
  against the frame before, coarse to fine over three sizes with
  sub-pixel refinement. Edges alone and flat areas are skipped, since
  they match anywhere along themselves. A shift and a small turn are
  fitted by consensus: the movement most spots agree with is the start,
  and spots that disagree, such as a passer-by, are left out. The
  movements add up to the camera path. A frame with too little to match
  counts as still.
- **Smoothing and crop.** The path is smoothed with a Gaussian whose
  sigma is Smoothing × 2 seconds. Past each end, the path is reflected
  about a straight line fitted to its last frames, so a steady pan carries
  on and a shaken end frame does not pull its neighbours. Each frame is
  moved from where it is to where the smoothed path puts it. Crop to fill
  zooms about the centre just enough that no frame of the clip shows an
  edge, up to 2×; past that the edges show.
- **Storage and caching.** The analysis belongs to the source, not the
  clip: it is saved with the project (schema v59), tied to the source's
  fingerprint, and shared by every clip of that source. Studio also caches
  it in the project's cache folder under the fingerprint, so the same file
  is never decoded twice. Relinking a source forgets its analysis.
- **Studio.** When a clip has Stabilise and its source has no analysis,
  Studio analyses it in the background, one source at a time, with
  progress on the feedback line. Until it finishes, the clip plays as
  shot. A finished analysis is measured, not edited, so it adds no undo
  step: it goes into the project and into every undo and redo state that
  holds the source. Undoing past the edit that added Stabilise therefore
  keeps it. Paused frames, playback (each frame placed on its own, as with
  Motion keyframes), dissolves, stacked layers and mask outlines all use
  the corrected transform.
- **Export.** A stabilised clip is exported frame by frame with its
  correction. Through a dissolve, each side's correction holds where it
  is at the cut, as keyframed Motion does. An export analyses any
  stabilised source that has no analysis, so a script can add Stabilise
  and export at once.
- **Not yet.** No rolling-shutter or zoom correction. Analyses are not
  checked against a source file changed in place (relinking is). The
  correction treats non-uniform Motion scale as uniform when it turns the
  picture.

## Adjustment layers

Resolved 2026-12-22 (issue #505, part 3 of four; approved with the rest of
the compositing plan):

- **What it is.** An adjustment layer is media with no picture: an asset
  whose source path is `prism-adjustment:<its own id>`, added by the
  engine's `AddAdjustmentLayer`. Its clips go on video tracks like any clip,
  at any length, and are edited, linked, copied, saved and scripted the
  same way (no schema change). It cannot be imported, relinked, proxied or
  placed on an audio track.
- **What it does.** During its span a clip of it puts its effects (in
  order, bypass respected, keyframes evaluated) on the picture made by every
  video track beneath it, then lays the result over that picture at its
  opacity. Tracks above are untouched. Its Motion and crop settings and its
  blend mode do nothing.
- **Export.** Sequence export composites the tracks beneath, filters the
  span (per frame when the clip has keyframes) and overlays it back. A
  still frame is filtered the same way. A transition touching an adjustment
  clip, and single-track export of a sequence holding one, are refused.
- **Studio.** The Project panel's New Item › Adjustment Layer and the
  command palette's New adjustment layer add one and place a 5-second clip at the
  playhead on the first video track above everything playing there, or on
  a new top video track, selected, as one undo step. Effects go on it from
  the Effects panel as on any clip. The Project panel and the timeline name
  it "Adjustment Layer" and show it online. Paused Program frames stack the
  layers beneath, run the picture through its effects with `FFmpeg` and lay
  it back at its opacity; during playback each frame is made the same way,
  so frames may drop. Masks and tracking on the layer are refused.
- **Scripts.** `addAdjustmentLayer` (`id`), in the JavaScript, Python and
  TypeScript SDKs; snapshots report `adjustmentLayer: true` on its media.

## Per-point mask feather

Resolved 2026-12-23 (#505, part 2 of 4; see also "Compositing (#505)"):

- **Model.** Each Path Mask point has a feather of its own, 0 to 0.5
  picture, added to the mask's Feather at that point. Between two points
  it blends linearly along the edge, so one stretch can be soft while the
  rest stays sharp. It applies to whichever shape the point belongs to.
- **Keyframes.** Point feathers come after every point's six numbers in
  the effect's settings (point `i` of `n` is setting `3 + 6n + i`), so
  settings keyframed before they existed keep their meaning. They
  keyframe like any setting.
- **Studio.** With points selected on the paused Program monitor, a
  feather field below the shape bar sets their feather in one undo step;
  on a keyframed path it sets keyframes at the playhead, as moving a point
  does.
- **Storage.** Schema v60; masks saved before open with no point feather.

## Timeline interchange (#506)

Resolved 2026-12-23. A new crate, `prism-interchange`, in pure Rust: no
Python OpenTimelineIO is needed to run Prism. Three parts, each its own pull
request.

- **OpenTimelineIO.** `.otio` export and import, written and read directly
  as OTIO's JSON (`Timeline.1`, `Track.1`, `Clip.2`, also `Clip.1` when
  reading).
- **FCPXML.** FCPXML 1.10 export and import, read and written with the
  MIT-licensed `quick-xml` crate.
- **EDL and the way in.** CMX 3600 EDL export for one video track, Studio's
  File › Export Timeline and Import Timeline, and a `prism-cli` command.

What is carried: clips with their source ranges and media paths, gaps,
dissolves (and audio crossfades), sequence markers and markers on the clips'
media, constant speed, frame holds, track enable, mute and lock, and track and
clip names. Effects, masks, keyframes, Motion, blend modes, fades, titles and
captions are not carried. Nested sequences and adjustment layers are
written as gaps. Dips, wipes, pushes, slides, irises and clock wipes are
written as dissolves, and their direction, softness or colour is left out. Each export and import lists what it left out or changed in a
report of plain sentences, so nothing is dropped silently.

Prism's own details that a format has no field for, such as a locked track,
linked clips, a dip's kind or a marker's exact colour, go in the format's
metadata (`metadata.prism` in OTIO), so a Prism-to-Prism round trip keeps
them; other editors ignore them.

Import makes a new sequence in the open project as one undoable step. Media
already in the project is reused by path; other files are added, with
relative paths resolved against the file's own folder. A file that is not
found is added offline, to be relinked, and the report says how many.

What Prism cannot play is changed and reported, not refused:

- A transition whose incoming clip has too little media before its in-point
  moves to start at the cut.
- An off-centre transition is centred.
- A transition not between two clips is left out.
- A speed outside 0.1× to 10× is limited to that range.
- A reversed clip plays forward; Clip › Reverse reverses it.
- A frozen audio clip plays normally.
- A clip with no media file becomes a gap.

Times come back exact: OTIO's floating-point frame counts are read at the
NTSC rates (24000/1001 and the like) or whole rates, exact on whole frames.
Audio times written at the sample rate read exactly too.

Round-trip tests use fixture timelines in `fixtures/interchange/`. With
`PRISM_PYTHON` naming a Python that has `opentimelineio`, the library itself
also reads Prism's file and writes it back for Prism to read again.

FCPXML (part 2), settled while building it:

- **Writing.** Final Cut's magnetic timeline has no tracks, so Prism keeps
  every track's timing exact this way:
  - The primary storyline is one gap as long as the sequence.
  - Each track is a storyline connected to that gap on a lane of its own:
    video lanes upward from 1, audio lanes downward from -1. The track's
    clips, gaps and transitions are in order inside it.
  - Sequence markers sit on the gap.
  - Clips carry `srcEnable`, so a picture clip brings no sound of its own.
  - Speed and frame holds are written as a `timeMap`.
  - Link groups are written as `com.prism.link` metadata.
  - FCPXML has no locked tracks and no marker colours, so the report lists
    them as left out.
- **Reading** turns the magnetic timeline into tracks:
  - The primary storyline is V1, and each lane of connected clips or
    storylines is a track of its own. Where a lane's clips overlap, they
    spill onto another track.
  - A picture clip that also carries its sound brings that sound onto an
    audio track beneath, linked to it.
  - `clip` elements play the `video` or `audio` inside them, and a
    `timeMap` gives speed or a frozen frame; a changing speed plays at its
    average.
  - Synchronised, multicam, compound and generated clips become gaps, and
    the report says how many.
  - Times are exact rationals in FCPXML, so they read exactly. A start
    timecode (such as 01:00:00:00) is allowed for.
- **Validation.** With `PRISM_FCPXML_DTD` naming an FCPXML 1.10 DTD,
  `xmllint` checks what Prism writes. Apple ships its DTD only inside Final
  Cut Pro, so it is not included.

EDL and the way in (part 3), settled while building it:

- **EDL export.** A CMX 3600 EDL holds one video track, so Prism writes the
  first one. The report lists other tracks as left out.
  - Every event uses reel `AX`, with `* FROM CLIP NAME:` and
    `* SOURCE FILE:` comments naming the file, as other editors write them.
  - The record side starts at 01:00:00:00. Timecode is non-drop-frame,
    counting 30 frames a second at 29.97 fps, unless the sequence counts in
    drop-frame (see "Drop-frame timecode"). Times between frames round to
    the nearest frame, and the report says so.
  - An EDL dissolve begins at its cut. A Prism dissolve that starts before
    the cut moves the cut back to where the dissolve starts, and the
    incoming clip shows its media from that point; Prism already requires
    that media.
  - Speed and frame holds are `M2` lines.
  - Sequence markers within a clip are `* LOC:` comments after its event.
    Markers on media, and sequence markers in gaps, are reported as left
    out.
  - EDLs are export only.
- **Studio.** File › Export Timeline… writes the open sequence; the chosen
  file's extension picks the format. File › Import Timeline… adds an
  `.otio` or `.fcpxml` file as a new sequence, in one undo step, and opens
  it. Both say on the feedback line what was left out. Both are in the
  command palette.
- **`prism-cli`.** `export-timeline --project --sequence --output` and
  `import-timeline --project --input` do the same, printing each report
  line. `docs/CLI.md` has examples.

## Variable frame rate (#507, part 1)

Phone and screen recordings often space their frames unevenly. Prism's
timing is exact rational time, so a clip of such media still trims at the
right moment, but its frames don't land one per sequence frame, and cuts
and sync drift by up to a frame. Settled while building it:

- **Detection.** Inspection compares the stream's nominal rate with its
  average rate. When they differ, the Metadata panel shows the frame rate as
  "Variable, N fps on average" and points to File › Conform Frame Rate.
  Packet timing (`inspect_video_packet_timing`) confirms it in the tests;
  it isn't run on every import because it reads the whole file.
- **Conform rate.** The stream's nominal rate when that is a standard rate
  (23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60 or 120): phones record at
  one and drift below it on average. Otherwise, the standard rate nearest the
  average, by ratio. Conform to Sequence Rate uses the active sequence's rate
  instead, for any video.
- **The copy.** One frame on every tick of the rate, each the source frame
  nearest that moment (`fps=…:round=near`), so frames keep their times and
  clip ranges stay valid. Picture is ProRes 422 HQ (10-bit 4:2:2, from
  FFmpeg's LGPL `prores_ks`); sound is copied to 24-bit PCM, unchanged. It
  is written beside its destination first and never replaces a file.
- **Where it goes.** The project cache, as
  `conformed/<media ID>-<count>_<scale>.mov`, as reversed renders are. The
  media item is relinked to the copy in one undo step, so every clip of it
  uses the copy in preview, playback and export, and Undo goes back to the
  original. A copy already made for that media and rate is reused, and a
  conformed copy isn't conformed again.
- **Running it.** In the background, one at a time; Cancel Conform in the
  command palette stops it and leaves no partial file. The project must be
  saved first, because the cache sits beside the project file.

## Image sequences (#507, part 2)

Renders and animation often arrive as numbered pictures. Settled while
building it:

- **Finding the run.** Pick any one frame. Its name must end in a number
  before the extension (`shot_0042.png`, `render.042.exr`). The run is
  every picture in that folder with the same name before and after the
  number and the same number of digits, from the picked one back and on
  while no number is missing, so a gap ends the run. A run needs at least
  two pictures. PNG, JPEG, TIFF and EXR are accepted.
- **Frame rate.** File › Import Image Sequence › At Sequence Rate uses the
  active sequence's rate; the same submenu offers 23.976, 24, 25, 29.97,
  30, 50, 59.94 and 60 fps. Each picture is one frame.
- **One movie.** The run is rendered once into ProRes 4444 (10-bit 4:4:4
  with alpha, FFmpeg's LGPL `prores_ks`), so transparency is kept, and the
  project uses that file. Preview, playback, export, proxies and every
  other media feature then treat the sequence as ordinary video, with no
  per-feature support needed. EXR pictures are converted to ProRes's video
  range, so values above white are clipped.
- **Where it goes.** The project cache, as
  `sequences/<prefix>[first-last] <rate>fps.mov` (for example
  `render.[001-120] 24fps.mov`), which is also its name in the Project
  panel. It is added as one media item in one undo step. A run already
  rendered at that rate is reused, and adding it twice at the same rate is
  refused.
- **Running it.** In the background, one at a time; Cancel Image Sequence
  Import in the command palette stops it and leaves no partial file. The
  project must be saved first, because the cache sits beside it.

## Multicam (#508)

Approved as proposed. Built in three parts: (1) engine, storage, sync and
scripting; (2) Studio's New Multicam Source and Switch Angle; (3) the
Program monitor's angle grid and live switching.

- **Model.** A multicam source is 2 to 9 angles. Each angle is a media file
  in the project with a delay that lines it up with the others: at shared
  time `t` the file shows its own time `t − delay`, and the first camera to
  roll has no delay.
  - A multicam clip is an ordinary clip of one angle's file that also
    records its source and angle. Export, preview, playback, interchange and
    every edit therefore work unchanged; a split, duplicate, copy or
    duplicated sequence keeps the angle.
  - The existing `MulticamPlan` validation types in `prism-project` describe
    switch plans in the abstract; nothing used them, so they stay as they
    were, and the model lives beside them.
- **Switching.** Switching angle keeps the clip's place and length and
  shows the same moment from the other angle: the source start moves by the
  difference between the two delays, and so do a held frame and a time
  remap's points.
  - An angle that was not yet recording at the clip's start is refused, as
    is an angle the source does not have.
  - A clip of one of the source's files can be switched too; it becomes a
    multicam clip.
  - Giving a multicam clip another angle's file plays that angle; any other
    file makes it an ordinary clip.
- **Sound.** By default the sound follows the picture: switching a picture
  clip switches the sound linked to it. A source can instead keep its sound
  on one angle, and then switching the picture leaves the sound alone.
- **Sync.** Each method finds when every file starts on a shared clock; the
  delays count from the earliest.
  - *Timecode*: the timecode each file's picture recorded, at its frame rate.
    Drop-frame timecode (`;` or `.` before the frames) skips frame numbers 0
    and 1 (0 to 3 at 59.94) each minute but every tenth.
  - *In points*: one in point on the same moment in every angle, such as a
    clap.
  - *Sound*: each file's sound against angle 1's, using Prism's own
    cross-correlation, within a minute either way, to the millisecond.
    - The first ten minutes of each file are compared at 8 kHz, as onset
      envelopes (how sharply loudness rises each millisecond). Different
      microphones, gains and distances therefore still match.
    - A match is refused unless its strength is at least 0.2 and it beats
      every other match at least 150 ms away by a quarter.
- **Commands.** Each is one undo step:
  - `CreateMulticamSource`.
  - `RemoveMulticamSource`, refused while clips use the source.
  - `SetMulticamSound`.
  - `SetClipAngle`.
- **Storage.** Schema v61 adds three tables (`multicam_source`,
  `multicam_angle`, `clip_angle`); older projects open with none.
- **Scripting.** `createMulticamSource`, `removeMulticamSource`,
  `setMulticamSound` and `setClipAngle` are in the protocol and all three
  SDKs.
  - Snapshots list `multicamSources`, and a multicam clip reports its
    `angle`.
  - Clipboard clips carry `angle`; a paste keeps it when the project has
    that source.
  - Sync needs FFmpeg, so it is not a protocol operation. Scripts give the
    delays.
- **Studio (part 2).** Settled while building it:
  - *New Multicam Source.* It is in File, the Project panel's New Item menu
    and the command palette. It opens a dialog with a name, the project's
    media files to tick as angles, and the sync method.
    - The Project panel selects one item at a time, so the selected item
      starts ticked as angle 1, and angles are numbered in the order they
      are ticked.
    - In points come from the Source monitor: Mark In on a media item is
      remembered for that item during the session, so marking the clap in
      each angle and choosing *In points* lines them up at once.
    - Timecode and sound are read in the background; *Cancel lining up
      multicam angles* in the command palette stops it.
    - A problem, such as an angle with no In point or no timecode, is shown
      in the dialog or on the feedback line, and nothing is added.
  - *In the Project panel.* Multicam sources are listed above the media,
    with their angle count and sound angle. Each can be dragged onto the
    timeline like media, or double-clicked to place it at the playhead. Its
    right-click menu has Insert at Playhead, the sound choice (follows the
    picture, or kept on one angle) and Remove.
  - *Placing.* Angle 1's picture and the sound angle's sound are placed,
    linked, as one multicam clip.
    - The clip covers only the time when every angle was recording, so it
      can switch to any angle at any point. Otherwise a camera that started
      late or stopped early would refuse the switch.
    - It overwrites what was there, in one undo step.
  - *Switching.* Clip › Switch Angle lists the angles of the multicam clip
    under the playhead, with the current one checked. Keys 1 to 9 do the
    same; Shift+1 to 9 still focus panels.
    - The clip switched is the selected clip if it is a multicam clip under
      the playhead; otherwise the multicam clip on the highest video track
      there.
    - During playback the same keys cut instead (part 3).
- **The angle grid (part 3).** Settled while building it:
  - *Where.* Over a multicam clip, the Program monitor shows every angle at
    the playhead in its left half, 2 × 2 for up to four angles and 3 × 3
    for more, and the picture in its right half. The current angle is
    outlined. View › Multicam Angles in Program (also in the command
    palette) turns the grid off; it is on by default and only appears over
    a multicam clip.
  - *Frames.* Each angle shows its own file at the moment the clip plays,
    from its delay; an angle not recording then says so. Frames are decoded
    at 320 × 180, letterboxed, all angles at once in the background. Paused,
    the grid follows every playhead move; during playback it refreshes at
    most every 0.4 s, so it does not compete with playback. Speed is taken
    into account, but a time remap's curve is not, so a remapped clip's
    grid shows its frames at constant speed.
  - *Cuts.* Clicking an angle, or pressing 1 to 9, switches the whole clip
    while paused. During playback it cuts: the clip, with its linked sound,
    splits at the playhead's nearest frame and the part after it switches.
    Each cut is one undo step and is saved at once, so playback carries on.
    A cut at the clip's very start just switches it.

## Interface language (#510, part 1)

The interface can be shown in another language. Settled while building it:

- **Second language.** French, as the first translation, chosen to prove
  the mechanism; any other language is one more catalogue file and one
  more `Language` variant.
- **Catalogue.** `apps/studio/locales/fr.json` maps each English label to
  its French text. It is built into the program, so nothing is downloaded
  and a missing file cannot stop Studio starting. A label with no entry is
  shown in English rather than left blank.
- **Where it is translated.** In the shared builders, so every menu item,
  submenu, menu title, `Action` button and hint, the launcher (command
  palette) titles and descriptions, the header tabs and the Home page are
  translated without each panel asking. Panel contents, status messages,
  inspector fields and dialog text are still English; they follow in later
  parts.
- **Choosing it.** View › Language lists each language in its own name
  (English, Français). The choice applies at once, without a restart, and
  is saved in `language.json` beside the recent-projects list. With no
  saved choice, Studio follows the system locale (`LC_ALL`,
  `LC_MESSAGES`, `LANG`) and otherwise uses English.
- **Screen readers.** Translated labels are what AccessKit reports, so a
  screen reader announces the French names too.
- **Kept complete.** A test reads the Studio source for every label the
  builders show and fails when one has no French entry, or when the
  catalogue holds an entry no label uses. An offscreen test switches to
  French and checks the names a screen reader receives.
- **Layout.** Header tabs and the Continue editing button size themselves
  to their label, because French words are often longer.

## Interface language: panel contents (#510, part 3)

Panel text moves to the catalogue file by file. Settled while doing it:

- **Every drawn string is checked.** A test reads the egui sources as
  tokens and finds each literal that looks like interface text (capital
  first letter, or a sentence). Each must be passed to a call that
  translates it (`tr`, `tr_with`, `tr_args`, or a shared builder that
  calls `tr` itself), to a call that never shows it (ids, logs), or be on
  a short list of protocol strings. Files not yet moved are listed in the
  test and come off that list as they are translated, so new English
  cannot slip in where the work is done.
- **Tables and `match` arms.** Labels kept in tables are wrapped in
  `en("…")`, which does nothing at run time and tells the test the text
  is translated where it is drawn. Ids that only happen to look like words
  (a tab's key) are wrapped in `ident("…")`. A literal in a `match` pattern
  or a comparison is treated as an id.
- **Text with values.** `tr_with` fills one `{}`; `tr_args` fills several
  in order, and a translation may number them (`{1} … {0}`) to reorder
  them. A test checks that every translation keeps its English
  placeholders.
- **Data stays as it is.** Undo history and metadata field names are
  stored in English and translated where they are shown, so a project
  opened in another language reads correctly. Clip, media and marker names
  are never translated.
- **Searching.** The effects browser matches the English and the
  translated names, so either language finds an effect.
- **Long text wraps.** An empty panel's hint wraps to the panel's width.
- **Status messages.** The status line shows each message in the
  interface language, so a message written in English anywhere in Studio
  is translated where it is read. Messages that carry a value are
  translated where they are written.
- **Names made in the project crate.** Effect names, descriptions and
  setting labels, blend modes and caption style presets come from
  `prism-project`, outside the scanned files. Studio translates them where
  they are drawn, and a test lists every one of them and fails when the
  catalogue lacks it. Settings built from parts (`Reds hue`, `Master 25%`)
  have whole entries, so French can order the words its own way.
- **Effect Controls search** matches a setting's English and French
  names, as the effects browser does.
- **Every panel is covered.** The scan's list of files still to move is
  gone: every egui source file is checked. Loudness targets, audio types
  and Sound panel controls join the project-crate names that a test
  requires in the catalogue. Automation modes (Read, Touch, Latch, Write)
  keep their English names in French, as French editing software does.

## Accessibility (#510, part 2)

Settled while building it:

- **Screen-reader names.** Every control a pointer can click carries a name
  AccessKit reports. Hand-drawn controls are named where they are drawn:
  the timeline ruler, tracks, clips and track headers, the Program monitor
  and its position bar, the audio meters and clipping lamps, media cards
  and rows, marker, caption, text, effect and history rows, colour wheels,
  curves and sliders, section headers and transcript words. Search fields
  are named by their placeholder. Names of things the user made (clips,
  tracks, markers, words) are read as they are. Interface names are
  translated. A test opens each workspace with a clip, a track and a media
  item loaded and fails when any clickable control has no name.
- **Keyboard reach and focus.** Tab and Shift+Tab move through the
  controls, and the arrows move between them once one has focus. Space or
  Return presses the focused control. While a control has the keyboard
  focus, those keys go to it and do not also play or step the timeline.
  Escape clears the focus. Clicking with the pointer gives a button no
  focus, so editing shortcuts work as before.
- **Visible focus.** The focused control gets a 2-point light-violet ring
  (`ACCENT_TEXT`, at least 7:1 on every surface), drawn above everything,
  so hand-drawn controls show focus too. Text fields keep their own violet
  border.
- **High contrast.** View › High Contrast keeps the violet/graphite palette
  but brightens secondary text, faint text, borders and dividers. Secondary
  and faint text then reach 4.5:1 and borders 3:1 on every surface,
  hovered and selected rows included. It applies at once, egui's own menus
  and windows included, and is saved in `contrast.json` beside the
  recent-projects list. Tests check those ratios, and that the main text,
  accent and status colours reach 4.5:1 (accent 3:1) in both modes.
- **Dragged values from the keyboard.** With the keyboard focus on a
  mixer fader, a colour slider, wheel, curve or Hue/Saturation point, an
  ease handle or the comparison wipe, the arrows change its value instead
  of moving the focus: a decibel per press on a fader, a hundredth of the
  range on sliders, curves and the wipe, a hundredth of the radius toward
  the arrow on a wheel. Shift makes a press ten steps. On a curve, Left and
  Right choose the point and a ring marks it. Home returns the control to
  neutral, as a double-click does, and does not move the playhead. Each
  press is one undoable edit. Screen readers can move the focus to these
  controls, and the fader reads as "A1 fader" with its gain. Timeline
  drags already have keyboard commands (nudge, trim, the playhead keys),
  and the shapes dragged on the Program monitor have number fields in
  Effect Controls.

## GPU rendering (#509)

**Question.** How should Prism render on the GPU (ADR-003), and how is it
kept identical to what the CPU and export draw?

**Answer (approved 2026-12-25).** In three parts:

1. A `prism-gpu` crate renders a plain frame plan, holding no wgpu types,
   with wgpu. It covers clip transform, crop and opacity, the five blend
   modes, dissolve and the video transitions, and the colour and common
   effects. Any other effect is applied by `FFmpeg` before the frame goes to
   the GPU. Tests hold GPU output to the CPU within 2/255 per channel. It
   falls back to the CPU when there is no GPU adapter or the device is lost.
2. Studio's Program monitor renders on the GPU, sharing egui's wgpu device
   with no readback. Playback composites every visible track, not only the
   top clip. View › GPU Rendering, on by default. 4K playback is measured in
   `PERFORMANCE_BASELINES.md`.
3. Opt-in "Render on GPU" for export: `FFmpeg` decodes, the GPU composites,
   `FFmpeg` encodes. It is checked against the current export and the gain
   measured. CPU export stays the default until they match.

**Part 1 notes.**

- **The plan.** A `FramePlan` is a canvas size and layers stacked bottom
  first over opaque black. Each layer is a decoded RGBA picture with the
  second half of its clip transform (scale, rotation, opacity, position;
  crop, fit and anchor were applied when the picture was made), a blend
  mode, optional colour effects, and an optional transition into an
  incoming picture with its own transform and colour.
- **Same arithmetic as the CPU.** Compute shaders work on packed RGBA in
  storage buffers so every step can follow the CPU exactly. Scaling uses the
  CPU's bicubic taps, computed once and uploaded. Rotation steps through
  16.16 fixed point, with the 41-bit products split across two 32-bit
  halves. Placement offsets and the opacity table come from `prism-render`.
  Blending is `prism_compositor::composite_over`, rounded per layer.
  Transitions use `prism_render::mix_transition`, which Studio's Program
  monitor now also calls, so there is one copy of that arithmetic. Measured
  against the CPU, nothing differs by more than 1/255.
- **Colour effects through a table.** Curves, Tone, Color Wheels, and Basic
  Color using only temperature and tint map each colour to another, and
  `FFmpeg` runs their filters in RGB whatever the source. `FFmpeg` runs the
  stack's trailing run of such effects (`prism_render::colour_table_start`)
  once over `haldclutsrc=level=16`, every 8-bit colour, which takes 0.15 s
  and gives a 48 MiB table. The GPU looks each pixel up. Against `FFmpeg`
  applying the same effects in Prism's layer graph to a 4:2:0 YUV source,
  the difference is 0/255. `FFmpeg` stays a separate executable (ADR-012).
- **Effects that stay with `FFmpeg`.** Black & White (`hue`), Vignette,
  Gaussian Blur (`gblur`), Sharpen (`unsharp`), and Basic Color's exposure,
  contrast and saturation are not drawn on the GPU. They work on the
  source's YUV planes: blur and vignette on half-resolution chroma, sharpen
  on luma alone, and exposure in floating point that keeps colours outside
  the RGB range. A picture that has already been converted to RGBA has lost
  that information. `FFmpeg` applying them to decoded RGBA rather than the
  YUV source differs by up to 193/255 (exposure), 92 (blur), 29 (vignette),
  22 (Black & White), 21 (sharpen) and 5 (contrast and saturation). Matching
  them would mean re-implementing `FFmpeg`'s YUV arithmetic inside Prism.
  Those filters are LGPL code, while Prism is
  Apache-2.0 and calls `FFmpeg` only as a separate program. So `FFmpeg`
  applies them before upload, and only the colour-only effects after the
  last of them reach the GPU.
- **Fallback.** `FrameRenderer` draws on the GPU while it works. When there
  is no adapter, the device is lost or the GPU reports an error, it draws
  that frame and all later ones on the CPU and says why. A frame too large
  for the device goes to the CPU on its own. Buffers are filled through the
  queue rather than mapped at creation, so a lost device returns an error
  instead of panicking. A test destroys the device mid-session.
- **Speed.** A four-layer 4K frame takes 33 ms on the GPU, with upload and
  readback, and 266 ms on the CPU (`PERFORMANCE_BASELINES.md`).

**Part 2 notes.**

- **Every track plays.** With View › GPU Rendering on, playback streams
  each visible video track's clip from its own `FFmpeg` decoder and stacks
  them on the GPU in Normal, Multiply, Screen, Overlay or Add. Transitions
  mix the outgoing and incoming streams on the GPU. Titles and captions are
  drawn on a transparent layer laid on top; that matches drawing them on the
  frame within 2/255. Turned off, playback shows the top clip decoded on the
  CPU, as before.
- **Each layer is decoded as the CPU path decodes it.** A clip with no
  transform is fitted on black, on any track, as export draws it. Any
  other clip is decoded as a layer:
  crop, fit, anchor and its effects are applied by `FFmpeg` before upload,
  for the reasons in part 1. Scale, rotation, opacity and position are then
  applied on the GPU.
- **Shared device, no readback.** The renderer runs on egui's own wgpu
  device. It draws into an `Rgba8Unorm` storage texture that egui's renderer
  shows directly, so the frame is never read back. While the scopes are
  showing, the pixels are read back so they can measure the frame.
- **Frames that stay on the CPU.** Some frames take the existing CPU path,
  where `FFmpeg` renders each layer as export does: one under an adjustment
  layer (its effects run over the stack beneath) and one in a nested
  sequence. Frames with effect keyframes or a held or frozen frame took it
  too until #552 (see "GPU playback: held frames and keyed effects
  (#552)").
- **Deviation: paused frames stay on the CPU.** The design put the Program
  monitor on the GPU. Playback is on the GPU, but paused and scrubbed frames
  still use the CPU path. That path renders every layer's transform with
  `FFmpeg` exactly as export does. The eyedropper, Colour Match, reference
  capture and the export well read its pixels. A paused frame costs one
  frame of latency, not a stream, so the GPU would not be faster there.
- **Fallback.** If the GPU reports an error or the device is lost, that frame
  is drawn on the CPU from the same plan. Later frames use the CPU playback
  path, and Studio says once that GPU rendering stopped. The choice is kept
  in `gpu.json` beside the recent projects.
- **Checked and measured.** Three tracks (full frame; half size in Normal,
  Multiply or Screen; turned 20 degrees at 70% opacity), and a 16:9 clip
  with no transform over a full 4:3 frame: the GPU playback frame is within
  7/255 mean of the exported frame, and within 2/255 per channel of the
  same frame drawn on the CPU. Four 4K tracks play at 20.2
  fps on the GPU against 3.9 fps on the CPU (`PERFORMANCE_BASELINES.md`).
  (Measured with every track but one frozen; after #558, 14.3 against 3.7.)

**Part 3 notes.**

- **Opt-in.** Export › Video › Render on GPU was off by default, and the
  standard export is unchanged. The finished export says how its picture
  was composited. Since #554 it is on by default in Studio (see "Render on
  GPU by default (#554)").
- **`FFmpeg` decodes, the GPU composites, `FFmpeg` encodes.** Each clip gets
  one `FFmpeg` decoder, and so does each run of a keyframed clip's
  frame-long segments when crop, anchor and effects stay the same. The
  decoder uses the export graph's own inputs and filters up to the clip's
  layer: fitted on black for a clip with no transform, otherwise cropped,
  fitted, with its effects, and padded around its anchor. `prism-gpu`
  scales, turns, fades and places each layer, mixes transitions, blends the
  tracks and lays the still titles and captions on top, which are drawn as
  the export's title layers are. The frames go through a pipe to an
  `FFmpeg` encoder with the same mixed audio, encoder and container
  arguments.
- **Matching the graph exactly.** Three details make the GPU path agree
  with the `FFmpeg` graph:
  - A transition's progress counts whole frames from its start, as the
    graph draws a transition's own frames and then moves them onto the
    output grid. This matters when a transition starts between two frames.
  - For transitions other than a dissolve, a fitted picture is converted to
    RGB through `gbrap`, as the graph converts it for `xfade`.
  - In the graph, each track is converted to 4:2:0 at its overlay and keeps
    the chroma siting its decoder reported. Raw frames from a pipe have
    none and would be subsampled centred. The encoder is therefore told
    the siting is left, which is what 4:2:0 H.264 and HEVC report.

  With these, one clip exports bit for bit as the graph exports it.
- **What it does not draw yet.** A sequence with an adjustment layer is
  composited by the `FFmpeg` graph even with Render on GPU on, and the
  export says so. (Since #556, only an adjustment layer beyond a colour
  grade; see "Colour adjustment layers on the GPU (#556)".) Held frames, effect keyframes and animated titles were
  added by #549 (see "Render on GPU: held frames, keyed effects and
  animated titles (#549)").
  Without a GPU, or if the device is lost during an export, the frames are
  drawn on the CPU from the same plan.
- **Checked and measured.** The test sequence has three seconds and three
  tracks. V1 is two clips with a half-second push that starts between two
  frames. V2 is a half-size picture in Screen. V3 moves and turns by
  keyframes at 70% opacity. It also has a title and a tone. Every frame of
  the GPU export is within 0.20/255 mean of the `FFmpeg` graph's in H.264,
  and within 0.27 in ProRes HQ. At 4K the export takes 9.7 s on the GPU and
  28.2 s with the graph (`PERFORMANCE_BASELINES.md`). The standard export
  stays the default; whether it should change is a later decision.

## Export queue (#606)

**Question.** Editors deliver several files from one cut, for example a
ProRes master, an H.264 web file and a WAV mix. How should Prism export
them without the editor waiting for each export before setting up the
next?

**Answer (the recommended design, chosen 2026-12-27).**

- **Add to Queue,** next to Export, keeps the open sequence and the
  Export panel's current settings as a job: preset, format, loudness,
  limiter, captions, Render on GPU and destination. **Start Queue**
  appears while jobs are waiting and exports them one after another.
  Export still exports one file at once.
- **A snapshot per job.** Each job keeps a copy of the project as it was
  when it was added, so edits made afterwards, even while the queue
  runs, do not change it (as in Adobe Media Encoder).
- **The list** sits under Destinations. Each row shows the file name, the
  sequence and format, and the status: Waiting, Exporting, Done,
  Failed (with why) or Cancelled. Any job that is not running can be
  removed.
- **Failures and Cancel.** A job that fails, or whose destination has
  appeared on disk since it was added, is marked Failed and the queue
  goes on; Prism never replaces a file. Cancel stops the running job and
  the queue; the jobs not yet run stay waiting for Start Queue. When the
  queue ends, the status line says how many files were exported and how
  many failed.
- **One destination, one job.** Adding a destination that is already
  queued is refused, and so is exporting to it with Export. The same
  name in another format is a different file, so switching the Format
  and adding again makes a second deliverable.
- **Tests.**
  - A real-media test queues H.264 MP4, WAV and a third MP4 and then
    empties the sequence.
    - It writes a file at the third destination before starting.
    - It checks that the MP4 and WAV are exported from their snapshots
      (picture and sound, and sound alone, each 2 s).
    - It checks that the third job fails without touching the file, and
      reads the closing message.
  - A unit test covers the refusals and Remove.
  - An egui test covers Add to Queue, Start Queue and Remove.
- **Not yet.** Keeping the queue between sessions, running two jobs at
  once, and per-job ranges (In to Out).

## Make Subsequence (#604)

**Question.** Editors often move one section of a sequence into its own
sequence, to work on it separately or hand it to someone else. How should
Prism do this?

**Answer (the recommended design, chosen 2026-12-27).**

- **Where.** Sequence › Make Subsequence, Shift+U, and the Commands
  palette. It takes the marked range: In to Out, In to the end, or the
  start to Out. When nothing is marked, it takes the span of the selected
  clips.
- **What it holds.** Everything in the range on every track, starting at
  zero. Tracks keep their settings, and locked tracks stay locked.
  Effects, keyframes, links, fades and transitions inside the range are
  copied. Clips that cross In or Out are trimmed to the range. Markers
  inside the range keep their distance from In. Titles and captions that
  cross In or Out are shortened to the range, and captions keep the
  timing of the words that remain.
- **Built from tested commands.** It is one undoable step: duplicate the
  sequence, unlock the copy's locked tracks, remove or shorten markers,
  titles and captions outside the range, extract everything after Out and
  then everything before In on every track, and lock the locked tracks
  again.
- **The open sequence** does not change and stays open, as in Premiere.
  The new sequence is named "`<name>` Sub 01" ("Sub 02" for the next one,
  and so on) and appears as a tab.
- **Tests.** A unit test makes a subsequence of 5 s to 15 s from a
  sequence containing a locked video track with two clips, an audio clip
  across the whole range, markers, titles and a caption with words. It
  checks:
  - each clip's timeline start, source start and length;
  - that the locked track stays locked;
  - which markers and titles remain, and where;
  - the caption's new timing and remaining words;
  - the naming;
  - that the original sequence is unchanged.
- **Not yet.** A subsequence of only the selected clips' tracks, and
  dragging the range to the Project panel to make one.

## Linked Selection (#636)

**Question.** Linked picture and sound always edited together. How
should an editor move, trim or delete one side alone?

**Answer (the recommended design, chosen 2026-12-27).**

- **Linked Selection toggle.** A chain button in the Timeline header
  (after Snap), Sequence › Linked Selection and the command launcher. It
  is on by default and saved with the workspace.
- **While it is off,** clicking a linked clip selects only that clip, and
  its partner is not highlighted. Moving (also to another track),
  trimming, slipping, sliding, rolling, clearing, ripple deleting,
  splitting, duplicating and speed changes then apply to that clip
  alone.
- **Alt/Option-click** does the same for the clip clicked while Linked
  Selection is on, until the next plain click, as in Premiere.
- **The link is kept.**
  - A one-sided edit is one undoable step: unlink the selected clips'
    groups, make the edit, link the members that remain under the same
    link IDs.
  - A plain click (or turning the toggle back on) edits both sides
    together again, now out of sync where one side moved.
  - Deleting one side of a pair leaves no link, because a link needs two
    clips.
- **Edits that keep their own link bookkeeping stay linked:** Insert,
  Overwrite, Lift, Extract, Paste, and Link, Unlink, Group and Ungroup.
- **Not yet:** out-of-sync offset badges on clips.

## Paste Attributes shortcut (#634)

**Question.** Paste Attributes was only in menus. Which shortcut should
open it?

**Answer (the recommended design, chosen 2026-12-27).**

- Premiere's Ctrl+Alt+V (⌘⌥V on macOS) opens the Paste Attributes
  dialog in the Edit and Colour workspaces, in both keyboard presets.
- The Edit menu and the command launcher show it as "Ctrl/⌘ Alt V".
- On macOS, Option turns V into √. egui-winit falls back to the key's
  position for characters it has no key for, so the shortcut arrives as V.
- Remove Attributes keeps no shortcut, as in Premiere.

## Floating panels (#640)

**Question.** Every panel sat in a fixed group. How should an editor put
a panel such as the Audio Track Mixer or Scopes on a second display or
beside the Timeline?

**Answer (the recommended design, chosen 2026-12-27; part 1 of panel
docking).**

- **Undock Panel.** Right-click a Source group tab (Effect Controls,
  Properties, Audio Track Mixer, Audio Clip Mixer, Colour, Scopes, Sound,
  Timecode, Reference Monitor) and choose Undock Panel.
  - The panel opens in its own operating-system window (egui viewports),
    over the group's place, and leaves the group's tabs.
  - Each new window steps down and to the right, so none hides another.
  - The Source monitor stays docked.
- **Docking it back.** Close the window, press its Dock button, or use
  Window › Dock All Panels (also in the launcher). Dock All Panels also
  recovers windows that are out of reach.
- **Window menu.** A floating panel shows as checked there, and choosing
  it brings its window to the front.
- **Keyboard.** Shortcuts work while a floating window has the focus.
- **Saving.**
  - Floating panels, with each window's place and size, are saved with
    the workspace (`floatingPanels`; one window per panel, 160 to 8192
    points a side).
  - A window whose title bar would be off screen (for example on a
    display that is no longer connected) is centred on the screen when
    shown.
- **Where only one window is possible** (and in the offscreen tests),
  floating panels are windows inside Studio's own.
- **Accessibility, fixed along the way.** Panel group tabs had no
  screen-reader name. They are now named, with which tab is in front.
- **Not yet (later parts):** dragging tabs between groups, splitting
  groups, and floating the Project group's panels.

## Transparency in ProRes 4444 exports (#648)

**Question.** ProRes 4444 and 4444 XQ exports were always opaque, with
empty parts black. How should Prism deliver graphics with transparency?

**Answer (the recommended design, chosen 2026-12-27).**

- **The option.** Keep Transparency is a checkbox in Studio's Export panel,
  shown only for ProRes 4444 and 4444 XQ. The CLI's `export-sequence` takes
  `--alpha`.
  - Any other format is refused before any work
    (`ExportError::AlphaUnsupported`; the CLI names the two formats).
  - Jobs added to the export queue keep the choice.
- **What is clear.** Every part of the frame no clip covers:
  - gaps;
  - letterbox and pillarbox bands around media of another shape;
  - frames where no track has a clip.

  Clips, titles and captions keep their own transparency over that clear
  background.
- **How.** The export graph is built as usual and then rewritten:
  - a clear base, `format=rgba` before each pad and clear pad colour;
  - a final `yuva444p10le` picture, which the encoder is also given.

  FFmpeg's ProRes decoder reports these files as `yuva444p12le`.
- **GPU.** Transparency is composited by FFmpeg. Render on GPU steps aside
  for such exports and says why ("transparency renders with FFmpeg").
- **Not yet.** Transparency in the GPU compositor.

## Out-of-sync badges (#646)

**Question.** Linked picture and sound can drift apart when one side is
edited alone. How should Studio show this, and put it right?

**Answer (the recommended design, chosen 2026-12-27).**

- **Detection.** Each member of a link that plays the same media has an
  anchor: where its source time zero falls on the timeline
  (`timeline_start − source_start / speed`). A picture clip and a sound
  clip of the same media whose anchors differ are out of sync.
- **Badge.** Each one shows a red badge beside the link icon with the
  difference in sequence frames, measured from the first linked member of
  the other kind. "+5" means 5 frames later than its partner; "<1" means
  less than a frame.
- **Move into Sync** (right-click) moves the clip by the difference. When
  another clip is in the way, it is refused and suggests Slip into Sync.
- **Slip into Sync** keeps the clip in place and changes its source
  start. When the media would have to start before zero, it is refused
  and suggests Move into Sync.
- **Scope.** Only the chosen clip changes and the link stays. Each action
  is one undoable step.
- **Not yet.** Prism does not store media lengths, so Slip into Sync
  checks only that the new source start is not before zero, not that the
  range stays within the media.

## Custom keyboard shortcuts (#642)

**Question.** The Keyboard Shortcuts panel listed the Standard and Prism
layouts, but no key could be changed. How should an editor rebind keys?

**Answer (the recommended design, chosen 2026-12-27).**

- **Change.** Each row of the Keyboard Shortcuts panel has Change. The
  row then asks for the new keys:
  - press them, with Ctrl/⌘ and/or Shift if wanted, to assign them;
  - Esc cancels;
  - Delete or Backspace on its own clears the binding, which then shows
    "—";
  - Alt combinations are refused, because the shortcut table does not
    use Alt.
- **Conflicts.** Keys already used by another binding move to the
  changed one. The other is left without keys, and the status line
  names it.
- **Marking.** Changed rows say "Custom".
- **Saving.** Changes are kept per layout (Standard and Prism) in
  `Keyboard Shortcuts.json` beside the recent-projects list, so they
  apply to every project.
  - A change names the binding by its default keys, so it applies over
    the built-in table.
  - Dispatch and the panel both read the result.
- **Reset to Defaults** clears the current layout's changes.
- **Export and Import.** Export… writes all changes as a JSON file.
  Import… replaces them with a file's. A file that is invalid as a whole
  (unknown version, an empty or overlong key, two bindings with the same
  keys) is refused and changes nothing.
- **Not yet.**
  - Plain Delete and Backspace cannot be assigned, since they clear.
  - The Ctrl/⌘ shortcuts outside the table (Undo, Redo, Save, Save As,
    New, Open, Import, Add Edit) and the menu shortcut labels keep their
    keys. (Since #727 they are table rows, and menus show the table.)

## Remove Attributes (#610)

**Question.** Premiere's Edit › Remove Attributes returns chosen
attributes of the selected clips to their defaults. How should Prism do
this?

**Answer (the recommended design, chosen 2026-12-27).**

- **Where.** Edit › Remove Attributes…, after Paste Attributes. It
  opens the Paste Attributes dialog in remove mode: the title is "Remove
  Attributes", and the same five check boxes (ticked as last used) read:
  - Motion: back to the default position, scale, rotation and opacity;
  - Keyframes: all removed;
  - Speed: back to 100%, with nearest-frame sampling and pitch kept;
  - Audio fades: removed;
  - Video effects: all removed.
- **What it changes.** The selected clips, or their link group, in one
  undoable step. Video attributes apply to video clips and fades to
  audio clips, as with Paste Attributes.
- **Built on Paste Attributes.** It pastes from a copy of the first
  selected clip of each kind with those attributes at their defaults, so
  both commands follow the same tested steps: speed first, then motion,
  effects, keyframes and fades. When the selected clips already have
  none of the chosen attributes, it says there is nothing to remove.
- **Tests.**
  - A unit test removes motion alone and then everything from a video
    clip and an audio clip. It checks each default, that an unselected
    clip keeps its attributes, and the nothing-to-remove message.
  - The dialog test opens remove mode and checks that OK sends the
    remove command.
- **Not yet.** Removing a single effect from a group of clips, and
  removing blend mode, hold and time remapping.

## Crash reports (#616)

**Question.** When Studio crashes, autosave recovery brings the work
back, but nothing records why. What should Prism keep, and where?

**Answer (the recommended design, chosen 2026-12-27).**

- **A local report.** When Studio panics, on any thread, a plain-text
  report is written to "Crash Reports" in Studio's settings folder
  (beside `language.json`; `PRISM_CONFIG_DIR` moves it). The file is
  named "Prism crash `<UTC time>`.txt" and holds:
  - the time (UTC), Prism's version, and the OS and architecture;
  - the thread, the panic message and the source location;
  - a backtrace.

  It names no project, media or other file of the user's. Then the usual
  message is printed as before.
- **Nothing is sent.** No network and no service are involved. The user
  chooses whether to attach a report to a bug report.
- **Retention.** The 10 newest reports are kept; older ones are removed
  when a new one is written.
- **Next launch.** If there is a report not yet announced, the status
  line says once: "Prism closed unexpectedly last time. Help › Crash
  Reports… shows the report". Autosave recovery works as before.
- **Help › Crash Reports…** opens the folder in the file manager (open,
  explorer or xdg-open), or says there are no reports.
- **Tests.**
  - Unit tests check the report's contents, naming (a second report in
    the same second gets "(2)"), keeping ten, and announcing a report
    once.
  - A hook test panics a named thread and reads the report it wrote.
- **Not yet.** Reports for crashes outside Rust code (a GPU driver fault,
  for example), and including the last actions taken.

## Source format qualification (#620)

**Question.** Prism decodes through FFmpeg. Which source formats are
known to work from inspection through editing to export, and how is
that kept true?

**Answer (the recommended design, chosen 2026-12-27).**

- **The test.** A real-media test,
  `crates/prism-export/tests/source_formats.rs`, covers 17 formats. For
  each, it makes a two-second source of a known colour and a 1 kHz tone,
  inspects it, edits it onto a sequence and exports to H.264. It checks:
  - the inspected length and frame size;
  - the export's length;
  - the colour, within 12 per channel;
  - the loudness: the source's, less the centre pan law's 3 dB, within
    0.75 dB.
- **The formats.** Camera and mastering codecs:
  - H.264, H.265, ProRes 422 HQ, DNxHR HQ in MXF, MPEG-2 in TS, VP9,
    AV1, Motion JPEG, DV, FFV1.
  - Audio files: WAV, AIFF, FLAC, MP3, AAC, ALAC, Opus.
- **Missing encoders.** A format whose encoder the configured FFmpeg
  lacks is skipped and named. The test fails if most formats are
  skipped.
- **docs/SUPPORTED_FORMATS.md** lists the results and what is not
  qualified: camera raw, interlaced field order, HDR, alpha sources and
  long files.
- **Findings.**
  - Every format exported 3 dB below its source: the pan law, the same
    for all.
  - DNxHR's own coding shifts the test colour. FFmpeg alone reads it as
    55, 124, 195, and Prism reads it within 2 of that.
  - No format needed a fix.

## Clip groups (#613)

**Question.** Premiere's Clip › Group puts clips together so they select,
move and delete as one, including clips on the same track. Prism's links
keep one take's picture and sound in sync on different tracks. How should
grouping work?

**Answer (the recommended design, chosen 2026-12-27).**

- **Group and Ungroup.** Clip › Group (Ctrl/⌘ G) groups the selected
  clips, on any tracks including the same one. Clip › Ungroup
  (Ctrl/⌘ Shift G) dissolves the groups of the selected clips. Both are
  in the Commands palette too.
- **Separate from links.** A clip may be in a link and in a group at
  once, but in at most one group. Grouping clips that are already in
  groups merges those groups into one, in one undoable step.
- **Selecting.** Clicking a grouped clip selects the whole group, and
  Alt-click selects just that clip. Shift/Ctrl/⌘-click and marquee add or
  remove whole groups. Every edit that works on the selection then acts
  on the group: move, delete, ripple delete, copy and cut, and Paste and
  Remove Attributes. Linked partners come along as before.
- **Clips leaving the timeline** leave their groups, and a group left
  with one clip dissolves. Undo restores both clips and group. Duplicate
  Sequence and Make Subsequence copy groups.
- **Stored** in the project (schema v68, one row per member clip); older
  projects open with no groups.
- **Tests.**
  - Command tests group two clips on one track with a clip on another,
    and check the refusals (one clip, a clip in two groups, a locked
    track), pruning on delete and Ungroup.
  - A persistence test covers the round trip, the copy made by Duplicate
    Sequence and the migration from v67.
  - A Studio test checks click, Alt-click and Shift-click selection, a
    group delete with its linked sound, undo and Ungroup.
- **Not yet.**
  - A group badge on timeline clips.
  - Keeping both halves of a split clip in its group (the right half
    leaves it).
  - Group commands in scripts.

## Interlaced sources (#624)

**Question.** DV, MPEG-2 and broadcast HD are often interlaced: each frame
holds two fields from different moments. Prism showed them woven, so
anything moving combed in the preview and in exports. What should Prism
do?

**Answer (the recommended design, chosen 2026-12-27).**

- **Inspection** reads FFmpeg's `field_order`. Upper field first is `tt`
  or `bt` (the field shown first is what matters); lower field first is
  `bb` or `tb`. `VideoMetadata::field_order` holds it, and inspecting a
  file records it for the session.
- **Preview and export** put a deinterlacer first in an interlaced clip's
  filters:
  `bwdif=mode=send_frame:parity=tff|bff:deint=all`.
  - It runs in the stream, in stills, in the filter-graph export, in
    frame export and in the GPU export's decoders.
  - One frame comes out per frame, so the rate and timing are unchanged.
  - `bwdif` is motion-adaptive: still parts keep their full detail, and
    moving parts are interpolated from the field shown first.
  - It is LGPL-2.1, so ADR-012 allows it.
- **Progressive files and files that say nothing** are left as they are.
- **How it works.** The export graph is rewritten once: every interlaced
  input's `[N:v:0]` gets the deinterlacer. Each place that builds clip
  chains needs no change of its own.
- **Tests.**
  - Unit tests cover reading the order, and the graph rewrite.
  - Real-media tests use a bar that moves between fields, so its woven
    edges comb (17 on average). The export and the preview stream and
    still all come out under 2. A progressive source of fine lines keeps
    them.
  - Each test fails with the change taken out.
- **Not yet.**
  - ~~Overriding a clip's field order (Interpret Footage).~~ Done: see
    "Interpret Footage: field order (#652)".
  - Field-rate (double-rate) deinterlacing.
  - Interlaced export.

## Track names (#629)

**Question.** Tracks could be added, deleted, moved, locked and hidden,
but not named, and empty tracks piled up. What should naming and
clearing tracks do?

**Answer (the recommended design, chosen 2026-12-27).**

- **Rename Track…** is on the track header's right-click menu, on the
  Sequence menu (for the selected track) and in the command launcher.
  - It opens the rename dialog with the current name.
  - Names are trimmed and at most 64 characters, with no control
    characters. A blank name clears it.
  - Renaming is one undo step. It works on a locked track too, since a
    name changes no media.
- **Where the name shows.**
  - The header keeps its V1/A1 code, which targeting, source patching,
    shortcuts and messages use. The name is drawn along the header's
    bottom edge.
  - The header's screen-reader name becomes "V1 Interviews".
  - The Audio Track Mixer shows "A1 · Name".
- **Engine and storage.**
  - The engine command is `RenameTrack`, also a script protocol op.
  - Names are saved in the project: a `track_name` table, one row per
    named track (schema step from the previous version; older projects
    have none).
  - Duplicate Sequence and Make Subsequence copy names to the new
    tracks. Deleting a track drops its name.
- **Sequence › Delete Empty Tracks** removes every unlocked track with
  no clips in one undo step.
  - The sequence keeps at least one track of each kind it has: V1 or A1
    stays when all of that kind are empty.
  - Locked tracks are never removed.
- **Not yet:** track heights, and an Add Tracks dialog for several
  tracks at a chosen position.

## Track heights (#631)

**Question.** Every Timeline track was 40 points tall. How should tracks
be made taller, to see waveforms and thumbnails, or shorter, to fit many
tracks?

**Answer (the recommended design, chosen 2026-12-27).**

- **One track.** Drag a track header's bottom edge (the pointer becomes
  a vertical resize arrow) to set that track's height, from 28 to 160
  points (default 40). The edge's screen-reader name is "Height of V1".
- **Everything follows each track's own height:** headers, lanes, clips,
  transitions, the drop highlight, the selected gap, marquee selection
  and dragging a clip to another track (which moves it to the row its
  middle is dragged into).
- **All tracks.** Sequence › Expand Tracks (Shift+=) and Shrink Tracks
  (Shift+-), also in the command launcher, step every track through 28,
  40, 64, 96 and 160 points. A dragged height steps to the next size.
  - Both keys go by where they sit on the keyboard, as digits do,
    because Shift turns them into + and _.
  - They are in both keyboard presets.
- **Saving.** Heights are view state, like track targets. They are kept
  by canonical track UUID and saved with the project's workspace (Save
  Workspace), so there is no schema change and they are not on the undo
  stack. Default heights are not stored.
- **Bug found along the way (#632).** egui names the Minus key with the
  minus sign U+2212, so the Premiere preset's Minus (Zoom Out) never
  matched the shortcut table's "-". The key is now named "-", and a test
  presses it.
- **Not yet:** a separate height for each kind of track, and a minimised
  header layout.

## Camera card ingest (#595)

**Question.** Footage arrives on camera cards whose folders hold more than
the recordings (metadata, thumbnails, playlists), and long takes are split
across several files. How should Prism browse, import and copy a card?

**Answer (approved 2026-12-27).**

- **Card view.** Opening a camera card, or any folder inside one, in the
  Media Browser lists the card by recording instead of by file. The layouts
  read are Sony XAVC (`PRIVATE/M4ROOT/CLIP`), Sony XDCAM (`XDROOT/Clip`),
  AVCHD (`PRIVATE/AVCHD/BDMV/STREAM` and its shorter forms), Canon XF
  (`CONTENTS/CLIPS001`), GoPro (`DCIM/100GOPRO`) and any other `DCIM`
  folder (DJI, phones, most cameras). Each row shows the recording's name,
  its parts, its length, and the camera model and date from the camera's
  XML sidecar, or else from the file's own tags. Show Files goes back to
  the file list. `.mts`, `.m2ts` and `.mxf` are media types now.
- **Split recordings.** GoPro chapters (`GX010042`, `GX020042`…; older
  `GOPR0042`, `GP010042`…) and Canon XF parts (`AA000101.MXF`,
  `AA000102.MXF`…) belong together by name. Consecutive AVCHD files join
  when their timing runs on: one part's start plus its length is the next
  part's start within 0.1 s. Named parts with timecode must also run on by
  timecode. A split recording imports as one clip, joined in order without
  re-encoding (FFmpeg's concat demuxer, stream copy, into a QuickTime movie
  tagged with the camera's make, model and date). Import puts the joined
  movie in the project cache (`cards/<card name>/`) and Ingest puts it
  beside the copy (`<card name>/Joined/`). A movie already joined is
  reused.
- **Ingest….** Copies the selected recordings with their sidecars, or the
  whole card when none are selected (hidden files and system folders left
  out), to `<chosen folder>/<card name>/`, keeping the card's layout. Each
  file is written beside its place, flushed, read back and compared with
  the card's SHA-256 before it takes its name, and keeps the card's
  modified time. A file already there with the same contents counts as
  copied, so an interrupted ingest can be run again; a different file
  already there is left alone and reported. An `Ingest report <UTC
  time>.txt` lists every file with its SHA-256 and size, and every
  recording as OK or INCOMPLETE. Then the copies are imported. Progress
  shows in the status line; Cancel Import (and the Commands palette) stops
  it.
- **Partial or offline recordings.** A recording with a missing part
  (chapter or part numbers with a gap, or not starting at the first) or a
  file FFprobe cannot read is shown in red as Incomplete, with why, and
  cannot be selected. Import and Ingest skip it and name it in the status
  line. A copy that does not match the card is removed, the failure is in
  the report, and its recording is not imported.
- **Undo.** Everything one Import or Ingest brings in is one undoable
  step; media already in the project is not added twice.
- **Tests.** Unit tests read a card with every layout (sidecars, chapters,
  missing parts), find the card from a folder inside it, check
  continuity by timecode and by packet times, read Sony and Canon XML,
  copy with a check and remove a copy that does not match, and ingest
  chosen recordings and a whole card with a report. A real-media test
  splits a take into GoPro chapters and AVCHD transport-stream parts beside
  a separate take and an unreadable file, and checks the grouping, that
  each join is one 3-second movie with picture, sound and the camera tag,
  and a verified ingest. An offscreen Studio test opens a card in the
  Media Browser, clicks a recording and Import, then ingests the whole
  card and checks the joined copy, the report and the skipped file.
- **Not yet.** Panasonic P2 (picture and sound in separate files) and
  camera RAW formats; a second copy to another drive at the same time.

## Project Manager (#599)

**Question.** How does a project, with everything it uses, get moved to
another drive, archived or handed to someone else?

**Answer (the recommended design, chosen 2026-12-27).**

- **Where.** File › Project Manager… (also the Commands palette) opens a
  dialog. The collection goes in `<chosen folder>/<project> (Collected)/`
  with `Media/`, `Proxies/` and `LUTs/`, the new `<project>.prism` and
  `Project Manager report.txt`. The open project is never changed, and a
  folder that already exists is never written into.
- **Collect files and copy** (the default) copies every media file whole.
  Each copy is written under a hidden name, read back and compared with
  the original by SHA-256, then given its name, keeping the original's
  modified time. Two files with the same name become `name.mov` and
  `name (2).mov`.
- **Trim to used ranges** keeps, for each file, the span from the first
  to the last source frame the timeline uses, widened by handles (1 s by
  default, up to 10 s) and by any transition on a clip. The kept part
  starts on the frame at or before that point. It is re-encoded to ProRes
  422 HQ with 24-bit PCM sound in a QuickTime movie, or a 24-bit WAV for
  sound-only files, so it starts exactly where asked (a stream copy could
  only start on a keyframe). Clips on it move back by the same amount.
  Media whose timing depends on the whole file is copied whole: multicam
  angles, time-remapped or frame-held clips, stabilised media, media with
  source markers, and stills. So are files where trimming would keep 90 %
  or more. The report says which and why.
- **Options.** Leave out unused media (on by default) drops media that no
  clip or multicam angle uses, with its log, bin place and source markers.
  Include proxies (off by default) copies proxies of files copied whole.
  Without it, proxies are not part of the collection. LUT files are always
  copied.
- **Missing files** are listed in the report, and the collected project
  keeps pointing at their old paths.
- **Progress.** The run happens in the background, with each file shown in
  the status line. Cancelling or failing removes the half-made folder.
- **Tests.** Unit tests: unique names, rounding to frames (29.97 fps
  included), used ranges with handles, the copied-whole reasons, unused
  media left out with what is kept about it, missing files, and clips
  moved on trimmed media. A real-media test collects a 20-second 29.97 fps
  movie whose clip starts between frames, plus a sound file. The frame at
  the clip's new in-point in the trimmed copy matches the original's frame
  (and not two frames later), the movie keeps 4 s and the sound 3 s, and
  whole copies are byte-identical. An offscreen test opens the dialog,
  checks its defaults, collects, and is refused a second time into the
  same folder.
- **Not yet.** Keeping the original timecode in trimmed copies, one file
  per separate used range of a long file, and a choice of codec.

## Audio scrubbing (#591)

**Question.** Dragging the playhead while paused, and stepping a frame,
are silent. Editors play the sound under the playhead as you scrub. How
should Prism?

**Answer (approved 2026-12-27).**

- **Bursts.** While paused, each move of the timeline ruler or the
  Program scrub bar plays 80 ms of sound from the playhead, in the move's
  direction: reversed when dragging left (the shuttle's rate-aware seek,
  "Shuttle sound (#586)"). Stepping a frame (arrow keys, Program's step
  buttons, Playback menu) plays that frame's sound. Marker and Clip Grid
  jumps stay silent.
- **Ends by itself.** A burst is a seek with a length
  (`PlaybackSession::burst`): the output thread renders exactly that many
  frames, fading in over the first 256 and out over the last 256, then
  nothing until the next seek. So the sound stops within 80 ms of the
  pointer stopping, however late Studio next polls.
- **One session.** The first move opens a mix session that later moves
  reuse, keeping what it decoded. It closes after five idle seconds, and
  when playback, a shuttle or Source playback starts.
- **The setting.** Playback › Audio Scrubbing, Shift+S and the Commands
  palette turn it on or off. It is on by default and kept in
  `playback.json` beside the recent-projects list, so it holds for every
  project.
- **Tests.** A session test plays a 2,000-frame burst: whole between the
  fades, faded out at the end, silent after, and the clock stops; a
  backward burst is the mix reversed. The Studio journey drags the real
  ruler right and left and checks the sound plays and then stops near the
  playhead (past it going right, before it going left), that a frame step
  plays, that Shift+S turns it off (dragging is then silent) and on, and
  that playing closes the session. The setting saves, loads and defaults
  to on.
- **Not yet.** Scrubbing sound in the Source monitor, and bursts whose
  speed follows the drag's speed.

## Shuttle sound (#586)

**Question.** J (backward) and L at 2× or faster play the picture only,
since the mix engine plays forward at normal speed (see "Faster
shuttle"). Editors play sound while shuttling. How should Prism?

**Answer (approved 2026-12-27).**

- **Tape-style.** The playback session takes a rate with a seek
  (`PlaybackSession::seek_at_rate`, from 8× backward to 8× forward). Each
  output block then plays `|rate|` blocks of the mix: backward reverses
  them, and faster speeds average each run of `|rate|` frames into one, so
  the pitch rises with the speed as a tape's does (the averaging also
  keeps most aliasing out). Keeping the pitch at 2× to 8× would need a
  real-time time-stretch, which sounds choppy at those speeds; it was not
  chosen.
- **The clock follows the rate.** Each ring segment carries its rate, and
  the audio master clock counts every output frame as that many timeline
  frames, backward when negative. The shuttling playhead follows that
  clock, so picture keeps to the sound, as in normal play. After a speed
  change the playhead never steps back against the direction while the
  device's latency still holds the old speed's sound.
- **No stall.** A shuttle block waits at most 100 ms for its decoded
  chunks, then plays what is missing as silence. Decoding reaches
  `|rate|` times as far ahead, backward the nearest chunks first.
  Speeding up or turning round keeps the session and what it decoded. If
  the sound cannot start, or the device stops calling back, the shuttle
  goes on without sound by the wall clock, as before, and says so.
- **Unchanged.** Forward at normal speed is ordinary playback, export is
  unaffected, and shuttled sound is not added to the loudness readings
  (the level meters still move).
- **Tests.** A session test plays a mix backward, checks the samples are
  the reference mix reversed exactly and the clock runs down, checks 4×
  averages each four frames and advances the clock four times as fast,
  that rates past 8× play at 8×, and that a plain seek returns to normal
  speed. The Studio journey checks that 2× and J play sound, and that the
  sound's clock moves the playhead forward and backward.

## Caption and title fonts (#578)

**Question.** Captions and titles are always drawn in the bundled Inter,
and a title's saved font family is ignored. Asking the system for fonts
would make a project look different on each computer (see "Task 6 title
rasterizer dependency"). How should people choose a font?

**Answer (approved 2026-12-27).**

- **Packaged families.** Prism packages four more families, in regular and
  bold, beside Inter: Montserrat (a wide geometric sans serif), Oswald
  (condensed), Merriweather (serif) and JetBrains Mono (fixed width). All
  are unmodified and under the SIL Open Font License 1.1, with their
  licences in `assets/fonts` (ADR-012). They add about 2.2 MB, and a
  project draws the same on every computer.
- **Captions.** A caption style has a font (`FontFamily`). It is saved
  with the sequence's, a track's or a caption's style (schema v64 adds a
  `font` column to all three style tables; older rows draw in Inter). The
  Captions panel's Style popup lists the five families as buttons, since a
  dropdown inside the popup would close it. Picking a preset keeps the
  chosen font, and Use Standard goes back to Inter.
- **Titles.** The renderer draws a title in its font family when Prism
  packages it, ignoring case and spaces, and in Inter otherwise. Effect
  Controls' Font box is now a dropdown of the five families. A title saved
  with another name shows as Inter, which is how it draws.
- **Scripts.** A caption style takes `font`, one of "Inter", "Montserrat",
  "Oswald", "Merriweather" and "JetBrains Mono"; other names are refused.
  Python and JavaScript export the list as `FONT_FAMILIES`, and TypeScript
  as the `FontFamily` type.
- **Tests.** The renderer draws each family differently in both weights,
  and draws an unknown family exactly as Inter. Storage round-trips the
  font on all three tables and opens v63 projects in Inter. Studio sets
  Merriweather from the Style popup as one undoable step, a preset keeps
  it, and Program draws the caption in it. A real export burns the same
  caption in three fonts: 76 px wide in Inter, 53 in Oswald and 87 in
  JetBrains Mono.
- **Not yet.** Fonts installed on the computer or chosen from a file, and
  italic faces (italic stays the renderer's slant).

## Maintain Audio Pitch (#572)

**Question.** A re-timed clip's sound always keeps its pitch (`atempo`;
clip speed, step 2). Editors also offer the tape-style alternative, where
the pitch follows the speed: 50% sounds an octave lower. It is used for
effect, for slowed music, and to match overcranked picture. Should Prism
offer it, and where?

**Answer (approved 2026-12-26).**

- **The setting.** Each audio clip has Maintain Audio Pitch. It is on by
  default, which is the behaviour so far, and only clips where it is off
  are stored (schema v63).
  - It is a checkbox in Clip › Speed/Duration, applied with the speed as
    one undoable edit. It shows for an audio clip, and for a video clip
    with linked audio, where it sets the linked audio (as speed does).
  - Splits, duplicates, copy and paste, and Paste Attributes' Speed carry
    it. Scripts set it with `setClipMaintainPitch`.
  - At 100% it changes nothing.
- **The filter.** Off, the samples are relabelled at 48 kHz × speed with
  `asetrate`, then resampled back to 48 kHz with `aresample`. Both are
  LGPL, so ADR-012 is unaffected.
  - `asetrate` takes only whole rates, and 48 kHz × 33.33% is 15,998.4 Hz.
    So the nearest whole rate is used, and a pitch-kept `atempo` finishes
    the remainder (1.000025 here, under 0.01% from 10% up). The pitch is
    off by far less than anyone hears, and the length stays exact, so
    sound stays in sync with picture.
- **Where it applies.** Export and playback share the one audio decoder
  (`decode_mix_audio_with_control`), so both follow. Each clip's stream is
  cached by speed and by this setting.
- **Found along the way (#574).** The mixer sliced past the end of a short
  end-of-stream chunk and panicked. A 2× tape clip reached it in export. It
  now treats what is past the chunk's end as silence.
- **Tests.**
  - `crates/prism-export/tests/clip_speed.rs` exports a 440 Hz tone with
    pitch off at 2× (880 Hz), 50% (220 Hz) and 33.33% (146.7 Hz). Each
    lasts the right length, with picture and sound changing together.
  - Unit tests check the filter strings, the mix keys and the short-chunk
    read.
  - `clip_pitch_tests.rs` checks that the dialog sets the linked audio with
    the speed in one undoable step, and that one undo restores both.
  - Save and reload, and migration from v62, are tested, as are the
    protocol and the Python and JavaScript helpers.
- **Not yet.** A person listening to it in Studio on each platform.

## Scene-cut detection (#568)

**Question.** A long recording (a screen capture, event footage, phone
clips joined into one file) often holds many shots. Cutting them apart
by hand means scrubbing for every change of shot. Should Prism find the
cuts, and what should it do with them?

**Answer (approved 2026-12-26).**

- **The command.** Clip › Detect Scene Cuts… (also on a video clip's
  right-click menu) opens a dialog:
  - **Sensitivity:** Low, Medium or High.
  - **Action:** split the clip at each cut, or add a sequence marker at
    each cut. Markers are named by the scene they start ("Scene 2",
    "Scene 3"…).
- **The search.** FFmpeg's `scdet` (LGPL, so ADR-012 is unaffected)
  scores each frame against the one before, on a copy scaled to 320 px
  wide. The thresholds are 15 (Low), 10 (Medium, `scdet`'s default) and
  6 (High).
  - Only the clip's own source range is read, so a trimmed clip is quick.
  - Measured: a hard cut scores 18 to 44 and a moving picture with no cut
    scores under 1.5. Brightening the same picture by 20 levels scores
    8.3, and by a further 30 levels 11.6: Medium finds the second, and
    only High finds the first.
  - It runs at about 25 times real time, so an hour takes 2 to 3 minutes.
- **In Studio.** The search runs in the background, with progress on the
  feedback line. Running the command again (its menu item reads Cancel
  Scene Detection meanwhile) cancels it, as does closing the project.
  - Each cut is placed on the sequence frame that first shows the new
    shot, following the clip's speed. Cuts at the clip's own ends are
    left out.
  - All the splits (each also splitting linked audio) or all the markers
    are one undoable edit.
  - If the clip was moved, trimmed or re-timed during the search, nothing
    changes, and the feedback line asks for a new search.
  - Sound clips, frame holds, time-remapped clips and nested sequences
    are refused with a message.
- **Elsewhere.** `prism_export::detect_scene_cuts` returns the cuts in
  source time, for the CLI and scripts later.
- **Tests.**
  - `crates/prism-export/tests/scene_cuts.rs` makes a source with a gentle
    change at 2 s, a clearer one at 3 s and a hard cut at 4 s. It checks
    that Low finds only 4 s, Medium finds 3 s and 4 s, and High finds all
    three. It also checks a clip's own range and that a cancelled search
    stops.
  - `scene_cuts_ui_tests.rs` makes a source with cuts at 1.5 s and 3 s and
    linked sound. It checks that splitting cuts picture and sound in one
    undoable step, that markers are named by scene, that running the
    command again cancels a search, and that a sound clip is refused.
- **Not yet.** Fades and dissolves within the source (`scdet` scores
  frame against frame, so a slow fade does not count as a cut), a
  scripting operation, and a person trying it on real long recordings.

## Smooth slow motion (#565)

**Question.** A clip at a speed other than 100% shows the nearest source
frame, so slow motion stutters: at 25% each frame repeats four times.
Other editors offer smoother options per clip (clip speed, question 4,
left them as later quality options). Which, and where?

**Answer (approved 2026-12-26).**

- **The setting.** Each video clip has a Frame Sampling setting: Nearest
  Frame (the default, not stored), Frame Blend, or Optical Flow.
  - It is chosen in Clip › Speed/Duration with the speed, as one
    undoable edit.
  - Splits, duplicates, copy and paste, and Paste Attributes' Speed carry
    it. Projects save it (schema v62).
  - Scripts set it with `setClipFrameSampling`.
  - A clip at 100%, or a held frame, is unaffected.
- **The filter.** Both settings run FFmpeg's `minterpolate`:
  `mi_mode=blend` mixes the two neighbouring source frames, and
  `mi_mode=mci` (with overlapped-block motion compensation) draws new
  frames along the motion. `minterpolate` and `framerate` are both LGPL,
  so ADR-012 is unaffected. `framerate` blends too, but it drops alpha
  (a half-transparent clip came back opaque), and `minterpolate` keeps it.
  On frames that fall on a source frame, both settings give that frame
  exactly.
- **Reading early.** The frames `minterpolate` makes depend on the source
  frames on both sides. A clip read from its first frame has nothing
  before it to draw from, so each smooth read starts up to a tenth of a
  second of source early (a whole number of output frames, never before
  the media) and drops those frames.
  - The standard export reads a keyframed clip one frame at a time, each
    from its own point in the source. With the early start each frame
    is the same as in the clip read whole (0.00 for blend, 0.24 for
    optical flow).
  - Before this, a keyframed clip would still have stuttered.
- **Reading past the end.** `minterpolate` stops at the last source frame,
  where the nearest frame lasts its whole length. So the last frame is
  repeated, and each read is trimmed to its length.
  - A dissolve's sides used to read exactly their span, so their last
    frames were that repeat.
  - Smooth sides now read one more second of source, as clips already do.
- **Where it applies.** Both export renderers (the `FFmpeg` graph and the
  GPU) and both playback paths (GPU and CPU, streamed and paused frames)
  build the same filter from one place
  (`prism_export::frame_sampling_mode` and `frame_sampling_preroll`).
  Playback steps through the source at the sequence rate over the speed,
  which gives the same sample times as export.
- **Cost.** On a 2 s 1080p clip at 25% (240 frames), nearest takes 0.10 s,
  blend 0.83 s and optical flow 26 s (about 9 fps). At 640×360, optical
  flow runs at about 72 fps.
- **Checked.**
  - Export: a quarter-speed clip with each setting, in both renderers,
    matches FFmpeg running the same filter over the whole source. Each is
    within 2.39 per frame, the same as the nearest frame, which is the
    encode's own floor.
  - A dissolve between a blended and a flowed clip keeps its length.
    The renderers agree to 2.40, as they do on that dissolve with the
    nearest frame.
  - Playback: two slowed tracks, one blended and one flowed, are within
    2.83 of the export. With the nearest frame in playback, frames between
    source frames differed by up to 4.1.

## Masked colour grades (#562)

**Question.** Since #556 and #560, an adjustment layer whose effects are a
colour grade renders on the GPU in export and playback. One with a Mask or
Path Mask still fell back to the standard export or the CPU path. Limiting
a grade to a shape (brighten a face, cool the sky) is a common move. Can
the GPU draw it?

**Answer (approved 2026-12-26).**

- **The split.** A mask over the whole layer (Mask or Path Mask that does
  not limit the next effect) only multiplies the layer's alpha by its
  coverage and leaves the colours alone. So a masked grade is a colour
  table plus one coverage picture at canvas size:
  - **The table** is built from the colour effects with each mask kept in
    its place as the conversion to RGBA it starts with. Between two colour
    effects that work in YUV (Basic Color, then Gamma), that round trip
    through RGBA changes the colours by up to 48/255. Without it in the
    table chain, the colours were off by that much.
  - **The coverage** is the alpha of the layer's whole stack run by
    `FFmpeg` on an opaque white frame (`prism_export::adjustment_mask`).
    It runs the whole stack rather than the masks alone because the colour
    effects' own conversions round a partial alpha by up to 2/255, the
    same way over any picture.
  - `crates/prism-export/tests/grades.rs` checks that FFmpeg running an
    ellipse, Basic Color, a path mask and Gamma on opaque pictures gives
    exactly (0/255) the table's colours and the coverage's alpha.
- **`prism-gpu`.** An `Adjustment` takes an optional mask picture. Its
  alpha replaces the graded copy's alpha before the copy is faded by the
  clip's opacity and laid back over, on the GPU (a small `alpha` shader)
  and on the CPU fallback.
- **Export and playback** build tables and masks with one shared pool,
  `prism_export::GradeBuilds`. The parts the coming frames need are
  started ahead on their own threads, and a part is kept while frames
  still use it. A keyframed mask is drawn per frame. Playback draws masks
  at the preview canvas size.
- **Still declined.** A mask that limits the next effect (it changes only
  that effect's area, which one table and coverage cannot carry), unless
  nothing follows it. Spatial effects are declined too.
- **Standard export of keyframed adjustments (#563).** Writing the export
  test showed that the standard export of a keyframed masked adjustment
  layer produced no video. Each frame's branch of the graph adds several
  scalers, each with its own threads, and FFmpeg failed to start them
  ("Resource temporarily unavailable"). When an adjustment clip is
  keyframed, the standard export now runs its filter graph on one thread
  (`-filter_complex_threads 1`).
- **Checked.** An ellipse moving by keyframes, exposure with contrast and
  saturation, a path mask and a gamma, at 80% opacity:
  - Export: the worst frame is within 0.15/255 mean of the standard export
    in H.264, and 0.19 in ProRes HQ. Without the keyframes, 0.18 and 0.16.
  - GPU playback: within 3.16 of the export.

## Wider colour grades (#560)

**Question.** Since #556, an adjustment layer renders on the GPU when its
enabled effects are colour-only as defined for clip layers (Curves, Tone,
Color Wheels, Basic Color temperature and tint). That list was written for
clip layers, whose effects run on the decoded source, often 4:2:0 YUV. An
adjustment layer's effects run on the composited stack as RGBA. Which more
effects can a colour table carry there?

**Answer (approved 2026-12-26).**

- **Checked.** `crates/prism-export/tests/grades.rs` runs each effect with
  `FFmpeg` on opaque RGBA pictures, as the stack always is (a test pattern,
  gradients and colour bars), and
  looks each pixel up in the effect's colour table instead. Every one below
  matches exactly (0/255), with alpha unchanged:
  - Basic Color exposure, contrast and saturation.
  - Black & White, Colour Match, HSL Secondary and Hue/Saturation.
  - LUT, at full and partial intensity.
  - Invert, Posterize, Tint, Gamma and Vibrance.

  On RGBA input, `FFmpeg` converts to full-resolution YUV for filters such
  as `lutyuv` and `hue`, so no chroma is subsampled.
- **Accepted.** `prism_export::adjustment_grade` accepts those effects, as
  well as the four from #556. Masks, and so whatever a mask limits, still
  decline, as do spatial effects: blur, sharpen, vignettes, mosaic,
  distortions, keys and the like.
- **Playback** skips a LUT whose file is offline, as preview does
  elsewhere.
- **Checked end to end.** An adjustment layer with a LUT at 70%, exposure
  with contrast and saturation, Hue/Saturation and a gamma, at 75% opacity:
  - Export: the worst frame is within 0.13/255 mean of the standard export
    in H.264, and 0.14 in ProRes HQ.
  - GPU playback: within 2.31 of the export, without Hue/Saturation.

## Colour adjustment layers on the GPU (#556)

**Question.** Render on GPU and GPU playback both used the standard
`FFmpeg` path for any sequence with an adjustment layer, because an
adjustment layer's effects run over the finished stack beneath it, and the
GPU only composites pictures it is given. Most adjustment layers are colour
grades. Can those be drawn on the GPU?

**Answer (approved 2026-12-26).**

- **Which layers.** An adjustment clip whose enabled effects are all
  colour-only, as `prism_render::colour_table_start` defines them: Curves,
  Tone, Color Wheels, and Basic Color using only temperature and tint. Each
  of these maps a colour to another the same way wherever it is, so
  `FFmpeg` can run the clip's effects once over every colour
  (`haldclutsrc` at level 16, in RGBA as the export graph runs them) to
  make a 48 MiB colour table (`prism_export::adjustment_grade`,
  `adjustment_colour_table`).
- **`prism-gpu`.** A `FramePlan` holds `adjustments`. Each is a table
  applied to a copy of the whole canvas once its first `beneath` layers are
  stacked. The copy is faded by the clip's opacity as `colorchannelmixer`
  fades it and laid back over in Normal mode, as the export graph does. At
  full opacity the table is applied in place. `render_cpu` draws the same
  plan, and a test holds the two to the same pixels.
- **Export (part 1).** A clip without keyframes needs one table, built
  once and kept for the whole export. A keyframed clip has a window, and so
  a table, per frame. The tables for the next few frames (half the cores,
  from two to six) are built ahead on their own threads, one `FFmpeg` each
  (about 0.2 s), and a table is dropped when no coming frame uses it.
  Each table's `FFmpeg` writes the table to a temporary file, not a pipe.
  On macOS a pipe is made close-on-exec only after it is opened, so a
  decoder or encoder started meanwhile can inherit its write end and keep
  the read waiting for the whole export.
- **Still declined.** An adjustment with any other enabled effect (blur,
  sharpen, vignette, anti-flicker, masks, LUTs, Black & White, or exposure,
  contrast or saturation) uses the standard export. (Since #560, LUTs,
  Black & White, exposure, contrast, saturation and several more are
  accepted; see "Wider colour grades (#560)".) The result says
  "Rendered with FFmpeg: the GPU does not draw adjustment layers beyond
  colour grades yet".
- **Checked.** The parity sequence with V2 as a colour adjustment layer
  (Color Wheels and a warm Basic Color). It grades V1's push between
  corner-pinned clips, and not V3's clip or the title above it. Opaque and
  still, the worst frame is within 0.18/255 mean of the standard export in
  H.264 and 0.19 in ProRes HQ. At 60% opacity, with the temperature keyed
  from cool to warm, it is within 0.19 and 0.20.
- **Playback (part 2).** Program monitor GPU playback follows the same
  rule. A frame with a colour adjustment layer is drawn on the GPU, not on
  the CPU path. Each grade is a colour table built by its own `FFmpeg` on
  its own thread. The tables the coming frames need are started ahead with
  the pictures decoded a frame at a time, and a table is kept while frames
  still use it. A still grade is built once, when its first frame shows. A
  keyframed grade needs a new table each frame, so frames may drop while
  they are built (see `PERFORMANCE_BASELINES.md`). A frame with any other
  adjustment layer stays on the CPU path.
- **Every streamed track moves (#558).** Writing the part 2 test showed
  that GPU playback froze every streamed track but one. All of a frame's
  layer streams share one `StreamControl`, which kept a single decoder
  process, so opening the second track's decoder killed the first. The
  first stream then repeated its last frame. The control now keeps every
  decoder in the session: each stream ends its own when it is dropped, and
  stopping playback ends them all. The old parity tests drew one frame from
  a fresh project each time, and the 4K measurement only timed frames, so
  neither saw it.
- **Checked (part 2).** Two streamed tracks of `testsrc2` played in order
  from 0 s are within 3.07/255 mean of the export (11.76 before the fix).
  With a colour adjustment layer between them, at 60% opacity with its
  temperature keyed, they are within 3.23.

## Render on GPU by default (#554)

**Question.** Render on GPU now draws every sequence except those with an
adjustment layer (#549). It matches the standard export within 1/255 and
is about 2.9 times faster at 4K, but it was off by default and went back
to off at every launch. Should it be the default?

**Answer (approved 2026-12-26).**

- **Studio.** Export › Render on GPU starts on. The choice is saved in
  `gpu.json`, beside View › GPU Rendering, so switching it off stays off.
  A file saved before #554 has no export choice and reads as on.
- **No GPU.** When the machine has no GPU adapter at the start of an
  export, the standard `FFmpeg` export is used, and the result says
  "Rendered with FFmpeg: no GPU is available" (`prism_export::NO_GPU`).
  Compositing every frame on the CPU would be slower than `FFmpeg`'s graph.
  If the device is lost during an export, the export still finishes on
  the CPU from the same plan.
- **Adjustment layers** still use the standard export, and the result
  says so. (Since #556, colour grades are drawn on the GPU.)
- **CLI.** `export-sequence --render-on-gpu` opts in. It is off unless
  given, and `SequenceExportOptions::default()` is unchanged, so scripts
  and the library behave as before.

## GPU playback: held frames and keyed effects (#552)

**Question.** Program monitor GPU playback fell back to the CPU path for
a clip with effect keyframes, a frame hold or a time-remap freeze, and for
a transition whose clips have effect keyframes. That path decodes such
frames one at a time, at about 93 ms per 1080p frame. How should GPU
playback draw them?

**Answer (approved 2026-12-26: parallel lookahead).** Such a picture
cannot stream, because its look changes every frame or it shows a single
frame. So it is decoded one frame at a time, with that frame's evaluated
effects, as export draws it, and composited on the GPU like any layer.

- **One-frame decodes.** `still_frame` runs the playback stream's own
  filters for a single frame, in a process of its own, without probing
  the media first. Past the end of the media it gives the last frame, as
  a stream holds it.
- **Lookahead.** Each requested frame lists the one-frame pictures that
  the next frames will show (`stills_ahead`). The worker starts those
  decodes on threads, up to half the cores (2 to 6) at once, so a frame's
  picture is usually ready when it is needed.
- **Held frames.** A held or frozen frame is the same picture on every
  frame. It is decoded once and kept while it stays on screen.
- **Transitions.** When either clip has effect keyframes, both sides are
  decoded a frame at a time.
- Adjustment layers and nested sequences keep the CPU path.

**Checked.**

- A test sequence has a vignette keyed into a dissolve that starts
  between frames, plus a held half-size layer. GPU playback is within
  4.40 mean of the export at six frames: keyed, inside the dissolve and
  after it. The bar is 7. This test needs the #550 export fix.
- Playing a 1080p clip with a keyed vignette takes 29.2 ms per frame,
  against about 93 ms one frame at a time (M5 Pro).

## Render on GPU: held frames, keyed effects and animated titles (#549)

**Question.** Render on GPU (#509 part 3) handed four kinds of sequence to
the standard export: held frames, effect keyframes, adjustment layers and
animated titles. Which should the GPU path draw?

**Answer (approved 2026-12-25).** The first, second and fourth, each built
the way the standard export builds it. Adjustment layers stay with the
standard export: their effects run over the finished stack, so every frame
would have to go from the GPU back through `FFmpeg`.

- **Held frames.** The decoder keeps the first frame and repeats it, with
  the export graph's own `trim=end_frame=1` and `tpad`. A time-remap
  freeze plans one held segment per frame; segments holding the same
  frame share one decoder.
- **Effect keyframes on a clip.** The plan already has a segment per
  frame with that frame's effects. Runs of frames with equal effects
  share a decoder, as runs of transforms already did.
- **Effect keyframes inside a transition.** Each side's decoder cuts its
  stream into runs of frames with equal effects, gives each run its
  effects and joins them again. This is how the export graph's
  `animated_dissolve_side` draws it. Each side is fitted on black only
  when its own transform is the default, as that path does. A corner pin
  that is the last effect of a single run is still drawn by Prism (#546).
- **Animated titles.** Drawn at each frame with the code that writes the
  standard export's lossless title clip, and drawn again only when the
  animation state changes.

**Found on the way (#550).** The standard export slipped a track when a
keyframed clip came before a transition that starts between two frames.
The clip's last piece is then shorter than a frame, and `FFmpeg`'s `trim`
rounds a duration under half a frame to 0, which it takes as no limit, so
the piece showed the whole second it reads. Such a piece now also gets
`end_frame=1`. Its silence in the track's `concat` now lasts a whole frame
too, because `concat` cannot tell how long a lone frame lasts and would
otherwise start the next piece half a frame early. This affected transform
keyframes as well as effect keyframes. Render on GPU was right all along.

**Checked.**

- The parity sequence was changed: V2 holds a frame, and V3 (keyframed
  motion) is remapped with a one-second freeze. V1's outgoing clip has a
  vignette keyed across it and into the push, and the title fades in and
  scales out. The GPU export stays within 0.87/255 of the standard export
  in H.264 and 0.91 in ProRes HQ. The unchanged sequence stays at 0.20 and
  0.32.
- A new export test puts a keyframed white clip before a dissolve that
  starts between frames. It fails without the #550 fix (the dissolve's
  middle frame is pure white) and passes with it.
- A clip with a keyframed vignette exports on the GPU in 3.0 s against
  12.0 s at 320x180, and 7.9 s against 21.9 s at 1080p.

## Prism's own corner pin (#546, part 2)

Part 2 of "Faster corner pin (#546)". The question, the approved design and
part 1, which works out the filter graph's sampling map once, are in that
section.

**Answer, as built.** Prism draws the corner pin itself where it composites
the frames: Render on GPU export and the Program monitor's GPU playback.

- **Same arithmetic.** `prism_render::CornerPinMap` copies `perspective`'s
  coefficients in doubles, its positions rounded halves-to-even to 1/256
  pixel, and its integer bilinear sampling with edges clamped. The map
  depends only on the pin and the picture size, so it is built once
  (5 ms at 1080p). Each frame then takes 17.6 ms on one CPU core.
- **On the CPU, not in a shader.** The pin runs on each clip's decode
  thread. A GPU shader works in single precision, so it would still need
  the map built on the CPU, and the CPU already matches `perspective`'s
  speed. This differs from the approved design, which placed it in
  `prism-gpu`.
- **Where it applies.** The corner pin must be the last enabled effect,
  not limited by a mask (`prism_render::native_corner_pin`). The decoder
  then runs the effects before it and stops before the padding.
  `LayerCornerPin` draws the pin and then pads the picture as `pad` would.
  A clip with no transform gets an opaque black canvas; a layer gets
  transparent padding around its anchor. Sizes and offsets are truncated
  as `pad` truncates them.
  - In the Program monitor, a transition's two sides keep the filter
    graph's pin.
  - Any other corner pin keeps it too, as does the standard export.

**Checked.**

- The map matches `perspective` byte for byte at 320x180, 321x179 and
  1280x720, for four pins.
- A decoded layer pinned and padded by Prism matches the filter graph's
  layer byte for byte, for both pads.
- With corner pins on a transformed layer and on the incoming side of a
  push, Render on GPU stays within 0.20/255 of the standard export in
  H.264, and within 0.32 in ProRes HQ. These are the same figures as with
  the decoders pinning through `geq`.
- Corner-pinned GPU playback differs from export by 3.32 mean, again the
  same as through `geq`.
- 1080p playback of a corner-pinned clip takes 25 ms per frame, against
  4.4 s with `geq` in the single-threaded preview decoder.

## LGPL filters (#539)

**Question.** ADR-012 says Prism uses none of `FFmpeg`'s GPL-only filters,
but two are in its graphs:

- `eq`: Basic Color contrast and saturation, HSL Secondary brightness and
  Stylize gamma.
- `perspective`: the corner pin, which planar tracking also drives.

With an LGPL build of `FFmpeg`, these effects fail. How should they be
replaced?

**Answer (approved 2026-12-25).** Replace both with LGPL filters that do the
same arithmetic, so that the output does not change:

- **`eq` → `lutyuv`.** The table copies `eq`'s 12-bit fixed-point contrast
  and brightness (`process_c`), including the truncation of its C integer
  steps, and applies the saturation to the chroma planes. Gamma, and a
  contrast of 7.9 or more, use `eq`'s floating-point table. Values are read
  back from the same six decimals `eq` read.
- **`perspective` → `geq`.** It works out the same coefficients in the same
  order (sense=destination). Positions are rounded to 1/256 pixel with
  `lrint`'s halves-to-even and clamped at the edges as `perspective`
  clamps them. Sampling uses `geq`'s bilinear interpolation, which is
  exact in doubles for 1/256 fractions; its weighted sum is rounded as
  `perspective` rounds it.
  - An expression has only ten storage slots. Each thread works out the
    nine coefficients once from `W` and `H` and keeps them. Both positions
    are packed into the tenth slot.
  - It costs time: a 1080p frame took about 0.75 s against 0.03 s, and
    only a corner-pinned layer pays it. "Faster corner pin (#546)" brings
    that down.
- **A check.** A test reads every Rust source file in the workspace, up to
  its tests, and fails if any names a GPL-only filter (the list from
  `FFmpeg`'s `configure`).
- **ADR-012's filter table** now lists the effect filters. It also says how
  the GPL-only filters are kept out.

**Checked.** With a GPL build of `FFmpeg`, which still has both filters,
the replacements give the same bytes:

- `lutyuv` against `eq`: for yuv420p, yuv444p, RGBA and planar RGB input,
  across contrast, saturation, brightness and gamma.
- `geq` against `perspective`: at 320x180, 321x179 and 1280x720, for four
  pins, including corners outside the picture.

## Faster corner pin (#546)

**Question.** Since #539 the corner pin takes about 0.8 s per 1080p frame,
against 0.01–0.03 s with `perspective`. How can it be made faster while
staying LGPL and keeping its output?

**Answer (approved 2026-12-25).** In two parts:

1. **Map once, inside `FFmpeg`.** Where each pixel samples from is the same
   in every frame. `geq` works it out from the first frame (`trim`) into a
   map picture for each axis: the whole pixel in two bytes and the 1/256
   fraction in a third. `hstack` holds that single map frame beside every
   frame. A second `geq` only reads the maps and samples with its exact
   bilinear interpolation. The maps are 8-bit: widening to 16 bits is not
   exact in `swscale`, where 128 becomes 32767.
2. **Native corner pin** in `prism-gpu` and its CPU fallback, copying
   `perspective`'s arithmetic, for Render on GPU export and the Program
   monitor.

Nothing inside `FFmpeg` can be both exact and close to `perspective`'s
speed. The LGPL filters that warp in compiled code (`remap`, `displace`,
`rotate`, `lenscorrection`, `v360`) either sample the nearest pixel or
cannot place four corners, and `geq` interprets its expression for every
pixel.

**Part 1, checked.** The output is still the same bytes as `perspective` at
320x180, 321x179 and 1280x720, for four pins. With `-filter_complex`, as
exports run it, 30 frames at 1080p take 0.38 s each against 0.93 s for
the #539 version. A single frame, which is what a keyframed pin's one-frame
segments and scrubbing decode, is no slower: 0.63–0.69 s against
0.71–0.76 s.

## Hardware decoding

Resolved 2026-12-27 (#582):

- **Choice.** View › Hardware Decoding (and "Hardware decoding" in the
  command palette) is off by default and kept in `gpu.json` with the GPU
  choices. On, Prism asks the configured FFmpeg's `-hwaccels` once and
  uses the platform's method: VideoToolbox on macOS, D3D11VA then DXVA2 on
  Windows, VA-API then CUDA on Linux. If FFmpeg offers none, Studio says
  so and decodes in software. `PRISM_HWACCEL=off|auto` overrides the
  choice in Studio and is the only way to turn it on for `export-sequence`.
- **What is accelerated.** Program playback streams, paused and held
  frames, and every clip a sequence export decodes. Thumbnails, proxies,
  conforming, waveforms and analysis still decode in software.
- **Same pictures.** Frames come back to system memory (no
  `-hwaccel_output_format`), so every filter, effect and colour step works
  unchanged. On a 2 s H.264 pattern, VideoToolbox frames matched the
  software decode exactly, and at one decode thread (as playback runs)
  1080p H.264 decoded 1.6 times and 4K HEVC 2.4 times as fast.
- **Fallback.** FFmpeg itself decodes in software any codec the hardware
  cannot (MPEG-4 Part 2, for example). If a hardware decode fails anyway,
  the paused frame or the playback stream is tried again in software, and
  that file is decoded in software for the rest of the session.

## Premiere and Resolve XML

Resolved 2026-12-27 (#583):

- **Format.** Final Cut Pro 7 XML (`xmeml` version 5, `.xml`), which
  Premiere Pro and DaVinci Resolve both import and export. AAF and OMF are
  binary containers with no open, maintained Rust reader; xmeml carries the
  same cut for picture and sound editors, so it comes first.
- **Written.** The sequence's name, frame rate (timebase and NTSC flag),
  canvas, tracks (enabled and locked), clips with record `start`/`end` and
  source `in`/`out`, each media file once and by ID after, transitions as
  `transitionitem`s with their alignment, speed as a Time Remap filter (0%
  for a held frame), link groups as `link` elements naming each member,
  and markers (sequence markers at sequence frames, clip markers at source
  frames).
- **Whole frames.** xmeml counts frames, so times between frames are
  rounded and counted in the report, and a rate it cannot name (12.5 fps)
  is written as the nearest whole rate. Marker colours and track names are
  left out and reported; held frames are reported because some editors do
  not read a 0% speed.
- **Read.** The first sequence in the file. A clip whose `start` or `end`
  is -1 meets a transition there, and the cut is placed by the transition's
  alignment, as Premiere writes it. Clips joined by `link` become one link
  group. Generators (colour mattes, titles) and nested sequences become
  gaps, reversed clips play forwards, disabled clips stay disabled (#684),
  overlapping clips and transitions from or to nothing are left out, and
  unknown transitions become a dissolve or crossfade, each reported.
- **Where.** Studio's File › Export Timeline… and Import Timeline…, and
  `export-timeline`/`import-timeline` in `prism-cli`, pick it by the `.xml`
  extension.

## Preview render cache

Resolved 2026-12-27 (#584):

- **Frame identity.** A Program frame is named by a SHA-256 of what its
  preview request says the picture is made of: every layer's media path,
  source time, transform, compiled effects, blend mode and transition, the
  adjustment grades and titles, the canvas and the playback resolution.
  Each media file adds its size and modification time, and the running
  Studio executable adds its own, so a replaced file or a new build never
  shows an old picture. How the frame is delivered (generation,
  cancellation, read-back, look-ahead) is left out, so an edit changes the
  name of exactly the frames whose pictures it changes. Offline media is
  never cached.
- **Render In to Out.** Sequence › Render In to Out (and the command
  palette) plays the marked range, or the whole sequence when nothing is
  marked, one frame at a time with no sound, waiting for each frame, and
  keeps every frame drawn as a PNG in `<project>.prism-cache/render`,
  named by identity. The feedback line counts frames; Stop (Space) ends it
  early and keeps what was drawn. Rendering a range again finds the frames
  already kept. The project must be saved, since the cache lives beside it.
- **Render Selection.** Sequence › Render Selection renders from the start
  of the first selected clip to the end of the last (the multiselection, or
  else the selected clip). A range is rendered from the start of the frame
  it begins in, through the frame its end cuts.
- **Playback.** While Program plays, a frame whose identity is in the cache
  is shown from it instead of being decoded and composited. Playing frames
  are asked for at the start of their frame, so the same frame is always
  the same request. This covers the frames playback draws one at a time
  (held clips, adjustment layers, dissolves with animated effects) as well
  as streamed ones. A paused frame is found in the cache only when it is
  exactly a frame that was rendered. Export never reads the cache.
- **Render bar.** A strip along the top of the timeline ruler is green over
  frames rendered and still current, red over frames whose effects,
  stacked layers, transitions, keyframed motion or retiming a render would
  help, and empty over gaps and plain clips. Each frame's status comes from
  the request playback would send for it, built but not sent, and looked up
  by identity, so an edit turns red (or empty) exactly the frames it
  changes and leaves the rest green. Studio checks frames for at most 3 ms
  each time it polls, and starts over when the project, the sequence, the
  cache, or a setting that changes frames (proxies, GPU rendering, playback
  resolution, Program captions) changes; while a render runs, it keeps
  checking so frames turn green as they are drawn.
- **Size.** The cache is trimmed to 4 GiB, oldest frames first, after each
  render. Sequence › Delete Render Files empties it, and the project's
  Clean Cache removes rendered frames, in the background, with the other
  derived files; the cache status counts them.

## CLAP audio plugins

Resolved 2026-12-27 (#585, in four parts):

- **Out of process.** Plugins never run inside Prism. The
  `prism-clap-host` program (crate `prism-clap`) loads one plugin and
  processes audio for it over its standard input and output:
  length-prefixed JSON requests and replies, with audio as planar
  little-endian `f32` frames. Prism starts one host process per open
  plugin, and one per plugin file it describes. Plugins may print freely:
  the host moves its replies off standard output first (Unix).
- **Unsafe code.** Prism forbids unsafe code everywhere. Calling a
  plugin's C functions needs it, so the host program alone allows it, in
  one module (`src/bin/prism-clap-host/clap.rs`), with a safety note on
  each block. The in-repository test plugin is the other exception. The
  `prism-clap` library Prism links is safe.
- **Crashes and hangs.** A plugin whose process ends while working is
  reported as crashed. One that does not answer within the timeout (10 s
  by default) is stopped and reported as not responding. Either way it is
  bypassed from then on, and `process_or_bypass` leaves the audio exactly
  as it was, never half processed.
- **Scanning.** Plugins are looked for in every folder in `CLAP_PATH`,
  then the standard folders: on macOS `~/Library/Audio/Plug-Ins/CLAP` and
  `/Library/Audio/Plug-Ins/CLAP`; on Windows
  `%LOCALAPPDATA%\Programs\Common\CLAP` and `%COMMONPROGRAMFILES%\CLAP`;
  elsewhere `~/.clap` and `/usr/lib/clap`. A plugin is a `.clap` file, or
  on macOS a `.clap` bundle whose library is in `Contents/MacOS`. Folders
  are searched up to eight levels deep, never inside a bundle. Describing
  a file lists each plugin's id, name, vendor, version, CLAP features and
  visible parameters (id, name, range, default, whether stepped).
- **In the mix.** A plugin is a mix effect (`prism_audio::PluginEffect`:
  its file, its id and its parameter values by id; parameters not listed
  are at their defaults), as a clip effect or a track insert. Playback and
  export render through the same stage, so a plugin sounds the same in
  both. The mix stays pure as with the built-in effects: every chain the
  mix starts (each 2 s segment, after its 1 s pre-roll) resets the plugin
  (CLAP `reset`) and sets every parameter, so a sample depends only on its
  timeline position, not on how the range was split into blocks. Effect
  chains now run each stage over a whole block before the next, which
  gives the same samples as running them frame by frame and lets plugins
  take blocks of up to 4096 frames. Open plugins are pooled between
  chains, since starting a host process is slow. A plugin that cannot be
  opened (missing file, not a plugin, no host program) or that crashes or
  hangs is bypassed (its stage passes the sound through) and listed by
  `plugin_failures`, and is not tried again until `retry_plugins`. Plugins
  talk over pipes, so a mix that uses one belongs on a render thread that
  works ahead of the device, as playback's does; the realtime callback
  never runs it.
- **In projects.** A clip effect or track insert of kind `plugin` names
  an entry in the project's list of plugins: the plugin's file and id as
  the scan found them, its name (shown while the file is missing), and
  the parameters set away from their defaults, by the plugin's own ids.
  Each effect has an entry of its own, so changing one clip's plugin
  never changes another's. Split, duplicate, a sequence copy and paste
  give the copies entries of their own, copies of the original's settings
  under ids derived from the copy and the original (so replaying an edit
  gives the same ids). The clipboard carries the entries, so a paste
  works after the original clip is gone. `SetAudioPlugin` sets or removes
  an entry; one no effect uses is dropped when the edit commits, so it is
  set in the same transaction as the effect. An effect naming no entry,
  two effects sharing one, an entry without a file or id, a parameter set
  twice and a value that is not a number are refused. Projects save the
  list (storage schema v65: tables `audio_plugin` and
  `audio_plugin_param`, and a `plugin` column on both effect tables);
  older projects open with none. A project whose plugin file is missing
  still opens: the plugin is bypassed in the mix and reported. Scripts
  set entries with `setAudioPlugin` and name them with `{"type":
  "plugin", "plugin": id}`; snapshots and clipboard payloads list
  `audioPlugins`.
- **In Studio.** On start Studio scans the folders above in the
  background, describing each file with the host program, and lists the
  audio effect plugins under a Plugins heading in the Effects browser's
  Audio tab (searchable by name and maker). Applying or dropping one adds
  it to the selected audio clips, each with an entry of its own, as one
  undoable step. Effect Controls names it after the plugin and lists every
  parameter by its name, at its value or default; an edit is checked
  against the plugin's range (whole numbers for stepped parameters) and
  Reset returns all of them to the defaults. A plugin the scan did not
  find shows "(missing)" and the values the project keeps, by id. The
  Mixer's insert menu lists the plugins too, and a plugin insert's
  parameters are edited there the same way. Opening a project names the
  plugins whose files are missing, and the first time the mix bypasses a
  plugin Studio says which and why. Studio and the CLI find
  `prism-clap-host` beside themselves, where the package scripts put it
  (on macOS in `Contents/MacOS` and `Contents/Resources/bin`), or at
  `PRISM_CLAP_HOST`.
- **Limits.** Only audio effects with one main input port and one main
  output port of the same channel count as the audio are hosted, in 32-bit
  float. Parameter changes apply from the next block. Plugin
  windows, keyframes on plugin parameters, effect presets holding a
  plugin, state chunks (presets saved by the plugin), latency
  compensation, tails, MIDI and note events, and parameter changes inside
  a block are not supported. Calls a plugin makes to its host are
  accepted and ignored. VST3 and Audio Units are later steps.
- **Tests.** The repository builds a CLAP plugin of its own
  (`crates/prism-clap/examples/test_plugin.rs`): a stereo gain with Crash
  and Hang switches, and a Smoothing low-pass whose memory `reset` clears. Tests find and describe it, process audio through it
  in blocks and compare bit for bit, crash it and hang it and see it
  bypassed with the audio untouched, and are refused cleanly for a missing
  plugin id, a channel layout it does not take, a missing file, a file
  that is not a plugin, and a missing host program. Reset clears the
  low-pass and keeps its parameters. In the mix, the smoothed plugin gives
  identical samples rendered whole, in 1024- and 997-frame blocks, and from
  a seek part way through; its gain matches the dry mix times the factor;
  saved-less parameters are at their defaults; and a missing or crashing
  plugin passes the sound through unchanged and is reported. In projects,
  tests check that effects need an entry of their own, that unused
  entries are dropped and undo restores them, that split, duplicate,
  paste after the original is deleted and a sequence copy give distinct
  entries with the same settings, that a payload missing an entry is
  refused, that entries and both effect tables round trip through
  storage (also with a missing plugin file and saved twice), that a v64
  project opens and saves plugins after migrating, that an effect whose
  entry is gone is refused on load, that the mix plan carries plugins
  with their settings and leaves out one without an entry, and the
  scripting round trip. In Studio, unit tests search the scanned list,
  range-check parameters (stepped ones rounded, missing plugins' by id)
  and name missing plugin files once, and the offscreen workspace test
  applies a plugin from the browser, edits, refuses and resets its
  parameter in Effect Controls, refuses to save it as a preset, adds it
  as a Mixer insert, edits that, and undoes every step.

## Drop-frame timecode

Resolved 2026-12-27 (#608):

- **What it is.** At 29.97 fps, counting 30 frame numbers a second drifts
  3.6 s an hour behind the clock. Drop-frame timecode skips frame numbers
  00 and 01 at the start of every minute except every tenth (00 to 03 at
  59.94), so an hour of picture reads 01:00:00;00. No frames are dropped;
  only the numbering changes. It is written with `;` before the frames.
- **Per sequence.** Each sequence counts in drop-frame or non-drop-frame.
  Only 29.97 and 59.94 fps sequences can drop frames; any other rate is
  refused. A sequence made from the first 29.97 or 59.94 file starts in
  drop-frame, as broadcast footage expects. A new sequence copies the open
  one's setting, and a duplicated sequence keeps it. Projects saved before
  this count non-drop-frame (storage schema v66).
- **One numbering.** `prism_timeline::Timecode` formats and parses both
  counts and is shared by every readout: Program, Source, the Timecode
  panel, markers, captions, the Text panel and Export Frame names. It also
  reads camera timecode for multicam sync, accepting `:`, `;`, `.` or `,`
  between fields.
- **Studio.** Sequence › Drop-Frame Timecode (also in Commands) switches
  the open sequence in one undoable step. It is ticked while the sequence
  drops frames and disabled at other rates.
- **Scripts.** `setSequenceTimecode {sequenceId, dropFrame}`; snapshots
  give `dropFrame: true` on drop-frame sequences. The Python, JavaScript
  and TypeScript SDKs have it.
- **Interchange.** EDLs write `FCM: DROP FRAME` and drop-frame record
  times. Final Cut Pro XML writes and reads `tcFormat="DF"`; Premiere XML
  writes and reads `<displayformat>DF</displayformat>`. Importing either
  sets the new sequence's count.
- **Tests.** Every frame of a day at 29.97 formats and parses back
  (non-drop-frame and 59.94 every seventh frame), with known values
  (frame 17982 is 00:10:00;00 and 107892 is 01:00:00;00). Skipped numbers
  and malformed text are refused. Other tests cover the engine command
  (refusal and undo), storage and the v65 migration, the protocol, SDKs
  and each interchange format. In Studio, an NTSC sequence starts in
  drop-frame, the menu switches the duration readout between 00:01:09;29
  and 00:01:09:27, undo restores it, a new sequence copies it, and a 25 fps
  sequence refuses it.

## Iris and clock wipes

Resolved 2026-12-27 (#614):

- **Four kinds.** Iris Round (a circle grows from the centre, revealing the
  incoming clip), Iris Box (a rectangle the frame's shape grows from the
  centre), Clock Wipe (a hand sweeps clockwise from 12 o'clock) and Dip to
  Colour (Dip to Black's curve through any colour). They use Cross
  Dissolve's lengths, alignment and source handles.
- **Settings.** The irises and Clock Wipe take an edge softness from 0 to
  50 percent, as Wipe does: of the distance to the far corner for Iris
  Round, of the half-frame for Iris Box, and of a turn for Clock Wipe. They
  have no direction. Dip to Colour takes an 8-bit RGB colour (default
  black). Settings are saved beside the transition, with the colour in a
  new column, from storage schema v67. Older files take the new kinds
  after migrating, and their transitions dip through black.
- **Changing kind.** Changing a transition keeps the direction between
  moving kinds, the softness between soft-edged kinds (Wipe, the irises,
  Clock Wipe) and nothing else.
- **One expression everywhere.** Export draws each with an `xfade` custom
  expression in planar RGB. Program preview computes the same values per
  pixel on the CPU (`prism_render::shape_weights`), and the GPU blends with
  them. Dip to Colour copies `fadeblack`'s curve and mixes with 8.8 shares
  in preview, as the other dips do. Expressions use no `st`/`ld`
  variables: `xfade` evaluates slices on several threads that share them,
  and an early Dip to Colour that used them came out with the wrong alpha.
- **Studio.** The Effects browser lists the new kinds under Video
  Transitions. Effect Controls' Transition section shows Softness for the
  irises and Clock Wipe, and a Colour picker for Dip to Colour. The picker
  commits when the mouse is released, one undo step per change.
- **Scripts.** `addTransition` and `setTransitionStyle` take `dipToColor`,
  `irisRound`, `irisBox` and `clockWipe`; `setTransitionStyle` takes
  `color` as `#rrggbb`. Snapshots report `softness` and `color` where they
  apply. The Python, JavaScript and TypeScript SDKs have them.
- **Interchange.** OTIO, FCPXML and Premiere XML carry the kind by name
  (`Iris Round`, `Iris Box`, `Clock Wipe`, `Dip to Color`; `Fade to Color`
  is also read). A transition's direction, softness or colour is not
  carried, and the export report now says how many were left out.
- **Tests.**
  - *Render unit tests:* the irises grow from the centre, the clock sweeps
    clockwise, soft edges mix, and no expression stores variables.
  - *Real FFmpeg:* every new kind, hard and soft, and Dip to Colour export
    as the preview draws them (`crates/prism-export/tests/moving_transitions.rs`
    and the ignored Studio preview test). The GPU matches the CPU for every
    kind.
  - *Engine, storage, scripting and interchange:* commands accept and
    refuse settings by kind; settings round-trip through storage and the
    v66 migration; the protocol and SDK builders are checked; every format
    keeps the kind.
  - *Studio:* the offscreen workspace test applies Iris Round from the
    browser, softens it, changes it to Clock Wipe and then Dip to Colour,
    sets the colour, draws the picker and removes the transition.

## Ripple deleting gaps

Resolved 2026-12-27 (#618):

- **Selecting a gap.** With the Selection tool, a click on empty space in a
  track before or between clips moves the playhead, as before, and also
  selects the gap there: from the end of the clip before it (or the
  sequence start) to the start of the clip after it. The gap is outlined
  in the accent colour, and selecting a clip clears it. Space after a
  track's last clip is not a gap. A right-click selects the gap too, and
  the menu offers Ripple Delete.
- **Closing it.** Delete, Edit › Ripple Delete or the right-click menu close
  the selected gap in one undoable step (engine `RippleDeleteGap`): every
  clip from the gap's end onward moves back by its length on that track
  and on every other unlocked, sync-locked track, as Ripple Delete does for
  clips. Markers and titles do not move.
- **Refusals.** A locked track, a range with a clip in it, a gap with
  nothing after it, and another sync-locked track with a clip in the range
  are refused with a message naming the cause (turn off that track's
  sync-lock to close the gap on its own).
- **Scripts.** `rippleDeleteGap` takes `sequenceId`, `trackId`, `start` and
  `end`. The Python, JavaScript and TypeScript SDKs have it.
- **Tests.** Engine unit tests cover the shift, sync-locked tracks and each
  refusal; a protocol test closes a gap beside a sync-locked track; the
  offscreen Studio test cuts a gap, selects it with a real click, closes it
  with the Delete key, undoes, and closes it again from a right-click.

## Edit navigation on targeted tracks

Resolved 2026-12-27 (#622):

- **Up and Down** (Playback › Go to Previous Edit and Go to Next Edit, the
  Program buttons) move the playhead to the previous or next clip start or
  end on the targeted tracks, so a targeted dialogue track can be stepped
  through without stopping at every music or B-roll cut. When no track is
  targeted they use every shown track (visible video, unmuted audio), as
  before. The sequence start and end are always stops.
- **Shift+Up and Shift+Down** (Playback › Go to Previous Edit on Any Track
  and Go to Next Edit on Any Track, also in Commands) always use every
  shown track, whatever is targeted.
- **Tests.** Unit tests cover targeted, untargeted and any-track stepping
  and the key bindings in both keyboard presets; the offscreen Studio test
  presses Shift+Down and Shift+Up and checks the playhead.

## Reverse Match Frame across sequences

Resolved 2026-12-27 (#626):

- **Every sequence.** Reverse Match Frame (Playback menu, Source monitor right-click menu)
  finds the Source monitor's current frame wherever the project uses it.
  It starts with the open sequence: if the selected clip is a use, it goes
  to the next use, else to the open sequence's first. After the open
  sequence's last use it goes on to the other sequences in tab order (by
  name), opening each one, and after the last use anywhere it starts
  again. A sequence that does not use the frame is skipped.
- **Feedback** names the sequence and the count, as in "Matched source frame
  in Interview Copy · occurrence 3 of 4". Opening another sequence works as
  clicking its tab does: playback stops and In/Out marks are cleared. No
  edit is made.
- **Tests.** A unit test covers the cycling order; the offscreen Studio test
  duplicates a sequence, matches until the copy opens with the clip
  selected, and undoes the duplicate.

## Interpret Footage: field order (#652)

**Question.** Prism deinterlaces a source when its file says it is
interlaced (#624). Files often say nothing, or the wrong thing. How can an
editor correct them?

**Answer (the recommended design, chosen 2026-12-27).**

- **Opening it.** Right-click a source in the Project panel › Interpret
  Footage…, or use the command launcher for the selected source. A dialog
  offers:
  - As in File, which names what the file says (or "not stated");
  - Progressive;
  - Upper Field First;
  - Lower Field First.
- **Effect.** The choice replaces what the file says in preview and in
  every export path: the filter-graph export, frame export and the GPU
  export's decoders.
  - Progressive never deinterlaces.
  - The interlaced choices deinterlace with that field first, using #624's
    `bwdif` filter.
- **How.** `prism_media` keeps hand-set orders by file, ahead of what
  inspection found, so every place that asks for a file's field order gets
  the override.
  - Studio sets them whenever the project changes.
  - An export sets them from its own project before reading any picture.
  - Each project sets or clears only its own files, so exports running at
    the same time never change each other's.
- **Storage.**
  - The choice belongs to the source and is saved in the project
    (`media_field_order` table, schema v70).
  - It is undoable through `Command::SetMediaFieldOrder`, which scripts
    can also use (`setMediaFieldOrder` with `mediaId` and `fieldOrder`:
    `progressive`, `upper`, `lower`, or absent for the file's own).
  - Sources left As in File store nothing.
- **Display.** The Metadata panel's Field order row shows the order in use
  and adds "set in Interpret Footage" when it was set by hand.
- **Tests.**
  - Real media: interlaced footage read as Progressive stays combed.
    Interlaced footage whose file says progressive combs as the file says,
    and comes out clean read as Upper Field First. As in File deinterlaces
    again.
  - The export test fails with the override step taken out.
- **Not yet.**
  - Overriding the frame rate.
  - ~~Overriding the pixel aspect ratio.~~ Done: see "Pixel aspect ratio
    (#656)".
  - Field-rate (double-rate) deinterlacing.

## Preferences window (#650)

**Question.** Studio's settings were spread over the View and Playback
menus, the Export panel, the Project panel and Keyboard Shortcuts. Where
should an editor find them?

**Answer (the recommended design, chosen 2026-12-27).**

- **Opening it.** Edit › Preferences… (Ctrl/⌘ ,) and the command launcher
  open one window, with its sections on the left.
- **General:** interface language and High Contrast.
- **Playback:**
  - GPU Rendering (unavailable, with a note, when there is no GPU);
  - Hardware Decoding;
  - Audio Scrubbing.
- **Export:** Render on GPU, the default for new exports.
- **Auto Save:** Save Automatically, and the revisions to keep (1, 5, 10
  or 20).
  - These settings belong to the project and are saved beside it.
  - Without a saved project they are unavailable, and the section says
    so.
- **Keyboard:** the layout (Standard or Prism), and Open Keyboard
  Shortcuts, where keys are changed.
- **Behaviour.**
  - Changes apply at once and are saved as before.
  - The window, the menus and the panels call the same code (for example
    `native_ui::preferences::set_high_contrast`, or the
    `view.gpu_rendering` command), so they always agree.
  - Close or Esc closes the window.
- **Not yet.** New settings; this window gathers the existing ones.

## Maximize Frame in Colour (#654)

**Question.** The backquote key (Window › Maximize Frame) maximized only
Edit's panel groups, and pressing it in Colour jumped to Edit. How should
it behave in the other workspaces?

**Answer (the recommended design, chosen 2026-12-28).**

- **Colour.** ` fills the Colour workspace with its focused group: Clip
  Grid, Colour Monitor, Colour controls or Timeline. Pressing ` again
  restores the layout.
  - Clicking a group's tab focuses it, with the focused tab highlighted as
    in Edit.
  - When focus is in none of Colour's groups (for example, left in Edit's
    Project group), the Colour Monitor is maximized.
- **Per workspace.** A maximize belongs to the workspace it was made in.
  Switching to the other workspace shows that workspace's own layout, and
  coming back shows the group maximized again.
  - Shift+1 to Shift+9 still go to Edit, and only an Edit maximize follows
    them.
  - The Window › Maximize Frame check mark describes the workspace on
    screen.
- **Import and Export** are single screens without panel groups, so ` there
  still goes to Edit and maximizes its focused group, as before.
- **Tests.** The offscreen test drives the real keys:
  - Colour's monitor fills the workspace, Edit stays normal, and the
    maximize returns with Colour.
  - ` restores the layout.
  - A tab click focuses the Clip Grid, which ` then maximizes.
  - A focus key goes to an unmaximized Edit.
  - The test fails when the maximize is not tied to its workspace.

## Pixel aspect ratio (#656)

**Question.** Prism ignored pixel aspect ratio. Every scale step fitted a
source by its stored width and height, so non-square-pixel footage looked
wrong in preview and export: HDV 1440×1080 came out 4:3 instead of 16:9,
DV was slightly too wide or narrow, and anamorphic 2× footage came out
squeezed. How should Prism read pixel shape, and how can an editor correct
a file that states it wrongly or not at all?

**Answer (the recommended design, chosen 2026-12-28).**

- **Honour the file.** Inspection reads each video stream's
  `sample_aspect_ratio`.
  - Where a source's pixels are not square, its picture is rescaled
    horizontally to square pixels as it enters preview and every export
    path (filter-graph export, frame export, GPU export decoders), right
    after the deinterlacer.
  - Height is kept; width becomes `width × aspect`, rounded to an even
    number. Clips are then fitted to the frame as before, so HDV fills a
    16:9 sequence.
- **Interpret Footage › Pixel Aspect Ratio.** The dialog's second column
  offers:
  - As in File, which names the file's ratio (or "not stated");
  - Square Pixels (1.0);
  - DV NTSC (0.9091) and DV NTSC Widescreen (1.2121);
  - DV PAL (1.0940) and DV PAL Widescreen (1.4587);
  - HD Anamorphic 1080 (1.3333);
  - Anamorphic 2:1 (2.0).
  OK applies the field order and the pixel aspect together, as one undo
  step.
- **How.** As with field order (#652), `prism_media` keeps hand-set
  aspects by file, ahead of what inspection found. Studio sets them
  whenever the project changes, and an export sets them from its own
  project, each project setting or clearing only its own files.
- **Storage.**
  - The choice belongs to the source and is saved in the project
    (`media_pixel_aspect` table, schema v71). Sources left As in File
    store nothing.
  - It is undoable through `Command::SetMediaPixelAspect`.
  - Scripts use `setMediaPixelAspect` with `mediaId` and `pixelAspect`
    (`"num/den"`, such as `"4/3"`, between 1:4 and 4:1; absent for the
    file's own).
- **Display.** The Metadata panel shows a Pixel aspect row when the pixels
  are not square or the ratio was set by hand, with "set in Interpret
  Footage" for the latter.
- **Tests.**
  - Real media: an HDV-shaped source (1440×1080 at 4:3 pixels) exports
    its box 960 wide in a 1920×1080 frame, not 720. A square-pixel source
    read as 2:1 doubles its box, As in File leaves it, and HDV read as
    square pixels is squeezed back to 720.
  - The test fails with the square-pixel step taken out.
  - The Studio window test sets Lower Field First and HD Anamorphic 1080
    in one OK, checks the project, preview and Metadata row, and undoes
    both in one step.
- **Not yet.**
  - ~~Program monitor overlays drawn in source pixels (crop handles,
    masks) still use the stored width.~~ Done (#664): the overlays get a
    source's size from one place, `NativeExportRuntime::frame_size`, which
    now gives it in square pixels by the same rule as preview and export.
    Crops are fractions of the picture, so they never depended on pixel
    shape.
  - Overriding the frame rate.

## Dragging tabs between panel groups (#662)

**Question.** In the Edit workspace each panel group had a fixed set of
tabs:

- the Source group: Effect Controls, the mixers, Colour, Scopes and the
  other inspector panels;
- the Project group: Markers, Effects, Metadata, History and the other
  browser panels.

An editor could not, for example, put Effects beside Effect Controls, or
the Audio Track Mixer under the Project panel. How should panels move
between groups?

**Answer (the recommended design, chosen 2026-12-28).**

- **Dragging.** Drag a tab onto the other group, either its tabs or its
  body, to move the panel there. It joins that group's tabs, in front
  and focused. Dropping it back on its home group returns it.
  - While dragging, the tab's name follows the pointer and the group
    under it is outlined in violet.
- **What moves.** The Source monitor and the Project (media) panel anchor
  their groups and do not move. Every other panel of either group can
  move, including those shown only on demand (Media Browser, Graphics,
  Audio Clip Mixer, Properties, Reference Monitor, Keyboard Shortcuts).
- **Existing ways in still work.** Menus, Shift+1 to Shift+9 and
  commands still name a panel by its home group's front tab. Each frame,
  a panel named that way but now sitting in the other group is brought
  forward there instead.
- **Saving.** Moves are saved with the workspace, like floating panels.
  Only panels away from their home group are stored. Window › Reset Panel
  Groups returns every panel home.
- **Two bugs fixed on the way.**
  - Saving a workspace refused a Project group showing Events, Sequence
    Index, Prism Stock or Libraries, because the check's list of tabs had
    fallen behind. The check now accepts any panel either group can show.
  - In a crowded group, a panel brought forward at the end of the tab
    strip (the Media Browser, Graphics, or a panel moved in) was not drawn
    at all. Now the earliest tabs after the group's anchor give way until
    the front tab fits.
- **Tests.**
  - The offscreen window test drags with the real pointer. Effects goes
    to the Source group, and its name follows the pointer while the
    group is outlined. The Audio Track Mixer goes onto the Project
    group's body.
  - The mixer's focus command finds it in the Project group, and the
    saved workspace keeps both moves.
  - Dragging Effects home stores nothing for it, and Reset Panel Groups
    returns the mixer.
  - The test fails when drops are ignored.
- **Not yet.**
  - ~~Reordering tabs within a group.~~ Done: see "Reordering panel tabs
    (#666)".
  - Splitting a group, or making new groups.
  - Floating the Project group's panels.

## Reordering panel tabs (#666)

**Question.** Tabs could move between the Source and Project groups
(#662) but not within one, and a panel moved into a group always joined at
the end. How should editors arrange tabs in the order they use them?

**Answer (the recommended design, chosen 2026-12-28).**

- **Along a strip.** Drag a tab along its own group's tab strip to
  reorder it. A violet bar shows where it will land, between two tabs:
  before the first other tab whose middle is past the pointer, or at the
  end.
- **Into a place.** Dropping on the other group's tab strip puts the
  panel at that place, with the same bar. Dropping on the other group's
  body adds it at the end, as before.
- **Anchors stay first.** The Source monitor and the Project panel lead
  their groups and cannot be passed.
- **Saved with the workspace** as one list of panel IDs in order
  (`panelOrder`). It is empty until something is reordered, so the
  default order is unchanged, and each panel appears at most once. Panels
  the list does not name keep their default place. Window › Reset Panel
  Groups also restores the default order.
- **Tests.**
  - The offscreen window test drags with the real pointer. Timecode goes
    from the end of the Source group to just before Effect Controls, and
    stays after the anchor.
  - Effects goes from the Project group to just before Scopes; a
    mid-drag snapshot shows the bar there and the group outlined.
  - The saved workspace keeps the order, and Reset Panel Groups puts
    Timecode back after Sound.
  - The test fails when drop positions are ignored.
  - Unit tests cover placing before a tab, at a group's end, a moved-in
    panel, no-change drops storing nothing, and refused orders.

## Interpret Footage: frame rate (#668)

**Question.** Interpret Footage set a source's field order (#652) and
pixel aspect (#656), but not the frame rate it is read at. Editors use
that to conform high-frame-rate footage to slow motion (60 fps read as
24), or to correct a file whose stated rate is wrong. How should a
source's frame rate be overridden, and what happens to its sound and to
clips already edited?

**Answer (the recommended design, chosen 2026-12-28).**

- **Model.** A source's frame rate can be set by hand: the rate it is read
  at (assumed), stored with the rate its file states (native), each from 1
  to 240 fps. Source time is then interpreted time: frame `i` sits at
  `i / assumed`, which is file time `i / native`. So file time is source
  time × assumed / native.
- **Sound follows the picture.** It plays at the same rate change, so it
  stays in sync. Its pitch follows the clip's Maintain Audio Pitch
  setting, as for clip speed.
- **Clips already edited keep their first frame and their length on the
  timeline.** On a change, each clip of that source has its source start,
  frame hold and time-remap source times moved so they read the same file
  time as before. Nothing on the timeline moves or overlaps.
- **Export** works on a copy of the project in which every clip of an
  interpreted source has its source times and speed multiplied by assumed
  / native. The existing clip speed path then plays it: picture
  timestamps, frame sampling, and `atempo` or tape pitch. The copy is made
  before planning, so the GPU export, nested sequences and the audio mix
  all see it, and no new filter code is needed. Single-frame export does
  the same.
- **Storage.** `media_frame_rate` table (schema v72); v71 files open with
  every source at its own rate. `Command::SetMediaFrameRate`. Script op
  `setMediaFrameRate` with `mediaId`, `frameRate` and `nativeFrameRate`
  (each `{value, timescale}`); `frameRate` absent returns the source to
  its own rate.
- **Stages.** This is stage 1. Stage 2 is preview and the Interpret
  Footage dialog. Stage 3 is waveforms, thumbnails and the durations
  shown in the interface. Until stage 2, a rate set by script shows in
  export only.
- **Tests.**
  - The real-media test reads a 60 fps source, whose brightness counts
    its frames and which has a tone for its first 0.8 s, at 24 fps. One
    second in shows frame 24, not 60. The tone lasts the whole two
    seconds, and the clip stays two seconds long.
  - The test fails when export skips the conform step.
  - Unit tests cover the time mapping and range, rebasing clip starts and
    holds both ways, storage round trips and the v71 migration, and the
    script op and the requests it refuses.

## Interpret Footage: frame rate in preview (#670)

**Question.** Stage 1 (#668) stored an assumed frame rate and exported
it, but only scripts could set it and preview ignored it. How should the
dialog offer it, and which parts of preview read it?

**Answer (the recommended design, chosen 2026-12-28).**

- **Dialog.** Under the field orders, a Frame Rate section offers "Use
  Frame Rate from File (60)", naming the rate the file states, or "Assume
  this frame rate:" with a field.
  - Typing in the field chooses it.
  - Rates are typed as `24`, `25` or `12.5` (up to three decimals). The
    NTSC decimals `23.976`, `29.97`, `47.952`, `59.94` and `119.88` read as
    exact /1001 rates.
  - The file's own rate is read from the file when the dialog opens. A
    source already interpreted keeps the native rate recorded with it.
  - A rate that is out of range, or a file whose rate cannot be read,
    leaves the dialog open with the reason.
  - Field order, pixel aspect and frame rate changed in one OK are one
    undo step. The feedback says "Frame rate: 24 fps" or "Frame rate:
    from the file".
- **Program monitor.** Every picture path maps the clip's source time to
  file time, and its speed to speed through the file: the single picture,
  stacked layers, GPU playback layers, and both sides of a dissolve. The
  dissolve clamps to the file's length after mapping. Each sequence frame
  then shows the nearest file frame, as export does.
- **Playback sound** is planned from the project scaled to file time
  (`Project::at_file_rates`, which export now uses too). So it plays at
  the same rate as the picture and keeps the clip's pitch setting.
- **Stage 3**, still to come: the Source monitor (its duration, marks and
  stepping, and clips inserted from it in interpreted time), media length
  limits when trimming, waveforms, thumbnails and the durations shown in
  the interface.
- **Tests.**
  - A real-media Studio test makes a 60 fps source with sound and sets 24
    fps through the dialog with the real pointer and keyboard. The Program
    target one second in reads file time 0.4 s at 0.4× speed, and the
    playback sound reads its source at 0.4×. Undo returns it.
  - The test fails when the Program picture skips the mapping.
  - The always-run dialog test checks the "not stated" case.
  - Unit tests check typed rates.

## Interpret Footage: frame rate in the Source monitor and source lengths (#672)

**Question.** After #668 and #670, the Program monitor, playback and
export read a source at its assumed rate. But the Source monitor, the
limit that stops an edit reaching past a source's end, and the waveforms
still used the file's own timing. How should the rest of Studio treat an
interpreted source?

**Answer (the recommended design, chosen 2026-12-28).**

- **One rule.** A source's length is its file's length read at the
  assumed rate: file length × native / assumed
  (`Project::source_time_of_file`). Positions are in that source time,
  and every decode converts to file time.
- **Source monitor.**
  - Its length, position and In/Out marks are in source time.
  - Seeking, match frame and Source playback decode at file time.
    Playback steps through the file at the interpreted rate, and its sound
    plays at the same rate.
  - A clip inserted from its marks is in source time, like every other
    clip.
  - The length the decoder reports, which is the file's, is converted
    before the monitor shows it.
  - When an edit, undo or redo changes the selected source's rate, the
    monitor's position, marks and length move so they stay on the same
    file frames, as clips do.
- **Lengths used by edits** come from the interpreted length
  (`media_length`):
  - the check that an edit does not reach past the end of the media;
  - frame holds;
  - transition handles;
  - dropping a whole file on the timeline;
  - the stream summary for sources not yet on the timeline.

  Dissolve previews keep clamping in file time, after the mapping from
  #670.
- **Waveforms** read the file up to each clip's end in file time. Their
  placement ratios are unchanged, since the mapping is linear.
- **Thumbnails** show a source's first frame, which no rate moves.
- **Tests.** A real-media Studio test uses a two-second, 60 fps source
  marked from one second.
  - Read at 24 fps, the Source monitor's length is five seconds, its marks
    and position move to 2.5 s and 5 s, and 2.5 s decodes file time 1 s.
  - A decode's report of the file's length leaves the monitor at five
    seconds.
  - Edits may reach four seconds but not six.
  - Undo brings back two seconds and the mark at one second.
  - Mutations that skip the length conversion in the decode reply, or in
    edit limits, each fail it.

## Audio stems (#674)

**Question.** Prism's mix is stereo, and an export wrote one mix. Delivery
specs and outside mixers often ask for stems: each track's or each bus's
part of the mix as its own file, such as dialogue, music and effects. How
should an export provide them?

**Answer (the recommended design, chosen 2026-12-28).**

- **One option.** Stems: No Stems (the default), Per Track or Per
  Submix. It is a Stems section of the Export panel, after Loudness, and
  `export-sequence --stems tracks|submixes`.
- **Per Track:** one stem for each audio track heard in the master:
  unmuted, with clips, and soloed when any track is soloed. Each is named
  `A1`, or `A1 Dialogue` for a named track.
- **Per Submix:** one stem for each submix bus carrying heard tracks,
  named after the bus, plus `Master` for tracks that feed the master
  directly.
- **Rendering.** Each stem is rendered by the shared mix with every other
  track silenced (`render_tracks`, which single-track exports now share).
  So clip and track effects, automation, ducking (a ducked track still
  hears its voice tracks) and the bus a track feeds all shape it exactly
  as in the master.
- **Files.**
  - Each stem is a 24-bit, 48 kHz stereo WAV beside the output, named
    `<output name> <stem name>.wav`.
  - Characters unsafe in file names become `-`, and repeated names are
    numbered.
  - Every stem lasts the whole sequence, and one with nothing audible is
    written as silence, so all stems line up with the master.
- **Before loudness normalisation.** Stems keep their mixed levels.
- **Never replace a file.** The export refuses before any work when a stem
  file exists, in Studio and in the CLI, as for caption files.
- **Out of scope:** surround (5.1) mixing and stems as extra streams
  inside the video file.
- **Tests.**
  - The real-media test uses three tracks carrying 440 Hz, 1 kHz and
    3 kHz, measured with the Goertzel algorithm. Per-track stems are
    named `film A1 Dialogue.wav`, `film A2.wav` and `film A3.wav`; each
    holds only its own tone, as 24-bit 48 kHz stereo for the full two
    seconds.
  - A second export to the same name is refused with nothing written.
  - Per submix, with A3 muted, `Music` holds 1 kHz alone and `Master`
    holds 440 Hz.
  - The test fails when stems render every track.
  - Unit tests cover naming, unheard and empty tracks, and bus grouping.
  - A Studio test clicks each choice in the Export panel, and CLI tests
    parse `--stems`.

## Stems inside the export (#676)

**Question.** Stems (#674) are WAV files beside the export. Broadcast and
archive deliveries often want one file instead: the mix followed by each
stem as its own audio track. How should Prism offer that?

**Answer (the recommended design, chosen 2026-12-28).**

- **Option.** "Carry stems as audio tracks in the export" appears under
  Export › Stems once stems are chosen; from the CLI it is
  `--stems-in-file`, which needs `--stems`.
- **Stream order.** The first audio stream stays the mix and the default.
  The stems follow in the order their files would have had, one stereo
  stream each, not default, titled with the stem's name (`title` and
  `handler_name`, so QuickTime and FFmpeg-based tools both show it).
- **Codec.** Each stem uses the format's own audio codec and bitrate:
  24-bit PCM in ProRes and DNxHR, AAC in MP4, Opus in WebM. Stems are
  taken before loudness normalisation, as stem files are.
- **Rendering.** Stems render through the shared mix exactly as stem files
  do, then are remuxed into the finished file; the picture and mix are
  copied, not re-encoded. Nothing is written beside the export, so the
  stem-file clash check does not apply.
- **Audio-only formats.** WAV and MP3 hold one mix: the CLI refuses
  `--stems-in-file` with them, the export refuses with
  `StemsNeedVideo`, and Studio does not offer the checkbox.
- **Out of scope:** surround channel layouts.
- **Fixed along the way.** Each stem's temporary mix needs its own file
  name: the mix file replaces the path's extension, so three stems
  sharing a stem name would have read one file. The real-media test
  caught it.
- **Tests.**
  - The real-media test exports three tones per track to ProRes 422. The
    file holds the mix (all three tones) and then streams titled
    `A1 Dialogue`, `A2` and `A3`, each 24-bit 48 kHz stereo holding only
    its own tone. No stem or temporary file is left beside it.
  - A WAV export with stems inside is refused.
  - The Studio test ticks the checkbox and finds it gone for WAV.
  - CLI tests parse `--stems-in-file` and refuse it without `--stems`.

## Project integrity (#678)

**Question.** Saving was atomic, but interruption, a full disk and
upgrades of older projects had never been tested. What should Prism
guarantee, and how is it shown?

**What checking found.**

- **Opening wrote to the project.** `load` ran the schema upgrade on the
  user's file in place, outside one transaction. Opening an older project
  rewrote it before anything was saved, an interruption mid-upgrade could
  leave it half-upgraded, and a read-only project needing an upgrade could
  not be opened.
- **Every saved file said schema 41.** `initialize` stamped the version it
  was written for (41) after creating the whole current schema, so every
  project on disk claimed 41. Opening upgraded the stamp in place, and the
  next save set it back. The guard that refuses a project from a newer
  Prism therefore never fired.
- **Leftovers.** A save killed part-way left a hidden
  `.name.UUID.tmp` beside the project for good.
- **Full disk.** A full disk surfaced as a raw SQLite or OS error.

**Answer (the recommended design, chosen 2026-12-28).**

- **Opening never writes.** `load` opens the file read-only and copies it
  into memory with SQLite's backup API (rusqlite's `backup` feature), where
  the upgrade and validation run. A missing path is an error and creates
  nothing.
- **True schema.** Saving runs the upgrades after `initialize`, so a file
  carries the current schema (72).
- **Leftover temporaries.** After a successful save, the project's own
  leftover temporaries more than an hour old are removed. The hour keeps a
  save under way in another window safe, and other projects' files are
  never touched.
- **Full disk.** SQLite's "disk full" and the OS's "no space" or "quota"
  errors become `PersistenceError::DiskFull`: "Not enough disk space to
  save; the project on disk is unchanged". Studio shows it as the save
  error.
- **Considered and dropped:** keeping a copy of an older project on its
  first save. Because of the schema-41 stamp, every existing project would
  have been copied once for nothing.
- **Tests.**
  - A child process saves two versions of a project (3,000 and 2,000
    media) in turn and is killed at eight moments after it starts. Each
    time the project opens as one whole version. Both versions are seen,
    and at least one kill lands mid-save.
  - On macOS (opt-in, `hdiutil`), a 4 MB disk image is filled to within
    64 KiB. A large save fails with `DiskFull`, the project's bytes are
    unchanged and it still opens, and no temporary is left.
  - A schema-71, read-only project opens, with its bytes and stamp
    unchanged and nothing written beside it.
  - A save stamps the current schema, both new and over itself; it fails
    without the fix (41).
  - A save removes a stale leftover of its own, keeping a recent one and
    another project's.
  - The disk-full mapping is unit tested.

## Every menu command in the command palette (#680)

**Question.** The command palette (Ctrl/⌘ Shift P) listed a hand-kept set
of about 100 actions; more than 50 menu commands could not be found in it,
among them Detect Scene Cuts, the frame holds, Add Keyframe, Lift and
Extract, New Sequence, Add Video Track, and every panel, workspace, view
toggle and language. How should the palette reach every command?

**Answer (the recommended design, chosen 2026-12-28).**

- **Rows.** The curated actions come first, with their descriptions.
  After them comes every other menu item that matches the search, taken
  from the menus as they stand at that moment (`Studio::menu_commands`).
  So a new menu item is in the palette without a second list to keep.
- **Search.** Menu rows match by label or menu path ("view matte" finds
  View › Show Matte), and show the path, the shortcut, and "On" for a
  checked toggle.
- **Same action.** Running a menu row does what clicking the menu item
  does (`run_menu_act`, shared with the menu bar): the same action, and a
  floating panel's window comes to the front.
- **Availability.** A menu item not available now is listed, dimmed, with
  "Not available now", and does not run.
- **No repeats.** A menu item that runs a curated action's command, or has
  its label, is not listed again, and the palette's own menu item is left
  out.
- **Out of scope:** commands found only in context menus and panel
  buttons.
- **Tests.** The Studio offscreen test:
  - finds View › Safe Margins by typing and runs it with Return, turning
    the guides on and closing the palette;
  - finds Show Matte by its menu path;
  - lists Save project once, with no File › Save repeat (it fails when the
    repeat check is removed);
  - shows Add Video Track with no project open, where clicking it and
    pressing Return runs nothing and leave the palette open.

## Clip Enable (#682)

**Question.** Premiere's Clip › Enable (Shift+E) and Resolve's Disable Clip
keep a clip on the timeline but leave it out of the picture and the mix,
so an editor can try a cut without an alternative take or a sound effect
and bring it back in one keystroke. Prism had track visibility and mute,
but nothing per clip. How should it work?

**Answer (the recommended design, chosen 2026-12-28).**

- **Command.** Clip › Enable is a checked menu item with Shift+E in both
  keyboard presets. It is also on the clip's right-click menu and in
  Commands. It toggles the selection (the group, or the clip) and every
  linked partner in one undoable step: the clips are disabled when all are
  enabled, and enabled otherwise. It is `Command::SetClipsEnabled
  { clip_ids, enabled }`, refused on locked tracks, and scriptable as
  `setClipsEnabled`; snapshots show `"enabled": false`.
- **What disabled means.**
  - A disabled clip stays where it is and keeps every setting, and edits
    move it like any clip.
  - It is left out of the Program monitor (CPU, GPU and dissolves),
    playback sound, loudness measurement, transcription and every export,
    picture and mix, as if its track were hidden or muted for its span.
  - A transition touching a disabled clip is left out with it, so the cut
    to or from it is plain.
- **One place for output.** `Project::for_output` gives what output sees:
  sources at their file rates (#668) and disabled clips taken off their
  tracks with the transitions touching them. Export, the playback mix,
  `render_sequence_audio`, `measure_sequence_loudness` and
  `render_sequence_speech_wav` all read it. The Program picture paths skip
  disabled clips where they already skip hidden tracks.
- **Timeline.** A disabled clip is veiled, with its name struck through.
- **Storage.** Disabled clips are stored in schema 73 (`clip_disabled`, one
  row per clip). Older projects open with every clip enabled. Split,
  duplicate, overwrite tails, copy and paste keep the setting.
- **Fixed along the way.**
  - A split's right half, a duplicate and an overwrite tail lost the clip's
    frame sampling (#565) and Maintain Audio Pitch (#572);
    `copy_clip_effects` now carries them.
  - Loudness measurement, the mix `render_sequence_audio` returns, and the
    audio transcription hears did not read interpreted frame rates (#668)
    as export does; they now read `for_output` too.
- **Interchange** carries the setting: see "Clip Enable in interchange
  (#684)".
- **Tests.**
  - The real-media test puts a dark clip with a 440 Hz tone under a bright
    clip with a 1 kHz tone. With the bright clips disabled, the export
    shows the dark picture and holds 440 Hz alone, and so does
    `render_sequence_audio`. Enabled again, the bright picture and both
    tones return. The test fails when export ignores disabled clips.
  - Command tests cover undo, a missing clip, a locked track refusing the
    whole step, and split, duplicate, paste and delete.
  - A test confirms a split keeps frame sampling and pitch; it failed
    before the fix.
  - Persistence round-trips and migrates from schema 72, and the script
    operation and snapshot are tested.
  - A Studio test selects a clip and runs Enable twice. The linked partner
    follows, the timeline marks both, Program shows nothing at that time,
    and undo and redo work.

## Clip Enable in interchange (#684)

**Question.** Clip Enable (#682) stopped at Prism's own files. A disabled
clip came back enabled from OpenTimelineIO, FCPXML and Final Cut Pro 7 XML,
and clips other editors had switched off were imported enabled with a
report line. How should interchange carry it?

**Answer (the recommended design, chosen 2026-12-29).**

- The neutral timeline's clip gains `enabled`, read from the project.
- **OpenTimelineIO:** the clip's own `enabled`, written and read.
- **Final Cut Pro 7 XML:** the clipitem's `<enabled>`, written and read; the
  "imported enabled" report line is gone.
- **FCPXML:** a clip's `enabled="0"`, written and read. FCPXML has no track
  switch, so a hidden track is still written as every clip off. Reading,
  a lane whose clips are all off is a hidden track with its clips on, as
  before; a lane with some clips off keeps those clips disabled.
- **EDL** cannot switch a clip off. A disabled clip on the one video track
  written is left out as black, with any transition touching it, which is
  what plays, and the report says how many were.
- **Import** disables those clips in the same undoable step as the rest,
  before tracks lock.
- **Tests.** The shared round-trip sequence now has a disabled clip; the
  OpenTimelineIO, FCPXML and XML round trips each bring it back disabled,
  and all three fail when import ignores the setting. Premiere's sample
  file's switched-off clip imports disabled. An EDL test shows a disabled
  clip and its dissolve left out as black.

## Reveal in Project and Finder (#686)

**Question.** Premiere's clip right-click menu has Reveal in Project and
Reveal in Finder (Explorer on Windows), and Project items have Reveal in
Finder. Prism had neither, so finding a clip's source meant searching the
Project panel by hand. How should they work?

**Answer (the recommended design, chosen 2026-12-29).**

- **Reveal in Project** is on the clip's right-click menu and the Clip
  menu. It brings the Project panel forward with the clip's source
  selected and scrolled into view, and opens the bin that holds it. The
  search and the used/unused/offline filter are cleared only when they
  would hide the item.
- **Reveal in Finder** is named for each system: Reveal in Explorer on
  Windows, Show in File Manager on Linux. It is on the clip's right-click
  menu, the Clip menu and the Project item's right-click menu. It opens the
  file manager with the media file selected (`open -R`, `explorer
  /select,`; on Linux, the file's folder).
- Offline media is refused with "relink it first". Nested sequences and
  adjustment layers are made in Prism and have no file; they say so.
- Both are in Commands, as every menu item is (#680).
- **Tests.** A Studio test puts two sources on the timeline, one in a bin
  and hidden by a search. Reveal in Project on its clip opens the bin,
  clears the search, selects the source, brings the Project panel forward
  and marks it to scroll into view. Reveal in Finder from the clip and from
  the Project item shows that file (tests record the file instead of
  opening a window), and an offline file is refused.

## Right-click commands in the command palette (#690)

**Question.** The command palette lists the curated actions and every
menu-bar command (#680), but a command found only in a right-click menu
could not be found there: Move into Sync and Slip into Sync on a clip out
of step with its partner, and Generate Proxy and Reveal in Finder on a
Project item. How should the palette reach them, and keep reaching new
ones?

**Answer (the recommended design, chosen 2026-12-29).**

- **One list.** The clip menu and the Project item menu take their command
  items from `context_menus.rs` (`clip_items`, `media_items`), which the
  palette also reads, so a new right-click item is in the palette without
  a second list to keep.
- **On the selection.** A palette row runs the command on the selected
  clip or Project item, as choosing it from that item's right-click menu
  does. A row follows its menu's conditions (the sync items only while the
  clip is out of sync, frame holds only on video, offline media dimmed);
  with nothing selected the rows are listed dimmed, "Not available now".
- **Search.** The path reads "Clip right-click menu" or "Project item
  right-click menu", and matches like a menu path.
- **No repeats.** A right-click command the menu bar or a curated action
  already runs is not listed again; Reveal in Finder is listed for both the
  clip (Clip menu) and the Project item, which reveal different files.
- **Out of scope:** the track header menu, which acts on the right-clicked
  track where there is no selected track, and panel buttons.
- **Tests.** The Studio offscreen test lists Generate Proxy dimmed with
  nothing selected and runs nothing; finds it by its path once an item is
  selected and runs `media.generate_proxy`; lists Move into Sync only while
  the clip is out of sync and runs it; and lists Reveal in Project once. It
  fails when the palette does not read the right-click lists.

## Extend Edit (#692)

**Question.** Premiere's Extend Selected Edit to Playhead (E) and Avid's
Extend move an edit to the playhead in one keystroke. Prism trimmed by
dragging, in Trim mode and by typing timings, but could not bring an edit
to the playhead. Prism keeps no selected edit point outside Trim mode, so
which edit should E move?

**Answer (the recommended design, chosen 2026-12-29).**

- **Sequence › Extend Edit to Playhead (E).**
- **In Trim mode** it moves the open edit to the playhead with the
  session's side: Out and In ripple, Roll rolls. Trim mode follows the edit.
- **Otherwise** it moves the selected clip's edge nearest the playhead (the
  in point when the playhead is before the clip, the out point when after;
  a tie moves the out point). When a clip touches that edge on its track
  the two roll: the clip that shortens is trimmed first, so they never
  overlap. Otherwise the edge is trimmed and nothing ripples.
- **Speed and links.** The source moves by the timeline distance times the
  clip's speed. Linked partners follow unless Linked Selection is off (the
  usual one-side rule, #636). A time-remapped clip is refused, since its
  edges do not map linearly.
- **Limits.** Past the end of the media ("Not enough media"), before its
  first frame, past the clip's other edge, or into a clip that does not
  touch: refused, nothing changes. An edge already at the playhead is
  refused. Each Extend Edit is one undoable step.
- **Tests.** `extend_edit_tests.rs`: refused with nothing selected; the
  out point trims out with its linked sound and one undo step; the in point
  rolls with the touching clip, sound too; refused at the playhead, past
  the 10 s file and before its first frame; a 2× clip trims twice the
  source; an out point does not run into a clip across a gap; in Trim
  mode an Out ripple moves the edit and Trim mode follows.

## Three- and four-point editing (#694)

**Question.** Insert (,) and Overwrite (.) placed the source range at the
playhead whatever the sequence marks said, so the three-point editing
editors rely on was missing: dropping a shot at sequence In, back-timing
one to end at sequence Out, or filling a marked gap. What should the marks
do?

**Answer (the recommended design, chosen 2026-12-29), following
Premiere.**

- **No sequence marks:** at the playhead, source In to Out, as before.
- **Sequence In only:** at sequence In.
- **Sequence Out only:** back-timed, so the source range ends at sequence
  Out; refused when it would start before 0.
- **Sequence In and Out, source Out not marked:** fills In to Out with
  source from source In.
- **Four marks with different lengths: Fit to Fill.** The source range is
  placed over the sequence range and its speed changed so it fits exactly,
  picture and linked sound alike: Premiere's default four-point choice,
  without its dialog (undo is one step away). The trim and speed change
  that shorten the clip go first, so it never overlaps a neighbour.
  Refused outside 10% to 1000%. Four marks of equal length edit normally.
- **Marked Out.** Source Out counts as marked once Mark Out is used, until
  Clear Marks or another source is chosen; the default Out (the source's
  end) does not.
- One undoable step; the playhead goes to the end of the new clip, the
  marks stay, and the feedback names the rule ("Fit to Fill at 150%",
  "Overwrite source range at the sequence marks").
- **Tests.** `three_point.rs` unit tests cover every mark combination and
  the percentages. `three_point_tests.rs` overwrites 6 s into 4 s at 150%
  and inserts 2 s into 4 s at 50%, picture and sound, in one undo step,
  with the playhead at the end; refuses 1200%; back-times to sequence Out;
  fills In to Out from source In; and places from In alone.

## Replace Edit (#696)

**Question.** Trying another take meant deleting the clip and editing the
new one in, losing its effects, keyframes, fades, speed and links.
Premiere's Replace With Clip (and Alt-drag from the Project panel) and
Avid's Replace swap the media and keep the rest. How should Prism do it?

**Answer (the recommended design, chosen 2026-12-29).**

- **Clip › Replace With Clip › From Source Monitor:** the selected clip
  plays the Source monitor's media from source In.
- **… › From Source Monitor, Match Frame:** the Source monitor's current
  frame plays at the playhead, which must be over the clip.
- **Alt/Option-drop** of a Project item onto a timeline clip replaces that
  clip with the item from its start; a plain drop still edits as before.
- **What stays:** place, length, speed, transform, effects, keyframes,
  fades and links (the engine's `SetClipSource`). A frame hold is released,
  since it pointed into the old media.
- **Linked partners** are replaced too, unless Linked Selection is off; a
  partner placed earlier or later than the clip stays in step with it in
  the new media. The new media must have a stream of each replaced clip's
  kind ("no sound for the linked audio clip").
- **Refused:** past the end or before the start of the new media ("Not
  enough media"), or Match Frame with the playhead off the clip; nothing
  changes. One undoable step.
- **Tests.** `replace_edit_tests.rs` replaces picture and sound from source
  In in one undo step, matches a frame to the playhead, refuses each case
  above and a picture-only file, and replaces from a dropped item's start;
  `clip_under` finds the clip under a drop by display row.

## Timeline rubber bands (#698)

**Question.** Riding a clip's volume or fading its opacity meant Effect
Controls or the mixer: the timeline showed keyframe diamonds flat along the
selected clip's foot, movable only in time and only once keyframes
existed. Premiere's clip rubber bands put the level on the clip itself.
How should Prism draw and edit it?

**Answer (the recommended design, chosen 2026-12-29).**

- **The line.** On the selected clip with the Selection tool, when the
  Effect Controls property is Opacity (video) or Volume (audio, the default
  for each kind), a line across the clip at its level, following its
  keyframes and their eases (sampled every few points). Opacity runs 0 to
  100% bottom to top; volume −40 to +15 dB, the bottom being silence. Other
  properties keep the diamond strip.
- **Drag the line** up or down (within 5 points of it; the cursor shows a
  vertical resize). With no keyframes it sets the whole clip: opacity in
  the clip's transform, volume as one keyframe at its start, which holds.
  With keyframes it raises or lowers the two keyframes either side of where
  the drag began (or the nearest one at either end) together. Values snap
  to whole percent and tenths of a dB.
- **Ctrl/⌘-click the line** adds a keyframe there, to the frame, at the
  line's value; one per time.
- **Drag a keyframe** in time and value together; a click picks it as
  before.
- Tooltips and feedback read "Opacity 65%" or "Volume −6.0 dB". Each
  change is one undoable step and plays and exports like any keyframe.
- **Tests.** `rubber_band.rs` maps heights to opacity and decibels;
  `rubber_band_tests.rs` sets opacity and a holding volume from the line,
  adds keyframes (refusing a second at one time), raises a segment, moves
  a keyframe in time and value with the curve following, and in a real
  window drags the opacity line halfway down and Ctrl/⌘-clicks to add a
  keyframe at that level.

## Track volume lane (#700)

**Question.** Track fader automation could be recorded (Read, Touch,
Latch, Write) and cleared, but a written point could not be edited: one
bad move meant another pass. Premiere shows track keyframes on the
timeline track. How should Prism edit them?

**Answer (the recommended design, chosen 2026-12-29).**

- **View › Show Track Volume** (off by default) draws each audio track's
  volume automation as a line across its timeline lane in amber, at its
  points' level, or its fader's when it has none, on the clip rubber
  bands' scale (−40 to +15 dB, the bottom silence). With the Selection
  tool it edits the way clip bands do (#698): drag the line (no points:
  one point at the start, which holds; with points: the two either side
  of where the drag began), Ctrl/⌘-click to add a point at the line's
  value, drag a point in time and value.
- **Alt/Option-click a point deletes it**, on track lanes and clip bands.
- While shown, a selected audio clip's Volume shows as diamonds instead
  of a band, so the two lines never overlap.
- Each edit is one undoable step, written as one automation pass over
  the whole curve (`WriteTrackGainAutomation`), so playback, export and
  the mixer hear it exactly as recorded automation. New points ease
  linearly; edited points keep their ease.
- One rubber band implementation serves clips and tracks.
- **Tests.** `rubber_band_tests.rs` shows a video track has no lane,
  writes a holding point, adds, moves, re-values and deletes points (one
  step each), deletes a clip keyframe; in a real window drags A1's lane
  from 0 dB to the middle without picking the clip under it, and
  Alt/Option-clicks a clip band's diamond away.

## Multi-track trim (#704)

**Question.** Trim mode trimmed one track's edit, with its linked
partners. Avid and Premiere trim edits on several tracks at once, for
example a picture cut and an unlinked music cut. Two separate ripple
trims would move sync-locked material twice. How should Prism trim
several tracks?

**Answer (the recommended design, chosen 2026-12-29).**

- **Which edits.** Entering Trim mode, or stepping to the next or
  previous edit, also takes the edit at the same time on every other
  targeted, unlocked track. Tracks with no edit there, and untargeted
  tracks, are left alone. The two-up reads "Trimming V1 · A1" when more
  than one track is trimmed.
- **Ripple (Out or In)** is one engine edit, `RippleTrimClips`. It moves
  the same edge of every clip (and of linked partners sharing it) by the
  same amount, and moves later material once, from the earliest of the
  clips' ends, on the edited tracks and the unlocked sync-locked ones.
  It refuses clips whose lengths would change by different amounts.
- **Roll** rolls each track. With Linked Selection on, the engine rolls
  linked partners itself, so an edit between partners of one already
  rolled is left to it.
- Each trim (frame steps, Extend Edit) is one undoable step. After an
  edit, companion edits follow their clips and drop out once they no
  longer meet the main edit.
- **Tests.** `ripple_tests.rs` shows one multi-clip ripple moves a
  sync-locked clip once where two ripples move it twice, and that a
  partner named twice is trimmed once. `multi_trim_tests.rs` ripples
  V1 and A1's out points together (A2's later clip moves once, its
  straddling clip stays), rolls both with Extend Edit, frame-steps both
  in one step, and leaves untargeted tracks alone.

## Channel effects (#706)

**Question.** Stereo clips often hold two different microphones (a lav on
the left, a boom on the right) or one dead channel. Prism could narrow or
widen a track's stereo, but couldn't play one side of a clip on both, or
swap sides. Premiere does this with the Fill Left with Right, Fill Right
with Left and Swap Channels effects. How should Prism?

**Answer (the recommended design, chosen 2026-12-29).**

- **Three audio effects with no settings**, in the Effects browser beside
  the others (searching "channel" finds them), on clips and as track
  inserts:
  - **Fill Left with Right:** the right channel plays on both sides.
  - **Fill Right with Left:** the left channel plays on both sides.
  - **Swap Channels:** left and right trade places.
- They run in stack order with the other effects, so before clip gain,
  fades and the track's pan and width. They can be bypassed, reordered,
  copied and pasted like any effect, and play and export through the
  shared mix.
- They're saved by kind name in the existing effect tables (no schema
  change), and scripts name them `fillLeft`, `fillRight` and
  `swapChannels`.
- The per-clip Audio Channels dialog (mapping source channels of
  multichannel media to clip channels) and surround layouts stay open.
- **Tests.** `clip_effects_tests.rs` renders a source with different
  levels on each side through the mix: each effect routes them as named,
  and two swaps cancel out. The persistence round trip keeps them on
  clips and as track inserts. The Effects browser lists and finds them.

## Group badge (#708)

**Question.** Clip groups (#613) couldn't be seen on the timeline: a clip
looked grouped only when a click selected more than expected. How should
Prism show them?

**Answer (the recommended design, chosen 2026-12-29).**

- A grouped clip shows a small group icon (four corner brackets around
  two blocks) in its top-right corner, left of the link badge, in the
  clip text colour. The out-of-sync badge sits left of both.
- Hovering it explains: "Grouped · a click selects the group, Alt-click
  one clip, Ctrl/⌘+Shift+G ungroups".
- It appears and disappears with Group, Ungroup, undo and redo, like the
  link badge.
- **Tests.** `clip_groups_tests.rs` checks the badge is on the two grouped
  clips and not their sound, and follows undo and redo. The icon test
  rasterizes the new icon.

## Trim by dragging in the two-up (#710)

**Question.** Trim mode trimmed with its buttons and Ctrl/⌘ arrows only.
Premiere and Avid let you drag in the trim monitor. How should Prism's
two-up respond to a drag?

**Answer (the recommended design, chosen 2026-12-29).**

- Dragging horizontally on the **outgoing** picture ripples the out
  point, and on the **incoming** picture the in point. **Ctrl/⌘-drag** on
  either rolls. The session's side follows the drag; the cursor shows a
  horizontal resize.
- One frame per 6 points of drag, right being later. While dragging, the
  picture shows the trim in frames ("+12 frames").
- Releasing commits one undoable trim through the same path as the
  arrow keys, on every track Trim mode holds (#704). A drag that returns
  to zero changes nothing; a click still just picks the side.
- **Tests.** `multi_trim_tests.rs` drags the outgoing picture 60 points
  right (out point ten frames later, rippled), the incoming picture 30
  points left (in point five frames earlier), one undo step each, and
  checks a click only picks the side.

## Custom guides (#712)

**Question.** The Program monitor offered fixed safe margins only.
Premiere adds guides you place, drag and lock, and saves them as
templates. How should Prism do custom guides?

**Answer (the recommended design, chosen 2026-12-29).**

- **View › Guides:** Show Guides, Add Horizontal Guide, Add Vertical
  Guide, Lock Guides, Clear Guides, then Save Guide Set…, Apply Guide Set
  and Delete Guide Set. All are in the command palette too.
- A new guide goes to the middle of the picture, else the first free
  third or quarter for its direction. Guides are lines across the Program
  picture (the whole monitor until a frame shows) in Prism's accent.
- **Unlocked guides drag** along the picture, and dragging one off the
  picture removes it. Hovering shows its place, such as "Vertical guide
  25.0%". Lock Guides stops dragging.
- Guides, Show and Lock are kept with the project's view preferences
  (no project schema change) and aren't in undo, like other view state.
  Up to 32 guides.
- **Guide sets** are named in a small dialog (suggesting "Guides 1") and
  kept in `guide-sets.json` beside the recent-projects list, so any
  project can apply them; a set of the same name is replaced. Up to 20.
- **Tests.** `guides_tests.rs` adds guides from the commands (thirds after
  the middle), saves and applies a set from another project's runtime,
  deletes it, keeps guides and Lock in the view, and in a real window
  drags a guide, finds it held while locked, and drags it off to remove
  it. `guide_sets.rs` round-trips the file, replaces by name and stops at
  the limit.

## Title keyframes (#714)

The recommended design, chosen 2026-12-29.

- **Keyframes of a title's Position X, Position Y, Scale and Opacity**
  are kept in its style, timed from the title's start, with the built-in
  eases (Hold, Linear, Ease In, Ease Out, Ease In and Out). A custom
  Bezier ease is refused, since the store keeps named eases only.
- **They add to the moves.** Position (in frame widths and heights,
  -2 to 2) adds to a slide and to a roll or crawl. Scale (0 to 10) and
  opacity (0 to 1) multiply the moves' own values. Without keyframes a
  property is at rest (0, 100%, 100%).
- One renderer draws them in the Program monitor, the CPU title export and
  the GPU export. A title larger than its set size is scaled as a layer.
- **Properties › Keyframes** shows each property's value at the
  playhead:
  - Changing a value keys it there.
  - **Key** adds or removes the keyframe at the playhead.
  - **Clear Keyframes** removes them all.
  - With the playhead outside the title, the section says to move it in.
  - Like the rest of the title, keyframes are saved by Apply Title as one
    undoable step.
- **Storage.** A `title_keyframe` table (schema v74); v73 files open
  with none. Scripts read and write `keyframes` in a title's style.
- **Tests:**
  - `title_keyframes` (project): evaluates, validates and replaces
    keyframes.
  - prism-render: the title is hidden, half shown and whole as its opacity
    keys say, drawn larger at 200%, and lifted a quarter of the frame.
  - Persistence: keyframes round-trip, and a v73 file migrates.
  - Studio: Key in a real window keys Scale, and Apply Title saves the
    keyframes to the file and the renderer draws them.

## Rubber bands for every property (#716)

The recommended design, chosen 2026-12-29, following Premiere's clip
keyframe display.

- **Any keyframed property can be the rubber band**, not only Opacity
  and Volume. That covers Position X/Y, Scale X/Y, Rotation, and every
  setting of the clip's video or audio effects. The band shows the
  property chosen in Effect Controls' Keyframes section, or in **Show
  Keyframes ›** on the clip's right-click menu, which ticks the current
  one.
- **Each property spans its range from the clip's foot to its top:**
  - Opacity: 0 to 100%.
  - Volume: −40 to +15 dB, with silence at the bottom.
  - Position: a frame's width or height either way.
  - Scale: 1% to 400%.
  - Rotation: −360° to 360°.
  - Effect settings: the range Effect Controls gives them.
  Values are kept to whole percent, whole pixels, tenths of a degree or
  thousandths of an effect's range. Hovering and dragging name the
  value, such as "Rotation 45.0°".
- Editing works as before:
  - Drag the line.
  - Ctrl/⌘-click to add a keyframe.
  - Drag keyframes in time and value.
  - Alt/Option-click to delete one.

  Without keyframes, dragging the line changes the clip's transform or
  the effect's setting in one undoable step.
- **Tests.** In `rubber_band` (unit tests), each property's range maps to
  heights and back. In `rubber_band_tests`, Show Keyframes lists the
  picture's transform and the sound's volume, and in a real window a
  rotation band is dragged to 180° and then Ctrl/⌘-clicked to key it.

## Source transcripts (#718)

The recommended design, chosen 2026-12-29.

- **Transcribe** on a Project item's right-click menu (and "Transcribe
  source" in the command palette) recognises that one file's speech on
  this computer. It uses whisper.cpp with the chosen model, language and
  translation setting, as Transcribe does for a sequence. The file's
  first sound stream is read directly; nothing is sent anywhere. Choosing
  it again while one is running cancels it.
- **The transcript is kept with the media**, timed in the file's own
  time, with each recognised word's timing. It is kept as one undoable
  step ("Transcribe source") and saved in `media_transcript` and
  `media_transcript_word` (schema v75). v74 files open with none.
  Removing unused media removes its transcript. A file without speech
  keeps its old transcript and says "No speech was found in …".
- **Text › Source** shows the words of the clip in the Source monitor:
  - A click marks that word as the source In and Out and shows it in the
    Source monitor.
  - Shift+click extends the marks from the first word clicked.
  - **Insert** and **Overwrite** edit exactly the marked words into the
    sequence at the playhead, through the usual source edits, so track
    targets and three-point rules apply.
  - Without a transcript, **Transcribe Source** makes one.
- **Tests.** The `prism-export` transcription test: a picture-only file
  gives no captions without calling whisper, and spoken words after a
  second of silence are recognised locally, starting about 1 s into the
  file, with word timing. Persistence: the transcript round-trips, saving
  again replaces it, it migrates from v74, and out-of-order captions are
  refused. `source_transcripts_tests`: the Source view offers Transcribe
  Source, a finished transcription is kept and saved in one step, and
  silence and errors are reported. In a real window, a click and a
  Shift+click mark 2.5 s to 3.9 s, and Insert puts exactly that at the
  playhead.

## Speaker identification (#720)

The recommended design, chosen 2026-12-29.

- **Identify Speakers** is in the Transcribe button's right-click menu,
  on by default and remembered with the language.
- **With it on, transcription tells voices apart on this computer.**
  Each caption's speech is summarised by the average and spread of its
  mel-frequency cepstrum over its voiced 25 ms frames, scaled by how
  much each coefficient varies across the whole recording. Captions that
  sound alike are grouped by average-linkage clustering.
  - No model is used and nothing is sent anywhere.
  - On synthesised speech, one voice's sentences sit 0.1 to 0.25 apart
    and two voices' 0.5 or more; the cut is at 0.38.
  - A caption too short to judge takes the voice it is closest to, or
    the one before it.
  - With two or more voices, captions are labelled "Speaker 1",
    "Speaker 2" and so on, in order of first appearance. One voice
    leaves them unlabelled.
  - It is approximate, so speakers can be renamed and corrected by hand.
- **Captions keep an optional speaker** (1 to 64 characters, one line):
  - Stored in `caption_speaker` (schema v76), for sequence captions and
    source transcripts alike. v75 files open with none.
  - WebVTT writes it as a `<v Name>` voice tag and reads the first voice
    tag back as the speaker; it is no longer added to the text as
    "Name: ". SRT has no voices.
  - Scripts see it as `speaker`.
- **The Transcript view names the speaker where each turn begins.**
  - Right-click the name to rename that speaker in every caption.
  - Right-click a word for **Speaker ›**, which gives the selected words'
    captions (or that word's caption) an existing speaker or a new
    "Speaker N".
  - Each change is one undoable step.
- **Tests:**
  - `speakers` (prism-media): an FFT finds a tone; two synthetic voices
    alternate and one stays one.
  - `tests/speakers.rs`: two real `say` voices taking turns are told
    apart, one voice stays one. Two male voices also separated in
    trials.
  - `tests/transcription.rs`: through whisper, the host and guest get
    different speakers and the host's return the same.
  - Persistence: round trip, and migration from v75.
  - The WebVTT voice round trip.
  - `caption_speakers_tests`: turns are labelled in a real window, and a
    rename and a reassignment are each one step, saved and undone. The
    setting is remembered.

## Shape graphics, polygons and gradients (#721)

The recommended design, chosen 2026-12-29.

- **Polygons** are a fourth title shape: a regular polygon of 3 to 12
  sides, 6 by default. Its corners sit on the ellipse that fills its box,
  the first at the top, so a wide box makes a wide polygon. It has a
  fill, a stroke, an opacity and a turn like the other shapes. Its edge
  comes from the largest signed distance to its sides, which is exact
  inside and a little short just beyond a corner; a one-pixel
  antialiasing ramp does not show the difference.
- **Gradient fills:** a shape's fill can blend into a second colour.
  - Linear, at an angle from -360° to 360°: 0° runs left to right and
    90° top to bottom. It spans the box corner to corner along that
    direction.
  - Or radial, from the fill colour at the centre to the second colour
    at the box's ellipse.
  - It turns with the shape and blends straight (unpremultiplied)
    colours.
  - It needs a fill; lines have none.
  - Properties › Shapes › Gradient turns it on and sets the colour,
    Linear or Radial, and the angle. Turning the fill off removes it.
- **Shape graphics:** a title may have no text when its style has at
  least one shape. The project validator refuses a blank title without
  shapes, so Apply Title says "A title needs text or a shape" and the
  Program title editor still refuses to clear a title that has no shapes.
  - Graphics › New Shape › Rectangle, Ellipse or Polygon adds one at the
    playhead: a 30% shape in the middle of the frame, for 3 seconds, as
    one undoable step.
  - It is listed as "Shape" in Graphics and Layers, and left out of the
    Text panel.
  - It draws only its shapes, with no text background, and scale
    keyframes grow it about its shapes' middle.
- **Storage:** schema v77 rebuilds `title_shape` so its kind may be
  `polygon`, with a `sides` column and gradient colour, angle and radial
  columns. Shapes in v76 files open as they were. Scripts see kind
  `polygon`, `sides` and `gradient {color, angle, radial}`.
- **Tests:**
  - `title_shapes` in prism-project and prism-render: ranges, corner
    placement, gradient amounts, a triangle that points up, a hexagon
    with a bottom corner, and a red-to-blue bar.
  - The persistence round trip and the v76 migration.
  - A real export of a text-free graphic: its triangle and gradient land
    where placed, with nothing below.
  - In Studio, New Shape › Polygon, Gradient On in Properties, and the
    blank-title refusal.

## Project Manager: timecode and codecs (#723)

The recommended design, chosen 2026-12-29.

- **Trimmed picture copies keep their place in source timecode.** The
  copy's first frame is given the original's timecode moved on by the
  frames trimmed off (the trim starts on a frame), counted in the
  original's numbering, so drop-frame stays drop-frame. It is written as
  the movie's timecode track (`tmcd`).
  - A source without timecode gives a copy without one.
  - The original's timecode is always cleared first, at file and stream
    level, so it is never carried over unshifted.
  - Sound-only copies are WAV files without a broadcast time reference,
    as before.
- **The Codec menu** in the Project Manager dialog, under Trim to used
  ranges, offers:
  - ProRes 422 HQ, the default as before
  - ProRes 422
  - ProRes 422 LT
  - DNxHR HQ (8-bit 4:2:2)
  - H.264 (CRF 16, 4:2:0)

  The copies are always QuickTime movies with 24-bit sound.
  - DNxHR needs pictures of at least 256 × 120. A smaller one fails with
    ffmpeg's own message naming the size, and nothing is left behind.
- **The report** names each trimmed copy's codec and starting timecode.
- **Tests:**
  - `shifted_timecode`: whole seconds, an hour rolling over, and a
    drop-frame minute that skips two numbers.
  - The plan carries the shifted timecode.
  - Real media: a drop-frame movie trimmed from 9.009 s starts at
    01:00:09;00, in ProRes and again in H.264.

## Custom keys for the menus' Ctrl/⌘ shortcuts (#727)

The recommended design, chosen 2026-12-29.

- **Application shortcuts.** New Project (Ctrl/⌘ N), Open, Save,
  Save As, Import, Undo, Redo and Preferences (Ctrl/⌘ ,) are rows of the
  shortcut table, in both layouts, marked as application shortcuts.
  - They work in every workspace (Import, Edit, Colour and Export).
  - The other rows still work only in the workspaces that have the
    timeline (Edit and Colour).
  - The keys hard-coded beside the table are gone, so once one of these
    is changed or cleared, its old keys do nothing.
  - Paste Attributes (Ctrl/⌘ Alt V) stays outside the table, which has
    no Alt keys. The Command Palette (Ctrl/⌘ Shift P) also stays outside,
    because it must work while the palette is open.
- **Menus show the table.** Every menu item whose command has a row
  shows that row's current keys, custom ones included, and none once
  they are cleared; the command palette lists the same. Items with no
  row keep their own labels.
- **Focus.** As before, panel focus decides what Space, the arrow keys
  and I/O act on: the Source monitor when the Source group has focus,
  the sequence when Program or the Timeline has it. The table itself is
  not split by panel, so a custom key still names one binding.
- **Tests:**
  - The application rows resolve outside the timeline workspaces and
    the editing rows do not.
  - Menu labels are read from the table.
  - No two rows of a layout share keys.
  - In a window: Undo moved to Ctrl/⌘ U undoes by U in the Export
    workspace, Ctrl/⌘ Z does nothing, Ctrl/⌘ S still saves, and Reset
    brings Ctrl/⌘ Z back.

## Shots panel (#729)

The recommended design, chosen 2026-12-29.

- **What a shot is.** A video clip of the active sequence that is on top
  at its own middle: on a visible video track, enabled, not an adjustment
  layer, and not covered there by an enabled clip on a higher video
  track. Cards are in timeline order.
- **The Shots tab** sits in the browser group beside Effects, so it is at
  hand in the Colour workspace.
  - Each card shows the sequence frame at the shot's middle (the first
    frame at or before it), rendered as export renders it, so the grade,
    the shot's transform and anything layered over it show.
  - It also shows the clip's name and timecode. A violet dot and "Graded"
    mark a shot with colour effects. "Rendering…" or "Could not render"
    shows until a picture comes.
- **Rendering.** One shot at a time, on a background thread, at the
  canvas size into the session's temporary folder, with the card keeping
  a 320-pixel-wide copy.
  - A shot's picture is kept by a hash of its clip, effects, blend mode
    and middle, so an edit renders again only the shots whose look it
    changes. A change on another layer over a shot shows after Refresh,
    which renders every card again.
- **Going to a shot.** A click selects the shot's clip and moves the
  playhead to its middle, so the Colour panel, Program and the scopes
  show it.
- **Reference matching.** Right-click › Use as Reference holds the
  shot's full rendered frame as the reference, as Hold does with the
  Program frame. Compare and Match to Reference then work against that
  shot without playing to it first, which was open under "Colour panel:
  Colour Match".
- **Copying grades.**
  - Copy Grade takes the shot's colour effects: Basic Correction, Tone,
    Curves, Colour Wheels, Vignette, Hue/Saturation, HSL Secondary,
    Colour Match and LUTs.
  - Paste Grade gives a shot those effects in place of its own colour
    effects, keeping its other effects in order with the grade after
    them. When the shot is part of the selection, every selected shot
    gets it. Either way it is one undoable step.
  - Copying a shot with no grade and pasting it removes grades.
- **Tests:**
  - In a window: three shots in order, a card click going to its shot,
    a grade copied and pasted (keeping a blur), pasting onto two
    selected shots, and one undo per paste.
  - Real media: a shot's picture and frame render in the background, and
    Refresh forgets them.

## Reading XMP sidecars (#732)

The recommended design, chosen 2026-12-30.

- **Read XMP Sidecar** sits beside Write XMP Sidecar in the Metadata panel
  (also the `metadata.read_sidecar` command). It reads `<name>.xmp`
  beside the selected media, whichever application wrote it.
- **The reverse of writing:**
  - `dc:description` → Description
  - `xmpDM:scene` → Scene
  - `prism:take`, else `xmpDM:takeNumber` → Take
  - `xmpDM:logComment` → Notes
  - `xmp:Label` → the label: Prism's colour names in any case, and
    Bridge's default labels (Select → Red, Second → Yellow, Approved →
    Green, Review → Blue, To Do → Violet). Other labels are ignored.
  - Prism's custom fields bag → the project's custom schema fields.
- **Merging.** A value the sidecar has replaces the field. A field the
  sidecar lacks keeps its value, and custom fields merge by name.
- **One step.** The read is one undoable step. When nothing would change,
  nothing is committed and the feedback says the fields already match.
  With no sidecar, one over 1 MB, or one that is not XML, the action says
  why.
- Unsaved edits in the panel are applied or reset first, as for Write. The
  panel's buttons wrap onto a second line in a narrow panel.
- **On import (#734)**, chosen 2026-12-30 as the recommended design:
  - Importing media gives each file with an `.xmp` beside it the
    sidecar's logging values, mapped the same way and in the import's
    own undo step. This covers File › Import, drag and drop, the Media
    Browser, and camera card import and ingest.
  - A missing, unreadable, oversized or invalid sidecar, or one with no
    logging values, changes nothing.
- **Tests:**
  - Prism's own sidecar round-trips.
  - Another application's sidecar merges, with a Bridge label and an
    unknown label.
  - In a window: the button reads a sidecar into the fields, a second
    read adds no step, and one undo takes it back.
  - Import: only a file with a readable sidecar gains a log, and undoing
    the import removes the asset and its log together.
