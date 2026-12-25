// SPDX-License-Identifier: MIT
// Gate14-Max: Gate14 built again with its detail raised in steps (hull segments and stations, nacelle sides, greeble
// density, texture sizes and depth) until the first limit is hit, measuring each step the way
// test/check-speed.perf.test.ts measures checkDesign. A measurement, not a ship to walk. `soh gate --max <outdir>`
// writes limits.md, and Gate14-Max.SoH when the last step under every limit passes Finalize.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { checkDesign, loadDesign, saveDesign, transformParts, translation, type Design, type Part } from '@drydock-soh/core/api';
import { MAX_MEMORY_BYTES } from './files';
import { BASE_DETAIL, buildGate14, type Gate14Detail, type Gate14Palette, type Gate14Timings } from './gate14';

/** The game's limit on the packed design a file may hold, when no check says another. */
const MAX_COMPRESSED_BYTES = 14_000_000;

/** The detail steps; step 0 is Gate14 itself. */
export const GATE14_MAX_STEPS: readonly Readonly<Gate14Detail>[] = [
  BASE_DETAIL,
  { cornerSegments: 6, ringSides: 16, hullSubdiv: 1, greebles: 2, textureScale: 1, depth32: false },
  { cornerSegments: 8, ringSides: 24, hullSubdiv: 2, greebles: 3, textureScale: 2, depth32: false },
  { cornerSegments: 12, ringSides: 32, hullSubdiv: 3, greebles: 4, textureScale: 2, depth32: true },
  { cornerSegments: 16, ringSides: 48, hullSubdiv: 4, greebles: 6, textureScale: 4, depth32: true },
  { cornerSegments: 24, ringSides: 64, hullSubdiv: 6, greebles: 8, textureScale: 8, depth32: true },
];

/** The limits watched: 90% of the game's memory and compressed limits, 15 slots, and the time budgets (ms). */
export const LIMITS = { memoryBytes: 0.9 * MAX_MEMORY_BYTES, compressedShare: 0.9, slots: 15, editMs: 1000, coldMs: 5000, renderMs: 10000, autoUvMs: 5000, planPaletteMs: 5000 };

/** Step `i`'s design, its palette plan and the build's own timings (hull autoUV and planPalette, best of `runs`). */
export function buildGate14MaxStep(i: number, runs = 1): { design: api.Design; palette: Gate14Palette; timings: Gate14Timings } {
  const x = GATE14_MAX_STEPS[i];
  if (!x) throw new Error(`Gate14-Max has steps 0-${GATE14_MAX_STEPS.length - 1}, not ${i}`);
  return buildGate14(x, { name: 'Gate14-Max', runs });
}

/** One step's measures. Times in ms, best of 2 (render: of 1 when the first is over half its budget). */
export interface StepMeasure {
  step: number;
  parts: number;
  faces: number;
  slots: number;
  memoryBytes: number;
  /** The compressed size as checkDesign shows it (CheckResult.compressed: the game's check's `shown`), and the limit it is shown against (`shownLimit`). */
  compressedBytes: number;
  compressedLimit: number;
  /** The decoded palette images (and thumbnail) in memoryBytes; partBytes is the parts'. */
  imageBytes: number;
  partBytes: number;
  coldMs: number;
  /** The slowest of the perf test's three single edits, each the best of its runs. */
  editMs: number;
  renderMs: number;
  autoUvMs: number;
  planPaletteMs: number;
  /** 'clean' (notes allowed), or the warning and error ids, after 'blocked: ' when Finalize is blocked. */
  finalize: string;
  /** The build's error, when it failed (then nothing else is measured). */
  error: string | null;
}

const RUNS = 2;
const time = (f: () => void): number => {
  const t = performance.now();
  f();
  return performance.now() - t;
};
const boxVolume = (p: Part): number => {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (const f of p.faces) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
    lo[a] = Math.min(lo[a]!, v.pos[a]!);
    hi[a] = Math.max(hi[a]!, v.pos[a]!);
  }
  return lo[0] === Infinity ? 0 : hi.reduce((n, h, a) => n * (h - lo[a]!), 1);
};
/** The perf test's edits (test/check-speed.perf.test.ts), one after another. */
const EDITS: ((d: Design) => Part | undefined)[] = [
  (d) => d.parts.find((p) => p.type >= 46 && p.type <= 50),
  (d) => d.parts.find((p) => p.type === 72 && p.kind === 'list'),
  (d) => d.parts.filter((p) => p.type === 4 && p.kind === 'list').sort((a, b) => boxVolume(b) - boxVolume(a))[0],
];

