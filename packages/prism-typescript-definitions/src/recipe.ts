/**
 * Typed helpers for TypeScript recipes, runnable directly by Node's type
 * stripping (erasable syntax only).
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
import type { AudioEffect, AudioType, BlendMode, FrameSampling, MarkerColor, Operation, RationalTime, TitleValue, VideoEffect } from "./index.ts";

export interface ClipTransformSnapshot {
  readonly positionX: number; readonly positionY: number; readonly scaleX: number; readonly scaleY: number;
  readonly rotationDegrees: number; readonly anchorX: number; readonly anchorY: number; readonly opacity: number;
  readonly cropLeft: number; readonly cropTop: number; readonly cropRight: number; readonly cropBottom: number;
}
export interface ClipSnapshot {
  readonly id: string; readonly mediaId: string; readonly timelineStart: RationalTime; readonly sourceStart: RationalTime;
  readonly sourceDuration: RationalTime; readonly speed: RationalTime; readonly hold?: RationalTime; readonly blendMode?: BlendMode; readonly frameSampling?: FrameSampling; readonly maintainPitch?: boolean; readonly audioType?: AudioType; readonly effects?: readonly VideoEffect[]; readonly audioEffects?: readonly AudioEffect[]; readonly transform: ClipTransformSnapshot; readonly fadeIn: RationalTime;
  readonly fadeOut: RationalTime; readonly keyframes: readonly KeyframeSnapshot[];
}
export interface KeyframeSnapshot {
  readonly property: "positionX" | "positionY" | "scaleX" | "scaleY" | "rotation" | "opacity" | "audioGain";
  readonly time: RationalTime; readonly value: number; readonly interpolation: "hold" | "linear" | "easeIn" | "easeOut" | "easeInOut" | { readonly bezier: { readonly outX: number; readonly outY: number; readonly inX: number; readonly inY: number } };
}
export interface TrackSnapshot {
  readonly id: string; readonly kind: "video" | "audio"; readonly locked: boolean; readonly syncLocked: boolean; readonly visible: boolean;
  readonly muted: boolean; readonly gain: number; readonly pan: number; readonly solo: boolean; readonly stereoWidth?: number; readonly invertPolarity?: boolean; readonly limiterDb?: number; readonly voice?: boolean; readonly ducking?: { readonly depthDb: number; readonly thresholdDb: number; readonly fadeMs: number }; readonly audioEffects?: readonly AudioEffect[]; readonly clips: readonly ClipSnapshot[];
}
export interface SequenceSnapshot {
  readonly id: string; readonly name: string; readonly frameRate: RationalTime; readonly width: number; readonly height: number;
  readonly duration: RationalTime; readonly masterGain: number; readonly tracks: readonly TrackSnapshot[];
  readonly markers: readonly { readonly id: string; readonly time: RationalTime; readonly label: string; readonly color: MarkerColor; readonly duration?: RationalTime; readonly comment?: string }[];
  readonly titles: readonly TitleValue[];
  readonly captions: readonly { readonly id: string; readonly start: RationalTime; readonly duration: RationalTime; readonly text: string }[];
  readonly transitions: readonly {
    readonly id: string; readonly outgoingClip: string; readonly incomingClip: string; readonly duration: RationalTime;
    readonly alignment: "startAtCut" | "centered" | "endAtCut";
  }[];
  readonly links: readonly { readonly id: string; readonly clipIds: readonly string[] }[];
}
export interface ProjectSnapshot {
  readonly version: number; readonly name: string; readonly revision: number;
  readonly media: readonly {
    readonly id: string; readonly sourcePath: string; readonly proxyPath?: string;
    /** Clip markers on this media, in source-time order. */
    readonly markers: readonly { readonly id: string; readonly time: RationalTime; readonly label: string; readonly color: MarkerColor; readonly duration?: RationalTime; readonly comment?: string }[];
  }[];
  readonly sequences: readonly SequenceSnapshot[];
  readonly luts?: readonly { readonly id: string; readonly sourcePath: string }[];
}
export interface MediaProbe {
  /** Null for still images, which have no duration. */
  readonly duration: Rational | null; readonly width: number | null; readonly height: number | null;
  readonly hasVideo: boolean; readonly hasAudio: boolean; readonly channels: number;
}
/** Loudness to normalise an export's mix to: "web" (-14 LUFS), "broadcast"
 * (-23 LUFS), or a custom target (-40 to -5 LUFS, ceiling -12 to 0 dBTP,
 * default -1). */
export type LoudnessRequest = "web" | "broadcast" | { readonly lufs: number; readonly truePeakDbtp?: number };
/** Export formats (docs/QUESTIONS.md, "Export formats") and the extension
 * each writes. */
