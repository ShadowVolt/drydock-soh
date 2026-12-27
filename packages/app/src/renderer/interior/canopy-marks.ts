// SPDX-License-Identifier: MIT
// Wireframe outline of a selected 3D canopy window's cutter volume (shown in the editor when the window is selected
// and not already open in Loft or Edit Mode, never exported or shown in Preview).
import * as api from '@drydock-soh/core/api';
import { drawingFor } from '../view/drawn-forms';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps, InteriorDrawing } from './deps';
import { INK, Sketchpad, type Stroke } from './draw';
import type { InteriorChange } from './state';

interface CanopyCutEntry {
  readonly window?: number;
  readonly style?: api.CanopyStyle;
  readonly source?: readonly (readonly api.Vec3[])[];
}

/** What is kept of Window part `id` while it cuts hulls, or null. The shape it cuts with is under a key of its own (interior/canopy.rs). */
export function findCanopyRecord(companion: api.Companion, id: number): CanopyCutEntry | null {
  const extra = companion.rooms?.extra;
  const of = (list: unknown): CanopyCutEntry | undefined =>
    Array.isArray(list) ? (list as (CanopyCutEntry | null)[]).find((x) => x?.window === id) ?? undefined : undefined;
  const cut = of(extra?.canopyCuts);
  return cut ? { ...of(extra?.canopyShapes), ...cut } : null;
}

function pointKey(p: api.Vec3): string {
  return `${Math.round(p[0] * 1000)},${Math.round(p[1] * 1000)},${Math.round(p[2] * 1000)}`;
}

function addEdge(out: [api.Vec3, api.Vec3][], seen: Set<string>, a: api.Vec3, b: api.Vec3): void {
  const ka = pointKey(a);
  const kb = pointKey(b);
  if (ka === kb) return;
  const key = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`;
  if (seen.has(key)) return;
  seen.add(key);
  out.push([a, b]);
}

/** Deduplicated wireframe edges of the cutter volume for tracked Window part `id`, or empty if none. */
export function cutterEdgesOf(design: api.Design, companion: api.Companion, id: number): [api.Vec3, api.Vec3][] {
  if (rowOf(design, id)?.type !== api.PART_TYPES.Window) return [];
  const rec = findCanopyRecord(companion, id);
  if (!rec) return [];
  const out: [api.Vec3, api.Vec3][] = [];
  const seen = new Set<string>();
  const draw = drawingFor(companion, id);
  if (draw?.kind === 'form') {
    try {
      const faces = api.formFaces(draw);
      for (const f of faces) {
        const edgeCount = new Map<string, { count: number; a: api.Vec3; b: api.Vec3 }>();
        for (const t of f.tris) {
          for (let i = 0; i < 3; i++) {
            const a = t[i]!.pos;
            const b = t[(i + 1) % 3]!.pos;
            const ka = pointKey(a);
            const kb = pointKey(b);
            if (ka === kb) continue;
            const ek = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`;
            const cur = edgeCount.get(ek);
            if (cur) cur.count++;
            else edgeCount.set(ek, { count: 1, a, b });
          }
        }
        // Only draw each face's outer boundary edges (skip internal triangulation diagonals).
        for (const { count, a, b } of edgeCount.values()) {
          if (count === 1) addEdge(out, seen, a, b);
        }
      }
      return out;
    } catch {
      // Fall through to stored source if formFaces cannot rebuild.
    }
  }
  if (Array.isArray(rec.source)) {
    for (const poly of rec.source) {
      if (!Array.isArray(poly) || poly.length < 3) continue;
      for (let i = 0; i < poly.length; i++) {
        addEdge(out, seen, poly[i]!, poly[(i + 1) % poly.length]!);
      }
    }
  }
  return out;
}

export class CanopyMarks implements InteriorDrawing {
  private readonly pad: Sketchpad;
  private readonly offs: (() => void)[];

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'canopy cutter marks');
    this.offs = [
      d.ctx.selection.onChange(() => this.draw()),
      d.ctx.view.edit.onChange(() => this.draw()),
    ];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('rooms') || what.has('view') || what.has('tool')) this.draw();
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.pad.dispose();
  }

  private draw(): void {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1 || this.d.ctx.view.edit.on) {
      this.pad.clear();
      return;
    }
    const id = ids[0]!;
    const { design, companion } = this.d.host();
    const edges = cutterEdgesOf(design, companion, id);
    if (!edges.length) {
      this.pad.clear();
      return;
    }
    const strokes: Stroke[] = edges.map(([a, b]) => ({ points: [a, b], color: INK.stretch, dashed: true }));
    this.pad.lines(strokes);
  }
}
