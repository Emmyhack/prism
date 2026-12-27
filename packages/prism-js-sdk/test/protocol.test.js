import assert from "node:assert/strict";
import test from "node:test";
import { RationalTime, effectProperty, audioEffect, setClipAudioEffects, setTrackAudioEffects, videoEffect, addLut, relinkLut, setAudioPlugin, setClipEffects, caption, addCaption, updateCaption, deleteCaption, replaceCaptions, addCaptionTrack, selectCaptionTrack, renameCaptionTrack, deleteCaptionTrack, showCaptionTrackWith, setCaptionTrackLanguage, CAPTION_STYLE_PRESETS, FONT_FAMILIES, captionStyleValue, setCaptionStyle, setCaptionTrackStyle, replaceTrackCaptions, addClipMarker, renameClipMarker, deleteClipMarker, setMarkerColor, setMarkerDuration, setMarkerComment, setSequenceFrameRate, setSequenceTimecode, setClipFades, setMasterGain, setTrackLimiter, setTrackDucking, setTrackEffects, setTrackGain, setTrackPan, setTrackSolo, addMarker, addTitle, addTransition, clipTransform, createSequence, renameSequence, duplicateSequence, nestSequence, addAdjustmentLayer, deleteSequence, createTrack, deleteTrack, moveClipToTrack, setClipHold, createMulticamSource, multicamAngle, removeMulticamSource, setMulticamSound, setClipAngle, setClipTimeRemap, timeRemapPoint, setClipBlendMode, setClipFrameSampling, setClipMaintainPitch, setTransitionStyle, setClipAudioType, setClipSource, setClipSpeed, deleteClip, deleteClipKeyframe, deleteClips, deleteMarker, deleteTitle, deleteTransition, duplicateClip, extractRange, importMedia, insertClip, insertEdit, liftRange, linkClips, moveClip, moveClips, overwriteEdit, pasteClips, recipeRequest, reorderTrack, rippleDelete, rippleDeleteClips, rippleDeleteGap, rippleTrim, rollEdit, setClipKeyframe, setClipTransform, setMediaProxy, setSequenceCanvas, setTrackLocked, setTrackMuted, setTrackSyncLock, setTrackVisible, slideEdit, slipClip, splitClip, transaction, trimClip, unlinkClips, updateTitle, setTitleStyle, setTitleAnimation, bezierEase } from "../src/index.js";

test("emits the shared exact-time transaction shape", () => {
  const request = transaction({
    requestId: "js-test",
    expectedRevision: 4,
    label: "Move opening clip",
    operations: [moveClip({
      sequenceId: "11111111-1111-4111-8111-111111111111",
      trackId: "22222222-2222-4222-8222-222222222222",
      clipId: "33333333-3333-4333-8333-333333333333",
      timelineStart: new RationalTime(1, 8),
    })],
  });
  assert.equal(request.apiVersion, "1");
  assert.deepEqual(request.operations[0].timelineStart, { value: 1, timescale: 8 });
});

test("rejects invalid transaction envelope fields", () => {
  assert.throws(() => transaction({ requestId: "x", expectedRevision: -1, label: "x", operations: [] }), /expectedRevision/);
  assert.throws(() => transaction({ requestId: "x", expectedRevision: 0, label: "x", operations: {} }), /operations/);
  assert.throws(() => transaction({ requestId: "x", expectedRevision: 0, label: "x", operations: [], dryRun: "yes" }), /dryRun/);
});

test("rejects invalid timebases", () => {
  assert.throws(() => new RationalTime(1, 0), TypeError);
});

test("emits the shared recipe request shape", () => {
  assert.deepEqual(
    recipeRequest({
      manifest: { id: "prism.example.recipe", apiVersion: 1 },
      inputs: { clipCount: 5 },
    }),
    {
      manifest: { id: "prism.example.recipe", apiVersion: 1 },
      inputs: { clipCount: 5 },
    },
  );
});

test("emits the remaining core clip operations", () => {
  const time = new RationalTime(1, 8);
  assert.equal(trimClip({ sequenceId: "s", trackId: "t", clipId: "c", timelineStart: time, sourceStart: time, sourceDuration: time }).type, "trimClip");
  assert.equal(splitClip({ sequenceId: "s", trackId: "t", clipId: "c", rightClipId: "r", timelinePosition: time }).type, "splitClip");
  assert.equal(deleteClip({ sequenceId: "s", trackId: "t", clipId: "c" }).type, "deleteClip");
  assert.deepEqual(slipClip({ sequenceId: "s", trackId: "t", clipId: "c", sourceDelta: new RationalTime(1, 2) }).sourceDelta, { value: 1, timescale: 2 });
  assert.deepEqual(rollEdit({ sequenceId: "s", trackId: "t", leftClipId: "a", rightClipId: "b", delta: new RationalTime(1, 2) }).delta, { value: 1, timescale: 2 });
  assert.deepEqual(slideEdit({ sequenceId: "s", trackId: "t", previousClipId: "a", clipId: "b", nextClipId: "c", delta: new RationalTime(1, 2) }).delta, { value: 1, timescale: 2 });
});

test("emits project-building operations", () => {
  const time = new RationalTime(0, 1);
  assert.equal(importMedia({ id: "m", sourcePath: "source.mp4" }).type, "importMedia");
  assert.equal(createSequence({ id: "s", name: "Main" }).type, "createSequence");
  assert.deepEqual(setSequenceCanvas({ sequenceId: "s", width: 1280, height: 720 }), { type: "setSequenceCanvas", sequenceId: "s", width: 1280, height: 720 });
  assert.equal(createTrack({ sequenceId: "s", id: "t", kind: "video" }).kind, "video");
  assert.deepEqual(deleteTrack({ sequenceId: "s", trackId: "t" }), { type: "deleteTrack", sequenceId: "s", trackId: "t" });
  assert.deepEqual(moveClipToTrack({ sequenceId: "s", clipId: "c", fromTrackId: "t1", toTrackId: "t2", timelineStart: new RationalTime(3, 2) }), { type: "moveClipToTrack", sequenceId: "s", clipId: "c", fromTrackId: "t1", toTrackId: "t2", timelineStart: { value: 3, timescale: 2 } });
  assert.throws(() => moveClipToTrack({ sequenceId: "s", clipId: "c", fromTrackId: "t1", toTrackId: "t2", timelineStart: 1.5 }), TypeError);
  assert.deepEqual(setClipSpeed({ sequenceId: "s", trackId: "t", clipId: "c", speed: new RationalTime(1, 2) }), { type: "setClipSpeed", sequenceId: "s", trackId: "t", clipId: "c", speed: { value: 1, timescale: 2 } });
  assert.throws(() => setClipSpeed({ sequenceId: "s", trackId: "t", clipId: "c", speed: 0.5 }), TypeError);
  assert.equal(insertClip({ sequenceId: "s", trackId: "t", id: "c", mediaId: "m", timelineStart: time, sourceStart: time, sourceDuration: new RationalTime(1, 1) }).type, "insertClip");
  const sourceSha256 = "a".repeat(64);
  assert.deepEqual(setMediaProxy({ mediaId: "m", proxyPath: "proxy.mp4", sourceSha256, sourceBytes: 42 }), { type: "setMediaProxy", mediaId: "m", proxyPath: "proxy.mp4", sourceSha256, sourceBytes: 42 });
  assert.deepEqual(setMediaProxy({ mediaId: "m", proxyPath: null }), { type: "setMediaProxy", mediaId: "m", proxyPath: null, sourceSha256: null, sourceBytes: null });
});

