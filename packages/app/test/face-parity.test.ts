// SPDX-License-Identifier: MIT
// The parity check's state half in Node: the viewport's own per-face state (material, texture and paint, sampled in JS)
// against core's faceColours, on designs built to cover the library. Library textures come as the worker sends them,
// at level 0; custom images are decoded by core here, turned as the browser's createImageBitmap turns them.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ShipScene, alphaKindOf, drawnParts, type AlphaKind, type TextureSource } from '../src/renderer/view/ship-scene';
import { libraryDataTexture } from '../src/renderer/view/library-textures';
import { ownDataTexture } from '../src/renderer/view/own-textures';
import { PAINT_ATTRIBUTE } from '../src/renderer/view/painted-material';
import { liveProgramProblems, viewFaceColours, type PixelReader } from '../src/renderer/view/face-parity';
import { compareFaceColours, compareGpuColours, designerOnlyProblems, fromWire, gpuFloor, pickDesignProbes, pickReplacement, runGpuProbes, stateFloor, toWire, type GpuProbe, type ParityResult, type ViewFaceColour } from '../src/shared/face-parity';
import { effectCoverDesign, libraryCoverDesigns, litCoverDesign, ownCoverDesign, smokeCoverDesign } from './helpers/parity-designs';
import { EffectTicker } from '../src/renderer/view/effect-clock';
import { EffectFrames } from '../src/renderer/view/effect-frames';
import { EFFECT_INT_ATTRIBUTE } from '../src/renderer/view/painted-material';
import { GLOW_ATTRIBUTE } from '../src/renderer/view/game-light';
// Test-only deep import: a real PNG for a palette slot (setPaletteSlot checks it).
import { encodePng } from '../../../tools/test/png';

/** Library answers at level 0, decoded once per id for the whole file (about 95 MB for all 129). */
const answers = new Map<number, ReturnType<typeof api.libraryTextureImage>>();
const answer = (id: number): ReturnType<typeof api.libraryTextureImage> => {
  let a = answers.get(id);
  if (!a) answers.set(id, (a = api.libraryTextureImage(id, api.libraryTexturePng(id)!)));
  return a;
};

/**
 * The view's texture source as the browser's behaves once everything has landed: library textures at level 0 (a fresh
 * DataTexture per source, so a test may spoil one), and palette images decoded by core with their rows turned bottom
 * first and flipY false, as createImageBitmap's imageOrientation 'flipY' leaves them; one that doesn't decode fails.
 */
class SettledTextures implements TextureSource {
  private readonly lib = new Map<number, THREE.DataTexture>();
  private readonly failures = new Set<number>();
  private readonly kinds = new Map<number, AlphaKind>();
  texture(slot: number, png: Uint8Array): THREE.Texture | null {
    let img: ReturnType<typeof api.libraryTextureImage>;
    try {
      img = api.libraryTextureImage(0, png);
    } catch {
      this.failures.add(slot);
      return new THREE.Texture();
    }
    const px = new Uint8Array(img.px.length);
    const row = 4 * img.w;
    for (let y = 0; y < img.h; y++) px.set(img.px.subarray((img.h - 1 - y) * row, (img.h - y) * row), y * row);
    const t = new THREE.DataTexture(px, img.w, img.h);
    // As a plain THREE.Texture holds it in the browser: mipmapped, linear.
    t.flipY = false;
    t.generateMipmaps = true;
    t.minFilter = THREE.LinearMipmapLinearFilter;
    t.magFilter = THREE.LinearFilter;
    this.kinds.set(slot, alphaKindOf(px));
    return t;
  }
  clear(): void {
    this.failures.clear();
    this.kinds.clear();
  }
  alpha(slot: number): AlphaKind | null {
    return this.kinds.get(slot) ?? null;
  }
  failed(slot: number): boolean {
    return this.failures.has(slot);
  }
  library(id: number): THREE.DataTexture {
    let t = this.lib.get(id);
    if (!t) this.lib.set(id, (t = libraryDataTexture({ ok: true, ...answer(id) })));
    return t;
  }
  libraryAlpha(id: number): AlphaKind | null {
    return alphaKindOf(answer(id).px);
  }
  libraryPending(): number {
    return 0;
  }
  /** Own pictures as the worker makes them (api.ownTextureImage on `design`), once a design is given. */
  design: api.Design | null = null;
  private readonly owns = new Map<string, THREE.DataTexture>();
  own(key: string, part: number, iconParts: 'drydock' | 'game'): THREE.Texture | null {
    let t = this.owns.get(key);
    if (t) return t;
    const img = this.design ? api.ownTextureImage(this.design, part, { iconParts }) : null;
    if (!img) return null;
    const made = ownDataTexture({ ok: true, ...img });
    this.owns.set(key, made);
    return made;
  }
  ownAlpha(key: string): AlphaKind | null {
    const t = this.owns.get(key);
    return t ? alphaKindOf(t.image.data as Uint8Array) : null;
  }
}

