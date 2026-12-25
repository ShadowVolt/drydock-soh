// SPDX-License-Identifier: MIT
// The UV editor's picks (Surface B Task 4): the game's corner pick (every corner within 4 px each way, a square:
// OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:33, 786-791), L's island, and the box.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { CornerGrid, cornerKey, cornersAt, cornersInBox, edgeAt, faceAt, facesUnder, islandAt, islandIndex, pickWith, UV_PICK_PX, uvViewOf, type UvScreen, type UvView } from '../src/renderer/surface/uv-pick';
import { rigDesign } from './helpers/uv-rig';

/** 100 px a UV unit, UV (0, 0) at px (0, 100): v up. */
const SCREEN: UvScreen = { toUv: (p) => [p[0] / 100, (100 - p[1]) / 100], toPx: (uv) => [uv[0] * 100, 100 - uv[1] * 100], uvPerPx: [0.01, 0.01] };

/** Two quads side by side in UV, face 0 at u 0.1 to 0.3, face 1 at u 0.3 to 0.5 (sharing an edge), v 0.1 to 0.3. */
function twoQuads(): UvView {
  const quad = (u0: number, x0: number): UvView['faces'][number] => {
    const p = (x: number, y: number): api.Vec3 => [x0 + x, y, 0];
    const uv = (x: number, y: number): [number, number] => [u0 + x * 0.2, 0.1 + y * 0.2];
    // Triangles (0,0)(1,0)(1,1) and (0,0)(1,1)(0,1): the diagonal shared.
    const c = [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]] as const;
    return { part: 1, face: x0, slot: 2, effect: 0, uvs: c.map(([x, y]) => uv(x, y)), pos: c.map(([x, y]) => p(x, y)), outline: [[0, 1], [1, 2], [4, 5], [5, 3]] };
  };
  return { layer: 'base', faces: [quad(0.1, 0), quad(0.3, 1)], sel: [{ part: 1, faces: [0, 1] }] };
}

