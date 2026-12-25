// SPDX-License-Identifier: MIT
// The view's display modes (shared/display-state.ts, renderer/view/display-modes.ts): which settings flip, when clicks
// and boxes go through faces, and that a mode changes materials only, so `visible` still means hidden.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { DEFAULT_DISPLAY, displayOf, isDisplayState, overlayDepthTest, picksThrough, toggled, type DisplayState } from '../src/shared/display-state';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { hostWires, type WireSource } from '../src/renderer/view/display-modes';
import { wireIndex, wireOfTopology, type WireAnswer } from '../src/shared/wire-edges';
import { passesGrab } from '../src/renderer/view/window-grab';
import { VIEW_ALPHA, VIEW_COLOURS } from '../src/renderer/theme';
import { EditOverlay } from '../src/renderer/view/edit-overlay';
import { ToolPreview } from '../src/renderer/view/tool-preview';
import { topologyOf } from '../src/renderer/model/edit-selection';
import { sampleBytes } from './helpers/sample';
import { redraw } from './helpers/redraw';

const noTextures: TextureSource = { texture: () => null, clear: () => {} };

/** Part `id`'s wire as the document worker answers it: core's welded view of its shown faces. */
function coreWire(d: api.Design, id: number): WireAnswer {
  const faces = api.shownFaces(d, id)!.faces;
  return { ok: true, wire: wireOfTopology(faces, api.meshTopology(faces)) };
}

/** The sample in a scene whose wires come from core, as the worker gives them, for the design the scene shows. */
function sampleScene(): ShipScene {
  const s: ShipScene = new ShipScene(noTextures, { wires: async (id) => coreWire((s as unknown as { design: api.Design }).design, id) });
  s.load(api.loadDesign(sampleBytes()));
  return s;
}

/** Lets the wire answers (promises) arrive. */
const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

/** A wire's edges as position pairs (each end x,y,z rounded), sorted, to compare with core's. */
function edgeSet(pos: ArrayLike<number>, index: ArrayLike<number>): string[] {
  const at = (v: number): string => [0, 1, 2].map((k) => Math.round(pos[3 * v + k]! * 1000) / 1000).join(',');
  const out: string[] = [];
  for (let i = 0; i + 1 < index.length; i += 2) out.push([at(index[i]!), at(index[i + 1]!)].sort().join(' '));
  return out.sort();
}

const MODES: DisplayState[] = [
  DEFAULT_DISPLAY,
  { ...DEFAULT_DISPLAY, shading: 'wireframe' },
  { ...DEFAULT_DISPLAY, xray: true },
  { ...DEFAULT_DISPLAY, faceOrientation: true },
  { shading: 'wireframe', xray: true, faceOrientation: true },
  { shading: 'solid', xray: true, faceOrientation: true },
  { ...DEFAULT_DISPLAY, shading: 'form' },
  { shading: 'form', xray: true, faceOrientation: true },
];

const materials = (o: THREE.Object3D | null): THREE.Material[] => {
  const m = (o as THREE.Mesh).material;
  return Array.isArray(m) ? m : [m];
};

describe('display state', () => {
  it('toggled flips one setting; picksThrough is X-Ray or wireframe; the overlay draws over everything then', () => {
    // Of the looks there is one at a time.
    for (const a of ['wireframe', 'game', 'form'] as const) {
      expect(toggled(DEFAULT_DISPLAY, a)).toEqual({ ...DEFAULT_DISPLAY, shading: a });
      for (const b of ['wireframe', 'game', 'form'] as const) expect(toggled(toggled(DEFAULT_DISPLAY, a), b).shading).toBe(a === b ? 'solid' : b);
    }
    expect(toggled(DEFAULT_DISPLAY, 'xray')).toEqual({ ...DEFAULT_DISPLAY, xray: true });
    expect(toggled(toggled(DEFAULT_DISPLAY, 'wireframe'), 'wireframe')).toEqual(DEFAULT_DISPLAY);
    expect(toggled(DEFAULT_DISPLAY, 'faceOrientation')).toEqual({ ...DEFAULT_DISPLAY, faceOrientation: true });
    expect(picksThrough({ ...DEFAULT_DISPLAY, shading: 'wireframe' })).toBe(true);
    expect(picksThrough(DEFAULT_DISPLAY)).toBe(false);
    expect(picksThrough({ ...DEFAULT_DISPLAY, faceOrientation: true })).toBe(false);
    expect(picksThrough({ ...DEFAULT_DISPLAY, shading: 'form' })).toBe(false);
    expect(overlayDepthTest({ ...DEFAULT_DISPLAY, xray: true })).toBe(false);
    expect(overlayDepthTest(DEFAULT_DISPLAY)).toBe(true);
  });

  it('a stored display reads field by field: a bad one takes its default on its own', () => {
    expect(displayOf(undefined)).toEqual(DEFAULT_DISPLAY);
    expect(displayOf({ shading: 'cartoon', xray: true, faceOrientation: 'yes' })).toEqual({ ...DEFAULT_DISPLAY, xray: true });
    for (const shading of ['solid', 'wireframe', 'game', 'form']) {
      expect(displayOf({ shading })).toEqual({ ...DEFAULT_DISPLAY, shading });
      expect(isDisplayState({ shading, xray: false, faceOrientation: true })).toBe(true);
    }
    expect(isDisplayState({ shading: 'wireframe', xray: false })).toBe(false);
    expect(isDisplayState({ ...DEFAULT_DISPLAY, extra: 1 })).toBe(false);
  });
});