test("emits track lock operations", () => {
  assert.deepEqual(
    setTrackLocked({ sequenceId: "s", trackId: "t", locked: true }),
    { type: "setTrackLocked", sequenceId: "s", trackId: "t", locked: true },
  );
});

test("emits track reorder operations", () => {
  assert.deepEqual(
    reorderTrack({ sequenceId: "s", trackId: "t", destinationIndex: 2 }),
    { type: "reorderTrack", sequenceId: "s", trackId: "t", destinationIndex: 2 },
  );
});

test("emits track visibility and mute operations", () => {
  assert.deepEqual(setTrackVisible({ sequenceId: "s", trackId: "t", visible: false }), { type: "setTrackVisible", sequenceId: "s", trackId: "t", visible: false });
  assert.deepEqual(setTrackMuted({ sequenceId: "s", trackId: "t", muted: true }), { type: "setTrackMuted", sequenceId: "s", trackId: "t", muted: true });
});

test("emits marker operations", () => {
  const marker = addMarker({ sequenceId: "s", id: "m", time: new RationalTime(3, 2), label: "Beat" });
  assert.deepEqual(marker, { type: "addMarker", sequenceId: "s", id: "m", time: { value: 3, timescale: 2 }, label: "Beat" });
  assert.deepEqual(deleteMarker({ sequenceId: "s", markerId: "m" }), { type: "deleteMarker", sequenceId: "s", markerId: "m" });
});

test("emits validated title operations", () => {
  const title = { id: "x", text: "Prism", fontFamily: "Inter", fontSize: 64, fontWeight: "bold", alignment: "center", start: new RationalTime(1, 2), duration: new RationalTime(3, 1) };
  assert.equal(addTitle({ sequenceId: "s", title }).title.fill.alpha, 1);
  assert.equal(updateTitle({ sequenceId: "s", title }).type, "updateTitle");
  assert.deepEqual(deleteTitle({ sequenceId: "s", titleId: "x" }), { type: "deleteTitle", sequenceId: "s", titleId: "x" });
  assert.throws(() => addTitle({ sequenceId: "s", title: { ...title, fontSize: 0 } }), /fontSize/);
});

test("emits validated title style operations", () => {
  const plain = setTitleStyle({ sequenceId: "s", titleId: "x", style: {} });
  assert.deepEqual(plain.style, { italic: false, allCaps: false, underline: false, tracking: 0, leading: 1, offset: [0, 0] });
  const shadow = { color: { red: 0, green: 0, blue: 0, alpha: 0.75 }, distance: 6, angle: 45 };
  const styled = setTitleStyle({ sequenceId: "s", titleId: "x", style: { italic: true, tracking: 0.1, shadow } });
  assert.equal(styled.type, "setTitleStyle");
  assert.equal(styled.style.shadow.softness, 0);
  assert.throws(() => setTitleStyle({ sequenceId: "s", titleId: "x", style: { leading: 4 } }), /leading/);
  assert.throws(() => setTitleStyle({ sequenceId: "s", titleId: "x", style: { shadow: { ...shadow, distance: 500 } } }), /distance/);
});

test("emits validated title shapes", () => {
  const bar = { kind: "rectangle", center: [0.5, 0.8], size: [0.6, 0.1], fill: { red: 1, green: 1, blue: 1, alpha: 1 } };
  const ring = { kind: "ellipse", center: [0.2, 0.2], size: [0.1, 0.1], rotation: 15, stroke: { color: { red: 1, green: 0, blue: 0, alpha: 1 }, width: 3 } };
  const styled = setTitleStyle({ sequenceId: "s", titleId: "x", style: { shapes: [bar, ring] } });
  assert.deepEqual(styled.style.shapes[0], { kind: "rectangle", center: [0.5, 0.8], size: [0.6, 0.1], rotation: 0, cornerRadius: 0, opacity: 1, fill: bar.fill });
  assert.equal(styled.style.shapes[1].stroke.width, 3);
  assert.equal(setTitleStyle({ sequenceId: "s", titleId: "x", style: {} }).style.shapes, undefined);
  const style = (shape) => ({ sequenceId: "s", titleId: "x", style: { shapes: [shape] } });
  assert.throws(() => setTitleStyle(style({ ...bar, kind: "star" })), /kind/);
  assert.throws(() => setTitleStyle(style({ ...bar, size: [0, 0.1] })), /size/);
  assert.throws(() => setTitleStyle(style({ ...bar, cornerRadius: 0.8 })), /cornerRadius/);
  assert.throws(() => setTitleStyle(style({ ...bar, fill: null })), /fill/);
  assert.throws(() => setTitleStyle({ sequenceId: "s", titleId: "x", style: { shapes: Array(9).fill(bar) } }), /at most 8/);
  const rule = { kind: "line", center: [0.5, 0.9], size: [0.5, 0.01], stroke: ring.stroke, opacity: 0.5 };
  assert.equal(setTitleStyle(style(rule)).style.shapes[0].opacity, 0.5);
  assert.throws(() => setTitleStyle(style({ ...rule, stroke: null, fill: bar.fill })), /line needs a stroke/);
  assert.throws(() => setTitleStyle(style({ ...bar, opacity: 2 })), /opacity/);
});

test("emits validated title animations", () => {
  const half = new RationalTime(1, 2);
  const operation = setTitleAnimation({
    sequenceId: "s", titleId: "x",
    animation: { entrance: { kind: "slide", edge: "left", duration: half, ease: "easeOut" }, exit: { kind: "typewriter", unit: "word", duration: half }, motion: "roll" },
  });
  assert.deepEqual(operation, {
    type: "setTitleAnimation", sequenceId: "s", titleId: "x",
    animation: {
      motion: "roll",
      entrance: { kind: "slide", edge: "left", duration: { value: 1, timescale: 2 }, ease: "easeOut" },
      exit: { kind: "typewriter", unit: "word", duration: { value: 1, timescale: 2 }, ease: "linear" },
    },
  });
  assert.deepEqual(setTitleAnimation({ sequenceId: "s", titleId: "x" }).animation, { motion: "still" });
  const styled = setTitleStyle({ sequenceId: "s", titleId: "x", style: { animation: { motion: "crawl" } } });
  assert.equal(styled.style.animation.motion, "crawl");
  const animate = (animation) => setTitleAnimation({ sequenceId: "s", titleId: "x", animation });
  assert.throws(() => animate({ entrance: { kind: "slide", duration: half } }), /edge/);
  assert.throws(() => animate({ entrance: { kind: "fade", unit: "word", duration: half } }), /unit/);
  assert.throws(() => animate({ exit: { kind: "fade", duration: new RationalTime(61, 1) } }), /60 seconds/);
  assert.throws(() => animate({ motion: "spin" }), /motion/);
});