/** Builds and measures step `i`. A build that throws is a result too: its error, nothing else measured. */
export function measureGate14Step(i: number): { measure: StepMeasure; design: api.Design | null } {
  const empty: StepMeasure = {
    step: i, parts: 0, faces: 0, slots: 0, memoryBytes: 0, compressedBytes: 0, compressedLimit: MAX_COMPRESSED_BYTES, imageBytes: 0, partBytes: 0,
    coldMs: 0, editMs: 0, renderMs: 0, autoUvMs: 0, planPaletteMs: 0, finalize: '', error: null,
  };
  let built: ReturnType<typeof buildGate14MaxStep>;
  try {
    built = buildGate14MaxStep(i, RUNS);
  } catch (e) {
    return { measure: { ...empty, error: e instanceof Error ? e.message : String(e) }, design: null };
  }
  const d = built.design;
  const blob = saveDesign(d);
  const mem = api.memoryBreakdown(d);
  let coldMs = Infinity;
  const editBest = EDITS.map(() => Infinity);
  let result: ReturnType<typeof checkDesign> | null = null;
  for (let run = 0; run < RUNS; run++) {
    const fresh = loadDesign(blob);
    coldMs = Math.min(coldMs, time(() => (result = checkDesign(fresh))));
    let cur = fresh;
    EDITS.forEach((pick, k) => {
      const part = pick(cur);
      if (!part) return;
      const edited = api.applyEdit(cur, transformParts([part.id], translation([0.5, 0, 0]))).design;
      editBest[k] = Math.min(editBest[k]!, time(() => checkDesign(edited)));
      cur = edited;
    });
  }
  let renderMs = time(() => api.render(built.design, { view: 'three-quarter' }));
  if (renderMs < LIMITS.renderMs / 2) renderMs = Math.min(renderMs, time(() => api.render(built.design, { view: 'three-quarter' })));
  const r = result as ReturnType<typeof checkDesign> | null;
  const loud = r ? [...new Set(r.problems.filter((p) => p.severity !== 'note').map((p) => p.id))] : ['no result'];
  const finalize = r && !r.finalizeBlocked && loud.length === 0 ? 'clean' : `${r?.finalizeBlocked ? 'blocked: ' : ''}${loud.join(', ')}`;
  return {
    design: built.design,
    measure: {
      step: i,
      parts: d.parts.length,
      faces: d.parts.reduce((n, p) => n + p.faces.length, 0),
      slots: built.palette.usedSlots,
      memoryBytes: mem.total,
      compressedBytes: r?.compressed?.shown ?? 0,
      compressedLimit: r?.compressed?.shownLimit ?? MAX_COMPRESSED_BYTES,
      imageBytes: mem.images,
      partBytes: mem.parts,
      coldMs,
      editMs: Math.max(...editBest.filter((t) => t !== Infinity)),
      renderMs,
      autoUvMs: built.timings.hullAutoUvMs,
      planPaletteMs: built.timings.planPaletteMs,
      finalize,
      error: null,
    },
  };
}

const n = (v: number): string => Math.round(v).toLocaleString('en-US');

/** The first limit a step hits, in the brief's order, or null. */
export function firstLimit(m: StepMeasure): string | null {
  if (m.error !== null) return `build error: ${m.error}`;
  if (m.memoryBytes >= LIMITS.memoryBytes) return `memory at 90% (${n(m.memoryBytes)} of ${n(MAX_MEMORY_BYTES)} bytes)`;
  if (m.compressedBytes >= LIMITS.compressedShare * m.compressedLimit) return `compressed size at 90% (${n(m.compressedBytes)} of ${n(m.compressedLimit)} bytes)`;
  if (m.slots > LIMITS.slots) return `over 15 slots (${m.slots})`;
  if (m.editMs > LIMITS.editMs) return `a checkDesign edit over 1 s (${m.editMs.toFixed(0)} ms)`;
  if (m.coldMs > LIMITS.coldMs) return `a cold checkDesign over 5 s (${m.coldMs.toFixed(0)} ms)`;
  if (m.renderMs > LIMITS.renderMs) return `a render over 10 s (${m.renderMs.toFixed(0)} ms)`;
  if (m.autoUvMs > LIMITS.autoUvMs) return `autoUV over 5 s (${m.autoUvMs.toFixed(0)} ms)`;
  if (m.planPaletteMs > LIMITS.planPaletteMs) return `planPalette over 5 s (${m.planPaletteMs.toFixed(0)} ms)`;
  if (m.finalize !== 'clean') return `a Finalize problem (${m.finalize})`;
  return null;
}

