// SPDX-License-Identifier: MIT
// A change of kind 'design' redraws only what it changed (ShipScene.applyChange), through the page's host and a real
// DocServer, so the design the scene is given is the page's patched copy. After each such edit, its undo and its redo,
// the scene equals one that loaded the same design afresh.
import * as THREE from 'three';
import { questions } from '../src/shared/questions';
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { PaintedMaterial } from '../src/renderer/view/painted-material';
import { sameImages } from '../src/renderer/view/scene-diff';
import { asOneStep, type ToldStep } from '../src/renderer/view/held-steps';
// Test-only deep import: real PNGs for palette slots.
import { encodePng } from '../../../tools/test/png';
import { loopDoc, settle } from './helpers/loop-host';
import { redraw } from './helpers/redraw';

const png = (grey: number): Uint8Array => encodePng(2, 2, new Uint8Array(12).fill(grey));

/** Holds each slot's texture until clear(), as the browser's source does, so a stale image shows. */
class CachedTextures implements TextureSource {
  clears = 0;
  private readonly made = new Map<number, THREE.Texture>();
  texture(slot: number, bytes: Uint8Array): THREE.Texture {
    let t = this.made.get(slot);
    if (!t) {
      this.made.set(slot, (t = new THREE.Texture()));
      t.userData.png = [...bytes];
    }
    return t;
  }
  clear(): void {
    this.clears++;
    this.made.clear();
  }
}

/** Everything the scene draws, as plain data: two scenes that draw alike give equal snapshots. */
function snapshot(s: ShipScene): unknown {
  const material = (m: THREE.Material): unknown => {
    if (!(m instanceof PaintedMaterial)) return { visible: m.visible, transparent: m.transparent, opacity: m.opacity };
    return {
      color: m.color.getHex(), source: m.userData.source, png: m.map?.userData.png ?? null, map: m.map !== null,
      opacity: m.opacity, transparent: m.transparent, alphaTest: m.alphaTest, depthWrite: m.depthWrite, side: m.side,
      glow: m.selfIllumination, effect: m.effect, offset: m.polygonOffset,
    };
  };
  const meshes = s.ids().map((id) => {
    const mesh = s.object(id) as THREE.Mesh;
    const maps = s.drawnMaps(id)!;
    return {
      id,
      name: mesh.name,
      visible: mesh.visible,
      matrix: mesh.matrix.toArray(),
      attributes: Object.entries(mesh.geometry.attributes).map(([k, a]) => [k, [...(a as THREE.BufferAttribute).array]]),
      groups: mesh.geometry.groups.map((g) => [g.start, g.count, g.materialIndex]),
      materials: (mesh.material as THREE.Material[]).map(material),
      faces: [...maps.drawnToFace],
      tris: [...maps.drawnToTri],
      points: [...maps.drawnToPoint],
    };
  });
  return { order: s.root.children.map((c) => c.name), meshes, themed: s.themedFaces() };
}

/** A hull, two boxes on slot 2's image, a third box, all with a few feet between. */
function base(extra: readonly api.Edit[] = []): { bytes: Uint8Array; hull: number; a: number; b: number; c: number } {
  let d = api.newDesign('spacecraft', 'Partial') as api.Design;
  const add = (e: api.Edit): number => {
    const r = api.applyEdit(d, e);
    d = r.design;
    return (r.change as { added: readonly number[] }).added[0]!;
  };
  const hull = add(api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }));
  const box = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 0, 8], [x + 3, 3, 11]) });
  const a = add(box(-9));
  const b = add(box(-2));
  const c = add(box(5));
  d = api.applyEdit(d, api.setPaletteSlot(2, { texLibId: 0, image: png(80), imageName: 'two' })).design;
  d = api.applyEdit(d, api.setPaletteSlot(3, { texLibId: 12, image: null, imageName: null })).design;
  for (const id of [a, b]) d = api.applyEdit(d, api.setFaceAttributes(id, [0, 1, 2, 3, 4, 5], { texIndex: 2 } as never)).design;
  d = api.applyEdit(d, api.setFaceAttributes(c, [0, 1, 2, 3, 4, 5], { texIndex: 3 } as never)).design;
  d = api.applyEdit(d, api.setVolumes([{ key: 'armor', m3: 50 }, { key: 'fuel', m3: 20 }])).design;
  for (const e of extra) d = api.applyEdit(d, e).design;
  return { bytes: api.saveDesign(d), hull, a, b, c };
}
type Base = ReturnType<typeof base>;

