/**
 * Helpers for first-party and user recipes (Node).
 *
 * A recipe reads its inputs and, with the `project.read` permission, a
 * read-only snapshot of the project in protocol shape (never storage
 * details). It answers with one transaction (and optionally one export)
 * printed as JSON; the host validates permissions, the revision and every
 * operation before anything changes.
 */
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";

const MAX_TIMESCALE = 2n ** 32n - 1n;

function gcd(a, b) {
  a = a < 0n ? -a : a;
  b = b < 0n ? -b : b;
  while (b !== 0n) [a, b] = [b, a % b];
  return a;
}

/** An exact rational number of seconds. */
export class Rational {
  constructor(numerator, denominator = 1n) {
    let n = BigInt(numerator);
    let d = BigInt(denominator);
    if (d === 0n) throw new RangeError("denominator must not be zero");
    if (d < 0n) [n, d] = [-n, -d];
    const divisor = gcd(n, d) || 1n;
    this.n = n / divisor;
    this.d = d / divisor;
  }

  /** From a protocol time, a Rational, an integer or a decimal string/number. */
  static from(value) {
    if (value instanceof Rational) return value;
    if (value && typeof value === "object") return new Rational(value.value, value.timescale);
    const text = String(value);
    const match = /^(-?)(\d+)(?:\.(\d+))?$/.exec(text);
    if (!match) throw new TypeError(`not an exact decimal: ${text}`);
    const digits = match[3] ?? "";
    const n = BigInt(`${match[2]}${digits}`) * (match[1] ? -1n : 1n);
    return new Rational(n, 10n ** BigInt(digits.length));
  }

  add(other) { const o = Rational.from(other); return new Rational(this.n * o.d + o.n * this.d, this.d * o.d); }
  sub(other) { const o = Rational.from(other); return new Rational(this.n * o.d - o.n * this.d, this.d * o.d); }
  mul(other) { const o = Rational.from(other); return new Rational(this.n * o.n, this.d * o.d); }
  div(other) { const o = Rational.from(other); return new Rational(this.n * o.d, this.d * o.n); }
  cmp(other) { const o = Rational.from(other); const left = this.n * o.d; const right = o.n * this.d; return left < right ? -1 : left > right ? 1 : 0; }
  lt(other) { return this.cmp(other) < 0; }
  gt(other) { return this.cmp(other) > 0; }
  isZero() { return this.n === 0n; }
  toNumber() { return Number(this.n) / Number(this.d); }

  /** The protocol time `{ value, timescale }`. */
  toJSON() {
    if (this.d > MAX_TIMESCALE) throw new RangeError("time needs a timescale above 2^32 - 1");
    if (this.n > BigInt(Number.MAX_SAFE_INTEGER) || this.n < -BigInt(Number.MAX_SAFE_INTEGER)) {
      throw new RangeError("time value is not a safe integer");
    }
    return { value: Number(this.n), timescale: Number(this.d) };
  }
}

/** The validated recipe inputs. */
export function inputs() {
  return JSON.parse(process.env.PRISM_RECIPE_INPUTS ?? "{}");
}

/** The project revision the transaction must expect. */
export function revision() {
  const value = Number(process.env.PRISM_PROJECT_REVISION);
  if (!Number.isSafeInteger(value)) throw new TypeError("PRISM_PROJECT_REVISION is not set");
  return value;
}

/** The read-only project snapshot (requires the project.read permission). */
export function project() {
  const path = process.env.PRISM_PROJECT_SNAPSHOT;
  if (!path) throw new Error("the project snapshot needs the project.read permission");
  return JSON.parse(readFileSync(path, "utf8"));
}

/** A fresh object ID for operations that create objects. */
export function newId() {
  return randomUUID();
}

/** The configured ffmpeg or ffprobe executable. */
export function mediaTool(name) {
  const variable = { ffmpeg: "PRISM_FFMPEG", ffprobe: "PRISM_FFPROBE" }[name];
  const executable = variable && process.env[variable];
  if (!executable) throw new Error(`${variable ?? name} is not set`);
  return executable;
}

/** Duration (exact; null for still images), video size and audio presence of a media file. */
export function probe(path) {
  const output = execFileSync(mediaTool("ffprobe"), [
    "-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height,channels",
    "-of", "json", path,
  ], { encoding: "utf8", timeout: 30_000 });
  const metadata = JSON.parse(output);
  const streams = metadata.streams ?? [];
  const video = streams.find((stream) => stream.codec_type === "video");
  const audio = streams.find((stream) => stream.codec_type === "audio");
  return {
    duration: metadata.format?.duration ? Rational.from(metadata.format.duration) : null,
    width: video ? Number(video.width) : null,
    height: video ? Number(video.height) : null,
    hasVideo: Boolean(video),
    hasAudio: Boolean(audio),
    channels: audio ? Number(audio.channels ?? 2) : 0,
  };
}

