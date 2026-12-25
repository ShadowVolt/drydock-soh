// SPDX-License-Identifier: MIT
// The render parity check's comparisons: each face as the viewport holds it (renderer/view/face-parity.ts) or draws it
// on the GPU (renderer/view/parity-pass.ts), against the colour core's renderer gives it (api.faceColours), with the
// tolerances the plan sets. A mismatch names the design, the part and the face. No three, no DOM: the smoke's test
// process runs these on what the page sends back.
import * as api from '@drydock-soh/core/api';

/** One face as the viewport draws it, read from its own state (viewFaceColours). */
export interface ViewFaceColour {
  /** The index in designerFaces(design, part).faces, as core's `face`. */
  face: number;
  /**
   * What the face's material shows: its slot's source (the material's userData.source), an image's fallback when its
   * map is that library texture; what the map says it holds when the two disagree; 'pending' while the material has
   * no map though its slot shows something.
   */
  source: api.SlotSource | { kind: 'pending' };
  /** The uv attribute's centroid over the face's first drawn triangle. */
  storedUv: [number, number];
  /** The map sampled at the given uv as GL_LINEAR at level 0 would read it, 0-255; null without a map or its pixels. */
  texel: [number, number, number, number] | null;
  /** The paint attribute of the face's first drawn corner: r, g, b, amount, 0-1. */
  paint: [number, number, number, number];
  /** The colour before lighting, 0-255 in stored values: tint times texel in the map's colour space, paint mixed as PaintedMaterial mixes it. */
  colour: [number, number, number];
  opacity: number;
  /** The material's self-illumination. */
  glow: number;
  /** The glow attribute's mean over the face's first drawn triangle's corners, [r, g, b] 0-1. */
  vertexGlow: [number, number, number];
  /**
   * The surface effect frame the face's material draws now (its effect texture's file) and the effect intensity
   * attribute's mean over the face's first drawn triangle; null where it draws none. Left out reads as null.
   */
  effect?: { file: string; intensity: number } | null;
  /** The map's settings; `uvIdentity` false when its offset, repeat or rotation (or a matrix set by hand) moves the UVs, which the game never does. */
  texture: { wrapS: 'repeat' | 'clamp'; wrapT: 'repeat' | 'clamp'; mipmaps: boolean; minFilter: 'linear-mipmap-linear' | 'other'; level: number; uvIdentity: boolean } | null;
}

export interface ParityResult {
  compared: number;
  /** `thin`: GPU probes whose face is too thin to cover the pixel read (every triangle a sliver), left out. */
  skipped: { uv: number; reduced: number; thin: number };
  mismatches: string[];
}

/** Stored UV, within. */
const UV_TOL = 1e-4;
/** Paint, opacity, glow, vertex glow and effect intensity, within. */
const VALUE_TOL = 1e-6;
/** Texel and colour per channel (0-255) where the texel's alpha is 255; below that, a 2D canvas's premultiplied readback rounds. */
const COLOUR_TOL = 2;
const COLOUR_TOL_ALPHA = 8;
const ALPHA_TOL = 2;
/** The GPU's colour per channel: an 8-bit target and an sRGB round trip in floats. */
const GPU_TOL = 4;

const show = (x: unknown): string => (Array.isArray(x) ? `[${x.map((v) => (typeof v === 'number' ? +v.toFixed(6) : v)).join(', ')}]` : typeof x === 'object' ? JSON.stringify(x) : String(x));
/** Whether `x` is a number that compares: null (a non-finite value through plain JSON), NaN and the infinities never do. */
const finite = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x);
/** `a` and `b` within `tol` everywhere in the first `n`; any value that isn't a finite number fails. */
const within = (a: readonly number[], b: readonly number[], tol: number, n = Math.max(a.length, b.length)): boolean => {
  for (let i = 0; i < n; i++) {
    const x = a[i], y = b[i];
    if (!finite(x) || !finite(y) || !(Math.abs(x - y) <= tol)) return false;
  }
  return true;
};

/** Whether two sources are the same: kind and every field, an image's fallback with it. */
function sameSource(a: unknown, b: unknown): boolean {
  return JSON.stringify(canon(a)) === JSON.stringify(canon(b));
}
const canon = (x: unknown): unknown => (x !== null && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, canon((x as Record<string, unknown>)[k])])) : x);

function empty(): ParityResult {
  return { compared: 0, skipped: { uv: 0, reduced: 0, thin: 0 }, mismatches: [] };
}

/**
 * Compares core's and the viewport's faces of one part: both null passes; one null is a mismatch ("drawn"); a face core
 * skips (a probe UV that isn't finite) and a face whose texture the viewport holds at a reduced level
 * are counted and left. Then the source, stored UV, paint, opacity, glow, vertex glow, the texel (alpha always, RGB where core draws
 * the face) and the colour (where core draws it), and for a library source the texture's settings against
 * libraryTextureRule. Each mismatch reads "<design> part <id> face <i>: <what> viewport <x>, core <y>".
 */
