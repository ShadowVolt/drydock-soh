// SPDX-License-Identifier: MIT
// The plan arrangement (rust/src/arrangement.rs): exact cases, the shape rules every result keeps, and a slow reference
// written here (each input outline's winding at sample points) on 2,000 seeded random cases.
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import { planArrangement, type PlanCell, type PlanOutline } from '../src/index';
import { area2, cellArea2, checkShape, dist2, edgesOf, inCell, outline, randomCase, rect, rectUnionArea2, referenceCover, rng, tiles, type Kind } from './plan-cases';

// ---- Tests ----------------------------------------------------------------------------------------------------------

const cells = (cs: readonly PlanCell[]): [number[], number[][]][] => cs.map((c) => [[...c.cover], c.loops.map((l) => [...l])]);

describe('plan arrangement: exact cases', () => {
  it('an L made of two rectangles gives two faces, and one region when both have the same id', () => {
    const two = planArrangement([rect(1, 0, 0, 2000, 1000), rect(2, 0, 1000, 1000, 2000)]);
    expect(cells(two.faces)).toEqual([
      [[1], [[0, 0, 2000, 0, 2000, 1000, 1000, 1000, 0, 1000]]],
      [[2], [[0, 1000, 1000, 1000, 1000, 2000, 0, 2000]]],
    ]);
    expect(cells(two.regions)).toEqual(cells(two.faces));
    const one = planArrangement([rect(1, 0, 0, 2000, 1000), rect(1, 0, 1000, 1000, 2000)]);
    expect(one.faces.length).toBe(2);
    // One region: the L, with the corner where the joined wall ended kept (neighbors share corners exactly).
    expect(cells(one.regions)).toEqual([[[1], [[0, 0, 2000, 0, 2000, 1000, 1000, 1000, 1000, 2000, 0, 2000, 0, 1000]]]]);
    checkShape(two, 'L two');
    checkShape(one, 'L one');
  });

  it('two rooms sharing a wall give no sliver: two faces meeting along the wall', () => {
    for (const [a, b] of [[rect(1, 0, 0, 1000, 1000), rect(2, 1000, 0, 2000, 1000)], [rect(1, 0, 0, 1000, 1000), rect(2, 1000, 250, 1700, 750)]]) {
      const r = planArrangement([a!, b!]);
      expect(r.faces.map((c) => [...c.cover])).toEqual([[1], [2]]);
      expect(r.faces.every((c) => c.loops.length === 1)).toBe(true);
      expect(r.faces.reduce((s, c) => s + cellArea2(c), 0)).toBe(area2(a!.corners) + area2(b!.corners));
      checkShape(r, 'shared wall');
    }
    // A wall drawn twice a step apart gives a face one step wide, kept: it is in the input.
    const r = planArrangement([rect(1, 0, 0, 1000, 1000), rect(2, 1001, 0, 2000, 1000)]);
    expect(r.faces.length).toBe(2);
  });

  it('a square inside a square gives a hole', () => {
    const r = planArrangement([rect(1, 0, 0, 4000, 4000), rect(2, 1000, 1000, 2000, 2000)]);
    expect(cells(r.faces)).toEqual([
      [[1], [[0, 0, 4000, 0, 4000, 4000, 0, 4000], [1000, 1000, 1000, 2000, 2000, 2000, 2000, 1000]]],
      [[1, 2], [[1000, 1000, 2000, 1000, 2000, 2000, 1000, 2000]]],
    ]);
    // With one id the two faces have the same cover: one region, the whole square.
    const one = planArrangement([rect(1, 0, 0, 4000, 4000), rect(1, 1000, 1000, 2000, 2000)]);
    expect(cells(one.regions)).toEqual([[[1], [[0, 0, 4000, 0, 4000, 4000, 0, 4000]]]]);
    checkShape(r, 'hole');
    checkShape(one, 'hole, one id');
  });

  it('touching only at a corner gives two separate regions, even with one id', () => {
    const r = planArrangement([rect(1, 0, 0, 1000, 1000), rect(1, 1000, 1000, 2000, 2000)]);
    expect(cells(r.regions)).toEqual([
      [[1], [[0, 0, 1000, 0, 1000, 1000, 0, 1000]]],
      [[1], [[1000, 1000, 2000, 1000, 2000, 2000, 1000, 2000]]],
    ]);
    checkShape(r, 'corner');
  });

  it('a hole touching the outline at one corner is cut off there into its own loop', () => {
    // A triangle inside a square, one corner on the square's side: the face around it has the square and the
    // triangle as two simple loops meeting at that corner.
    const r = planArrangement([rect(1, 0, 0, 1000, 1000), outline(2, 500, 0, 700, 400, 300, 400)]);
    const outer = r.faces.find((c) => c.cover.length === 1 && c.cover[0] === 1)!;
    expect(outer.loops.map((l) => [...l])).toEqual([[0, 0, 500, 0, 1000, 0, 1000, 1000, 0, 1000], [300, 400, 700, 400, 500, 0]]);
    checkShape(r, 'touching hole');
  });

  it('crossings are rounded half up to the grid, and the faces stay whole', () => {
    // x + y = 1000 crosses y = 300 + 33x/1000 at (677.6..., 322.3...): rounded to (678, 322).
    const r = planArrangement([outline(3, 0, 0, 1000, 0, 0, 1000), outline(4, 0, 300, 1000, 333, 0, 700)]);
    expect(r.faces.some((c) => c.loops[0]!.join(',').includes('678,322'))).toBe(true);
    checkShape(r, 'rounded crossing');
    // A crossing at exactly half a step rounds up: (0,0)-(3,1) and (0,1)-(3,0) cross at (1.5, 0.5) -> (2, 1).
    const h = planArrangement([outline(1, 0, 0, 3, 1, 3, 3, 0, 3), outline(2, 0, 1, 3, 0, 3, -3, 0, -3)]);
    expect(h.faces.flatMap((c) => c.loops.map((l) => l.join(','))).join(' ')).toContain('2,1');
    checkShape(h, 'half step');
  });

  it("a grid cell holds its lower and left sides only, so an edge past a corner cell's top right isn't bent", () => {
    // x + y = 3 passes the top right corner (1.5, 1.5) of the cell of the corner (1, 1): it doesn't meet that cell.
    const r = planArrangement([outline(1, 1, 1, -5, 1, 1, -5), outline(2, 0, 3, 3, 0, 10, 10)]);
    const b = r.faces.find((c) => c.cover[0] === 2)!;
    expect([...b.loops[0]!]).toEqual([0, 3, 3, 0, 10, 10]);
    checkShape(r, 'cell sides');
  });

  it('a steep edge past a hot corner on an index column boundary is bent through it', () => {
    // A corner at (X, 0); an edge from (X-1, -8000) to (X+1, 16000) crosses y = 0 at x = X - 1/3, inside the corner's cell
    // (x from X - 1/2 up to X + 1/2) but left of the column line through X when X is a multiple of the index's cell size.
    // The edge is at y = 4000 on that line, in another index row than the corner. 400 small far triangles make the index
    // cells about 2,000 steps wide, and X runs over multiples of 64, so some X is a column line. An index that reaches one
    // step too little to the left of a column never looks that cell up: the edge goes past the corner unbent and
    // crosses the corner's own edges.
    const far: PlanOutline[] = [];
    for (let i = 0; i < 400; i++) {
      const fx = 30000 + (i % 20) * 1000;
      const fy = -9000 + Math.floor(i / 20) * 1000;
      far.push(outline(10 + i, fx, fy, fx + 3, fy, fx, fy + 3));
    }
    for (let m = 1; m <= 256; m++) {
      const X = 64 * m;
      const r = planArrangement([
        outline(1, X, 0, X - 300, 100, X - 300, -100),
        outline(2, X - 1, -8000, X + 1, 16000, X + 3000, 1000),
        ...far,
      ]);
      checkShape(r, `steep edge, X = ${X}`);
      // The edge was bent through the corner: it is a corner of the face of the outline 2.
      expect(r.faces.some((c) => c.cover.includes(2) && c.loops.some((l) => l.join(',').includes(`${X},0`)))).toBe(true);
    }
  });

  it('a sliver under a grid step is folded away', () => {
    // A triangle whose third corner is a fraction of a step off the line of the other two has no face.
    const r = planArrangement([outline(1, 0, 0, 3001, 2, 1500, 1)]);
    expect(r.faces).toEqual([]);
    // Next to a room, it changes nothing there.
    const s = planArrangement([rect(2, 0, -1000, 3001, 0), outline(1, 0, 0, 3001, 2, 1500, 1)]);
    checkShape(s, 'sliver by a room');
    expect(s.faces.every((c) => c.cover.length >= 1)).toBe(true);
    // Across a room, the folded sliver leaves no edge behind: the room stays one face, not two.
    const across = planArrangement([rect(2, 100, -1000, 2900, 1000), outline(1, 0, 0, 3001, 2, 1500, 1)]);
    expect(across.faces.map((c) => [...c.cover])).toEqual([[2]]);
    checkShape(across, 'sliver across a room');
  });

  it('ids repeat, either winding works, and empty or degenerate outlines cover nothing', () => {
    const cw = planArrangement([outline(7, 0, 0, 0, 1000, 1000, 1000, 1000, 0)]);
    expect(cells(cw.faces)).toEqual([[[7], [[0, 0, 1000, 0, 1000, 1000, 0, 1000]]]]);
    expect(planArrangement([]).faces).toEqual([]);
    expect(planArrangement([outline(1), outline(2, 5, 5, 5, 5), outline(3, 0, 0, 10, 0, 20, 0)]).faces).toEqual([]);
    // A closing corner repeated at the end is the same outline.
    expect(cells(planArrangement([outline(7, 0, 0, 1000, 0, 1000, 1000, 0, 1000, 0, 0)]).faces)).toEqual(cells(cw.faces));
    const big = 0xffff_fffe;
    expect([...planArrangement([rect(big, 0, 0, 10, 10)]).faces[0]!.cover]).toEqual([big]);
  });

  it('refuses bad input', () => {
    expect(() => planArrangement([{ id: 1.5, corners: new Int32Array(6) }])).toThrow(/id 1.5/);
    expect(() => planArrangement([{ id: 1, corners: new Int32Array(5) }])).toThrow(/odd number/);
    expect(() => planArrangement([outline(1, 0, 0, 2 ** 30 + 1, 0, 0, 5)])).toThrow(/beyond 2\^30/);
  });

  it('takes the largest coordinates', () => {
    const L = 2 ** 30;
    const r = planArrangement([outline(1, -L, -L, L, -L, L, L, -L, L), outline(2, -L, L, L, -L, L, L - 1)]);
    checkShape(r, 'largest');
    expect(r.faces.length).toBeGreaterThan(1);
  });
});

