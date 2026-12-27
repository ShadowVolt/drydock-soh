// SPDX-License-Identifier: MIT
// Over the module: what a cut settles by itself where it would leave a wall too thin (rust/src/build/hull/boolean.rs), alike on both sides of
// the ship, and the note where a cut opens a side of the part it probably wasn't meant to (rust/src/build/hull/cut_opens.rs).
import * as api from '../../src/api/index';
import { describe, expect, it } from 'vitest';

type P = readonly [number, number, number];
type Faces = readonly api.Face[];
const MM = 1 / 304.8;
/** The least a wall may be thick: 0.01 ft. */
const LEAST = 0.01;

const part = (faces: Faces) => {
  const design = api.applyEdit(api.newDesign('spacecraft'), api.addPartOfType('Hull', { faces } as never)).design;
  return { design, id: design.parts[0]!.id };
};
/** A part of these faces cut: the faces left and the notes. */
const cut = (faces: Faces, cutter: Faces, mode: api.CutOptions['mode'] = 'subtract') => {
  const { design, id } = part(faces);
  const r = api.applyEdit(design, api.cutPart(id, { faces: cutter } as never, { mode }));
  return { faces: api.getPart(r.design, id)!.faces as Faces, notes: r.change.notes as readonly string[] };
};
const tris = (faces: Faces): P[][] => faces.flatMap((f) => f.tris.map((t) => t.map((v) => v.pos as P)));
const points = (faces: Faces): P[] => tris(faces).flat();
const key = (p: P): string => p.map((x) => (Math.round(x * 1e4) / 1e4 + 0).toFixed(4)).join();
/** Every edge has one triangle on either side. */
const closed = (faces: Faces): boolean => {
  const seen = new Map<string, number>();
  for (const t of tris(faces)) {
    const v = t.map(key);
    for (let k = 0; k < 3; k++) {
      const [a, b] = [v[k]!, v[(k + 1) % 3]!];
      if (a !== b) seen.set(a < b ? `${a} ${b}` : `${b} ${a}`, (seen.get(a < b ? `${a} ${b}` : `${b} ${a}`) ?? 0) + (a < b ? 1 : -1));
    }
  }
  return [...seen.values()].every((n) => n === 0);
};
const across = (faces: Faces): Faces => api.mirror(faces as never, 'x', 0) as Faces;
const minus = (a: P, b: P): P => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const times = (a: P, b: P): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
/** How far a point is from a triangle. */
const off = (p: P, t: readonly P[]): number => {
  const side = (a: P, b: P): number => {
    const d = minus(b, a), k = Math.max(0, Math.min(1, times(minus(p, a), d) / (times(d, d) || 1)));
    return Math.hypot(...minus(p, [a[0] + d[0] * k, a[1] + d[1] * k, a[2] + d[2] * k]));
  };
  const [a, b, c] = t as [P, P, P];
  const [u, v, w] = [minus(b, a), minus(c, a), minus(p, a)];
  const [uu, uv, vv, wu, wv] = [times(u, u), times(u, v), times(v, v), times(w, u), times(w, v)];
  const d = uu * vv - uv * uv, s = (vv * wu - uv * wv) / d, r = (uu * wv - uv * wu) / d;
  if (d > 0 && s >= 0 && r >= 0 && s + r <= 1) return Math.hypot(...minus(w, [u[0] * s + v[0] * r, u[1] * s + v[1] * r, u[2] * s + v[2] * r]));
  return Math.min(side(a, b), side(b, c), side(c, a));
};
/** The furthest a point of either is from the other's surface: the repair of a seam may merge points a little differently on the two sides. */
const apart = (a: Faces, b: Faces): number => {
  const [p, q] = [a, b].map((f) => new Map(points(f).map((x) => [key(x), x]))) as [Map<string, P>, Map<string, P>];
  const far = (x: Map<string, P>, y: Map<string, P>, on: P[][]) => [...x].filter(([k]) => !y.has(k)).map(([, u]) => Math.min(...on.map((t) => off(u, t))));
  return Math.max(0, ...far(p, q, tris(b)), ...far(q, p, tris(a)));
};
const moved = /moved the cutter by ([\d.]+) ft/;