const pct = (a: number, b: number): string => `${((100 * a) / b).toFixed(1)}%`;

/** A limits.md table row. */
export function limitsRow(m: StepMeasure): string {
  if (m.error !== null) {
    // One table row: the error's first line (a refusal's suggestion list follows the table, under "First limit hit").
    const [first, ...more] = m.error.split('\n');
    return `| ${m.step} | build failed: ${first!.replace(/\|/g, '/')}${more.length ? ' see below' : ''} |||||||||||`;
  }
  const ms = (v: number): string => v.toFixed(0);
  return `| ${m.step} | ${m.parts} | ${m.faces} | ${m.slots} | ${pct(m.memoryBytes, MAX_MEMORY_BYTES)} | ${pct(m.compressedBytes, m.compressedLimit)} | ${ms(m.coldMs)} | ${ms(m.editMs)} | ${ms(m.renderMs)} | ${ms(m.autoUvMs)} | ${ms(m.planPaletteMs)} | ${m.finalize} |`;
}

/** limits.md: the steps, a row for each measured, the first limit hit and what fills memory. */
export function limitsMarkdown(ms: readonly StepMeasure[]): string {
  const hit = ms.map((m) => ({ m, limit: firstLimit(m) })).find((x) => x.limit !== null);
  const under = ms.filter((m) => firstLimit(m) === null).at(-1);
  const steps = GATE14_MAX_STEPS.map((x, i) =>
    `| ${i} | ${x.cornerSegments} | ${x.ringSides} | ${x.hullSubdiv} | ${x.greebles} | ${x.textureScale}x | ${x.depth32 ? '32 (RGBA)' : 'auto'} |`);
  const big = hit?.m.error === null ? hit.m : under;
  const dominant = big ? (big.imageBytes >= big.partBytes ? 'textures' : 'geometry') : 'unknown';
  return [
    '# Gate14-Max: where the limits are',
    '',
    'Gate14 built again with its detail raised in steps, stopping at the first limit. Step 0 is Gate14 itself.',
    'Times are milliseconds, best of 2 (Node).',
    '"Edit" is the slowest of the perf test\'s three single edits (a berth, a room void, the largest hull moved).',
    'Render is one three-quarter view at the default size; autoUV is the hull\'s; planPalette is the whole plan.',
    '',
    '| Step | Corner segments | Ring sides | Extra stations | Greebles | Textures | Depth |',
    '|---|---|---|---|---|---|---|',
    ...steps,
    '',
    '| Step | Parts | Faces | Slots | Memory | Compressed | Cold check | Edit check | Render | autoUV | planPalette | Finalize |',
    '|---|---|---|---|---|---|---|---|---|---|---|---|',
    ...ms.map(limitsRow),
    '',
    `First limit hit: ${hit ? `step ${hit.m.step}, ${hit.limit}.` : 'none in these steps.'}`,
    '',
    big
      ? `Memory at step ${big.step}: ${n(big.imageBytes)} bytes of texture images, ${n(big.partBytes)} bytes of parts (geometry): ${dominant} dominate.`
      : 'Memory: no step measured.',
    '',
    under ? `Gate14-Max.SoH is step ${under.step}, the last under every limit.` : 'No step was under every limit, so no Gate14-Max.SoH.',
    '',
  ].join('\n');
}

/**
 * `soh gate --max <outdir>`: measures each step until the first limit, writes limits.md, and writes Gate14-Max.SoH
 * (the last step under every limit, which passes Finalize by being under them).
 */
export function cmdGateMax(outdir: string, log: (s: string) => void = console.log): number {
  mkdirSync(outdir, { recursive: true });
  const ms: StepMeasure[] = [];
  let last: { step: number; design: api.Design } | null = null;
  for (let i = 0; i < GATE14_MAX_STEPS.length; i++) {
    const { measure, design } = measureGate14Step(i);
    ms.push(measure);
    log(limitsRow(measure));
    if (firstLimit(measure) !== null) break;
    last = { step: i, design: design! };
  }
  writeFileSync(join(outdir, 'limits.md'), limitsMarkdown(ms));
  if (last) writeFileSync(join(outdir, 'Gate14-Max.SoH'), saveDesign(last.design));
  return 0;
}
