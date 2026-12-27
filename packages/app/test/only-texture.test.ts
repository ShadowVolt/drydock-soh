// SPDX-License-Identifier: MIT
// One texture alone on the ship: what is glass, what a click takes, and what lighting changes (view/only-texture.ts and its places
// in ship-scene.ts, picking.ts, landing.ts and the passes).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { stateDrawing } from '../src/renderer/view/door-preview';
import { partsInRect } from '../src/renderer/view/id-pass';
import { partHit } from '../src/renderer/view/landing';
import { GLASS, LIT, SHOWS } from '../src/renderer/view/only-texture';
import { hitsAt } from '../src/renderer/view/picking';
import type { ShipScene } from '../src/renderer/view/ship-scene';
// Test-only deep imports: a real PNG for a palette slot, and a door's stored meshes.
import { encodePng } from '../../../tools/test/png';
import { boxFaces, decodeStateMeshes, withStateMeshes } from '../../../tools/test/parts';
import { installFakeDom } from './helpers/fake-dom';
import { redraw } from './helpers/redraw';
import { countOf, listed, marksOf, marksOn, plainScene, shipRig } from './helpers/ship-rig';

const NONE: ReadonlySet<number> = new Set();
const PNG = encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(120));
const design = (edits: readonly api.Edit[]): api.Design => api.applyEdits(api.newDesign('spacecraft', 'T'), [...edits]).design;
const mesh = (min: api.Vec3, max: api.Vec3): api.Edit => api.addPartOfType('Mesh', { faces: api.box(min, max) });
/** A hull on the hull's own plate, slot 1: a new Hull part is plain unless it is told not to be. */
const hull = (min: api.Vec3, max: api.Vec3): api.Edit => api.addPartOfType('Hull', { faces: api.box(min, max) }, {}, { flatColor: false });
const sheet = (slot: number): api.Edit => api.setPaletteSlot(slot, { texLibId: 0, image: PNG, imageName: `s${slot}` });
const ray = (from: api.Vec3, dir: api.Vec3): THREE.Ray => new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...dir).normalize());
const shownIn = (d: api.Design, c: api.Companion, texture: string): api.UvSelection[] => api.facesWhere(d, c, { texture });
/** The two meshes of a part's glass, its depth and its color. */
const panes = (s: ShipScene, id: number): THREE.Mesh[] => ['glass depth of', 'glass of'].map((n) => s.overlays.getObjectByName(`${n} part ${id}`) as THREE.Mesh);
const materials = (s: ShipScene, id: number): THREE.Material[] => (s.object(id) as THREE.Mesh).material as THREE.Material[];
const lit = (part: number, faces: number, on: readonly number[], edges = 1) => {
  const marks = new Uint8Array(faces);
  for (const f of on) marks[f] = 1;
  return { faces: new Map([[part, marks]]), lines: new Float32Array(6 * edges).map((_, i) => i), parts: new Int32Array(edges).fill(part) };
};

/** Part 1, a hull box, round part 2, a wall on slot 2. The hull is on slot 1. */
function wallInHull(): { d: api.Design; c: api.Companion } {
  return { d: design([sheet(2), hull([-5, -5, -5], [5, 5, 5]), mesh([-1, -1, -1], [1, 1, 1]), api.setFaceAttributes(2, 'all', { texIndex: 2 })]), c: listed([['Hull', 1], ['Trim', 2]]) };
}

/** partsInRect's renderer: it draws nothing, and gives what the meshes were drawn with to `seen`. */
function passRenderer(seen: () => void): THREE.WebGLRenderer {
  return {
    getSize: (v: THREE.Vector2) => v.set(4, 4), getRenderTarget: () => null, setRenderTarget: () => undefined, getClearColor: (c: THREE.Color) => c, getClearAlpha: () => 1,
    setClearColor: () => undefined, clear: () => undefined, render: seen, readRenderTargetPixels: () => undefined,
  } as unknown as THREE.WebGLRenderer;
}

