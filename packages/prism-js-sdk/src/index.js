/** Versioned, protocol-first JavaScript authoring helpers for Prism. */
export const API_VERSION = "1";

/** Builds the shared recipe invocation envelope; host validation is separate. */
export function recipeRequest({ manifest, inputs = {} }) {
  if (!manifest || typeof manifest !== "object" || Array.isArray(manifest)) {
    throw new TypeError("manifest must be an object");
  }
  if (!inputs || typeof inputs !== "object" || Array.isArray(inputs)) {
    throw new TypeError("inputs must be an object");
  }
  return { manifest, inputs };
}

export function importMedia({ id, sourcePath }) {
  return { type: "importMedia", id, sourcePath };
}

export function setMediaProxy({ mediaId, proxyPath, sourceSha256 = null, sourceBytes = null }) {
  if (proxyPath !== null && typeof proxyPath !== "string") throw new TypeError("proxyPath must be a string or null");
  if (typeof proxyPath === "string" && !proxyPath.trim()) throw new TypeError("proxyPath must not be empty");
  if (proxyPath === null && (sourceSha256 !== null || sourceBytes !== null)) throw new TypeError("cleared proxies cannot retain a source fingerprint");
  if ((sourceSha256 === null) !== (sourceBytes === null)) throw new TypeError("sourceSha256 and sourceBytes must be supplied together");
  if (sourceSha256 !== null && (!/^[0-9a-f]{64}$/.test(sourceSha256) || !Number.isSafeInteger(sourceBytes) || sourceBytes <= 0)) {
    throw new TypeError("proxy assignments require a lowercase SHA-256 and positive source byte length");
  }
  return { type: "setMediaProxy", mediaId, proxyPath, sourceSha256, sourceBytes };
}

export function createSequence({ id, name }) {
  return { type: "createSequence", id, name };
}

export function renameSequence({ sequenceId, name }) {
  if (typeof name !== "string" || name.trim() === "") {
    throw new TypeError("sequence names must not be empty");
  }
  return { type: "renameSequence", sequenceId, name };
}

export function duplicateSequence({ sequenceId, id, name }) {
  if (typeof name !== "string" || name.trim() === "") {
    throw new TypeError("sequence names must not be empty");
  }
  return { type: "duplicateSequence", sequenceId, id, name };
}

export function nestSequence({ id, sequenceId }) {
  return { type: "nestSequence", id, sequenceId };
}

/** Adds an adjustment layer `id`: media with no picture whose clips apply
 * their effects and opacity to the video tracks beneath them. */
export function addAdjustmentLayer({ id }) {
  return { type: "addAdjustmentLayer", id };
}

export function deleteSequence({ sequenceId }) {
  return { type: "deleteSequence", sequenceId };
}

export function setSequenceCanvas({ sequenceId, width, height }) {
  if (!Number.isSafeInteger(width) || !Number.isSafeInteger(height) || width <= 0 || height <= 0) {
    throw new TypeError("canvas dimensions must be positive integers");
  }
  return { type: "setSequenceCanvas", sequenceId, width, height };
}

/** Sets a sequence's exact frame rate (frames per second as a RationalTime). */
export function setSequenceFrameRate({ sequenceId, frameRate }) {
  if (!(frameRate instanceof RationalTime) || frameRate.value <= 0) throw new TypeError("frameRate must be a positive RationalTime");
  return { type: "setSequenceFrameRate", sequenceId, frameRate: frameRate.toJSON() };
}

/** Sets whether a 29.97 or 59.94 fps sequence shows drop-frame timecode (HH:MM:SS;FF). */
export function setSequenceTimecode({ sequenceId, dropFrame }) {
  if (typeof dropFrame !== "boolean") throw new TypeError("dropFrame must be a boolean");
  return { type: "setSequenceTimecode", sequenceId, dropFrame };
}

export function createTrack({ sequenceId, id, kind }) {
  if (kind !== "video" && kind !== "audio") throw new TypeError("kind must be video or audio");
  return { type: "createTrack", sequenceId, id, kind };
}

export function deleteTrack({ sequenceId, trackId }) {
  return { type: "deleteTrack", sequenceId, trackId };
}

/** One caption: `text` shown from `start` for `duration` (lines split by \n).
 * `style` gives it a look of its own; null or left out uses its track's
 * (docs/QUESTIONS.md, "Caption styles for one caption"). */
export function caption({ id, start, duration, text, style = null }) {
  if (!(start instanceof RationalTime) || !(duration instanceof RationalTime)) {
    throw new TypeError("start and duration must be RationalTime");
  }
  if (!text?.trim()) throw new TypeError("caption text must not be empty");
  const value = { id, start: start.toJSON(), duration: duration.toJSON(), text };
  if (style !== null) value.style = captionStyleValue(style);
  return value;
}

export function addCaption({ sequenceId, caption: value }) {
  return { type: "addCaption", sequenceId, caption: value };
}

export function updateCaption({ sequenceId, caption: value }) {
  return { type: "updateCaption", sequenceId, caption: value };
}

export function deleteCaption({ sequenceId, captionId }) {
  return { type: "deleteCaption", sequenceId, captionId };
}

/** Replaces every caption of a sequence (for example from a transcript). */
export function replaceCaptions({ sequenceId, captions }) {
  return { type: "replaceCaptions", sequenceId, captions: [...captions] };
}

function trackName(name) {
  if (typeof name !== "string" || !name.trim() || name !== name.trim() || name.length > 60) {
    throw new TypeError("a caption track name needs 1 to 60 characters, without spaces at either end");
  }
  return name;
}

/** Adds an empty caption track after the others and makes it active. */
export function addCaptionTrack({ sequenceId, name }) {
  return { type: "addCaptionTrack", sequenceId, name: trackName(name) };
}

/** Makes the caption track at `index` (from 0) active. */
export function selectCaptionTrack({ sequenceId, index }) {
  return { type: "selectCaptionTrack", sequenceId, index };
}

export function renameCaptionTrack({ sequenceId, index, name }) {
  return { type: "renameCaptionTrack", sequenceId, index, name: trackName(name) };
}

/** Removes a caption track and its captions; a sequence keeps one. */
export function deleteCaptionTrack({ sequenceId, index }) {
  return { type: "deleteCaptionTrack", sequenceId, index };
}

/** Shows a second caption track with the active one in Program and burn-in; null for none. */
export function showCaptionTrackWith({ sequenceId, index = null }) {
  return { type: "showCaptionTrackWith", sequenceId, index };
}

/** Sets a caption track's ISO 639-2 language (three lowercase letters, such as "eng"); null clears it.
 * Only the shape is checked here; Prism refuses codes not on the ISO 639-2 list. */
export function setCaptionTrackLanguage({ sequenceId, index, language = null }) {
  if (language !== null && !/^[a-z]{3}$/.test(language)) {
    throw new TypeError("a caption track language is three lowercase letters, such as \"eng\"");
  }
  return { type: "setCaptionTrackLanguage", sequenceId, index, language };
}

/** Replaces every caption of one caption track, active or not. */
export function replaceTrackCaptions({ sequenceId, index, captions }) {
  return { type: "replaceTrackCaptions", sequenceId, index, captions: [...captions] };
}

/** Points a clip at other media and a new source start, keeping everything else. */
export function setClipSource({ sequenceId, trackId, clipId, mediaId, sourceStart }) {
  if (!(sourceStart instanceof RationalTime)) throw new TypeError("sourceStart must be RationalTime");
  return { type: "setClipSource", sequenceId, trackId, clipId, mediaId, sourceStart: sourceStart.toJSON() };
}

// Each video effect's settings and their ranges (docs/QUESTIONS.md, "Video effects").
const VIDEO_EFFECTS = {
  basicColor: { exposure: [-4, 4], contrast: [-1, 1], saturation: [-1, 1], temperature: [-1, 1], tint: [-1, 1] },
  gaussianBlur: { radius: [0, 100] },
  sharpen: { amount: [0, 3] },
  blackAndWhite: {},
  vignette: { amount: [0, 1] },
  antiFlicker: { amount: [0, 1] },
  mask: { centerX: [0, 1], centerY: [0, 1], width: [0, 2], height: [0, 2], roundness: [0, 1], feather: [0, 1], invert: [0, 1] },
  pathMask: { feather: [0, 0.5], expansion: [-0.5, 0.5], invert: [0, 1] },
  tone: { highlights: [-1, 1], shadows: [-1, 1], whites: [-1, 1], blacks: [-1, 1] },
  shapedVignette: { amount: [0, 1], midpoint: [0, 1], roundness: [0, 1], feather: [0, 1] },
  hslSecondary: { keyHue: [0, 360], keySaturation: [0, 1], keyLightness: [0, 1], range: [0.01, 1], softness: [0, 1], hue: [-180, 180], saturation: [-1, 1], brightness: [-1, 1] },
  colorWheels: {},
  curves: {},
  lut: {},
  hueSaturation: {},
  colourMatch: {},
  invert: { amount: [0, 1] },
  posterize: { levels: [2, 32] },
  mosaic: { size: [2, 200] },
  directionalBlur: { angle: [0, 360], length: [0, 100] },
  tint: { amount: [0, 1] },
  flip: { horizontal: [0, 1], vertical: [0, 1] },
  crop: { left: [0, 1], top: [0, 1], right: [0, 1], bottom: [0, 1] },
  findEdges: {},
  emboss: {},
  lensDistortion: { curvature: [-1, 1] },
  gamma: { gamma: [0.1, 10] },
  cornerPin: {},
  vibrance: { amount: [-2, 2] },
  chromaticAberration: { amount: [0, 50] },
  refineEdge: { choke: [-20, 20], soften: [0, 30], contrast: [0, 1] },
  lumaMask: { low: [0, 1], high: [0, 1], softness: [0, 1], invert: [0, 1] },
  colourMask: { keyHue: [0, 360], keySaturation: [0, 1], keyLightness: [0, 1], range: [0.01, 1], softness: [0, 1], invert: [0, 1] },
  chromaKey: { keyHue: [0, 360], keySaturation: [0, 1], keyLightness: [0, 1], range: [0.01, 1], softness: [0, 1], spill: [0, 1] },
  stabilise: { smoothing: [0, 1], crop: [0, 1] },
};

