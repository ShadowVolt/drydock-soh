// SPDX-License-Identifier: MIT
// Drydock's kernels in the core module (rust/src/kernels): the plan arrangement of room outlines. They run on one
// instance of the main module, made on first use and kept (made again after a trap, which ends an instance).
import { loadCoreSync, type CoreInstance } from './loader';

/** The largest corner coordinate the plan arrangement takes, in grid steps (thousandths of a foot): 2^30. */
export const PLAN_COORD_LIMIT = 2 ** 30;

let shared: CoreInstance | null = null;

/** One op on the kernels' instance; a trap drops the instance, so the next call gets a fresh one. */
function kernel(op: string, args: Uint32Array): Uint32Array {
  shared ??= loadCoreSync();
  try {
    return shared.call(op, args) as Uint32Array;
  } catch (err) {
    shared = null;
    throw err;
  }
}

/** One room piece's outline: its id and its corners as x, y pairs in grid steps, either way round. */
export interface PlanOutline {
  readonly id: number;
  readonly corners: Int32Array;
}

/** A face or region: its loops (the outline counterclockwise first, then holes clockwise) and the ids over it. */
export interface PlanCell {
  readonly loops: Int32Array[];
  readonly cover: Uint32Array;
}

export interface PlanArrangementResult {
  /** Every face of the arrangement inside at least one outline. */
  readonly faces: readonly PlanCell[];
  /** The faces joined across every edge whose two faces have the same cover. */
  readonly regions: readonly PlanCell[];
}

/**
 * The plan arrangement of room outlines, snapped to the grid by iterated snap rounding (rust/src/kernels/snap.rs):
 * every face inside at least one outline, with the sorted ids over it, and those faces joined into regions of equal
 * cover. Every corner is on the grid; loops are simple, with positive area, and share corners exactly with their
 * neighbors; no edge enters the grid cell of a corner it doesn't end at. Outlines with fewer than three distinct
 * corners cover nothing. Throws when an id isn't an integer from 0 to 2^32 - 1, a corner list has odd length, or a
 * coordinate is beyond PLAN_COORD_LIMIT; and when the module fails (a bug), naming it.
 */
export function planArrangement(polys: readonly PlanOutline[]): PlanArrangementResult {
  let words = 1;
  for (const [i, p] of polys.entries()) {
    if (!Number.isInteger(p.id) || p.id < 0 || p.id > 0xffff_ffff) throw new Error(`planArrangement: outline ${i}'s id ${p.id} isn't an integer from 0 to 2^32 - 1`);
    if (p.corners.length % 2 !== 0) throw new Error(`planArrangement: outline ${i} has an odd number of coordinates (${p.corners.length})`);
    for (const v of p.corners) {
      if (v > PLAN_COORD_LIMIT || v < -PLAN_COORD_LIMIT) throw new Error(`planArrangement: outline ${i} has a coordinate ${v} beyond 2^30 grid steps`);
    }
    words += 2 + p.corners.length;
  }
  // The input words (rust/src/kernels/arrangement.rs): i32s, sent as u32s of the same bits.
  const inp = new Int32Array(words);
  let w = 0;
  inp[w++] = polys.length;
  for (const p of polys) {
    inp[w++] = p.id | 0;
    inp[w++] = p.corners.length / 2;
    inp.set(p.corners, w);
    w += p.corners.length;
  }
  let out: Int32Array;
  try {
    const r = kernel('kernels.planArrangement', new Uint32Array(inp.buffer));
    out = new Int32Array(r.buffer, r.byteOffset, r.length);
    if (out[0] !== 0) throw new Error(out[0] === 2 ? 'a coordinate is beyond 2^30 grid steps' : 'the input words were malformed');
  } catch (err) {
    throw new Error(`core-rs: planArrangement failed: ${err instanceof Error ? err.message : String(err)}`, { cause: err });
  }
  w = 2;
  const cells = (): PlanCell[] => {
    const n = out[w++]!;
    const list: PlanCell[] = [];
    for (let i = 0; i < n; i++) {
      const nc = out[w++]!;
      const cover = new Uint32Array(out.buffer, out.byteOffset + w * 4, nc).slice();
      w += nc;
      const nl = out[w++]!;
      const loops: Int32Array[] = [];
      for (let j = 0; j < nl; j++) {
        const k = out[w++]!;
        loops.push(out.slice(w, w + 2 * k));
        w += 2 * k;
      }
      list.push({ loops, cover });
    }
    return list;
  };
  const faces = cells();
  const regions = cells();
  return { faces, regions };
}
