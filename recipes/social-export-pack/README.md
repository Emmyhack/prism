# Social Export Pack

Exports one sequence in up to three shapes in a single run:

| Format | Size | Preset |
| --- | --- | --- |
| `youtube` | 1920×1080 (or the sequence's own 3840×2160) | `youtube-1080p` / `youtube-4k` |
| `vertical` | 1080×1920 for Shorts, Reels and TikTok | `vertical-1080x1920` |
| `square` | 1080×1080 for feeds | `square-1080x1080` |

If the sequence already has a format's shape it is exported as it is;
otherwise a copy named `<name> · Vertical` (or `· Square`, `· YouTube`) is
built with every video clip scaled to cover the frame, keeping clips, links,
dissolves, markers, titles, fades, audio settings and frame rate (the same
reframing as Vertical Conversion). `focus` picks which part of an overflowing
picture stays visible: `-1` left, `0` centre (default), `1` right.

Files are written as `<outputPrefix>-<format>.mp4`. `formats` limits the set,
for example `"vertical,square"`. `sequence` names the source by name or ID
(default: the first sequence).

Permissions: `project.read`, `project.write`, `media.read`, `export.create`.

```sh
PRISM_FFMPEG=/path/to/ffmpeg PRISM_FFPROBE=/path/to/ffprobe \
prism-cli run-recipe --project channel.prism \
  --manifest recipes/social-export-pack/manifest.json \
  --inputs inputs.json --permissions permissions.json \
  --node /path/to/node
```

with `inputs.json` such as `{"outputPrefix": "/exports/episode-12"}`.
