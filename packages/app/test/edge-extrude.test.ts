// SPDX-License-Identifier: MIT
// E in edit mode (renderer/model/edge-extrude.ts): what it extrudes of the pick (its faces, its edges or those
// between picked points, or a refusal), the strip the preview draws, the one edit a confirm sends, and the action's
// routing through the registry (edit-actions.ts).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { extrudable, extrudedLine, extrudeEdit, edgeElements, stripPositions } from '../src/renderer/model/edge-extrude';
import { menuEntries } from '../src/shared/model-menus';
import { KEYMAP } from '../src/shared/keys';
import { registerEditActions } from '../src/renderer/model/edit-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { TEXT } from '../src/shared/text';
import { StripPreview } from '../src/renderer/view/strip-preview';

/** A flat 2 ft quad in z = 0, facing +z: four open edges. */
const quad = (): api.Face[] => api.mesh([[0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]], [[0, 1, 2, 3]]) as api.Face[];
const t = api.meshTopology(quad());
/** The topology edge from (0, 2, 0) to (2, 2, 0), the quad's far side, by index. */
const pointAt = (p: api.Vec3): number => t.points.findIndex((q) => q.every((x, k) => Math.abs(x - p[k]!) < 1e-9));
const far = [pointAt([0, 2, 0]), pointAt([2, 2, 0])] as const;
const farEdge = t.edges.findIndex(([a, b]) => (a === far[0] && b === far[1]) || (a === far[1] && b === far[0]));