describe('one texture alone', () => {
  it('each drawn corner knows whether its face shows the texture', () => {
    const d = design([sheet(2), mesh([0, 0, 0], [2, 2, 2]), api.setFaceAttributes(1, [0], { texIndex: 2 })]);
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, listed([['Rest', 0], ['Trim', 2]]), 'tex-2'), 'texture');
    expect(s.only).toBe(true);
    const marks = marksOf(s, 1);
    expect([countOf(marks, SHOWS), countOf(marks, GLASS)]).toEqual([6, 30]);
    expect(s.glass(1, 0)).toBe(false);
    expect(s.glass(1, 1)).toBe(true);
    // The look with nothing to show isn't drawn; the glass of the other five faces is one piece, drawn twice.
    expect(materials(s, 1).filter((m) => m.visible)).toHaveLength(1);
    expect(panes(s, 1).map((m) => m.geometry.index!.count)).toEqual([30, 30]);
    s.setOnly(null, 'texture');
    expect(s.only).toBe(false);
    expect(materials(s, 1).every((m) => m.visible)).toBe(true);
    expect(panes(s, 1)).toEqual([undefined, undefined]);
  });

  it('it is kept across steps, and a part drawn again has its glass', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    redraw(s, api.applyEdit(d, api.transformParts([1], api.translation([0, 0, 1]))).design);
    expect(s.only).toBe(true);
    expect(countOf(marksOf(s, 1), GLASS)).toBe(36);
    expect(panes(s, 1)[1]!.geometry.getAttribute('position')).toBe((s.object(1) as THREE.Mesh).geometry.getAttribute('position'));
    // Another design's faces are other faces.
    s.load(d);
    expect(s.only).toBe(false);
  });

  it('what is see-through in the game makes no glass', () => {
    const d = design([sheet(2), mesh([0, 0, 0], [2, 2, 2]), api.setFaceAttributes(1, [0], { texIndex: 2 }), api.setFaceAttributes(1, [1, 2], { opacity: 0.4 })]);
    const s = plainScene();
    s.load(d);
    s.setOnly([{ part: 1, faces: [0] }], 'texture');
    expect(panes(s, 1)[1]!.geometry.index!.count).toBe(18);
    expect(s.glass(1, 1)).toBe(true);
  });

  it('a click takes what shows the texture before what stands in front of it', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    const at = ray([20, 0, 0], [-1, 0, 0]);
    expect(hitsAt(s, at)[0]).toBe(1);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    expect(hitsAt(s, at)).toEqual([2]);
    const hit = partHit(s, at, NONE)!;
    expect(hit.part).toBe(2);
    expect(hit.point[0]).toBeCloseTo(1, 5);
    expect(s.glass(2, hit.face)).toBe(false);
  });

  it('a box over the ship takes what shows', () => {
    const { d, c } = wallInHull();
    // One wall more, half of it on the texture: a look of its own.
    const half = api.applyEdits(d, [mesh([7, 0, 0], [9, 2, 2]), api.setFaceAttributes(3, [0, 1], { texIndex: 2 })]).design;
    const s = plainScene();
    s.load(half);
    s.setOnly(shownIn(half, c, 'tex-2'), 'texture');
    const drawn = new Map<number, THREE.Material[]>();
    partsInRect(passRenderer(() => s.ids().forEach((id) => drawn.set(id, [...materials(s, id)]))), s, new THREE.PerspectiveCamera(), [0, 0, 4, 4]);
    const looks = (id: number): boolean[] => drawn.get(id)!.map((m) => m.visible);
    expect(looks(1).some(Boolean)).toBe(false);
    expect(looks(2)).toEqual([true]);
    expect([...looks(3)].sort()).toEqual([false, true]);
    // Where a look holds both, the pass goes by the corners.
    expect(drawn.get(2)![0]!.customProgramCacheKey()).toMatch(/\|only-pass$/);
  });

  it('hidden parts, local view and a cut stay as they are', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    expect(panes(s, 1).map((m) => m.visible)).toEqual([true, true]);
    // The game's hidden flag and local view both leave a part out by setShown; a tool's preview by hideParts.
    s.setShown(new Set([1]));
    expect(panes(s, 1).map((m) => m.visible)).toEqual([false, false]);
    s.setShown(new Set());
    s.hideParts([1]);
    expect(panes(s, 1).map((m) => m.visible)).toEqual([false, false]);
    s.hideParts(null);
    expect(panes(s, 1).map((m) => m.visible)).toEqual([true, true]);
    const plane = new THREE.Plane(new THREE.Vector3(0, 0, -1), 3);
    s.setClipPlanes([plane]);
    for (const m of [...panes(s, 1).map((p) => p.material as THREE.Material), ...materials(s, 2)]) expect(m.clippingPlanes).toEqual([plane]);
    // Hidden before the texture is opened: no glass either.
    s.setOnly(null, 'texture');
    s.setShown(new Set([1]));
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    expect(panes(s, 1).map((m) => m.visible)).toEqual([false, false]);
  });

  it('glass goes with a part that is moved', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    const at = (): number[] => panes(s, 1).map((m) => m.matrix.elements[12]!);
    expect(at()).toEqual([0, 0]);
    s.setPreview([1], api.translation([4, 0, 0]));
    expect(at()).toEqual([4, 4]);
    s.setPreview([1], null);
    expect(at()).toEqual([0, 0]);
  });

  it('a piece of a shared sheet shows its own faces', () => {
    const uvs = (u: number): [number, number][] => [0, 1, 2, 3, 4, 5].map((k) => [u + 0.05 * (k % 3), 0.2 + 0.1 * (k % 2)]);
    const d = design([sheet(6), mesh([0, 0, 0], [2, 2, 2]), api.setFaceAttributes(1, 'all', { texIndex: 6 }), ...[0, 1, 2, 3, 4, 5].map((face) => api.setUVs({ part: 1, face }, uvs(face < 2 ? 0.1 : 0.6)))]);
    const c = listed([['Left', 6, [0, 0, 32, 64]], ['Right', 6, [32, 0, 32, 64]]]);
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-1'), 'texture');
    expect(countOf(marksOf(s, 1), SHOWS)).toBe(12);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    expect(countOf(marksOf(s, 1), SHOWS)).toBe(24);
  });

  it('a door shows in the state the view has it in', () => {
    const d0 = design([sheet(2), api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]);
    const id = d0.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const door = api.getPart(d0, id)!;
    const closed = decodeStateMeshes(door)!.meshes.find((m) => m.state === 0)!.faces;
    const two = withStateMeshes(door, [{ state: 0, faces: closed }, { state: 10, faces: boxFaces([0, 3, 0], [0.5, 6, 6]) }]);
    const both = { ...d0, parts: d0.parts.map((p) => (p.id === id ? (two as unknown as api.Part) : p)) } as api.Design;
    const d = api.applyEdits(both, [api.setPartState(id, api.DOOR_STATES.Closed), api.setFaceAttributes(id, [1], { texIndex: 2 }, { state: 10 })]).design;
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, listed([['Rest', 0], ['Trim', 2]]), 'tex-2'), 'texture');
    // Closed, no face of it shows the texture; open, one does.
    expect(countOf(marksOf(s, id), SHOWS)).toBe(0);
    s.setStatePreview(id, stateDrawing(d, id, 10));
    expect(panes(s, id).map((m) => m.visible)).toEqual([false, false]);
    const open = s.overlays.getObjectByName(`state preview ${id}`) as THREE.Mesh;
    expect(countOf(marksOn(open), SHOWS)).toBe(6);
    expect((s.overlays.getObjectByName(`glass of state preview ${id}`) as THREE.Mesh).visible).toBe(true);
    s.setStatePreview(id, null);
    expect(s.overlays.getObjectByName(`glass of state preview ${id}`)).toBeUndefined();
    expect(panes(s, id).map((m) => m.visible)).toEqual([true, true]);
  });

  it('the wireframe draws the whole ship, and a click there takes the nearest part', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    s.setDisplay({ shading: 'wireframe', xray: false, faceOrientation: false });
    expect(panes(s, 1)).toEqual([undefined, undefined]);
    expect(s.glass(1, 0)).toBe(false);
    expect(hitsAt(s, ray([20, 0, 0], [-1, 0, 0]))[0]).toBe(1);
    s.setDisplay({ shading: 'solid', xray: false, faceOrientation: false });
    expect(s.only).toBe(true);
    expect(panes(s, 1).map((m) => m.visible)).toEqual([true, true]);
    expect(hitsAt(s, ray([20, 0, 0], [-1, 0, 0]))).toEqual([2]);
  });
});