// Settings that are lists of numbers: their length and each number's range.
const VIDEO_EFFECT_LISTS = {
  tint: { black: [3, 0, 1], white: [3, 0, 1] },
  cornerPin: { corners: [8, -1, 2] },
};

// Effects whose every setting has a default, so any may be left out.
const OPTIONAL_SETTINGS = [
  "basicColor", "tone", "shapedVignette", "hslSecondary", "mask", "invert", "posterize", "mosaic",
  "directionalBlur", "tint", "flip", "crop", "lensDistortion", "gamma", "vibrance", "chromaticAberration",
  "refineEdge", "lumaMask", "colourMask", "chromaKey", "stabilise",
];

/** Colour Wheels' wheels and Curves' curves; any left out are neutral. */
export const COLOR_WHEELS = Object.freeze(["shadows", "midtones", "highlights"]);
export const CURVES = Object.freeze(["master", "red", "green", "blue"]);

function checkedNumber(value, low, high, what) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < low || value > high) {
    throw new RangeError(`${what} must be from ${low} to ${high}`);
  }
  return value;
}

/** Hue/Saturation's colour ranges; any left out are unchanged. */
export const HUE_RANGES = Object.freeze(["reds", "yellows", "greens", "cyans", "blues", "magentas"]);

function hueRanges(settings, enabled) {
  const effect = { type: "hueSaturation", enabled };
  for (const [name, value] of Object.entries(settings)) {
    if (!HUE_RANGES.includes(name)) throw new TypeError(`hueSaturation has no setting ${JSON.stringify(name)}`);
    if (value === null || typeof value !== "object" || Object.keys(value).some((key) => !["hue", "saturation", "luminance"].includes(key))) {
      throw new TypeError(`hueSaturation ${name} accepts hue, saturation and luminance`);
    }
    effect[name] = {
      hue: checkedNumber(value.hue ?? 0, -180, 180, `hueSaturation ${name} hue`),
      saturation: checkedNumber(value.saturation ?? 0, -1, 1, `hueSaturation ${name} saturation`),
      luminance: checkedNumber(value.luminance ?? 0, -1, 1, `hueSaturation ${name} luminance`),
    };
  }
  return effect;
}

function wheelsAndCurves(type, settings, enabled) {
  const names = type === "colorWheels" ? COLOR_WHEELS : CURVES;
  const effect = { type, enabled };
  for (const [name, value] of Object.entries(settings)) {
    if (!names.includes(name)) throw new TypeError(`${type} has no setting ${JSON.stringify(name)}`);
    if (type === "colorWheels") {
      if (value === null || typeof value !== "object" || Object.keys(value).some((key) => !["hue", "amount", "lightness"].includes(key))) {
        throw new TypeError(`colorWheels ${name} accepts hue, amount and lightness`);
      }
      effect[name] = {
        ...(value.lightness === undefined ? {} : { lightness: checkedNumber(value.lightness, -1, 1, `colorWheels ${name} lightness`) }),
        hue: checkedNumber(value.hue ?? 0, 0, 360, `colorWheels ${name} hue`),
        amount: checkedNumber(value.amount ?? 0, 0, 1, `colorWheels ${name} amount`),
      };
    } else {
      if (!Array.isArray(value) || value.length !== 5) throw new TypeError(`curves ${name} needs five points`);
      effect[name] = value.map((point) => checkedNumber(point, 0, 1, `curves ${name} points`));
    }
  }
  return effect;
}

/** One video effect: basicColor, gaussianBlur, sharpen, blackAndWhite, vignette,
 * colorWheels or curves, with its settings by name (Basic Colour settings default
 * to 0). Colour Wheels settings are shadows, midtones and highlights, each
 * `{ hue: 0-360, amount: 0-1 }`; Curves settings are master, red, green and blue,
 * each five outputs 0-1 at inputs 0, 0.25, 0.5, 0.75 and 1; any left out are
 * neutral. `enabled: false` bypasses it but keeps its settings. */
/** A video effect. `limitsNext` (mask and pathMask only) limits the next
 * effect below to the mask's inside instead of cutting the clip
 * (docs/QUESTIONS.md, "Masks that limit an effect"). */
export function videoEffect(type, settings = {}, { enabled = true, limitsNext = false } = {}) {
  if (typeof limitsNext !== "boolean") throw new TypeError("limitsNext must be a boolean");
  if (limitsNext && type !== "mask" && type !== "pathMask") throw new TypeError("only a mask or pathMask can limit the next effect");
  const effect = videoEffectBody(type, settings, enabled);
  if (limitsNext) effect.limitsNext = true;
  return effect;
}

function videoEffectBody(type, settings, enabled) {
  const ranges = VIDEO_EFFECTS[type];
  if (!Object.hasOwn(VIDEO_EFFECTS, type)) throw new TypeError(`unknown video effect ${JSON.stringify(type)}`);
  if (typeof enabled !== "boolean") throw new TypeError("enabled must be a boolean");
  if (type === "colorWheels" || type === "curves") return wheelsAndCurves(type, settings, enabled);
  if (type === "hueSaturation") return hueRanges(settings, enabled);
  if (type === "colourMatch") {
    const effect = { type, enabled };
    for (const name of Object.keys(settings)) {
      if (name !== "gain" && name !== "offset") throw new TypeError(`colourMatch has no setting ${JSON.stringify(name)}`);
    }
    for (const [name, low, high] of [["gain", 0.25, 4], ["offset", -1, 1]]) {
      if (!Object.hasOwn(settings, name)) continue;
      const value = settings[name];
      if (!Array.isArray(value) || value.length !== 3) throw new TypeError(`colourMatch ${name} needs red, green and blue values`);
      effect[name] = value.map((part) => checkedNumber(part, low, high, `colourMatch ${name}`));
    }
    return effect;
  }
  if (type === "pathMask") {
    if (typeof enabled !== "boolean") throw new TypeError("enabled must be a boolean");
    const { points, shapes, ...rest } = settings;
    const effect = { type, enabled, points: pathMaskPoints(points) };
    if (shapes !== undefined) effect.shapes = pathMaskShapes(shapes, effect.points.length);
    for (const name of Object.keys(rest)) {
      if (!Object.hasOwn(ranges, name)) throw new TypeError(`pathMask has no setting ${JSON.stringify(name)}`);
      const [low, high] = ranges[name];
      effect[name] = checkedNumber(rest[name], low, high, `pathMask ${name}`);
    }
    return effect;
  }
  if (type === "lut") {
    const keys = Object.keys(settings);
    if (!keys.every((key) => key === "lutId" || key === "intensity") || typeof settings.lutId !== "string" || settings.lutId === "") {
      throw new TypeError("lut needs lutId (the id given to addLut) and optionally intensity");
    }
    const effect = { type, enabled, lutId: settings.lutId };
    if (Object.hasOwn(settings, "intensity")) effect.intensity = checkedNumber(settings.intensity, 0, 1, "lut intensity");
    return effect;
  }
  const lists = VIDEO_EFFECT_LISTS[type] ?? {};
  for (const name of Object.keys(settings)) {
    if (!Object.hasOwn(ranges, name) && !Object.hasOwn(lists, name)) throw new TypeError(`${type} has no setting ${JSON.stringify(name)}`);
  }
  if (typeof enabled !== "boolean") throw new TypeError("enabled must be a boolean");
  const effect = { type, enabled };
  for (const [name, [length, low, high]] of Object.entries(lists)) {
    if (!Object.hasOwn(settings, name)) continue;
    const value = settings[name];
    if (!Array.isArray(value) || value.length !== length) throw new TypeError(`${type} ${name} needs ${length} numbers`);
    effect[name] = value.map((part) => checkedNumber(part, low, high, `${type} ${name}`));
  }
  for (const [name, [low, high]] of Object.entries(ranges)) {
    if (!Object.hasOwn(settings, name)) {
      if (OPTIONAL_SETTINGS.includes(type)) continue;
      throw new TypeError(`${type} needs ${name}`);
    }
    const value = settings[name];
    if (typeof value !== "number" || !Number.isFinite(value) || value < low || value > high) {
      throw new RangeError(`${type} ${name} must be from ${low} to ${high}`);
    }
    effect[name] = value;
  }
  return effect;
}

/** A path mask's 3 to 16 points: `x` and `y` from -1 to 2 (picture fractions),
 * optional bezier handles `inX`, `inY`, `outX`, `outY` from -2 to 2, and an
 * optional `feather` from 0 to 0.5 added to the mask's own at the point. */