describe('a cut that would leave a wall a few mm thick', () => {
  const block = api.box([-10, -10, 0], [10, 10, 5]) as Faces;

  it('keeps the wall and moves the cutter off it, by a few mm, and says so', () => {
    for (const mm of [0.3, 1, 2.5]) {
      const r = cut(block, api.box([-2, -3, mm * MM], [3, 4, 8]) as Faces);
      expect(closed(r.faces)).toBe(true);
      const floor = Math.min(...points(r.faces).map((p) => p[2]).filter((z) => z > 0));
      expect(floor).toBeGreaterThanOrEqual(LEAST);
      expect(floor).toBeLessThan(LEAST * 1.1);
      expect(Number(moved.exec(r.notes.join('\n'))![1]) / MM).toBeCloseTo((floor / MM) - mm, 0);
    }
  });

  it('makes the cutter a little smaller where both ends of it are at a wall', () => {
    const r = cut(block, api.box([-10 + MM, -3, 2], [10 - MM, 4, 8]) as Faces);
    expect(closed(r.faces)).toBe(true);
    const walls = points(r.faces).map((p) => 10 - Math.abs(p[0])).filter((d) => d > 0 && d < 1);
    expect(Math.min(...walls)).toBeGreaterThanOrEqual(LEAST);
    expect(r.notes.join('\n')).toMatch(moved);
  });

  it('is refused, with the place, where no small move leaves the wall thick enough', () => {
    const plate = api.box([-5 * MM, -10, 0], [5 * MM, 10, 5]) as Faces;
    expect(() => cut(plate, api.box([-4 * MM, -3, 2], [4 * MM, 4, 8]) as Faces)).toThrow(/would leave a (wall 0\.00\d+ ft thick|thin wall)/);
  });

  it('is refused still where the cutter only lies on the part', () => {
    const keel = api.extrude([[5, 0], [9, 4], [9, -4]], -3, 3, 'y') as Faces;
    expect(() => cut(block, keel)).toThrow(/only touch along a line/);
  });

  it('is left alone where the wall is thick enough, or the cutter goes through', () => {
    for (const z of [LEAST * 1.2, -1]) {
      const r = cut(block, api.box([-2, -3, z], [3, 4, 8]) as Faces);
      expect(r.notes.join('\n')).not.toContain('moved');
    }
  });
});

describe('a ring cut into a hull', () => {
  const OUT = [[0, 20], [18, 20], [45, 16], [60, 6], [60, -6], [45, -16], [18, -20], [0, -20]] as const;
  const sections = Array.from({ length: 21 }, (_, i) => {
    const k = 1 - 0.5 * (i / 20) ** 2;
    return { at: i * 12, profile: [...OUT, ...OUT.slice(1, 7).reverse().map(([x, z]) => [-x, z] as const)].map(([x, z]) => [z * k, x * k] as const).reverse() };
  });
  const hull = (api.symmetrizeFaces(api.sectionLoft({ axis: 'y', sections } as never) as never, { axis: 'x', at: 0, keep: 'positive' }) as { faces: Faces }).faces;
  /** The height of the hull's top at a place. */
  const top = (x: number, y: number): number => Math.max(...tris(hull).flatMap(([a, b, c]) => {
    const d = (b![0] - a![0]) * (c![1] - a![1]) - (c![0] - a![0]) * (b![1] - a![1]);
    const u = ((x - a![0]) * (c![1] - a![1]) - (c![0] - a![0]) * (y - a![1])) / d, v = ((b![0] - a![0]) * (y - a![1]) - (x - a![0]) * (b![1] - a![1])) / d;
    return Math.abs(d) > 1e-9 && u >= 0 && v >= 0 && u + v <= 1 ? [a![2] + u * (b![2] - a![2]) + v * (c![2] - a![2])] : [];
  }));

  it('is made where it stands, on both sides as mirror images', () => {
    let made = 0;
    const at = Array.from({ length: 24 }, (_, i) => [9 + (i * 7.3) % 28, 30 + (i * 31.7) % 170] as const);
    for (const [x, y] of at) {
      const ring = api.torus([x, y, top(x, y)], 3.2, 0.35, 48, 12) as Faces;
      const [star, port] = [ring, across(ring)].map((c) => {
        try {
          return cut(hull, c);
        } catch {
          return null;
        }
      });
      expect(star === null).toBe(port === null);
      if (!star || !port) continue;
      made++;
      expect(closed(star.faces) && closed(port.faces)).toBe(true);
      expect(apart(across(port.faces), star.faces)).toBeLessThan(LEAST);
      const by = moved.exec(star.notes.join('\n'));
      expect(moved.exec(port.notes.join('\n'))?.[1]).toBe(by?.[1]);
      if (by) expect(Number(by[1])).toBeLessThan(8);
    }
    expect(made).toBe(at.length);
  });
});

