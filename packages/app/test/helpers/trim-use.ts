// SPDX-License-Identifier: MIT
// The core's answer on a small trim sheet, made by hand, which the tests of the pane, the view and the column share: a sheet of
// 64 x 256 px at 16 px a foot, found from its faces, with three strips, one piece, two rooms and eight faces, two of them one
// door's in two states. The plan of the trim tab has it face by face (Task 6).
import type * as api from '@drydock-soh/core/api';

type V3 = readonly [number, number, number];
/** A face as the view shows it: its corners on the ship in feet and on the picture as UVs, and by edge the face beside it in its plane on which the picture runs on. */
interface Quad {
  readonly face: number;
  readonly at: readonly [V3, V3, V3, V3];
  readonly uv: readonly [number, number, number, number];
  readonly beside?: Readonly<Record<number, number>>;
}

/** An upright rectangle from its lower left corner, `w` along x and `h` up. */
const wall = ([x, y, z]: V3, w: number, h: number): Quad['at'] => [[x, y, z], [x + w, y, z], [x + w, y, z + h], [x, y, z + h]];
/** U from and to, and the rows of the picture from and to, as [u0, v0, u1, v1]. */
const on = (u0: number, u1: number, top: number, bottom: number): Quad['uv'] => [u0, 1 - bottom / 256, u1, 1 - top / 256];

const QUADS: readonly Quad[] = [
  { face: 0, at: wall([0, 0, 0], 4, 4), uv: on(0, 1, 0, 64), beside: { 1: 1 } },
  { face: 1, at: wall([4, 0, 0], 4, 4), uv: on(1, 2, 0, 64), beside: { 3: 0 } },
  { face: 2, at: wall([20, 0, 0], 8, 4), uv: on(0.5, 2.5, 0, 64) },
  { face: 3, at: wall([0, 0, 5], 10, 1), uv: on(0, 2.5, 80, 96) },
  { face: 5, at: wall([12, 0, 0], 3, 7), uv: on(0, 0.46875, 80, 96) },
  { face: 6, at: wall([20, 3, 0], 1.25, 0.8), uv: on(8 / 64, 24 / 64, 244, 254) },
  { face: 7, at: wall([24, 3, 0], 1.25, 0.8), uv: on(8 / 64, 24 / 64, 244, 254) },
];

function edges(): Pick<api.TrimUse, 'edgeAt' | 'edgeUv' | 'edgeOf'> {
  const at: number[] = [];
  const uvs: number[] = [];
  const of: number[] = [];
  for (const q of QUADS) {
    const [u0, v0, u1, v1] = q.uv;
    const uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]] as const;
    for (let k = 0; k < 4; k++) {
      const n = (k + 1) % 4;
      const beside = q.beside?.[k];
      at.push(...q.at[k]!, ...q.at[n]!);
      uvs.push(...uv[k]!, ...uv[n]!);
      of.push(q.face, beside ?? -1, beside === undefined ? 0 : 1);
    }
  }
  return { edgeAt: Float32Array.from(at), edgeUv: Float32Array.from(uvs), edgeOf: Int32Array.from(of) };
}

/** A new one each time; `o` goes over it. */
export function sampleUse(o: Partial<api.TrimUse> = {}): api.TrimUse {
  const places: api.PlaceUse[] = [
    {
      id: 'band-1', name: 'Strip 1', kind: 'strip', rect: [0, 0, 64, 64], faces: 3, parts: 2, doors: 0, area: 64,
      kinds: [{ kind: 'walls', area: 64 }], rooms: [{ room: 0, area: 32 }, { room: 1, area: 32 }],
      laid: { trueSize: 1, even: 0, stretched: 0 }, across: [4, 4, 4], flat: 0, scale: [16, 16],
    },
    {
      id: 'band-2', name: 'Strip 2', kind: 'strip', rect: [0, 80, 64, 16], faces: 2, parts: 2, doors: 1, area: 31,
      kinds: [{ kind: 'doors', area: 21 }, { kind: 'walls', area: 10 }], rooms: [{ room: 0, area: 10 }],
      laid: { trueSize: 0, even: 0.35, stretched: 0.65 }, across: [1, 1.5, 7], flat: 0, scale: [10, 10],
    },
    {
      id: 'band-3', name: 'Strip 3', kind: 'strip', rect: [0, 112, 64, 128], faces: 0, parts: 0, doors: 0, area: 0,
      kinds: [], rooms: [], laid: { trueSize: 0, even: 0, stretched: 0 }, across: [0, 0, 0], flat: 0, scale: [0, 0],
    },
    {
      id: 'box-4', name: 'Piece 1', kind: 'piece', rect: [8, 244, 16, 10], faces: 2, parts: 1, doors: 0, area: 2,
      kinds: [{ kind: 'furniture', area: 2 }], rooms: [{ room: 1, area: 2 }],
      laid: { trueSize: 0, even: 1, stretched: 0 }, across: [0.8, 0.8, 0.8], flat: 0, scale: [12.8, 12.5],
    },
  ];
  return {
    from: 'faces', sheet: true, drawn: false, size: [64, 256], pxPerFt: 16, faces: 7, parts: 3, area: 97,
    places, rooms: ['Bridge', 'Galley'], unused: [[64, 16], [96, 148]], problem: null,
    // Its place, its island, its room, whether the view shows it.
    faceRows: Int32Array.from([
      0, 0, 0, 1,
      0, 0, 0, 1,
      0, 1, 1, 1,
      1, 2, 0, 1,
      1, 3, -1, 0,
      1, 4, -1, 1,
      3, 5, 1, 1,
      3, 6, 1, 1,
    ]),
    // Its part, its state, its number in the part, the face it is of.
    storedRows: Int32Array.from([
      1, -1, 0, 0,
      1, -1, 1, 1,
      2, -1, 0, 2,
      1, -1, 2, 3,
      3, 0, 0, 4,
      3, 10, 0, 5,
      2, -1, 1, 6,
      2, -1, 2, 7,
    ]),
    ...edges(),
    ...o,
  };
}