/** A path mask's shapes: up to 4 runs of the points, in order, each of at
 * least 3 points with a mode (`add`, `subtract` or `intersect`; the first adds),
 * together using every point. */
function pathMaskShapes(shapes, pointCount) {
  if (!Array.isArray(shapes) || shapes.length < 1 || shapes.length > 4) {
    throw new TypeError("pathMask shapes are 1 to 4 shapes");
  }
  const checked = shapes.map((shape, index) => {
    if (shape === null || typeof shape !== "object") throw new TypeError("each pathMask shape is an object with points and mode");
    for (const name of Object.keys(shape)) {
      if (name !== "points" && name !== "mode") throw new TypeError(`pathMask shapes have no ${JSON.stringify(name)}`);
    }
    if (!Number.isInteger(shape.points) || shape.points < 3) throw new RangeError("each pathMask shape has at least 3 points");
    if (!["add", "subtract", "intersect"].includes(shape.mode)) throw new TypeError("a pathMask shape's mode is add, subtract or intersect");
    if (index === 0 && shape.mode !== "add") throw new TypeError("the first pathMask shape adds");
    return { points: shape.points, mode: shape.mode };
  });
  if (checked.reduce((sum, shape) => sum + shape.points, 0) !== pointCount) {
    throw new RangeError("pathMask shapes must use every point");
  }
  return checked;
}

function pathMaskPoints(points) {
  if (!Array.isArray(points) || points.length < 3 || points.length > 16) {
    throw new TypeError("pathMask needs 3 to 16 points");
  }
  return points.map((point) => {
    if (point === null || typeof point !== "object") throw new TypeError("each pathMask point is an object with x and y");
    for (const name of Object.keys(point)) {
      if (!["x", "y", "inX", "inY", "outX", "outY", "feather"].includes(name)) throw new TypeError(`pathMask points have no ${JSON.stringify(name)}`);
    }
    if (!Object.hasOwn(point, "x") || !Object.hasOwn(point, "y")) throw new TypeError("each pathMask point needs x and y");
    const checked = {};
    for (const [name, value] of Object.entries(point)) {
      const [low, high] = name === "x" || name === "y" ? [-1, 2] : name === "feather" ? [0, 0.5] : [-2, 2];
      checked[name] = checkedNumber(value, low, high, `pathMask point ${name}`);
    }
    return checked;
  });
}

/** Lists a LUT file (.cube or .3dl) under `id` for lut effects; add it in the
 * same transaction as the setClipEffects that uses it (unused LUTs are dropped). */
export function addLut({ id, sourcePath }) {
  if (typeof sourcePath !== "string" || sourcePath.trim() === "") throw new TypeError("sourcePath is required");
  return { type: "addLut", id, sourcePath };
}

/**
 * Lists or changes a CLAP plugin effect's plugin and settings under `id`,
 * which a `plugin` audio effect names. `params` are `{ id, value }` in the
 * plugin's own ids and units; parameters not listed stay at their defaults.
 * An entry no effect uses is dropped when the transaction commits, so set it
 * in the same transaction as the effect stack that uses it.
 */
export function setAudioPlugin({ id, path, pluginId, name = "", params = [] }) {
  if (typeof path !== "string" || path.trim() === "") throw new TypeError("path is required");
  if (typeof pluginId !== "string" || pluginId.trim() === "") throw new TypeError("pluginId is required");
  const seen = new Set();
  const checked = params.map((param) => {
    if (!Number.isInteger(param.id) || param.id < 0 || param.id > 0xffffffff) throw new TypeError("param id must be a whole number");
    if (seen.has(param.id)) throw new TypeError(`param ${param.id} is set twice`);
    seen.add(param.id);
    if (typeof param.value !== "number" || !Number.isFinite(param.value)) throw new TypeError("param value must be a number");
    return { id: param.id, value: param.value };
  });
  return { type: "setAudioPlugin", id, path, pluginId, name, params: checked };
}

/** Points a listed LUT at another file; every clip using it follows. */
export function relinkLut({ id, sourcePath }) {
  if (typeof sourcePath !== "string" || sourcePath.trim() === "") throw new TypeError("sourcePath is required");
  return { type: "relinkLut", id, sourcePath };
}

// Each audio effect's settings: [low, high, default] (null default: required).
const AUDIO_EFFECTS = {
  highPass: { cutoffHz: [20, 1000, null] },
  equalizer: { lowDb: [-15, 15, 0], midDb: [-15, 15, 0], highDb: [-15, 15, 0] },
  compressor: { thresholdDb: [-60, 0, null], ratio: [1, 20, null], makeupDb: [0, 24, 0] },
  noiseReduction: { reductionDb: [0, 40, 12], sensitivityDb: [0, 20, 6] },
  humRemoval: { frequencyHz: [40, 70, 50], harmonics: [1, 8, 4], reductionDb: [0, 60, 30] },
  deEsser: { frequencyHz: [3000, 10000, 6000], thresholdDb: [-60, 0, -30], reductionDb: [0, 24, 8] },
  reverb: { size: [0, 1, 0.5], damping: [0, 1, 0.5], mix: [0, 100, 20] },
  enhanceSpeech: { amount: [0, 100, 70] },
};

/** One audio clip effect: highPass (cutoffHz), equalizer (lowDb, midDb, highDb,
 * default 0), compressor (thresholdDb, ratio, makeupDb default 0) or
 * noiseReduction (reductionDb 0-40, default 12; sensitivityDb 0-20, default 6) or
 * humRemoval (frequencyHz 40-70, default 50; harmonics 1-8, default 4;
 * reductionDb 0-60, default 30), deEsser (frequencyHz 3000-10000, default
 * 6000; thresholdDb -60-0, default -30; reductionDb 0-24, default 8),
 * reverb (size 0-1, default 0.5; damping 0-1, default 0.5; mix 0-100 %,
 * default 20) or enhanceSpeech (amount 0-100 %, default 70).
 * `enabled: false` bypasses it but keeps its settings. */
export function audioEffect(type, settings = {}, { enabled = true } = {}) {
  if (type === "plugin") {
    if (typeof enabled !== "boolean") throw new TypeError("enabled must be a boolean");
    const keys = Object.keys(settings);
    if (typeof settings.plugin !== "string" || keys.length !== 1) {
      throw new TypeError("plugin needs only plugin (the id given to setAudioPlugin)");
    }
    return { type, enabled, plugin: settings.plugin };
  }
  if (!Object.hasOwn(AUDIO_EFFECTS, type)) throw new TypeError(`unknown audio effect ${JSON.stringify(type)}`);
  if (typeof enabled !== "boolean") throw new TypeError("enabled must be a boolean");
  const ranges = AUDIO_EFFECTS[type];
  for (const name of Object.keys(settings)) {
    if (!Object.hasOwn(ranges, name)) throw new TypeError(`${type} has no setting ${JSON.stringify(name)}`);
  }
  const effect = { type, enabled };
  for (const [name, [low, high, fallback]] of Object.entries(ranges)) {
    if (!Object.hasOwn(settings, name)) {
      if (fallback === null) throw new TypeError(`${type} needs ${name}`);
      effect[name] = fallback;
      continue;
    }
    effect[name] = checkedNumber(settings[name], low, high, `${type} ${name}`);
  }
  return effect;
}

/** Replaces an audio track's insert effects, in the order they apply before
 * its fader; [] removes them. A track holds at most 5. */
export function setTrackAudioEffects({ sequenceId, trackId, effects }) {
  if (!Array.isArray(effects)) throw new TypeError("effects must be an array of audioEffect values");
  if (effects.length > 5) throw new RangeError("a track can carry at most 5 insert effects");
  return { type: "setTrackAudioEffects", sequenceId, trackId, effects: effects.map((effect) => audioEffect(effect.type, Object.fromEntries(Object.entries(effect).filter(([key]) => key !== "type" && key !== "enabled")), { enabled: effect.enabled ?? true })) };
}

/** Replaces an audio clip's effects, in the order they apply; [] removes them. */
export function setClipAudioEffects({ sequenceId, trackId, clipId, effects }) {
  if (!Array.isArray(effects)) throw new TypeError("effects must be an array of audioEffect values");
  if (effects.length > 8) throw new RangeError("a clip can carry at most 8 audio effects");
  return { type: "setClipAudioEffects", sequenceId, trackId, clipId, effects: effects.map((effect) => audioEffect(effect.type, Object.fromEntries(Object.entries(effect).filter(([key]) => key !== "type" && key !== "enabled")), { enabled: effect.enabled ?? true })) };
}

/** Replaces a video clip's effects, in the order they apply; [] removes them. */
export function setClipEffects({ sequenceId, trackId, clipId, effects }) {
  if (!Array.isArray(effects)) throw new TypeError("effects must be an array of videoEffect values");
  if (effects.length > 16) throw new RangeError("a clip can carry at most 16 effects");
  return { type: "setClipEffects", sequenceId, trackId, clipId, effects: effects.map((effect) => videoEffect(effect.type, Object.fromEntries(Object.entries(effect).filter(([key]) => key !== "type" && key !== "enabled")), { enabled: effect.enabled ?? true })) };
}

/** Holds a video clip on the frame at source time `hold`; null releases it. */
export function setClipHold({ sequenceId, trackId, clipId, hold }) {
  if (hold !== null && !(hold instanceof RationalTime)) throw new TypeError("hold must be RationalTime or null");
  return { type: "setClipHold", sequenceId, trackId, clipId, hold: hold === null ? null : hold.toJSON() };
}