test("emits duplicate clip operation", () => {
  assert.equal(duplicateClip({ sequenceId: "s", trackId: "t", clipId: "c", newClipId: "d", timelineStart: new RationalTime(4, 1) }).type, "duplicateClip");
});

test("emits ripple delete operation", () => {
  assert.deepEqual(rippleDelete({ sequenceId: "s", trackId: "t", clipId: "c" }), { type: "rippleDelete", sequenceId: "s", trackId: "t", clipId: "c" });
});

test("emits validated clip transform operation", () => {
  const operation = setClipTransform({ sequenceId: "s", trackId: "t", clipId: "c", transform: { positionX: 80, opacity: 0.5 } });
  assert.equal(operation.type, "setClipTransform");
  assert.equal(operation.transform.scaleX, 1);
  assert.throws(() => clipTransform({ cropLeft: 0.5, cropRight: 0.5 }), /crop/);
});

test("emits validated keyframe operations", () => {
  const time = new RationalTime(1, 2);
  assert.equal(setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: "opacity", time, value: 0.5, interpolation: "easeInOut" }).interpolation, "easeInOut");
  assert.equal(deleteClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: "opacity", time }).type, "deleteClipKeyframe");
  assert.throws(() => setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: "bad", time, value: 1 }), /property/);
  const eased = setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: "opacity", time, value: 0.5, interpolation: bezierEase(0.6, 0.1, 0.3, 0.9) });
  assert.deepEqual(eased.interpolation, { bezier: { outX: 0.6, outY: 0.1, inX: 0.3, inY: 0.9 } });
  assert.throws(() => bezierEase(1.5, 0, 0, 1), RangeError);
  assert.throws(() => setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: "opacity", time, value: 1, interpolation: { bezier: { outX: 2 } } }), RangeError);
  assert.deepEqual(setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: effectProperty(1, 0), time, value: 0.5 }).property, { effect: { index: 1, setting: 0 } });
  assert.throws(() => effectProperty(-1, 0), RangeError);
  assert.throws(() => setClipKeyframe({ sequenceId: "s", trackId: "t", clipId: "c", property: { other: 1 }, time, value: 1 }), /property/);
});

test("emits transition operations", () => {
  assert.equal(addTransition({ sequenceId: "s", id: "x", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 2) }).alignment, "centered");
  assert.equal(addTransition({ sequenceId: "s", id: "x", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 2), alignment: "endAtCut" }).alignment, "endAtCut");
  assert.throws(() => addTransition({ sequenceId: "s", id: "x", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 2), alignment: "unknown" }), /alignment/);
  for (const kind of ["dipToBlack", "dipToWhite"]) {
    assert.equal(addTransition({ sequenceId: "s", id: "x", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 2), kind }).kind, kind);
  }
  assert.throws(() => addTransition({ sequenceId: "s", id: "x", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 2), kind: "dipToGrey" }), /kind/);
  assert.deepEqual(deleteTransition({ sequenceId: "s", transitionId: "x" }), { type: "deleteTransition", sequenceId: "s", transitionId: "x" });
});

test("emits validated link operations", () => {
  assert.deepEqual(linkClips({ sequenceId: "s", linkId: "l", clipIds: ["a", "b"] }), { type: "linkClips", sequenceId: "s", linkId: "l", clipIds: ["a", "b"] });
  assert.throws(() => linkClips({ sequenceId: "s", linkId: "l", clipIds: ["a"] }), /at least two/);
  assert.throws(() => linkClips({ sequenceId: "s", linkId: "l", clipIds: ["a", "a"] }), /distinct/);
  assert.deepEqual(unlinkClips({ sequenceId: "s", linkId: "l" }), { type: "unlinkClips", sequenceId: "s", linkId: "l" });
});

test("emits validated insert and overwrite edits", () => {
  const video = { trackId: "v", clipId: "p", mediaId: "m", sourceStart: new RationalTime(0, 1), sourceDuration: new RationalTime(1, 1) };
  const audio = { trackId: "a", clipId: "q", mediaId: "m", sourceStart: new RationalTime(0, 1), sourceDuration: new RationalTime(2, 2) };
  const insert = insertEdit({ sequenceId: "s", time: new RationalTime(2, 1), placements: [video, audio], splitIds: [{ clipId: "x", newClipId: "xr" }], splitLinkIds: [{ linkId: "l", newLinkId: "lr" }], linkId: "n" });
  assert.equal(insert.type, "insertEdit");
  assert.deepEqual(insert.placements[1].sourceDuration, { value: 2, timescale: 2 });
  assert.deepEqual(insert.splitLinkIds, [{ linkId: "l", newLinkId: "lr" }]);
  assert.equal(insert.linkId, "n");
  const overwrite = overwriteEdit({ sequenceId: "s", time: new RationalTime(0, 1), placements: [video] });
  assert.deepEqual(overwrite.splitIds, []);
  assert.equal("linkId" in overwrite, false);
  const longer = { ...audio, sourceDuration: new RationalTime(3, 1) };
  for (const placements of [[], [video, video], [video, longer]]) {
    assert.throws(() => overwriteEdit({ sequenceId: "s", time: new RationalTime(0, 1), placements }), RangeError);
  }
});

test("emits validated lift and extract ranges", () => {
  const lift = liftRange({ sequenceId: "s", trackIds: ["v", "a"], start: new RationalTime(1, 2), end: new RationalTime(3, 1), splitIds: [{ clipId: "c", newClipId: "ct" }] });
  assert.equal(lift.type, "liftRange");
  assert.deepEqual(lift.trackIds, ["v", "a"]);
  assert.deepEqual(lift.splitIds, [{ clipId: "c", newClipId: "ct" }]);
  assert.equal(extractRange({ sequenceId: "s", trackIds: ["v"], start: new RationalTime(0, 1), end: new RationalTime(1, 1) }).type, "extractRange");
  for (const [trackIds, start, end] of [[[], 0, 1], [["v", "v"], 0, 1], [["v"], 2, 1], [["v"], 1, 1]]) {
    assert.throws(() => liftRange({ sequenceId: "s", trackIds, start: new RationalTime(start, 1), end: new RationalTime(end, 1) }), RangeError);
  }
});