describe('lighting', () => {
  it('lighting a strip changes bytes and lines, not materials or groups', () => {
    const { d, c } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setOnly(shownIn(d, c, 'tex-2'), 'texture');
    s.setLit(lit(2, 6, [0]), 'texture');
    const m = s.object(2) as THREE.Mesh;
    const [was, geometry, groups, bytes] = [m.material, m.geometry, m.geometry.groups, m.geometry.getAttribute('onlyMark')];
    const version = (bytes as THREE.BufferAttribute).version;
    expect([countOf(marksOf(s, 2), LIT), s.litEdges]).toEqual([6, 1]);
    s.setLit(lit(2, 6, [1, 2], 3), 'texture');
    expect([countOf(marksOf(s, 2), LIT), countOf(marksOf(s, 2), SHOWS), s.litEdges]).toEqual([12, 24, 3]);
    expect(m.material).toBe(was);
    expect(m.geometry).toBe(geometry);
    expect(m.geometry.groups).toBe(groups);
    expect(m.geometry.getAttribute('onlyMark')).toBe(bytes);
    expect((bytes as THREE.BufferAttribute).version).toBe(version + 1);
    s.setLit(null, 'texture');
    expect([countOf(marksOf(s, 2), LIT), s.litEdges]).toEqual([0, 0]);
    expect(m.material).toBe(was);
  });

  it('with the whole ship shown it lights too, and afterward the parts wear what they wore', () => {
    const { d } = wallInHull();
    const s = plainScene();
    s.load(d);
    const plain = materials(s, 1)[0];
    s.setLit(lit(2, 6, [0]), 'texture');
    expect(s.only).toBe(false);
    expect([countOf(marksOf(s, 1), SHOWS), countOf(marksOf(s, 2), LIT)]).toEqual([36, 6]);
    expect(s.glass(1, 0)).toBe(false);
    s.setLit(null, 'texture');
    expect(materials(s, 1)[0]).toBe(plain);
  });

  it('the outline goes with a part that is hidden, and while it is dragged', () => {
    const { d } = wallInHull();
    const s = plainScene();
    s.load(d);
    s.setLit(lit(2, 6, [0], 4), 'texture');
    expect(s.litEdges).toBe(4);
    s.setShown(new Set([2]));
    expect(s.litEdges).toBe(0);
    s.setShown(new Set());
    expect(s.litEdges).toBe(4);
    // Another part's drag leaves it.
    s.setPreview([1], api.translation([1, 0, 0]));
    expect(s.litEdges).toBe(4);
    s.setPreview([2], api.translation([1, 0, 0]));
    expect(s.litEdges).toBe(0);
    s.setPreview([1, 2], null);
    expect(s.litEdges).toBe(4);
  });
});

