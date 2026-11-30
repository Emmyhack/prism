// Vertical Conversion: builds a 1080x1920 copy of a sequence whose video is
// scaled to cover the frame, then exports it with the vertical preset.
import {
  type ClipSnapshot, type SequenceSnapshot, type TrackSnapshot, emit, inputs, newId, probe, project,
} from "../../packages/prism-typescript-definitions/src/recipe.ts";
import type { Operation } from "../../packages/prism-typescript-definitions/src/index.ts";

interface Inputs { readonly sequence?: string; readonly output: string; readonly focus?: number; readonly name?: string }

const WIDTH = 1080;
const HEIGHT = 1920;
const params = inputs<Inputs>();
const focus = params.focus ?? 0;
if (!Number.isFinite(focus) || focus < -1 || focus > 1) throw new RangeError("focus must be from -1 (left) to 1 (right)");
const snapshot = project();
const source: SequenceSnapshot | undefined = params.sequence
  ? snapshot.sequences.find((sequence) => sequence.id === params.sequence || sequence.name === params.sequence)
  : snapshot.sequences[0];
if (!source) throw new Error(`sequence not found: ${params.sequence ?? "(first)"}`);

const sequenceId = newId();
const operations: Operation[] = [
  { type: "createSequence", id: sequenceId, name: params.name || `${source.name} · Vertical` },
  { type: "setSequenceCanvas", sequenceId, width: WIDTH, height: HEIGHT },
  { type: "setSequenceFrameRate", sequenceId, frameRate: source.frameRate },
];
const mediaPaths = new Map(snapshot.media.map((media) => [media.id, media.sourcePath]));
const coverScales = new Map<string, { cover: number; overflow: number }>();
const clipIds = new Map<string, string>();
// Keyframes that move or resize the picture would fight the cover framing.
const framingProperties = new Set(["positionX", "positionY", "scaleX", "scaleY"]);

/** Cover factor on top of Prism's fit-inside placement, and the horizontal overflow. */
function cover(mediaId: string): { cover: number; overflow: number } {
  const cached = coverScales.get(mediaId);
  if (cached) return cached;
  const path = mediaPaths.get(mediaId);
  if (!path) throw new Error(`media ${mediaId} is missing`);
  const media = probe(path);
  if (!media.width || !media.height) throw new Error(`video clip media has no picture: ${path}`);
  const fit = Math.min(WIDTH / media.width, HEIGHT / media.height);
  const fitted = { width: media.width * fit, height: media.height * fit };
  const factor = Math.max(WIDTH / fitted.width, HEIGHT / fitted.height);
  const result = { cover: factor, overflow: fitted.width * factor - WIDTH };
  coverScales.set(mediaId, result);
  return result;
}

function copyClip(track: TrackSnapshot, trackId: string, clip: ClipSnapshot): void {
  const id = newId();
  clipIds.set(clip.id, id);
  operations.push({
    type: "insertClip", sequenceId, trackId, id, mediaId: clip.mediaId,
    timelineStart: clip.timelineStart, sourceStart: clip.sourceStart, sourceDuration: clip.sourceDuration,
  });
  if (track.kind === "video") {
    const { cover: factor, overflow } = cover(clip.mediaId);
    const original = clip.transform;
    operations.push({
      type: "setClipTransform", sequenceId, trackId, clipId: id,
      transform: {
        ...original,
        scaleX: original.scaleX * factor,
        scaleY: original.scaleY * factor,
        // Positive focus shows more of the source's right side.
        positionX: -focus * overflow / 2,
        positionY: original.positionY * (HEIGHT / source!.height),
      },
    });
  } else if (clip.fadeIn.value !== 0 || clip.fadeOut.value !== 0) {
    operations.push({ type: "setClipFades", sequenceId, trackId, clipId: id, fadeIn: clip.fadeIn, fadeOut: clip.fadeOut });
  }
  for (const key of clip.keyframes) {
    if (track.kind === "video" && framingProperties.has(key.property)) continue;
    operations.push({
      type: "setClipKeyframe", sequenceId, trackId, clipId: id,
      property: key.property, time: key.time, value: key.value, interpolation: key.interpolation,
    });
  }
}

const lockedTracks: string[] = [];
for (const track of source.tracks) {
  const trackId = newId();
  operations.push({ type: "createTrack", sequenceId, id: trackId, kind: track.kind });
  for (const clip of track.clips) copyClip(track, trackId, clip);
  if (track.kind === "audio") {
    if (track.muted) operations.push({ type: "setTrackMuted", sequenceId, trackId, muted: true });
    if (track.gain !== 1) operations.push({ type: "setTrackGain", sequenceId, trackId, gain: track.gain });
    if (track.pan !== 0) operations.push({ type: "setTrackPan", sequenceId, trackId, pan: track.pan });
    if (track.solo) operations.push({ type: "setTrackSolo", sequenceId, trackId, solo: true });
  } else if (!track.visible) {
    operations.push({ type: "setTrackVisible", sequenceId, trackId, visible: false });
  }
  if (track.locked) lockedTracks.push(trackId);
}
for (const link of source.links) {
  operations.push({ type: "linkClips", sequenceId, linkId: newId(), clipIds: link.clipIds.map((id) => clipIds.get(id)!) });
}
for (const transition of source.transitions) {
  operations.push({
    type: "addTransition", sequenceId, id: newId(), outgoingClip: clipIds.get(transition.outgoingClip)!,
    incomingClip: clipIds.get(transition.incomingClip)!, duration: transition.duration,
    alignment: transition.alignment, kind: "dissolve",
  });
}
for (const marker of source.markers) operations.push({ type: "addMarker", sequenceId, id: newId(), time: marker.time, label: marker.label });
for (const title of source.titles) operations.push({ type: "addTitle", sequenceId, title: { ...title, id: newId() } });
if (source.masterGain !== 1) operations.push({ type: "setMasterGain", sequenceId, gain: source.masterGain });
for (const trackId of lockedTracks) operations.push({ type: "setTrackLocked", sequenceId, trackId, locked: true });

emit({
  operations,
  label: "Vertical Conversion",
  exportRequest: { sequenceId, output: params.output, preset: "vertical-1080x1920" },
});
