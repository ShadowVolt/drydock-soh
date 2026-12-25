// SPDX-License-Identifier: MIT
// Things that arrive after the change that asked for them (wire edges, images, library textures, own pictures, effect
// frames, UV displays) around a partial redraw (ShipScene.applyChange): once everything has landed, the scene draws as
// one that loaded the same design afresh.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_DISPLAY, hostWires, type DisplayState, type WireSource } from '../src/renderer/view/display-modes';
import { LibraryTextures } from '../src/renderer/view/library-textures';
import { OwnTextures } from '../src/renderer/view/own-textures';
import { PaintedMaterial } from '../src/renderer/view/painted-material';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { UvDisplays } from '../src/renderer/view/uv-displays';
import { BrowserTextures } from '../src/renderer/view/viewport';
import type { LibraryTextureAnswer, OwnTextureAnswer } from '../src/shared/library-texture';
import { viewFaces } from '../src/shared/view-faces';
import { wireOfTopology, type WireAnswer } from '../src/shared/wire-edges';
// Test-only deep import: real PNGs for palette slots.
import { encodePng } from '../../../tools/test/png';
import { loopDoc, settle } from './helpers/loop-host';
import { effectCoverDesign } from './helpers/parity-designs';
import { redraw } from './helpers/redraw';

const png = (grey: number): Uint8Array => encodePng(2, 2, new Uint8Array(12).fill(grey));

/** Three boxes: two on slot 2's image, the third on slot 3's library texture. */
function ship(): { d: api.Design; a: number; b: number; c: number } {
  let d = api.newDesign('spacecraft', 'Late') as api.Design;
  const add = (x: number): number => {
    d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([x, 0, 8], [x + 3, 3, 11]) })).design;
    return d.parts.at(-1)!.id;
  };
  const [a, b, c] = [add(-9), add(-2), add(5)];
  d = api.applyEdits(d, [
    api.setPaletteSlot(2, { texLibId: 0, image: png(80), imageName: 'two' }),
    api.setPaletteSlot(3, { texLibId: 12, image: null, imageName: null }),
    api.setFaceAttributes(a, [0, 1, 2, 3, 4, 5], { texIndex: 2 } as never),
    api.setFaceAttributes(b, [0, 1, 2, 3, 4, 5], { texIndex: 2 } as never),
    api.setFaceAttributes(c, [0, 1, 2, 3, 4, 5], { texIndex: 3 } as never),
  ]).design;
  return { d, a, b, c };
}

const rename = (d: api.Design): api.Design => api.applyEdit(d, api.setDesignProperties({ name: 'Renamed' })).design;

/** What is drawn, as plain data: each mesh's materials, and the display modes' wires and back faces. */
function drawn(s: ShipScene): unknown {
  const material = (m: THREE.Material): unknown =>
    m instanceof PaintedMaterial
      ? { source: m.userData.source, map: m.map ? ((m.map.image as { data?: ArrayLike<number> } | null)?.data?.[0] ?? (m.map.image as { tag?: number } | null)?.tag ?? m.map.userData.tag ?? 'undecoded') : null, effect: m.effectMap?.userData.tag ?? null, alpha: m.alphaTest, transparent: m.transparent }
      : { visible: m.visible, side: m.side, transparent: m.transparent };
  // A parts change puts its parts last (older than this test), so by id.
  const meshes = s.ids().sort((x, y) => x - y).map((id) => ({ id, materials: ((s.object(id) as THREE.Mesh).material as THREE.Material[]).map(material) }));
  const extras: string[] = [];
  s.overlays.traverse((o) => {
    if (/^(wire|back) of /.test(o.name)) extras.push(`${o.name} ${o.visible} ${(o as THREE.LineSegments).geometry.index?.count ?? '-'}`);
  });
  return { meshes, extras: extras.sort() };
}

const MODES: Record<string, DisplayState> = {
  solid: DEFAULT_DISPLAY,
  xray: { ...DEFAULT_DISPLAY, xray: true },
  wireframe: { ...DEFAULT_DISPLAY, shading: 'wireframe' },
  orientation: { ...DEFAULT_DISPLAY, faceOrientation: true },
  all: { shading: 'wireframe', xray: true, faceOrientation: true },
};

