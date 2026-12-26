# Performance baselines

## Task 0: 2026-11-25

Apple Silicon Mac, Darwin 27.2.0, debug build, Rust 1.94.1, Homebrew FFmpeg
9.0.2. The generated source is ten minutes of 1920x1080 30 fps H.264 plus 48 kHz
AAC. See `docs/BASELINE.md` for exact generation and reproduction commands.

| Operation | Cache/sample conditions | Result |
| --- | --- | ---: |
| Studio paused scrub, request to decoded frame | 10 seeks at one-minute intervals; subprocess path; warm build | median 96.736 ms, max 144.823 ms |
| FFplay SDL-dummy audio-master vs monotonic wall time | 599.910 seconds of clock progress | -5,447 ms (-0.90%) |
| Encoded A/V stream end delta | FFprobe, 600-second synthetic source | 0 ms |
| Headless Studio project summary | Small project, warm debug build, one run | 1.86 s |

Startup, import/probe, dropped frames, cache hit rate, memory, proxy generation,
waveform generation, export speed and autosave latency remain unmeasured. The
scrub result excludes UI event delivery and display scanout. The drift result is
from a dummy audio backend, not physical hardware.

## Task 8 native audio output: 2026-11-30

Apple Silicon Mac, Darwin 27.2.0, **release** build, MacBook Pro Speakers through
`cpal` 0.18.2 (CoreAudio), 48 kHz stereo `f32`. Reproduce with
`PRISM_AUDIO_DEVICE_TEST=1 PRISM_AUDIO_DRIFT_SECONDS=600 cargo test --release -p
prism-audio-output --test device -- --ignored --nocapture`. The session plays
silence through the full output path (output thread, lock-free ring, device
callback); the clock is frames handed to the device minus the latency `cpal`
reports.

| Measurement | Result |
| --- | ---: |
| Audio master clock vs monotonic time over 600.1 s | +3.86 ms (+0.0064%); worst sampled 3.862 ms |
| Reported output latency | 12.92 ms |
| Device callback size | 512 frames (10.7 ms); 56,312 callbacks |
| Steady-state underruns / backend errors | 0 / 0 |
| Ten-second run (debug build) | +0.08 ms drift, 0 underruns |

Compared with Task 0's FFplay SDL-dummy clock (-5,447 ms over ten minutes), the
native clock tracks the device's own sample clock; the residual is the audio
hardware crystal against the system clock, which is why picture follows audio.
This is one device on one machine; physical speaker/display sync is unmeasured.

## Task 7 Medium editing benchmark: 2026-11-30

Apple Silicon Mac, Darwin 27.2.0, **release** build. Reproduce with
`cargo test --release -p prism-persistence --test medium_benchmark -- --ignored --nocapture`.

The Medium project (brief section 8) is a ten-minute sequence on the default
1920x1080 canvas with 50 clips across 4 video and 6 audio tracks, built through
the command engine. Media paths are synthetic: editing, undo and save cost
depend on project structure, not decoded content. Each of 200 deterministic
edits (move, transform, trim) follows Studio's exact path: clone the project,
execute one transaction, `save_atomic`, keep the snapshot undo record, cap
history at 50. Three runs:

| Operation | Result (three runs) |
| --- | ---: |
| Clone + transaction, p95 | 0.024-0.026 ms |
| Clone + transaction, max | 0.036-0.042 ms |
| `save_atomic` per edit, p50 / p95 | 12.95-12.97 ms / 13.90-14.02 ms |
| `save_atomic` per edit, max | 16.94-21.76 ms |
| Undo / redo apply, max | <= 0.003 ms |
| Resident growth holding 50 undo snapshots | 1,024-1,392 KiB |
| Project open (`load`) | 0.61-0.63 ms |
| Project file size | 110,592 bytes |

50-step undo followed by 50-step redo restores the exact edited project state.

Decision: snapshot undo does **not** show a problem at Medium scale (well under
the 2 ms command budget and about 1.4 MiB for full history), so the brief's
condition for replacing it with inverse records is not met and it stays.

Risk: Studio runs `save_atomic` synchronously on the UI thread after every edit.
At about 14 ms p95 for Medium it consumes most of a 16 ms frame and will grow
with project size. Moving it off the UI thread is not part of Task 7.

## Animated title export: 2026-12-23

