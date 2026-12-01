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

## Found by the automated Studio journey

`apps/studio/src/native_ui/journey_tests.rs` and `journey_more_tests.rs` do
all five projects: talking head, podcast, montage, screen-recorded tutorial
(zoom with scale keyframes, cut waiting time, step markers, a logo over the
whole video) and vertical short (Sequence › Frame Size › Vertical, keep two
moments, reframe by hand, bold title, 1080 × 1920 export). Below: the talking head; the
podcast lines up two speakers, solos, mutes and pans them, cuts dead air from
both in sync, fades the cuts, matches levels and exports audio over black; the
montage builds a sequence of clips and stills on music, adds beat markers,
inserts and overwrites from the Source monitor, slips, slides, duplicates,
copies and pastes, scales two clips together, adds a dissolve and a still
fade-in, and exports). The talking-head journey does the project
through Studio's UI with stand-in media (it runs inside the offscreen
workspace test: `PRISM_JOURNEYS=smoke` runs the talking-head journey, as CI
does on every push; `PRISM_JOURNEYS=all` runs all five, as the nightly
`journeys.yml` workflow does): import an H.265 intro, an
H.264 main take and an H.265 outro; cut a flub with Cmd-K and ripple delete;
add a dissolve, a title and a marker; put music on A2 from the start with fades
and -12 dB track gain; put a logo on V2 for 10 s, scaled into a corner with an
opacity fade-in; play; undo and redo; save and reopen; export 1080p H.264 and
check the file's video and audio lengths against the timeline. It passes.

| # | Friction | Severity | Status |
| --- | --- | --- | --- |
| 7 | Studio had no way to add or delete a track, so a second speaker or a logo track was impossible. | Blocker | Fixed: Add Video/Audio Track and Delete Track (Sequence menu, track header and empty-timeline right-click menus). |
| 8 | A clip could not move to another track. | Blocker | Fixed: drag it up or down, or Clip › Move Clip to Track Above/Below; moving past the top video or bottom audio track adds one. |
| 9 | Media could not be dragged from the Project panel onto the timeline. | Blocker (expected by every tester) | Fixed: drag shows the target track and time; release overwrites there. |
| 10 | A still image (logo) could not be made longer than the 5 s it is imported with: Apply Timing asked FFprobe for a duration a still does not have ("Source duration unavailable"). | Blocker | Fixed: stills have no length limit when trimming, as they already loop in playback and export. |
| 11 | Dropping media used the length already placed on the timeline as "the whole clip", which was short for trimmed media and failed for media not yet used. | Bug (found while fixing 10) | Fixed: the drop probes the file (stills: 5 s). |
| 12 | Podcast: Ripple Delete on clips selected on two tracks was refused ("works on one clip"), so dead air could not be cut from both speakers in sync. | Blocker | Fixed: ripple delete of a selection closes each clip's gap on its own track, in one undo step. |
| 13 | Podcast: an audio-only sequence could not be exported ("Add visible video clips"). | Blocker | Fixed: it exports over a black picture with the mixed audio. |
| 14 | Montage: a search typed earlier stayed active after opening or importing into a project, hiding the new media. | Friction | Fixed: opening, creating or importing clears the Project search. |
| 15 | Montage: media not on the timeline (never placed, or removed) could not be inserted or overwritten from the Source monitor ("no classified streams"). | Blocker | Fixed: Studio asks the file which streams it has when the timeline cannot tell. |
| 16 | Montage: slip, slide, roll and trim could push a clip past the end of its source file; the edit was accepted and the export failed later. | Blocker (export fails at the end) | Fixed: every edit is checked against each changed clip's file length before it is committed, with a message naming the file. An edit that reaches no further than before (a split, a move) is always allowed. |
| 17 | Montage: a dissolve was always 15 frames centred on the cut, so a clip starting or ending at its file's edge made the export fail later. | Blocker (export fails at the end) | Fixed: the dissolve fits the spare media (centred, starting or ending at the cut, shortened if needed); with none on either side it is refused with a hint to trim a few frames. |
| 18 | A dissolve between two clips that both start and end at their files' edges (untrimmed clips) was refused; other editors allow it by holding a frame. | Friction | Fixed: the dissolve starts at the cut and the export holds the outgoing clip's last frame while the incoming clip fades in (`crates/prism-export/tests/held_dissolve.rs` checks the pixels). The project contract is unchanged: transitions still may not reach before the incoming clip's first source frame. |
| 19 | Vertical short: the Vertical, Square and 4K export presets failed on any sequence, because export must match the sequence frame size and Studio had no way to change it. | Blocker | Fixed: Sequence › Frame Size (16:9, 4K, 9:16 vertical, 1:1 square) selects the matching preset; Export explains a mismatch before you start instead of failing. |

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