/** Reads a DataTexture's bytes as uploaded (rows in its data's order). */
const read: PixelReader = (tex) => {
  const img = tex.image as { data?: Uint8Array; width?: number; height?: number } | null;
  return img?.data && img.width && img.height ? { w: img.width, h: img.height, px: img.data } : null;
};

const COVER = libraryCoverDesigns();
const cover = (name: string): api.Design => COVER.find((c) => c.name === name)!.design;

/** A design drawn as the view draws it once its textures have landed, icon parts in set `icons`. */
function drawn(d: api.Design, icons: 'drydock' | 'game' = 'drydock'): { scene: ShipScene; src: SettledTextures } {
  const src = new SettledTextures();
  src.design = d;
  const scene = new ShipScene(src);
  scene.setIconParts(icons);
  scene.load(d);
  // The browser source calls this as each image decodes or fails; here they all have.
  scene.texturesArrived();
  return { scene, src };
}

/** compareFaceColours over every part the view draws; `effects` the effect options core's colors are read at. */
function parity(name: string, d: api.Design, scene: ShipScene, parts = drawnParts(d).map((p) => p.id), effects: Pick<api.FaceColourOptions, 'effects' | 'effectClock' | 'effectMs'> = {}): ParityResult {
  const sum: ParityResult = { compared: 0, skipped: { uv: 0, reduced: 0, thin: 0 }, mismatches: [] };
  for (const id of parts) {
    const core = api.faceColours(d, id, { iconParts: scene.iconParts, ...effects }) ?? [];
    const view = viewFaceColours(scene, id, core.map((c) => (c ? c.uv : null)), read);
    const r = compareFaceColours(name, id, core, view);
    sum.compared += r.compared;
    sum.skipped.uv += r.skipped.uv;
    sum.skipped.reduced += r.skipped.reduced;
    sum.skipped.thin += r.skipped.thin;
    sum.mismatches.push(...r.mismatches);
  }
  return sum;
}

/** The face of part `part` whose slot shows library id `id`, and that slot's look material. */
function faceShowing(scene: ShipScene, d: api.Design, part: number, id: number): { face: number; material: THREE.MeshLambertMaterial } {
  const core = api.faceColours(d, part)!;
  const face = core.findIndex((c) => c?.source.kind === 'library' && c.source.id === id);
  expect(face).toBeGreaterThanOrEqual(0);
  return { face, material: scene.faceDrawing(part, face)!.material };
}

