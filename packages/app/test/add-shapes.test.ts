// SPDX-License-Identifier: MIT
// Shift+A's shapes (renderer/model/add-shapes.ts): centered on the 3D cursor, turned to their axis, their faces facing out; the edit is addBody; a kit piece lands with its
// bottom center on the cursor. The part type is the owner's placeholder default.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ADD_ENTRIES, newPartDefault } from '../src/shared/add-menu';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { ADD_KINDS, ADD_ROWS, addDefaults, addEdit, kitPlacement, shapeNet, type AddKind, type AddOptions } from '../src/renderer/model/add-shapes';
import { TEXT } from '../src/shared/text';

const M = FEET_PER_METER;
const KINDS = ADD_KINDS;

/** The faces of the part that a shape makes. */
function made(kind: AddKind, o: AddOptions, at: api.Vec3): readonly api.Face[] {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Add'), [addEdit(kind, o, at)]).design;
  return api.facesOf(d, d.parts.at(-1)!.id);
}

/** The box round the faces' corners. */
function bounds(faces: readonly api.Face[]): { min: number[]; max: number[] } {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const f of faces) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
    min[a] = Math.min(min[a]!, v.pos[a]!);
    max[a] = Math.max(max[a]!, v.pos[a]!);
  }
  return { min, max };
}

const sub = (a: readonly number[], b: readonly number[]): number[] => [a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!];
const dot = (a: readonly number[], b: readonly number[]): number => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!;
const cross = (a: readonly number[], b: readonly number[]): number[] => [a[1]! * b[2]! - a[2]! * b[1]!, a[2]! * b[0]! - a[0]! * b[2]!, a[0]! * b[1]! - a[1]! * b[0]!];

/**
 * How many triangles face into the shape by their winding (the side the game draws: corners stored clockwise seen from
 * outside, so cross(b - a, c - a) points in, as core's builders store them): for a solid with no dents, one whose winding
 * normal points toward the middle of its corners; for a torus, toward the middle of its tube (the ring circle round `axis`
 * through `at`).
 */
function facingIn(faces: readonly api.Face[], kind: string, o: { axis: 'x' | 'y' | 'z'; ringRadiusFt: number }, at: readonly number[]): number {
  const all = faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos)));
  const inside = [0, 1, 2].map((k) => all.reduce((s, p) => s + p[k]!, 0) / all.length);
  const ax = [o.axis === 'x' ? 1 : 0, o.axis === 'y' ? 1 : 0, o.axis === 'z' ? 1 : 0];
  let bad = 0;
  for (const f of faces) for (const t of f.tris) {
    const [a, b, c] = t.map((v) => v.pos) as unknown as [readonly number[], readonly number[], readonly number[]];
    const n = cross(sub(c, a), sub(b, a)); // outward for the game's clockwise winding
    const mid = [(a[0]! + b[0]! + c[0]!) / 3, (a[1]! + b[1]! + c[1]!) / 3, (a[2]! + b[2]! + c[2]!) / 3];
    if (kind === 'torus') {
      const r = sub(mid, at);
      const along = dot(r, ax);
      const flat = sub(r, ax.map((x) => x * along));
      const len = Math.hypot(flat[0]!, flat[1]!, flat[2]!);
      const ring = [at[0]! + (flat[0]! / len) * o.ringRadiusFt, at[1]! + (flat[1]! / len) * o.ringRadiusFt, at[2]! + (flat[2]! / len) * o.ringRadiusFt];
      if (dot(n, sub(mid, ring)) <= 0) bad++;
    } else if (dot(n, sub(mid, inside)) <= 0) bad++;
  }
  return bad;
}

