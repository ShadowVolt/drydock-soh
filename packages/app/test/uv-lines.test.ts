// SPDX-License-Identifier: MIT
// Which lines the UV editor draws (UI follow-up Task 5): one for each place in UV, island edges apart from inner ones,
// copies as one stack, and how closely they lie together on screen.
import type * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import type { ShownFace, UvView } from '../src/renderer/surface/uv-pick';
import { CROWD_FULL_PX, CROWD_NONE_PX, Crowding, crowdShare, linesOf } from '../src/renderer/surface/uv-lines';

type Uv = [number, number];
const face = (i: number, uvs: Uv[], outline: [number, number][] = [[0, 1], [1, 2], [2, 0]], part = 1): ShownFace => ({ part, face: i, slot: 2, effect: 0, uvs, pos: uvs.map((): api.Vec3 => [0, 0, 0]), outline });
const view = (faces: ShownFace[]): UvView => ({ layer: 'base', faces, sel: [] });
/** A square at (u, v), `w` wide and `h` tall, as two loose triangles sharing the diagonal. */
const quad = (u: number, v: number, w: number, h: number): Uv[][] => [[[u, v], [u + w, v], [u + w, v + h]], [[u + w, v + h], [u, v + h], [u, v]]];

describe('the UV editor\'s lines', () => {
  it('edges equal in UV to 1e-5, either way round, are one line', () => {
    const t: Uv[] = [[0.1, 0.1], [0.4, 0.1], [0.4, 0.5]];
    const near = t.map(([u, v]): Uv => [u + 9e-6, v - 9e-6]).reverse();
    const far = t.map(([u, v]): Uv => [u + 3e-5, v]);
    const at = (n: number) => linesOf(view([t, near, far].slice(0, n).map((x, i) => face(i, x))), Int32Array.from([0, 1, 2]), 1);
    expect(at(1).strong).toHaveLength(3);
    const two = at(2);
    expect(two.strong).toHaveLength(3);
    // Each face still knows its lines and its corners' places.
    expect([...two.faceLine.slice(0, 3)].sort()).toEqual([...two.faceLine.slice(3, 6)].sort());
    expect(two.spots).toHaveLength(6);
    expect(at(3).strong).toHaveLength(6);
  });

  it('the edge between two triangles of one island with a side each is inner; a rim, a fold and an edge between islands are island edges', () => {
    const [a, b] = quad(0.1, 0.1, 0.3, 0.3);
    const flat = linesOf(view([face(0, a!), face(1, b!)]), Int32Array.from([0, 0]), 1);
    expect(flat.strong).toHaveLength(5);
    expect([...flat.strong].filter((x) => x === 0)).toHaveLength(1);
    // The inner one is the diagonal.
    const i = flat.strong.indexOf(0);
    const e = [...flat.ends.slice(i * 4, i * 4 + 4)].map((x) => +x.toFixed(3));
    expect([e.slice(0, 2), e.slice(2)].sort()).toEqual([[0.1, 0.1], [0.4, 0.4]]);
    // Folded back over itself, both triangles lie on one side of the edge they share.
    expect([...linesOf(view([face(0, a!), face(1, a!)]), Int32Array.from([0, 0]), 1).strong]).toEqual([1, 1, 1]);
    // Two islands that only touch.
    expect([...linesOf(view([face(0, a!), face(1, b!)]), Int32Array.from([0, 1]), 1).strong]).toEqual([1, 1, 1, 1, 1]);
    // Before the islands are known, a part stands in for them.
    expect([...linesOf(view([face(0, a!), face(1, b!)]), Int32Array.from([-1, -1]), 1).strong].filter((x) => x === 0)).toHaveLength(1);
    // A polygon of loose triangles: a fan of four round a middle has four inner edges.
    const m: Uv = [0.5, 0.5], rim: Uv[] = [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]];
    const fan = linesOf(view(rim.map((p, k) => face(k, [m, p, rim[(k + 1) % 4]!]))), new Int32Array(4), 1);
    expect([...fan.strong].filter((x) => x === 0)).toHaveLength(4);
  });

  it('islands with the same rim are one stack, however they are cut into triangles; a face with no line stacks alone', () => {
    const [a, b] = quad(0.1, 0.1, 0.3, 0.3);
    // The same square cut along its other diagonal.
    const other: Uv[][] = [[[0.1, 0.1], [0.4, 0.1], [0.1, 0.4]], [[0.4, 0.1], [0.4, 0.4], [0.1, 0.4]]];
    const dot: Uv[] = [[0.2, 0.2], [0.2, 0.2], [0.2, 0.2]];
    const l = linesOf(view([a!, b!, ...other, quad(0.5, 0.5, 0.1, 0.1)[0]!, dot, dot].map((x, i) => face(i, x))), Int32Array.from([0, 0, 1, 1, 2, 3, -1]), 1);
    const s = [...l.stack];
    expect(new Set(s.slice(0, 4)).size).toBe(1);
    expect(new Set([s[0], s[4], s[5], s[6]]).size).toBe(4);
    expect([...l.faceLine.slice(l.faceStart[5], l.faceStart[7])]).toEqual([-1, -1, -1, -1, -1, -1]);
  });

  it('crowding: nothing under about 6 px, all from about 18, at the image\'s own proportions', () => {
    expect([CROWD_NONE_PX, CROWD_FULL_PX]).toEqual([6, 18]);
    expect([0, 6, 18, 100].map(crowdShare)).toEqual([0, 0, 1, 1]);
    expect(crowdShare(12)).toBeCloseTo(0.5, 9);
    // Lines across a strip, 1/64 of the image apart: at 640 px an image height they are 10 px apart, at 64, 1.
    const rungs = (aspect: number) => Array.from({ length: 40 }, (_, k) => face(k, [[0, 0.2 + k / 64], [1 / aspect, 0.2 + k / 64], [1 / aspect, 0.2 + k / 64]], [[0, 1]]));
    for (const aspect of [1, 1 / 8, 4]) {
      const c = new Crowding(linesOf(view(rungs(aspect)), new Int32Array(40), aspect));
      for (const px of [64, 640, 1500]) {
        const mid = c.lines(px)[20]! * px;
        expect(mid, `aspect ${aspect}, ${px} px`).toBeGreaterThan((px / 64) * 0.6);
        expect(mid, `aspect ${aspect}, ${px} px`).toBeLessThan((px / 64) * 1.6);
      }
    }
    // An edge of a sliver crowds whatever else is round it: its triangle is 2 px tall.
    const sliver = new Crowding(linesOf(view([face(0, [[0.1, 0.5], [0.9, 0.5], [0.5, 0.502]])]), new Int32Array(1), 1));
    expect(sliver.lines(1000)[0]! * 1000).toBeLessThan(2.1);
  });

  it('lines of different lengths along one row look like one line, and crowd like one', () => {
    const along = (v: number, n: number) => Array.from({ length: n }, (_, k): ShownFace => face(k, [[0, v], [0.5 + k / 100, v], [0.5, v]], [[0, 1]]));
    const at = (faces: ShownFace[]) => new Crowding(linesOf(view(faces), new Int32Array(faces.length), 1)).lines(700)[0]! * 700;
    expect(at(along(0.5, 30))).toBeGreaterThan(0.8 * at(along(0.5, 1)));
    // Thirty rows a hair apart are still a crowd.
    expect(at(Array.from({ length: 30 }, (_, k) => along(0.5 + k / 700, 1)[0]!))).toBeLessThan(CROWD_NONE_PX);
  });

  it('two lines over one another crowd as one, whichever way each runs', () => {
    const by = (ends: number[]): number => {
      const n = ends.length / 4;
      const l = { ends: Float32Array.from(ends), strong: new Uint8Array(n).fill(1), height: new Float32Array(n).fill(1), faceStart: new Int32Array(1), faceLine: new Int32Array(0), edgeStrong: new Uint8Array(0), cornerStart: new Int32Array(1), cornerSpot: new Int32Array(0), spots: Float32Array.from([0, 0.5, 1, 0.5]), stack: new Int32Array(0), aspect: 1 };
      return new Crowding(l).lines(700)[0]! * 700;
    };
    const one = by([0, 0.5, 1, 0.5]);
    expect(by([0, 0.5, 1, 0.5, 0, 0.5, 1, 0.5])).toBeCloseTo(one, 6);
    expect(by([0, 0.5, 1, 0.5, 1, 0.5, 0, 0.5])).toBeCloseTo(one, 6);
    // A vertical line and a slanted one, each with its twin the other way.
    const up = by([0.5, 0, 0.5, 1]);
    expect(by([0.5, 0, 0.5, 1, 0.5, 1, 0.5, 0])).toBeCloseTo(up, 6);
    const slant = by([0, 0, 1, 0.7]);
    expect(by([0, 0, 1, 0.7, 1, 0.7, 0, 0])).toBeCloseTo(slant, 6);
  });

  it('spots count only those marked, and UVs that run far or are no numbers break nothing', () => {
    const l = linesOf(view([face(0, [[0, 0], [5000, 0], [5000, 3000]]), face(1, [[NaN, 0], [1, 0], [1, Infinity]])]), Int32Array.from([0, 1]), 1 / 8);
    expect(l.strong.length).toBe(3);
    const c = new Crowding(l);
    expect([...c.lines(65536)].every((x) => x > 0)).toBe(true);
    const on = new Uint8Array(l.spots.length / 2);
    on[0] = 1;
    expect(c.spots(700, on)[0]! * 700).toBeGreaterThan(CROWD_FULL_PX);
    expect(c.spots(700, on)[1]).toBe(0);
  });
});