export function compareFaceColours(design: string, part: number, core: readonly (api.FaceColour | null)[], view: readonly (ViewFaceColour | null)[]): ParityResult {
  const r = empty();
  const n = Math.max(core.length, view.length);
  for (let i = 0; i < n; i++) {
    const c = core[i] ?? null, w = view[i] ?? null;
    const miss = (what: string, x: unknown, y: unknown): void => void r.mismatches.push(`${design} part ${part} face ${i}: ${what} viewport ${show(x)}, core ${show(y)}`);
    if (c === null && w === null) continue;
    if (c === null || w === null) {
      miss('drawn', w !== null, c !== null);
      continue;
    }
    if (c.skip === 'uv') {
      r.skipped.uv++;
      continue;
    }
    if (w.texture && w.texture.level > 0) {
      r.skipped.reduced++;
      continue;
    }
    r.compared++;
    if (!sameSource(w.source, c.source)) miss('source', w.source, c.source);
    if (!within(w.storedUv, c.storedUv, UV_TOL)) miss('storedUv', w.storedUv, c.storedUv);
    if (!within(w.paint, c.paint, VALUE_TOL)) miss('paint', w.paint, c.paint);
    if (!within([w.opacity], [c.opacity], VALUE_TOL)) miss('opacity', w.opacity, c.opacity);
    if (!within([w.glow], [c.glow], VALUE_TOL)) miss('glow', w.glow, c.glow);
    if (!within(w.vertexGlow ?? [], c.vertexGlow, VALUE_TOL, 3)) miss('vertexGlow', w.vertexGlow, c.vertexGlow);
    // The surface effect: the same frame file at the same clock, and the corners' intensity as core reads it.
    const we = w.effect ?? null, ce = c.effect ?? null;
    if ((we === null) !== (ce === null) || (we && ce && we.file !== ce.file)) miss('effect', we?.file ?? null, ce?.file ?? null);
    else if (we && ce && !within([we.intensity], [ce.intensity], VALUE_TOL)) miss('intensity', we.intensity, ce.intensity);
    const tol = c.texel[3] === 255 ? COLOUR_TOL : COLOUR_TOL_ALPHA;
    if (w.texel === null) miss('texel', null, c.texel);
    else if (!within([w.texel[3]], [c.texel[3]], ALPHA_TOL) || (c.drawn && !within(w.texel, c.texel, tol, 3))) miss('texel', w.texel, c.texel);
    if (c.drawn && !within(w.colour, c.colour, tol)) miss('colour', w.colour, c.colour);
    // A library texture as libraryTextureRule loads it; a custom image as the game loads one, mipmapped GL_LINEAR and
    // repeating both ways (OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1770).
    if (c.source.kind === 'library' || c.source.kind === 'image') {
      const t = w.texture;
      const wrapV = c.source.kind === 'library' ? api.libraryTextureRule(c.source.id).wrapV : 'repeat';
      if (t === null) miss('texture', null, { wrapV });
      else {
        if (t.wrapS !== 'repeat') miss('wrapS', t.wrapS, 'repeat');
        if (t.wrapT !== wrapV) miss('wrapT', t.wrapT, wrapV);
        if (!t.mipmaps) miss('mipmaps', t.mipmaps, true);
        if (t.minFilter !== 'linear-mipmap-linear') miss('minFilter', t.minFilter, 'linear-mipmap-linear');
        if (!t.uvIdentity) miss('uvTransform', 'moved', 'none');
      }
    }
  }
  return r;
}

/** Whether the GPU half compares face `c`: drawn, not skipped, its texel's alpha 255 and its opacity 1 (no blending in the way). */
export function gpuEligible(c: api.FaceColour | null): c is api.FaceColour {
  return c !== null && !c.skip && c.drawn && c.texel[3] === 255 && c.opacity >= 1;
}

/** What the GPU half gives for one probe: its colour, rgb null for a face too thin to cover the pixel read; null when the face isn't drawn. */
export type GpuProbe = { face: number; rgb: [number, number, number] | null } | null;

/**
 * The GPU's colours against core's (4/255 a channel), core's lit by light factor `light` (litFaceColour; 1, the default,
 * is the colour before lighting), on the faces gpuEligible takes; a probe the GPU drew nothing for
 * where core draws is a mismatch ("drawn"), and a face too thin to cover a pixel is counted and left. `probes` (the list
 * the GPU was given) names the face of a probe it gave null for. Mismatch text as compareFaceColours'.
 */
