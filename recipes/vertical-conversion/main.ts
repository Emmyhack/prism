// Vertical Conversion: builds a 1080x1920 copy of a sequence whose video is
// scaled to cover the frame, then exports it with the vertical preset.
import { emit, inputs, project } from "../../packages/prism-typescript-definitions/src/recipe.ts";
import { findSequence, reframe } from "../../packages/prism-typescript-definitions/src/reframe.ts";

interface Inputs { readonly sequence?: string; readonly output: string; readonly focus?: number; readonly name?: string }

const params = inputs<Inputs>();
const snapshot = project();
const source = findSequence(snapshot, params.sequence);
const { sequenceId, operations } = reframe({
  snapshot, source, width: 1080, height: 1920, focus: params.focus ?? 0,
  name: params.name || `${source.name} · Vertical`,
});
emit({
  operations,
  label: "Vertical Conversion",
  exportRequest: { sequenceId, output: params.output, preset: "vertical-1080x1920" },
});