describe('the UV editor picks', () => {
  it('a click picks every corner at one UV spot', () => {
    const v = twoQuads();
    const g = new CornerGrid(v);
    // UV (0.3, 0.1): face 0's corner 1 and face 1's corners 0 and 3 (its two triangles), px (30, 90).
    expect(cornersAt(g, SCREEN, [30, 90]).sort()).toEqual([cornerKey(0, 1), cornerKey(1, 0), cornerKey(1, 3)].sort());
    // Within the game's 4 px each way, a square: (34, 94) still picks them; 5 px off picks nothing.
    expect(UV_PICK_PX).toBe(4);
    expect(cornersAt(g, SCREEN, [34, 94])).toHaveLength(3);
    expect(cornersAt(g, SCREEN, [35, 90])).toEqual([]);
    expect(cornersAt(g, SCREEN, [30, 85])).toEqual([]);
    // An edge picks its two ends, at every corner there: face 1's corner at (0.3, 0.1) shares the spot (sticky, review I3).
    expect(edgeAt(v, SCREEN, [20, 91]).sort()).toEqual([cornerKey(0, 0), cornerKey(0, 1), cornerKey(0, 3), cornerKey(1, 0), cornerKey(1, 3)].sort());
  });

  it('an edge picks every corner at its two spots, the neighbor face\'s too, so moving it keeps the island whole (review I3)', () => {
    const v = twoQuads();
    // The edge the two quads share, u 0.3 from v 0.1 to 0.3: face 0's right side and face 1's left side, one place in UV.
    const got = edgeAt(v, SCREEN, [31, 80]).sort();
    expect(got).toEqual([cornerKey(0, 1), cornerKey(0, 2), cornerKey(0, 4), cornerKey(1, 0), cornerKey(1, 3), cornerKey(1, 5)].sort());
    // A neighbor whose corners there sit apart in UV (a seam) isn't taken.
    const apart: UvView = { ...v, faces: [v.faces[0]!, { ...v.faces[1]!, uvs: v.faces[1]!.uvs.map(([u, w]): [number, number] => [u + 0.1, w]) }] };
    expect(edgeAt(apart, SCREEN, [31, 80]).every((k) => k.startsWith('0:'))).toBe(true);
  });

  it('on an image 1:8 the click reaches 4 px each way on screen, not in UV', () => {
    const v = twoQuads();
    const g = new CornerGrid(v);
    // 50 px a UV unit across, 400 up: the corner at UV (0.3, 0.1) shows at px (15, 360).
    const tall: UvScreen = { toUv: (p) => [p[0] / 50, (400 - p[1]) / 400], toPx: (uv) => [uv[0] * 50, 400 - uv[1] * 400], uvPerPx: [1 / 50, 1 / 400] };
    const there = [cornerKey(0, 1), cornerKey(1, 0), cornerKey(1, 3)].sort();
    for (const px of [[15, 360], [19, 360], [11, 360], [15, 364], [15, 356]] as const) expect(cornersAt(g, tall, px).sort(), px.join()).toEqual(there);
    for (const px of [[15, 365], [15, 355], [20, 360]] as const) expect(cornersAt(g, tall, px), px.join()).toEqual([]);
  });

  it('facesUnder gives every face stacked at a place, the one a click takes last', () => {
    const v = twoQuads();
    const three: UvView = { ...v, faces: [v.faces[0]!, v.faces[1]!, { ...v.faces[0]!, face: 7 }] };
    expect(facesUnder(three, [0.15, 0.12])).toEqual([0, 2]);
    expect(faceAt(three, new CornerGrid(three), SCREEN, SCREEN.toPx([0.15, 0.12]))).toBe(2);
    expect(facesUnder(three, [0.8, 0.8])).toEqual([]);
    const isl = (faces: number[]): api.Island => ({ id: 'x', part: 1, layer: 'base', faces, bounds: [0, 0, 1, 1], areaUv: 0, areaFt2: 0, pxPerFt: null, stretch: 0, maxStretch: 0, pinned: false });
    expect([...islandIndex(three, [isl([1]), isl([0])])]).toEqual([1, 0, -1]);
  });

  it('a face mapped to one texel lies only at that texel: it takes no click meant for another face', () => {
    const v = twoQuads();
    const flat = (uvs: [number, number][]): UvView['faces'][number] => ({ ...v.faces[0]!, face: 9, uvs, pos: v.faces[0]!.pos.slice(0, 3), outline: [[0, 1], [1, 2], [2, 0]] });
    const with9 = (uvs: [number, number][]): UvView => ({ ...v, faces: [...v.faces, flat(uvs)] });
    const dot = with9([[0.7, 0.7], [0.7, 0.7], [0.7, 0.7]]);
    expect(facesUnder(dot, [0.15, 0.12])).toEqual([0]);
    expect(faceAt(dot, new CornerGrid(dot), SCREEN, SCREEN.toPx([0.15, 0.12]))).toBe(0);
    expect(facesUnder(dot, [0.7, 0.7])).toEqual([2]);
    // One drawn out to a line: on it, not past its ends.
    const line = with9([[0.5, 0.75], [0.75, 0.75], [0.625, 0.75]]);
    expect([facesUnder(line, [0.7, 0.75]), facesUnder(line, [0.875, 0.75])]).toEqual([[2], []]);
  });

  it('L picks the island under the pointer', () => {
    // Three quads: faces 0 and 1 one island (they share an edge in UV), face 2 apart.
    const v = twoQuads();
    const third = { ...v.faces[0]!, face: 2, uvs: v.faces[0]!.uvs.map(([u, w]): [number, number] => [u, w + 0.5]) };
    const view: UvView = { ...v, faces: [...v.faces, third] };
    const isl = (id: string, faces: number[]): api.Island => ({ id, part: 1, layer: 'base', faces, bounds: [0, 0, 1, 1], areaUv: 0, areaFt2: 0, pxPerFt: null, stretch: 0, maxStretch: 0, pinned: false });
    const islands = [isl('1/-/0/b', [0, 1]), isl('1/-/2/b', [2])];
    const g = new CornerGrid(view);
    // Inside face 1's first triangle: u 0.45, v 0.12.
    const got = islandAt(view, g, islands, SCREEN, SCREEN.toPx([0.45, 0.12]));
    expect(got.sort()).toEqual([0, 1].flatMap((f) => [0, 1, 2, 3, 4, 5].map((c) => cornerKey(f, c))).sort());
    // Inside face 2: that island alone; over nothing in reach, none.
    expect(new Set(islandAt(view, g, islands, SCREEN, SCREEN.toPx([0.15, 0.62])).map((k) => k.split(':')[0]))).toEqual(new Set(['2']));
    expect(islandAt(view, g, islands, SCREEN, SCREEN.toPx([0.9, 0.9]))).toEqual([]);
    // From a real design: the islands of a part's faces as core reads them, the view built in the shown state.
    const { d, a } = rigDesign();
    const rv = uvViewOf(d, [{ part: a, faces: 'all' }], 'base');
    expect(rv.faces).toHaveLength(api.facesOf(d, a).length);
    expect(rv.sel).toEqual([{ part: a, faces: api.facesOf(d, a).map((_, i) => i) }]);
  });

  it('box with Shift adds, with Ctrl takes away', () => {
    const v = twoQuads();
    // A box round face 0's left side: u 0.05 to 0.15.
    const left = cornersInBox(v, SCREEN, [5, 50, 15, 95]);
    expect(left.sort()).toEqual([cornerKey(0, 0), cornerKey(0, 3), cornerKey(0, 5)].sort());
    const right = cornersInBox(v, SCREEN, [45, 50, 55, 95]);
    const picked = pickWith(new Set(), left, 'replace');
    const added = pickWith(picked, right, 'add');
    expect(added.size).toBe(left.length + right.length);
    const taken = pickWith(added, left, 'remove');
    expect([...taken].sort()).toEqual([...right].sort());
    // A plain box replaces; a Shift click toggles.
    expect([...pickWith(added, right, 'replace')].sort()).toEqual([...right].sort());
    expect(pickWith(taken, right, 'toggle').size).toBe(0);
  });
});
