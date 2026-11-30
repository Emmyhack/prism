# YouTube Starter

Builds a new YouTube-ready sequence from an optional `intro`, a required `main`
and an optional `outro` video, in that order:

- each part becomes a linked picture/sound pair on one video and one audio
  track;
- an optional opening `title` shows for `titleSeconds` (default 3);
- `chapters` such as `Intro@0|Setup@42.5|Demo@95` become markers, timed from
  the start of `main`;
- the program's sound fades in and out over `fadeSeconds` (default 0.5);
- the sequence is exported to `output` with `preset` (`youtube-1080p`, the
  default, or `youtube-4k`).

Permissions: `project.read`, `project.write`, `media.import`, `media.read`,
`filesystem.read`, `export.create`.

```sh
PRISM_FFMPEG=/path/to/ffmpeg PRISM_FFPROBE=/path/to/ffprobe \
prism-cli run-recipe --project channel.prism \
  --manifest recipes/youtube-starter/manifest.json \
  --inputs inputs.json --permissions permissions.json \
  --node /path/to/node
```

with `inputs.json` such as
`{"main": "/videos/episode.mp4", "intro": "/videos/intro.mp4", "title": "Episode 12", "chapters": "Intro@0|Q&A@300", "output": "episode.mp4"}`.