export function compareGpuColours(
  design: string,
  part: number,
  core: readonly (api.FaceColour | null)[],
  gpu: readonly GpuProbe[],
  probes?: readonly { face: number }[],
  light = 1,
): ParityResult {
  const r = empty();
  gpu.forEach((g, k) => {
    const face = g?.face ?? probes?.[k]?.face ?? k;
    const c = core[face] ?? null;
    if (c?.skip === 'uv') r.skipped.uv++;
    if (!gpuEligible(c)) return;
    if (g && g.rgb === null) {
      r.skipped.thin++;
      return;
    }
    r.compared++;
    const head = `${design} part ${part} face ${face}:`;
    if (g === null || g.rgb === null) r.mismatches.push(`${head} drawn viewport false, core true`);
    else {
      const want = light === 1 ? c.colour : api.litFaceColour(c, light);
      if (!within(g.rgb, want, GPU_TOL)) r.mismatches.push(`${head} gpu colour${light === 1 ? '' : ` at light ${light}`} viewport ${show(g.rgb)}, core ${show(want)}`);
    }
  });
  return r;
}

/** A face's look for picking GPU probes: its source, how much paint (none, some, full), whether it is self-illuminated and whether its corners glow. */
function lookKey(c: api.FaceColour): string {
  const amount = c.paint[3] <= 0 ? 'bare' : c.paint[3] >= 1 ? 'full' : 'half';
  return JSON.stringify([canon(c.source), amount, c.glow > 0, c.vertexGlow.some((x) => x > 0)]);
}

/**
 * A small fixed set of faces for the GPU half over a whole design: the first face (in part, then face order) of each
 * look (source, paint none / some / full, glow or not) among those gpuEligible takes, then faces taken evenly through the
 * rest up to `cap`. The same design gives the same set every run.
 */
export function pickDesignProbes(parts: readonly { part: number; core: readonly (api.FaceColour | null)[] }[], cap: number): { part: number; face: number; uv: [number, number] }[] {
  const firsts: { part: number; c: api.FaceColour }[] = [];
  const rest: { part: number; c: api.FaceColour }[] = [];
  const seen = new Set<string>();
  for (const { part, core } of parts) {
    for (const c of core) {
      if (!gpuEligible(c)) continue;
      const key = lookKey(c);
      if (seen.has(key)) rest.push({ part, c });
      else {
        seen.add(key);
        firsts.push({ part, c });
      }
    }
  }
  const picked = firsts.slice(0, cap);
  const room = Math.min(cap - picked.length, rest.length);
  for (let k = 0; k < room; k++) picked.push(rest[Math.floor((k * rest.length) / room)]!);
  return picked.map(({ part, c }) => ({ part, face: c.face, uv: [c.uv[0], c.uv[1]] }));
}

/**
 * Another face for a GPU probe that came back too thin to cover a pixel: the next face (in part, then face order) of the
 * same look that gpuEligible takes and `used` ("part:face") doesn't hold; null when there is none.
 */
export function pickReplacement(
  parts: readonly { part: number; core: readonly (api.FaceColour | null)[] }[],
  thin: { part: number; face: number },
  used: ReadonlySet<string>,
): { part: number; face: number; uv: [number, number] } | null {
  const of = parts.find((p) => p.part === thin.part)?.core[thin.face];
  if (!of) return null;
  const key = lookKey(of);
  for (const { part, core } of parts) {
    for (const c of core) {
      if (gpuEligible(c) && !used.has(`${part}:${c.face}`) && lookKey(c) === key) return { part, face: c.face, uv: [c.uv[0], c.uv[1]] };
    }
  }
  return null;
}

/**
 * What makes a design's state half count for nothing, as lines: no face compared; faces held at a reduced level on
 * Windows (no GPU there reduces the bundled sizes, so a reduced level means the view's size or the worker's answer is
 * wrong); more faces skipped for a probe UV that isn't finite than `uvCeiling`, the count pinned for the design.
 */
export function stateFloor(design: string, totals: { compared: number; skipped: { uv: number; reduced: number } }, o: { windows: boolean; uvCeiling: number }): string[] {
  const out: string[] = [];
  if (totals.compared <= 0) out.push(`${design}: compared no face`);
  if (o.windows && totals.skipped.reduced > 0) out.push(`${design}: ${totals.skipped.reduced} faces at a reduced level on Windows`);
  if (totals.skipped.uv > o.uvCeiling) out.push(`${design}: ${totals.skipped.uv} faces skipped for their UV, more than ${o.uvCeiling}`);
  return out;
}

/**
 * The parts the game's designer draws something of (a face faceColours gives) and the view leaves out (not in `drawn`):
 * each is a line. `allowed` is kept for the printed counts and is always 0: the view draws every part the designer does,
 * icon parts, posts and Sketch parts included.
 */
