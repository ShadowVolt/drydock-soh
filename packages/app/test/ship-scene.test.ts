// SPDX-License-Identifier: MIT
// ShipScene in Node: geometry, groups and raycasting only, no WebGL.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ShipScene, alphaKindOf, drawnNormal, drawnParts, partFaces, partGeometry, type AlphaKind, type TextureSource } from '../src/renderer/view/ship-scene';
import type { DrawArrays } from '@drydock-soh/core-rs';
import { questions } from '../src/shared/questions';
import { topologyOf } from '../src/renderer/model/edit-selection';
import { VIEW_COLOURS } from '../src/renderer/theme';
import { libraryDataTexture } from '../src/renderer/view/library-textures';
import { EFFECT_INT_ATTRIBUTE, EFFECT_UV_ATTRIBUTE, PaintedMaterial } from '../src/renderer/view/painted-material';
import { effectCoverDesign } from './helpers/parity-designs';
import { SHINE_ATTRIBUTE } from '../src/renderer/view/designer-light';
const partFamily = api.partFamily;
// Test-only deep import: a real PNG for a palette slot (setPaletteSlot checks it).
import { encodePng } from '../../../tools/test/png';
// Test-only deep imports: a turret with a Gun mesh (the api's builder makes the Base state only).
import { boxFaces, decodeFaceAttr, decodeStateMeshes, decodeTurret, encodeTurret, modulesOf, withStateMeshes } from '../../../tools/test/parts';
import { viewTextures } from '../src/renderer/view/viewport';
import type { OwnTextureAnswer } from '../src/shared/library-texture';
// Test-only deep import: the hull module, to change the hull material.
import { redraw } from './helpers/redraw';

const PNG = encodePng(2, 2, new Uint8Array(12).fill(200));

/** Counts what the scene asks of it; gives a plain texture for any slot with an image. */
class FakeTextures implements TextureSource {
  asked: number[] = [];
  clears = 0;
  texture(slot: number, png: Uint8Array): THREE.Texture | null {
    this.asked.push(slot);
    return png.length > 0 ? new THREE.Texture() : null;
  }
  clear(): void {
    this.clears++;
  }
}

const v = (pos: api.Vec3, normal: api.Vec3 = [0, 0, 0]) => ({ pos: [...pos], uv: [0, 0], normal: [...normal], extra: new Uint8Array([0]) });
/** Faces with the shown slot 0 each, for partGeometry. */
const slot0 = (faces: readonly api.Face[]) => ({ faces, slots: faces.map(() => 0) });
/** The arrays that draw a list of faces. */
const arraysOf = (shown: { readonly faces: readonly api.Face[]; readonly slots: readonly number[] }): DrawArrays => questions.drawFaces(shown.faces, shown.slots);
/** By drawn corner of `faces` drawn as `a`, its welded point: a triangle (a, b, c) is drawn as (a, c, b). */
function pointsOf(faces: readonly api.Face[], a: DrawArrays): Int32Array {
  const corners = topologyOf(faces).corners;
  return Int32Array.from([...a.drawnToFace].flatMap((f, k) => {
    const [p, q, r] = corners[f]![a.drawnToTri[k]!]!;
    return [p, r, q];
  }));
}
/** One triangle face (0,0,0),(0,1,0),(1,0,0): clockwise seen from +z, so the game draws its +z side. */
function oneTriangle(): api.Face[] {
  return [{ type: 1, attr: new Uint8Array([0]), tris: [[v([0, 0, 0]), v([0, 1, 0]), v([1, 0, 0])]], edges: [] }] as unknown as api.Face[];
}

function design(edits: api.Edit[]): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'T'), edits).design;
}
const hull = (min: api.Vec3, max: api.Vec3): api.Edit => api.addPartOfType('Hull', { faces: api.box(min, max) });
const mesh = (faces: readonly api.Face[]): api.Edit => api.addPartOfType('Mesh', { faces });

/** A 16-point loft of three sections, as Task 9's tests build one. */
const ring16 = (r: number): [number, number][] => Array.from({ length: 16 }, (_, i) => [r * Math.cos((2 * Math.PI * i) / 16), r * Math.sin((2 * Math.PI * i) / 16)]);
const LOFT16: api.SectionLoftSpec = {
  frames: [
    { origin: [0, 0, 0], u: [0, 0, 1], v: [1, 0, 0], profile: ring16(1.5) },
    { origin: [0, 6, 0], u: [0, 0, 1], v: [1, 0, 0], profile: ring16(1.5) },
    { origin: [0, 10, 0], u: [0, 0, 1], v: [1, 0, 0], profile: ring16(1) },
  ],
};
/** Within 1e-4 ft on every axis. */
const near = (a: readonly number[], b: readonly number[]): boolean => a.every((x, k) => Math.abs(x - b[k]!) <= 1e-4);
/** Whether face `f` has a corner at `p`. */
const faceHasCorner = (f: api.Face, p: readonly number[]): boolean => f.tris.some((t) => t.some((c) => near(c.pos, p)));

const ray = new THREE.Raycaster();
function hits(obj: THREE.Object3D, from: api.Vec3, dir: api.Vec3): THREE.Intersection[] {
  obj.updateMatrixWorld(true);
  ray.set(new THREE.Vector3(...from), new THREE.Vector3(...dir).normalize());
  return ray.intersectObject(obj, true);
}

/** A part type's number by name. */
function typeNamed(name: string): number {
  for (let t = 0; t < 1000; t++) if (api.partTypeName(t) === name) return t;
  throw new Error(`no part type ${name}`);
}
/** The first part type of a family. */
function typeOfFamily(fam: string): number {
  for (let t = 0; t < 1000; t++) if (partFamily(t) === fam) return t;
  throw new Error(`no part type in family ${fam}`);
}
/** `d` with a copy of part `from` under id `id` and type `type` appended: the filters read only the type. */
function withForged(d: api.Design, from: number, id: number, type: number): api.Design {
  const p = api.getPart(d, from)!;
  return { ...d, parts: [...d.parts, { ...p, id, type }] } as api.Design;
}

/** Textures whose decoded alpha is known per slot (null: not decoded yet), as the browser's are once an image loads. */
class AlphaTextures extends FakeTextures {
  constructor(public kinds: Record<number, AlphaKind | null>) {
    super();
  }
  alpha(slot: number): AlphaKind | null {
    return this.kinds[slot] ?? null;
  }
}

/** A hull with palette slot 3 on every face, at face opacity `opacity`, and its materials once drawn. */
function texturedHull(tex: TextureSource, opacity = 1): { scene: ShipScene; mats: THREE.MeshLambertMaterial[] } {
  const d = design([
    api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'clear' }),
    hull([-1, -1, -1], [1, 1, 1]),
    api.setFaceAttributes(1, 'all', { texIndex: 3, opacity }),
  ]);
  const scene = new ShipScene(tex);
  scene.load(d);
  return { scene, mats: (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[] };
}

describe('palette image alpha (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-76: texel alpha <= 0.01 is discarded, else alpha = texel alpha x face opacity)', () => {
  it('alphaKindOf: all clear, partial, and opaque or cut-out', () => {
    expect(alphaKindOf(new Uint8Array([9, 9, 9, 0, 1, 1, 1, 2]))).toBe('clear');
    expect(alphaKindOf(new Uint8Array([9, 9, 9, 255, 1, 1, 1, 128]))).toBe('blend');
    expect(alphaKindOf(new Uint8Array([9, 9, 9, 255, 1, 1, 1, 255]))).toBe('opaque');
    // A cut-out (0 and 255 only) has nothing to blend: it is discarded texel by texel.
    expect(alphaKindOf(new Uint8Array([9, 9, 9, 255, 1, 1, 1, 0]))).toBe('opaque');
    expect(alphaKindOf(new Uint8Array([9, 9, 9, 3]))).toBe('blend'); // 3/255 is above 0.01
  });

  it('a fully transparent image discards every texel', () => {
    const { mats } = texturedHull(new AlphaTextures({ 3: 'clear' }));
    for (const m of mats) {
      // three discards where texel alpha x opacity < alphaTest; any texel at alpha 0 is below it.
      expect(m.alphaTest).toBeGreaterThan(0);
      expect(m.alphaTest).toBeLessThanOrEqual(0.01);
    }
  });

  it('the discard is on the texel alone: alphaTest scales with face opacity', () => {
    const { mats } = texturedHull(new AlphaTextures({ 3: 'opaque' }), 0.5);
    for (const m of mats) expect(m.alphaTest).toBeCloseTo(0.005, 9);
  });

  it('an image with partial alpha is solid on an opaque face of a hull, with its clear texels cut out', () => {
    const { mats } = texturedHull(new AlphaTextures({ 3: 'blend' }));
    for (const m of mats) expect([m.transparent, m.depthWrite, m.alphaTest > 0]).toEqual([false, true, true]);
  });

  it('on a Decal part it is blended, though its faces are opaque', () => {
    const d = design([api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'mark' }), api.addPartOfType('Decal', { faces: api.box([-1, -1, -1], [1, 1, 1]) }), api.setFaceAttributes(1, 'all', { texIndex: 3 })]);
    const scene = new ShipScene(new AlphaTextures({ 3: 'blend' }));
    scene.load(d);
    for (const m of (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[]) expect([m.transparent, m.depthWrite, m.polygonOffset]).toEqual([true, false, true]);
  });

  it('a face of less than full opacity is blended at texel alpha x face opacity, without writing depth', () => {
    const { mats } = texturedHull(new AlphaTextures({ 3: 'blend' }), 0.5);
    for (const m of mats) {
      expect(m.transparent).toBe(true);
      expect(m.depthWrite).toBe(false);
      expect(m.opacity).toBe(0.5);
      expect(m.alphaTest).toBeGreaterThan(0);
    }
  });

  it('an opaque image is drawn as before: solid, writing depth', () => {
    const { mats } = texturedHull(new AlphaTextures({ 3: 'opaque' }));
    for (const m of mats) {
      expect(m.transparent).toBe(false);
      expect(m.depthWrite).toBe(true);
      expect(m.opacity).toBe(1);
    }
  });

  it('an image not decoded yet is drawn solid on a decal, and refreshAlpha picks up what the decode found', () => {
    const tex = new AlphaTextures({});
    const scene = new ShipScene(tex);
    scene.load(design([api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'mark' }), api.addPartOfType('Decal', { faces: api.box([-1, -1, -1], [1, 1, 1]) }), api.setFaceAttributes(1, 'all', { texIndex: 3 })]));
    const mats = (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    expect(mats[0]!.transparent).toBe(false);
    tex.kinds[3] = 'blend';
    scene.refreshAlpha();
    expect(mats[0]!.transparent).toBe(true);
    expect(mats[0]!.depthWrite).toBe(false);
    tex.kinds[3] = 'opaque';
    scene.refreshAlpha();
    expect(mats[0]!.transparent).toBe(false);
    expect(mats[0]!.depthWrite).toBe(true);
  });

  it('a face with no image in its slot is not tested for alpha', () => {
    const scene = new ShipScene(new AlphaTextures({}));
    scene.load(design([hull([-1, -1, -1], [1, 1, 1])]));
    for (const m of (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[]) expect(m.alphaTest).toBe(0);
  });
});