test("emits validated paste clips", () => {
  const payload = { version: 1, clips: [{ sourceId: "c" }, { sourceId: "d" }], links: [{ sourceId: "l", clipIds: ["c", "d"] }] };
  const clipIds = [{ clipId: "c", newClipId: "c2" }, { clipId: "d", newClipId: "d2" }];
  const linkIds = [{ linkId: "l", newLinkId: "l2" }];
  const paste = pasteClips({ sequenceId: "s", payload, time: new RationalTime(5, 1), baseTrackId: "t", mode: "insert", clipIds, linkIds });
  assert.equal(paste.type, "pasteClips");
  assert.deepEqual(paste.linkIds, linkIds);
  assert.equal(paste.payload, payload);
  const base = { sequenceId: "s", payload, time: new RationalTime(5, 1), baseTrackId: "t", mode: "insert", clipIds, linkIds };
  assert.throws(() => pasteClips({ ...base, mode: "replace" }), TypeError);
  assert.throws(() => pasteClips({ ...base, clipIds: clipIds.slice(1) }), RangeError);
  assert.throws(() => pasteClips({ ...base, linkIds: [] }), RangeError);
  assert.throws(() => pasteClips({ ...base, payload: { ...payload, version: 2 } }), RangeError);
});

test("emits linked split and duplicate ids", () => {
  const split = splitClip({ sequenceId: "s", trackId: "t", clipId: "c", rightClipId: "r", timelinePosition: new RationalTime(1, 1), linkedIds: [{ clipId: "a", newClipId: "ar" }], newLinkId: "l2" });
  assert.deepEqual(split.linkedIds, [{ clipId: "a", newClipId: "ar" }]);
  assert.equal(split.newLinkId, "l2");
  const plain = duplicateClip({ sequenceId: "s", trackId: "t", clipId: "c", newClipId: "d", timelineStart: new RationalTime(4, 1) });
  assert.equal("linkedIds" in plain, false);
  assert.equal("newLinkId" in plain, false);
  assert.throws(() => duplicateClip({ sequenceId: "s", trackId: "t", clipId: "c", newClipId: "d", timelineStart: new RationalTime(4, 1), linkedIds: [{ clipId: "a", newClipId: "x" }, { clipId: "a", newClipId: "y" }] }), /named once/);
});

test("emits validated ripple trim", () => {
  assert.deepEqual(rippleTrim({ sequenceId: "s", trackId: "t", clipId: "c", edge: "end", delta: new RationalTime(-1, 30) }), { type: "rippleTrim", sequenceId: "s", trackId: "t", clipId: "c", edge: "end", delta: { value: -1, timescale: 30 } });
  assert.throws(() => rippleTrim({ sequenceId: "s", trackId: "t", clipId: "c", edge: "middle", delta: new RationalTime(1, 30) }), /edge/);
  assert.throws(() => rippleTrim({ sequenceId: "s", trackId: "t", clipId: "c", edge: "start", delta: new RationalTime(0, 30) }), /non-zero/);
});

test("emits validated group operations", () => {
  const clips = [{ trackId: "t", clipId: "a" }, { trackId: "u", clipId: "b" }];
  assert.deepEqual(moveClips({ sequenceId: "s", clips, delta: new RationalTime(-1, 2) }), { type: "moveClips", sequenceId: "s", clips, delta: { value: -1, timescale: 2 } });
  assert.deepEqual(deleteClips({ sequenceId: "s", clips }), { type: "deleteClips", sequenceId: "s", clips });
  assert.throws(() => deleteClips({ sequenceId: "s", clips: [] }), /at least one/);
  assert.throws(() => moveClips({ sequenceId: "s", clips: [clips[0], clips[0]], delta: new RationalTime(1, 1) }), /distinct/);
});

test("emits validated audio controls", () => {
  assert.deepEqual(setTrackGain({ sequenceId: "s", trackId: "t", gain: 0.5 }), { type: "setTrackGain", sequenceId: "s", trackId: "t", gain: 0.5 });
  assert.deepEqual(setTrackPan({ sequenceId: "s", trackId: "t", pan: -1 }), { type: "setTrackPan", sequenceId: "s", trackId: "t", pan: -1 });
  assert.deepEqual(setTrackLimiter({ sequenceId: "s", trackId: "t", ceilingDb: null }), { type: "setTrackLimiter", sequenceId: "s", trackId: "t", ceilingDb: null });
  assert.throws(() => setTrackLimiter({ sequenceId: "s", trackId: "t", ceilingDb: 1 }), /ceilingDb/);
  assert.deepEqual(setTrackDucking({ sequenceId: "s", trackId: "t", ducking: { depthDb: 18 } }), { type: "setTrackDucking", sequenceId: "s", trackId: "t", voice: false, ducking: { depthDb: 18, thresholdDb: -40, fadeMs: 250 } });
  assert.deepEqual(setTrackDucking({ sequenceId: "s", trackId: "t", voice: true }), { type: "setTrackDucking", sequenceId: "s", trackId: "t", voice: true, ducking: null });
  assert.throws(() => setTrackDucking({ sequenceId: "s", trackId: "t", voice: true, ducking: {} }), /voice/);
  assert.throws(() => setTrackDucking({ sequenceId: "s", trackId: "t", ducking: { fadeMs: 5 } }), /fadeMs/);
  assert.deepEqual(setTrackEffects({ sequenceId: "s", trackId: "t", stereoWidth: 1.5, invertPolarity: true }), { type: "setTrackEffects", sequenceId: "s", trackId: "t", stereoWidth: 1.5, invertPolarity: true });
  assert.throws(() => setTrackEffects({ sequenceId: "s", trackId: "t", stereoWidth: 3, invertPolarity: false }), /stereoWidth/);
  assert.deepEqual(setTrackSolo({ sequenceId: "s", trackId: "t", solo: true }), { type: "setTrackSolo", sequenceId: "s", trackId: "t", solo: true });
  assert.deepEqual(setClipFades({ sequenceId: "s", trackId: "t", clipId: "c", fadeIn: new RationalTime(1, 2), fadeOut: new RationalTime(0, 1) }), { type: "setClipFades", sequenceId: "s", trackId: "t", clipId: "c", fadeIn: { value: 1, timescale: 2 }, fadeOut: { value: 0, timescale: 1 } });
  assert.deepEqual(setMasterGain({ sequenceId: "s", gain: 4 }), { type: "setMasterGain", sequenceId: "s", gain: 4 });
  for (const gain of [4.5, -0.1, Number.NaN, "1"]) assert.throws(() => setTrackGain({ sequenceId: "s", trackId: "t", gain }), /gain/);
  assert.throws(() => setTrackPan({ sequenceId: "s", trackId: "t", pan: 1.5 }), /pan/);
  assert.throws(() => setTrackSolo({ sequenceId: "s", trackId: "t", solo: 1 }), /solo/);
  assert.throws(() => setClipFades({ sequenceId: "s", trackId: "t", clipId: "c", fadeIn: new RationalTime(-1, 2), fadeOut: new RationalTime(0, 1) }), /negative/);
});