describe('the parity check: state half', () => {
  it('every library id draws the color core gives', () => {
    let compared = 0;
    const seen = new Set<number>();
    for (const { name, design } of COVER) {
      const { scene } = drawn(design);
      const r = parity(name, design, scene);
      expect(r.mismatches.slice(0, 20), name).toEqual([]);
      expect(r.skipped, name).toEqual({ uv: 0, reduced: 0, thin: 0 });
      compared += r.compared;
      for (const p of drawnParts(design)) for (const c of api.faceColours(design, p.id)!) if (c?.source.kind === 'library') seen.add(c.source.id);
      scene.dispose();
    }
    expect(compared).toBeGreaterThanOrEqual(129);
    // Every id shows (200 as 0), every plate among them.
    expect([...seen].sort((a, b) => a - b)).toEqual(Array.from({ length: 129 }, (_, i) => i));
  });

  it('a missing paint layer fails, naming the design, part and face', () => {
    const d = cover('lib-0');
    const { scene } = drawn(d);
    const paint = (scene.object(1) as THREE.Mesh).geometry.getAttribute(PAINT_ATTRIBUTE) as THREE.BufferAttribute;
    (paint.array as Float32Array).fill(0);
    const r = parity('lib-0', d, scene, [1]);
    expect(r.mismatches.some((m) => /^lib-0 part 1 face 0: paint/.test(m))).toBe(true);
  });

  it('a missing texture layer fails', () => {
    const d = cover('lib-0');
    const { scene } = drawn(d);
    const { face, material } = faceShowing(scene, d, 2, 5);
    material.map = null;
    const r = parity('lib-0', d, scene, [2]);
    expect(r.mismatches.some((m) => m.startsWith(`lib-0 part 2 face ${face}: source`))).toBe(true);
  });

  it('a wrong wrap or color space fails', () => {
    const d = cover('lib-8');
    {
      const { scene } = drawn(d);
      const { face, material } = faceShowing(scene, d, 2, 123);
      // Face 12 probes above the texture, at v 1.25, where clamping and repeating read different rows.
      expect(api.faceColours(d, 2)![face]!.uv[1]).toBe(1.25);
      material.map!.wrapT = THREE.RepeatWrapping;
      const r = parity('lib-8', d, scene, [2]);
      expect(r.mismatches.some((m) => m.startsWith(`lib-8 part 2 face ${face}: wrapT`))).toBe(true);
      expect(r.mismatches.some((m) => m.startsWith(`lib-8 part 2 face ${face}: texel`))).toBe(true);
    }
    {
      const { scene } = drawn(d);
      const { face, material } = faceShowing(scene, d, 2, 123);
      material.map!.colorSpace = THREE.NoColorSpace;
      const r = parity('lib-8', d, scene, [2]);
      expect(r.mismatches.some((m) => m.startsWith(`lib-8 part 2 face ${face}: colour`))).toBe(true);
    }
  });

  it('rows the wrong way up fail', () => {
    const d = cover('lib-8');
    const { scene } = drawn(d);
    const { face, material } = faceShowing(scene, d, 2, 123);
    material.map!.flipY = false;
    const r = parity('lib-8', d, scene, [2]);
    expect(r.mismatches.some((m) => m.startsWith(`lib-8 part 2 face ${face}: texel`))).toBe(true);
  });

  it('a UV transform on the map fails', () => {
    const d = cover('lib-0');
    for (const spoil of [(t: THREE.Texture) => t.offset.set(0.25, 0), (t: THREE.Texture) => t.repeat.set(2, 1), (t: THREE.Texture) => void (t.rotation = 0.5)]) {
      const { scene } = drawn(d);
      const { face, material } = faceShowing(scene, d, 2, 5);
      spoil(material.map!);
      const r = parity('lib-0', d, scene, [2]);
      expect(r.mismatches.some((m) => m.startsWith(`lib-0 part 2 face ${face}: uvTransform`))).toBe(true);
    }
  });

  it("an image's wrap is checked too", () => {
    let d = cover('lib-0');
    d = api.applyEdit(d, api.setPaletteSlot(2, { texLibId: 0, image: encodePng(2, 2, new Uint8Array(12).fill(90)), imageName: 'flat' })).design;
    const { scene } = drawn(d);
    const core = api.faceColours(d, 2)!;
    const face = core.findIndex((c) => c?.source.kind === 'image');
    expect(face).toBeGreaterThanOrEqual(0);
    expect(parity('lib-0', d, scene, [2]).mismatches).toEqual([]);
    scene.faceDrawing(2, face)!.material.map!.wrapS = THREE.ClampToEdgeWrapping;
    expect(parity('lib-0', d, scene, [2]).mismatches.some((m) => m.startsWith(`lib-0 part 2 face ${face}: wrapS`))).toBe(true);
  });

  it('a reduced level is skipped and counted', () => {
    const d = cover('lib-0');
    const { scene } = drawn(d);
    // Slot 0 shows id 0 on face 1 of each part (face 0 is slot 1, the plate).
    const { material } = faceShowing(scene, d, 2, 0);
    material.map!.userData.level = 1;
    const r = parity('lib-0', d, scene, [2]);
    expect(r.skipped.reduced).toBe(1);
    expect(r.mismatches).toEqual([]);
  });

  it('name, flag, station, screen and icon parts draw the color core gives, in either icon set', () => {
    const { design: d, ids } = ownCoverDesign();
    const drawnIds = drawnParts(d).map((p) => p.id);
    // The old-style console is left out, as the designer leaves it out; every other part is drawn.
    expect(drawnIds).not.toContain(ids.ConsoleHelm);
    for (const [type, id] of Object.entries(ids)) if (type !== 'ConsoleHelm') expect(drawnIds, type).toContain(id);
    for (const set of ['drydock', 'game'] as const) {
      const { scene } = drawn(d, set);
      const r = parity('own-cover', d, scene);
      expect(r.mismatches, set).toEqual([]);
      const own = drawnIds.flatMap((id) => api.faceColours(d, id, { iconParts: set })!.filter((c) => c?.source.kind === 'own'));
      expect(own.length, set).toBeGreaterThan(0);
      expect(r.compared, set).toBe(drawnIds.reduce((n, id) => n + api.faceColours(d, id, { iconParts: set })!.filter((c) => c !== null && !c.skip).length, 0));
      // The scene drawn with one set fails against core's other set on every icon part's picture.
      const other = set === 'drydock' ? 'game' : 'drydock';
      const crossed = compareFaceColours('own-cover', ids.BerthCapt!, api.faceColours(d, ids.BerthCapt!, { iconParts: other })!, viewFaceColours(scene, ids.BerthCapt!, api.faceColours(d, ids.BerthCapt!, { iconParts: other })!.map((c) => c?.uv ?? null), read));
      expect(crossed.mismatches.some((m) => / source /.test(m)), set).toBe(true);
    }
  });

  it('a broken image is compared, not skipped', () => {
    const d = cover('lib-9');
    expect(api.slotSources(d)[1]!.kind).toBe('image');
    const { scene, src } = drawn(d);
    expect(src.failed(1)).toBe(true);
    let onSlot1 = 0;
    for (const p of drawnParts(d)) {
      const core = api.faceColours(d, p.id)!;
      onSlot1 += core.filter((c) => c?.source.kind === 'library' && c.source.plate).length;
    }
    expect(onSlot1).toBe(3);
    const r = parity('lib-9', d, scene);
    expect(r.mismatches).toEqual([]);
    expect(r.skipped).toEqual({ uv: 0, reduced: 0, thin: 0 });
    expect(r.compared).toBe(3 * api.faceColours(d, 1)!.length);
  });

  it("the glow attribute matches core's corner glow", () => {
    const { name, design: d } = litCoverDesign();
    const { scene } = drawn(d);
    const r = parity(name, d, scene);
    expect(r.mismatches).toEqual([]);
    expect(r.compared).toBe(7);
    // The faces glow as stored (0.3 and 0.9 among them), and self-illumination reaches the view as stored.
    const core = api.faceColours(d, 1)!;
    expect(core.map((c) => +c!.vertexGlow[0].toFixed(4))).toEqual([0, 77, 0, 230, 0, 0, 77].map((x) => +(x / 255).toFixed(4)));
    expect(core.map((c) => c!.glow)).toEqual([0, 0.5, 1, 0, 0, 0.5, 0]);
    // The view without its glow attribute: every glowing face is a mismatch on vertexGlow.
    const glow = (scene.object(1) as THREE.Mesh).geometry.getAttribute(GLOW_ATTRIBUTE) as THREE.BufferAttribute;
    (glow.array as Float32Array).fill(0);
    const bad = parity(name, d, scene);
    expect(bad.mismatches.filter((m) => /: vertexGlow /.test(m))).toHaveLength(3);
    expect(bad.mismatches[0]).toMatch(/^lit-cover part 1 face 1: vertexGlow viewport \[0, 0, 0\], core /);
    scene.dispose();
    // The smoke's design carries the same faces through a save and load, glow and all.
    const smoke = api.loadDesign(smokeCoverDesign().bytes);
    const litPart = smoke.parts.at(-1)!.id;
    expect(api.faceColours(smoke, litPart)!.map((c) => +c!.vertexGlow[0].toFixed(4))).toEqual(core.map((c) => +c!.vertexGlow[0].toFixed(4)));
    expect(api.faceColours(smoke, litPart)!.map((c) => c!.glow)).toEqual(core.map((c) => c!.glow));
  });
});