/** The most angles a multicam source holds. */
export const MAX_MULTICAM_ANGLES = 9;

/** One angle of a multicam source: a media file and how far into the shared time it starts. */
export function multicamAngle(mediaId, delay = new RationalTime(0, 1)) {
  if (!(delay instanceof RationalTime)) throw new TypeError("delay must be RationalTime");
  if (delay.value < 0) throw new RangeError("delay must not be negative");
  return { mediaId, delay: delay.toJSON() };
}

/** Adds a multicam source of 2 to 9 angles; soundAngle (from 0) keeps the sound on one angle, null lets it follow the picture. */
export function createMulticamSource({ id, name, angles, soundAngle = null }) {
  if (!Array.isArray(angles) || angles.length < 2 || angles.length > MAX_MULTICAM_ANGLES) throw new RangeError("a multicam source needs 2 to 9 angles");
  if (soundAngle !== null && !(Number.isInteger(soundAngle) && soundAngle >= 0 && soundAngle < angles.length)) throw new RangeError("soundAngle must be one of the angles, from 0");
  const operation = { type: "createMulticamSource", id, name, angles };
  if (soundAngle !== null) operation.soundAngle = soundAngle;
  return operation;
}

/** Removes a multicam source no clip uses. */
export function removeMulticamSource({ id }) {
  return { type: "removeMulticamSource", id };
}

/** Keeps a multicam source's sound on one angle (from 0), or with null lets it follow the picture. */
export function setMulticamSound({ id, soundAngle }) {
  if (soundAngle !== null && !(Number.isInteger(soundAngle) && soundAngle >= 0)) throw new RangeError("soundAngle must be an angle from 0, or null");
  return { type: "setMulticamSound", id, soundAngle };
}

/** Plays an angle (from 0) of a multicam source in a clip, at the same moment. */
export function setClipAngle({ sequenceId, trackId, clipId, multicamId, angle }) {
  if (!(Number.isInteger(angle) && angle >= 0 && angle < MAX_MULTICAM_ANGLES)) throw new RangeError("angle must be from 0 to 8");
  return { type: "setClipAngle", sequenceId, trackId, clipId, multicamId, angle };
}

/** The most control points a time remap may have. */
export const MAX_TIME_REMAP_POINTS = 64;

/** A time remap control point: clip-local `time` plays `source` (from the clip's source start). */
export function timeRemapPoint(time, source) {
  if (!(time instanceof RationalTime) || !(source instanceof RationalTime)) throw new TypeError("time and source must be RationalTime");
  return { time: time.toJSON(), source: source.toJSON() };
}

/** Reshapes how source time flows inside a video clip; null points remove the remap. */
export function setClipTimeRemap({ sequenceId, trackId, clipId, points = null }) {
  if (points !== null && (!Array.isArray(points) || points.length < 2 || points.length > MAX_TIME_REMAP_POINTS)) {
    throw new TypeError(`points must be null or 2 to ${MAX_TIME_REMAP_POINTS} timeRemapPoint values`);
  }
  return { type: "setClipTimeRemap", sequenceId, trackId, clipId, points };
}

/** What an audio clip can hold. */
export const AUDIO_TYPES = Object.freeze(["dialogue", "music", "sfx", "ambience"]);

/** Sets or clears (null) what an audio clip holds. */
export function setClipAudioType({ sequenceId, trackId, clipId, audioType = null }) {
  if (audioType !== null && !AUDIO_TYPES.includes(audioType)) throw new TypeError(`audioType must be null or one of ${AUDIO_TYPES.join(", ")}`);
  return { type: "setClipAudioType", sequenceId, trackId, clipId, audioType };
}

/** How a video clip can combine with the tracks beneath it. */
export const BLEND_MODES = Object.freeze(["normal", "multiply", "screen", "add", "overlay"]);

/** Sets how a video clip combines with the tracks beneath it. */
export function setClipBlendMode({ sequenceId, trackId, clipId, mode = "normal" }) {
  if (!BLEND_MODES.includes(mode)) throw new TypeError(`mode must be one of ${BLEND_MODES.join(", ")}`);
  return { type: "setClipBlendMode", sequenceId, trackId, clipId, mode };
}

/** Sets whether a re-timed audio clip keeps its pitch, or lets it follow its speed like tape. */
export function setClipMaintainPitch({ sequenceId, trackId, clipId, maintain = true }) {
  if (typeof maintain !== "boolean") throw new TypeError("maintain must be true or false");
  return { type: "setClipMaintainPitch", sequenceId, trackId, clipId, maintain };
}

/** How a retimed video clip can make the frames between its source frames. */
export const FRAME_SAMPLINGS = Object.freeze(["nearest", "blend", "opticalFlow"]);

/** Sets how a retimed video clip makes the frames between its source frames. */
export function setClipFrameSampling({ sequenceId, trackId, clipId, sampling = "nearest" }) {
  if (!FRAME_SAMPLINGS.includes(sampling)) throw new TypeError(`sampling must be one of ${FRAME_SAMPLINGS.join(", ")}`);
  return { type: "setClipFrameSampling", sequenceId, trackId, clipId, sampling };
}

export const VIDEO_TRANSITION_KINDS = Object.freeze(["dissolve", "dipToBlack", "dipToWhite", "dipToColor", "wipe", "push", "slide", "irisRound", "irisBox", "clockWipe"]);
const SOFT_EDGED_TRANSITION_KINDS = Object.freeze(["wipe", "irisRound", "irisBox", "clockWipe"]);
export const TRANSITION_DIRECTIONS = Object.freeze(["left", "right", "up", "down"]);

/**
 * Changes a video transition to another video kind, keeping its duration.
 * `direction` applies to wipe, push and slide (Prism defaults to left);
 * `softness`, 0 to 50 percent, to wipe, irisRound, irisBox and clockWipe
 * (default 0, a hard edge); `color`, `#rrggbb`, to dipToColor only (default
 * black).
 */
