// Social Export Pack: one sequence exported for YouTube (16:9), Shorts/Reels/
// TikTok (9:16) and feeds (1:1) in a single run. The vertical and square
// versions are reframed copies with video scaled to cover the frame.
import { type ExportRequest, emit, inputs, project } from "../../packages/prism-typescript-definitions/src/recipe.ts";
import { findSequence, reframe } from "../../packages/prism-typescript-definitions/src/reframe.ts";
import type { Operation } from "../../packages/prism-typescript-definitions/src/index.ts";

interface Inputs {
  readonly sequence?: string; readonly outputPrefix: string; readonly formats?: string; readonly focus?: number;
}

const FORMATS = {
  youtube: { width: 1920, height: 1080, preset: "youtube-1080p", label: "YouTube" },
  vertical: { width: 1080, height: 1920, preset: "vertical-1080x1920", label: "Vertical" },
  square: { width: 1080, height: 1080, preset: "square-1080x1080", label: "Square" },
} as const;
type Format = keyof typeof FORMATS;

const params = inputs<Inputs>();
const snapshot = project();
const source = findSequence(snapshot, params.sequence);
const wanted = (params.formats || "youtube,vertical,square").split(",").map((name) => name.trim()).filter(Boolean);
for (const name of wanted) if (!(name in FORMATS)) throw new Error(`unknown format: ${name} (use youtube, vertical, square)`);
if (wanted.length === 0) throw new Error("choose at least one format");

const operations: Operation[] = [];
const exportRequests: ExportRequest[] = [];
for (const name of new Set(wanted as Format[])) {
  const format = FORMATS[name];
  const output = `${params.outputPrefix}-${name}.mp4`;
  if (name === "youtube" && source.width === 3840 && source.height === 2160) {
    exportRequests.push({ sequenceId: source.id, output, preset: "youtube-4k" });
  } else if (source.width === format.width && source.height === format.height) {
    // The sequence already has this shape: export it as it is.
    exportRequests.push({ sequenceId: source.id, output, preset: format.preset });
  } else {
    const copy = reframe({
      snapshot, source, width: format.width, height: format.height, focus: params.focus ?? 0,
      name: `${source.name} · ${format.label}`,
    });
    operations.push(...copy.operations);
    exportRequests.push({ sequenceId: copy.sequenceId, output, preset: format.preset });
  }
}
if (operations.length === 0) {
  // Every format exports the source as it is, but a transaction needs at
  // least one operation: re-setting the source canvas changes nothing else.
  operations.push({ type: "setSequenceCanvas", sequenceId: source.id, width: source.width, height: source.height });
}
emit({ operations, label: "Social Export Pack", exportRequests });