describe('the modes in the scene', () => {
  it('no mode hides a mesh: every face mesh stays visible in wireframe and X-Ray', () => {
    const s = sampleScene();
    for (const m of MODES) {
      s.setDisplay(m);
      expect(s.display).toEqual(m);
      for (const id of s.ids()) expect(s.object(id)!.visible, `${JSON.stringify(m)} part ${id}`).toBe(true);
    }
    // A hidden part's mesh stays hidden in every mode.
    s.setShown(new Set([2]));
    for (const m of MODES) {
      s.setDisplay(m);
      expect(s.object(1)!.visible).toBe(true);
      expect(s.object(2)!.visible).toBe(false);
    }
  });

  it('solid keeps the front-side look materials; wireframe draws no fill but still meets rays; X-Ray draws both sides see-through', async () => {
    const s = sampleScene();
    const solid = materials(s.object(1));
    expect(solid.every((m) => m.side === THREE.FrontSide)).toBe(true);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    await settle();
    for (const m of materials(s.object(1))) expect([m.side, m.colorWrite, m.depthWrite, m.visible]).toEqual([THREE.DoubleSide, false, false, true]);
    expect(s.overlays.getObjectByName('wire of part 1')).toBeTruthy();
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    for (const m of materials(s.object(1))) {
      expect([m.side, m.transparent, m.depthWrite]).toEqual([THREE.DoubleSide, true, false]);
      // One pass: in two, three looks the program up anew for every object at every frame.
      expect(m.forceSinglePass).toBe(true);
      expect(m.opacity).toBeCloseTo(VIEW_ALPHA.xray, 6);
    }
    expect(s.overlays.getObjectByName('wire of part 1')).toBeUndefined();
    s.setDisplay(DEFAULT_DISPLAY);
    expect(materials(s.object(1))).toEqual(solid);
  });

  it("wireframe draws each part's edges, no quad diagonals, over the drawn positions; the lines follow the part", async () => {
    const s = sampleScene();
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    await settle();
    const wire = s.overlays.getObjectByName('wire of part 1') as THREE.LineSegments;
    // A box: 12 edges, no diagonals.
    expect(wire.geometry.index!.count / 2).toBe(12);
    expect(wire.geometry.getAttribute('position')).toBe((s.object(1) as THREE.Mesh).geometry.getAttribute('position'));
    s.setPreview([1], [1, 0, 0, 5, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    expect(wire.matrix.elements[12]).toBe(5);
    s.setShown(new Set([1]));
    expect(wire.visible).toBe(false);
  });

  it("a Shift+D copy in wireframe draws its wire, moved with it; the part's own wire stays put", async () => {
    const s = sampleScene();
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    await settle();
    s.setCopyPreview([2], [1, 0, 0, 0, 0, 1, 0, 9, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    const copy = s.overlays.getObjectByName('copies')!.children[0]!;
    const wire = copy.children.find((c) => c instanceof THREE.LineSegments) as THREE.LineSegments;
    expect(wire.visible).toBe(true);
    copy.updateMatrixWorld(true);
    expect(wire.matrixWorld.elements[13]).toBe(9);
    expect((s.overlays.getObjectByName('wire of part 2') as THREE.LineSegments).matrix.elements[13]).toBe(0);
  });

  it("the wire is exactly core's welded edges: two tri faces core pairs as a quad show no diagonal, a polygon only its sides", async () => {
    // A flat quad stored as two tri faces (core pairs them: one face to the user), and beside it a pentagon stored as one
    // polygon face (its triangles fanned from a corner), as a Mesh part.
    const pts: api.Vec3[] = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0], [10, 0, 0], [13, 0, 0], [14, 3, 0], [11.5, 5, 0], [9, 3, 0]];
    const faces = api.mesh(pts, [[0, 1, 2], [0, 2, 3], [4, 5, 6, 7, 8]]) as api.Face[];
    const d = api.applyEdits(api.newDesign('spacecraft', 'Wire'), [api.addPartOfType('Mesh', { faces })]).design;
    const id = d.parts[0]!.id;
    const shown = api.shownFaces(d, id)!.faces;
    const t = api.meshTopology(shown);
    expect(t.pairs.some((p) => p !== null)).toBe(true); // the tri faces are paired
    const s = new ShipScene(noTextures, { wires: async (part) => coreWire(d, part) });
    s.load(d);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    await settle();
    const wire = s.overlays.getObjectByName(`wire of part ${id}`) as THREE.LineSegments;
    const pos = (s.object(id) as THREE.Mesh).geometry.getAttribute('position').array;
    const core = edgeSet(t.points.flat(), t.edges.flat());
    expect(edgeSet(pos, wire.geometry.index!.array)).toEqual(core);
    // The quad's four sides and no diagonal (0,0)-(4,4); the pentagon's five sides and none of the lines inside it, which
    // Show Triangles draws.
    expect(core).toHaveLength(9);
    expect(core).not.toContain('10,0,0 14,3,0');
    expect(core).not.toContain('0,0,0 4,4,0');
  });

  it("edit mode's hidden faces leave the wire too, and showing them again puts their edges back", async () => {
    let asked = 0;
    const s: ShipScene = new ShipScene(noTextures, { wires: async (id) => (asked++, coreWire((s as unknown as { design: api.Design }).design, id)) });
    s.load(api.loadDesign(sampleBytes()));
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    await settle();
    const edges = (): number => (s.overlays.getObjectByName('wire of part 1') as THREE.LineSegments).geometry.index!.count / 2;
    expect(edges()).toBe(12);
    const toFace = s.drawnMaps(1)!.drawnToFace;
    const keep = toFace[0]!;
    s.setHiddenFaces(1, new Set([...new Set(Array.from(toFace))].filter((f) => f !== keep)));
    expect(edges()).toBe(4);
    s.setHiddenFaces(1, null);
    expect(edges()).toBe(12);
    // The edges were asked for once a part: hiding faces asks nothing more.
    expect(asked).toBe(2);
  });

  it('wires are asked for once per geometry; a part drawn again keeps its wire until its new edges arrive', async () => {
    const asks: { id: number; done: (a: WireAnswer) => void }[] = [];
    const s: ShipScene = new ShipScene(noTextures, { wires: (id) => new Promise((done) => void asks.push({ id, done })) });
    const design = (): api.Design => (s as unknown as { design: api.Design }).design;
    const answer = (): void => asks.splice(0).forEach((a) => a.done(api.getPart(design(), a.id) ? coreWire(design(), a.id) : { ok: false, refused: 'gone' }));
    s.load(api.loadDesign(sampleBytes()));
    const wire = (id: number) => s.overlays.getObjectByName(`wire of part ${id}`) as THREE.LineSegments | undefined;
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(wire(1)).toBeUndefined();
    expect(asks.map((a) => a.id).sort()).toEqual([1, 2]);
    answer();
    await settle();
    const first = wire(2)!;
    expect(first).toBeTruthy();
    // Off and on again: the same wires, nothing asked.
    s.setDisplay(DEFAULT_DISPLAY);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(asks).toHaveLength(0);
    expect(wire(2)).toBe(first);
    // Disposed with its index still set, so three frees its index buffer (Minor 2).
    const freed: boolean[] = [];
    first.geometry.addEventListener('dispose', () => void freed.push(first.geometry.index !== null));
    // A step on part 2 draws it again: its old wire stays until the answer comes.
    const d = api.applyEdit(design(), api.transformParts([2], [1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4)).design;
    redraw(s, d);
    expect(wire(2)).toBe(first);
    expect(asks).toHaveLength(1);
    answer();
    await settle();
    expect(wire(2)).not.toBe(first);
    expect(wire(2)!.geometry.getAttribute('position')).toBe((s.object(2) as THREE.Mesh).geometry.getAttribute('position'));
    expect(freed).toEqual([true]);
    // An answer for a part removed meanwhile does nothing.
    redraw(s, api.applyEdit(d, api.transformParts([2], [1, 0, 0, 2, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4)).design);
    redraw(s, api.applyEdit(d, api.deletePart(2)).design);
    answer();
    await settle();
    expect(wire(2)).toBeUndefined();
  });

  it("hostWires asks the host again after its next change when the answer is stale, and gives up after three", async () => {
    const changes = new Set<() => void>();
    const answers: WireAnswer[] = [{ ok: false, stale: true }, { ok: false, stale: true }, { ok: true, wire: { ends: new Uint32Array(), faces: new Int32Array() } }];
    let asked = 0;
    const host = { wire: async (): Promise<WireAnswer> => answers[asked++]!, onChange: (fn: () => void) => (changes.add(fn), () => void changes.delete(fn)) };
    const source: WireSource = hostWires(() => host);
    let got: WireAnswer | null = null;
    void source(1).then((a) => void (got = a));
    await settle();
    expect([asked, got]).toEqual([1, null]);
    for (const fn of [...changes]) fn();
    await settle();
    for (const fn of [...changes]) fn();
    await settle();
    expect(asked).toBe(3);
    expect(got).toMatchObject({ ok: true });
  });

  it('face orientation draws the back of every face in the back-face red, the faces themselves as before', () => {
    const s = sampleScene();
    const solid = materials(s.object(1));
    s.setDisplay({ ...DEFAULT_DISPLAY, faceOrientation: true });
    expect(materials(s.object(1))).toEqual(solid);
    const back = s.overlays.getObjectByName('back of part 1') as THREE.Mesh;
    expect(back.geometry).toBe((s.object(1) as THREE.Mesh).geometry);
    for (const m of materials(back)) {
      expect(m.side).toBe(THREE.BackSide);
      expect((m as THREE.MeshBasicMaterial).color.getHex()).toBe(VIEW_COLOURS.backFace);
    }
    // With wireframe it shows nothing extra.
    s.setDisplay({ ...DEFAULT_DISPLAY, faceOrientation: true, shading: 'wireframe' });
    expect(s.overlays.getObjectByName('back of part 1')).toBeUndefined();
  });

  it('a part drawn again, or a design loaded, takes the mode it is in', () => {
    const s = sampleScene();
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    const d = api.applyEdit(api.loadDesign(sampleBytes()), api.transformParts([2], [1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4)).design;
    redraw(s, d);
    expect(materials(s.object(2)).every((m) => m.side === THREE.DoubleSide)).toBe(true);
    s.load(api.loadDesign(sampleBytes()));
    expect(s.display.xray).toBe(true);
    expect(materials(s.object(1)).every((m) => m.side === THREE.DoubleSide)).toBe(true);
  });

  it("edit mode's hidden faces stay out in every mode: their triangles keep the material that draws nothing", () => {
    const s = sampleScene();
    s.setHiddenFaces(1, new Set([0]));
    for (const m of MODES) {
      s.setDisplay(m);
      const mesh = s.object(1) as THREE.Mesh;
      const off = (mesh.material as THREE.Material[]).length - 1;
      expect(s.seesThrough(1, off), JSON.stringify(m)).toBe(true);
      expect(s.seesThrough(1, 0)).toBe(false);
    }
  });

  it('the edit overlay and a tool preview draw in every mode: over everything in X-Ray and wireframe, behind the faces in solid', () => {
    const s = sampleScene();
    const preview = new ToolPreview();
    s.overlays.add(preview.group);
    const overlay = new EditOverlay(s);
    overlay.show(topologyOf(api.box([-10, -20, -5], [10, 20, 5]) as api.Face[]), null, 'points');
    expect([overlay.depthTest, preview.depthTest]).toEqual([true, true]);
    for (const m of [{ ...DEFAULT_DISPLAY, xray: true }, { ...DEFAULT_DISPLAY, shading: 'wireframe' as const }]) {
      s.setDisplay(m);
      expect([overlay.depthTest, preview.depthTest]).toEqual([false, false]);
      expect(overlay.group.parent).toBe(s.overlays);
      expect(overlay.drawn.points).toBeGreaterThan(0);
    }
    s.setDisplay({ ...DEFAULT_DISPLAY, faceOrientation: true });
    expect([overlay.depthTest, preview.depthTest]).toEqual([true, true]);
    // An overlay shown again while X-Ray is on takes it at once.
    overlay.clear();
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    overlay.show(topologyOf(api.box([-10, -20, -5], [10, 20, 5]) as api.Face[]), null, 'points');
    expect(overlay.depthTest).toBe(false);
  });

  it("a press on a header display toggle passes a move's grab; any other press doesn't", () => {
    const at = (marked: boolean) => ({ closest: (sel: string) => (sel === '[data-passes-grab]' && marked ? {} : null) }) as unknown as EventTarget;
    expect(passesGrab(at(true))).toBe(true);
    expect(passesGrab(at(false))).toBe(false);
    expect(passesGrab(null)).toBe(false);
    expect(passesGrab({} as EventTarget)).toBe(false);
  });
});
