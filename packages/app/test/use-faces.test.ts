// SPDX-License-Identifier: MIT
// Which faces, edges and strips a place in the core's answer means (surface/use-faces.ts).
import { expect, it } from 'vitest';
import { bandsOf, facesAt, litEdges, litFaces, placeAt, selectionOf } from '../src/renderer/surface/use-faces';
import { sampleUse } from './helpers/trim-use';

const u = sampleUse();

it('lights a strip, a room of it, and one laying of a piece', () => {
  expect([...litFaces(u, { place: 'band-1' }, null)]).toEqual([1, 1, 1, 0, 0, 0, 0, 0]);
  expect([...litFaces(u, { place: 'band-1' }, 1)]).toEqual([0, 0, 1, 0, 0, 0, 0, 0]);
  expect([...litFaces(u, { place: 'box-4', islands: [6] }, null)]).toEqual([0, 0, 0, 0, 0, 0, 0, 1]);
});

it('lights a spot by its islands alone, and nothing for a strip that is gone', () => {
  expect([...litFaces(u, { place: null, islands: [1, 5] }, null)]).toEqual([0, 0, 1, 0, 0, 0, 1, 0]);
  const off = sampleUse();
  off.faceRows[0] = -1;
  expect([...litFaces(off, { place: 'band-9' }, null)]).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
  expect([...litFaces(off, { place: null }, null)]).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
});

it('leaves out the line between two lit faces in one plane', () => expect(litEdges(u, litFaces(u, { place: 'band-1' }, null))).toHaveLength(10));

it('outlines a lit face whose neighbor in its plane is not lit', () => {
  const lit = new Uint8Array(8);
  lit[0] = 1;
  expect(litEdges(u, lit)).toEqual([0, 1, 2, 3]);
});

it('names faces by part, state and number', () => expect(selectionOf(u, litFaces(u, { place: 'band-2' }, null))).toEqual([{ part: 1, faces: [2] }, { part: 3, state: 0, faces: [0] }, { part: 3, state: 10, faces: [0] }]));

it('names all faces a mesh at a time', () =>
  expect(selectionOf(u, null)).toEqual([{ part: 1, faces: [0, 1, 2] }, { part: 2, faces: [0, 1, 2] }, { part: 3, state: 0, faces: [0] }, { part: 3, state: 10, faces: [0] }]));

it('finds a face that runs on past the side of the picture', () => expect(facesAt(u, [0.25, 0.9])).toContain(2));

it('finds the faces at a spot, in the state the view shows alone', () => {
  expect(facesAt(u, [0.25, 0.9])).toEqual([0, 1, 2]);
  // Rows 80 to 96: the wall, and the door as it stands closed.
  expect(facesAt(u, [0.25, 1 - 88 / 256])).toEqual([3, 5]);
  expect(facesAt(u, [0.25, 1 - 100 / 256])).toEqual([]);
});

it('takes a face over thousands of sheets without looking at each', () => {
  const far = sampleUse();
  for (let k = 0; k < 16; k += 2) far.edgeUv[k] = far.edgeUv[k]! * 1e9;
  expect(facesAt(far, [0.25, 0.9])).toContain(0);
});

it('gives the smallest piece at a px, else the strip, else nothing', () => {
  const [a, b, c, d] = u.places;
  const over = sampleUse({ places: [a!, b!, c!, d!, { ...d!, id: 'box-5', rect: [4, 40, 40, 30] }, { ...d!, id: 'box-6', rect: [8, 44, 10, 10] }] });
  expect([[1, 1], [10, 50], [5, 50], [10, 68], [10, 250], [30, 250], [64, 1]].map((px) => placeAt(over, px as [number, number])?.id ?? null)).toEqual(['band-1', 'box-6', 'box-5', 'box-5', 'box-4', null, null]);
});

it('gives the strips as the notes keep them, with their ids', () => {
  expect(bandsOf(u, new Map([['band-2', 'Doors']]))).toEqual({
    size: [64, 256], pxPerFt: 16,
    bands: [{ id: 'band-1', name: 'Strip 1', top: 0, bottom: 64 }, { id: 'band-2', name: 'Doors', top: 80, bottom: 96 }, { id: 'band-3', name: 'Strip 3', top: 112, bottom: 240 }],
    boxes: [{ id: 'box-4', name: 'Piece 1', rect: [8, 244, 16, 10] }],
  });
});
