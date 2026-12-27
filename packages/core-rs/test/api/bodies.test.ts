// SPDX-License-Identifier: MIT
// Over the module: the net of a shape, what the page draws of one, and each edit in the page against the edit in the core (rust/src/api/bodies.rs, build/body). What the
// shapes and the ways of lines are held to is in rust/src/build/body/proof.
import * as api from '../../src/api/index';
import { questions } from '../../src/api/questions';
import { describe, expect, it } from 'vitest';

type On = { design: api.Design; companion: api.Companion };
/** Edits as the app makes them, each list a step. */
const after = (from: On, ...steps: api.Edit[][]): On => {
  const doc = new api.DesignDocument(from.design as never, { companion: from.companion } as never);
  for (const edits of steps) doc.apply(api.commandOfEdits(api.handEdits(edits, doc.companion as api.Companion) as never, 'A step'));
  return { design: doc.design as api.Design, companion: doc.companion as api.Companion };
};
const empty = (): On => ({ design: api.newDesign('spacecraft'), companion: api.EMPTY_COMPANION });
const only = (s: On): number => {
  expect(s.design.parts).toHaveLength(1);
  return s.design.parts[0]!.id;
};
/** The net a part keeps, as a caller has it: without what the core alone needs. */
const netOf = (s: On, part: number): api.BodyShape => {
  const d = api.drawingOf(s.companion, part)?.drawing;
  if (d?.kind !== 'body') throw new Error('not a body');
  const { frame, points, lines, areas, plainLines, next } = d;
  return { frame, points, lines, areas, plainLines, next };
};
const at = (s: api.BodyShape, id: number): api.Vec3 => s.points.find((p) => p.id === id)!.at;
/** A part's corners as the page has them: 32 bits a number. */
const packed = (s: On, part: number, what: 'pos' | 'normal'): number[] => api.getPart(s.design, part)!.faces.flatMap((f) => f.tris.flatMap((t) => t.flatMap((v) => [...v[what]].map(Math.fround))));

const BOX = (): api.BodyShape => api.shapeBody('box', [[0, 0, 0], [10, 10, 10]]);
const CYLINDER = (): api.BodyShape => api.shapeBody('cylinder', [[0, 0, 0], 5, 12]);
const SHAPES: Readonly<Record<api.BodyKind, readonly unknown[]>> = {
  box: [[0, 0, 0], [4, 6, 2]], wedge: [[0, 0, 0], [4, 6, 2], 'y+'], cylinder: [[0, 0, 0], 5, 12], cone: [[0, 0, 0], 5, 12], sphere: [[1, 2, 3], 4], capsule: [[0, 0, 0], 3, 14], torus: [[0, 0, 0], 9, 2],
};
const shift = (x: number, y: number, z: number): api.Mat4 => [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z, 0, 0, 0, 1];
const TOP_FRONT = { a: [0, 0, 10], b: [10, 0, 10] } as const;

