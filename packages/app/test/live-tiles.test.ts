// SPDX-License-Identifier: MIT
// The default tiles in a drag: what the page draws is what core's edit leaves (rust/src/build/tiles_kept.rs).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { LiveTiles } from '../src/renderer/view/live-tiles';

const TILE = 2 / 0.3048;

/** A wall of `w` by `h` at y = 0, two triangles, laid at the default's size from its left and lower corner. */
function wall(w: number, h: number, x = 0): { position: Float32Array; uv: Float32Array } {
  const at = [[0, 0], [0, h], [w, h], [w, h], [w, 0], [0, 0]];
  return { position: Float32Array.from(at.flatMap(([a, b]) => [x + a!, 0, b!])), uv: Float32Array.from(at.flatMap(([a, b]) => [(x + a!) / TILE, b! / TILE])) };
}
const near = (a: Float32Array, b: readonly number[]): void => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 4));

describe('live tiles', () => {
  it('a scale gives more tiles, and a move, a turn and a mirror leave each corner its own', () => {
    const { position, uv } = wall(10, 8);
    const t = new LiveTiles(position, uv, Int32Array.of(0, 0), new Set([0]));
    const out = uv.slice();
    t.scaled([2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], out);
    near(out, Array.from(wall(20, 8).uv));
    for (const m of [[0, -1, 0, 3, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]]) {
      t.scaled(m as unknown as api.Mat4, out);
      near(out, Array.from(uv));
    }
  });

  it('a side pulled leaves the texture in its place, across two faces of one wall too', () => {
    const [a, b] = [wall(10, 8), wall(5, 8, 10)];
    const position = Float32Array.from([...a.position, ...b.position]);
    const uv = Float32Array.from([...a.uv, ...b.uv]);
    const t = new LiveTiles(position, uv, Int32Array.of(0, 0, 1, 1), new Set([0, 1]));
    const out = uv.slice();
    const to = position.map((x, i) => (i % 3 === 0 && x === 15 ? 22 : x));
    t.moved(to, out);
    near(out, Array.from(uv, (x, i) => (i % 2 === 0 && Math.abs(x - 15 / TILE) < 1e-5 ? 22 / TILE : x)));
    // All of it moved: it takes its texture along.
    t.moved(position.map((x) => x + 4), out);
    near(out, Array.from(uv));
  });

  it('a face the rule is not for stretches', () => {
    const { position, uv } = wall(10, 8);
    const out = uv.slice();
    new LiveTiles(position, uv, Int32Array.of(0, 0), new Set()).scaled([2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], out);
    near(out, Array.from(uv));
  });

  it('draws what the edit leaves', () => {
    const box = api.applyEdits(api.newDesign('spacecraft'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [10, 20, 8]) }, {})]).design;
    // As the app's shapes are laid: by the default's size, on each face from its own left and lower corner.
    const made = api.applyEdits(box, [api.addPartOfType('Hull', { faces: { shapes: [{ shape: 'box', args: [[30, 0, 0], [40, 20, 8]] }] } as never })]).design;
    const id = made.parts.at(-1)!.id;
    const corners = (d: api.Design): { position: Float32Array; uv: Float32Array; face: Int32Array } => {
      const l = api.facesOf(d, id)!;
      const c = l.flatMap((f) => f.tris.flat());
      return { position: Float32Array.from(c.flatMap((x) => [...x.pos])), uv: Float32Array.from(c.flatMap((x) => [...x.uv])), face: Int32Array.from(l.flatMap((f, i) => f.tris.map(() => i))) };
    };
    const tiles = (scaled: boolean): Set<number> => new Set(api.tiledFaces(made, api.EMPTY_COMPANION, [id], scaled)[0]!.faces);
    const was = corners(made);
    const out = was.uv.slice();
    const m: api.Mat4 = [1.6, 0, 0, 5, 0, 3, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    new LiveTiles(was.position, was.uv, was.face, tiles(true)).scaled(m, out);
    near(out, Array.from(corners(api.applyEdits(made, [api.transformParts([id], m)]).design).uv));
    const by: api.Mat4 = [1, 0, 0, 7, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    const points = [[40, 0, 0], [40, 20, 0], [40, 0, 8], [40, 20, 8]] as api.Vec3[];
    const after = corners(api.applyEdits(made, [api.moveElements(id, { points }, by)]).design);
    new LiveTiles(was.position, was.uv, was.face, tiles(false)).moved(was.position.map((x, i) => (i % 3 === 0 && x === 40 ? 47 : x)), out);
    near(out, Array.from(after.uv));
  });
});