describe('ShipScene', () => {
  it('clipPlanes gives what setClipPlanes set, none at first', () => {
    const scene = new ShipScene(new AlphaTextures({}));
    expect(scene.clipPlanes()).toEqual([]);
    const p = new THREE.Plane(new THREE.Vector3(0, 0, 1), -2);
    scene.setClipPlanes([p]);
    expect(scene.clipPlanes()).toEqual([p]);
  });

  it('draws the side the game draws, as the game culls', () => {
    const d = design([mesh(oneTriangle())]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(hits(scene.root, [0.2, 0.2, 5], [0, 0, -1]).length).toBe(1);
    expect(hits(scene.root, [0.2, 0.2, -5], [0, 0, 1]).length).toBe(0);
    // The built triangle winds counter-clockwise seen from +z, Three's front.
    const { geometry } = partGeometry(arraysOf(slot0(oneTriangle())));
    const p = geometry.getAttribute('position');
    const a = new THREE.Vector3().fromBufferAttribute(p, 0), b = new THREE.Vector3().fromBufferAttribute(p, 1), c = new THREE.Vector3().fromBufferAttribute(p, 2);
    expect(b.clone().sub(a).cross(c.clone().sub(a)).z).toBeGreaterThan(0);
    // A zero stored normal becomes the flat normal of the drawn side.
    const n = geometry.getAttribute('normal');
    expect([n.getX(0), n.getY(0), n.getZ(0)]).toEqual([0, 0, 1]);
  });

  it('winding decides, not the stored normals', () => {
    // The same triangle with its stored normals pointing -z: still drawn from +z only.
    const faces = oneTriangle();
    for (const t of (faces[0] as unknown as { tris: { normal: number[] }[][] }).tris) for (const x of t) x.normal = [0, 0, -1];
    const scene = new ShipScene(new FakeTextures());
    scene.load(design([mesh(faces)]));
    expect(hits(scene.root, [0.2, 0.2, 5], [0, 0, -1]).length).toBe(1);
    expect(hits(scene.root, [0.2, 0.2, -5], [0, 0, 1]).length).toBe(0);
    // ...and the stored normal is passed through for lighting.
    const { geometry } = partGeometry(arraysOf(slot0(faces)));
    expect(geometry.getAttribute('normal').getZ(0)).toBe(-1);
  });

  it('a closed box is seen from outside and is empty from inside', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(design([hull([-1, -1, -1], [1, 1, 1])]));
    for (const dir of [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] as api.Vec3[]) {
      // Off the diagonals, so a ray doesn't meet a quad's two triangles on their shared edge.
      const from = dir.map((x, i) => (x !== 0 ? -5 * x : [0.1, 0.3, 0.2][i]!)) as unknown as api.Vec3;
      expect(hits(scene.root, from, dir).length, `outside, looking ${dir}`).toBe(1);
      expect(hits(scene.root, [0.1, 0.05, 0.02], dir).length, `inside, looking ${dir}`).toBe(0);
    }
  });

  it('voids, barriers and walk paths are left out; a duplicate id draws once', () => {
    let d = design([hull([-1, -1, -1], [1, 1, 1])]);
    d = withForged(d, 1, 2, typeNamed('RoomVoid'));
    d = withForged(d, 1, 3, typeOfFamily('barrier'));
    d = withForged(d, 1, 4, typeOfFamily('path'));
    d = withForged(d, 1, 5, typeOfFamily('fence'));
    // A second part under id 1: the game holds the last one.
    d = withForged(d, 1, 1, typeNamed('Hull'));
    const held = api.getPart(d, 1);
    const drawn = drawnParts(d);
    expect(drawn.map((p) => p.id)).toEqual([1]);
    expect(drawn[0]).toBe(held);
    // The scene asks the core, which takes only parts that a file can hold: here each is one of its own type.
    const box = { faces: api.box([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]) };
    d = design([hull([-1, -1, -1], [1, 1, 1]), api.addPartOfType('RoomVoid', box), api.addPartOfType('Barrier', box), api.addPartOfType('WalkPath', { from: [0, 0, 0], to: [1, 0, 0] } as never)]);
    expect(d.parts.map((p) => partFamily(p.type))).toEqual([partFamily(typeNamed('Hull')), 'void', 'barrier', 'path']);
    d = withForged(d, 1, 1, typeNamed('Hull'));
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(scene.ids()).toEqual([1]);
    let meshes = 0;
    scene.root.traverse((o) => { if ((o as THREE.Mesh).isMesh) meshes++; });
    expect(meshes).toBe(1);
  });

  it("what the game's designer leaves out is left out: old-style consoles and jigs; icon parts and posts are drawn", () => {
    let d = design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]);
    let id = 10;
    for (const fam of ['icon', 'console', 'post']) d = withForged(d, 1, id++, typeOfFamily(fam));
    for (const name of ['DoorJig', 'WindowJig', 'LaunchTubeJig', 'CuttingJig', 'DecalJig', 'Site', 'BuildZone']) d = withForged(d, 1, id++, typeNamed(name));
    expect(drawnParts(d).map((p) => api.partTypeName(p.type))).toEqual(['Hull', 'Mesh', api.partTypeName(typeOfFamily('icon')), api.partTypeName(typeOfFamily('post'))]);
  });

  it("an element preview draws each drawn vertex at its welded point's new place, and null puts the part's own back", () => {
    const d = design([hull([-1, -1, -1], [1, 1, 1])]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const mesh = scene.object(1) as THREE.Mesh;
    const attr = mesh.geometry.getAttribute('position') as THREE.BufferAttribute;
    const own = Float32Array.from(attr.array as Float32Array);
    const maps = scene.drawnMaps(1)!;
    const t = topologyOf(api.getPart(d, 1)!.faces);
    // Every welded point 1 ft up in z.
    const moved = new Float32Array(3 * t.points.length);
    t.points.forEach((p, i) => moved.set([p[0], p[1], p[2] + 1], 3 * i));
    scene.setElementPreview(1, moved);
    const a = attr.array as Float32Array;
    for (let v = 0; v < a.length / 3; v++) {
      const p = t.points[maps.drawnToPoint[v]!]!;
      expect([a[3 * v], a[3 * v + 1], a[3 * v + 2]]).toEqual([p[0], p[1], p[2] + 1]);
    }
    expect(attr.version).toBeGreaterThan(0);
    expect(scene.boxOf([1])!.max[2]).toBeCloseTo(2, 6);
    scene.setElementPreview(1, null);
    expect(Float32Array.from(attr.array as Float32Array)).toEqual(own);
    expect(scene.boxOf([1])!.max[2]).toBeCloseTo(1, 6);
    // A part not drawn, or a second null, does nothing.
    scene.setElementPreview(9, moved);
    scene.setElementPreview(1, null);
    expect(Float32Array.from(attr.array as Float32Array)).toEqual(own);
  });

  it('an edit rebuilds only the parts it changed', () => {
    const d1 = design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d1);
    const before1 = scene.object(1), before2 = scene.object(2);
    const { design: d2, change } = api.applyEdit(d1, api.transformParts([1], api.translation([5, 0, 0])));
    expect(change).toMatchObject({ kind: 'parts', changed: [1] });
    const r = redraw(scene, d2);
    expect(r).toEqual({ rebuilt: [1], removed: [] });
    expect(scene.object(1)).not.toBe(before1);
    expect(scene.object(2)).toBe(before2);
    expect(scene.boxOf([1])!.min[0]).toBeCloseTo(4, 6);
    // Added and removed.
    const { design: d3 } = api.applyEdits(d2, [api.deletePart(2), mesh(api.box([7, 7, 7], [8, 8, 8]))]);
    const added = d3.parts.map((p) => p.id).filter((x) => x !== 1);
    const r2 = redraw(scene, d3);
    // The new part may take the deleted one's number: it is then the same id, drawn anew.
    expect(r2).toEqual({ rebuilt: added, removed: added.includes(2) ? [] : [2] });
    expect(scene.object(2) === null || added.includes(2)).toBe(true);
    expect(scene.ids().sort()).toEqual([1, ...added].sort());
  });

  it('a palette image change keeps the shapes and drops cached textures', () => {
    const tex = new FakeTextures();
    const d1 = design([hull([-1, -1, -1], [1, 1, 1])]);
    const scene = new ShipScene(tex);
    scene.load(d1);
    const before = scene.object(1);
    const { design: d2, change } = api.applyEdit(d1, api.setPaletteSlot(0, { texLibId: 0, image: PNG, imageName: 'grey' }));
    expect(change.kind).toBe('design');
    const clears = tex.clears;
    const r = redraw(scene, d2);
    expect(tex.clears).toBe(clears + 1);
    expect(r).toEqual({ rebuilt: [], removed: [] });
    expect(scene.object(1)).toBe(before);
  });

  it('a UV edit that moves a pin keeps the decoded textures', () => {
    const tex = new FakeTextures();
    const d1 = design([hull([-1, -1, -1], [1, 1, 1]), mesh(oneTriangle())]);
    const scene = new ShipScene(tex);
    scene.load(d1);
    const [hullObj, meshObj] = [scene.object(1), scene.object(2)];
    // A pin on the triangle's corner at the origin; the step moves the triangle's UVs, so the pin moves with them.
    const c = { ...api.EMPTY_COMPANION, surface: { ...api.surfaceOf(d1, api.EMPTY_COMPANION), uvPins: [{ part: 2, at: [0, 0, 0] as api.Vec3, uv: [0, 0] as [number, number], layer: 'base' as const }] } } as api.Companion;
    const cmd = api.commandOf(api.transformUV([{ part: 2, faces: [0] }], { offset: [0.25, 0.25] }));
    const r = cmd.run(d1 as never, c as never);
    expect(cmd.companion!(c as never, r.design, c as never).surface!.uvPins![0]!.uv).not.toEqual([0, 0]);
    const clears = tex.clears;
    const out = redraw(scene, r.design as never);
    expect(tex.clears).toBe(clears);
    expect(out).toEqual({ rebuilt: [2], removed: [] });
    expect(scene.object(1)).toBe(hullObj);
    expect(scene.object(2)).not.toBe(meshObj);
  });

  it('faces with a texture slot that has an image use it; others are grey', () => {
    const tex = new FakeTextures();
    const d = design([
      api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'grey' }),
      hull([-1, -1, -1], [1, 1, 1]),
      mesh(api.box([2, 2, 2], [3, 3, 3])),
      api.setFaceAttributes(1, 'all', { texIndex: 3 }),
      api.setFaceAttributes(2, 'all', { texIndex: 5 }),
    ]);
    expect(api.shownFaces(d, 1)!.slots[0]).toBe(3);
    expect(questions.drawFaces([api.facesOf(d, 1)[0]!], [3]).groups[0]).toMatchObject({ slot: 3, opacity: 1, glow: 0, effect: 0 });
    const scene = new ShipScene(tex);
    scene.load(d);
    const matOf = (id: number) => {
      const m = scene.object(id) as THREE.Mesh;
      return (Array.isArray(m.material) ? m.material : [m.material]) as THREE.MeshLambertMaterial[];
    };
    for (const m of matOf(1)) {
      expect(m.map).toBeInstanceOf(THREE.Texture);
      expect(m.map!.wrapS).toBe(THREE.RepeatWrapping);
      expect(m.map!.wrapT).toBe(THREE.RepeatWrapping);
      expect(m.map!.colorSpace).toBe(THREE.SRGBColorSpace);
      expect(m.side).toBe(THREE.FrontSide);
    }
    for (const m of matOf(2)) {
      expect(m.map).toBeNull();
      expect('#' + m.color.getHexString(THREE.SRGBColorSpace)).toBe('#9aa0a6');
    }
    expect(tex.asked).toContain(3);
    expect(tex.asked).not.toContain(5);
  });

  it('see-through and glowing faces', () => {
    const d = design([
      hull([-1, -1, -1], [1, 1, 1]),
      api.setFaceAttributes(1, [0], { opacity: 0.5 }),
      api.setFaceAttributes(1, [1], { selfIllumination: 0.5 }),
    ]);
    const faces = api.facesOf(d, 1);
    expect(questions.drawFaces([faces[0]!], [0]).groups[0]).toMatchObject({ slot: 0, opacity: 0.5, glow: 0, effect: 0 });
    expect(decodeFaceAttr(faces[1]!.attr as Uint8Array).selfIllumination).toBe(0.5);
    const { geometry, looks } = partGeometry(arraysOf(api.shownFaces(d, 1)!));
    // One group per look: plain, see-through, glowing.
    expect(looks.length).toBe(3);
    expect(geometry.groups.length).toBe(3);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const mats = (scene.object(1) as THREE.Mesh).material as PaintedMaterial[];
    const clear = mats.find((m) => m.opacity === 0.5)!;
    expect(clear.transparent).toBe(true);
    expect(clear.depthWrite).toBe(false);
    const glowing = mats.find((m) => m.selfIllumination > 0)!;
    const plain = mats.find((m) => m !== clear && m !== glowing)!;
    expect(plain.transparent).toBe(false);
    expect(plain.selfIllumination).toBe(0);
    // The self-illumination, which lifts the light toward white in the shader (game-light.ts); no emissive.
    expect(glowing.selfIllumination).toBe(0.5);
    expect(mats.every((m) => m.emissive.getHex() === 0 && m.emissiveMap === null)).toBe(true);
  });

  it('setPreview moves the drawn part and null puts it back', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]));
    // Row-major: a move of +10 in x sits in the last column of the first row.
    scene.setPreview([1], [1, 0, 0, 10, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
    expect(scene.boxOf([1])!.min[0]).toBeCloseTo(9, 6);
    expect(scene.boxOf([2])!.min[0]).toBeCloseTo(2, 6);
    expect(hits(scene.root, [10.1, 0.3, 5], [0, 0, -1]).length).toBe(1);
    scene.setPreview([1], null);
    expect(scene.boxOf([1])!.min[0]).toBeCloseTo(-1, 6);
  });

  it('setPreview takes a matrix per part: each part moved by its own', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]));
    scene.setPreview([1, 2], (id) => api.translation([id === 1 ? 10 : 0, id === 2 ? 20 : 0, 0]));
    expect(scene.boxOf([1])!.min[0]).toBeCloseTo(9, 6);
    expect(scene.boxOf([2])!.min[1]).toBeCloseTo(22, 6);
    scene.setPreview([1, 2], null);
    expect(scene.boxOf([2])!.min[1]).toBeCloseTo(2, 6);
  });

  it('hideParts hides the listed parts, keeps them hidden when they are drawn again, and null shows them all', () => {
    const d1 = design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d1);
    scene.hideParts([1]);
    expect(scene.object(1)!.visible).toBe(false);
    expect(scene.object(2)!.visible).toBe(true);
    const { design: d2 } = api.applyEdit(d1, api.transformParts([1], api.translation([0, 0, 0.5])));
    redraw(scene, d2);
    expect(scene.object(1)!.visible).toBe(false);
    scene.hideParts(null);
    expect(scene.object(1)!.visible).toBe(true);
    expect(scene.object(2)!.visible).toBe(true);
  });

  it("setStatePreview hides the part's mesh and draws the state in the overlays; null restores it; a rebuild of the part drops the preview", () => {
    const d0 = design([hull([-20, -20, -1], [20, 20, 0]), api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]);
    const id = d0.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const door = api.getPart(d0, id)!;
    const closed = decodeStateMeshes(door)!.meshes.find((m) => m.state === 0)!.faces;
    const moved = withStateMeshes(door, [{ state: 0, faces: closed }, { state: 10, faces: boxFaces([0, 3, 0], [0.5, 6, 6]) }]);
    const d1 = { ...d0, parts: d0.parts.map((p) => (p.id === id ? (moved as unknown as api.Part) : p)) } as api.Design;
    const d = api.applyEdit(d1, api.setPartState(id, api.DOOR_STATES.Closed)).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const own = scene.object(id)!;
    expect(own.visible).toBe(true);
    expect(scene.statePreviewBox()).toBeNull();
    const plane = new THREE.Plane(new THREE.Vector3(0, 0, -1), 4);
    scene.setClipPlanes([plane]);
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 10));
    expect(own.visible).toBe(false);
    // The Open state is drawn in the overlays, not the ship: picking and the offscreen passes never meet it.
    expect(scene.root.getObjectByName(`state preview ${id}`)).toBeUndefined();
    const drawn = scene.overlays.getObjectByName(`state preview ${id}`) as THREE.Mesh;
    expect(drawn).toBeDefined();
    const box = scene.statePreviewBox()!;
    expect(box.min[1]).toBeCloseTo(3, 5);
    expect(box.max[1]).toBeCloseTo(6, 5);
    // With the part's own look materials, so a cut or clipping box clips it as it clips the ship.
    const mats = (drawn.material as THREE.Material[]);
    expect(mats.every((m) => m.clippingPlanes?.includes(plane))).toBe(true);
    // No collision box of its own: the door marks draw the one box (door-marks.test.ts).
    const lines: THREE.Object3D[] = [];
    scene.overlays.traverse((o) => void (o instanceof THREE.LineSegments && (o.material as THREE.Material) instanceof THREE.LineDashedMaterial && lines.push(o)));
    expect(lines).toEqual([]);
    // A stored empty state: the part stays hidden and nothing is drawn in its place.
    scene.setStatePreview(id, arraysOf({ faces: [], slots: [] }));
    expect(own.visible).toBe(false);
    expect(scene.statePreviewBox()).toBeNull();
    // Null puts the part back and takes the overlay away.
    scene.setStatePreview(id, null);
    expect(own.visible).toBe(true);
    expect(scene.overlays.getObjectByName(`state preview ${id}`)).toBeUndefined();
    // A rebuild of the part (a step on it) drops the preview: the new mesh is shown, nothing in the overlays.
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 10));
    const { design: d2 } = api.applyEdit(d, api.transformParts([id], api.translation([0, 0, 0.5])));
    redraw(scene, d2);
    expect(scene.object(id)!.visible).toBe(true);
    expect(scene.statePreviewBox()).toBeNull();
    expect(scene.overlays.getObjectByName(`state preview ${id}`)).toBeUndefined();
  });

  it('the state preview is drawn in the display mode, as the part is: Wireframe, X-Ray, and Face Orientation showing a reversed state red', () => {
    const d0 = design([api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]);
    const id = d0.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const door = api.getPart(d0, id)!;
    const closed = decodeStateMeshes(door)!.meshes.find((m) => m.state === 0)!.faces;
    // Open built inside out: its faces wound the other way, so the game shows their backs.
    const reversed = api.reverseFacing(boxFaces([0, 3, 0], [0.5, 6, 6]));
    const moved = withStateMeshes(door, [{ state: 0, faces: closed }, { state: 10, faces: reversed as unknown as typeof closed }]);
    const d1 = { ...d0, parts: d0.parts.map((p) => (p.id === id ? (moved as unknown as api.Part) : p)) } as api.Design;
    const d = api.applyEdit(d1, api.setPartState(id, api.DOOR_STATES.Closed)).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const own = scene.object(id) as THREE.Mesh;
    const drawn = (): THREE.Mesh => scene.overlays.getObjectByName(`state preview ${id}`) as THREE.Mesh;
    const mats = (m: THREE.Mesh): THREE.Material[] => (Array.isArray(m.material) ? m.material : [m.material]);
    const extra = (name: string): THREE.Object3D | undefined => scene.overlays.getObjectByName(`${name} of state preview ${id}`);
    const show = () => scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 10));

    // X-Ray set first, then the preview: its faces see-through on both sides, as the part's own are.
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    const ownXray = mats(own)[0]!;
    expect(ownXray.transparent && ownXray.side === THREE.DoubleSide).toBe(true);
    show();
    for (const m of mats(drawn())) {
      expect(m.side).toBe(THREE.DoubleSide);
      expect(m.transparent).toBe(true);
      expect(m.depthWrite).toBe(false);
    }
    // Wireframe set while the preview shows: its faces draw nothing and its edges are drawn as lines.
    scene.setDisplay({ shading: 'wireframe', xray: false, faceOrientation: false });
    for (const m of mats(drawn())) expect((m as THREE.MeshBasicMaterial).colorWrite).toBe(false);
    const wire = extra('wire') as THREE.LineSegments;
    expect(wire).toBeDefined();
    expect(((wire.material as THREE.LineBasicMaterial).color.getHex())).toBe(VIEW_COLOURS.part);
    expect(wire.geometry.getAttribute('position').count).toBeGreaterThanOrEqual(24);
    // Face Orientation: the backs of the state's faces drawn in the back-face colour, so the reversed Open shows red.
    scene.setDisplay({ shading: 'solid', xray: false, faceOrientation: true });
    expect(extra('wire')).toBeUndefined();
    const back = extra('back') as THREE.Mesh;
    expect(back).toBeDefined();
    expect(back.geometry).toBe(drawn().geometry);
    for (const m of mats(back)) {
      expect((m as THREE.MeshBasicMaterial).color.getHex()).toBe(VIEW_COLOURS.backFace);
      expect(m.side).toBe(THREE.BackSide);
    }
    // Seen from outside, the reversed Open's near side turns its back to the eye: what the back-face mesh draws red.
    const ray = new THREE.Raycaster(new THREE.Vector3(-5, 4.5, 3), new THREE.Vector3(1, 0, 0));
    const sideOf = (side: THREE.Side) => new THREE.Mesh(back.geometry, new THREE.MeshBasicMaterial({ side }));
    expect(ray.intersectObject(sideOf(THREE.BackSide))[0]!.distance).toBeCloseTo(5, 5);
    expect(ray.intersectObject(sideOf(THREE.FrontSide))[0]!.distance).toBeCloseTo(5.5, 5);
    // Back to solid: the look materials, no extras.
    scene.setDisplay({ shading: 'solid', xray: false, faceOrientation: false });
    expect(extra('back')).toBeUndefined();
    for (const m of mats(drawn())) expect(m.side).toBe(THREE.FrontSide);
    scene.setStatePreview(id, null);
    expect(scene.overlays.getObjectByName(`door preview ${id}`)).toBeUndefined();
  });

  it("an X-Ray state preview takes X-Ray's new copies when a texture's alpha becomes known, as the part does", () => {
    const d0 = design([api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]);
    const id = d0.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const d = api.applyEdit(d0, api.setPartState(id, api.DOOR_STATES.Closed)).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    // The Closed state, drawn with the same looks as the part's own mesh.
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 0));
    const own = scene.object(id) as THREE.Mesh;
    const first = (m: THREE.Mesh): THREE.Material => (Array.isArray(m.material) ? m.material[0]! : m.material);
    const drawn = (): THREE.Mesh => scene.overlays.getObjectByName(`state preview ${id}`) as THREE.Mesh;
    expect(first(drawn())).toBe(first(own));
    const before = first(own);
    scene.refreshAlpha();
    expect(first(own)).not.toBe(before);
    expect(first(drawn())).toBe(first(own));
  });

  it('a design loaded afresh shows every part: ids hidden for the last design hide nothing in the next', () => {
    const d = design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    scene.hideParts([1]);
    scene.load(d);
    expect(scene.object(1)!.visible).toBe(true);
  });

  it('boxes: of some parts, of all, and the frame box of hulls and rooms', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(design([mesh(api.box([2, 2, 2], [3, 3, 3]))]));
    // No hull or room: the frame box is every part's.
    expect(scene.frameBox()).toEqual({ min: [2, 2, 2], max: [3, 3, 3] });
    scene.load(design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]));
    expect(scene.boxOf()).toEqual({ min: [-1, -1, -1], max: [3, 3, 3] });
    expect(scene.frameBox()).toEqual({ min: [-1, -1, -1], max: [1, 1, 1] });
    expect(scene.boxOf([])).toBeNull();
    expect(scene.boxOf([99])).toBeNull();
  });

  it('partFaces is what core says the game shows: the faces and their shown slots, none own or lit for a hull', () => {
    const d = design([hull([-1, -1, -1], [1, 1, 1])]);
    const shown = api.shownFaces(d, 1)!;
    expect(partFaces(d, api.getPart(d, 1)!)).toEqual({ ...shown, own: shown.faces.map(() => false), lit: shown.faces.map(() => false) });
  });

  it('omitted parts are left out; a Sketch is drawn with its palette faces until its image comes', () => {
    let d = design([hull([-1, -1, -1], [1, 1, 1]), mesh(api.box([2, 2, 2], [3, 3, 3]))]);
    // The header's omit bit (BIT_OMIT 0x04).
    const p = api.getPart(d, 2)!;
    d = { ...d, parts: d.parts.map((q) => (q.id === 2 ? { ...p, header: { ...p.header, bits: p.header.bits | 0x04 } } : q)) } as api.Design;
    d = api.applyEdit(d, api.addPartOfType('Sketch', { at: [0, 0, 1.02], facing: [0, 0, 1], size: [1, 1], up: [0, 1, 0] } as never)).design;
    expect(drawnParts(d).map((q) => q.id)).toEqual([1, 3]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(scene.ids()).toEqual([1, 3]);
  });

  it('a turret stored in its Base state is drawn with its Gun', () => {
    const d0 = design([api.addPartOfType('Turret', { faces: api.box([0, 0, 0], [1, 1, 1]) })]);
    const t = api.getPart(d0, 1)!;
    const both = withStateMeshes(t as never, [...decodeStateMeshes(t as never)!.meshes, { state: 1, faces: boxFaces([0, 0, 2], [1, 1, 3]) }]);
    expect(decodeStateMeshes(both)!.current).toBe(0);
    const d = { ...d0, parts: d0.parts.map((p) => (p.id === 1 ? (both as unknown as api.Part) : p)) } as api.Design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(scene.boxOf([1])).toEqual({ min: [0, 0, 0], max: [1, 1, 3] });
    // 12 triangles each for the Base and the Gun box.
    expect((scene.object(1) as THREE.Mesh).geometry.getAttribute('position').count).toBe(72);
  });

  it('a face with texture index 15 uses slot 14, as the game shows it', () => {
    const tex = new FakeTextures();
    const d = design([
      api.setPaletteSlot(14, { texLibId: 0, image: PNG, imageName: 'grey' }),
      hull([-1, -1, -1], [1, 1, 1]),
      api.setFaceAttributes(1, 'all', { texIndex: 15 }),
    ]);
    const scene = new ShipScene(tex);
    scene.load(d);
    const mats = [(scene.object(1) as THREE.Mesh).material].flat() as THREE.MeshLambertMaterial[];
    for (const m of mats) expect(m.map).toBeInstanceOf(THREE.Texture);
    expect(tex.asked).toEqual([14]);
  });

  it('problem markers are drawn over the ship, sized per point, and cleared by an empty list', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.setMarkers([[40, 0, 0], [0, 5, 0]]);
    expect(scene.markerPoints()).toEqual([[40, 0, 0], [0, 5, 0]]);
    expect(scene.overlays.children.length).toBe(1);
    scene.sizeMarkers((p) => (p[0] === 40 ? 2 : 1));
    const [far, near] = scene.overlays.children[0]!.children;
    expect(far!.scale.x).toBeCloseTo(2 * near!.scale.x, 9);
    scene.setMarkers([]);
    expect(scene.markerPoints()).toEqual([]);
    expect(scene.overlays.children.length).toBe(0);
    scene.dispose();
  });

  it('an empty design draws nothing and has no box', () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(api.newDesign('spacecraft', 'Empty'));
    expect(scene.ids()).toEqual([]);
    expect(scene.root.children.length).toBe(0);
    expect(scene.overlays.children.length).toBe(0);
    expect(scene.boxOf()).toBeNull();
    expect(scene.frameBox()).toBeNull();
    scene.dispose();
  });

  it("the drawn side's normal is one function, and the scene's geometry still uses it", () => {
    expect(drawnNormal([0, 0, 0], [1, 0, 0], [0, 1, 0])).toEqual([0, 0, -1]); // clockwise seen from below: the game's winding
    const { geometry } = partGeometry(arraysOf(slot0(oneTriangle()))); // (0,0,0),(0,1,0),(1,0,0): the +z side is drawn
    const n = geometry.getAttribute('normal');
    expect([n.getX(0), n.getY(0), n.getZ(0)]).toEqual([0, 0, 1]);
    expect(drawnNormal([0, 0, 0], [0, 1, 0], [1, 0, 0])).toEqual([0, 0, 1]);
  });

  it('the drawn maps lead each drawn vertex to its welded point and each drawn triangle to its face', () => {
    const faces = api.sectionLoft(LOFT16) as api.Face[];
    // Faces on two slots by turns, so the drawn buffer (grouped by look) is not in stored order.
    const a = arraysOf({ faces, slots: faces.map((_, i) => i % 2) });
    const { geometry, maps } = partGeometry(a, { toPoint: () => pointsOf(faces, a) });
    const t = api.meshTopology(faces);
    const pos = geometry.getAttribute('position');
    expect(maps.drawnToPoint.length).toBe(pos.count);
    expect(maps.drawnToFace.length).toBe(pos.count / 3);
    for (let v = 0; v < pos.count; v++) expect(near([pos.getX(v), pos.getY(v), pos.getZ(v)], t.points[maps.drawnToPoint[v]!]!), `vertex ${v}`).toBe(true);
    for (let tri = 0; tri < pos.count / 3; tri++) {
      expect(faceHasCorner(faces[maps.drawnToFace[tri]!]!, [pos.getX(3 * tri), pos.getY(3 * tri), pos.getZ(3 * tri)]), `triangle ${tri}`).toBe(true);
    }
    // The buffer really is out of stored order: the first drawn triangle of the second group is a slot-1 face.
    expect(geometry.groups.length).toBe(2);
    expect(maps.drawnToFace[geometry.groups[1]!.start / 3]! % 2).toBe(1);
  });

  it("drawnMaps gives a drawn part's maps, built once per part object, and null for a part not drawn", () => {
    const scene = new ShipScene(new FakeTextures());
    const d = design([api.addPartOfType('Hull', { faces: api.sectionLoft(LOFT16) })]);
    scene.load(d);
    const m = scene.drawnMaps(1);
    expect(m).not.toBeNull();
    expect(scene.drawnMaps(1)).toBe(m);
    expect(m!.drawnToFace.length).toBe((scene.object(1) as THREE.Mesh).geometry.getAttribute('position').count / 3);
    expect(scene.drawnMaps(99)).toBeNull();
    scene.dispose();
  });

  it("edit mode's hidden faces aren't drawn, and the passes see through them; drawn whole again with none", () => {
    const d = design([api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) })]);
    const id = d.parts[0]!.id;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const obj = scene.object(id) as THREE.Mesh;
    const maps = scene.drawnMaps(id)!;
    const groups = obj.geometry.groups.map((g) => ({ ...g }));
    const looks = (obj.material as THREE.Material[]).length;
    // The box's top face (all corners at z = 2) hidden.
    const faces = api.getPart(d, id)!.faces;
    const top = faces.findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 2)));
    scene.setHiddenFaces(id, new Set([top]));
    const mats = obj.material as THREE.Material[];
    expect(mats.length).toBe(looks + 1);
    expect(mats[looks]!.visible).toBe(false);
    expect(scene.seesThrough(id, looks)).toBe(true);
    expect(scene.seesThrough(id, 0)).toBe(false);
    // Every drawn triangle of the top face, and only those, is in the drawn-nothing group.
    for (const g of obj.geometry.groups) {
      for (let v = g.start; v < g.start + g.count; v += 3) expect(maps.drawnToFace[v / 3] === top, `${v}`).toBe(g.materialIndex === looks);
    }
    expect(obj.geometry.groups.reduce((n, g) => n + g.count, 0)).toBe(obj.geometry.getAttribute('position').count);
    scene.setHiddenFaces(id, null);
    expect(obj.geometry.groups).toEqual(groups);
    expect((obj.material as THREE.Material[]).length).toBe(looks);
    scene.dispose();
  });
});