export function setTransitionStyle({ sequenceId, transitionId, kind = "dissolve", direction, softness, color }) {
  if (!VIDEO_TRANSITION_KINDS.includes(kind)) throw new TypeError(`kind must be one of ${VIDEO_TRANSITION_KINDS.join(", ")}`);
  const operation = { type: "setTransitionStyle", sequenceId, transitionId, kind };
  if (direction !== undefined) {
    if (!["wipe", "push", "slide"].includes(kind)) throw new TypeError("direction applies to wipe, push and slide");
    if (!TRANSITION_DIRECTIONS.includes(direction)) throw new TypeError(`direction must be one of ${TRANSITION_DIRECTIONS.join(", ")}`);
    operation.direction = direction;
  }
  if (softness !== undefined) {
    if (!SOFT_EDGED_TRANSITION_KINDS.includes(kind)) throw new TypeError("softness applies to wipe, irisRound, irisBox and clockWipe");
    if (!Number.isInteger(softness) || softness < 0 || softness > 50) throw new TypeError("softness must be a whole number from 0 to 50");
    operation.softness = softness;
  }
  if (color !== undefined) {
    if (kind !== "dipToColor") throw new TypeError("color applies to dipToColor");
    if (typeof color !== "string" || !/^#[0-9A-Fa-f]{6}$/.test(color)) throw new TypeError("color must be #rrggbb");
    operation.color = color.toLowerCase();
  }
  return operation;
}

export function setClipSpeed({ sequenceId, trackId, clipId, speed }) {
  if (!(speed instanceof RationalTime)) throw new TypeError("speed must be RationalTime");
  return { type: "setClipSpeed", sequenceId, trackId, clipId, speed: speed.toJSON() };
}

export function moveClipToTrack({ sequenceId, clipId, fromTrackId, toTrackId, timelineStart }) {
  if (!(timelineStart instanceof RationalTime)) throw new TypeError("timelineStart must be RationalTime");
  return { type: "moveClipToTrack", sequenceId, clipId, fromTrackId, toTrackId, timelineStart: timelineStart.toJSON() };
}

export function setTrackLocked({ sequenceId, trackId, locked }) {
  if (typeof locked !== "boolean") throw new TypeError("locked must be a boolean");
  return { type: "setTrackLocked", sequenceId, trackId, locked };
}

/** Whether a track stays in sync when another track's edit shifts later material. */
export function setTrackSyncLock({ sequenceId, trackId, syncLocked }) {
  if (typeof syncLocked !== "boolean") throw new TypeError("syncLocked must be a boolean");
  return { type: "setTrackSyncLock", sequenceId, trackId, syncLocked };
}

export function setTrackVisible({ sequenceId, trackId, visible }) {
  if (typeof visible !== "boolean") throw new TypeError("visible must be a boolean");
  return { type: "setTrackVisible", sequenceId, trackId, visible };
}

export function setTrackMuted({ sequenceId, trackId, muted }) {
  if (typeof muted !== "boolean") throw new TypeError("muted must be a boolean");
  return { type: "setTrackMuted", sequenceId, trackId, muted };
}

export function reorderTrack({ sequenceId, trackId, destinationIndex }) {
  if (!Number.isInteger(destinationIndex) || destinationIndex < 0) {
    throw new TypeError("destinationIndex must be a nonnegative integer");
  }
  return { type: "reorderTrack", sequenceId, trackId, destinationIndex };
}

export function addMarker({ sequenceId, id, time, label }) {
  if (!(time instanceof RationalTime)) throw new TypeError("time must be RationalTime");
  if (!label?.trim()) throw new TypeError("label must not be empty");
  return { type: "addMarker", sequenceId, id, time: time.toJSON(), label };
}

/** Marks a media file at a source time; it shows on every clip using that footage. */
export function addClipMarker({ id, mediaId, time, label }) {
  if (!(time instanceof RationalTime)) throw new TypeError("time must be RationalTime");
  if (!label?.trim()) throw new TypeError("label must not be empty");
  return { type: "addClipMarker", id, mediaId, time: time.toJSON(), label };
}

export function renameClipMarker({ markerId, label }) {
  if (!label?.trim()) throw new TypeError("label must not be empty");
  return { type: "renameClipMarker", markerId, label };
}

export function deleteClipMarker({ markerId }) {
  return { type: "deleteClipMarker", markerId };
}

/** Marker colours; amber is the default. */
export const MARKER_COLORS = Object.freeze(["amber", "red", "rose", "violet", "blue", "cyan", "green", "yellow"]);

/** Colours a sequence or clip marker. */
export function setMarkerColor({ markerId, color }) {
  if (!MARKER_COLORS.includes(color)) throw new RangeError(`color must be one of ${MARKER_COLORS.join(", ")}`);
  return { type: "setMarkerColor", markerId, color };
}

/** Sets a sequence or clip marker's duration. Zero restores a point marker. */
export function setMarkerDuration({ markerId, duration }) {
  if (!(duration instanceof RationalTime)) throw new TypeError("duration must be RationalTime");
  if (duration.value < 0) throw new RangeError("duration must be non-negative");
  return { type: "setMarkerDuration", markerId, duration: duration.toJSON() };
}

/** Updates either kind of marker comment. An empty string clears it. */
export function setMarkerComment({ markerId, comment }) {
  if (typeof comment !== "string") throw new TypeError("comment must be a string");
  if (comment.includes("\0") || new TextEncoder().encode(comment).length > 4096) {
    throw new RangeError("comment must be at most 4096 UTF-8 bytes and contain no NUL");
  }
  return { type: "setMarkerComment", markerId, comment };
}

export function deleteMarker({ sequenceId, markerId }) {
  return { type: "deleteMarker", sequenceId, markerId };
}

function normalizedColor(color, field) {
  if (!color || ![color.red, color.green, color.blue, color.alpha].every((value) => Number.isFinite(value) && value >= 0 && value <= 1)) {
    throw new TypeError(`${field} must contain normalized RGBA channels`);
  }
  return { red: color.red, green: color.green, blue: color.blue, alpha: color.alpha };
}

export function titleValue({ id, text, fontFamily, fontSize, fontWeight = "regular", alignment = "center", fill = { red: 1, green: 1, blue: 1, alpha: 1 }, stroke = null, background = null, start, duration }) {
  if (!text?.trim() || !fontFamily?.trim()) throw new TypeError("title text and fontFamily must not be empty");
  if (!Number.isFinite(fontSize) || fontSize <= 0) throw new TypeError("fontSize must be positive");
  if (!["regular", "bold"].includes(fontWeight)) throw new TypeError("invalid fontWeight");
  if (!["left", "center", "right"].includes(alignment)) throw new TypeError("invalid alignment");
  if (!(start instanceof RationalTime) || !(duration instanceof RationalTime) || duration.value <= 0) throw new TypeError("title timing must use RationalTime with positive duration");
  if (stroke !== null && (!Number.isFinite(stroke.width) || stroke.width <= 0)) throw new TypeError("stroke width must be positive");
  return {
    id, text, fontFamily, fontSize, fontWeight, alignment, fill: normalizedColor(fill, "fill"),
    stroke: stroke === null ? null : { color: normalizedColor(stroke.color, "stroke.color"), width: stroke.width },
    background: background === null ? null : normalizedColor(background, "background"),
    start: start.toJSON(), duration: duration.toJSON(),
  };
}

export function addTitle({ sequenceId, title }) { return { type: "addTitle", sequenceId, title: titleValue(title) }; }
export function updateTitle({ sequenceId, title }) { return { type: "updateTitle", sequenceId, title: titleValue(title) }; }
export function deleteTitle({ sequenceId, titleId }) { return { type: "deleteTitle", sequenceId, titleId }; }

function checkedRange(value, low, high, what) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < low || value > high) {
    throw new RangeError(`${what} must be from ${low} to ${high}`);
  }
  return value;
}

/** A title's text style (docs/QUESTIONS.md, "Title text styles and layers"):
 * italic, allCaps and underline; tracking -0.2 to 1 em; leading 0.5 to 3;
 * offset [x, y] each -1 to 1 of the frame; and an optional shadow with a
 * colour, distance 0 to 200 px, angle 0 to 360 degrees and softness 0 to 50 px;
 * shapes (titleShapeValue), at most 8, drawn under the text; and an
 * animation (titleAnimationValue). Settings left out are the defaults; the
 * default style removes it. */
export const TITLE_SHAPE_KINDS = Object.freeze(["rectangle", "ellipse", "line"]);
export const MAX_TITLE_SHAPES = 8;

/** A shape under a title's text (docs/QUESTIONS.md, "Shapes in titles"):
 * kind "rectangle", "ellipse" or "line"; center [x, y] each -0.5 to 1.5 and
 * size [width, height] each above 0 to 2, in fractions of the frame; rotation
 * -360 to 360 degrees; cornerRadius 0 to 0.5 of the shorter side; a fill
 * colour, a stroke ({ color, width } up to 200 px) or both; and opacity 0 to
 * 1. A line runs across the box's width with the stroke's colour and width,
 * so it needs a stroke. */
export function titleShapeValue({ kind, center, size, rotation = 0, cornerRadius = 0, fill = null, stroke = null, opacity = 1 }) {
  if (!TITLE_SHAPE_KINDS.includes(kind)) throw new RangeError(`shape kind must be one of ${TITLE_SHAPE_KINDS.join(", ")}`);
  if (!Array.isArray(center) || center.length !== 2) throw new TypeError("center must be [x, y]");
  if (!Array.isArray(size) || size.length !== 2) throw new TypeError("size must be [width, height]");
  if (size.some((part) => part === 0)) throw new RangeError("size must be above 0");
  if (fill === null && stroke === null) throw new TypeError("a shape needs a fill, a stroke or both");
  if (kind === "line" && stroke === null) throw new TypeError("a line needs a stroke");
  const shape = {
    kind,
    center: center.map((part) => checkedRange(part, -0.5, 1.5, "shape center")),
    size: size.map((part) => checkedRange(part, 0, 2, "shape size")),
    rotation: checkedRange(rotation, -360, 360, "shape rotation"),
    cornerRadius: checkedRange(cornerRadius, 0, 0.5, "shape cornerRadius"),
    opacity: checkedRange(opacity, 0, 1, "shape opacity"),
  };
  if (fill !== null) shape.fill = normalizedColor(fill, "shape.fill");
  if (stroke !== null) {
    const width = checkedRange(stroke.width, 0, 200, "shape stroke width");
    if (width === 0) throw new RangeError("shape stroke width must be above 0");
    shape.stroke = { color: normalizedColor(stroke.color, "shape.stroke.color"), width };
  }
  return shape;
}

/** Title moves in and out (docs/QUESTIONS.md, "Animated titles and credit
 * rolls"): a slide takes an edge, a typewriter a unit. */
export const TITLE_MOVE_KINDS = Object.freeze(["fade", "slide", "scale", "typewriter"]);
export const TITLE_EDGES = Object.freeze(["left", "right", "top", "bottom"]);
export const TITLE_REVEAL_UNITS = Object.freeze(["character", "word"]);
export const TITLE_EASES = Object.freeze(["linear", "easeIn", "easeOut", "easeInOut"]);
export const TITLE_MOTIONS = Object.freeze(["still", "roll", "crawl"]);

/** A move in or out: kind, an edge for "slide" or a unit for "typewriter"
 * (and neither otherwise), a RationalTime duration above 0 and at most 60
 * seconds, and an ease. Moves that together outlast the title shorten to
 * fit. */
export function titleMoveValue({ kind, edge = null, unit = null, duration, ease = "linear" }) {
  if (!TITLE_MOVE_KINDS.includes(kind)) throw new RangeError(`move kind must be one of ${TITLE_MOVE_KINDS.join(", ")}`);
  if ((kind === "slide") !== (edge !== null)) throw new TypeError("a slide, and only a slide, takes an edge");
  if ((kind === "typewriter") !== (unit !== null)) throw new TypeError("a typewriter, and only a typewriter, takes a unit");
  if (edge !== null && !TITLE_EDGES.includes(edge)) throw new RangeError(`edge must be one of ${TITLE_EDGES.join(", ")}`);
  if (unit !== null && !TITLE_REVEAL_UNITS.includes(unit)) throw new RangeError(`unit must be one of ${TITLE_REVEAL_UNITS.join(", ")}`);
  if (!TITLE_EASES.includes(ease)) throw new RangeError(`ease must be one of ${TITLE_EASES.join(", ")}`);
  if (!(duration instanceof RationalTime) || duration.value <= 0 || duration.value > 60 * duration.timescale) {
    throw new RangeError("move duration must be a RationalTime above 0 and at most 60 seconds");
  }
  const move = { kind, duration: duration.toJSON(), ease };
  if (edge !== null) move.edge = edge;
  if (unit !== null) move.unit = unit;
  return move;
}