test("emits sequence frame rate", () => {
  assert.deepEqual(setSequenceFrameRate({ sequenceId: "s", frameRate: new RationalTime(24, 1) }), { type: "setSequenceFrameRate", sequenceId: "s", frameRate: { value: 24, timescale: 1 } });
  assert.throws(() => setSequenceFrameRate({ sequenceId: "s", frameRate: { value: 24, timescale: 1 } }), /RationalTime/);
  assert.deepEqual(setSequenceTimecode({ sequenceId: "s", dropFrame: true }), { type: "setSequenceTimecode", sequenceId: "s", dropFrame: true });
  assert.throws(() => setSequenceTimecode({ sequenceId: "s", dropFrame: "yes" }), TypeError);
});

test("emits sync-lock and one-step ripple delete of a selection", () => {
  assert.deepEqual(setTrackSyncLock({ sequenceId: "s", trackId: "t", syncLocked: false }), { type: "setTrackSyncLock", sequenceId: "s", trackId: "t", syncLocked: false });
  assert.throws(() => setTrackSyncLock({ sequenceId: "s", trackId: "t", syncLocked: 0 }), TypeError);
  const clips = [{ trackId: "t", clipId: "a" }, { trackId: "u", clipId: "b" }];
  assert.deepEqual(rippleDeleteClips({ sequenceId: "s", clips }), { type: "rippleDeleteClips", sequenceId: "s", clips });
  assert.throws(() => rippleDeleteClips({ sequenceId: "s", clips: [] }), /at least one/);
  assert.deepEqual(rippleDeleteGap({ sequenceId: "s", trackId: "t", start: new RationalTime(1, 1), end: new RationalTime(5, 2) }), { type: "rippleDeleteGap", sequenceId: "s", trackId: "t", start: { value: 1, timescale: 1 }, end: { value: 5, timescale: 2 } });
  assert.throws(() => rippleDeleteGap({ sequenceId: "s", trackId: "t", start: new RationalTime(2, 1), end: new RationalTime(2, 1) }), /before its end/);
});

test("emits clip marker operations", () => {
  assert.deepEqual(addClipMarker({ id: "m1", mediaId: "media", time: new RationalTime(3, 2), label: "Laugh" }), { type: "addClipMarker", id: "m1", mediaId: "media", time: { value: 3, timescale: 2 }, label: "Laugh" });
  assert.throws(() => addClipMarker({ id: "m1", mediaId: "media", time: 1.5, label: "Laugh" }), TypeError);
  assert.throws(() => addClipMarker({ id: "m1", mediaId: "media", time: new RationalTime(0, 1), label: " " }), TypeError);
  assert.deepEqual(renameClipMarker({ markerId: "m1", label: "Big" }), { type: "renameClipMarker", markerId: "m1", label: "Big" });
  assert.deepEqual(deleteClipMarker({ markerId: "m1" }), { type: "deleteClipMarker", markerId: "m1" });
  assert.deepEqual(setMarkerColor({ markerId: "m1", color: "green" }), { type: "setMarkerColor", markerId: "m1", color: "green" });
  assert.throws(() => setMarkerColor({ markerId: "m1", color: "orange" }), RangeError);
  assert.deepEqual(setMarkerDuration({ markerId: "m1", duration: new RationalTime(3, 2) }), {
    type: "setMarkerDuration", markerId: "m1", duration: { value: 3, timescale: 2 }
  });
  assert.deepEqual(setMarkerComment({ markerId: "m1", comment: "Keep" }), {
    type: "setMarkerComment", markerId: "m1", comment: "Keep"
  });
  assert.throws(() => setMarkerComment({ markerId: "m1", comment: "é".repeat(2049) }), RangeError);
  assert.throws(() => setMarkerDuration({ markerId: "m1", duration: new RationalTime(-1, 2) }), RangeError);
});

test("emits frame hold and its release", () => {
  assert.deepEqual(setClipHold({ sequenceId: "s", trackId: "t", clipId: "c", hold: new RationalTime(3, 2) }), { type: "setClipHold", sequenceId: "s", trackId: "t", clipId: "c", hold: { value: 3, timescale: 2 } });
  assert.equal(setClipHold({ sequenceId: "s", trackId: "t", clipId: "c", hold: null }).hold, null);
  assert.throws(() => setClipHold({ sequenceId: "s", trackId: "t", clipId: "c", hold: 1.5 }), TypeError);
  assert.deepEqual(createMulticamSource({ id: "m", name: "Interview", angles: [multicamAngle("a"), multicamAngle("b", new RationalTime(3, 2))] }), { type: "createMulticamSource", id: "m", name: "Interview", angles: [{ mediaId: "a", delay: { value: 0, timescale: 1 } }, { mediaId: "b", delay: { value: 3, timescale: 2 } }] });
  assert.equal(createMulticamSource({ id: "m", name: "I", angles: [multicamAngle("a"), multicamAngle("b")], soundAngle: 1 }).soundAngle, 1);
  assert.throws(() => createMulticamSource({ id: "m", name: "I", angles: [multicamAngle("a")] }), RangeError);
  assert.throws(() => createMulticamSource({ id: "m", name: "I", angles: [multicamAngle("a"), multicamAngle("b")], soundAngle: 2 }), RangeError);
  assert.throws(() => multicamAngle("a", new RationalTime(-1, 1)), RangeError);
  assert.deepEqual(removeMulticamSource({ id: "m" }), { type: "removeMulticamSource", id: "m" });
  assert.deepEqual(setMulticamSound({ id: "m", soundAngle: null }), { type: "setMulticamSound", id: "m", soundAngle: null });
  assert.deepEqual(setClipAngle({ sequenceId: "s", trackId: "t", clipId: "c", multicamId: "m", angle: 1 }), { type: "setClipAngle", sequenceId: "s", trackId: "t", clipId: "c", multicamId: "m", angle: 1 });
  assert.throws(() => setClipAngle({ sequenceId: "s", trackId: "t", clipId: "c", multicamId: "m", angle: 9 }), RangeError);
  assert.deepEqual(setClipBlendMode({ sequenceId: "s", trackId: "t", clipId: "c", mode: "screen" }), { type: "setClipBlendMode", sequenceId: "s", trackId: "t", clipId: "c", mode: "screen" });
  assert.throws(() => setClipBlendMode({ sequenceId: "s", trackId: "t", clipId: "c", mode: "dissolve" }), TypeError);
  assert.deepEqual(setClipFrameSampling({ sequenceId: "s", trackId: "t", clipId: "c", sampling: "blend" }), { type: "setClipFrameSampling", sequenceId: "s", trackId: "t", clipId: "c", sampling: "blend" });
  assert.throws(() => setClipFrameSampling({ sequenceId: "s", trackId: "t", clipId: "c", sampling: "smooth" }), TypeError);
  assert.deepEqual(setClipMaintainPitch({ sequenceId: "s", trackId: "t", clipId: "c", maintain: false }), { type: "setClipMaintainPitch", sequenceId: "s", trackId: "t", clipId: "c", maintain: false });
  assert.throws(() => setClipMaintainPitch({ sequenceId: "s", trackId: "t", clipId: "c", maintain: "no" }), TypeError);
  assert.deepEqual(setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "wipe", direction: "up", softness: 20 }), { type: "setTransitionStyle", sequenceId: "s", transitionId: "x", kind: "wipe", direction: "up", softness: 20 });
  assert.deepEqual(setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "push" }), { type: "setTransitionStyle", sequenceId: "s", transitionId: "x", kind: "push" });
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "dipToBlack", direction: "left" }), TypeError);
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "wipe", softness: 51 }), TypeError);
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "constantPower" }), TypeError);
  assert.deepEqual(setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "irisRound", softness: 10 }), { type: "setTransitionStyle", sequenceId: "s", transitionId: "x", kind: "irisRound", softness: 10 });
  assert.deepEqual(setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "dipToColor", color: "#0A80C8" }), { type: "setTransitionStyle", sequenceId: "s", transitionId: "x", kind: "dipToColor", color: "#0a80c8" });
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "clockWipe", direction: "up" }), TypeError);
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "dipToBlack", color: "#ffffff" }), TypeError);
  assert.throws(() => setTransitionStyle({ sequenceId: "s", transitionId: "x", kind: "dipToColor", color: "teal" }), TypeError);
  assert.equal(addTransition({ sequenceId: "s", id: "t", outgoingClip: "a", incomingClip: "b", duration: new RationalTime(1, 1), kind: "irisBox" }).kind, "irisBox");
  assert.deepEqual(setClipAudioType({ sequenceId: "s", trackId: "t", clipId: "c", audioType: "dialogue" }), { type: "setClipAudioType", sequenceId: "s", trackId: "t", clipId: "c", audioType: "dialogue" });
  assert.deepEqual(setClipAudioType({ sequenceId: "s", trackId: "t", clipId: "c" }), { type: "setClipAudioType", sequenceId: "s", trackId: "t", clipId: "c", audioType: null });
  assert.throws(() => setClipAudioType({ sequenceId: "s", trackId: "t", clipId: "c", audioType: "speech" }), TypeError);
});