// The game mixes each face's paint over its texel in the fragment shader: mix(texel, paint.rgb, paint.a)
// (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-81), paint as core's facePaint gives it.
describe('face paint, mixed over the texture as the game mixes it', () => {
  const RED = { spec: 1, a: 65535, r: 65535, g: 0, b: 0, pad: 0 };
  const HALF_GREEN = { spec: 1, a: 32768, r: 0, g: 65535, b: 0, pad: 0 };
  /** A textured hull: face 0 full red paint, face 1 themed (exterior primary) at half alpha, face 2 half green, the rest bare. */
  const painted = (): api.Design =>
    design([
      api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'grey' }),
      hull([-1, -1, -1], [1, 1, 1]),
      api.setFaceAttributes(1, 'all', { texIndex: 3 }),
      api.setFaceAttributes(1, [0], { paint: RED }),
      api.setFaceAttributes(1, [1], { colorTheme: 0, paint: HALF_GREEN }),
      api.setFaceAttributes(1, [2], { paint: HALF_GREEN }),
    ]);

  it("each drawn vertex carries its face's paint (core's facePaint), and paint splits no look", () => {
    const d = painted();
    const faces = api.facesOf(d, 1);
    const { geometry, looks, maps } = partGeometry(arraysOf(api.shownFaces(d, 1)!));
    expect(looks.length).toBe(1);
    const paint = geometry.getAttribute('paint');
    expect(paint).toBeDefined();
    expect(paint.itemSize).toBe(4);
    expect(paint.count).toBe(geometry.getAttribute('position').count);
    for (let v = 0; v < paint.count; v++) {
      const want = api.facePaint(faces[maps.drawnToFace[Math.floor(v / 3)]!]!);
      expect([paint.getX(v), paint.getY(v), paint.getZ(v), paint.getW(v)].map((x, k) => Math.abs(x - want[k]!) < 1e-6), `vertex ${v}`).toEqual([true, true, true, true]);
    }
    // The three kinds are there: full red, the theme's color (the game designer's blue) at half, green at half, and none.
    const seen = new Set<string>();
    for (let v = 0; v < paint.count; v++) seen.add([paint.getX(v), paint.getY(v), paint.getZ(v), paint.getW(v)].map((x) => x.toFixed(3)).join(','));
    expect([...seen].sort()).toEqual(['0.000,0.000,0.000,0.000', '0.000,1.000,0.000,0.500', '0.098,0.212,0.502,0.500', '1.000,0.000,0.000,1.000']);
  });

  /** The shaders three would build for material `m`, after its onBeforeCompile. */
  function compiled(m: THREE.Material): { vertexShader: string; fragmentShader: string } {
    const lib = THREE.ShaderLib.lambert;
    const shader = { vertexShader: lib.vertexShader, fragmentShader: lib.fragmentShader, uniforms: THREE.UniformsUtils.clone(lib.uniforms), defines: {} };
    m.onBeforeCompile(shader as never, null as never);
    return shader;
  }

  it("every look material mixes the paint over the texel in the game's (sRGB) values, and lights and glows the result", () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(painted());
    const mats = (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    for (const m of mats) {
      const { vertexShader: vs, fragmentShader: fs } = compiled(m);
      expect(vs).toMatch(/attribute vec4 paint;/);
      expect(vs).toMatch(/vPaint = paint;/);
      // After the texel is taken (map_fragment) and before the alpha test and lighting: mix(texel, paint.rgb, paint.a).
      const at = fs.indexOf('#include <map_fragment>');
      const mixAt = fs.search(/mix\(\s*sRGBTransferOETF\(\s*diffuseColor\s*\)\.rgb,\s*vPaint\.rgb,\s*vPaint\.a\s*\)/);
      expect(at).toBeGreaterThanOrEqual(0);
      expect(mixAt).toBeGreaterThan(at);
      expect(mixAt).toBeLessThan(fs.indexOf('#include <lights_lambert_fragment>'));
      // The painted colour is lit as the game lights it (game-light.ts): no emissive term.
      expect(fs).toMatch(/gameLight\( gameStored, vDesignerLight, selfIllum, vGlow \)/);
      expect(m.emissiveMap).toBeNull();
      // Programs stay apart from three's own Lambert ones.
      expect(m.customProgramCacheKey()).toMatch(/paint/);
    }
  });

  it("X-Ray's copies keep the paint", () => {
    const scene = new ShipScene(new FakeTextures());
    scene.load(painted());
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    const mats = (scene.object(1) as THREE.Mesh).material as THREE.Material[];
    for (const m of mats) expect(compiled(m).fragmentShader).toMatch(/vPaint\.rgb, vPaint\.a/);
  });
});

