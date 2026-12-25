// SPDX-License-Identifier: MIT
// What edit mode's overlay lights (renderer/view/edit-overlay.ts), as Blender's edit mode shows a pick: the picked
// elements, the faces they close, the picked faces' sides, and the active face (Task 10 review m-5).
import { describe, expect, it } from 'vitest';
import { DEFAULT_DISPLAY } from '../src/shared/display-state';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { EditOverlay, paintOf } from '../src/renderer/view/edit-overlay';
import type { ShipScene } from '../src/renderer/view/ship-scene';

// A 2 by 1 grid of unit quads on z = 0: points 0-2 along the bottom, 3-5 along the top.
const t = topologyOf(api.mesh([[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1, 0]], [[0, 1, 4, 3], [1, 2, 5, 4]]) as api.Face[]);
const at = (x: number, y: number): number => t.points.findIndex((p) => p[0] === x && p[1] === y);
const edge = (a: number, b: number): number => t.edges.findIndex(([p, q]) => (p === a && q === b) || (p === b && q === a));
const faceOn = (x: number): number => t.faces.findIndex((c) => c.every((q) => t.points[q]![0] === x || t.points[q]![0] === x + 1));
const lit = (a: Uint8Array): number[] => [...a.keys()].filter((i) => a[i]! > 0);

describe("the overlay's paint", () => {
  it('points mode: the picked points, the edges between them, and the faces they close', () => {
    const left = [at(0, 0), at(1, 0), at(1, 1), at(0, 1)];
    const p = paintOf(t, [...left, at(2, 0)], at(0, 0), 'points');
    expect(lit(p.points).sort()).toEqual([...left, at(2, 0)].sort());
    expect(p.points[at(0, 0)]).toBe(2);
    expect(lit(p.edges).sort()).toEqual([edge(at(0, 0), at(1, 0)), edge(at(1, 0), at(1, 1)), edge(at(1, 1), at(0, 1)), edge(at(0, 1), at(0, 0)), edge(at(1, 0), at(2, 0))].sort());
    expect(p.faces).toEqual([faceOn(0)]);
    expect(p.activeFace).toBeNull();
  });

  it('edges mode: the picked edges, and the faces all of whose sides are picked', () => {
    const sides = [edge(at(0, 0), at(1, 0)), edge(at(1, 0), at(1, 1)), edge(at(1, 1), at(0, 1)), edge(at(0, 1), at(0, 0))];
    const p = paintOf(t, sides, sides[0]!, 'edges');
    expect(lit(p.edges).sort()).toEqual([...sides].sort());
    expect(p.edges[sides[0]!]).toBe(2);
    expect(p.faces).toEqual([faceOn(0)]);
    expect(paintOf(t, sides.slice(1), null, 'edges').faces).toEqual([]);
  });

  it("faces mode: the picked faces, their sides lit, and the active face marked", () => {
    const p = paintOf(t, [faceOn(1)], faceOn(1), 'faces');
    expect(p.faces).toEqual([faceOn(1)]);
    expect(p.activeFace).toBe(faceOn(1));
    expect(lit(p.edges).sort()).toEqual([edge(at(1, 0), at(2, 0)), edge(at(2, 0), at(2, 1)), edge(at(2, 1), at(1, 1)), edge(at(1, 1), at(1, 0))].sort());
    expect(lit(p.points)).toEqual([]);
  });

  it("hidden faces and the edges and points only they use aren't drawn", () => {
    const overlay = new EditOverlay({ overlays: new THREE.Group(), display: DEFAULT_DISPLAY } as unknown as ShipScene);
    const s = new EditSelection(1, t, 'points');
    overlay.show(t, s, 'points');
    expect(overlay.drawn).toEqual({ points: 6, edges: 7, faces: 0 });
    // The left face hidden: its corners at x = 0 and its three sides there go; the side at x = 1 stays (the right face uses it).
    s.setHidden([faceOn(0)]);
    s.all();
    overlay.show(t, s, 'points');
    // The right face is filled: its two triangles.
    expect(overlay.drawn).toEqual({ points: 4, edges: 4, faces: 2 });
    s.setMode('faces');
    s.all();
    overlay.show(t, s, 'faces');
    expect(overlay.drawn).toEqual({ points: 0, edges: 4, faces: 2 });
    // Shown again, everything is drawn.
    s.setHidden([]);
    s.setMode('points');
    s.all();
    overlay.show(t, s, 'points');
    expect(overlay.drawn).toEqual({ points: 6, edges: 7, faces: 4 });
    overlay.dispose();
  });
});

describe('a face with a point inside it', () => {
  it('is filled in points mode by its outline alone', () => {
    const points: [number, number, number][] = [0, 1, 2].flatMap((y) => [0, 1, 2].map((x): [number, number, number] => [x, y, 0]));
    const quads = [0, 1, 3, 4].map((a) => [a, a + 1, a + 4, a + 3]);
    const made = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.mesh(points, quads) })).design;
    const id = made.parts.at(-1)!.id;
    const joined = topologyOf(api.facesOf(api.applyEdit(made, api.joinFlatFaces([id])).design, id) as api.Face[]);
    const outline = [...joined.points.keys()].filter((i) => !(joined.points[i]![0] === 1 && joined.points[i]![1] === 1));
    expect(paintOf(joined, outline, null, 'points').faces).toHaveLength(joined.faces.filter((c) => c.length).length);
  });
});