const none: TextureSource = { texture: () => null, clear: () => undefined };
const coreWire = (d: api.Design, id: number): WireAnswer => {
  const faces = viewFaces(d, id)!.faces;
  return { ok: true, wire: wireOfTopology(faces, api.meshTopology(faces)) };
};

describe('wire edges on their way when the design changes', () => {
  for (const [mode, state] of Object.entries(MODES)) {
    for (const kind of ['design', 'parts'] as const) {
      it(`every part ends with its wire: an edit of kind ${kind} ahead of the answers, ${mode}`, async () => {
        const { d, a } = ship();
        const { host } = await loopDoc().open(api.saveDesign(d), null);
        const source = hostWires(() => host);
        const s = new ShipScene(none, { wires: source });
        s.load(host.design);
        host.onChange((_e, _by, _said, record) => s.applyChange(host.design, record));
        // The edit goes to the worker first; the wires are asked for before the page has its step.
        const edit = kind === 'design' ? api.setDesignProperties({ name: 'N' }) : api.transformParts([a], api.translation([0, 1, 0]));
        const sent = host.edit('e', [edit]);
        s.setDisplay(state);
        await sent;
        await settle();
        await settle();
        const fresh = new ShipScene(none, { wires: source });
        fresh.setDisplay(state);
        fresh.load(host.design);
        await settle();
        expect(drawn(s)).toEqual(drawn(fresh));
      });
    }
  }

  it('hostWires asks again at once when the page had its step while the question was out', async () => {
    const changes = new Set<() => void>();
    const waiting: ((a: WireAnswer) => void)[] = [];
    const host = { wire: (): Promise<WireAnswer> => new Promise((r) => void waiting.push(r)), onChange: (fn: () => void) => (changes.add(fn), () => void changes.delete(fn)) };
    let got: WireAnswer | null = null;
    void hostWires(() => host)(1).then((a) => void (got = a));
    // A burst longer than the three waits: each step lands before its stale answer.
    for (let i = 0; i < 6; i++) {
      for (const fn of [...changes]) fn();
      waiting.shift()!({ ok: false, stale: true });
      await settle();
      expect(waiting.length).toBe(1);
    }
    waiting.shift()!(coreWire(ship().d, 1));
    await settle();
    expect(got).toMatchObject({ ok: true });
    expect(changes.size).toBe(0);
  });

  for (const kind of ['design', 'parts'] as const) {
    it(`a part whose answer stayed stale is asked for again at a change of kind ${kind} that leaves it alone`, async () => {
      const { d, a } = ship();
      let now = d;
      let stale = true;
      const source: WireSource = async (id) => (stale ? { ok: false, stale: true } : coreWire(now, id));
      const s = new ShipScene(none, { wires: source });
      s.load(d);
      s.setDisplay(MODES.wireframe!);
      await settle();
      expect((drawn(s) as { extras: string[] }).extras).toEqual([]);
      stale = false;
      if (kind === 'design') {
        now = rename(d);
        redraw(s, now);
      } else {
        now = api.applyEdit(d, api.transformParts([a], api.translation([0, 1, 0]))).design;
        redraw(s, now);
      }
      await settle();
      expect((drawn(s) as { extras: string[] }).extras).toHaveLength(3);
    });
  }
});