async function open(f: Base = base()) {
  const { host } = await loopDoc().open(f.bytes, null);
  const textures = new CachedTextures();
  const scene = new ShipScene(textures);
  scene.load(host.design);
  const told: { rebuilt: number[]; removed: number[] }[] = [];
  host.onChange((_e, _by, _said, record) => {
    told.push(scene.applyChange(host.design, record));
  });
  const act = async (what: Promise<unknown>): Promise<void> => {
    await what;
    await settle();
  };
  return { ...f, host, scene, textures, told, act };
}

/** The scene as a load of the same design draws it. */
function fresh(d: api.Design, setup?: (s: ShipScene) => void): unknown {
  const s = new ShipScene(new CachedTextures());
  setup?.(s);
  s.load(d);
  return snapshot(s);
}

const meshes = (s: ShipScene): Map<number, THREE.Object3D> => new Map(s.ids().map((id) => [id, s.object(id)!]));
const newMeshes = (was: Map<number, THREE.Object3D>, s: ShipScene): number[] => s.ids().filter((id) => s.object(id) !== was.get(id)).sort((x, y) => x - y);
const materials = (s: ShipScene, id: number): THREE.Material[] => [...((s.object(id) as THREE.Mesh).material as THREE.Material[])];
const maps = (s: ShipScene, id: number): (THREE.Texture | null)[] => (materials(s, id) as PaintedMaterial[]).map((m) => m.map);

const rename = api.setDesignProperties({ name: 'Renamed' });
const newImage = api.setPaletteSlot(2, { texLibId: 0, image: png(200), imageName: 'two' });