/** A core colour for the GPU tests: face `face`, the given look, everything else plain. */
function fc(face: number, o: Partial<Record<'texel' | 'colour' | 'paint', number[]>> & { opacity?: number; drawn?: boolean; skip?: 'own' | 'uv'; id?: number } = {}): api.FaceColour {
  const texel = o.texel ?? [100, 110, 120, 255];
  return {
    face,
    source: { kind: 'library', id: o.id ?? 3, plate: false },
    uv: [0.5, 0.5],
    storedUv: [0.5, 0.5],
    size: [4, 4],
    texel,
    drawn: o.drawn ?? true,
    paint: o.paint ?? [0, 0, 0, 0],
    colour: o.colour ?? texel.slice(0, 3),
    opacity: o.opacity ?? 1,
    glow: 0,
    vertexGlow: [0, 0, 0],
    ...(o.skip ? { skip: o.skip } : {}),
  } as unknown as api.FaceColour;
}

describe('the parity check: GPU comparison and probes', () => {
  it('compareGpuColours leaves out cut, see-through and skipped faces', () => {
    const core = [fc(0), fc(1, { texel: [10, 10, 10, 128] }), fc(2, { opacity: 0.5 }), fc(3, { skip: 'uv' }), fc(4, { drawn: false, texel: [0, 0, 0, 0] }), fc(5)];
    const wrong: [number, number, number] = [255, 0, 255];
    const gpu = core.map((c, i) => ({ face: i, rgb: i === 0 ? ([102, 108, 123] as [number, number, number]) : wrong }));
    const r = compareGpuColours('g', 7, core, gpu);
    // Face 0 within 4/255; face 5 eligible and wrong; the rest left out.
    expect(r.compared).toBe(2);
    expect(r.mismatches).toHaveLength(1);
    expect(r.mismatches[0]).toMatch(/^g part 7 face 5: gpu colour viewport \[255, 0, 255\], core \[100, 110, 120\]$/);
    // A face core draws that the GPU didn't is named too, by the probe's face.
    expect(compareGpuColours('g', 7, [fc(0), fc(1)], [null], [{ face: 1 }]).mismatches[0]).toMatch(/^g part 7 face 1: drawn/);
    // A face too thin to cover a pixel is counted and left out.
    const thin = compareGpuColours('g', 7, [fc(0)], [{ face: 0, rgb: null }]);
    expect(thin).toEqual({ compared: 0, skipped: { uv: 0, reduced: 0, thin: 1 }, mismatches: [] });
  });

  it('compareGpuColours with a light compares the lit colour core gives (litFaceColour)', () => {
    const c = { ...fc(0, { texel: [200, 100, 0, 255] }), glow: 0.5, vertexGlow: [0.3, 0, 0] } as api.FaceColour;
    const lit = api.litFaceColour(c, 0.25);
    expect(lit).toEqual([185, 63, 0]);
    expect(compareGpuColours('g', 7, [c], [{ face: 0, rgb: [...lit] }], undefined, 0.25).mismatches).toEqual([]);
    // The unlit colour under that light is a mismatch, and the light is named.
    const r = compareGpuColours('g', 7, [c], [{ face: 0, rgb: [200, 100, 0] }], undefined, 0.25);
    expect(r.mismatches).toEqual(['g part 7 face 0: gpu colour at light 0.25 viewport [200, 100, 0], core [185, 63, 0]']);
    // Light 1, the default, is the unlit colour.
    expect(compareGpuColours('g', 7, [c], [{ face: 0, rgb: [200, 100, 0] }]).mismatches).toEqual([]);
  });

  it('pickDesignProbes takes a small fixed set covering every look of the design', () => {
    // Two parts: 60 faces of one library id bare, then one each of another id, half paint, full paint and glow.
    const glow = { ...fc(3, { id: 9 }), glow: 1 } as api.FaceColour;
    const parts = [
      { part: 1, core: Array.from({ length: 60 }, (_, i) => fc(i)) },
      { part: 2, core: [fc(0, { id: 9 }), fc(1, { id: 9, paint: [1, 0, 0, 0.5] }), fc(2, { id: 9, paint: [0, 1, 0, 1] }), glow, fc(4, { id: 9, opacity: 0.5 })] },
    ];
    const probes = pickDesignProbes(parts, 12);
    expect(probes).toHaveLength(12);
    expect(probes.slice(0, 5).map((p) => `${p.part}:${p.face}`)).toEqual(['1:0', '2:0', '2:1', '2:2', '2:3']);
    // The see-through face is never probed; the same design gives the same set.
    expect(probes.some((p) => p.part === 2 && p.face === 4)).toBe(false);
    expect(pickDesignProbes(parts, 12)).toEqual(probes);
  });

  it('pickDesignProbes takes every distinct look before repeats, and never a face the GPU half leaves out', () => {
    const looks = [{ id: 1 }, { id: 2 }, { id: 2, paint: [1, 0, 0, 0.5] }];
    const core = Array.from({ length: 100 }, (_, i) => fc(i, i === 97 ? looks[1] : i === 98 ? looks[2] : looks[0]));
    const probes = pickDesignProbes([{ part: 1, core }], 10);
    expect(probes).toHaveLength(10);
    const key = (f: number): string => JSON.stringify([core[f]!.source, core[f]!.paint]);
    expect(new Set(probes.slice(0, 3).map((p) => key(p.face))).size).toBe(3);
    expect(new Set(probes.map((p) => p.face)).size).toBe(10);
    for (const p of probes) expect(p.uv).toEqual(core[p.face]!.uv);
    expect(pickDesignProbes([{ part: 1, core: [fc(0, { skip: 'own' }), fc(1, { opacity: 0.5 }), null] }], 10)).toEqual([]);
  });

  it('a thin probe is replaced by another face of the same look', () => {
    const parts = [{ part: 1, core: [fc(0), fc(1, { id: 9 }), fc(2), fc(3, { id: 9 })] }];
    const used = new Set(['1:0', '1:1']);
    expect(pickReplacement(parts, { part: 1, face: 1 }, used)).toEqual({ part: 1, face: 3, uv: [0.5, 0.5] });
    used.add('1:3');
    expect(pickReplacement(parts, { part: 1, face: 1 }, used)).toBeNull();
  });
});

