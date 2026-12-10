# Podcast Cleanup

Tightens a recorded conversation in an existing project:

- **Removes long shared silences.** A stretch is removed only when every
  audible audio track is silent at once, so one speaker's pause during the
  other's answer stays. Each removal keeps `padSeconds` of room tone on both
  sides, snaps to whole video frames, and closes the gap on every unlocked
  track (picture stays in sync). Silences touching a dissolve are left alone.
- **Fades every new cut** with `fadeSeconds` (default 20 ms) so edits do not
  click.
- **Levels each speaker** to `targetLufs` (EBU R128 integrated loudness) with
  track gain, capped at +12 dB. Set `level` to `false` to skip.

Silence detection uses FFmpeg's `silencedetect` at `thresholdDb` (default
-40 dB); only silences of at least `minSilence` seconds (default 1) count.
Everything happens in one undoable transaction. If `output` is set, the
cleaned sequence is also exported with `preset` (default `youtube-1080p`);
with `normaliseExport` set to `true` the exported mix is turned up or down as
a whole to `targetLufs`, never past a -1 dBTP true peak, and
`loudnessReport` (with `normaliseExport`) writes `<name>.loudness.txt` beside
the export with the measured loudness, true peak, range and gain.
`limitPeaks` (with `normaliseExport`) lets a true-peak limiter turn brief
peaks down, up to 12 dB, so speech reaches `targetLufs` instead of the -1
dBTP ceiling holding it back.
It needs every clip at normal speed and refuses a sequence with re-timed clips.

Permissions: `project.read`, `project.write`, `media.read`, `export.create`.

```sh
PRISM_FFMPEG=/path/to/ffmpeg PRISM_FFPROBE=/path/to/ffprobe \
prism-cli run-recipe --project episode.prism \
  --manifest recipes/podcast-cleanup/manifest.json \
  --inputs inputs.json --permissions permissions.json \
  --python /path/to/python3
```

with `inputs.json` such as `{"minSilence": 1.5, "output": "episode.mp4"}`.
