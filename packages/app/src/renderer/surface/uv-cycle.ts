// SPDX-License-Identifier: MIT
// Clicking through the faces stacked at one place in the UV editor (Surface C Task 15). A trim sheet lays dozens of
// faces on one strip, so a click has several things to take: the first click takes the one drawn on top, a second
// click in the same place takes the next one underneath, and after the last it wraps to the top. The rule is the 3D
// view's (view/picking.ts choosePick: within 3 px of where the run began, over the same things); this file only says
// what lies there in each pick mode and keeps the run's memory. No DOM: tested in Node.
//
// Prior art: "click again to select the one behind" in 3D editors (Blender's Select behind cycling); an alt-click
// through overlapping layers in image editors. Pitfall: a double click is two clicks in one place, so its second click
// has already moved the cycle on.
import type * as api from '@drydock-soh/core/api';
import { choosePick, type ClickMemory } from '../view/picking';
import { isClick } from '../view/navigation';
import { cornerKey, cornerOf, cornersAt, edgesAt, facesUnder, islandCorners, type CornerGrid, type CornerKey, type UvScreen, type UvView } from './uv-pick';

export type CycleMode = 'corners' | 'edges' | 'islands';

/** One thing a click can take at a place: the corners it picks, and the view face that stands for it (the top one of them). */
export interface Candidate {
  readonly face: number;
  readonly keys: readonly CornerKey[];
  /** The first pick of Corners when several islands lie there: every copy's corners at the spot, as a click took them before Task 15. */
  readonly all?: true;
}

type Px = readonly [number, number];

/** The view faces at `px`, the one drawn on top first: those whose UV triangle holds it, else those of the nearest corner in reach. */
function stackAt(v: UvView, grid: CornerGrid, s: UvScreen, px: Px): number[] {
  const under = facesUnder(v, s.toUv(px));
  if (under.length) return under.reverse();
  const k = cornersAt(grid, s, px)[0];
  if (!k) return [];
  const [f, c] = cornerOf(k);
  const at = facesUnder(v, v.faces[f]!.uvs[c]!);
  return at.length ? at.reverse() : [f];
}

/**
 * What a click at `px` can take, the one a plain click takes first, then each one underneath in drawing order. `of` is
 * each face's island (islandIndex) in `islands`, -1 where unknown. Islands: each island under the point, once, whole.
 * Corners: the first click takes every corner in reach, as it always did (the `all` candidate, only when more than one
 * island lies there); the clicks after it take one island's corners each, from the top, then back to the first.
 * Edges: the edge of each face nearest the click, the nearest first.
 */
export function candidatesAt(mode: CycleMode, v: UvView, grid: CornerGrid, of: Int32Array, islands: readonly api.Island[], s: UvScreen, px: Px): Candidate[] {
  if (mode === 'edges') return edgesAt(v, s, px);
  const out: Candidate[] = [];
  if (mode === 'islands') {
    const seen = new Set<string>();
    for (const f of stackAt(v, grid, s, px)) {
      const i = of[f] ?? -1;
      const name = i >= 0 ? `i${i}` : `f${f}`;
      if (seen.has(name)) continue;
      seen.add(name);
      const isl = i >= 0 ? islands[i] : undefined;
      out.push({ face: f, keys: isl ? islandCorners(v, isl) : v.faces[f]!.uvs.map((_, c) => cornerKey(f, c)) });
    }
    return out;
  }
  const groups = new Map<number, { face: number; keys: CornerKey[] }>();
  const every = cornersAt(grid, s, px);
  for (const k of every) {
    const f = cornerOf(k)[0];
    const i = of[f] ?? -1;
    // Before the islands arrive every face is "unknown": one group, as a click always was.
    const g = groups.get(i) ?? groups.set(i, { face: f, keys: [] }).get(i)!;
    g.keys.push(k);
    if (f > g.face) g.face = f;
  }
  const one = [...groups.values()].sort((a, b) => b.face - a.face);
  return one.length > 1 ? [{ face: one[0]!.face, keys: every, all: true }, ...one] : one;
}

/** Where a candidate list's pick `index` stands for the user: "All" for the first pick of Corners, else its number among the single things. */
function numbered(list: readonly Candidate[], index: number): { all: boolean; i: number; n: number } {
  const skip = list[0]?.all ? 1 : 0;
  return { all: list[index]?.all === true, i: index + 1 - skip, n: list.length - skip };
}

/** What the last click took: where it is in its place's run, and how many things lie there. */
export interface Taken {
  readonly candidate: Candidate;
  /** Its place in the run, from 0, and the run's length. */
  readonly index: number;
  readonly count: number;
}

/**
 * The run of clicks in one place. `scope` names what the clicks were made over (the faces shown, the layer, the pick
 * mode, the design's mark): another scope starts the run again at the top, as a click elsewhere does.
 */
export class FaceCycle {
  private mem: ClickMemory | null = null;
  private scope = '';
  /** The run before the last click when that click went on with it; null when the last click began a run. */
  private before: ClickMemory | null = null;
  /** What lay at the place when the last click was made, in the order the run goes through it. */
  private list: readonly Candidate[] = [];

  /** A click at `at` over `candidates`: the one it takes, or null when nothing lies there. */
  take(candidates: readonly Candidate[], at: Px, scope: string): Taken | null {
    const had = scope === this.scope ? this.mem : null;
    const { mem } = choosePick(candidates.map((c) => c.face), at, had);
    this.scope = scope;
    this.mem = mem;
    this.list = candidates;
    // choosePick hands back the run's own ids when the click went on with it, and a new list when it began a run.
    this.before = had !== null && mem !== null && mem.ids === had.ids ? had : null;
    if (mem === null) return null;
    return { candidate: candidates[mem.index]!, index: mem.index, count: candidates.length };
  }

  /** What the last click took, while `at` is still in its place (within the click distance of where the run began); null otherwise or in another scope. */
  held(at: Px, scope: string): { face: number; index: number; count: number } | null {
    const m = this.mem;
    if (!m || scope !== this.scope || !isClick([m.x, m.y], at)) return null;
    return { face: m.ids[m.index]!, index: m.index, count: m.ids.length };
  }

  /** `held`, with the candidate the click took and its number for the figures line (i of n; `all` for the first pick of Corners). */
  place(at: Px, scope: string): { face: number; candidate: Candidate; all: boolean; i: number; n: number } | null {
    const m = this.mem;
    if (!m || scope !== this.scope || !isClick([m.x, m.y], at)) return null;
    const candidate = this.list[m.index];
    if (!candidate) return null;
    return { face: m.ids[m.index]!, candidate, ...numbered(this.list, m.index) };
  }

  /** The run's start and the faces it was made over, in this scope; null with no run. */
  origin(scope: string): { at: Px; faces: readonly number[] } | null {
    const m = this.mem;
    return m && scope === this.scope ? { at: [m.x, m.y], faces: m.ids } : null;
  }

  /**
   * A double click at `at`: the face its first click took, not the one its second took (the cycle goes back to it);
   * null when no click was made in this place.
   */
  doubled(at: Px, scope: string): number | null {
    const m = this.mem;
    if (!m || scope !== this.scope || !isClick([m.x, m.y], at)) return null;
    const first = this.before ?? m;
    this.mem = { ...m, index: first.index };
    this.before = null;
    return m.ids[first.index]!;
  }

  /** Forgets the run: the next click takes the top one. */
  reset(): void {
    this.mem = null;
    this.before = null;
  }
}