describe('bodies', () => {
  it("the page's view is the part's skin", () => {
    for (const [kind, args] of Object.entries(SHAPES) as [api.BodyKind, readonly unknown[]][]) {
      const s = after(empty(), [api.addBody(api.shapeBody(kind, args))]);
      const id = only(s);
      const view = api.bodyView(netOf(s, id));
      expect([...view.positions], kind).toEqual(packed(s, id, 'pos'));
      expect([...view.normals], kind).toEqual(packed(s, id, 'normal'));
      expect(view.area).toHaveLength(view.positions.length / 9);
      expect(api.bodyReading(s.design, s.companion, id, { points: [at(netOf(s, id), 1)] })).toMatchObject({ corner: false, triangles: view.area.length });
    }
  });

  // What each works on, made in the page too, and the edit. `id` is the part's.
  const top = (s: api.BodyShape): api.FaceSelector => ({ areas: [s.areas[1]!.id] });
  // One box over another in one body: the top of the first (area 1) and the floor of the second (area 6) face each other, as the ends of a bridge have to.
  const TWO = (): api.BodyShape => {
    const [low, high] = [BOX(), api.shapeBody('box', [[0, 0, 20], [10, 10, 30]])];
    const on = low.next - 1;
    return {
      ...low,
      points: [...low.points, ...high.points.map((p) => ({ ...p, id: p.id + on }))],
      lines: [...low.lines, ...high.lines.map((l) => ({ ...l, id: l.id + on, ends: [l.ends[0] + on, l.ends[1] + on] as const }))],
      areas: [...low.areas, ...high.areas.map((a) => ({ ...a, id: a.id + on, ring: a.ring.map((p) => p + on) }))],
      next: on + high.next,
    };
  };
  const ACROSS: api.Edit = api.knifeCut(1, { lines: [{ points: [[5, 0, 10], [5, 10, 10]], along: [0, 0, -1] }] });
  const cases: readonly [string, () => api.BodyShape, (id: number, s: api.BodyShape) => api.Edit][] = [
    ['moveElements', BOX, (id) => api.moveElements(id, { points: [[10, 10, 10]] }, shift(1, 2, 3))],
    ['slideElements', BOX, (id) => api.slideElements(id, { edges: [TOP_FRONT] }, { factor: 0.25, side: [0, 1, 0] })],
    ['mergePoints', BOX, (id) => api.mergePoints(id, { points: [TOP_FRONT.a, TOP_FRONT.b] }, { at: 'centre' })],
    ['mergeByDistance', () => api.shapeBody('capsule', [[0, 0, 0], 5, 10.5]), (id) => api.mergeByDistance(id, { distanceFt: 0.6 })],
    ['deleteElements', BOX, (id, s) => api.deleteElements(id, top(s))],
    ['extrudeEdges', () => api.bodyAfter(BOX(), api.deleteElements(1, top(BOX()))), (id) => api.extrudeEdges(id, { edges: [TOP_FRONT] }, { offset: [0, -3, 1] })],
    ['loopCut', CYLINDER, (id) => api.loopCut(id, { a: [5, 0, 0], b: [5, 0, 12] }, { at: 0.4 })],
    ['knifeCut', BOX, (id) => api.knifeCut(id, (ACROSS as unknown as { args: [number, api.KnifeCut] }).args[1])],
    ['dissolve', () => api.bodyAfter(BOX(), ACROSS), (id) => api.dissolve(id, { edges: [{ a: [5, 0, 10], b: [5, 10, 10] }] })],
    ['pushPull', CYLINDER, (id, s) => api.pushPull(id, { areas: [s.areas[5]!.id] }, { distance: 3 })],
    ['inset', BOX, (id, s) => api.inset(id, top(s), { width: 2 })],
    ['bevelEdges', BOX, (id) => api.bevelEdges(id, { edges: [TOP_FRONT] }, { width: 1 })],
    ['bridge', TWO, (id, s) => api.bridge(id, { region: top(s) }, { region: { areas: [s.areas[6]!.id] } })],
    ['setPoints', CYLINDER, (id) => api.setPoints(id, { points: [[5, 0, 12]] }, { corner: true })],
    ['setLines', BOX, (id) => api.setLines(id, { edges: [TOP_FRONT] }, { hard: false, straight: false })],
    ['setLines, handles', BOX, (id) => api.setLines(id, { edges: [{ a: TOP_FRONT.b, b: TOP_FRONT.a }] }, { handles: [[-3, 0, 2], [3, 0, 1]] })],
    ['setLines, steps', CYLINDER, (id) => api.setLines(id, { points: [[5, 0, 12], [0, 5, 12]] }, { steps: 9 })],
    ['setAreas', BOX, (id, s) => api.setAreas(id, { areas: s.areas.map((a) => a.id) }, { shape: 'smooth' })],
    ['setBody', BOX, (id) => api.setBody(id, { plainLines: true })],
  ];
  it.each(cases)('each edit in the page is the edit in the core: %s', (_, shape, edit) => {
    const was = shape();
    const s = after(empty(), [api.addBody(was)]);
    const id = only(s);
    const before = netOf(s, id);
    const tried = api.bodyAfter(before, edit(id, before));
    expect(tried).not.toEqual(before);
    const done = after(s, [edit(id, before)]);
    expect(netOf(done, id)).toEqual(tried);
    expect([...api.bodyView(tried).positions]).toEqual(packed(done, id, 'pos'));
  });

  it('does both halves in the page as in the core', () => {
    const s = after(empty(), [api.addBody(api.shapeBody('box', [[-5, 0, 0], [5, 10, 10]]), { alike: true })]);
    const id = only(s);
    const [edit] = api.handEdits([api.moveElements(id, { points: [[5, 10, 10]] }, shift(1, 0, 2))], s.companion) as [api.Edit];
    const tried = api.bodyAfter(netOf(s, id), edit);
    expect(tried.points.map((p) => p.at)).toEqual(expect.arrayContaining([[6, 10, 12], [-6, 10, 12]]));
    expect(netOf(after(s, [api.moveElements(id, { points: [[5, 10, 10]] }, shift(1, 0, 2))]), id)).toEqual(tried);
  });

  it('makes a prism and a pyramid of a number of sides, and is round without one', () => {
    const six = api.shapeBody('cylinder', [[0, 0, 0], 5, 12, 6]);
    expect([six.points.length, six.areas.length, six.plainLines]).toEqual([12, 8, true]);
    expect(six.lines.every((l) => l.straight && l.hard)).toBe(true);
    // The sides and the two ends, no finer than they are.
    expect(api.bodyView(six).area).toHaveLength(6 * 2 + 2 * 4);
    expect(api.shapeBody('cone', [[0, 0, 0], 5, 12, 5]).points).toHaveLength(6);
    expect(api.shapeBody('cylinder', [[0, 0, 0], 5, 12, null])).toEqual(CYLINDER());
    expect(() => api.shapeBody('cone', [[0, 0, 0], 5, 12, 65])).toThrow(/^shapeBody \(cone\): can't make a cone: the number of sides must be a whole number from 3 to 64/);
    // It is a part like any other body, and stays one.
    const s = after(empty(), [api.addBody(six)]);
    expect(api.formState(s.design, s.companion, only(s))).toBe('drawn');
  });

  it('gives a part without a net one, and leaves what Loft drew alone', () => {
    const plain = after(empty(), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [10, 10, 10]) })]);
    const id = only(plain);
    expect(api.drawingOf(plain.companion, id)).toBeNull();
    const soft = after(plain, [api.setLines(id, { edges: [TOP_FRONT] }, { hard: false })]);
    expect(netOf(soft, id).areas).toHaveLength(6);
    expect(netOf(soft, id).lines.filter((l) => !l.hard)).toHaveLength(1);

    const section = (n: string, y: number): api.FormSection => ({ id: n, at: y, places: [[8, y, 0], [8, y, 10]], radii: [0, 0] });
    const loft = after(empty(), [api.addForm({ axis: 'y', frame: api.identity(), corners: ['a', 'b'], half: true, smooth: false, ends: 'both', sections: [section('s1', 0), section('s2', 20)] })]);
    for (const [s, why] of [[loft, /drawn with Loft/]] as const) {
      const part = only(s);
      const all = { faces: [0] };
      for (const edit of [api.setPoints(part, all, { corner: true }), api.setLines(part, all, { straight: false }), api.setAreas(part, all, { shape: 'smooth' }), api.setBody(part, { plainLines: true }), api.setBody(part, { fromFaces: true })]) {
        expect(() => after(s, [edit])).toThrow(why);
      }
      // What a pick of it is can be asked all the same.
      expect(api.bodyReading(s.design, s.companion, part, all).triangles).toBeGreaterThan(0);
    }
  });

  it('keeps a part as it is when it was changed elsewhere', () => {
    const s = after(empty(), [api.addBody(BOX())]);
    const id = only(s);
    // Another program wrote other faces: the notes stay as they were.
    const elsewhere: On = { design: after(s, [api.replaceGeometry(id, api.box([0, 0, 0], [10, 10, 14]) as never)]).design, companion: s.companion };
    expect(api.formState(elsewhere.design, elsewhere.companion, id)).toBe('byHand');
    const kept = after(elsewhere, [api.setBody(id, { fromFaces: true })]);
    expect(api.formState(kept.design, kept.companion, id)).toBe('drawn');
    expect(api.getPart(kept.design, id)!.faces).toEqual(api.getPart(elsewhere.design, id)!.faces);
    expect(Math.max(...netOf(kept, id).points.map((p) => p.at[2]))).toBe(14);
    // New lines of it are as they were set before.
    expect(netOf(kept, id).plainLines).toBe(false);
  });

  it('4,000 faces: reading a part without a net takes no longer than its topology does', () => {
    const ball = (): On => after(empty(), [api.addPartOfType('Hull', { faces: api.sphere([0, 0, 0], 30, 128, 32) })]);
    const quickest = (ask: (s: On, part: number) => unknown): number => {
      // Each time a ship of its own, as the core keeps what it worked out about faces.
      const times = [0, 1, 2, 3, 4].map(() => {
        const s = ball();
        const part = only(s);
        const from = performance.now();
        ask(s, part);
        return performance.now() - from;
      });
      return Math.min(...times);
    };
    const topology = quickest((s, part) => questions.topology(s as never, part));
    let read: api.BodyReading | undefined;
    const reading = quickest((s, part) => {
      read = api.bodyReading(s.design, s.companion, part, { faces: [2000] });
    });
    expect(read).toMatchObject({ plainLines: true, triangles: 128 * 2 + 128 * 30 * 2 });
    // The two take about the same: the margin is for the machine's noise, and a reading that worked the faces out again would be far over it.
    expect(reading).toBeLessThanOrEqual(topology * 1.5);
    // And one of its lines can be curved.
    const s = ball();
    const part = only(s);
    const [a, b] = [[30, 0, 0], [30 * Math.cos(Math.PI / 64), 30 * Math.sin(Math.PI / 64), 0]] as unknown as [api.Vec3, api.Vec3];
    const bent = netOf(after(s, [api.setLines(part, { edges: [{ a, b }] }, { straight: false })]), part);
    expect(bent.lines.filter((l) => !l.straight)).toHaveLength(1);
  });
});