describe('edge extrude', () => {
  it('E takes the picked faces; in points mode it takes the edges between picked points; nothing picked is refused', () => {
    expect(extrudable({ mode: 'faces', picked: [0], topology: t })).toEqual({ faces: [0] });
    const [a, b] = t.edges[farEdge]!;
    expect(extrudable({ mode: 'points', picked: [a, b], topology: t })).toEqual({ edges: [[a, b]] });
    expect(extrudable({ mode: 'edges', picked: [], topology: t })).toEqual({ refused: TEXT.edit.nothingPicked });
    expect(extrudable({ mode: 'faces', picked: [], topology: t })).toEqual({ refused: TEXT.edit.nothingPicked });
    // Edges mode: the picked edges themselves.
    expect(extrudable({ mode: 'edges', picked: [farEdge], topology: t })).toEqual({ edges: [t.edges[farEdge]] });
    // Two opposite corners of the quad: its diagonal is no edge, so there is nothing to extrude.
    expect(extrudable({ mode: 'points', picked: [pointAt([0, 0, 0]), pointAt([2, 2, 0])], topology: t })).toEqual({ refused: TEXT.extrude.noEdge });
    // All four corners give the four sides, never the diagonal.
    const all = extrudable({ mode: 'points', picked: [0, 1, 2, 3], topology: t });
    expect('edges' in (all as object) && (all as { edges: unknown[] }).edges.length).toBe(4);
  });

  it('stripPositions draws two triangles an edge at the offset', () => {
    const [a, b] = t.edges[farEdge]!;
    const pos = stripPositions(t, [[a, b]], [0, 0, 3]);
    expect(pos.length).toBe(18);
    const corners = Array.from({ length: 6 }, (_, i) => [pos[3 * i]!, pos[3 * i + 1]!, pos[3 * i + 2]!]);
    // Every corner is an end of the edge, or that end moved by the offset.
    const ends = [t.points[a]!, t.points[b]!];
    const moved = ends.map((p) => [p[0], p[1], p[2] + 3]);
    for (const c of corners) expect([...ends, ...moved].some((p) => p.every((x, k) => Math.abs(x - c[k]!) < 1e-6)), String(c)).toBe(true);
    // Both far corners are drawn.
    for (const m of moved) expect(corners.some((c) => c.every((x, k) => Math.abs(x - m[k]!) < 1e-6))).toBe(true);
    expect(stripPositions(t, [], [0, 0, 3]).length).toBe(0);
  });

  it('extrudeEdit sends one extrudeEdges through handEdits; applied, the strip grows one face with its normals right', () => {
    const r = api.applyEdit(api.newDesign('spacecraft', 'E'), api.addPartOfType('Hull', { faces: quad() }));
    const id = (r.change as { added: readonly number[] }).added[0]!;
    const elements = edgeElements(t, [t.edges[farEdge]!]);
    expect(elements).toEqual({ edges: [{ a: [...t.points[t.edges[farEdge]![0]]!], b: [...t.points[t.edges[farEdge]![1]]!] }] });
    const edits = extrudeEdit(id, elements, [0, 0, 1], {}, {});
    expect(edits).toEqual(api.handEdits([api.extrudeEdges(id, elements, { offset: [0, 0, 1] })], { symmetry: {}, links: {} }));
    const after = api.applyEdits(r.design, edits).design;
    const faces = api.getPart(after, id)!.faces;
    expect(faces.length).toBe(2);
    // The quad keeps its bytes; the new face's normals are right.
    expect(faces[0]).toEqual(api.getPart(r.design, id)!.faces[0]);
    expect(api.staleNormalCorners(faces)).toBe(0);
  });

  it("E's action: one enabled rule with the menus (a pick); faces and edges start the extrude, points with no edge say why when run", () => {
    const said: string[] = [];
    const r = new ActionRegistry({ status: (s) => void said.push(s), busy: () => false });
    let sel: { mode: 'points' | 'edges' | 'faces'; picked: number[]; topology: api.MeshTopology } | null = { mode: 'faces', picked: [0], topology: t };
    const started: unknown[] = [];
    const told: [string, string | undefined][] = [];
    // Push-pull, which E opened on faces once, isn't asked.
    r.register('hull.pushPull', { run: () => void started.push('push-pull') });
    registerEditActions(r, { get selection() { return sel; }, userActed: () => undefined } as never, { extrude: (what) => void started.push(what), status: (text, kind) => void told.push([text, kind]) });
    expect(r.run('mesh.extrude', 'edit')).toBe(true);
    expect(started.splice(0)).toEqual([{ faces: [0] }]);
    sel = { mode: 'edges', picked: [farEdge], topology: t };
    expect(r.run('mesh.extrude', 'edit')).toBe(true);
    expect(started).toEqual([{ edges: [t.edges[farEdge]] }]);
    // Two opposite corners: enabled as the Mesh menu has it (a pick), and the run says there is no edge, starting nothing.
    sel = { mode: 'points', picked: [pointAt([0, 0, 0]), pointAt([2, 2, 0])], topology: t };
    expect(r.available('mesh.extrude', 'edit')).toBe(true);
    expect(menuEntries({ mode: 'edit', parts: 1, picked: 2, linked: false }, KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === 'mesh.extrude')).toMatchObject({ enabled: true });
    expect(r.run('mesh.extrude', 'edit')).toBe(true);
    expect(told).toEqual([[TEXT.extrude.noEdge, 'problem']]);
    expect(started.length).toBe(1);
    sel = { mode: 'edges', picked: [], topology: t };
    expect(r.available('mesh.extrude', 'edit')).toBe(TEXT.edit.nothingPicked);
    sel = { mode: 'edges', picked: [farEdge], topology: t };
    expect(said).toEqual([]);
  });

  it('the status line after a confirm: the count, or the fin line when core notes a fin', () => {
    expect(extrudedLine(2)([`extruded 2 edges of part 1 into 2 faces`])).toBe(TEXT.extrude.made(2));
    expect(extrudedLine(1)([`extruded 1 edge of part 1 into 1 face`, api.EXTRUDE_FIN_NOTE])).toBe(TEXT.extrude.madeFin(1));
  });

  it('with live symmetry the strip is drawn on both halves, the second mirrored through the plane', () => {
    const [a, b] = t.edges[farEdge]!;
    const plane: api.MirrorPlane = { axis: 'x', at: -1, keep: 'positive' };
    const pos = stripPositions(t, [[a, b]], [0, 0, 3], plane);
    expect(pos.length).toBe(36);
    for (let i = 0; i < 18; i += 3) {
      const m = api.mirrorPoint([pos[i]!, pos[i + 1]!, pos[i + 2]!], plane);
      expect([pos[18 + i]!, pos[18 + i + 1]!, pos[18 + i + 2]!].map((x, k) => Math.abs(x - m[k]!) < 1e-6)).toEqual([true, true, true]);
    }
  });
  it('the strip preview refills its buffer while the strip keeps its size, and hides for null', () => {
    const p = new StripPreview();
    const mesh = p.object as unknown as { geometry: object; visible: boolean };
    p.set(new Float32Array(18));
    const first = mesh.geometry;
    expect(mesh.visible).toBe(true);
    p.set(new Float32Array(18).fill(1));
    expect(mesh.geometry).toBe(first);
    p.set(new Float32Array(36));
    expect(mesh.geometry).not.toBe(first);
    p.set(null);
    expect(mesh.visible).toBe(false);
    p.dispose();
  });
});