// Every palette slot draws what the game shows for it (AuScDesign::ShaderTexturePalette, OpenShoresMain@ae5f268
// src/lib/data/designs/auscdesign.cpp:1735-1779): a custom image, or its library texture when it has none or it doesn't
// decode, slot 1 the hull material's plate. Library textures come from the worker after the first draw.
describe('library textures in the view', () => {
  const made = new Map<number, THREE.DataTexture>();
  /** Library id `id` as the worker would send it (64 pixels at most, to keep the test light), one texture per id. */
  const libTex = (id: number): THREE.DataTexture => {
    let t = made.get(id);
    if (!t) made.set(id, (t = libraryDataTexture({ ok: true, ...api.libraryTextureImage(id, api.libraryTexturePng(id)!, 64) })));
    return t;
  };
  /** A source whose library textures arrive when the test says (arrive), and whose images fail when it says (fail). */
  class LibraryFake extends FakeTextures {
    readonly waiting = new Set<number>();
    readonly ready = new Set<number>();
    readonly failures = new Set<number>();
    constructor(ready: number[] = []) {
      super();
      for (const id of ready) this.ready.add(id);
    }
    library(id: number): THREE.Texture | null {
      if (this.ready.has(id)) return libTex(id);
      this.waiting.add(id);
      return null;
    }
    libraryAlpha(id: number): AlphaKind | null {
      return this.ready.has(id) ? alphaKindOf(libTex(id).image.data as Uint8Array) : null;
    }
    libraryPending(): number {
      return this.waiting.size;
    }
    failed(slot: number): boolean {
      return this.failures.has(slot);
    }
    /** The slots whose images are still decoding, as the test says. */
    readonly undecoded = new Set<number>();
    decoding(slot: number): boolean {
      return this.undecoded.has(slot);
    }
    arrive(...ids: number[]): void {
      for (const id of ids) {
        this.waiting.delete(id);
        this.ready.add(id);
      }
    }
  }
  const CHAIN_LINK = api.TEXTURE_LIBRARY.find((t) => t.name === 'ChainLink')!.id;
  const lib = (id: number): api.Edit => api.setPaletteSlot(2, { texLibId: id, image: null, imageName: null });
  /** A hull with every face on `slot`, after `edits`. */
  const onSlot = (slot: number, edits: api.Edit[] = []): api.Design => design([...edits, hull([-1, -1, -1], [1, 1, 1]), api.setFaceAttributes(1, 'all', { texIndex: slot })]);
  const mats = (scene: ShipScene): THREE.MeshLambertMaterial[] => (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
  const mapSource = (m: THREE.MeshLambertMaterial): unknown => m.map?.userData.source ?? null;
  const tint = new THREE.Color(VIEW_COLOURS.textureTint);
  const metalPlate = (): number => (api.slotSources(onSlot(1))[1] as { id?: number }).id ?? -1;

  it('a library slot draws its library texture', () => {
    const scene = new ShipScene(new LibraryFake([57]));
    scene.load(onSlot(2, [lib(57)]));
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: 57 });
      expect(m.map).toBe(libTex(57));
      expect(m.color.equals(tint)).toBe(true);
      expect(m.userData.source).toEqual({ kind: 'library', id: 57, plate: false });
    }
  });

  it('slot 1 draws the hull plate, an image beats it', () => {
    const plate = metalPlate();
    expect(plate).toBe(57);
    const scene = new ShipScene(new LibraryFake([plate]));
    scene.load(onSlot(1));
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: plate });
      expect(m.userData.source).toEqual({ kind: 'library', id: plate, plate: true });
    }
    scene.load(onSlot(1, [api.setPaletteSlot(1, { texLibId: 0, image: PNG, imageName: 'mine' })]));
    for (const m of mats(scene)) {
      expect(m.map).not.toBeNull();
      expect(m.map).not.toBe(libTex(plate));
      const src = { kind: 'image', slot: 1, fallback: { kind: 'library', id: plate, plate: true } };
      expect(m.userData.source).toEqual(src);
      expect(mapSource(m)).toEqual(src);
    }
  });

  it('a library texture that arrives after the draw is put on the waiting materials', () => {
    const tex = new LibraryFake();
    const scene = new ShipScene(tex);
    scene.load(onSlot(2, [lib(57)]));
    const before = mats(scene).map((m) => m.version);
    for (const m of mats(scene)) {
      expect(m.map).toBeNull();
      expect(m.color.getHex()).toBe(new THREE.Color(VIEW_COLOURS.part).getHex());
    }
    expect(tex.libraryPending()).toBe(1);
    tex.arrive(57);
    scene.texturesArrived();
    mats(scene).forEach((m, i) => {
      expect(mapSource(m)).toEqual({ kind: 'library', id: 57 });
      expect(m.color.equals(tint)).toBe(true);
      expect(m.version).toBeGreaterThan(before[i]!);
    });
  });

  it('a slot changed before its texture arrives ends with the new texture', () => {
    const tex = new LibraryFake();
    const scene = new ShipScene(tex);
    const d = onSlot(2, [lib(57)]);
    scene.load(d);
    const d2 = api.applyEdit(d, lib(60)).design;
    redraw(scene, d2);
    tex.arrive(57);
    scene.texturesArrived();
    for (const m of mats(scene)) expect(m.map).toBeNull();
    tex.arrive(60);
    scene.texturesArrived();
    for (const m of mats(scene)) expect(mapSource(m)).toEqual({ kind: 'library', id: 60 });
  });

  it('the hull material changed shows the new plate', () => {
    const tex = new LibraryFake([57]);
    const scene = new ShipScene(tex);
    const d = onSlot(1);
    scene.load(d);
    for (const m of mats(scene)) expect(mapSource(m)).toEqual({ kind: 'library', id: 57 });
    const d2 = api.applyEdit(d, api.setDesignProperties({ props: { modules: { ...modulesOf(d), hull: 280 } } } as never)).design;
    redraw(scene, d2);
    tex.arrive(108);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: 108 });
      expect(m.userData.source).toEqual({ kind: 'library', id: 108, plate: true });
    }
  });

  it("X-Ray's copies take the map when it arrives", () => {
    const tex = new LibraryFake();
    const scene = new ShipScene(tex);
    scene.load(onSlot(2, [lib(57)]));
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    const drawn = (): THREE.MeshLambertMaterial[] => (scene.object(1) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    for (const m of drawn()) expect(m.map).toBeNull();
    tex.arrive(57);
    scene.texturesArrived();
    for (const m of drawn()) expect(mapSource(m)).toEqual({ kind: 'library', id: 57 });
  });

  it('a chain-link face cuts out', () => {
    const scene = new ShipScene(new LibraryFake([CHAIN_LINK]));
    scene.load(onSlot(2, [lib(CHAIN_LINK)]));
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: CHAIN_LINK });
      expect(m.alphaTest).toBeGreaterThan(0);
    }
  });

  it('a slot whose image fails to decode draws its library texture', () => {
    const tex = new LibraryFake([60]);
    const scene = new ShipScene(tex);
    scene.load(onSlot(3, [api.setPaletteSlot(3, { texLibId: 60, image: PNG, imageName: 'broken' })]));
    const src = { kind: 'image', slot: 3, fallback: { kind: 'library', id: 60, plate: false } };
    for (const m of mats(scene)) expect(mapSource(m)).toEqual(src);
    tex.failures.add(3);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: 60 });
      expect(m.userData.source).toEqual(src);
    }
  });

  it('a slot 1 image that fails to decode draws the plate', () => {
    const tex = new LibraryFake([57]);
    const scene = new ShipScene(tex);
    scene.load(onSlot(1, [api.setPaletteSlot(1, { texLibId: 60, image: PNG, imageName: 'broken' })]));
    tex.failures.add(1);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(mapSource(m)).toEqual({ kind: 'library', id: 57 });
      expect(m.userData.source).toEqual({ kind: 'image', slot: 1, fallback: { kind: 'library', id: 57, plate: true } });
    }
  });

  it('a slot whose image is still decoding draws plain gray until the image lands', () => {
    const tex = new LibraryFake([60]);
    tex.undecoded.add(3);
    const scene = new ShipScene(tex);
    scene.load(onSlot(3, [api.setPaletteSlot(3, { texLibId: 60, image: PNG, imageName: 'mine' })]));
    // The image is asked for at once, so its decode starts with the first draw.
    expect(tex.asked).toContain(3);
    const src = { kind: 'image', slot: 3, fallback: { kind: 'library', id: 60, plate: false } };
    for (const m of mats(scene)) {
      expect(m.map).toBeNull();
      expect(m.color.getHex()).toBe(new THREE.Color(VIEW_COLOURS.part).getHex());
    }
    tex.undecoded.delete(3);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(m.map).not.toBeNull();
      expect(m.map).not.toBe(libTex(60));
      expect(mapSource(m)).toEqual(src);
    }
  });

  it('a slot whose image fails to decode goes from plain gray to its library texture', () => {
    const tex = new LibraryFake([60]);
    tex.undecoded.add(3);
    const scene = new ShipScene(tex);
    scene.load(onSlot(3, [api.setPaletteSlot(3, { texLibId: 60, image: PNG, imageName: 'mine' })]));
    const src = { kind: 'image', slot: 3, fallback: { kind: 'library', id: 60, plate: false } };
    const gray = new THREE.Color(VIEW_COLOURS.part).getHex();
    for (const m of mats(scene)) {
      expect(m.map).toBeNull();
      expect(m.color.getHex()).toBe(gray);
    }
    tex.undecoded.delete(3);
    tex.failures.add(3);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(m.map).toBe(libTex(60));
      expect(m.color.equals(tint)).toBe(true);
      expect(m.userData.source).toEqual(src);
    }
  });

  it('an image still decoding is not read for its alpha: plain gray, solid, until it lands', () => {
    // The fake knows the image holds partial alpha already, as a real source can once its texture is made but its pixels aren't read.
    class Partial extends LibraryFake {
      alpha(): AlphaKind | null {
        return 'blend';
      }
    }
    const tex = new Partial([60]);
    tex.undecoded.add(3);
    const scene = new ShipScene(tex);
    scene.load(onSlot(3, [api.setPaletteSlot(3, { texLibId: 60, image: PNG, imageName: 'mine' })]));
    for (const m of mats(scene)) {
      expect(m.map).toBeNull();
      expect(m.transparent).toBe(false);
      expect(m.depthWrite).toBe(true);
    }
    tex.undecoded.delete(3);
    scene.texturesArrived();
    for (const m of mats(scene)) {
      expect(m.map).not.toBeNull();
      expect(m.transparent).toBe(false); // solid on an opaque face, as in the game
    }
  });

  it('a slot 1 image still decoding draws plain gray, not the plate', () => {
    const tex = new LibraryFake([57]);
    tex.undecoded.add(1);
    const scene = new ShipScene(tex);
    scene.load(onSlot(1, [api.setPaletteSlot(1, { texLibId: 60, image: PNG, imageName: 'mine' })]));
    for (const m of mats(scene)) {
      expect(m.map).toBeNull();
      expect(m.color.getHex()).toBe(new THREE.Color(VIEW_COLOURS.part).getHex());
    }
    tex.arrive(57);
    scene.texturesArrived();
    for (const m of mats(scene)) expect(m.map).toBeNull();
    tex.undecoded.delete(1);
    scene.texturesArrived();
    for (const m of mats(scene)) expect(mapSource(m)).toEqual({ kind: 'image', slot: 1, fallback: { kind: 'library', id: 57, plate: true } });
  });

  it('paint comes from the attribute bytes', () => {
    const RED = { spec: 1, a: 65535, r: 65535, g: 0, b: 0, pad: 0 };
    const d = design([hull([-1, -1, -1], [1, 1, 1]), api.setFaceAttributes(1, [0], { paint: RED, colorTheme: 1 })]);
    const f = api.facesOf(d, 1)[0]!;
    const { geometry } = partGeometry(arraysOf(slot0([f])));
    const paint = geometry.getAttribute('paint');
    expect(paint.count).toBe(3 * f.tris.length);
    const want = api.paintOfAttr(f.attr as Uint8Array);
    for (let v = 0; v < paint.count; v++) expect([paint.getX(v), paint.getY(v), paint.getZ(v), paint.getW(v)].every((x, k) => Math.abs(x - want[k]!) < 1e-6), `vertex ${v}`).toBe(true);
  });
});