Issue #504, Apple M5 Pro, release build, FFmpeg 9.1. A 10 s credit roll of
40 lines of 48 px text with a 2 px stroke, exported at 1920x1080 and 30 fps
with nothing else in the sequence, took 6.37 s: every one of its 300 frames
differs and is drawn by the title renderer, kept as a lossless clip and
overlaid. Still titles are drawn once, as before, and frames of an animated
title that look the same as the one before (between its moves in and out)
are drawn once.

## Keyframed playback: 2026-12-23

Issue #503, Apple M5 Pro, release build, FFmpeg 9.1. Continuous Program
playback of a 1920x1080 30 fps H.264 clip on a 1920x1080 canvas, 25 steady
frames after the decoder opens (`keyframed_playback_frame_times_at_1080p` in
`apps/studio/src/native_ui/playback_motion_tests.rs`):

| Clip | First frame | Steady mean | Steady worst |
| --- | ---: | ---: | ---: |
| No keyframes | 110.1 ms | 10.2 ms | 12.2 ms |
| Position, scale, rotation and opacity keyframed | 110.1 ms | 18.6 ms | 21.9 ms |

Both stay inside the 33.3 ms budget of a 30 fps frame. The CPU second half of
the transform (`composite_clip_layer`) takes 8.5 ms for a scaled, rotated and
faded 1080p layer. For comparison, export renders the same keyframed clip at
about 8.5 fps (21 s for 6 s), because it builds one filter segment per frame.

## GPU frame compositing: 2026-12-25

Issue #509 part 1, Apple M5 Pro (Metal), release build. One 3840x2160 frame
of four layers: a full-frame picture, a 4K picture scaled to half and turned
10 degrees in Screen, a 1080p picture enlarged 1.2 times at 70% opacity, and
a 720p picture turned -30 degrees in Multiply
(`a_4k_frame_on_the_gpu_and_the_cpu` in `crates/prism-gpu/tests/parity.rs`,
mean of five frames):

| Renderer | Per frame |
| --- | ---: |
| GPU (`prism-gpu`), with upload and readback | 33.1 ms |
| CPU (`prism_gpu::render_cpu`) | 265.5 ms |

The GPU time includes uploading the four pictures (about 78 MB) and reading
the 33 MB canvas back. The two frames differ by at most 1/255 in any channel.

## GPU Program playback: 2026-12-25

Issue #509 part 2, Apple M5 Pro (Metal), release build. A 3840x2160 sequence
of four tracks of 4K H.264 (`testsrc2`): full frame; half size in Screen;
0.4 scale, turned 15 degrees at 80% opacity; 0.3 scale in Multiply. Each
track streams from its own `FFmpeg` decoder through Studio's Program
preview worker, and the stack is drawn without readback
(`four_k_four_track_playback` in
`apps/studio/src/native_ui/program_gpu_tests.rs`, mean of 59 frames after
the first):

| Stacking | Per frame | Frames per second |
| --- | ---: | ---: |
| GPU, into the Program texture | 49.4 ms | 20.2 |
| CPU (`prism_gpu::render_cpu`), the fallback | 255.9 ms | 3.9 |