export const EXPORT_FORMATS = {
  h264: "mp4", h265: "mp4", "prores-hq": "mov", prores: "mov", "prores-lt": "mov",
  "prores-proxy": "mov", "dnxhr-hqx": "mov", "dnxhr-hq": "mov", "dnxhr-sq": "mov",
  "dnxhr-lb": "mov", "dnxhr-444": "mov", vp9: "webm", wav: "wav", mp3: "mp3",
} as const;
export type ExportFormat = keyof typeof EXPORT_FORMATS;
export interface ExportRequest {
  readonly sequenceId: string; readonly output: string; readonly preset: string;
  /** What to write; H.264 MP4 when left out. `output` ends in its extension. */
  readonly format?: ExportFormat;
  readonly loudness?: LoudnessRequest;
  /** Write `<name>.loudness.txt` beside the output; needs `loudness`. */
  readonly loudnessReport?: boolean;
  /** Limit true peaks (up to 12 dB) so the mix reaches `loudness`. */
  readonly limiter?: boolean;
  readonly captions?: CaptionOptions;
}

/** Captions on an export: burn the shown tracks in, write a caption file
 * per track beside the output, and/or embed each track as a subtitle
 * stream; `tracks` limits the file and the streams to those track
 * indices. */
export interface CaptionOptions {
  readonly burnIn?: boolean; readonly file?: "srt" | "vtt"; readonly embed?: boolean;
  readonly tracks?: readonly number[];
}

/** Checks an export's caption options and keeps the ones set. */
export function captionOptions(captions: CaptionOptions): CaptionOptions {
  const unknown = Object.keys(captions)
    .filter((key) => !["burnIn", "file", "embed", "tracks"].includes(key));
  if (unknown.length > 0) throw new RangeError(`unknown caption options ${unknown.join(", ")}`);
  const { file, tracks } = captions;
  if (file !== undefined && file !== "srt" && file !== "vtt") {
    throw new RangeError(`unknown caption file ${JSON.stringify(file)}; use "srt" or "vtt"`);
  }
  if (tracks !== undefined && !(tracks.length > 0
    && tracks.every((index) => Number.isSafeInteger(index) && index >= 0)
    && new Set(tracks).size === tracks.length)) {
    throw new RangeError("caption tracks must be a non-empty list of distinct track indices");
  }
  return {
    ...(captions.burnIn === true ? { burnIn: true } : {}),
    ...(file !== undefined ? { file } : {}),
    ...(captions.embed === true ? { embed: true } : {}),
    ...(tracks !== undefined ? { tracks: [...tracks] } : {}),
  };
}

const MAX_TIMESCALE = 2n ** 32n - 1n;

function gcd(a: bigint, b: bigint): bigint {
  let x = a < 0n ? -a : a;
  let y = b < 0n ? -b : b;
  while (y !== 0n) [x, y] = [y, x % y];
  return x;
}

/** An exact rational number of seconds. */
export class Rational {
  readonly n: bigint;
  readonly d: bigint;

  constructor(numerator: bigint | number, denominator: bigint | number = 1n) {
    let n = BigInt(numerator);
    let d = BigInt(denominator);
    if (d === 0n) throw new RangeError("denominator must not be zero");
    if (d < 0n) [n, d] = [-n, -d];
    const divisor = gcd(n, d) || 1n;
    this.n = n / divisor;
    this.d = d / divisor;
  }

  /** From a protocol time, a Rational, an integer or a decimal string/number. */
  static from(value: Rational | RationalTime | number | string): Rational {
    if (value instanceof Rational) return value;
    if (typeof value === "object") return new Rational(value.value, value.timescale);
    const text = String(value);
    const match = /^(-?)(\d+)(?:\.(\d+))?$/.exec(text);
    if (!match) throw new TypeError(`not an exact decimal: ${text}`);
    const digits = match[3] ?? "";
    return new Rational(BigInt(`${match[2]}${digits}`) * (match[1] ? -1n : 1n), 10n ** BigInt(digits.length));
  }

  add(other: Rational | RationalTime | number | string): Rational { const o = Rational.from(other); return new Rational(this.n * o.d + o.n * this.d, this.d * o.d); }
  sub(other: Rational | RationalTime | number | string): Rational { const o = Rational.from(other); return new Rational(this.n * o.d - o.n * this.d, this.d * o.d); }
  mul(other: Rational | RationalTime | number | string): Rational { const o = Rational.from(other); return new Rational(this.n * o.n, this.d * o.d); }
  cmp(other: Rational | RationalTime | number | string): number { const o = Rational.from(other); const l = this.n * o.d; const r = o.n * this.d; return l < r ? -1 : l > r ? 1 : 0; }
  toNumber(): number { return Number(this.n) / Number(this.d); }

  /** The protocol time `{ value, timescale }`. */
  toJSON(): RationalTime {
    if (this.d > MAX_TIMESCALE) throw new RangeError("time needs a timescale above 2^32 - 1");
    return { value: Number(this.n), timescale: Number(this.d) };
  }
}

/** The validated recipe inputs. */
export function inputs<T = Record<string, unknown>>(): T {
  return JSON.parse(process.env.PRISM_RECIPE_INPUTS ?? "{}") as T;
}