export function designerOnlyProblems(design: string, d: api.Design, drawn: ReadonlySet<number>): { allowed: number; lines: string[] } {
  const allowed = 0;
  const lines: string[] = [];
  for (const p of d.parts) {
    // A part whose designer list holds no drawable face (a door stored in a state it has no mesh for) shows nothing in either.
    if (api.getPart(d, p.id) !== p || drawn.has(p.id) || !(api.faceColours(d, p.id) ?? []).some((c) => c !== null)) continue;
    lines.push(`${design} part ${p.id} (${api.partTypeName(p.type)}): the designer draws it, the view doesn't`);
  }
  return { allowed, lines };
}

/**
 * What makes a design's GPU half count for less than it picked: it probed no face, compared none (every probe degenerate), or read fewer colours than it sent,
 * less the truly degenerate probes (those replaced by another face of their look, which was sent too, and those with
 * none).
 */
export function gpuFloor(design: string, run: { sent: number; read: number; thin: number; replaced: number; compared: number }): string[] {
  if (run.sent <= 0) return [`${design}: the GPU probed no face`];
  if (run.compared <= 0) return [`${design}: the GPU compared no face`];
  const degenerate = run.thin + run.replaced;
  return run.read < run.sent - degenerate ? [`${design}: the GPU read ${run.read} of ${run.sent} probes (${degenerate} degenerate)`] : [];
}

/**
 * Non-finite numbers in a page answer as themselves: JSON would turn NaN and the infinities into null, which a
 * comparison reads as 0. `toWire` writes each as { nonFinite: 'NaN' | 'Infinity' | '-Infinity' }, `fromWire` reads it back.
 */
export function toWire(x: unknown): string {
  return JSON.stringify(x, (_k, v: unknown) => (typeof v === 'number' && !Number.isFinite(v) ? { nonFinite: String(v) } : v));
}
export function fromWire(text: string): unknown {
  return JSON.parse(text, (_k, v: unknown) => (v !== null && typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length === 1 && typeof (v as { nonFinite?: unknown }).nonFinite === 'string' ? Number((v as { nonFinite: string }).nonFinite) : v));
}

/** What a GPU half run over a design did (runGpuProbes). */
export interface GpuRun {
  /** Probes drawn, over every round. */
  sent: number;
  /** Probes that gave a colour. */
  read: number;
  /** Degenerate probes with no other face of their look to draw instead (or none drawn before the rounds ran out). */
  thin: number;
  /** Degenerate probes whose look another face was drawn for. */
  replaced: number;
  compared: number;
  mismatches: string[];
}

/**
 * The GPU half over a design: pickDesignProbes(pool, cap), drawn by `draw` (a part's probes at a time) under light
 * factor `light` (default 1, the colour before lighting), compared with core lit the same (compareGpuColours); a probe that comes back degenerate goes to another face of its look (pickReplacement) in the next round, up to
 * `rounds` rounds, and in the last round counts as degenerate.
 */
export async function runGpuProbes(
  design: string,
  pool: readonly { part: number; core: readonly (api.FaceColour | null)[] }[],
  cap: number,
  draw: (jobs: { part: number; probes: { face: number; uv: [number, number] }[] }[]) => Promise<readonly (readonly GpuProbe[] | null)[]>,
  rounds = 4,
  light = 1,
): Promise<GpuRun> {
  const run: GpuRun = { sent: 0, read: 0, thin: 0, replaced: 0, compared: 0, mismatches: [] };
  let todo = pickDesignProbes(pool, cap);
  const used = new Set(todo.map((p) => `${p.part}:${p.face}`));
  for (let round = 0; todo.length && round < rounds; round++) {
    const byPart = new Map<number, { face: number; uv: [number, number] }[]>();
    for (const p of todo) byPart.set(p.part, [...(byPart.get(p.part) ?? []), { face: p.face, uv: p.uv }]);
    const jobs = [...byPart].map(([part, probes]) => ({ part, probes }));
    const got = await draw(jobs);
    const again: typeof todo = [];
    jobs.forEach((j, k) => {
      const answers = got[k] ?? [];
      const core = pool.find((p) => p.part === j.part)!.core;
      run.sent += j.probes.length;
      run.read += answers.filter((g) => g?.rgb).length;
      const r = compareGpuColours(design, j.part, core, answers, j.probes, light);
      run.compared += r.compared;
      run.mismatches.push(...r.mismatches);
      for (const g of answers) {
        if (!g || g.rgb !== null) continue;
        const next = round + 1 < rounds ? pickReplacement(pool, { part: j.part, face: g.face }, used) : null;
        if (!next) {
          run.thin++;
          continue;
        }
        used.add(`${next.part}:${next.face}`);
        run.replaced++;
        again.push(next);
      }
    });
    todo = again;
  }
  return run;
}