test("emits setClipSource", () => {
  assert.deepEqual(setClipSource({ sequenceId: "s", trackId: "t", clipId: "c", mediaId: "m", sourceStart: new RationalTime(7, 1) }), { type: "setClipSource", sequenceId: "s", trackId: "t", clipId: "c", mediaId: "m", sourceStart: { value: 7, timescale: 1 } });
  assert.throws(() => setClipSource({ sequenceId: "s", trackId: "t", clipId: "c", mediaId: "m", sourceStart: 7 }), TypeError);
});

test("emits clip effect operations", () => {
  const effects = [
    videoEffect("basicColor", { exposure: 0.5 }),
    videoEffect("gaussianBlur", { radius: 12 }, { enabled: false }),
    videoEffect("blackAndWhite"),
  ];
  assert.deepEqual(setClipEffects({ sequenceId: "s", trackId: "t", clipId: "c", effects }), {
    type: "setClipEffects", sequenceId: "s", trackId: "t", clipId: "c", effects: [
      { type: "basicColor", enabled: true, exposure: 0.5 },
      { type: "gaussianBlur", enabled: false, radius: 12 },
      { type: "blackAndWhite", enabled: true },
    ],
  });
  assert.deepEqual(setClipEffects({ sequenceId: "s", trackId: "t", clipId: "c", effects: [] }).effects, []);
  assert.throws(() => videoEffect("glow"), TypeError);
  assert.deepEqual(videoEffect("tone", { shadows: 0.5 }), { type: "tone", enabled: true, shadows: 0.5 });
  assert.throws(() => videoEffect("tone", { whites: 2 }), RangeError);
  assert.deepEqual(videoEffect("hueSaturation", { reds: { saturation: -1 } }), { type: "hueSaturation", enabled: true, reds: { hue: 0, saturation: -1, luminance: 0 } });
  assert.throws(() => videoEffect("hueSaturation", { pinks: {} }), TypeError);
  assert.deepEqual(videoEffect("hslSecondary", { keyHue: 240, hue: 30 }), { type: "hslSecondary", enabled: true, keyHue: 240, hue: 30 });
  assert.throws(() => videoEffect("hslSecondary", { range: 0 }), RangeError);
  assert.deepEqual(videoEffect("antiFlicker", { amount: 0.5 }), { type: "antiFlicker", enabled: true, amount: 0.5 });
  assert.deepEqual(videoEffect("cornerPin", { corners: [0, 0, 1, 0, 0, 1, 0.9, 0.9] }), { type: "cornerPin", enabled: true, corners: [0, 0, 1, 0, 0, 1, 0.9, 0.9] });
  assert.deepEqual(videoEffect("tint", { white: [1, 0.8, 0.6] }), { type: "tint", enabled: true, white: [1, 0.8, 0.6] });
  assert.deepEqual(videoEffect("crop", { left: 0.25 }), { type: "crop", enabled: true, left: 0.25 });
  assert.deepEqual(videoEffect("emboss"), { type: "emboss", enabled: true });
  assert.throws(() => videoEffect("cornerPin", { corners: [0, 0] }), /8 numbers/);
  assert.throws(() => videoEffect("posterize", { levels: 1 }), /from 2 to 32/);
  assert.deepEqual(videoEffect("colourMatch", { gain: [2, 1, 1] }), { type: "colourMatch", enabled: true, gain: [2, 1, 1] });
  assert.throws(() => videoEffect("colourMatch", { gain: [9, 1, 1] }), RangeError);
  assert.throws(() => videoEffect("colourMatch", { offset: [0, 0] }), TypeError);
  assert.throws(() => videoEffect("hueSaturation", { reds: { hue: 200 } }), RangeError);
  assert.deepEqual(videoEffect("shapedVignette", { feather: 0.2 }), { type: "shapedVignette", enabled: true, feather: 0.2 });
  assert.throws(() => videoEffect("shapedVignette", { amount: 2 }), RangeError);
  assert.deepEqual(videoEffect("mask", { width: 1.5, invert: 1 }), { type: "mask", enabled: true, width: 1.5, invert: 1 });
  assert.throws(() => videoEffect("mask", { width: 3 }), RangeError);
  assert.deepEqual(videoEffect("mask", { width: 0.5 }, { limitsNext: true }), { type: "mask", enabled: true, width: 0.5, limitsNext: true });
  assert.throws(() => videoEffect("blackAndWhite", {}, { limitsNext: true }), /mask or pathMask/);
  assert.throws(() => videoEffect("mask", {}, { limitsNext: "yes" }), /boolean/);
  const triangle = [{ x: 0.1, y: 0.1 }, { x: 0.9, y: 0.1, outY: 0.25 }, { x: 0.5, y: 0.9 }];
  assert.deepEqual(videoEffect("pathMask", { points: triangle, feather: 0.1 }), { type: "pathMask", enabled: true, points: triangle, feather: 0.1 });
  assert.throws(() => videoEffect("pathMask", { points: triangle.slice(0, 2) }), TypeError);
  assert.throws(() => videoEffect("pathMask", { points: [...triangle.slice(0, 2), { x: 3, y: 0 }] }), RangeError);
  assert.throws(() => videoEffect("pathMask", { points: triangle, feather: 0.6 }), RangeError);
  const soft = [{ ...triangle[0], feather: 0.2 }, ...triangle.slice(1)];
  assert.equal(videoEffect("pathMask", { points: soft }).points[0].feather, 0.2);
  assert.throws(() => videoEffect("pathMask", { points: [{ ...triangle[0], feather: 0.6 }, ...triangle.slice(1)] }), RangeError);
  const holed = [...triangle, { x: 0.4, y: 0.3 }, { x: 0.6, y: 0.3 }, { x: 0.5, y: 0.5 }];
  const shapes = [{ points: 3, mode: "add" }, { points: 3, mode: "subtract" }];
  assert.deepEqual(videoEffect("pathMask", { points: holed, shapes }), { type: "pathMask", enabled: true, points: holed, shapes });
  assert.throws(() => videoEffect("pathMask", { points: holed, shapes: [{ points: 3, mode: "add" }, { points: 2, mode: "add" }] }), RangeError);
  assert.throws(() => videoEffect("pathMask", { points: holed, shapes: [{ points: 3, mode: "add" }] }), RangeError);
  assert.throws(() => videoEffect("pathMask", { points: holed, shapes: [{ points: 3, mode: "subtract" }, { points: 3, mode: "add" }] }), TypeError);
  assert.throws(() => videoEffect("pathMask", { points: holed, shapes: [{ points: 3, mode: "add" }, { points: 3, mode: "xor" }] }), TypeError);
  assert.deepEqual(setClipAudioEffects({ sequenceId: "s", trackId: "t", clipId: "c", effects: [audioEffect("highPass", { cutoffHz: 90 }), audioEffect("equalizer", { lowDb: 3 }, { enabled: false })] }).effects, [{ type: "highPass", enabled: true, cutoffHz: 90 }, { type: "equalizer", enabled: false, lowDb: 3, midDb: 0, highDb: 0 }]);
  assert.throws(() => audioEffect("chorus"), TypeError);
  assert.deepEqual(audioEffect("plugin", { plugin: "p" }), { type: "plugin", enabled: true, plugin: "p" });
  assert.throws(() => audioEffect("plugin"), TypeError);
  assert.deepEqual(setAudioPlugin({ id: "p", path: "/Gain.clap", pluginId: "dev.gain", params: [{ id: 0, value: -6 }] }), { type: "setAudioPlugin", id: "p", path: "/Gain.clap", pluginId: "dev.gain", name: "", params: [{ id: 0, value: -6 }] });
  assert.throws(() => setAudioPlugin({ id: "p", path: "", pluginId: "dev.gain" }), TypeError);
  assert.throws(() => setAudioPlugin({ id: "p", path: "/Gain.clap", pluginId: "dev.gain", params: [{ id: 0, value: 1 }, { id: 0, value: 2 }] }), TypeError);
  assert.throws(() => audioEffect("highPass"), TypeError);
  assert.throws(() => audioEffect("compressor", { thresholdDb: -10, ratio: 50 }), RangeError);
  assert.deepEqual(audioEffect("noiseReduction"), { type: "noiseReduction", enabled: true, reductionDb: 12, sensitivityDb: 6 });
  assert.throws(() => audioEffect("noiseReduction", { reductionDb: 50 }), RangeError);
  assert.deepEqual(audioEffect("humRemoval", { frequencyHz: 60 }), { type: "humRemoval", enabled: true, frequencyHz: 60, harmonics: 4, reductionDb: 30 });
  assert.throws(() => audioEffect("humRemoval", { harmonics: 9 }), RangeError);
  assert.deepEqual(audioEffect("deEsser", { thresholdDb: -24 }), { type: "deEsser", enabled: true, frequencyHz: 6000, thresholdDb: -24, reductionDb: 8 });
  assert.throws(() => audioEffect("deEsser", { frequencyHz: 12000 }), RangeError);
  assert.deepEqual(audioEffect("reverb", { size: 0.8 }), { type: "reverb", enabled: true, size: 0.8, damping: 0.5, mix: 20 });
  assert.throws(() => audioEffect("reverb", { mix: 120 }), RangeError);
  assert.deepEqual(setTrackAudioEffects({ sequenceId: "s", trackId: "t", effects: [audioEffect("reverb", { mix: 30 })] }), { type: "setTrackAudioEffects", sequenceId: "s", trackId: "t", effects: [{ type: "reverb", enabled: true, size: 0.5, damping: 0.5, mix: 30 }] });
  assert.throws(() => setTrackAudioEffects({ sequenceId: "s", trackId: "t", effects: Array(6).fill(audioEffect("reverb")) }), RangeError);
  assert.deepEqual(audioEffect("enhanceSpeech"), { type: "enhanceSpeech", enabled: true, amount: 70 });
  assert.throws(() => audioEffect("enhanceSpeech", { amount: -1 }), RangeError);
  assert.deepEqual(videoEffect("colorWheels", { shadows: { hue: 240, amount: 0.25 } }), { type: "colorWheels", enabled: true, shadows: { hue: 240, amount: 0.25 } });
  assert.deepEqual(videoEffect("curves", { master: [0, 0.2, 0.5, 0.8, 1] }), { type: "curves", enabled: true, master: [0, 0.2, 0.5, 0.8, 1] });
  assert.throws(() => videoEffect("colorWheels", { shadows: { hue: 400 } }), RangeError);
  assert.throws(() => videoEffect("curves", { master: [0, 1] }), TypeError);
  assert.deepEqual(videoEffect("lut", { lutId: "l1" }), { type: "lut", enabled: true, lutId: "l1" });
  assert.equal(videoEffect("lut", { lutId: "l1", intensity: 0.5 }).intensity, 0.5);
  assert.throws(() => videoEffect("lut", { lutId: "l1", intensity: 2 }), RangeError);
  assert.throws(() => videoEffect("lut", {}), TypeError);
  assert.deepEqual(addLut({ id: "l1", sourcePath: "/looks/film.cube" }), { type: "addLut", id: "l1", sourcePath: "/looks/film.cube" });
  assert.equal(relinkLut({ id: "l1", sourcePath: "/moved.cube" }).type, "relinkLut");
  assert.throws(() => addLut({ id: "l1", sourcePath: " " }), TypeError);
  assert.throws(() => videoEffect("curves", { luma: [0, 0.25, 0.5, 0.75, 1] }), TypeError);
  assert.throws(() => videoEffect("vignette", { amount: 2 }), RangeError);
  assert.throws(() => videoEffect("sharpen"), TypeError);
  assert.throws(() => videoEffect("sharpen", { amount: 1, radius: 2 }), TypeError);
  assert.deepEqual(videoEffect("stabilise", { smoothing: 0.8 }), { type: "stabilise", enabled: true, smoothing: 0.8 });
  assert.throws(() => videoEffect("stabilise", { crop: 2 }), RangeError);
  assert.throws(() => setClipEffects({ sequenceId: "s", trackId: "t", clipId: "c", effects: [{ type: "vignette", amount: Number.NaN }] }), RangeError);
});

