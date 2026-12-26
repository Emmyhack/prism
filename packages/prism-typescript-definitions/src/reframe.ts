/**
 * Reframing: copies a sequence to a new canvas size with every video clip
 * scaled to cover the frame. Used by the Vertical Conversion and Social
 * Export Pack recipes. Erasable TypeScript only (runs under Node's type
 * stripping).
 */
import { type ClipSnapshot, type ProjectSnapshot, type SequenceSnapshot, type TrackSnapshot, newId, probe } from "./recipe.ts";
import type { Operation } from "./index.ts";

export interface ReframeOptions {
  readonly snapshot: ProjectSnapshot;
  readonly source: SequenceSnapshot;
  readonly width: number;
  readonly height: number;
  /** Which part of an overflowing picture stays visible: -1 left, 0 centre, 1 right. */
  readonly focus?: number;
  readonly name: string;
}

/** The new sequence's ID and the operations that build it. */
export interface Reframed {
  readonly sequenceId: string;
  readonly operations: Operation[];
}

// Keyframes that move or resize the picture would fight the cover framing.
const FRAMING_PROPERTIES = new Set(["positionX", "positionY", "scaleX", "scaleY"]);

/**
 * Copies `source` (clips with their speed, track state, links, dissolves, markers, titles,
 * fades, gain, pan, frame rate and non-framing keyframes) to a new
 * `width`x`height` sequence. Prism first fits each picture inside the
 * canvas, so the cover factor is applied on top of that fit.
 */