describe('the parity check: floors', () => {
  const totals = (compared: number, uv = 0, reduced = 0) => ({ compared, skipped: { uv, reduced, thin: 0 } });
  it('a state half that compared nothing, held textures reduced on Windows, or skipped more UVs than pinned fails', () => {
    expect(stateFloor('d', totals(10), { windows: true, uvCeiling: 0 })).toEqual([]);
    expect(stateFloor('d', totals(0), { windows: true, uvCeiling: 0 })[0]).toMatch(/^d: compared no face/);
    expect(stateFloor('d', totals(10, 0, 3), { windows: true, uvCeiling: 0 })[0]).toMatch(/^d: 3 faces at a reduced level/);
    expect(stateFloor('d', totals(10, 0, 3), { windows: false, uvCeiling: 0 })).toEqual([]);
    expect(stateFloor('d', totals(10, 13), { windows: true, uvCeiling: 12 })[0]).toMatch(/^d: 13 faces skipped for their UV, more than 12/);
  });

  it('a part the designer draws no face of is not one the view leaves out (a door stored in a state it has no mesh for)', () => {
    let d = api.newDesign('spacecraft', 'door');
    d = api.applyEdit(d, api.addPartOfType('Door', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    const id = d.parts.at(-1)!.id;
    // The builder stores Closed only; stored Open, the door has no mesh to draw, in the designer or a ship.
    d = api.applyEdit(d, api.setPartState(id, api.DOOR_STATES.Open)).design;
    expect(api.designerFaces(d, id)).not.toBeNull();
    expect(api.faceColours(d, id)!.some((c) => c !== null)).toBe(false);
    const drawnIds = new Set(drawnParts(d).map((p) => p.id));
    expect(drawnIds.has(id)).toBe(false);
    expect(designerOnlyProblems('door', d, drawnIds)).toEqual({ allowed: 0, lines: [] });
  });

  it('a part the designer draws and the view leaves out fails, whatever its type', () => {
    let d = api.newDesign('spacecraft', 'only');
    d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([-8, -8, -8], [8, 8, 0]) })).design;
    d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [0, 0, 0.02], facing: [1, 0, 0] } as never)).design;
    const hullId = d.parts[0]!.id;
    const drawnIds = new Set(drawnParts(d).map((p) => p.id));
    expect(designerOnlyProblems('only', d, drawnIds)).toEqual({ allowed: 0, lines: [] });
    const sketch = d.parts.at(-1)!.id;
    expect(drawnIds.has(sketch)).toBe(true);
    drawnIds.delete(sketch);
    expect(designerOnlyProblems('only', d, drawnIds).lines).toEqual([`only part ${sketch} (Sketch): the designer draws it, the view doesn't`]);
    drawnIds.add(sketch);
    // The hull left out of the view's list: named.
    drawnIds.delete(hullId);
    expect(designerOnlyProblems('only', d, drawnIds).lines).toEqual([`only part ${hullId} (Hull): the designer draws it, the view doesn't`]);
  });

  it('a GPU run that read fewer colours than it probed, less truly degenerate faces, fails', () => {
    expect(gpuFloor('d', { sent: 10, read: 9, thin: 1, replaced: 0, compared: 9 })).toEqual([]);
    expect(gpuFloor('d', { sent: 10, read: 8, thin: 1, replaced: 0, compared: 8 })[0]).toMatch(/^d: the GPU read 8 of 10 probes/);
    expect(gpuFloor('d', { sent: 0, read: 0, thin: 0, replaced: 0, compared: 0 })[0]).toMatch(/^d: the GPU probed no face/);
    // Every probe degenerate: read 0 of 3, all 3 degenerate, compared none.
    expect(gpuFloor('d', { sent: 3, read: 0, thin: 1, replaced: 2, compared: 0 })[0]).toMatch(/^d: the GPU compared no face/);
  });

  /** A GPU that reads core's colour back, except for the faces in `degenerate` ("part:face"), which come back too thin. */
  const fakeGpu = (core: readonly api.FaceColour[], degenerate: ReadonlySet<string>, missed: ReadonlySet<string> = new Set()) =>
    async (jobs: { part: number; probes: { face: number }[] }[]): Promise<GpuProbe[][]> =>
      jobs.map((j) => j.probes.map((p): GpuProbe => (missed.has(`${j.part}:${p.face}`) ? null : { face: p.face, rgb: degenerate.has(`${j.part}:${p.face}`) ? null : ([...core[p.face]!.colour] as [number, number, number]) })));

  it('a degenerate probe replaced by another face of its look passes the floor, as the replacement loop runs it', async () => {
    // Faces 0 and 2 share a look, 1 and 3 another; two probes pick faces 0 and 1, and face 0 comes back degenerate.
    const core = [fc(0), fc(1, { id: 9 }), fc(2), fc(3, { id: 9 })];
    const pool = [{ part: 1, core }];
    const run = await runGpuProbes('d', pool, 2, fakeGpu(core, new Set(['1:0'])));
    expect(run).toMatchObject({ sent: 3, read: 2, thin: 0, replaced: 1, mismatches: [] });
    expect(gpuFloor('d', run)).toEqual([]);
    // With no other face of its look, it counts as degenerate, and the run still passes.
    const alone = await runGpuProbes('d', [{ part: 1, core: core.slice(0, 2) }], 2, fakeGpu(core, new Set(['1:0'])));
    expect(alone).toMatchObject({ sent: 2, read: 1, thin: 1, replaced: 0 });
    expect(gpuFloor('d', alone)).toEqual([]);
    // A face the GPU drew nothing for is a mismatch and fails the floor too.
    const lost = await runGpuProbes('d', pool, 2, fakeGpu(core, new Set(), new Set(['1:1'])));
    expect(lost.mismatches[0]).toMatch(/^d part 1 face 1: drawn/);
    expect(gpuFloor('d', lost)[0]).toMatch(/^d: the GPU read 1 of 2 probes/);
  });

  it('a degenerate probe in the last round counts as degenerate, its replacement never drawn', async () => {
    // Every face of the look degenerate: each round replaces the last, until the rounds run out.
    const core = Array.from({ length: 10 }, (_, i) => fc(i));
    const run = await runGpuProbes('d', [{ part: 1, core }], 1, fakeGpu(core, new Set(core.map((c) => `1:${c.face}`))), 3);
    expect(run).toMatchObject({ sent: 3, read: 0, thin: 1, replaced: 2, compared: 0 });
    // Nothing compared: the run counts for nothing.
    expect(gpuFloor('d', run)).toEqual(['d: the GPU compared no face']);
  });
});