**Corrected 2026-12-26 (#558).** These figures were taken while every
streamed track but one was frozen: all four streams shared one decoder slot,
so only the last decoder opened kept decoding. With every track decoding,
the same measurement gives:

| Stacking | Per frame | Frames per second |
| --- | ---: | ---: |
| GPU, into the Program texture | 70.1 ms | 14.3 |
| CPU (`prism_gpu::render_cpu`), the fallback | 271.4 ms | 3.7 |

Inside the worker, reading the four decoded 4K pictures took about 15 ms of
each frame. Uploading and stacking them on the GPU took about 21 ms. The
rest is the request and reply between the window and the worker.

## GPU playback of colour adjustment layers: 2026-12-26

Issue #556 part 2, Apple M5 Pro (Metal), release build. One 1920x1080
track of H.264 (`testsrc2`) under a colour adjustment layer (a warm Basic
Color), played through Studio's Program preview worker without readback
(`graded_1080p_playback` in
`apps/studio/src/native_ui/program_gpu_tests.rs`, mean of 29 frames after
the first):

| Grade | Per frame |
| --- | ---: |
| Still (one colour table, built once) | 6.3 ms |
| Temperature keyed (a new table every frame, built ahead) | 50.4 ms |

A keyed grade plays at about 20 fps at 1080p, limited by building a 48 MiB
table with `FFmpeg` for each frame on a few threads. For comparison, a
keyed vignette on the clip itself (`keyed_1080p_playback`) takes 22.4 ms.

## GPU export: 2026-12-25

Issue #509 part 3, Apple M5 Pro (Metal), release build. Three seconds at
3840x2160, 30 fps, from 4K H.264 (`testsrc2`) with a tone:
- V1: two clips with a half-second push.
- V2: the picture at half size in Screen.
- V3: 0.4 scale, moving and turning by keyframes at 70% opacity.
- A title over one second.

Exported to H.264 at 20 Mbit/s (`four_k_export_on_the_gpu_and_with_the_graph`
in `crates/prism-export/tests/gpu_export.rs`):

| Export | Time |
| --- | ---: |
| Standard (`FFmpeg` filter graph) | 28.2 s |
| Render on GPU | 9.7 s |

Both include the audio mix and the encode. At 320x180, every frame of the
GPU export is within 0.20/255 mean of the standard export in H.264, and
within 0.27 in ProRes HQ.

## Initial budgets

These are hypotheses, not achieved results:

| Operation | Phase 1 target |
| --- | ---: |
| In-memory single clip command p95 | < 2 ms |
| Timeline viewport input response p95 | < 16 ms |
| Warm cached 1080p frame seek p95 | < 50 ms |
| Script bridge overhead per batched command p95 | < 1 ms |

Representative fixtures will include short 1080p, long interview, mixed-rate,
4K multitrack, large library, effects-heavy, and long export projects.

## Task 1 playback spike: 2026-11-25

The feature-gated in-process decoder used the Task 0 ten-minute source, a 96 MiB
RGBA cache and four-frame prefetch. Full/Half/Quarter seek medians were 14.617,
17.423 and 12.339 ms; maxima were 19.134, 17.955 and 12.454 ms. A default-GOP
960x540 proxy measured 63.967 ms median and 120.813 ms maximum. Sequential 30 fps
p95 was 40.089/45.144/41.064/26.067 ms with 5/6/6/2 of 60 deadlines missed.
Retained cache bytes were bounded at 99,532,800 except Quarter at 54,432,000.
See `docs/decisions/ADR-013-library-backed-preview-decoding.md` for method,
limitations and the go recommendation.

## Corner pin drawn by Prism: 2026-12-25

Issue #546 part 2, Apple M5 Pro, release build. The output is the same as
`perspective`'s.

| 1920x1080 corner pin | Time |
| --- | ---: |
| Map, once per pin and size | 5.2 ms |
| Each frame, one core (`corner_pin_timing_at_1080p_in_prism`) | 17.6 ms |
| GPU playback of a corner-pinned clip (`corner_pinned_1080p_playback`) | 25 ms per frame |
| The same playback with the decoder's `geq` | 4.4 s per frame |

## Corner pin without `perspective`: 2026-12-25

Issue #539, Apple M5 Pro, FFmpeg 9.1. The corner pin's LGPL `geq`
expression against the GPL-only `perspective` filter it replaced. The output
is identical. One 1920x1080 RGBA frame, by
`corner_pin_timing_at_1080p` in `crates/prism-render/tests/lgpl_filters_ffmpeg.rs`:

| Filter | Time per frame |
| --- | ---: |
| `perspective` (GPL-only, no longer used) | 0.03 s |
| `geq` | 0.71–0.77 s |

Only a layer with a corner pin pays this.

Since #546 the sampling positions are worked out once, from the first
frame, into a map. Each later frame only reads the map and samples. The
output is unchanged. 1920x1080 RGBA, 30 frames, run with `-filter_complex`:

| Corner pin | Time per frame |
| --- | ---: |
| #539 `geq` | 0.93 s |
| #546 map once | 0.38 s |

## GPU playback of keyed effects: 2026-12-26

Issue #552, Apple M5 Pro, release build, a 1080p clip with a vignette
keyed across it (`keyed_1080p_playback`).

| Path | Time per frame |
| --- | ---: |
| One `FFmpeg` decode per frame, one at a time (the old fallback) | about 93 ms |
| One-frame decodes started ahead, composited on the GPU | 29.2 ms |
