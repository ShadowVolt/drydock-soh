// SPDX-License-Identifier: MIT
// The hull forms of a ship that keep their cross-sections (api.drawingOf), for what lists them: the parts list marks them, and Stands On chooses among them. Bodies, which
// keep their points, lines and areas, are here too: Stands On offers them beside the forms, and the Item panel lists their cuts.
import * as api from '@drydock-soh/core/api';

export interface DrawnForm {
  readonly sections: number;
  /** A linked copy of it is its mirror image across the ship's middle. */
  readonly bothSides: boolean;
}

const NONE: ReadonlyMap<number, DrawnForm> = new Map();
const kept = new WeakMap<api.Companion, ReadonlyMap<number, DrawnForm>>();

/** Whether `b` is `a` mirrored across the ship's middle: both are placements of one shape, row by row. */
const mirrored = (a: api.Mat4, b: api.Mat4): boolean => a.every((v, i) => Math.abs((i < 4 ? -v : v) - b[i]!) < 1e-3);

/** Every form of a ship, by part, the linked copies of one among them: they share its sections. */
export function formsOf(c: api.Companion): ReadonlyMap<number, DrawnForm> {
  const drawn = Object.entries(c.drawings?.parts ?? {});
  if (!drawn.length) return NONE;
  let out = kept.get(c);
  if (!out) {
    const forms = new Map<number, DrawnForm>();
    for (const [key, d] of drawn) {
      if (d.kind !== 'form') continue;
      const id = Number(key), sections = d.sections.length;
      const copies = linkedWith(c, id);
      if (!copies.length) forms.set(id, { sections, bothSides: false });
      for (const m of copies) forms.set(m.id, { sections, bothSides: copies.some((o) => mirrored(m.matrix, o.matrix)) });
    }
    kept.set(c, (out = forms));
  }
  return out;
}

/** Part `id` and its linked copies, each with its place; none for a part without copies. */
export const linkedWith = (c: api.Companion, id: number): readonly { readonly id: number; readonly matrix: api.Mat4 }[] =>
  Object.values(c.links).find((g) => g.parts.some((m) => m.id === id))?.parts ?? [];

/** The linked copy that is part `id`'s mirror image across the ship's middle, or null. */
export function acrossOf(c: api.Companion, id: number): number | null {
  const all = linkedWith(c, id);
  const own = all.find((m) => m.id === id);
  return (own && all.find((m) => m.id !== id && mirrored(own.matrix, m.matrix))?.id) ?? null;
}

const found = new WeakMap<api.Companion, Map<number, api.Drawing | null>>();
/** What part `id` was drawn with, a linked copy the drawing of the shape it shares; null for a part that wasn't drawn. */
export function drawingFor(c: api.Companion, id: number): api.Drawing | null {
  if (!c.drawings) return null;
  let known = found.get(c);
  if (!known) found.set(c, (known = new Map()));
  let drawing = known.get(id);
  if (drawing === undefined) known.set(id, (drawing = api.drawingOf(c, id)?.drawing ?? null));
  return drawing;
}
/** The points, lines and areas that part `id` keeps; null for a part that keeps none. */
export function bodyOf(c: api.Companion, id: number): api.BodyDrawing | null {
  const drawing = drawingFor(c, id);
  return drawing?.kind === 'body' ? drawing : null;
}

/** Every part that others can stand on: the forms and the bodies, their linked copies among them. */
export function carriersOf(c: api.Companion): ReadonlySet<number> {
  const bodies = Object.entries(c.drawings?.parts ?? {}).filter(([, d]) => d.kind === 'body').map(([id]) => Number(id));
  return new Set([...formsOf(c).keys(), ...bodies.flatMap((id) => [id, ...linkedWith(c, id).map((m) => m.id)])]);
}

const states = new WeakMap<object, { readonly drawings: api.Companion['drawings']; readonly byHand: boolean }>();
/** Whether form `id` was shaped by hand since it was drawn, or body `id` was changed elsewhere since. The core makes it again to tell, so the answer is kept until the part or a drawing changes. */
export function shapedByHand(d: api.Design, c: api.Companion, id: number): boolean {
  const part = api.getPart(d, id);
  if (!part) return false;
  let was = states.get(part);
  if (!was || was.drawings !== c.drawings) states.set(part, (was = { drawings: c.drawings, byHand: api.formState(d, c, id) === 'byHand' }));
  return was.byHand;
}
