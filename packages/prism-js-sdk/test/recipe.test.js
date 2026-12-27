import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { Rational, emit, exportRequest, inputs, project } from "../src/recipe.js";

test("rationals stay exact and serialize as protocol times", () => {
  const third = new Rational(1n, 3n);
  assert.deepEqual(third.add(third).add(third).toJSON(), { value: 1, timescale: 1 });
  assert.deepEqual(Rational.from("0.25").toJSON(), { value: 1, timescale: 4 });
  assert.deepEqual(Rational.from({ value: 1001, timescale: 30000 }).mul(30).toJSON(), { value: 1001, timescale: 1000 });
  assert.equal(Rational.from("2").cmp("1.5"), 1);
  assert.throws(() => new Rational(1n, 2n ** 33n).toJSON(), /timescale/);
  assert.throws(() => Rational.from("1e3"), /exact decimal/);
});

test("inputs, the snapshot and the emitted answer", () => {
  process.env.PRISM_RECIPE_INPUTS = '{"title":"Hi"}';
  assert.equal(inputs().title, "Hi");
  delete process.env.PRISM_PROJECT_SNAPSHOT;
  assert.throws(() => project(), /project.read/);
  const directory = mkdtempSync(join(tmpdir(), "prism-recipe-"));
  writeFileSync(join(directory, "project.json"), '{"version":1,"sequences":[]}');
  process.env.PRISM_PROJECT_SNAPSHOT = join(directory, "project.json");
  assert.equal(project().version, 1);
  process.env.PRISM_PROJECT_REVISION = "3";
  const writes = [];
  const original = process.stdout.write.bind(process.stdout);
  process.stdout.write = (chunk) => { writes.push(String(chunk)); return true; };
  try {
    emit({ operations: [], label: "Test", exportRequest: { sequenceId: "s", output: "o.mp4", preset: "youtube-1080p" } });
  } finally {
    process.stdout.write = original;
  }
  const answer = JSON.parse(writes.join(""));
  assert.equal(answer.transaction.expectedRevision, 3);
  assert.equal(answer.exports[0].output, "o.mp4");
  assert.throws(() => emit({ operations: [], label: "Too many", exportRequests: Array(9).fill({ sequenceId: "s", output: "o.mp4", preset: "youtube-1080p" }) }), /at most 8/);
});

test("export requests carry a checked loudness target", () => {
  const base = { sequenceId: "s", output: "o.mp4", preset: "youtube-1080p" };
  assert.deepEqual(exportRequest(base), base);
  assert.equal(exportRequest({ ...base, loudness: "broadcast" }).loudness, "broadcast");
  assert.deepEqual(exportRequest({ ...base, loudness: { lufs: -16 } }).loudness, { lufs: -16, truePeakDbtp: -1 });
  assert.throws(() => exportRequest({ ...base, loudness: "loud" }), RangeError);
  assert.throws(() => exportRequest({ ...base, loudness: { lufs: -2 } }), RangeError);
  assert.throws(() => exportRequest({ ...base, loudness: { lufs: -16, truePeakDbtp: 1 } }), RangeError);
  assert.equal(exportRequest({ ...base, loudness: "web" }).loudnessReport, undefined);
  assert.equal(exportRequest({ ...base, loudness: "web", loudnessReport: true }).loudnessReport, true);
  assert.throws(() => exportRequest({ ...base, loudnessReport: true }), RangeError);
  assert.equal(exportRequest({ ...base, loudness: "web" }).limiter, undefined);
  assert.equal(exportRequest({ ...base, loudness: "web", limiter: true }).limiter, true);
  assert.throws(() => exportRequest({ ...base, limiter: true }), RangeError);
});

test("export requests carry checked caption options", () => {
  const base = { sequenceId: "s", output: "o.mp4", preset: "youtube-1080p" };
  assert.equal(exportRequest(base).captions, undefined);
  const captions = { burnIn: true, file: "vtt", embed: false };
  assert.deepEqual(exportRequest({ ...base, captions }).captions, { burnIn: true, file: "vtt" });
  assert.throws(() => exportRequest({ ...base, captions: { file: "ass" } }), RangeError);
  assert.throws(() => exportRequest({ ...base, captions: { burn: true } }), RangeError);
  assert.deepEqual(
    exportRequest({ ...base, captions: { embed: true, tracks: [2, 0] } }).captions,
    { embed: true, tracks: [2, 0] },
  );
  for (const tracks of [[], [1, 1], [-1], [0.5], ["0"], 0]) {
    assert.throws(() => exportRequest({ ...base, captions: { tracks } }), RangeError);
  }
});

test("export formats are checked against the output", () => {
  const base = { sequenceId: "s", output: "o.mp4", preset: "youtube-1080p" };
  assert.equal(exportRequest(base).format, undefined);
  assert.equal(exportRequest({ ...base, output: "Film.MOV", format: "prores-hq" }).format, "prores-hq");
  assert.equal(exportRequest({ ...base, output: "Film.mov", format: "dnxhr-hqx" }).format, "dnxhr-hqx");
  assert.equal(exportRequest({ ...base, output: "mix.mp3", format: "mp3" }).format, "mp3");
  for (const [output, format] of [["o.mp4", "prores"], ["o.avi", "avi"], ["o.mp3", "wav"], ["o.mp4", "toString"]]) {
    assert.throws(() => exportRequest({ ...base, output, format }), RangeError);
  }
});
