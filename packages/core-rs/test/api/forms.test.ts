// SPDX-License-Identifier: MIT
// Over the module: a form made, changed and drawn again, its drawing through a save, on both sides of the ship, and formState, formFaces and drawingOf
// (rust/src/build/hull/forms.rs, companion/drawings.rs). What a change does to the faces is held in rust/src/build/hull/proof.
import * as api from '../../src/api/index';
import { describe, expect, it } from 'vitest';

type On = { design: api.Design; companion: api.Companion };
/** Edits as the app makes them, each list a step. */
const after = (from: On, ...steps: api.Edit[][]): On => {
  const doc = new api.DesignDocument(from.design as never, { companion: from.companion } as never);
  for (const edits of steps) doc.apply(api.commandOfEdits(api.handEdits(edits, doc.companion as api.Companion) as never, 'A step'));
  return { design: doc.design as api.Design, companion: doc.companion as api.Companion };
};
const empty = (): On => ({ design: api.newDesign('spacecraft'), companion: api.EMPTY_COMPANION });

const section = (id: string, at: number, corners: readonly (readonly [number, number])[]): api.FormSection => ({ id, at, places: corners.map(([u, v]) => [u, at, v]), radii: corners.map(() => 0) });
const HALF = [[8, 0], [8, 10]] as const;
const body = (): api.FormShape => ({
  axis: 'y', frame: api.identity(), corners: ['c1', 'c2'], half: true, smooth: false, ends: 'both',
  sections: [section('s1', 0, HALF), section('s2', 20, HALF), section('s3', 40, HALF)],
});
const RING = [[12, 0], [16, 0], [16, 3], [12, 3]] as const;
const nacelle = (): api.FormShape => ({ ...body(), corners: ['a', 'b', 'c', 'd'], half: false, sections: [section('s1', 0, RING), section('s2', 20, RING)] });
const ids = (s: On): number[] => s.design.parts.map((p) => p.id);
const drawn = (s: On, part: number): api.FormDrawing => {
  const d = api.drawingOf(s.companion, part);
  if (d?.drawing.kind !== 'form') throw new Error('not a form');
  return d.drawing;
};
const places = (faces: readonly api.Face[]): number[][] => faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => [...v.pos])));

describe('a form', () => {
  it('is made from its sections, and drawn by the page with the same faces', () => {
    const s = after(empty(), [api.addForm(body())]);
    const [id] = ids(s) as [number];
    expect(drawn(s, id)).toMatchObject({ kind: 'form', ...body(), steps: [] });
    expect(api.formState(s.design, s.companion, id)).toBe('drawn');
    expect(places(api.formFaces(body()))).toEqual(places(api.getPart(s.design, id)!.faces));
    // A whole drawing is taken for a shape too.
    expect(api.formFaces(drawn(s, id))).toHaveLength(api.formFaces(body()).length);
  });

  it('is changed in place, and comes back with an undo', () => {
    const doc = new api.DesignDocument(empty().design as never, { companion: api.EMPTY_COMPANION } as never);
    doc.apply(api.commandOf(api.addForm(body())));
    const id = doc.design.parts[0]!.id;
    const top = (): number => Math.max(...places(api.getPart(doc.design as api.Design, id)!.faces).map((p) => p[2]!));
    const raised: api.FormShape = { ...body(), sections: body().sections.map((x) => ({ ...x, places: x.places.map(([a, b, c]) => [a, b, c === 10 ? 13 : c] as api.Vec3) })) };
    doc.apply(api.commandOf(api.setForm(id, raised)));
    expect(top()).toBe(13);
    expect(api.drawingOf(doc.companion as api.Companion, id)!.drawing).toMatchObject({ sections: raised.sections });
    doc.undo();
    expect(top()).toBe(10);
    expect(api.drawingOf(doc.companion as api.Companion, id)!.drawing).toMatchObject({ sections: body().sections });
  });

  it('keeps its drawing in the companion text', () => {
    const s = after(empty(), [api.addForm({ ...body(), smooth: true })]);
    const { companion, warnings } = api.readCompanion(api.writeCompanion(s.companion));
    expect(warnings).toEqual([]);
    expect(companion.drawings).toEqual(s.companion.drawings);
    expect(api.formState(s.design, companion, ids(s)[0]!)).toBe('drawn');
    expect(api.writeCompanion(api.EMPTY_COMPANION)).not.toContain('drawings');
  });

  it('is on both sides of the ship, plates that are added later too', () => {
    const s = after(empty(), [api.addForm(nacelle())]);
    const [id] = ids(s) as [number];
    const both = after(s, [api.setForm(id, drawn(s, id), { bothSides: true })]);
    expect(ids(both)).toHaveLength(2);
    const port = ids(both).find((x) => x !== id)!;
    expect(api.drawingOf(both.companion, port)).toMatchObject({ part: id, matrix: [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] });
    expect(api.formState(both.design, both.companion, port)).toBe('drawn');
    const plate = { outline: [[-1, -1], [1, -1], [1, 1], [-1, 1]], frame: { origin: [14, 10, 3], u: [1, 0, 0], v: [0, 1, 0] }, lift: 0.1 } as const;
    const plated = after(both, [api.addPlates(id, [plate as never])]);
    expect(ids(plated)).toHaveLength(4);
    expect(Object.values(plated.companion.links).map((g) => g.parts.length)).toEqual([2, 2]);
    expect(ids(after(both, [api.setForm(id, drawn(both, id), { bothSides: false })]))).toEqual([id]);
  });

  it('says so when it was shaped by hand, and goes back to its sections', () => {
    const s = after(empty(), [api.addForm(body())]);
    const [id] = ids(s) as [number];
    const cut = after(s, [api.loopCut(id, { near: [8, 10, 0] } as never)]);
    expect(api.formState(cut.design, cut.companion, id)).toBe('byHand');
    const back = after(cut, [api.redraw(id)]);
    expect(api.formState(back.design, back.companion, id)).toBe('drawn');
    expect(api.drawingOf(back.companion, 999)).toBeNull();
    expect(api.formState(back.design, back.companion, 999)).toBeNull();
  });

  it('refuses sections nothing can be made of, with the section named', () => {
    const crossed = { ...nacelle(), sections: [section('s1', 0, RING), section('s2', 20, [[12, 0], [16, 3], [16, 0], [12, 3]])] };
    expect(() => api.formFaces(crossed)).toThrow('section 2 crosses itself');
    expect(() => api.formFaces({ ...body(), corners: ['c1', 'c1'] })).toThrow('id of its own');
  });
});