/** Export formats (docs/QUESTIONS.md, "Export formats") and the extension
 * each writes. */
export const EXPORT_FORMATS = Object.freeze({
  h264: "mp4", h265: "mp4", "prores-hq": "mov", prores: "mov", "prores-lt": "mov",
  "prores-proxy": "mov", "dnxhr-hqx": "mov", "dnxhr-hq": "mov", "dnxhr-sq": "mov",
  "dnxhr-lb": "mov", "dnxhr-444": "mov", vp9: "webm", wav: "wav", mp3: "mp3",
});

/** One export for `emit`. `loudness` normalises the mix: "web" (-14 LUFS),
 * "broadcast" (-23 LUFS), or { lufs: -40 to -5, truePeakDbtp: -12 to 0
 * (default -1) }. `loudnessReport` also writes `<name>.loudness.txt` beside
 * the output, and `limiter` lets a true-peak limiter turn peaks down (up to
 * 12 dB) so the mix reaches the target; both need `loudness`. `format` is a
 * key of `EXPORT_FORMATS` (H.264 MP4 when left out); `output` must end in its
 * extension. */
export function exportRequest({
  sequenceId, output, preset, loudness = null, loudnessReport = false, limiter = false,
  captions = null, format = null,
}) {
  const request = { sequenceId, output, preset };
  if (format !== null) {
    const extension = Object.hasOwn(EXPORT_FORMATS, format) ? EXPORT_FORMATS[format] : null;
    if (extension === null) throw new RangeError(`unknown export format ${JSON.stringify(format)}`);
    if (!output.toLowerCase().endsWith(`.${extension}`)) {
      throw new RangeError(`a ${format} export ends in .${extension}`);
    }
    request.format = format;
  }
  if (captions !== null) request.captions = captionOptions(captions);
  if (loudnessReport) {
    if (loudness === null) throw new RangeError("loudnessReport needs a loudness target");
    request.loudnessReport = true;
  }
  if (limiter) {
    if (loudness === null) throw new RangeError("limiter needs a loudness target");
    request.limiter = true;
  }
  if (loudness === null) return request;
  if (typeof loudness === "string") {
    if (loudness !== "web" && loudness !== "broadcast") {
      throw new RangeError(`unknown loudness target ${JSON.stringify(loudness)}`);
    }
    return { ...request, loudness };
  }
  const lufs = Number(loudness.lufs);
  const truePeakDbtp = Number(loudness.truePeakDbtp ?? -1);
  if (!(lufs >= -40 && lufs <= -5 && truePeakDbtp >= -12 && truePeakDbtp <= 0)) {
    throw new RangeError("loudness needs -40 to -5 LUFS and a -12 to 0 dBTP ceiling");
  }
  return { ...request, loudness: { lufs, truePeakDbtp } };
}

/** Checks an export's `captions` options (`{ burnIn, file: "srt" | "vtt",
 * embed, tracks }`, `tracks` being the track indices that get a file and a
 * stream) and keeps the ones set. */
export function captionOptions(captions) {
  const unknown = Object.keys(captions)
    .filter((key) => !["burnIn", "file", "embed", "tracks"].includes(key));
  if (unknown.length > 0) throw new RangeError(`unknown caption options ${unknown.join(", ")}`);
  const { burnIn = false, file = null, embed = false, tracks = null } = captions;
  if (file !== null && file !== "srt" && file !== "vtt") {
    throw new RangeError(`unknown caption file ${JSON.stringify(file)}; use "srt" or "vtt"`);
  }
  if (tracks !== null && !validTracks(tracks)) {
    throw new RangeError("caption tracks must be a non-empty list of distinct track indices");
  }
  return {
    ...(burnIn === true ? { burnIn: true } : {}),
    ...(file !== null ? { file } : {}),
    ...(embed === true ? { embed: true } : {}),
    ...(tracks !== null ? { tracks: [...tracks] } : {}),
  };
}

function validTracks(tracks) {
  return Array.isArray(tracks) && tracks.length > 0
    && tracks.every((index) => Number.isSafeInteger(index) && index >= 0)
    && new Set(tracks).size === tracks.length;
}

/** Prints the recipe's answer: one transaction and up to eight exports
 * (`exportRequest` for one, `exportRequests` for several, run in order). */
export function emit({ operations, label, exportRequest = null, exportRequests = [], dryRun = false }) {
  const transaction = {
    requestId: newId(), apiVersion: "1", expectedRevision: revision(),
    label, dryRun, operations,
  };
  const exports = [...(exportRequest ? [exportRequest] : []), ...exportRequests];
  if (exports.length > 8) throw new RangeError("a recipe may request at most 8 exports");
  const answer = exports.length > 0 ? { transaction, exports } : transaction;
  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