describe('the open texture on the ship', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  /** The wall in its hull, with the wall's texture open. */
  const opened = () => {
    const { d, c } = wallInHull();
    const r = shipRig(d, c);
    r.texture.set('tex-2');
    return r;
  };
  const chip = (r: ReturnType<typeof opened>) => r.element.querySelector('.only-chip');

  it('where nothing shows it a click takes the nearest part, and the ship comes back', () => {
    const r = opened();
    expect(r.scene.only).toBe(true);
    const past = ray([20, 4, 0], [-1, 0, 0]);
    expect(hitsAt(r.scene, past)).toEqual([1]);
    expect(partHit(r.scene, past, NONE)!.part).toBe(1);
    r.open.picked([{ part: 1, faces: 'all', state: 'all' }]);
    expect(r.open.only).toBe(false);
    expect(r.scene.only).toBe(false);
  });

  it('Materials, another tab, a running tool and a texture dragged in show the whole ship', () => {
    const r = opened();
    // Materials and the other tabs are not Detailing; Mark, Panel Lines, Lens, the eyedropper and a drag all aim (SurfaceTools.aim).
    for (const o of [{ detailing: false }, { aiming: true }]) {
      r.set(o);
      expect(r.scene.only).toBe(false);
      expect(chip(r)!.hidden).toBe(true);
      r.set({ detailing: true, aiming: false });
      expect(r.scene.only).toBe(true);
      expect(chip(r)!.hidden).toBe(false);
    }
  });

  it('it stays as the user leaves it', () => {
    const r = opened();
    expect(chip(r)!.text()).toContain(TEXT.surface.ship.only('Trim'));
    chip(r)!.querySelector('button')!.click();
    expect(r.scene.only).toBe(false);
    r.texture.set('tex-1');
    expect(r.scene.only).toBe(false);
    r.open.only = true;
    expect(r.scene.only).toBe(true);
    expect(chip(r)!.text()).toContain(TEXT.surface.ship.only('Hull'));
  });

  it('in wireframe, which draws the whole ship, no chip says that one texture shows', () => {
    const r = opened();
    expect([chip(r)!.hidden, r.ship.showsAlone]).toEqual([false, true]);
    r.scene.setDisplay({ shading: 'wireframe', xray: false, faceOrientation: false });
    expect([chip(r)!.hidden, r.ship.showsAlone]).toEqual([true, false]);
    // A step there doesn't bring it back.
    r.ship.changed();
    expect(chip(r)!.hidden).toBe(true);
    r.scene.setDisplay({ shading: 'solid', xray: false, faceOrientation: false });
    expect([chip(r)!.hidden, r.ship.showsAlone, r.scene.only]).toEqual([false, true, true]);
  });

  it('a texture that no face shows leaves the ship whole', () => {
    const { d } = wallInHull();
    const r = shipRig(d, listed([['Hull', 1], ['Trim', 2], ['New', 5]]));
    r.texture.set('tex-3');
    expect(r.scene.only).toBe(false);
    expect(chip(r)).toBeNull();
  });

  it('a step is followed: a face laid on the texture comes out of the glass', async () => {
    const r = opened();
    expect(r.scene.glass(1, 0)).toBe(true);
    await r.host.edit('Lay', [api.setFaceAttributes(1, [0], { texIndex: 2 })]);
    expect(r.scene.only).toBe(true);
    expect(r.scene.glass(1, 0)).toBe(false);
    expect(r.scene.glass(1, 1)).toBe(true);
  });

});