describe('plan arrangement: 2,000 seeded random cases against a slow reference', () => {
  it('every case keeps the shape rules, matches the reference away from edges, and rectangles tile exactly', () => {
    let samples = 0;
    const byKind = new Map<Kind, number>();
    for (let seed = 1; seed <= 2000; seed++) {
      const { kind, polys } = randomCase(seed);
      byKind.set(kind, (byKind.get(kind) ?? 0) + 1);
      const name = `seed ${seed} (${kind})`;
      const res = planArrangement(polys);
      checkShape(res, name);
      tiles(res);
      // Rectangles' corners and crossings are all on the grid: the faces tile the union exactly.
      if (kind === 'rects' || kind === 'shared' || kind === 'nested') {
        expect(res.faces.reduce((s, c) => s + cellArea2(c), 0), `${name}: the faces tile the union`).toBe(rectUnionArea2(polys));
      }
      // Sample points: at least two grid steps from every input edge (snapping moves an edge by under one), each
      // inside exactly the faces and regions its reference cover says: one, with that cover, or none when uncovered.
      const segs = polys.flatMap((p) => edgesOf(p.corners));
      const r = rng(seed * 7919);
      let xs = Infinity, xe = -Infinity, ys = Infinity, ye = -Infinity;
      for (const p of polys) for (let i = 0; i < p.corners.length; i += 2) {
        xs = Math.min(xs, p.corners[i]!); xe = Math.max(xe, p.corners[i]!);
        ys = Math.min(ys, p.corners[i + 1]!); ye = Math.max(ye, p.corners[i + 1]!);
      }
      for (let k = 0; k < 60; k++) {
        const px = Math.floor(xs - 5 + r() * (xe - xs + 10)) + 0.5;
        const py = Math.floor(ys - 5 + r() * (ye - ys + 10)) + 0.5;
        if (segs.some((s) => dist2(px, py, s) < 4)) continue;
        samples++;
        const want = referenceCover(polys, px, py);
        for (const [what, list] of [['faces', res.faces], ['regions', res.regions]] as const) {
          const hit = list.filter((c) => inCell(c, px, py));
          expect(hit.length, `${name}: ${px},${py} is in ${want.length ? 'one' : 'no'} of the ${what}`).toBe(want.length ? 1 : 0);
          if (want.length) expect([...hit[0]!.cover], `${name}: the cover at ${px},${py}`).toEqual(want);
        }
      }
    }
    expect(samples).toBeGreaterThan(50_000);
    expect([...byKind.values()].every((n) => n > 300)).toBe(true);
  });
});

describe('plan arrangement: pinned output', () => {
  it('a fixed seeded set gives the same bytes', () => {
    const h = createHash('sha256');
    for (let seed = 10_001; seed <= 10_200; seed++) {
      const res = planArrangement(randomCase(seed).polys);
      for (const list of [res.faces, res.regions]) {
        h.update(Int32Array.of(list.length));
        for (const c of list) {
          h.update(Int32Array.of(c.cover.length));
          h.update(c.cover);
          h.update(Int32Array.of(c.loops.length));
          for (const l of c.loops) {
            h.update(Int32Array.of(l.length));
            h.update(l);
          }
        }
      }
    }
    expect(h.digest('hex')).toBe('37bddbbf32a37313c6b6e76493e9686c942ec340be6b53db5147eecd85652be7');
  });
});