describe('own pictures in the view', () => {
  /** A source whose own pictures arrive when the test says (arrive), keyed as ownPicture keys them; Sketch keys fail when told. */
  class OwnFake extends FakeTextures {
    readonly waiting = new Map<string, number>();
    readonly ready = new Set<string>();
    readonly failures = new Set<string>();
    readonly fetched: string[] = [];
    loads = 0;
    private readonly made = new Map<string, THREE.Texture>();
    own(key: string, part: number): THREE.Texture | null {
      if (this.ready.has(key)) {
        let t = this.made.get(key);
        if (!t) {
          t = new THREE.Texture();
          t.userData.source = { kind: 'own', key };
          this.made.set(key, t);
        }
        return t;
      }
      if (!this.waiting.has(key)) this.fetched.push(key);
      this.waiting.set(key, part);
      return null;
    }
    ownFailed(key: string): boolean {
      return this.failures.has(key);
    }
    ownAlpha(key: string): AlphaKind | null {
      return this.ready.has(key) ? 'opaque' : null;
    }
    ownPending(): number {
      return this.waiting.size;
    }
    ownLoad(): void {
      this.loads++;
    }
    arrive(): void {
      for (const k of this.waiting.keys()) this.ready.add(k);
      this.waiting.clear();
    }
  }
  /** Each of part `id`'s looks' own key (null for a palette look), in its groups' order. */
  const keysOf = (scene: ShipScene, id: number): (string | null)[] =>
    ((scene.object(id) as THREE.Mesh).material as THREE.Material[]).map((m) => (m.userData.source as { kind: string; key?: string }).kind === 'own' ? (m.userData.source as { key: string }).key : null);
  const onHull = (type: string, settings?: Record<string, unknown>): { d: api.Design; id: number } => {
    let d = design([hull([-8, -8, -8], [8, 8, 0])]);
    const quad = /Station|Name|Flag|Status|Panel/.test(type);
    d = api.applyEdit(d, api.addPartOfType(type as never, (quad ? { at: [0, 0, 0.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } : { at: [0, 0, 0.02], facing: [1, 0, 0] }) as never)).design;
    const id = d.parts.at(-1)!.id;
    if (settings) d = api.applyEdit(d, api.setPartSettings(id, settings as never)).design;
    return { d, id };
  };

  it("a station on slot 0 shows its picture, one on another slot that slot, both fully lit", () => {
    const { d: d0, id } = onHull('StationHelm');
    // A second station, moved to slot 2: a station is one face in every file.
    const two = api.applyEdit(d0, api.addPartOfType('StationHelm' as never, { at: [0, 5, 0.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } as never)).design;
    const other = two.parts.at(-1)!.id;
    const d = api.applyEdit(two, api.setFaceAttributes(other, [0], { texIndex: 2 } as never)).design;
    const src = new OwnFake();
    const scene = new ShipScene(src);
    scene.load(d);
    src.arrive();
    scene.texturesArrived();
    const mats = [id, other].flatMap((x) => (scene.object(x) as THREE.Mesh).material as THREE.MeshLambertMaterial[]);
    expect([keysOf(scene, id), keysOf(scene, other)]).toEqual([['picture:pc_Console.bmp'], [null]]);
    for (const m of mats) expect((m as unknown as PaintedMaterial).selfIllumination).toBe(1);
    // Drawn as the designer's own-texture decals: polygon offset and GL_LEQUAL.
    for (const m of mats) expect([m.polygonOffset, m.polygonOffsetFactor, m.depthFunc]).toEqual([true, -1, THREE.LessEqualDepth]);
    const own = mats.find((m) => m.userData.source.kind === 'own')!;
    expect(own.map?.userData.source).toEqual({ kind: 'own', key: 'picture:pc_Console.bmp' });
  });

  it('own pictures wait like library textures and X-Ray\'s copies take them', () => {
    const { d, id } = onHull('StatusAlert');
    const src = new OwnFake();
    const scene = new ShipScene(src);
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    scene.load(d);
    expect(src.loads).toBe(1);
    expect(scene.texturesPending()).toBe(1);
    const own = (scene.object(id) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    expect(own.some((m) => m.map)).toBe(false);
    src.arrive();
    scene.texturesArrived();
    expect(scene.texturesPending()).toBe(0);
    const drawnNow = (scene.object(id) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    // X-Ray draws copies of the looks: they carry the picture too.
    expect(drawnNow.some((m) => m.map?.userData.source?.key === 'picture:ScStatusAlert.png')).toBe(true);
  });

  it("a renamed design's Ship Name parts keep the part's own text", () => {
    const { d, id } = onHull('ShipName');
    const src = new OwnFake();
    const scene = new ShipScene(src);
    scene.load(d);
    expect(src.fetched).toEqual(['name:Spacecraft Name']);
    const renamed = api.applyEdit(d, api.setDesignProperties({ name: 'Night Heron' } as never)).design;
    redraw(scene, renamed);
    expect(keysOf(scene, id)).toContain('name:Spacecraft Name');
    expect(src.fetched).toEqual(['name:Spacecraft Name']);
  });

  it('an Empire Flag draws ImperiumFlag.png on its stored quad, painted, and is picked where it is drawn', () => {
    const { d: d0, id } = onHull('EmpireFlag');
    const d = api.applyEdit(d0, api.setFaceAttributes(id, 'all', { paint: { spec: 1, a: 65535, r: 0, g: 65535, b: 0, pad: 0 } } as never)).design;
    const scene = new ShipScene(new OwnFake());
    scene.load(d);
    expect(keysOf(scene, id)).toEqual(['picture:ImperiumFlag.png']);
    const mesh = scene.object(id) as THREE.Mesh;
    // The stored quad, not scaled to the flag's shape.
    const stored = api.getPart(d, id)!.faces.flatMap((f) => f.tris.flat().map((c) => c.pos));
    const box = new THREE.Box3().setFromBufferAttribute(mesh.geometry.getAttribute('position') as THREE.BufferAttribute);
    expect(box.min.toArray().map((x) => +x.toFixed(4))).toEqual([0, 1, 2].map((k) => +Math.min(...stored.map((p) => p[k]!)).toFixed(4)));
    expect([...(mesh.geometry.getAttribute('paint').array as Float32Array).slice(0, 4)]).toEqual([0, 1, 0, 1]);
    const h = hits(scene.root, [0, 0, 5], [0, 0, -1]);
    expect(h[0]?.object.userData.partId).toBe(id);
  });

  it('icon parts draw Drydock\'s icons by default and their designer pictures with the setting; turning it redraws only them', () => {
    const { d: d0, id: berth } = onHull('BerthCapt');
    const d = api.applyEdit(d0, api.addPartOfType('StatusAlert' as never, { at: [4, 4, 0.02], facing: [0, 0, 1], size: [2, 2], up: [0, 1, 0] } as never)).design;
    const alert = d.parts.at(-1)!.id;
    const scene = new ShipScene(new OwnFake());
    scene.load(d);
    expect(keysOf(scene, berth)).toEqual(['icon:BerthCapt']);
    const alertMats = (scene.object(alert) as THREE.Mesh).material;
    scene.setIconParts('game');
    expect(keysOf(scene, berth)).toEqual(['picture:Captain.png']);
    expect((scene.object(alert) as THREE.Mesh).material).toBe(alertMats);
    scene.setIconParts('drydock');
    expect(keysOf(scene, berth)).toEqual(['icon:BerthCapt']);
  });

  it("an item spot's commodity changed shows the new icon", () => {
    const { d, id } = onHull('ItemSpot', { commodity: 4 });
    const src = new OwnFake();
    const scene = new ShipScene(src);
    scene.setIconParts('game');
    scene.load(d);
    expect(keysOf(scene, id)).toEqual(['picture:c_Hammer.png']);
    const next = api.applyEdit(d, api.setPartSettings(id, { commodity: 1 } as never)).design;
    redraw(scene, next);
    expect(keysOf(scene, id)).toEqual(['picture:c_Flag.png']);
    expect(src.fetched.filter((k) => k === 'picture:c_Flag.png')).toHaveLength(1);
  });

  it('old consoles and spots without an icon are not drawn or picked', () => {
    const { d: d0, id: spot } = onHull('ItemSpot', { commodity: 2 });
    const d = api.applyEdit(d0, api.addPartOfType('ConsoleHelm' as never, { at: [3, 0, 0.02], facing: [1, 0, 0] } as never)).design;
    const console = d.parts.at(-1)!.id;
    const scene = new ShipScene(new OwnFake());
    scene.load(d);
    expect(scene.object(spot)).toBeNull();
    expect(scene.object(console)).toBeNull();
    expect(hits(scene.root, [0, 0, 5], [0, 0, -1]).every((h) => h.object.userData.partId !== spot)).toBe(true);
  });

  it('a refused sketch keeps its palette faces', () => {
    let d = design([hull([-8, -8, -8], [8, 8, 0])]);
    d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [0, 0, 0.02], facing: [1, 0, 0] } as never)).design;
    const id = d.parts.at(-1)!.id;
    // A stored path (AuScSketch m_FilePath, a QString).
    const name = 'C:/elsewhere/plan.png';
    const suffix = new Uint8Array(4 + 2 * name.length);
    new DataView(suffix.buffer).setUint32(0, 2 * name.length);
    [...name].forEach((c, i) => new DataView(suffix.buffer).setUint16(4 + 2 * i, c.charCodeAt(0)));
    d = { ...d, parts: d.parts.map((p) => (p.id === id ? { ...p, suffix } : p)) } as api.Design;
    const src = new OwnFake();
    const scene = new ShipScene(src);
    scene.load(d);
    expect(src.fetched).toEqual([`sketch:${name}`]);
    src.waiting.clear();
    src.failures.add(`sketch:${name}`);
    scene.texturesArrived();
    const mats = (scene.object(id) as THREE.Mesh).material as THREE.Material[];
    expect(mats.map((m) => m.userData.source.kind)).toEqual([api.slotSources(d)[0]!.kind]);
  });

  it('themedFaces counts the shown faces painted in a theme color, and they draw the designer\'s colors', () => {
    let d = design([hull([-1, -1, -1], [1, 1, 1])]);
    const black = { spec: 1, a: 65535, r: 0, g: 0, b: 0, pad: 0 };
    d = api.applyEdit(d, api.setFaceAttributes(1, [0, 1], { colorTheme: 0, paint: black } as never)).design;
    d = api.applyEdit(d, api.setFaceAttributes(1, [2], { paint: { ...black, r: 65535 } } as never)).design;
    d = api.applyEdit(d, api.setFaceAttributes(1, [3], { colorTheme: 0, paint: { ...black, a: 0 } } as never)).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(scene.themedFaces()).toBe(2);
    const paint = (scene.object(1) as THREE.Mesh).geometry.getAttribute('paint');
    const seen = new Set<string>();
    for (let i = 0; i < paint.count; i++) seen.add([0, 1, 2, 3].map((k) => +paint.getComponent(i, k).toFixed(6)).join(','));
    expect(seen.has([25 / 255, 54 / 255, 128 / 255, 1].map((x) => +x.toFixed(6)).join(','))).toBe(true);
  });
});

describe('own pictures: fix round 1', () => {
  const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
  const onHull = (type: string): { d: api.Design; id: number } => {
    let d = design([hull([-8, -8, -8], [8, 8, 0])]);
    d = api.applyEdit(d, api.addPartOfType(type as never, { at: [0, 0, 0.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } as never)).design;
    return { d, id: d.parts.at(-1)!.id };
  };

  it('a stale answer that lands after the step is asked for again, and the picture lands', async () => {
    const { d, id } = onHull('StatusAlert');
    const answers: ((a: OwnTextureAnswer) => void)[] = [];
    let scene: ShipScene | null = null;
    const src = viewTextures({
      loaded: () => scene?.texturesArrived(),
      doc: { libraryTexture: () => new Promise(() => {}), ownTexture: () => new Promise<OwnTextureAnswer>((r) => void answers.push(r)) },
      warn: () => {},
    });
    scene = new ShipScene(src);
    scene.load(d);
    expect(answers).toHaveLength(1);
    // A step lands while the ask is out (a Claude step): the scene is brought up to date, the ask still out.
    const moved = api.applyEdit(d, api.transformParts([1], api.translation([0, 0, 0]))).design;
    redraw(scene, moved);
    // Then the worker's answer: stale, the page's mark was behind.
    answers[0]!({ ok: false, reason: 'stale' });
    await tick();
    expect(answers).toHaveLength(2);
    const px = Uint8Array.from([9, 9, 9, 255]);
    answers[1]!({ ok: true, key: 'picture:ScStatusAlert.png', w: 1, h: 1, px, wrapU: 'clamp', wrapV: 'clamp', mipmaps: true });
    await tick();
    const mats = (scene.object(id) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    expect(mats.some((m) => m.map?.userData.source?.key === 'picture:ScStatusAlert.png')).toBe(true);
    expect(src.ownPending()).toBe(0);
  });

  it('a host that answers stale at once is asked a few times, not for ever', async () => {
    const { d } = onHull('StatusAlert');
    let asks = 0;
    let scene: ShipScene | null = null;
    const src = viewTextures({
      loaded: () => scene?.texturesArrived(),
      doc: { libraryTexture: () => new Promise(() => {}), ownTexture: async () => (asks++, { ok: false, reason: 'stale' }) },
      warn: () => {},
    });
    scene = new ShipScene(src);
    scene.load(d);
    for (let i = 0; i < 10; i++) await tick();
    expect(asks).toBe(4);
  });

  it("each corner carries its face's shine and reflectivity, for the designer's light", () => {
    const d = design([hull([0, 0, 0], [1, 1, 1]), api.setFaceAttributes(1, [0], { shine: 12, reflectivity: 0.5 })]);
    const p = api.getPart(d, 1)!;
    const { geometry, maps } = partGeometry(arraysOf(partFaces(d, p)!));
    const a = geometry.getAttribute(SHINE_ATTRIBUTE);
    expect(a.itemSize).toBe(2);
    for (let v = 0; v < a.count; v++) {
      const polished = maps.drawnToFace[Math.floor(v / 3)] === 0;
      expect([a.getX(v), a.getY(v)], `corner ${v}`).toEqual(polished ? [12, 0.5] : [0, 0]);
    }
  });

  it('a turret with no Base or Gun mesh draws its stored gunner screen, as the designer does', () => {
    let d = design([api.addPartOfType('Turret', { faces: api.box([0, 0, 0], [2, 2, 2]) })]);
    const t = api.getPart(d, 1)!;
    const q = encodeTurret(t as never, { ...decodeTurret(t as never), current: 2, meshes: [{ state: 2, faces: boxFaces([4, 0, 0], [5, 1, 1]) }] } as never);
    d = { ...d, parts: d.parts.map((p) => (p.id === 1 ? (q as unknown as api.Part) : p)) } as api.Design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(scene.ids()).toEqual([1]);
    expect(scene.boxOf([1])).toEqual({ min: [4, 0, 0], max: [5, 1, 1] });
  });

  it("a turret's own pass draws both sides, as the designer draws it with culling off; other looks cull", () => {
    let d = design([api.addPartOfType('Turret', { faces: api.box([0, 0, 0], [2, 2, 2]) })]);
    const t = api.getPart(d, 1)!;
    const screen = boxFaces([4, 0, 0], [5, 1, 1]);
    const q = encodeTurret(t as never, { ...decodeTurret(t as never), current: 2, meshes: [...decodeTurret(t as never).meshes, { state: 2, faces: screen }] } as never);
    d = { ...d, parts: d.parts.map((p) => (p.id === 1 ? (q as unknown as api.Part) : p)) } as api.Design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const mats = (scene.object(1) as THREE.Mesh).material as THREE.Material[];
    const own = mats.filter((m) => (m.userData.source as { kind: string }).kind === 'own');
    expect(own.length).toBeGreaterThan(0);
    for (const m of own) expect(m.side).toBe(THREE.DoubleSide);
    for (const m of mats.filter((x) => !own.includes(x))) expect(m.side).toBe(THREE.FrontSide);
  });
});

describe('Task 7: doors and gear as the designer draws them, stale answers in a burst, glow per corner', () => {
  const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
  /** Part `id` of `d` with its state meshes replaced (the api's builders store one state). */
  const withStates = (d: api.Design, id: number, current: number, meshes: { state: number; faces: ReturnType<typeof boxFaces> }[]): api.Design => {
    const p = api.getPart(d, id)!;
    const q = withStateMeshes(p, meshes);
    const body = decodeStateMeshes(q)!;
    expect(body.meshes.map((m) => m.state)).toEqual(meshes.map((m) => m.state));
    const d1 = { ...d, parts: d.parts.map((x) => (x.id === id ? (q as unknown as api.Part) : x)) } as api.Design;
    return api.applyEdit(d1, api.setPartState(id, current)).design;
  };
  /** The y range part `id`'s drawn positions span. */
  const ySpan = (scene: ShipScene, id: number): [number, number] => {
    const box = new THREE.Box3().setFromBufferAttribute((scene.object(id) as THREE.Mesh).geometry.getAttribute('position') as THREE.BufferAttribute);
    return [+box.min.y.toFixed(4), +box.max.y.toFixed(4)];
  };

  it("a locked door and retracted gear draw their stored meshes, as the game's designer does", () => {
    // The designer draws a state part's mesh for its stored state (AuScStatePart::RenderTriangles,
    // OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:10530-10537), where a ship shows a locked door's
    // LockedClosed mesh and gear extended.
    let d = design([hull([-20, -20, -1], [20, 20, 0]), api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]);
    const door = d.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    d = api.applyEdit(d, api.setPartSettings(door, { door_locked: true } as never)).design;
    d = withStates(d, door, api.DOOR_STATES.Closed, [{ state: 0, faces: boxFaces([0, 0, 0], [0.5, 3, 6]) }, { state: 13, faces: boxFaces([0, 10, 0], [0.5, 13, 6]) }]);
    d = api.applyEdit(d, api.addPartOfType('LandingGear', { faces: api.box([5, 0, 0], [6, 1, 1]) })).design;
    const gear = d.parts.at(-1)!.id;
    d = withStates(d, gear, api.GEAR_STATES.Retracted, [{ state: api.GEAR_STATES.Extended, faces: boxFaces([5, 20, 0], [6, 21, 1]) }, { state: api.GEAR_STATES.Retracted, faces: boxFaces([5, 30, 0], [6, 31, 1]) }]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    expect(ySpan(scene, door)).toEqual([0, 3]);
    expect(ySpan(scene, gear)).toEqual([30, 31]);
    // The view's faces are core's designer list, face for face, so the parity check pairs every one.
    for (const id of [door, gear]) {
      const designer = api.designerFaces(d, id)!;
      expect(partFaces(d, api.getPart(d, id)!)!.faces).toEqual(designer.faces);
      designer.faces.forEach((_, i) => expect(scene.faceDrawing(id, i), `part ${id} face ${i}`).not.toBeNull());
    }
  });

  it('a burst of steps with stale answers between them keeps asking until the picture lands', async () => {
    let d = design([hull([-8, -8, -8], [8, 8, 0])]);
    d = api.applyEdit(d, api.addPartOfType('StatusAlert' as never, { at: [0, 0, 0.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } as never)).design;
    const id = d.parts.at(-1)!.id;
    const answers: ((a: OwnTextureAnswer) => void)[] = [];
    let scene: ShipScene | null = null;
    const src = viewTextures({
      loaded: () => scene?.texturesArrived(),
      doc: { libraryTexture: () => new Promise(() => {}), ownTexture: () => new Promise<OwnTextureAnswer>((r) => void answers.push(r)) },
      warn: () => {},
    });
    scene = new ShipScene(src);
    scene.load(d);
    // A Claude batch: four steps, each answered stale while the next is on its way.
    for (let k = 0; k < 4; k++) {
      expect(answers, `ask ${k}`).toHaveLength(k + 1);
      d = api.applyEdit(d, api.transformParts([1], api.translation([0, 0, 0]))).design;
      redraw(scene, d);
      answers[k]!({ ok: false, reason: 'stale' });
      await tick();
    }
    // Asked a fifth time with no further step, and the picture lands.
    expect(answers).toHaveLength(5);
    answers[4]!({ ok: true, key: 'picture:ScStatusAlert.png', w: 1, h: 1, px: Uint8Array.from([9, 9, 9, 255]), wrapU: 'clamp', wrapV: 'clamp', mipmaps: true });
    await tick();
    const mats = (scene.object(id) as THREE.Mesh).material as THREE.MeshLambertMaterial[];
    expect(mats.some((m) => m.map?.userData.source?.key === 'picture:ScStatusAlert.png')).toBe(true);
  });

  it("each corner carries its glow color, a station's too; self-illumination is the material's", () => {
    // A station keeps its corners' glow in the designer: AuScStation::RenderTriangles only sets self-illumination 1
    // (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:15755-15761) and every corner's glow is sent as stored
    // (OpenShoresMain@ae5f268 src/lib/graphics/auglsl.cpp:311-313). Only a ship drops it, for an unmanned station drawn bare.
    let d = design([hull([-8, -8, -8], [8, 8, 0])]);
    d = api.applyEdit(d, api.addPartOfType('StationHelm' as never, { at: [0, 0, 0.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } as never)).design;
    const id = d.parts.at(-1)!.id;
    // Every corner glows red 51 (0.2): the has-what byte 0x10, then a QColor (spec 1, alpha, red, green, blue, pad).
    const glowing = new Uint8Array(12);
    const view = new DataView(glowing.buffer);
    glowing[0] = 0x10;
    view.setInt8(1, 1);
    view.setUint16(2, 65535);
    view.setUint16(4, 51 * 257);
    d = { ...d, parts: d.parts.map((p) => (p.id === id ? ({ ...p, faces: p.faces.map((f) => ({ ...f, tris: f.tris.map((t) => t.map((c) => ({ ...c, extra: glowing }))) })) } as unknown as api.Part) : p)) } as api.Design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const g = (scene.object(id) as THREE.Mesh).geometry.getAttribute('glow') as THREE.BufferAttribute;
    expect(g.itemSize).toBe(3);
    for (let i = 0; i < g.count; i++) expect([+g.getX(i).toFixed(6), g.getY(i), g.getZ(i)], `corner ${i}`).toEqual([0.2, 0, 0]);
    const mats = (scene.object(id) as THREE.Mesh).material as (THREE.Material & { selfIllumination: number; emissive: THREE.Color })[];
    for (const m of mats) expect([m.selfIllumination, m.emissive.getHex()]).toEqual([1, 0]);
    // The hull's corners store none.
    const h = (scene.object(1) as THREE.Mesh).geometry.getAttribute('glow') as THREE.BufferAttribute;
    expect([...(h.array as Float32Array)].every((x) => x === 0)).toBe(true);
  });
});

describe('Task 7 fix round 1: what a hit on a door or gear is', () => {
  it("drawnFaceAt gives the face the view drew under a hit: retracted gear's stored mesh, not a ship's extended one", () => {
    let d = design([hull([-20, -20, -1], [20, 20, 0])]);
    d = api.applyEdit(d, api.addPartOfType('LandingGear', { faces: api.box([5, 0, 0], [6, 1, 1]) })).design;
    const gear = d.parts.at(-1)!.id;
    const p = api.getPart(d, gear)!;
    // Extended far off at y 20-21 (a big mesh); stored Retracted at y 30-31.
    const q = withStateMeshes(p, [{ state: api.GEAR_STATES.Extended, faces: boxFaces([5, 20, 0], [6, 21, 1]) }, { state: api.GEAR_STATES.Retracted, faces: boxFaces([5, 30, 0], [6, 31, 1]) }]);
    d = api.applyEdit({ ...d, parts: d.parts.map((x) => (x.id === gear ? (q as unknown as api.Part) : x)) } as api.Design, api.setPartState(gear, api.GEAR_STATES.Retracted)).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const hit = hits(scene.root, [5.5, 30.5, 5], [0, 0, -1]).find((h) => h.object.userData.partId === gear)!;
    expect(hit).toBeDefined();
    const face = scene.drawnFaceAt(gear, hit.faceIndex!)!;
    const at = scene.drawnMaps(gear)!.drawnToFace[hit.faceIndex!]!;
    const places = (f: api.Face): unknown => f.tris.map((t) => t.map((c) => ({ pos: [...c.pos] })));
    expect(face.tris).toEqual(places(api.designerFaces(d, gear)!.faces[at]!));
    // The ship's list holds the extended mesh: the same index there is another face.
    expect(face.tris).not.toEqual(places(api.shownFaces(d, gear)!.faces[at]!));
    expect(scene.drawnFaceAt(gear, 10_000)).toBeNull();
    expect(scene.drawnFaceAt(9999, 0)).toBeNull();
  });
});

describe('surface effects in the view (Surface A Task 6)', () => {
  it('effect faces carry effUv and effInt from their corners', () => {
    const cover = effectCoverDesign().design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(cover);
    // Part 3 is the maneuver strip, at intensity 0.25 with the effect frame over each face.
    const g = (scene.object(3) as THREE.Mesh).geometry;
    const effInt = g.getAttribute(EFFECT_INT_ATTRIBUTE);
    const effUv = g.getAttribute(EFFECT_UV_ATTRIBUTE);
    expect(effInt.itemSize).toBe(1);
    expect(effUv.itemSize).toBe(2);
    expect(effInt.count).toBe(g.getAttribute('position').count);
    for (let i = 0; i < effInt.count; i++) expect(effInt.getX(i)).toBeCloseTo(0.25, 6);
    // Each drawn corner's effect UV is its stored one (drawn as a, c, b), so the frame lands where core lands it.
    const faces = api.getPart(cover, 3)!.faces;
    const want = faces.flatMap((f) => f.tris.flatMap((t) => [t[0]!, t[2]!, t[1]!].map((c) => api.cornerEffect(c.extra as Uint8Array).uv)));
    expect(Array.from({ length: effUv.count }, (_, i) => [effUv.getX(i), effUv.getY(i)])).toEqual(want.map((uv) => [uv[0], uv[1]]));
    expect(want.some((uv) => uv[0] !== 0 || uv[1] !== 0)).toBe(true);
    // The capacitor strip fades from 1 to 0.25 along it: its corners differ.
    const fade = (scene.object(9) as THREE.Mesh).geometry.getAttribute(EFFECT_INT_ATTRIBUTE);
    const values = new Set(Array.from({ length: fade.count }, (_, i) => +fade.getX(i).toFixed(4)));
    expect(values.has(1)).toBe(true);
    expect(values.has(0.25)).toBe(true);
    // A face with no effect: intensity 1, UV (0, 0), as core reads a corner storing none.
    const plain = new ShipScene(new FakeTextures());
    plain.load(design([mesh(oneTriangle())]));
    const p = (plain.object(1) as THREE.Mesh).geometry;
    expect(p.getAttribute(EFFECT_INT_ATTRIBUTE).getX(0)).toBe(1);
    expect([p.getAttribute(EFFECT_UV_ATTRIBUTE).getX(0), p.getAttribute(EFFECT_UV_ATTRIBUTE).getY(0)]).toEqual([0, 0]);
  });

  it('faces split by effect, not one material per face', () => {
    // One strip of four quads on one slot: two tied to the maneuver drive, two to the capacitor; a second part on the
    // maneuver drive too.
    const quads = (y: number): api.Face[] => [0, 2, 4, 6].map((x) => {
      const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [0, 0], normal: [0, 0, 1], extra: new Uint8Array([0]) });
      const a = c(x, y), b = c(x, y + 1), cc = c(x + 2, y + 1), d = c(x + 2, y);
      return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
    });
    const d = design([
      mesh(quads(0)),
      mesh(quads(3)),
      api.tieToSystem([{ part: 1, faces: [0, 1] }], 'maneuver'),
      api.tieToSystem([{ part: 1, faces: [2, 3] }], 'capacitor'),
      api.tieToSystem([{ part: 2, faces: 'all', include: 'all' }], 'maneuver'),
    ]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const one = scene.object(1) as THREE.Mesh, two = scene.object(2) as THREE.Mesh;
    const mats = one.material as PaintedMaterial[];
    expect(mats).toHaveLength(2);
    expect(mats.map((m) => m.effect)).toEqual([true, true]);
    expect(one.geometry.groups).toHaveLength(2);
    // The maneuver look is one material across both parts.
    expect((two.material as PaintedMaterial[])[0]).toBe(mats[0]);
    // A frame source: each effect's frame swaps the material's uniform, never a new material.
    const tex = new Map<number, THREE.Texture>([[6, Object.assign(new THREE.Texture(), { userData: { file: 'EffManeuver1.png' } })], [30, Object.assign(new THREE.Texture(), { userData: { file: 'EffCapacitor1.png' } })]]);
    scene.setEffectSource({ texture: (e) => tex.get(e) ?? null, pending: () => 0 });
    expect(mats[0]!.effectMap).toBe(tex.get(6));
    expect(mats[1]!.effectMap).toBe(tex.get(30));
    expect(one.material).toBe(mats);
    // A material whose effect shows no frame (Off) draws no effect, not the last frame.
    scene.setEffectSource({ texture: () => null, pending: () => 0 });
    expect(mats[0]!.effectMap).toBeNull();
  });
});