describe("Shift+A's shapes", () => {
  it("the Model workspace starts at Hull, the Interior workspace at Mesh, and the design's remembered type wins in both", () => {
    const none = api.EMPTY_COMPANION;
    expect(newPartDefault('model', none)).toBe('Hull');
    expect(newPartDefault('interior', none)).toBe('Mesh');
    const mesh: api.Companion = { ...none, newPartType: 'Mesh' };
    const hull: api.Companion = { ...none, newPartType: 'Hull' };
    expect(newPartDefault('model', mesh)).toBe('Mesh');
    expect(newPartDefault('interior', hull)).toBe('Hull');
    for (const k of KINDS) expect(addDefaults(k).type).toBe('Hull');
    for (const k of KINDS) expect(addDefaults(k, 'Mesh').type).toBe('Mesh');
  });

  it("the Add menu lists the shapes, then Loft, Kit Piece and Prop, each with an action label from TEXT", () => {
    expect(ADD_ENTRIES.map((e) => e.action)).toEqual([...KINDS.map((k) => `add.${k}`), 'tool.loft', 'add.kitPiece', 'add.prop', 'add.furniture', 'add.asMesh']);
    for (const e of ADD_ENTRIES) {
      expect(Object.keys(e)).toEqual(['action']);
      expect(typeof (TEXT.actions as Record<string, string>)[e.action]).toBe('string');
    }
    for (const k of KINDS) expect(ADD_ROWS[k].slice(-2)).toEqual(['type', 'look']);
    // How finely a round one is divided goes by how much it bends. Sides makes flat ones of every kind that is round.
    expect(KINDS.filter((k) => ADD_ROWS[k].includes('sides'))).toEqual(['cylinder', 'cone', 'sphere', 'capsule', 'torus']);
  });

  it('a box is centered on the cursor, 2 m a side', () => {
    const b = bounds(made('box', addDefaults('box'), [10, 0, 5]));
    [10 - M, -M, 5 - M].forEach((v, i) => expect(b.min[i]).toBeCloseTo(v, 5));
    [10 + M, M, 5 + M].forEach((v, i) => expect(b.max[i]).toBeCloseTo(v, 5));
  });

  it('a cylinder along x runs its height along x, centered on the cursor', () => {
    const b = bounds(made('cylinder', { ...addDefaults('cylinder'), axis: 'x' }, [0, 0, 0]));
    expect(b.max[0]! - b.min[0]!).toBeCloseTo(2 * M, 5);
    expect(b.max[1]! - b.min[1]!).toBeCloseTo(2 * M, 5); // the diameter: its ring has a point on each axis
    expect(b.min[0]).toBeCloseTo(-M, 5);
    // Along z, its base is half its height below the cursor, as for the cone and the capsule.
    for (const k of ['cylinder', 'cone', 'capsule'] as const) {
      const z = bounds(made(k, addDefaults(k), [1, 2, 3]));
      // A capsule's ends are bent areas without a point at the tip: their middle comes from the lines round them, 0.003 mm off here, where a round body may be off by 0.05 %.
      const digits = k === 'capsule' ? 4 : 5;
      expect(z.min[2], k).toBeCloseTo(3 - M, digits);
      expect(z.max[2], k).toBeCloseTo(3 + M, digits);
    }
    const s = bounds(made('sphere', { ...addDefaults('sphere'), axis: 'y' }, [1, 2, 3]));
    expect((s.min[1]! + s.max[1]!) / 2).toBeCloseTo(2, 5);
  });

  it('every kind on every axis faces out', () => {
    for (const k of KINDS) for (const axis of ['x', 'y', 'z'] as const) {
      const o = { ...addDefaults(k), axis };
      const f = made(k, o, [3, 4, 5]);
      expect(f.length, `${k} ${axis}`).toBeGreaterThan(0);
      // each face's drawn side points away from the shape (the game culls back faces)
      expect(facingIn(f, k, o, [3, 4, 5]), `${k} ${axis}`).toBe(0);
    }
  });

  it('a cylinder is round, or has as many flat sides as asked for, the first corner to starboard', () => {
    const round = shapeNet('cylinder', addDefaults('cylinder'), [20, 0, 0]);
    expect([round.points.length, round.lines.some((l) => l.straight), round.plainLines]).toEqual([8, false, false]);
    const prism = shapeNet('cylinder', { ...addDefaults('cylinder'), sides: 6 }, [20, 0, 0]);
    expect([prism.points.length, prism.areas.length, prism.lines.every((l) => l.straight), prism.plainLines]).toEqual([12, 8, true, true]);
    const at = prism.points.map((p) => api.applyPoint(prism.frame, p.at));
    expect(Math.max(...at.map((p) => p[0]))).toBeCloseTo(20 + M, 9);
    expect(shapeNet('cone', { ...addDefaults('cone'), sides: 5 }, [0, 0, 0]).points).toHaveLength(6);
  });

  it('every round kind takes 3 to 64 flat sides, and is round without them', () => {
    for (const k of ['cylinder', 'cone', 'sphere', 'capsule', 'torus'] as const) {
      const net = (sides: number | null) => shapeNet(k, { ...addDefaults(k), sides }, [0, 0, 0]);
      expect([net(null).lines.every((l) => l.straight), net(null).plainLines], k).toEqual([false, false]);
      for (const sides of [3, 6, 64]) expect([net(sides).lines.every((l) => l.straight), net(sides).plainLines], `${k} ${sides}`).toEqual([true, true]);
      for (const sides of [2, 65]) expect(() => net(sides), `${k} ${sides}`).toThrow(/sides/);
      const flat = { ...addDefaults(k), sides: 6 };
      expect(facingIn(made(k, flat, [3, 4, 5]), k, flat, [3, 4, 5]), k).toBe(0);
    }
    // A box and a wedge have no such row, whatever the options say.
    expect(shapeNet('box', { ...addDefaults('box'), sides: 6 }, [0, 0, 0])).toEqual(shapeNet('box', addDefaults('box'), [0, 0, 0]));
  });

  it('addEdit is addBody with the net; a capsule shorter than its width is refused by core', () => {
    const e = addEdit('box', addDefaults('box'), [20, 0, 0]);
    expect(e.op).toBe('addBody');
    // Whether it is plain is always named: left out, the core makes a Hull part plain.
    expect(e.args[1]).toEqual({ type: 'Hull', flatColor: true });
    expect(addEdit('sphere', { ...addDefaults('sphere'), type: 'Mesh' }, [20, 0, 0]).args[1]).toEqual({ type: 'Mesh', flatColor: true });
    expect(addEdit('box', addDefaults('box', 'Hull', 'texture'), [20, 0, 0]).args[1]).toEqual({ type: 'Hull', flatColor: false });
    const d = api.applyEdits(api.newDesign('spacecraft', 'Add'), [addEdit('torus', addDefaults('torus'), [0, 0, 0])]).design;
    expect(api.partTypeName(d.parts[d.parts.length - 1]!.type)).toBe('Hull');
    expect(() => shapeNet('capsule', { ...addDefaults('capsule'), heightFt: 0.5 }, [0, 0, 0])).toThrow(/twice the radius/);
  });

  it('a Hull shape shows the default texture when that is picked, and none when it is plain', () => {
    for (const k of KINDS) for (const look of ['plain', 'texture'] as const) {
      const { design } = api.applyEdits(api.newDesign('spacecraft', 'Add'), [addEdit(k, addDefaults(k, 'Hull', look), [20, 0, 0])]);
      // A face's block names its slot in the second byte when the first has 0x02 set.
      const slots = new Set(api.facesOf(design, design.parts[0]!.id).map((f) => (f.attr[0]! & 0x02 ? f.attr[1] : null)));
      expect([...slots], `${k} ${look}`).toEqual([look === 'texture' ? 1 : null]);
    }
  });

  it("kitPlacement puts the piece's bottom center on the cursor", () => {
    const piece: api.KitPiece = { name: 'chair', partIds: [3], bounds: { min: [2, 2, 1], max: [4, 6, 3] } };
    expect(kitPlacement(piece, 'Chair 2', [0, 0, 0])).toEqual({ piece: 'chair', matrix: api.translation([-3, -4, -1]), group: 'Chair 2' });
    expect(kitPlacement(piece, 'chair', [10, 0, 5]).matrix).toEqual(api.translation([7, -4, 4]));
  });
});
