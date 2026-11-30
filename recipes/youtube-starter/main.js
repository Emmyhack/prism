// YouTube Starter: intro + main + outro as linked A/V, an opening title,
// chapter markers, program fades, and a YouTube export.
import {
  Rational, emit, inputs, newId, probe,
} from "../../packages/prism-js-sdk/src/recipe.js";

const PRESETS = { "youtube-1080p": [1920, 1080], "youtube-4k": [3840, 2160] };

const params = inputs();
const preset = params.preset || "youtube-1080p";
const canvas = PRESETS[preset];
if (!canvas) throw new Error(`unsupported preset: ${preset}`);
const parts = [params.intro, params.main, params.outro].filter((path) => path);
if (!params.main) throw new Error("main is required");

const sequenceId = newId();
const videoTrack = newId();
const audioTrack = newId();
const operations = [
  { type: "createSequence", id: sequenceId, name: params.name || "YouTube Starter" },
  { type: "setSequenceCanvas", sequenceId, width: canvas[0], height: canvas[1] },
  { type: "createTrack", sequenceId, id: videoTrack, kind: "video" },
  { type: "createTrack", sequenceId, id: audioTrack, kind: "audio" },
];

let timeline = new Rational(0n);
let mainStart = null;
const audioClips = [];
for (const path of parts) {
  const media = probe(path);
  if (!media.hasVideo || !media.duration) throw new Error(`part must be a video with a duration: ${path}`);
  const mediaId = newId();
  operations.push({ type: "importMedia", id: mediaId, sourcePath: path });
  if (path === params.main && mainStart === null) mainStart = timeline;
  const videoClip = newId();
  const span = { timelineStart: timeline.toJSON(), sourceStart: { value: 0, timescale: 1 }, sourceDuration: media.duration.toJSON() };
  operations.push({ type: "insertClip", sequenceId, trackId: videoTrack, id: videoClip, mediaId, ...span });
  if (media.hasAudio) {
    const audioClip = newId();
    operations.push({ type: "insertClip", sequenceId, trackId: audioTrack, id: audioClip, mediaId, ...span });
    operations.push({ type: "linkClips", sequenceId, linkId: newId(), clipIds: [videoClip, audioClip] });
    audioClips.push({ id: audioClip, duration: media.duration });
  }
  timeline = timeline.add(media.duration);
}

// Chapters: "Label@seconds|Label@seconds", relative to the main video.
const chapters = String(params.chapters || "").split("|").map((entry) => entry.trim()).filter(Boolean);
for (const chapter of chapters) {
  const at = chapter.lastIndexOf("@");
  if (at <= 0) throw new Error(`chapter must look like Label@seconds: ${chapter}`);
  const time = mainStart.add(Rational.from(chapter.slice(at + 1).trim()));
  if (time.cmp(timeline) >= 0) throw new Error(`chapter is past the end: ${chapter}`);
  operations.push({ type: "addMarker", sequenceId, id: newId(), time: time.toJSON(), label: chapter.slice(0, at).trim() });
}

if (params.title) {
  const requested = Rational.from(params.titleSeconds ?? "3");
  const duration = requested.cmp(timeline) < 0 ? requested : timeline;
  operations.push({
    type: "addTitle", sequenceId,
    title: {
      id: newId(), text: params.title, fontFamily: "Helvetica", fontSize: Math.round(canvas[1] / 12),
      fontWeight: "bold", alignment: "center", fill: { red: 1, green: 1, blue: 1, alpha: 1 },
      stroke: { color: { red: 0, green: 0, blue: 0, alpha: 0.85 }, width: Math.max(2, Math.round(canvas[1] / 360)) },
      background: null, start: { value: 0, timescale: 1 }, duration: duration.toJSON(),
    },
  });
}

// Program fades: in on the first audio clip, out on the last.
const fade = Rational.from(params.fadeSeconds ?? "0.5");
if (audioClips.length > 0 && fade.cmp(0) > 0) {
  const fit = (clip, wanted) => (wanted.cmp(clip.duration) <= 0 ? wanted : clip.duration);
  const zero = { value: 0, timescale: 1 };
  const [first, last] = [audioClips[0], audioClips[audioClips.length - 1]];
  if (first === last) {
    // One clip carries both fades; each may use at most half of it.
    const half = first.duration.mul(new Rational(1n, 2n));
    const each = fade.cmp(half) <= 0 ? fade : half;
    operations.push({ type: "setClipFades", sequenceId, trackId: audioTrack, clipId: first.id, fadeIn: each.toJSON(), fadeOut: each.toJSON() });
  } else {
    operations.push({ type: "setClipFades", sequenceId, trackId: audioTrack, clipId: first.id, fadeIn: fit(first, fade).toJSON(), fadeOut: zero });
    operations.push({ type: "setClipFades", sequenceId, trackId: audioTrack, clipId: last.id, fadeIn: zero, fadeOut: fit(last, fade).toJSON() });
  }
}

emit({ operations, label: "YouTube Starter", exportRequest: { sequenceId, output: params.output, preset } });