describe("a 'design' change redraws only what it changed", () => {
  it('a rename leaves every mesh, material and image in place, and so do its undo and redo', async () => {
    const t = await open();
    const was = meshes(t.scene);
    const paint = t.scene.ids().map((id) => materials(t.scene, id));
    for (const step of [() => t.host.edit('Rename', [rename]), () => t.host.undo(), () => t.host.redo()]) {
      await t.act(step());
      expect(newMeshes(was, t.scene)).toEqual([]);
      expect(t.scene.ids().map((id) => materials(t.scene, id))).toEqual(paint);
      expect(t.scene.ids().map((id) => materials(t.scene, id)).flat().every((m, i) => m === paint.flat()[i])).toBe(true);
    }
    expect(t.textures.clears).toBe(1); // the load's own
    expect(t.told).toEqual([{ rebuilt: [], removed: [] }, { rebuilt: [], removed: [] }, { rebuilt: [], removed: [] }]);
  });

  it('unwrapping one part draws that part alone again, as do its undo and redo', async () => {
    const t = await open();
    for (const step of [() => t.host.edit('Unwrap', [api.unwrap([{ part: t.c }])]), () => t.host.undo(), () => t.host.redo()]) {
      const was = meshes(t.scene);
      await t.act(step());
      expect(newMeshes(was, t.scene)).toEqual([t.c]);
      expect(t.told.at(-1)).toEqual({ rebuilt: [t.c], removed: [] });
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
    }
    expect(t.textures.clears).toBe(1);
  });

  it('a new palette image keeps the shapes and takes new images, as do its undo and redo', async () => {
    const t = await open();
    for (const step of [() => t.host.edit('Image', [newImage]), () => t.host.undo(), () => t.host.redo()]) {
      const was = meshes(t.scene);
      const geometry = t.scene.ids().map((id) => (t.scene.object(id) as THREE.Mesh).geometry);
      const images = maps(t.scene, t.a);
      const clears = t.textures.clears;
      await t.act(step());
      expect(newMeshes(was, t.scene)).toEqual([]);
      expect(t.scene.ids().map((id) => (t.scene.object(id) as THREE.Mesh).geometry).every((g, i) => g === geometry[i])).toBe(true);
      expect(t.textures.clears).toBe(clears + 1);
      expect(maps(t.scene, t.a)[0]).not.toBe(images[0]);
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
    }
  });

  it('an unwrap that stores an image again reloads the images and still draws that part alone', async () => {
    const t = await open();
    const was = meshes(t.scene);
    const images = (): number[] => t.host.design.palette.map((p) => p.image?.length ?? 0);
    const before = images();
    await t.act(t.host.edit('Unwrap', [api.unwrap([{ part: t.a }])]));
    expect(images()).not.toEqual(before);
    expect(newMeshes(was, t.scene)).toEqual([t.a]);
    expect(t.textures.clears).toBe(2);
    expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
  });

  it('a new library slot changes the materials and keeps the decoded images', async () => {
    const t = await open();
    const was = meshes(t.scene);
    await t.act(t.host.edit('Slot', [api.setPaletteSlot(3, { texLibId: 60, image: null, imageName: null })]));
    expect(newMeshes(was, t.scene)).toEqual([]);
    expect(t.textures.clears).toBe(1);
    expect((materials(t.scene, t.c)[0]!.userData.source as { id: number }).id).toBe(60);
    expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
  });

  it('a design read again (a resync) is loaded afresh', async () => {
    const t = await open();
    const was = meshes(t.scene);
    const again = api.loadDesign(api.saveDesign(t.host.design));
    const out = t.scene.applyChange(again, null);
    expect(newMeshes(was, t.scene)).toEqual([t.hull, t.a, t.b, t.c]);
    expect(t.textures.clears).toBe(2);
    expect(out.rebuilt).toEqual([t.hull, t.a, t.b, t.c]);
    expect(snapshot(t.scene)).toEqual(fresh(again));
  });

  it('an edit that changes every part, the palette alone, is no resync: the images stay', async () => {
    const t = await open();
    await t.act(t.host.edit('Delete', [api.deletePart(t.hull), api.deletePart(t.a), api.deletePart(t.b)]));
    const clears = t.textures.clears;
    const was = meshes(t.scene);
    await t.act(t.host.edit('Unwrap', [api.unwrap([{ part: t.c }])]));
    expect(newMeshes(was, t.scene)).toEqual([t.c]);
    expect(t.textures.clears).toBe(clears);
  });

  it('a part drawn again keeps the file order', async () => {
    const t = await open();
    await t.act(t.host.edit('Unwrap', [api.unwrap([{ part: t.hull }])]));
    expect(t.scene.ids()).toEqual([t.hull, t.a, t.b, t.c]);
    expect(t.scene.root.children.map((c) => c.name)).toEqual([t.hull, t.a, t.b, t.c].map((id) => `part ${id}`));
  });

  it('parts hidden with setShown, faces edit mode hides, a preview matrix and X-Ray stay as a load would draw them', async () => {
    const t = await open();
    const xray = { ...t.scene.display, xray: true };
    t.scene.setDisplay(xray);
    t.scene.setShown(new Set([t.b]));
    const faces = new Set([0]);
    t.scene.setHiddenFaces(t.a, faces);
    t.scene.setPreview([t.c], api.translation([0, 0, 2]));
    for (const e of [rename, newImage]) {
      await t.act(t.host.edit('Step', [e]));
      const same = fresh(t.host.design, (s) => {
        s.setDisplay(xray);
        s.setShown(new Set([t.b]));
        s.setPreview([t.c], api.translation([0, 0, 2]));
      }) as { meshes: unknown[] };
      // A fresh scene has no edit mode: hide the same face in it to compare.
      const other = new ShipScene(new CachedTextures());
      other.setDisplay(xray);
      other.setShown(new Set([t.b]));
      other.setPreview([t.c], api.translation([0, 0, 2]));
      other.load(t.host.design);
      other.setHiddenFaces(t.a, faces);
      expect(same.meshes).toHaveLength(4);
      expect(snapshot(t.scene)).toEqual(snapshot(other));
    }
  });

  it('a state preview goes with materials made again, and stays through a rename', async () => {
    const t = await open();
    const { faces } = api.getPart(t.host.design, t.c)!, shown = questions.drawFaces(faces, faces.map(() => 3));
    t.scene.setStatePreview(t.c, shown);
    expect(t.scene.object(t.c)!.visible).toBe(false);
    await t.act(t.host.edit('Rename', [rename]));
    expect(t.scene.object(t.c)!.visible).toBe(false);
    expect(t.scene.overlays.children.some((o) => o.name === `door preview ${t.c}`)).toBe(true);
    await t.act(t.host.edit('Image', [newImage]));
    expect(t.scene.object(t.c)!.visible).toBe(true);
    expect(t.scene.overlays.children.some((o) => o.name === `door preview ${t.c}`)).toBe(false);
  });

  it('copies being placed go when their materials are made again, and stay through a rename', async () => {
    const t = await open();
    t.scene.setCopyPreview([t.a], api.translation([0, 0, 2]));
    await t.act(t.host.edit('Rename', [rename]));
    expect(t.scene.copyCount).toBe(1);
    await t.act(t.host.edit('Image', [newImage]));
    expect(t.scene.copyCount).toBe(0);
  });

  it('copies being placed go when a part is drawn again', async () => {
    const t = await open();
    t.scene.setCopyPreview([t.a], api.translation([0, 0, 2]));
    await t.act(t.host.edit('Unwrap', [api.unwrap([{ part: t.a }])]));
    expect(t.scene.copyCount).toBe(0);
  });
});