describe('images on their way when the design changes', () => {
  afterEach(() => vi.unstubAllGlobals());

  /** The browser's source with its decodes held: `decode()` lets them all land, each bitmap tagged with its PNG's last bytes. */
  function held() {
    const decodes: (() => void)[] = [];
    vi.stubGlobal('createImageBitmap', (blob: Blob) =>
      new Promise((resolve) => {
        const bytes = blob.arrayBuffer();
        decodes.push(() => void bytes.then((b) => resolve({ tag: new Uint8Array(b).reduce((h, x) => (h * 31 + x) | 0, 0), width: 2, height: 2, close: () => undefined })));
      }),
    );
    const library: ((a: LibraryTextureAnswer) => void)[] = [];
    const scenes: ShipScene[] = [];
    const landed = (): void => scenes.forEach((s) => s.texturesArrived());
    const make = (): ShipScene => {
      const lib = new LibraryTextures({ fetch: () => new Promise((r) => void library.push(r)), arrived: landed, missing: () => undefined });
      const s = new ShipScene(new BrowserTextures(landed, lib));
      scenes.push(s);
      return s;
    };
    const land = async (): Promise<void> => {
      decodes.splice(0).forEach((f) => f());
      library.splice(0).forEach((r) => r({ ok: true, shownId: 12, w: 1, h: 1, level: 0, px: Uint8Array.from([7, 7, 7, 255]), wrapV: 'repeat' } as unknown as LibraryTextureAnswer));
      await new Promise((r) => setTimeout(r, 5));
      await settle();
    };
    return { make, land };
  }

  for (const mode of ['solid', 'xray'] as const) {
    for (const [what, edit] of [
      ['a rename', api.setDesignProperties({ name: 'N' })],
      ['another image', api.setPaletteSlot(2, { texLibId: 0, image: png(9), imageName: 'nine' })],
      ['a slot showing something else', api.setPaletteSlot(5, { texLibId: 12, image: null, imageName: null })],
    ] as const) {
      it(`${what} while images decode: the drawing ends as a fresh load's, ${mode}`, async () => {
        const { d } = ship();
        const { make, land } = held();
        const s = make();
        s.setDisplay(MODES[mode]!);
        s.load(d);
        const next = api.applyEdit(d, edit).design;
        redraw(s, next);
        await land();
        const fresh = make();
        fresh.setDisplay(MODES[mode]!);
        fresh.load(next);
        await land();
        expect(JSON.stringify(drawn(s))).not.toContain('undecoded');
        expect(drawn(s)).toEqual(drawn(fresh));
      });
    }
  }
});

describe('effect frames on their way when the design changes', () => {
  for (const [what, edit] of [
    ['a rename', api.setDesignProperties({ name: 'N' })],
    ['a slot showing something else', api.setPaletteSlot(9, { texLibId: 12, image: null, imageName: null })],
  ] as const) {
    it(`${what}: the frame lands on every effect face`, async () => {
      const d = effectCoverDesign().design as api.Design;
      let here: THREE.Texture | null = null;
      const source = { texture: () => here, pending: () => (here ? 0 : 1) };
      const s = new ShipScene(none);
      s.setEffectSource(source);
      s.load(d);
      const next = api.applyEdit(d, edit).design;
      redraw(s, next);
      here = new THREE.Texture();
      here.userData.tag = 'frame';
      expect(s.refreshEffects()).toBe(true);
      const fresh = new ShipScene(none);
      fresh.setEffectSource(source);
      fresh.load(next);
      expect(JSON.stringify(drawn(s))).toContain('"effect":"frame"');
      expect(drawn(s)).toEqual(drawn(fresh));
    });
  }
});

/** A part that shows a Sketch picture: its stored path (AuScSketch m_FilePath, a QString). */
function sketchShip(): { d: api.Design; id: number; key: string } {
  let d = ship().d;
  d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [0, 0, 20], facing: [1, 0, 0] } as never)).design;
  const id = d.parts.at(-1)!.id;
  const name = 'C:/elsewhere/plan.png';
  const suffix = new Uint8Array(4 + 2 * name.length);
  new DataView(suffix.buffer).setUint32(0, 2 * name.length);
  [...name].forEach((c, i) => new DataView(suffix.buffer).setUint16(4 + 2 * i, c.charCodeAt(0)));
  d = { ...d, parts: d.parts.map((p) => (p.id === id ? { ...p, suffix } : p)) } as api.Design;
  return { d, id, key: api.ownPicture(d, id)!.key };
}