describe('the note where a cut opens another side of the part', () => {
  const opens = /also opens another side of part \d+, at \((-?[\d.]+), (-?[\d.]+), (-?[\d.]+)\)/;
  const said = (faces: Faces, cutter: Faces, mode: api.CutOptions['mode'] = 'subtract') => opens.exec(cut(faces, cutter, mode).notes.join('\n'))?.slice(1).map(Number) ?? null;
  /** A block 20 wide and 10 high along y, its corner at +x, -z trimmed off. */
  const trimmed = api.sectionLoft({ axis: 'y', sections: [0, 30].map((at) => ({ at, profile: [[-10, 0], [6, 0], [10, 4], [10, 10], [-10, 10]].map(([x, z]) => [z, x]).reverse() })) } as never) as Faces;
  const block = api.box([-10, 0, 0], [10, 30, 10]) as Faces;

  it('is given for a recess wider than a trimmed end, with the place, in either mode', () => {
    for (const mode of ['pocket', 'subtract'] as const) {
      const at = said(trimmed, api.box([-8, -2, 1], [9, 3, 9]) as Faces, mode)!;
      expect(at[0]! - at[2]!).toBeCloseTo(6, 0);
      expect(at[1]).toBeGreaterThan(0);
      expect(at[1]).toBeLessThanOrEqual(3);
      expect(said(block, api.box([-8, -2, 1], [9, 3, 9]) as Faces, mode)).toBeNull();
    }
  });

  it('is given for a round recess that pokes out at the side, and a floor that comes out at the back', () => {
    for (const z of [8, 3]) expect(said(block, api.cylinder([6, 15, z], 4.5, 13 - z, 32) as Faces)?.[0]).toBeCloseTo(10, 1);
    expect(said(block, api.sphere([0, 15, 6], 6.2, 32, 24) as Faces)?.[2]).toBeCloseTo(0, 1);
  });

  it('is not given for holes, notches, slots, windows in a shell, or cuts laid over an edge', () => {
    const open = cut(block, api.box([-9, 1, 1], [9, 29, 12]) as Faces).faces;
    const cases: [string, Faces, Faces, api.CutOptions['mode']][] = [
      ['a hole', block, api.box([-3, 10, -2], [3, 16, 12]) as Faces, 'subtract'],
      ['a round hole', block, api.cylinder([0, 15, -1], 3, 12, 32) as Faces, 'hole'],
      ['a tapered hole', block, api.cone([0, 15, -2], 5, 30, 32) as Faces, 'subtract'],
      ['a notch', block, api.box([4, 10, 6], [12, 16, 12]) as Faces, 'pocket'],
      ['a slot out at one end', block, api.box([-2, -1, 7], [2, 20, 12]) as Faces, 'subtract'],
      ['a channel', block, api.box([-2, -1, 7], [2, 31, 12]) as Faces, 'subtract'],
      ['a corner taken off', block, api.box([5, 20, 5], [12, 32, 12]) as Faces, 'subtract'],
      ['a round notch', block, api.cylinder([10, 15, -1], 3, 12, 32) as Faces, 'subtract'],
      ['a ball over an edge', block, api.sphere([10, 15, 10], 4, 24, 16) as Faces, 'subtract'],
      ['a ring over an edge', block, api.torus([10, 15, 8], 5, 0.5, 48, 12) as Faces, 'subtract'],
      ['a window in a shell', open, api.box([8, 10, 3], [12, 16, 7]) as Faces, 'subtract'],
      ['a port in a shell', open, api.sphere([10, 15, 5], 2, 24, 16) as Faces, 'subtract'],
      ['a recess', block, api.box([-6, 5, 6], [6, 25, 12]) as Faces, 'pocket'],
    ];
    const got: Record<string, unknown> = {};
    for (const [name, on, by, mode] of cases) {
      try {
        const at = said(on, by, mode);
        if (at) got[name] = at;
      } catch (e) {
        got[name] = (e as Error).message;
      }
    }
    expect(got).toEqual({});
  });
});