export function reframe(options: ReframeOptions): Reframed {
  const { snapshot, source, width, height } = options;
  const focus = options.focus ?? 0;
  if (!Number.isFinite(focus) || focus < -1 || focus > 1) throw new RangeError("focus must be from -1 (left) to 1 (right)");
  const sequenceId = newId();
  const operations: Operation[] = [
    { type: "createSequence", id: sequenceId, name: options.name },
    { type: "setSequenceCanvas", sequenceId, width, height },
    { type: "setSequenceFrameRate", sequenceId, frameRate: source.frameRate },
  ];
  const mediaPaths = new Map(snapshot.media.map((media) => [media.id, media.sourcePath]));
  const covers = new Map<string, { factor: number; overflow: number }>();
  const clipIds = new Map<string, string>();

  const cover = (mediaId: string): { factor: number; overflow: number } => {
    const cached = covers.get(mediaId);
    if (cached) return cached;
    const path = mediaPaths.get(mediaId);
    if (!path) throw new Error(`media ${mediaId} is missing`);
    const media = probe(path);
    if (!media.width || !media.height) throw new Error(`video clip media has no picture: ${path}`);
    const fit = Math.min(width / media.width, height / media.height);
    const fitted = { width: media.width * fit, height: media.height * fit };
    const factor = Math.max(width / fitted.width, height / fitted.height);
    const result = { factor, overflow: fitted.width * factor - width };
    covers.set(mediaId, result);
    return result;
  };

  const copyClip = (track: TrackSnapshot, trackId: string, clip: ClipSnapshot): void => {
    const id = newId();
    clipIds.set(clip.id, id);
    operations.push({
      type: "insertClip", sequenceId, trackId, id, mediaId: clip.mediaId,
      timelineStart: clip.timelineStart, sourceStart: clip.sourceStart, sourceDuration: clip.sourceDuration,
    });
    // Before keyframes and fades: their snapshot times are already at this speed.
    if (clip.speed && clip.speed.value !== clip.speed.timescale) {
      operations.push({ type: "setClipSpeed", sequenceId, trackId, clipId: id, speed: clip.speed });
    }
    if (clip.hold) operations.push({ type: "setClipHold", sequenceId, trackId, clipId: id, hold: clip.hold });
    if (clip.blendMode) operations.push({ type: "setClipBlendMode", sequenceId, trackId, clipId: id, mode: clip.blendMode });
    if (clip.frameSampling) operations.push({ type: "setClipFrameSampling", sequenceId, trackId, clipId: id, sampling: clip.frameSampling });
    if (clip.maintainPitch === false) operations.push({ type: "setClipMaintainPitch", sequenceId, trackId, clipId: id, maintain: false });
    if (clip.audioType) operations.push({ type: "setClipAudioType", sequenceId, trackId, clipId: id, audioType: clip.audioType });
    if (clip.effects?.length) operations.push({ type: "setClipEffects", sequenceId, trackId, clipId: id, effects: clip.effects });
    if (clip.audioEffects?.length) operations.push({ type: "setClipAudioEffects", sequenceId, trackId, clipId: id, effects: clip.audioEffects });
    if (track.kind === "video") {
      const { factor, overflow } = cover(clip.mediaId);
      const original = clip.transform;
      operations.push({
        type: "setClipTransform", sequenceId, trackId, clipId: id,
        transform: {
          ...original,
          scaleX: original.scaleX * factor,
          scaleY: original.scaleY * factor,
          // Positive focus shows more of the source's right side.
          positionX: -focus * overflow / 2,
          positionY: original.positionY * (height / source.height),
        },
      });
    } else if (clip.fadeIn.value !== 0 || clip.fadeOut.value !== 0) {
      operations.push({ type: "setClipFades", sequenceId, trackId, clipId: id, fadeIn: clip.fadeIn, fadeOut: clip.fadeOut });
    }
    for (const key of clip.keyframes) {
      if (track.kind === "video" && FRAMING_PROPERTIES.has(key.property)) continue;
      operations.push({
        type: "setClipKeyframe", sequenceId, trackId, clipId: id,
        property: key.property, time: key.time, value: key.value, interpolation: key.interpolation,
      });
    }
  };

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
      if (track.limiterDb !== undefined) operations.push({ type: "setTrackLimiter", sequenceId, trackId, ceilingDb: track.limiterDb });
      if (track.voice || track.ducking !== undefined) {
        operations.push({ type: "setTrackDucking", sequenceId, trackId, voice: track.voice ?? false, ducking: track.ducking ?? null });
      }
      if (track.stereoWidth !== undefined || track.invertPolarity) {
        operations.push({ type: "setTrackEffects", sequenceId, trackId, stereoWidth: track.stereoWidth ?? 1, invertPolarity: track.invertPolarity ?? false });
      }
      if (track.audioEffects?.length) operations.push({ type: "setTrackAudioEffects", sequenceId, trackId, effects: track.audioEffects });
    } else if (!track.visible) {
      operations.push({ type: "setTrackVisible", sequenceId, trackId, visible: false });
    }
    if (track.syncLocked === false) operations.push({ type: "setTrackSyncLock", sequenceId, trackId, syncLocked: false });
    if (track.locked) lockedTracks.push(trackId);
  }
  const mapped = (id: string): string => {
    const value = clipIds.get(id);
    if (!value) throw new Error(`clip ${id} was not copied`);
    return value;
  };
  for (const link of source.links) operations.push({ type: "linkClips", sequenceId, linkId: newId(), clipIds: link.clipIds.map(mapped) });
  for (const transition of source.transitions) {
    operations.push({
      type: "addTransition", sequenceId, id: newId(), outgoingClip: mapped(transition.outgoingClip),
      incomingClip: mapped(transition.incomingClip), duration: transition.duration, alignment: transition.alignment, kind: "dissolve",
    });
  }
  for (const marker of source.markers) {
    const id = newId();
    operations.push({ type: "addMarker", sequenceId, id, time: marker.time, label: marker.label });
    if (marker.comment) operations.push({ type: "setMarkerComment", markerId: id, comment: marker.comment });
    if (marker.duration) operations.push({ type: "setMarkerDuration", markerId: id, duration: marker.duration });
    // Keep the marker's colour; amber is the default and needs nothing.
    if (marker.color && marker.color !== "amber") operations.push({ type: "setMarkerColor", markerId: id, color: marker.color });
  }
  for (const title of source.titles) operations.push({ type: "addTitle", sequenceId, title: { ...title, id: newId() } });
  if (source.masterGain !== 1) operations.push({ type: "setMasterGain", sequenceId, gain: source.masterGain });
  for (const trackId of lockedTracks) operations.push({ type: "setTrackLocked", sequenceId, trackId, locked: true });
  return { sequenceId, operations };
}

/** The sequence named or identified by `wanted`, or the first one. */
export function findSequence(snapshot: ProjectSnapshot, wanted?: string): SequenceSnapshot {
  const source = wanted
    ? snapshot.sequences.find((sequence) => sequence.id === wanted || sequence.name === wanted)
    : snapshot.sequences[0];
  if (!source) throw new Error(`sequence not found: ${wanted || "(first)"}`);
  return source;
}