/** The project revision the transaction must expect. */
export function revision(): number {
  const value = Number(process.env.PRISM_PROJECT_REVISION);
  if (!Number.isSafeInteger(value)) throw new TypeError("PRISM_PROJECT_REVISION is not set");
  return value;
}

/** The read-only project snapshot (requires the project.read permission). */
export function project(): ProjectSnapshot {
  const path = process.env.PRISM_PROJECT_SNAPSHOT;
  if (!path) throw new Error("the project snapshot needs the project.read permission");
  return JSON.parse(readFileSync(path, "utf8")) as ProjectSnapshot;
}

/** A fresh object ID for operations that create objects. */
export function newId(): string {
  return randomUUID();
}

/** The configured ffmpeg or ffprobe executable. */
export function mediaTool(name: "ffmpeg" | "ffprobe"): string {
  const variable = name === "ffmpeg" ? "PRISM_FFMPEG" : "PRISM_FFPROBE";
  const executable = process.env[variable];
  if (!executable) throw new Error(`${variable} is not set`);
  return executable;
}

/** Duration (exact), video size and audio presence of a media file. */
export function probe(path: string): MediaProbe {
  const output = execFileSync(mediaTool("ffprobe"), [
    "-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height,channels",
    "-of", "json", path,
  ], { encoding: "utf8", timeout: 30_000 });
  const metadata = JSON.parse(output) as {
    format: { duration?: string };
    streams?: { codec_type?: string; width?: number; height?: number; channels?: number }[];
  };
  const streams = metadata.streams ?? [];
  const video = streams.find((stream) => stream.codec_type === "video");
  const audio = streams.find((stream) => stream.codec_type === "audio");
  return {
    duration: metadata.format.duration ? Rational.from(metadata.format.duration) : null,
    width: video?.width ?? null,
    height: video?.height ?? null,
    hasVideo: video !== undefined,
    hasAudio: audio !== undefined,
    channels: audio ? audio.channels ?? 2 : 0,
  };
}

/** One export for `emit`, with its loudness target checked. */
export function exportRequest(options: {
  sequenceId: string; output: string; preset: string; loudness?: LoudnessRequest;
  loudnessReport?: boolean; limiter?: boolean; captions?: CaptionOptions; format?: ExportFormat;
}): ExportRequest {
  const { sequenceId, output, preset, loudness } = options;
  if (options.format !== undefined) {
    const extension: string | undefined = Object.hasOwn(EXPORT_FORMATS, options.format)
      ? EXPORT_FORMATS[options.format] : undefined;
    if (extension === undefined) {
      throw new RangeError(`unknown export format ${JSON.stringify(options.format)}`);
    }
    if (!output.toLowerCase().endsWith(`.${extension}`)) {
      throw new RangeError(`a ${options.format} export ends in .${extension}`);
    }
  }
  const report = {
    ...(options.format !== undefined ? { format: options.format } : {}),
    ...(options.captions !== undefined ? { captions: captionOptions(options.captions) } : {}),
    ...(options.loudnessReport === true ? { loudnessReport: true } : {}),
    ...(options.limiter === true ? { limiter: true } : {}),
  };
  if (options.loudnessReport === true && loudness === undefined) {
    throw new RangeError("loudnessReport needs a loudness target");
  }
  if (options.limiter === true && loudness === undefined) {
    throw new RangeError("limiter needs a loudness target");
  }
  if (loudness === undefined) return { sequenceId, output, preset, ...report };
  if (typeof loudness === "string") {
    if (loudness !== "web" && loudness !== "broadcast") {
      throw new RangeError(`unknown loudness target ${JSON.stringify(loudness)}`);
    }
    return { sequenceId, output, preset, loudness, ...report };
  }
  const lufs = loudness.lufs;
  const truePeakDbtp = loudness.truePeakDbtp ?? -1;
  if (!(lufs >= -40 && lufs <= -5 && truePeakDbtp >= -12 && truePeakDbtp <= 0)) {
    throw new RangeError("loudness needs -40 to -5 LUFS and a -12 to 0 dBTP ceiling");
  }
  return { sequenceId, output, preset, loudness: { lufs, truePeakDbtp }, ...report };
}

/** Prints the recipe's answer: one transaction and up to eight exports
 * (`exportRequest` for one, `exportRequests` for several, run in order). */
export function emit(options: {
  operations: readonly Operation[]; label: string; exportRequest?: ExportRequest;
  exportRequests?: readonly ExportRequest[]; dryRun?: boolean;
}): void {
  const transaction = {
    requestId: newId(), apiVersion: "1", expectedRevision: revision(),
    label: options.label, dryRun: options.dryRun ?? false, operations: options.operations,
  };
  const exports = [...(options.exportRequest ? [options.exportRequest] : []), ...(options.exportRequests ?? [])];
  if (exports.length > 8) throw new RangeError("a recipe may request at most 8 exports");
  const answer = exports.length > 0 ? { transaction, exports } : transaction;
  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