describe('the page answers', () => {
  it('non-finite numbers cross the wire as themselves, and never compare equal', () => {
    const back = fromWire(toWire({ a: [NaN, Infinity, -Infinity, 1.5, null] })) as { a: unknown[] };
    expect(back.a[0]).toBeNaN();
    expect(back.a.slice(1)).toEqual([Infinity, -Infinity, 1.5, null]);
    // A view whose paint, opacity or glow isn't a finite number fails against any core value, 0 included.
    const core = [fc(0, { paint: [0, 0, 0, 0] })];
    const good: ViewFaceColour = {
      face: 0, source: core[0]!.source as api.SlotSource, storedUv: [0.5, 0.5], texel: [100, 110, 120, 255], paint: [0, 0, 0, 0], colour: [100, 110, 120], opacity: 1, glow: 0, vertexGlow: [0, 0, 0],
      texture: { wrapS: 'repeat', wrapT: 'repeat', mipmaps: true, minFilter: 'linear-mipmap-linear', level: 0, uvIdentity: true },
    };
    expect(compareFaceColours('w', 1, core, [good]).mismatches).toEqual([]);
    const spoil = (o: Partial<ViewFaceColour>): string[] => compareFaceColours('w', 1, core, [fromWire(toWire({ ...good, ...o })) as ViewFaceColour]).mismatches;
    expect(spoil({ paint: [NaN, 0, 0, 0] })[0]).toMatch(/^w part 1 face 0: paint/);
    expect(spoil({ glow: NaN })[0]).toMatch(/^w part 1 face 0: glow/);
    expect(spoil({ glow: null as unknown as number })[0]).toMatch(/^w part 1 face 0: glow/);
    expect(spoil({ colour: [100, 110, Infinity] })[0]).toMatch(/^w part 1 face 0: colour/);
  });
});