/** A title's animation: an entrance and an exit (titleMoveValue, or null)
 * and a motion: "still", "roll" (bottom to top over the whole title) or
 * "crawl" (right to left). */
export function titleAnimationValue({ entrance = null, exit = null, motion = "still" } = {}) {
  if (!TITLE_MOTIONS.includes(motion)) throw new RangeError(`motion must be one of ${TITLE_MOTIONS.join(", ")}`);
  const animation = { motion };
  if (entrance !== null) animation.entrance = titleMoveValue(entrance);
  if (exit !== null) animation.exit = titleMoveValue(exit);
  return animation;
}

/** Animates a title, keeping the rest of its style. */
export function setTitleAnimation({ sequenceId, titleId, animation = {} }) {
  return { type: "setTitleAnimation", sequenceId, titleId, animation: titleAnimationValue(animation) };
}

export function titleStyleValue({ italic = false, allCaps = false, underline = false, tracking = 0, leading = 1, offset = [0, 0], shadow = null, shapes = [], animation = null } = {}) {
  for (const [name, flag] of Object.entries({ italic, allCaps, underline })) {
    if (typeof flag !== "boolean") throw new TypeError(`${name} must be a boolean`);
  }
  if (!Array.isArray(offset) || offset.length !== 2) throw new TypeError("offset must be [x, y]");
  const style = {
    italic, allCaps, underline,
    tracking: checkedRange(tracking, -0.2, 1, "tracking"),
    leading: checkedRange(leading, 0.5, 3, "leading"),
    offset: offset.map((part) => checkedRange(part, -1, 1, "offset")),
  };
  if (shadow !== null) {
    const { color, distance, angle, softness = 0 } = shadow;
    style.shadow = {
      color: normalizedColor(color, "shadow.color"),
      distance: checkedRange(distance, 0, 200, "shadow distance"),
      angle: checkedRange(angle, 0, 360, "shadow angle"),
      softness: checkedRange(softness, 0, 50, "shadow softness"),
    };
  }
  if (!Array.isArray(shapes)) throw new TypeError("shapes must be an array");
  if (shapes.length > MAX_TITLE_SHAPES) throw new RangeError(`a title holds at most ${MAX_TITLE_SHAPES} shapes`);
  if (shapes.length > 0) style.shapes = shapes.map(titleShapeValue);
  if (animation !== null) style.animation = titleAnimationValue(animation);
  return style;
}

/** The font families Prism packages for captions and titles
 * (docs/QUESTIONS.md, "Caption and title fonts"). */
export const FONT_FAMILIES = Object.freeze(["Inter", "Montserrat", "Oswald", "Merriweather", "JetBrains Mono"]);

/** The built-in caption styles (docs/QUESTIONS.md, "Caption style scripting"). */
export const CAPTION_STYLE_PRESETS = Object.freeze({
  Standard: {},
  Broadcast: { size: 0.045, bold: false, background: { red: 0, green: 0, blue: 0, alpha: 0.85 } },
  Outline: { outline: { color: { red: 0, green: 0, blue: 0, alpha: 1 }, width: 0.12 }, background: null, shadow: { red: 0, green: 0, blue: 0, alpha: 0.6 } },
  Social: { size: 0.08, allCaps: true, fill: { red: 1, green: 0.86, blue: 0.2, alpha: 1 }, outline: { color: { red: 0, green: 0, blue: 0, alpha: 1 }, width: 0.16 }, background: null, placement: "middle" },
});

/** A checked caption style. Settings left out take the Standard preset's
 * value; `null` turns an outline, box (background) or shadow off. */
export function captionStyleValue({
  size = 0.05, bold = true, italic = false, allCaps = false,
  fill = { red: 1, green: 1, blue: 1, alpha: 1 }, outline = null,
  background = { red: 0, green: 0, blue: 0, alpha: 0.6 }, shadow = null,
  alignment = "center", placement = "bottom", font = "Inter", ...unknown
} = {}) {
  const extra = Object.keys(unknown);
  if (extra.length > 0) throw new TypeError(`unknown caption style settings ${extra.join(", ")}`);
  for (const [name, flag] of Object.entries({ bold, italic, allCaps })) {
    if (typeof flag !== "boolean") throw new TypeError(`${name} must be a boolean`);
  }
  if (!["left", "center", "right"].includes(alignment)) throw new RangeError("caption alignment is left, center or right");
  if (!["bottom", "middle", "top"].includes(placement)) throw new RangeError("caption placement is bottom, middle or top");
  if (!FONT_FAMILIES.includes(font)) throw new RangeError(`caption font is one of ${FONT_FAMILIES.join(", ")}`);
  return {
    size: checkedRange(size, 0.02, 0.12, "caption size"),
    bold, italic, allCaps,
    fill: normalizedColor(fill, "fill"),
    outline: outline === null ? null : { color: normalizedColor(outline.color, "outline.color"), width: checkedRange(outline.width, 0.01, 0.3, "outline width") },
    background: background === null ? null : normalizedColor(background, "background"),
    shadow: shadow === null ? null : normalizedColor(shadow, "shadow"),
    alignment, placement, font,
  };
}

/** Sets a sequence's caption style; null gives it the standard look. */
export function setCaptionStyle({ sequenceId, style = null }) {
  return { type: "setCaptionStyle", sequenceId, style: style === null ? null : captionStyleValue(style) };
}

/** Gives a caption track its own style; null makes it use the sequence's. */
export function setCaptionTrackStyle({ sequenceId, index, style = null }) {
  return { type: "setCaptionTrackStyle", sequenceId, index, style: style === null ? null : captionStyleValue(style) };
}

export function setTitleStyle({ sequenceId, titleId, style }) {
  return { type: "setTitleStyle", sequenceId, titleId, style: titleStyleValue(style) };
}

/** Adds optional linked-clip IDs ({ clipId, newClipId } entries) and a new link ID. */
function withLinkedIds(operation, linkedIds, newLinkId) {
  const entries = linkedIds ?? [];
  const members = entries.map((entry) => entry.clipId);
  if (new Set(members).size !== members.length) throw new RangeError("each linked clip may be named once");
  if (entries.length > 0) {
    operation.linkedIds = entries.map(({ clipId, newClipId }) => ({ clipId, newClipId }));
  }
  if (newLinkId !== undefined) operation.newLinkId = newLinkId;
  return operation;
}

export function duplicateClip({ sequenceId, trackId, clipId, newClipId, timelineStart, linkedIds, newLinkId }) {
  if (!(timelineStart instanceof RationalTime)) throw new TypeError("timelineStart must be RationalTime");
  return withLinkedIds(
    { type: "duplicateClip", sequenceId, trackId, clipId, newClipId, timelineStart: timelineStart.toJSON() },
    linkedIds, newLinkId,
  );
}

export function rippleDelete({ sequenceId, trackId, clipId }) {
  return { type: "rippleDelete", sequenceId, trackId, clipId };
}

/** Groups two or more clips on distinct tracks so they edit together. */
export function linkClips({ sequenceId, linkId, clipIds }) {
  if (!Array.isArray(clipIds) || clipIds.length < 2) throw new TypeError("a link needs at least two clips");
  if (new Set(clipIds).size !== clipIds.length) throw new TypeError("linked clips must be distinct");
  return { type: "linkClips", sequenceId, linkId, clipIds: [...clipIds] };
}

function clipRefs(clips) {
  if (!Array.isArray(clips) || clips.length === 0) throw new TypeError("a selection needs at least one clip");
  if (new Set(clips.map((clip) => clip.clipId)).size !== clips.length) throw new TypeError("selected clips must be distinct");
  return clips.map(({ trackId, clipId }) => ({ trackId, clipId }));
}

/** Moves a multiselection (and linked partners) by one exact delta. */
export function moveClips({ sequenceId, clips, delta }) {
  if (!(delta instanceof RationalTime)) throw new TypeError("delta must be RationalTime");
  return { type: "moveClips", sequenceId, clips: clipRefs(clips), delta: delta.toJSON() };
}

/** Deletes a multiselection (and linked partners), leaving gaps. */
export function deleteClips({ sequenceId, clips }) {
  return { type: "deleteClips", sequenceId, clips: clipRefs(clips) };
}

/** Ripple-deletes a selection plus linked partners in one step; other sync-locked tracks close the same range. */
/** Closes the empty range [start, end) on a track; other sync-locked tracks close the same range. */
export function rippleDeleteGap({ sequenceId, trackId, start, end }) {
  if (!(start instanceof RationalTime) || !(end instanceof RationalTime)) throw new TypeError("start and end must be RationalTime");
  if (start.value * end.timescale >= end.value * start.timescale) throw new RangeError("gap start must be before its end");
  return { type: "rippleDeleteGap", sequenceId, trackId, start: start.toJSON(), end: end.toJSON() };
}

export function rippleDeleteClips({ sequenceId, clips }) {
  return { type: "rippleDeleteClips", sequenceId, clips: clipRefs(clips) };
}

/** Moves one clip edge and ripples later material on unlocked tracks. */
export function rippleTrim({ sequenceId, trackId, clipId, edge, delta }) {
  if (!["start", "end"].includes(edge)) throw new TypeError("edge must be start or end");
  if (!(delta instanceof RationalTime)) throw new TypeError("delta must be RationalTime");
  if (delta.value === 0) throw new TypeError("delta must be non-zero");
  return { type: "rippleTrim", sequenceId, trackId, clipId, edge, delta: delta.toJSON() };
}