type Opened = Awaited<ReturnType<typeof open>>;
/** The id of the listed texture named `name`. */
const textureId = (f: Opened, name: string): string => api.surfaceOf(f.host.design, f.host.companion).textures.find((x) => x.name === name)!.id;
const painted: readonly api.Edit[] = [api.applyTexture([{ part: 2 }], { png: png(30), name: 'p' })];

/** Each edit that reports 'design': the scene equals a fresh load after it, its undo and its redo. */
const DESIGN_EDITS: readonly { name: string; extra?: readonly api.Edit[]; setup?: (f: Opened) => readonly api.Edit[]; edits: (f: Opened) => readonly api.Edit[] }[] = [
  { name: 'rename', edits: () => [rename] },
  { name: 'setVolumes', edits: () => [api.setVolumes([{ key: 'armor', m3: 70 }])] },
  { name: 'fitVolumes', extra: [api.setVolumes([{ key: 'framework', m3: 10 }], { rebalance: false })], edits: () => [api.fitVolumes()] },
  { name: 'setModule of the hull (slot 1 shows its plate)', edits: () => [api.setModule('hull', 280)] },
  { name: 'setDesignProperties of the description', edits: () => [api.setDesignProperties({ description: 'A long boat' })] },
  { name: 'setPaletteSlot with another image', edits: () => [newImage] },
  { name: 'setPaletteSlot with a library texture', edits: () => [api.setPaletteSlot(2, { texLibId: 60, image: null, imageName: null })] },
  { name: 'unwrap', edits: (f) => [api.unwrap([{ part: f.a }, { part: f.b }])] },
  { name: 'applyTexture', edits: (f) => [api.applyTexture([{ part: f.a, faces: [0] }], { png: png(30), name: 'thirty' })] },
  { name: 'moveSlot', edits: () => [api.moveSlot(2, 5)] },
  { name: 'mergeSlots', edits: () => [api.mergeSlots(3, 2, { usePicture: true })] },
  { name: 'freeSlot', extra: [api.setPaletteSlot(5, { texLibId: 0, image: png(140), imageName: 'five' })], edits: () => [api.freeSlot(5)] },
  { name: 'packPalette', extra: [api.applyTexture([{ part: 2 }], { png: png(30), name: 'p', repeats: false }), api.applyTexture([{ part: 3 }], { png: png(90), name: 'q', repeats: false })], edits: () => [api.packPalette()] },
  { name: 'replaceTextureImage', edits: () => [api.replaceTextureImage({ slot: 2 }, png(220))] },
  { name: 'atlasTextures', edits: (f) => [api.atlasTextures([{ part: f.a }], { slot: 7 } as never)] },
  { name: 'commitTextures of a layer', extra: painted, setup: (f) => [api.startStack(textureId(f, 'p'))], edits: (f) => [api.addLayer(textureId(f, 'p'), { kind: 'fill', fill: { rgba: [255, 0, 0, 255] } } as never), api.commitTextures()] },
  { name: 'stripUV', extra: painted, setup: (f) => [api.setTextureKind(textureId(f, 'p'), true)], edits: (f) => [api.stripUV([{ part: f.a, faces: [0] }], { texture: textureId(f, 'p'), v: [0, 0.5], repeatFt: 4 })] },
  { name: 'pasteParts with another picture', edits: (f) => [api.pasteParts(api.applyEdit(api.loadDesign(f.bytes), newImage).design, api.translation([0, 0, 30]))] },
  { name: 'a list with a delete and a rename', edits: (f) => [api.deletePart(f.b), rename] },
];