describe('the live draw', () => {
  /** A renderer's properties as three keeps them, for materials drawn with `progs` (each: the compiled version and whether its program samples a map). */
  const props = (progs: Map<THREE.Material, { version: number; map: boolean } | null>) => ({
    get: (m: THREE.Material) => {
      const p = progs.get(m);
      return p ? { __version: p.version, currentProgram: { getUniforms: () => ({ map: p.map ? { map: {} } : {} }) } } : {};
    },
  });
  it("a map set without needsUpdate, or a pending rebuild, fails: the compiled program isn't the material", () => {
    const tex = new THREE.Texture();
    const ok = new THREE.MeshLambertMaterial({ map: tex });
    const swapped = new THREE.MeshLambertMaterial();
    const stale = new THREE.MeshLambertMaterial();
    const unseen = new THREE.MeshLambertMaterial();
    const progs = new Map<THREE.Material, { version: number; map: boolean } | null>([
      [ok, { version: ok.version, map: true }],
      [swapped, { version: swapped.version, map: false }],
      [stale, { version: stale.version, map: false }],
    ]);
    swapped.map = tex; // three's classic slip: the program keeps no map
    stale.needsUpdate = true; // drawn before the change, not since
    const r = liveProgramProblems([ok, swapped, stale, unseen], props(progs));
    expect(r.checked).toBe(3);
    expect(r.undrawn).toBe(1);
    expect(r.problems).toEqual(['material 1: the map is set but its program samples none', 'material 2: changed since its program was built']);
  });
});