/** One source range on one target track: { trackId, clipId, mediaId, sourceStart, sourceDuration }. */
function editPlacements(placements) {
  if (!Array.isArray(placements) || placements.length === 0) throw new RangeError("an edit needs at least one placement");
  if (new Set(placements.map((p) => p.trackId)).size !== placements.length) throw new RangeError("each target track may be used once");
  for (const p of placements) {
    if (!(p.sourceStart instanceof RationalTime) || !(p.sourceDuration instanceof RationalTime)) {
      throw new TypeError("placement times must be RationalTime");
    }
  }
  const first = placements[0].sourceDuration;
  if (placements.some((p) => p.sourceDuration.value * first.timescale !== first.value * p.sourceDuration.timescale)) {
    throw new RangeError("placements must share one duration");
  }
  return placements.map(({ trackId, clipId, mediaId, sourceStart, sourceDuration }) => ({
    trackId, clipId, mediaId, sourceStart: sourceStart.toJSON(), sourceDuration: sourceDuration.toJSON(),
  }));
}

function idPairs(entries, key, newKey) {
  const list = entries ?? [];
  if (new Set(list.map((entry) => entry[key])).size !== list.length) throw new RangeError(`each ${key} may be named once`);
  return list.map((entry) => ({ [key]: entry[key], [newKey]: entry[newKey] }));
}

function edit(type, time, linkId, fields) {
  if (!(time instanceof RationalTime)) throw new TypeError("time must be RationalTime");
  const operation = { type, ...fields, time: time.toJSON() };
  if (linkId !== undefined) operation.linkId = linkId;
  return operation;
}

/**
 * Splits clips straddling `time` on unlocked tracks, ripples later material by
 * the placement duration and places new clips. `splitIds` gives each
 * straddling clip's right half an ID; `splitLinkIds` gives each split group's
 * right-hand side a link ID when it keeps two or more clips.
 */
export function insertEdit({ sequenceId, time, placements, splitIds, splitLinkIds, linkId }) {
  return edit("insertEdit", time, linkId, {
    sequenceId, placements: editPlacements(placements),
    splitIds: idPairs(splitIds, "clipId", "newClipId"),
    splitLinkIds: idPairs(splitLinkIds, "linkId", "newLinkId"),
  });
}

/** Replaces material under [time, time + duration) on the target tracks, without ripple. */
export function overwriteEdit({ sequenceId, time, placements, splitIds, linkId }) {
  return edit("overwriteEdit", time, linkId, {
    sequenceId, placements: editPlacements(placements),
    splitIds: idPairs(splitIds, "clipId", "newClipId"),
  });
}

function range(type, { sequenceId, trackIds, start, end, splitIds }) {
  if (!Array.isArray(trackIds) || trackIds.length === 0) throw new RangeError("a range edit needs at least one target track");
  if (new Set(trackIds).size !== trackIds.length) throw new RangeError("target tracks must be distinct");
  if (!(start instanceof RationalTime) || !(end instanceof RationalTime)) throw new TypeError("start and end must be RationalTime");
  if (start.value * end.timescale >= end.value * start.timescale) throw new RangeError("range start must be before its end");
  return {
    type, sequenceId, trackIds: [...trackIds], start: start.toJSON(), end: end.toJSON(),
    splitIds: idPairs(splitIds, "clipId", "newClipId"),
  };
}

/** Removes material in [start, end) on the target tracks, leaving a gap. */
export function liftRange(fields) { return range("liftRange", fields); }

/** Lifts [start, end) on the target tracks, then closes the gap under the ripple rule. */
export function extractRange(fields) { return range("extractRange", fields); }

export const CLIPBOARD_VERSION = 1;

function coversExactly(entries, key, expected, label) {
  const named = new Set(entries.map((entry) => entry[key]));
  if (named.size !== entries.length || named.size !== expected.size || [...expected].some((id) => !named.has(id))) {
    throw new RangeError(`${label} must give every payload item exactly one new ID`);
  }
}

/**
 * Pastes a clipboard payload (the JSON a host produced from a copy) at `time`
 * from `baseTrackId` down, in "insert" or "overwrite" mode. `clipIds` and
 * `linkIds` give every payload clip and link a new ID.
 */
export function pasteClips({ sequenceId, payload, time, baseTrackId, mode, clipIds, linkIds, splitIds, splitLinkIds }) {
  if (!["insert", "overwrite"].includes(mode)) throw new TypeError("mode must be insert or overwrite");
  if (!(time instanceof RationalTime)) throw new TypeError("time must be RationalTime");
  if (payload?.version !== CLIPBOARD_VERSION || !Array.isArray(payload.clips) || payload.clips.length === 0) {
    throw new RangeError("payload must be a non-empty version 1 clipboard");
  }
  coversExactly(clipIds ?? [], "clipId", new Set(payload.clips.map((clip) => clip.sourceId)), "clipIds");
  coversExactly(linkIds ?? [], "linkId", new Set((payload.links ?? []).map((link) => link.sourceId)), "linkIds");
  return {
    type: "pasteClips", sequenceId, payload, time: time.toJSON(), baseTrackId, mode,
    clipIds: idPairs(clipIds, "clipId", "newClipId"),
    linkIds: idPairs(linkIds, "linkId", "newLinkId"),
    splitIds: idPairs(splitIds, "clipId", "newClipId"),
    splitLinkIds: idPairs(splitLinkIds, "linkId", "newLinkId"),
  };
}

/** Dissolves a link group; its clips stay on the timeline. */
export function unlinkClips({ sequenceId, linkId }) {
  return { type: "unlinkClips", sequenceId, linkId };
}

export function addTransition({ sequenceId, id, outgoingClip, incomingClip, duration, alignment = "centered", kind = "dissolve" }) {
  if (!(duration instanceof RationalTime)) throw new TypeError("duration must be RationalTime");
  if (!["startAtCut", "centered", "endAtCut"].includes(alignment)) throw new TypeError("invalid transition alignment");
  if (![...VIDEO_TRANSITION_KINDS, "constantPower", "constantGain", "exponentialFade"].includes(kind)) throw new TypeError(`kind must be one of ${VIDEO_TRANSITION_KINDS.join(", ")}, constantPower, constantGain or exponentialFade`);
  return { type: "addTransition", sequenceId, id, outgoingClip, incomingClip, duration: duration.toJSON(), alignment, kind };
}

export function deleteTransition({ sequenceId, transitionId }) {
  return { type: "deleteTransition", sequenceId, transitionId };
}

export function insertClip({ sequenceId, trackId, id, mediaId, timelineStart, sourceStart, sourceDuration }) {
  for (const time of [timelineStart, sourceStart, sourceDuration]) {
    if (!(time instanceof RationalTime)) throw new TypeError("clip times must be RationalTime");
  }
  return {
    type: "insertClip", sequenceId, trackId, id, mediaId,
    timelineStart: timelineStart.toJSON(), sourceStart: sourceStart.toJSON(),
    sourceDuration: sourceDuration.toJSON(),
  };
}

export function clipTransform({ positionX = 0, positionY = 0, scaleX = 1, scaleY = 1, rotationDegrees = 0, anchorX = 0.5, anchorY = 0.5, opacity = 1, cropLeft = 0, cropTop = 0, cropRight = 0, cropBottom = 0 } = {}) {
  const values = [positionX, positionY, scaleX, scaleY, rotationDegrees, anchorX, anchorY, opacity, cropLeft, cropTop, cropRight, cropBottom];
  if (!values.every(Number.isFinite)) throw new TypeError("transform values must be finite numbers");
  if (scaleX <= 0 || scaleY <= 0) throw new TypeError("transform scale must be positive");
  if (![anchorX, anchorY, opacity, cropLeft, cropTop, cropRight, cropBottom].every((value) => value >= 0 && value <= 1)) throw new TypeError("anchor, opacity, and crop values must be normalized");
  if (cropLeft + cropRight >= 1 || cropTop + cropBottom >= 1) throw new TypeError("crop must retain a positive source area");
  return { positionX, positionY, scaleX, scaleY, rotationDegrees, anchorX, anchorY, opacity, cropLeft, cropTop, cropRight, cropBottom };
}

export function setClipTransform({ sequenceId, trackId, clipId, transform }) {
  const validated = clipTransform(transform);
  return { type: "setClipTransform", sequenceId, trackId, clipId, transform: validated };
}

const KEYFRAME_PROPERTIES = new Set(["positionX", "positionY", "scaleX", "scaleY", "rotation", "opacity", "audioGain"]);

/** The keyframe property for setting `setting` of the effect at stack position
 * `index` (settings in the order the effect lists them). */
export function effectProperty(index, setting) {
  for (const [name, value] of [["index", index], ["setting", setting]]) {
    if (!Number.isInteger(value) || value < 0 || value > 255) throw new RangeError(`effect ${name} must be an integer from 0 to 255`);
  }
  return { effect: { index, setting } };
}

function checkKeyframeProperty(property) {
  if (typeof property === "string" && KEYFRAME_PROPERTIES.has(property)) return;
  if (property !== null && typeof property === "object" && Object.keys(property).length === 1 && property.effect !== null && typeof property.effect === "object") {
    effectProperty(property.effect.index, property.effect.setting);
    return;
  }
  throw new TypeError("unsupported keyframe property");
}
const KEYFRAME_INTERPOLATIONS = new Set(["hold", "linear", "easeIn", "easeOut", "easeInOut"]);

