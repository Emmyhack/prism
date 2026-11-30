# Friction log (Task 11)

Task 11 asks for five real projects made in Prism (talking-head YouTube video,
podcast edit, vertical short, screen-recorded tutorial, music-backed montage),
with every friction point logged here and workflow blockers fixed before new
features. Those five projects need a person editing real footage in Studio;
they have **not** been done yet, so Task 11 is not complete.

What exists now is an automated run of the brief's section 2 alpha scenario on
real media (`apps/cli/tests/alpha_scenario.rs`, ignored; needs FFmpeg with
libx264 and libx265, FFprobe and Node). It imports H.264 and H.265 video, a WAV
music bed and a PNG image; builds two video and two audio tracks; cuts, adds a
dissolve, trims, moves, ripple-trims and duplicates; adds a title, a transform,
track gain, fades and opacity keyframes; plays the mix on a simulated device;
saves, reopens, undoes everything and redoes everything; exports 1080p H.264
whose audio matches the timeline mix (-66.3 dBFS null-test residual, 0.009 LU);
and runs the Vertical Conversion recipe on the result. It passes.

## Found by the automated alpha run

| # | Friction | Severity | Status |
| --- | --- | --- | --- |
| 1 | A still image with keyframes, or any still-image clip whose source start is not zero, exported as nothing: export cut keyframed clips into per-frame segments opened with `-ss`, and a still image has only frame zero. Preview frame decoding and continuous preview had the same seek. | Blocker (images vanish) | Fixed: `prism_media::is_still_image`; export opens stills with `-loop 1` (`prism-export/src/inputs.rs`), reference decoding reads frame zero, and continuous preview loops stills. Regression: unit tests plus the alpha run's pixel checks. |
| 2 | The recipe SDKs' `probe` crashed on still images, which have no container duration, so Vertical Conversion failed on any project with an image. | Blocker for recipes | Fixed in all three SDKs: `duration` is null/None for stills; YouTube Starter rejects stills as parts with a clear message. |

## Observed while building Tasks 8-10 (not yet fixed)

| # | Friction | Severity | Notes |
| --- | --- | --- | --- |
| 3 | Export and proxy generation hard-required GPL `libx264`, so an LGPL-only FFmpeg could not export. | Blocked distribution | Fixed in code: the first available approved H.264 encoder is used (VideoToolbox, Media Foundation, OpenH264); legal approval of ADR-012 decision 1 still pending. |
| 4 | There was no way to apply one transform to several clips at once. | Minor | Fixed: with a multiselection, Apply/Reset transform changes every selected video clip in one undoable step (audio clips are skipped). |
| 5 | Importing a PNG or JPEG in Studio failed with "has no valid duration": FFprobe reports no container duration for still images. | Blocker (images could not be imported in Studio) | Fixed: stills import as a 5-second video clip (trim like any clip); playback and export loop them for any length. Regression: unit test plus a real-PNG import test. |
| 6 | A recipe could return only one export, so a "social export pack" (several aspect ratios) needed several runs. | Minor | Fixed: recipes may return an `exports` list (up to eight); the new Social Export Pack recipe exports YouTube, vertical and square versions in one run. |

## To do with a person

Follow [`docs/development/DOGFOOD.md`](development/DOGFOOD.md): a step guide
and alpha checklist for each of the five projects, plus
`scripts/dogfood-media.sh` for stand-in media.

- Make the five Task 11 projects in Studio with real footage and log every
  friction point above this line, newest first, with the project it came from.
- Re-run the alpha scenario by hand in Studio (not just headless) and record
  where it is slower or less clear than the automated run.
