# Dogfood guide (Task 11)

Task 11 is done when the brief's alpha scenario passes for real people making
real videos in Prism. Make the five projects below in Studio, with real
footage wherever you have it, and log every friction point in
[`docs/FRICTION.md`](../FRICTION.md) under "To do with a person" (newest first,
naming the project). Fix workflow blockers before adding features.

Something counts as friction if it made you stop, guess, redo work, leave
Prism, or distrust the result: a missing control, a confusing label, a slow
step, a wrong frame, a sync drift, a crash, an export that does not match what
you saw.

## Before you start

- Build and run Studio: `cargo run --release -p prism-studio` (set
  `PRISM_FFMPEG` and `PRISM_FFPROBE` if FFmpeg is not on `PATH`).
- No footage yet? `scripts/dogfood-media.sh <folder>` generates stand-in clips
  for every project (H.264 and H.265 video, voice-like audio, music, a logo
  PNG and a screen-recording-like clip). Stand-ins find mechanical problems;
  real footage finds the rest.
- Useful keys (Premiere preset): Space play/pause, J/K/L backward (picture
  only), stop and forward, ⌘/Ctrl K split at the
  playhead, Backspace ripple delete, M marker, ⌘/Ctrl C / X / V copy, cut and
  paste (overwrite), ⇧V paste insert, ⌘/Ctrl Z undo, ⇧⌘/Ctrl Z redo, V/A/C/T/B/Y/U/N
  select, track select forward, razor, trim, ripple edit, slip, slide and roll
  tools. I and O mark In and
  Out on the source, or on the sequence when Program or the Timeline has focus;
  ; lifts and ' extracts the marked sequence range.
- Recipes run from the CLI (`prism-cli run-recipe`, see each recipe's
  README). Try at least one per project where it fits.

For every project, also do the alpha checklist at the end.

## 1. Talking-head YouTube video

Build a 3-5 minute piece-to-camera video with an intro and an outro.

- Import the main take plus intro/outro clips (try one H.265 file).
- Cut out flubs with ⌘K and ripple delete; tighten pauses with ripple trims.
- Add a title over the opening and chapter markers (M) at topic changes.
- Add a dissolve between intro and main.
- Mixer tab: level the voice; add short fades at the start and end.
- Export with the YouTube 1080p preset; watch the whole file.
- Recipe to try: **YouTube Starter** (intro/main/outro, title, chapters).

## 2. Podcast edit

Two speakers on separate audio tracks (with or without video), 10+ minutes.

- Import each speaker's recording onto its own audio track and line them up.
- Use solo (S) and mute (M) per track to check each voice; pan them slightly
  apart in the Mixer.
- Remove dead air and false starts; keep both tracks in sync while editing.
- Add fades at cuts; set track gains so voices match.
- Export and listen for clicks, drift and level jumps.
- Recipe to try: **Podcast Cleanup** (shared-silence removal, cut fades,
  loudness levelling); compare its result with your manual edit.

## 3. Vertical short

A 30-60 second 9:16 short cut down from landscape footage.

- Start from a landscape sequence and switch it with Sequence › Frame Size ›
  1080 × 1920; pick the strongest moments.
- Try both routes: reframe by hand (clip transform: scale and position) and
  the **Vertical Conversion** recipe (adjust `focus` if the subject is off
  centre).
- Add a bold title and captions-style titles.
- Export with the vertical 1080×1920 preset and check on a phone.
- Recipe to try: **Social Export Pack** for YouTube, vertical and square in one
  run.

## 4. Screen-recorded tutorial

A 5-10 minute software walkthrough with voice-over.

- Import a long screen recording (real ones are often variable frame rate;
  note how Prism handles it) and a separate voice-over.
- Zoom into detail with clip transforms and opacity/scale keyframes.
- Cut out waiting time; use markers for steps.
- Add a logo image (PNG) on an upper video track for the whole video.
- Check text sharpness in preview and export.

## 5. Music-backed montage

A 1-2 minute montage of many short clips and stills cut to music.

- Import 20+ clips and photos plus a music track.
- Cut to the beat (markers on beats help); use insert, overwrite, slip and
  slide.
- Duplicate, copy and paste clips; select several and move or transform them
  together.
- Dissolves between some shots; keyframed opacity fades on stills.
- Music fades in and out; duck it under any spoken part with track gain.
- Export and check that cuts land on the beat in the file, not just in the
  preview.

## Alpha checklist (every project)

- [ ] Several video and audio tracks used.
- [ ] Cut, trim, ripple edit, move and duplicate all used.
- [ ] A transition, a title, a clip transform, an audio adjustment and a
      keyframe used.
- [ ] Playback stayed usable (note any stutter, drift or lag).
- [ ] Saved, closed Studio, reopened: timeline intact.
- [ ] Undo and redo across several steps worked.
- [ ] Exported 1080p H.264; the file matches the timeline and audio is in sync.
- [ ] Part of the work automated with a recipe or script.
- [ ] Every friction point logged in `docs/FRICTION.md`.

When all five projects pass the checklist with their blockers fixed, Task 11's
done condition is met; record that in `docs/FEATURE_STATUS.md`.