/** A custom keyframe ease (docs/QUESTIONS.md, "Keyframe graphs"): the curve
 * leaves through (outX, outY) and arrives through (inX, inY), each a fraction
 * 0 to 1 of the segment's time and value change. */
export function bezierEase(outX, outY, inX, inY) {
  const handles = [outX, outY, inX, inY].map((value) => checkedRange(value, 0, 1, "bezier handle"));
  return { bezier: { outX: handles[0], outY: handles[1], inX: handles[2], inY: handles[3] } };
}

function checkInterpolation(interpolation) {
  if (typeof interpolation === "string" && KEYFRAME_INTERPOLATIONS.has(interpolation)) return;
  const bezier = interpolation?.bezier;
  if (bezier && Object.keys(interpolation).length === 1) {
    bezierEase(bezier.outX, bezier.outY, bezier.inX, bezier.inY);
    return;
  }
  throw new TypeError("unsupported keyframe interpolation");
}

export function setClipKeyframe({ sequenceId, trackId, clipId, property, time, value, interpolation = "linear" }) {
  checkKeyframeProperty(property);
  if (!(time instanceof RationalTime)) throw new TypeError("time must be a RationalTime");
  if (!Number.isFinite(value)) throw new TypeError("keyframe value must be finite");
  checkInterpolation(interpolation);
  return { type: "setClipKeyframe", sequenceId, trackId, clipId, property, time: time.toJSON(), value, interpolation };
}

export function deleteClipKeyframe({ sequenceId, trackId, clipId, property, time }) {
  checkKeyframeProperty(property);
  if (!(time instanceof RationalTime)) throw new TypeError("time must be a RationalTime");
  return { type: "deleteClipKeyframe", sequenceId, trackId, clipId, property, time: time.toJSON() };
}

export class RationalTime {
  constructor(value, timescale) {
    if (!Number.isInteger(value) || !Number.isInteger(timescale) || timescale <= 0) {
      throw new TypeError("value must be an integer and timescale must be greater than zero");
    }
    this.value = value;
    this.timescale = timescale;
  }

  toJSON() {
    return { value: this.value, timescale: this.timescale };
  }
}

export function moveClip({ sequenceId, trackId, clipId, timelineStart }) {
  if (!(timelineStart instanceof RationalTime)) {
    throw new TypeError("timelineStart must be a RationalTime");
  }
  return {
    type: "moveClip",
    sequenceId,
    trackId,
    clipId,
    timelineStart: timelineStart.toJSON(),
  };
}

export function slipClip({ sequenceId, trackId, clipId, sourceDelta }) {
  if (!(sourceDelta instanceof RationalTime)) throw new TypeError("sourceDelta must be RationalTime");
  return { type: "slipClip", sequenceId, trackId, clipId, sourceDelta: sourceDelta.toJSON() };
}

export function rollEdit({ sequenceId, trackId, leftClipId, rightClipId, delta }) {
  if (!(delta instanceof RationalTime)) throw new TypeError("delta must be RationalTime");
  return { type: "rollEdit", sequenceId, trackId, leftClipId, rightClipId, delta: delta.toJSON() };
}

export function slideEdit({ sequenceId, trackId, previousClipId, clipId, nextClipId, delta }) {
  if (!(delta instanceof RationalTime)) throw new TypeError("delta must be RationalTime");
  return { type: "slideEdit", sequenceId, trackId, previousClipId, clipId, nextClipId, delta: delta.toJSON() };
}

export function trimClip({ sequenceId, trackId, clipId, timelineStart, sourceStart, sourceDuration }) {
  for (const time of [timelineStart, sourceStart, sourceDuration]) {
    if (!(time instanceof RationalTime)) throw new TypeError("clip times must be RationalTime");
  }
  return {
    type: "trimClip", sequenceId, trackId, clipId,
    timelineStart: timelineStart.toJSON(), sourceStart: sourceStart.toJSON(),
    sourceDuration: sourceDuration.toJSON(),
  };
}

export function splitClip({ sequenceId, trackId, clipId, rightClipId, timelinePosition, linkedIds, newLinkId }) {
  if (!(timelinePosition instanceof RationalTime)) throw new TypeError("timelinePosition must be a RationalTime");
  return withLinkedIds({
    type: "splitClip", sequenceId, trackId, clipId, rightClipId,
    timelinePosition: timelinePosition.toJSON(),
  }, linkedIds, newLinkId);
}

export function deleteClip({ sequenceId, trackId, clipId }) {
  return { type: "deleteClip", sequenceId, trackId, clipId };
}

export function transaction({ requestId, expectedRevision, label, operations, dryRun = true }) {
  if (!label?.trim()) throw new TypeError("label must not be empty");
  if (!Number.isInteger(expectedRevision) || expectedRevision < 0) {
    throw new TypeError("expectedRevision must be a nonnegative integer");
  }
  if (!Array.isArray(operations)) throw new TypeError("operations must be an array");
  if (typeof dryRun !== "boolean") throw new TypeError("dryRun must be a boolean");
  return {
    requestId,
    apiVersion: API_VERSION,
    expectedRevision,
    label,
    dryRun,
    operations,
  };
}

function audioGain(gain) {
  if (typeof gain !== "number" || !Number.isFinite(gain) || gain < 0 || gain > 4) {
    throw new RangeError("gain must be from 0 to 4");
  }
  return gain;
}

/** Sets an audio track's linear gain (0 to 4). */
export function setTrackGain({ sequenceId, trackId, gain }) {
  return { type: "setTrackGain", sequenceId, trackId, gain: audioGain(gain) };
}

/** Sets an audio track's pan from -1 (left) to 1 (right). */
export function setTrackPan({ sequenceId, trackId, pan }) {
  if (typeof pan !== "number" || !Number.isFinite(pan) || pan < -1 || pan > 1) {
    throw new RangeError("pan must be from -1 to 1");
  }
  return { type: "setTrackPan", sequenceId, trackId, pan };
}

/** Sets a pre-fader limiter ceiling from -40 to 0 dBFS, or null to bypass. */
export function setTrackLimiter({ sequenceId, trackId, ceilingDb }) {
  if (ceilingDb !== null && (!Number.isFinite(ceilingDb) || ceilingDb < -40 || ceilingDb > 0)) {
    throw new RangeError("ceilingDb must be from -40 to 0, or null");
  }
  return { type: "setTrackLimiter", sequenceId, trackId, ceilingDb };
}

/**
 * Marks a voice track (`voice: true`), or sets how a track ducks under voice
 * tracks: `ducking` is null or `{ depthDb, thresholdDb, fadeMs }`, each
 * optional (defaults 12 dB, -40 dBFS, 250 ms). A voice track cannot duck.
 */
export function setTrackDucking({ sequenceId, trackId, voice = false, ducking = null }) {
  if (typeof voice !== "boolean") throw new TypeError("voice must be a boolean");
  if (ducking === null) return { type: "setTrackDucking", sequenceId, trackId, voice, ducking };
  if (voice) throw new RangeError("a voice track cannot duck");
  const { depthDb = 12, thresholdDb = -40, fadeMs = 250 } = ducking;
  for (const [name, value, low, high] of [["depthDb", depthDb, 1, 40], ["thresholdDb", thresholdDb, -70, -10], ["fadeMs", fadeMs, 10, 2000]]) {
    if (!Number.isFinite(value) || value < low || value > high) throw new RangeError(`${name} must be from ${low} to ${high}`);
  }
  return { type: "setTrackDucking", sequenceId, trackId, voice, ducking: { depthDb, thresholdDb, fadeMs } };
}

/** Sets stereo width (0 to 2, with 1 neutral) and polarity. */
export function setTrackEffects({ sequenceId, trackId, stereoWidth, invertPolarity }) {
  if (!Number.isFinite(stereoWidth) || stereoWidth < 0 || stereoWidth > 2) {
    throw new RangeError("stereoWidth must be from 0 to 2");
  }
  if (typeof invertPolarity !== "boolean") throw new TypeError("invertPolarity must be a boolean");
  return { type: "setTrackEffects", sequenceId, trackId, stereoWidth, invertPolarity };
}

/** Solos or unsolos an audio track. */
export function setTrackSolo({ sequenceId, trackId, solo }) {
  if (typeof solo !== "boolean") throw new TypeError("solo must be a boolean");
  return { type: "setTrackSolo", sequenceId, trackId, solo };
}

/** Sets linear fades at an audio clip's start and end. */
export function setClipFades({ sequenceId, trackId, clipId, fadeIn, fadeOut }) {
  if (!(fadeIn instanceof RationalTime) || !(fadeOut instanceof RationalTime)) {
    throw new TypeError("fades must be RationalTime");
  }
  if (fadeIn.value < 0 || fadeOut.value < 0) throw new RangeError("fades must not be negative");
  return { type: "setClipFades", sequenceId, trackId, clipId, fadeIn: fadeIn.toJSON(), fadeOut: fadeOut.toJSON() };
}

/** Sets a sequence's linear master gain (0 to 4). */
export function setMasterGain({ sequenceId, gain }) {
  return { type: "setMasterGain", sequenceId, gain: audioGain(gain) };
}