describe("the scene after a 'design' change equals a fresh load", () => {
  for (const c of DESIGN_EDITS) {
    it(c.name, async () => {
      const t = await open(base(c.extra ?? []));
      if (c.setup) await t.act(t.host.edit('Setup', c.setup(t)));
      await t.act(t.host.edit('Step', c.edits(t)));
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
      await t.act(t.host.undo());
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
      await t.act(t.host.redo());
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
    });
  }
});

describe('sameImages', () => {
  const of = (bytes: number[]): api.Design => ({ palette: [{ texLibId: 0, image: Uint8Array.from(bytes), imageName: 'x' }] }) as unknown as api.Design;
  it('compares the bytes, not the objects or the lengths', () => {
    expect(sameImages(of([1, 2, 3]), of([1, 2, 3]))).toBe(true);
    expect(sameImages(of([1, 2, 3]), of([1, 2, 4]))).toBe(false);
    expect(sameImages(of([1, 2, 3]), of([1, 2]))).toBe(false);
  });
});

describe('steps held back while Preview runs are drawn as one (StepGate.hold)', () => {
  const crate = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 5, 8], [x + 2, 7, 10]) });
  const lift = (id: number): api.Edit => api.transformParts([id], api.translation([0, 0, 2]));
  type Held = Awaited<ReturnType<typeof hold>>;
  async function hold() {
    const f = base();
    const { host } = await loopDoc().open(f.bytes, null);
    const scene = new ShipScene(new CachedTextures());
    scene.load(host.design);
    const steps: ToldStep[] = [];
    host.onChange((e, by, said, record) => void steps.push({ e, by, said, record, inPlace: host.inPlace }));
    const edit = async (...e: api.Edit[]): Promise<void> => {
      await host.edit('Step', e);
      await settle();
    };
    return { ...f, host, scene, steps, edit };
  }
  const cases: [string, (t: Held) => Promise<void>][] = [
    ['two parts added and one removed', async (t) => (await t.edit(crate(-9)), await t.edit(crate(-2)), await t.edit(api.deletePart(t.b)))],
    ['a step of the companion alone, and then a move', async (t) => (await t.host.companionEdit(api.setPartName(t.a, 'Crate')), await settle(), await t.edit(lift(t.a)))],
    ['one part changed twice in two ways, a rename between', async (t) => (await t.edit(lift(t.a)), await t.edit(rename), await t.edit(api.unwrap([{ part: t.a }])))],
    ['a part added, moved and removed again', async (t) => (await t.edit(crate(-9)), await t.edit(lift(t.host.design.parts.at(-1)!.id)), await t.edit(api.deletePart(t.host.design.parts.at(-1)!.id)))],
    ['a part removed, and another that took its number', async (t) => (await t.edit(api.deletePart(t.c)), await t.edit(crate(-9)))],
    ['a removal undone, after a new image', async (t) => (await t.edit(newImage), await t.edit(api.deletePart(t.a)), await t.host.undo(), await settle())],
    ['every step undone', async (t) => (await t.edit(crate(-9)), await t.edit(lift(t.a)), await t.host.undo(), await t.host.undo(), await settle())],
  ];
  for (const [what, act] of cases) {
    it(what, async () => {
      const t = await hold();
      await act(t);
      expect(t.steps.length).toBeGreaterThan(1);
      t.scene.applyChange(t.host.design, asOneStep(t.steps).record);
      expect(snapshot(t.scene)).toEqual(fresh(t.host.design));
    });
  }

  it("the marks are Claude's since the user's last step, and a step not known draws all of it", () => {
    const head = { name: false, images: false, properties: false };
    const record = { how: 'step', who: 0, added: new Uint32Array(), removed: new Uint32Array(), changed: new Uint32Array(), what: new Uint8Array(), head, companion: [], notes: [], warnings: [], overlays: null } as never;
    const step = (by: 'user' | 'claude', added: number[], changed: number[], said?: string): ToldStep => ({ e: { kind: 'parts', added, removed: [], changed }, by, said, record, inPlace: false });
    const one = asOneStep([step('claude', [], [1], 'first'), step('user', [], [2]), step('claude', [7], [3], 'then'), step('claude', [], [4])]);
    expect([one.by, one.users, one.said, one.e]).toEqual(['claude', true, 'then', { kind: 'parts', added: [7], removed: [], changed: [3, 4] }]);
    expect(asOneStep([step('claude', [], [1]), { ...step('claude', [], [2]), record: null }]).record).toBeNull();
  });
});