test("emits caption operations", () => {
  const hello = caption({ id: "c1", start: new RationalTime(1, 1), duration: new RationalTime(3, 2), text: "Hello" });
  assert.deepEqual(addCaption({ sequenceId: "s", caption: hello }), { type: "addCaption", sequenceId: "s", caption: { id: "c1", start: { value: 1, timescale: 1 }, duration: { value: 3, timescale: 2 }, text: "Hello" } });
  assert.equal(updateCaption({ sequenceId: "s", caption: hello }).type, "updateCaption");
  assert.deepEqual(deleteCaption({ sequenceId: "s", captionId: "c1" }), { type: "deleteCaption", sequenceId: "s", captionId: "c1" });
  assert.equal(replaceCaptions({ sequenceId: "s", captions: [hello] }).captions.length, 1);
  assert.throws(() => caption({ id: "c2", start: new RationalTime(0, 1), duration: new RationalTime(1, 1), text: " " }), TypeError);
  assert.deepEqual(addCaptionTrack({ sequenceId: "s", name: "Español" }), { type: "addCaptionTrack", sequenceId: "s", name: "Español" });
  assert.deepEqual(selectCaptionTrack({ sequenceId: "s", index: 1 }), { type: "selectCaptionTrack", sequenceId: "s", index: 1 });
  assert.equal(renameCaptionTrack({ sequenceId: "s", index: 0, name: "English" }).name, "English");
  assert.deepEqual(deleteCaptionTrack({ sequenceId: "s", index: 2 }), { type: "deleteCaptionTrack", sequenceId: "s", index: 2 });
  assert.deepEqual(showCaptionTrackWith({ sequenceId: "s" }), { type: "showCaptionTrackWith", sequenceId: "s", index: null });
  assert.equal(replaceTrackCaptions({ sequenceId: "s", index: 1, captions: [hello] }).captions.length, 1);
  assert.deepEqual(setCaptionTrackLanguage({ sequenceId: "s", index: 1, language: "spa" }), { type: "setCaptionTrackLanguage", sequenceId: "s", index: 1, language: "spa" });
  assert.equal(setCaptionTrackLanguage({ sequenceId: "s", index: 1 }).language, null);
  for (const bad of ["es", "SPA", "spa1"]) assert.throws(() => setCaptionTrackLanguage({ sequenceId: "s", index: 1, language: bad }), TypeError);
  for (const bad of ["", " Spaced", "x".repeat(61)]) assert.throws(() => addCaptionTrack({ sequenceId: "s", name: bad }), TypeError);
});

