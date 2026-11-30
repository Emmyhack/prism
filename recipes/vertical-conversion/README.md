# Vertical Conversion

Makes a 1080×1920 copy of a sequence for Shorts, Reels and TikTok, then exports
it with the `vertical-1080x1920` preset. The original sequence is unchanged.

- Every clip, track state, link, dissolve, marker, title, fade, audio gain and
  pan is copied to a new sequence named `<name> · Vertical` (or `name`).
- Video clips are scaled to cover the tall frame. `focus` picks which part of a
  wide picture stays visible: `-1` the left edge, `0` the centre (default),
  `1` the right edge.
- Position and scale keyframes are not copied, because they would fight the
  new framing; all other keyframes are.

`sequence` names the source by name or ID (default: the first sequence).

Permissions: `project.read`, `project.write`, `media.read`, `export.create`.

TypeScript recipes run directly on Node 23.6 or later, which strips types:

```sh
PRISM_FFMPEG=/path/to/ffmpeg PRISM_FFPROBE=/path/to/ffprobe \
prism-cli run-recipe --project channel.prism \
  --manifest recipes/vertical-conversion/manifest.json \
  --inputs inputs.json --permissions permissions.json \
  --node /path/to/node
```

with `inputs.json` such as `{"output": "short.mp4", "focus": 0.3}`.