/** The view's source over the real OwnTextures; `next` answers each ask in turn. */
function ownSource(next: () => OwnTextureAnswer) {
  let asks = 0;
  const notes: string[] = [];
  const scenes: ShipScene[] = [];
  const owns = new OwnTextures({
    fetch: async () => (asks++, next()),
    arrived: () => scenes.forEach((s) => s.texturesArrived()),
    sketchMissed: (m) => void notes.push(m.key),
  });
  const s = new ShipScene(new BrowserTextures(() => undefined, null, owns));
  scenes.push(s);
  return { s, asks: () => asks, notes };
}

const picture = (key: string): OwnTextureAnswer => ({ ok: true, key, w: 1, h: 1, px: Uint8Array.from([55, 0, 0, 255]), wrapU: 'clamp', wrapV: 'clamp', mipmaps: false });
const ownMaps = (s: ShipScene, id: number): unknown[] => ((s.object(id) as THREE.Mesh).material as PaintedMaterial[]).filter((m) => m.userData.source.kind === 'own').map((m) => (m.map?.image as { data?: ArrayLike<number> } | undefined)?.data?.[0] ?? null);

describe('own pictures when the design changes', () => {
  // The ship's image slot is not what these are about: its decode never lands.
  beforeEach(() => void vi.stubGlobal('createImageBitmap', () => new Promise(() => undefined)));
  afterEach(() => vi.unstubAllGlobals());

  it('a picture answered stale past its tries is asked for again after a rename, and again if that answer is stale', async () => {
    const { d, id, key } = sketchShip();
    let stale = 100;
    const t = ownSource(() => (stale-- > 0 ? { ok: false, reason: 'stale' } : picture(key)));
    t.s.load(d);
    await settle();
    expect(t.asks()).toBe(4);
    stale = 1;
    redraw(t.s, rename(d));
    await settle();
    expect(t.asks()).toBe(6);
    expect(ownMaps(t.s, id)).toContain(55);
  });

  it('a picture still missing is asked for at a rename, and put on when it is there', async () => {
    const { d, id, key } = sketchShip();
    let there: THREE.Texture | null = null;
    const source: TextureSource = { texture: () => null, clear: () => undefined, own: (k) => (k === key ? there : null) };
    const s = new ShipScene(source);
    s.load(d);
    there = new THREE.DataTexture(Uint8Array.from([55, 0, 0, 255]), 1, 1);
    there.userData.source = { kind: 'own', key };
    redraw(s, rename(d));
    expect(ownMaps(s, id)).toContain(55);
  });

  it('a Sketch image that failed to load is tried again at a design change, noted once', async () => {
    const { d, id, key } = sketchShip();
    let missing = true;
    const t = ownSource(() => (missing ? { ok: false, reason: 'missing', key, file: 'plan.png', sketch: true } : picture(key)));
    t.s.load(d);
    await settle();
    expect(t.asks()).toBe(1);
    const renamed = rename(d);
    redraw(t.s, renamed);
    await settle();
    expect([t.asks(), t.notes.length]).toEqual([2, 1]);
    missing = false;
    redraw(t.s, api.applyEdit(renamed, api.setDesignProperties({ name: 'Again' })).design);
    await settle();
    expect(t.asks()).toBe(3);
    expect(ownMaps(t.s, id)).toContain(55);
  });
});

describe('UV displays on their way when the design changes', () => {
  it('a rename ahead of the answer: the display ends drawn', async () => {
    const { d, a } = ship();
    const { host } = await loopDoc().open(api.saveDesign(d), null);
    const overlays = new THREE.Group();
    const x = new UvDisplays({ overlays: () => overlays, invalidate: () => undefined, host: () => host, faces: () => [{ part: a }], ask: (items) => host.uvDisplay(items) });
    // As the Surface tab wires it: every step refreshes the displays.
    host.onChange(() => x.refresh());
    const sent = host.edit('e', [api.setDesignProperties({ name: 'N' })]);
    x.toggle('checker');
    await sent;
    await settle();
    await x.idle();
    expect(x.drawn.faces).toBe(api.facesOf(host.design, a).length);
  });
});