test("caption styles are checked and default to Standard", () => {
  const standard = captionStyleValue();
  assert.equal(standard.size, 0.05);
  assert.equal(standard.bold, true);
  assert.equal(standard.background.alpha, 0.6);
  const social = setCaptionStyle({ sequenceId: "s", style: CAPTION_STYLE_PRESETS.Social });
  assert.equal(social.type, "setCaptionStyle");
  assert.equal(social.style.outline.width, 0.16);
  assert.equal(social.style.background, null);
  assert.equal(setCaptionStyle({ sequenceId: "s" }).style, null);
  const track = setCaptionTrackStyle({ sequenceId: "s", index: 1, style: { italic: true, placement: "top" } });
  assert.deepEqual([track.index, track.style.italic, track.style.placement], [1, true, "top"]);
  assert.equal(standard.font, "Inter");
  assert.equal(setCaptionStyle({ sequenceId: "s", style: { font: "JetBrains Mono" } }).style.font, "JetBrains Mono");
  assert.deepEqual(FONT_FAMILIES, ["Inter", "Montserrat", "Oswald", "Merriweather", "JetBrains Mono"]);
  for (const bad of [{ size: 0.5 }, { placement: "side" }, { font: "Arial" }, { outline: { color: { red: 0, green: 0, blue: 0, alpha: 1 }, width: 1 } }]) {
    assert.throws(() => setCaptionStyle({ sequenceId: "s", style: bad }));
  }
});

test("a caption can carry its own style", () => {
  const at = { id: "c", start: new RationalTime(0, 1), duration: new RationalTime(1, 1), text: "Hi" };
  assert.equal("style" in caption(at), false);
  const styled = updateCaption({ sequenceId: "s", caption: caption({ ...at, style: CAPTION_STYLE_PRESETS.Social }) });
  assert.equal(styled.caption.style.placement, "middle");
  assert.throws(() => caption({ ...at, style: { size: 0.5 } }));
});

test("renames, duplicates and deletes sequences", () => {
  assert.deepEqual(renameSequence({ sequenceId: "s", name: "Cut 2" }), { type: "renameSequence", sequenceId: "s", name: "Cut 2" });
  assert.deepEqual(deleteSequence({ sequenceId: "s" }), { type: "deleteSequence", sequenceId: "s" });
  assert.throws(() => renameSequence({ sequenceId: "s", name: "  " }), TypeError);
  assert.deepEqual(duplicateSequence({ sequenceId: "s", id: "c", name: "B" }), { type: "duplicateSequence", sequenceId: "s", id: "c", name: "B" });
  assert.throws(() => duplicateSequence({ sequenceId: "s", id: "c", name: "" }), TypeError);
  assert.deepEqual(nestSequence({ id: "m", sequenceId: "s" }), { type: "nestSequence", id: "m", sequenceId: "s" });
  assert.deepEqual(addAdjustmentLayer({ id: "a" }), { type: "addAdjustmentLayer", id: "a" });
});

test("emits a time remap and refuses a malformed one", () => {
  const point = (t, s) => timeRemapPoint(new RationalTime(t, 1), new RationalTime(s, 1));
  const operation = setClipTimeRemap({ sequenceId: "s", trackId: "t", clipId: "c", points: [point(0, 0), point(2, 1), point(4, 4)] });
  assert.equal(operation.type, "setClipTimeRemap");
  assert.deepEqual(operation.points[1], { time: { value: 2, timescale: 1 }, source: { value: 1, timescale: 1 } });
  assert.equal(setClipTimeRemap({ sequenceId: "s", trackId: "t", clipId: "c" }).points, null);
  assert.throws(() => setClipTimeRemap({ sequenceId: "s", trackId: "t", clipId: "c", points: [point(0, 0)] }), TypeError);
  assert.throws(() => timeRemapPoint(1, 2), TypeError);
});