describe('surface effects against core (Surface A Task 6)', () => {
  /** effectCoverDesign drawn with an effect source as the app wires it: the ticker at { step: 2, rand: 4 } in High, the frames core's. */
  async function drawnWithEffects(): Promise<{ name: string; design: api.Design; scene: ShipScene; ms: number }> {
    const { name, design } = effectCoverDesign();
    const { scene } = drawn(design);
    // 1,334 ms: step 2 of its second (fround(0.334) x 6 = 2.004); the roll gives 4.
    const ms = 1334;
    const ticker = new EffectTicker({ now: () => ms, roll: () => 4, visible: () => true, anyEffectInSight: () => true, invalidate: () => undefined });
    ticker.state = 'high';
    ticker.playing = true;
    ticker.tick();
    const frames = new EffectFrames({
      fetch: async (file) => {
        const img = api.effectFrameImage(file)!;
        return { ok: true, id: 0, shownId: 0, w: img.w, h: img.h, px: img.px.slice(), level: 0, wrapV: 'repeat' };
      },
      arrived: () => undefined,
    });
    const source = { texture: (e: number) => { const f = ticker.frame(e); return f ? frames.texture(f) : null; }, pending: () => frames.pending() };
    scene.setEffectSource(source);
    while (frames.pending() > 0) await new Promise((r) => setTimeout(r, 0));
    scene.refreshEffects();
    expect(ticker.clock).toEqual({ step: 2, rand: 4 });
    return { name, design, scene, ms };
  }

  it("the view's effect frame is core's for the same clock", async () => {
    const { name, design, scene, ms } = await drawnWithEffects();
    const r = parity(name, design, scene, undefined, { effects: 'high', effectClock: { step: 2, rand: 4 }, effectMs: ms });
    expect(r.mismatches).toEqual([]);
    expect(r.compared).toBe(18);
    // Every face shows a frame, the sequential ones at frame 3 and the random ones at frame 5.
    const files = drawnParts(design).flatMap((p) => api.faceColours(design, p.id, { effects: 'high', effectClock: { step: 2, rand: 4 }, effectMs: ms })!.map((c) => c!.effect?.file));
    expect(files).toContain('EffCapacitor3.png');
    expect(files).toContain('EffManeuver5.png');
    expect(files.every((f) => typeof f === 'string')).toBe(true);
    // Read at another clock, core differs: the check would see a stale frame.
    const other = parity(name, design, scene, undefined, { effects: 'high', effectClock: { step: 3, rand: 1 }, effectMs: ms });
    expect(other.mismatches.some((m) => m.includes(': effect '))).toBe(true);
  });

  it('an effect drawn at the wrong intensity fails', async () => {
    const { name, design, scene, ms } = await drawnWithEffects();
    for (const id of scene.ids()) {
      const a = (scene.object(id) as THREE.Mesh).geometry.getAttribute(EFFECT_INT_ATTRIBUTE) as THREE.BufferAttribute;
      for (let i = 0; i < a.count; i++) a.setX(i, 1);
    }
    const r = parity(name, design, scene, undefined, { effects: 'high', effectClock: { step: 2, rand: 4 }, effectMs: ms });
    // The maneuver strip (0.25) and the faded capacitor strip now differ from core; the rest are at 1 already.
    expect(r.mismatches.length).toBeGreaterThan(0);
    expect(r.mismatches.every((m) => m.includes(': intensity '))).toBe(true);
    expect(r.mismatches.some((m) => m.startsWith(`${name} part 3 `))).toBe(true);
  });
});
