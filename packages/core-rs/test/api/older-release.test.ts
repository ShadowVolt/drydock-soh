// SPDX-License-Identifier: MIT
// A painted design that went through a release from before paint layers. That release keeps the painted texture as an entry it
// can't use, so its Move slot and Pack leave the entry's place behind, on a slot that is another texture's by then. The
// layers are never drawn over that texture, the user is told, and putting the texture on its faces again mends it. The
// designs in fixtures/older-release are that release's own output (commit 4f681c66): two boxes, the first painted in
// layers, after it swapped their slots and after it packed them. Then the other side: no list this version makes itself is
// ever taken for one of those.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import * as api from '../../src/api/index';
import { SohError } from '../../src/errors';
import { blocks, boxes, entryOf, imageOn, onSlot, pngOn, QUAD_UV, slotOfFace, withPalette } from '../../../../tools/test/designs';
import { rng } from '../../../../tools/test/image';
import { inner } from '../../../../tools/test/inner';
import { sha256 } from '../../../../tools/test/soh-file';

type Kind = 'swap' | 'pack';
const KINDS: Kind[] = ['swap', 'pack'];
const PALETTE_SIZE = 15;
const at = (kind: Kind, f: string): Uint8Array => new Uint8Array(readFileSync(new URL(`../fixtures/older-release/${kind}/${f}`, import.meta.url)));
/** The design as it is opened: its companion read, and its layers' files. */
function opened(kind: Kind): api.DesignDocument {
  const { companion, warnings } = api.readCompanion(Buffer.from(at(kind, 'Ship.drydock.json')).toString('utf8'));
  expect(warnings).toEqual([]);
  const doc = new api.DesignDocument(api.loadDesign(at(kind, 'Ship.SoH')) as never, { companion: companion as never });
  const read = api.readLayerFiles(companion, Object.fromEntries([1, 2].map((n) => [`textures/Plate-layer-${n}.png`, at(kind, `textures/Plate-layer-${n}.png`)])));
  expect(read.trouble).toEqual([]);
  doc.loadPixels(read.pixels, read.hashes);
  return doc;
}
const plate = (c: api.Companion): api.SurfaceTexture => entryOf(c).textures.find((t) => 'stack' in t.source)!;
const red = { kind: 'fill', fill: { rgba: [255, 0, 0, 255] } } as const;
const sheets = (d: api.Design): string[] => Array.from({ length: PALETTE_SIZE }, (_, s) => { const p = pngOn(d, s); return p ? sha256(p) : '-'; });
interface FaceAt { part: number; f: api.Face }
const allFaces = (d: api.Design): FaceAt[] => d.parts.flatMap((p) => p.faces.map((f) => ({ part: p.id, f })));
/** The parts whose faces show a design image, in order: the painted box, then the other. */
const boxIds = (doc: api.DesignDocument): [number, number] => [...new Set(allFaces(doc.design).map((x) => x.part))] as [number, number];
const make = (doc: api.DesignDocument, e: api.Edit): void => void doc.apply(api.commandOf(e));

describe('a painted design an older release moved', () => {
  it.each(KINDS)('%s: a stroke is never drawn over the other texture, by a save, a commit or a render', (kind) => {
    const doc = opened(kind);
    const before = sheets(doc.design);
    make(doc, api.addLayer(plate(doc.companion).id, red));
    const saved = api.committedSheets(doc.design, doc.companion);
    expect(sheets(saved.design)).toEqual(before);
    expect(saved.uncommitted).toEqual([{ texture: plate(doc.companion).id, name: 'Plate', why: expect.stringMatching(/^slot 2, where its sheet was, holds another texture now\. .*put Plate on its faces again/) }]);
    expect(() => make(doc, api.commitTexture(plate(doc.companion).id))).toThrow('holds another texture now');
    make(doc, api.commitTextures());
    expect(sheets(doc.design)).toEqual(before);
    expect(api.uncommittedTextures(doc.design, doc.companion)).toEqual([]);
  });

  it.each(KINDS)('%s: opening it says so, in words that say what mends it', (kind) => {
    const doc = opened(kind);
    expect(inner('surface.misplacedNotes', doc.design, doc.companion)).toEqual([
      "The layers of Plate aren't shown on the ship: slot 2, where its sheet was, holds another texture now. Another version of Drydock, or a change to the file made outside the app, can cause this. The layers are kept: put Plate on its faces again to show them.",
    ]);
    expect(api.paletteReport(doc.design, doc.companion).textures.find((t) => t.id === plate(doc.companion).id)!.place).toBeNull();
  });

  it.each(KINDS)('%s: putting the texture on its faces again shows the layers there, and the other texture stays as it is', (kind) => {
    const doc = opened(kind);
    const [painted, other] = boxIds(doc);
    const shown = (part: number): string => {
      // A fit lays the box's side faces edge on: one that shows some of the picture is looked at.
      const area = ([a, b, c]: readonly { readonly uv: readonly [number, number] }[]): number =>
        Math.abs((b!.uv[0] - a!.uv[0]) * (c!.uv[1] - a!.uv[1]) - (c!.uv[0] - a!.uv[0]) * (b!.uv[1] - a!.uv[1]));
      const x = allFaces(doc.design).find((y) => y.part === part && area(y.f.tris[0]!) > 0.01)!;
      const img = imageOn(doc.design, slotOfFace(x.f));
      return [[0.2, 0.2], [0.5, 0.3], [0.3, 0.6]].map(([a, b]) => {
        const [p, q, r] = x.f.tris[0]!, c = 1 - a! - b!;
        const u = p!.uv[0] * a! + q!.uv[0] * b! + r!.uv[0] * c, v = p!.uv[1] * a! + q!.uv[1] * b! + r!.uv[1] * c;
        return img.get(Math.floor(u * img.width), Math.floor((1 - v) * img.height)).join();
      }).join(' ');
    };
    const was = shown(other);
    make(doc, api.addLayer(plate(doc.companion).id, red));
    make(doc, api.applyTexture([{ part: painted }], plate(doc.companion).id));
    expect(api.misplacedLayers(doc.design, doc.companion)).toEqual([]);
    const saved = api.committedSheets(doc.design, doc.companion);
    expect(saved.uncommitted).toEqual([]);
    const { slot, rect } = plate(doc.companion).place!;
    expect(imageOn(saved.design, slot).get((rect?.[0] ?? 0) + 30, (rect?.[1] ?? 0) + 30)).toEqual([255, 0, 0, 255]);
    expect(shown(painted)).toMatch(/^255,0,0,255 /);
    expect(shown(other)).toBe(was);
  });

  it('every edit of the slots leaves the other texture its own picture', () => {
    for (const kind of KINDS) for (const edit of [api.packPalette({}), api.moveSlot(2, 6), api.mergeSlots(3, 2), api.replaceTextureImage('tex-16', blocks(5, 64, 64).toPng())]) {
      const doc = opened(kind);
      const [, other] = boxIds(doc);
      const color = (): string => {
        const x = allFaces(doc.design).find((y) => y.part === other)!, img = imageOn(doc.design, slotOfFace(x.f)), t = x.f.tris[0]!;
        const uv = [0, 1].map((k) => (t[0]!.uv[k]! + t[1]!.uv[k]! + t[2]!.uv[k]!) / 3);
        return img.get(Math.floor(uv[0]! * img.width), Math.floor((1 - uv[1]!) * img.height)).join();
      };
      const was = color();
      make(doc, api.addLayer(plate(doc.companion).id, red));
      try { make(doc, edit); } catch (e) { if (!(e instanceof SohError)) throw e; }
      doc.settle(api.commitSheets());
      expect(color(), kind).toEqual(was);
    }
  });

  it('a slot that holds no image now is said as that', () => {
    const doc = opened('swap');
    const e = entryOf(doc.companion);
    const c: api.Companion = { ...doc.companion, surface: { ...e, textures: e.textures.map((t) => ('stack' in t.source ? { ...t, place: { slot: 9 } } : t)) } };
    expect(api.misplacedLayers(doc.design, c)).toMatchObject([{ slot: 9, why: expect.stringMatching(/^slot 9, where its sheet was, holds no image now\./) }]);
    expect(sheets(api.committedSheets(doc.design, c).design)).toEqual(sheets(doc.design));
  });
});

describe('no list this version makes is taken for one', () => {
  /** Six pictures on slots 2 to 7, a face each, with source files. */
  function ship(seed: number): { doc: api.DesignDocument; sources: Record<string, Uint8Array>; r: () => number } {
    const r = rng(seed);
    const pics = Array.from({ length: 6 }, (_, k) => blocks(seed * 10 + k, 12 + Math.floor(r() * 50), 12 + Math.floor(r() * 50), 3 + Math.floor(r() * 8)));
    // Two alike, so a Merge can meet the same picture.
    pics[5] = pics[4]!;
    let d = withPalette(boxes(2), Object.fromEntries(pics.map((p, k) => [2 + k, p.toPng()])));
    pics.forEach((_, k) => {
      const [part, face] = [1 + Math.floor(k / 6), k % 6];
      d = onSlot(api.applyEdit(d, api.setUVs({ part, face }, QUAD_UV)).design, part, 2 + k, [face]);
    });
    const textures: api.SurfaceTexture[] = pics.map((_, k) => ({ id: `tex-${k + 1}`, name: `pic ${k + 1}`, source: { file: `textures/p${k + 1}.png` }, depth: 'auto', dither: false, repeats: false, place: { slot: 2 + k } }));
    const sources = Object.fromEntries(pics.map((p, k) => [`tex-${k + 1}`, p.toPng()]));
    return { doc: new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, surface: { textures, pins: [0, 1], repeatSize: null } } as never }), sources, r };
  }

  it('seeded runs of Pack, Merge, Free slot, Move slot and the edits between them', () => {
    const done: Record<string, number> = {};
    for (let seed = 1; seed <= 12; seed++) {
      const { doc, sources, r } = ship(seed);
      const pick = <T>(a: readonly T[]): T => a[Math.floor(r() * a.length)]!;
      const slot = (): number => Math.floor(r() * PALETTE_SIZE);
      const used = (): number => pick([...new Set(allFaces(doc.design).map((x) => slotOfFace(x.f)))]);
      const id = (): string => pick(api.surfaceOf(doc.design, doc.companion).textures.filter((t) => t.place && !('slot' in t.source))).id;
      const stack = (): string => pick(api.surfaceOf(doc.design, doc.companion).textures.filter((t) => 'stack' in t.source)).id;
      make(doc, api.startStack('tex-5', { sources }));
      const edits: [string, () => api.Edit][] = [
        ['start', () => api.startStack(id(), { sources })], ['start', () => api.startStack(id(), { sources })],
        ['pack', () => api.packPalette({ sources })], ['merge', () => api.mergeSlots(used(), used(), { sources })], ['merge', () => api.mergeSlots(used(), used(), { sources, usePicture: true })],
        ['move', () => api.moveSlot(used(), slot())], ['move', () => api.moveSlot(slot(), slot())], ['free', () => api.freeSlot(slot())], ['free', () => api.freeSlot(used(), { into: used(), sources })],
        ['apply', () => api.applyTexture([{ part: 1 + Math.floor(r() * 2), faces: [Math.floor(r() * 6)] }], id(), { sources })],
        ['new', () => api.applyTexture([{ part: 2, faces: [Math.floor(r() * 6)] }], { png: blocks(Math.floor(r() * 1e6), 20, 14, 4).toPng(), name: 'New', repeats: r() < 0.3 })],
        ['library', () => api.applyTexture([{ part: 2, faces: [Math.floor(r() * 6)] }], { library: 3 + Math.floor(r() * 9) })],
        ['replace', () => api.replaceTextureImage(id(), blocks(Math.floor(r() * 1e6), 10 + Math.floor(r() * 30), 18, 5).toPng(), { sources })],
        ['write', () => api.setPaletteSlot(used(), { texLibId: 0, image: blocks(Math.floor(r() * 1e6), 16, 16).toPng(), imageName: 'Written' })],
        ['atlas', () => api.atlasTextures({ textures: [id(), id()] }, { sources })], ['islands', () => api.packIslands([{ part: 1 }], { sources })],
        ['paint', () => api.addLayer(stack(), { kind: 'fill', fill: { rgba: [Math.floor(r() * 256), 20, 30, 255] } })], ['hide', () => api.setLayer(stack(), 'layer-1', { visible: r() < 0.5 })],
        ['commit', () => api.commitTextures()], ['pin', () => api.pinSlot(slot(), r() < 0.5)],
      ];
      for (let step = 0; step < 40; step++) {
        const [name, edit] = pick(edits);
        const undo = r() < 0.1;
        try {
          if (undo) doc.undo();
          else make(doc, edit());
        } catch (e) {
          if (e instanceof SohError || e instanceof TypeError) continue; // a refusal, or nothing left to pick
          throw e;
        }
        done[name] = (done[name] ?? 0) + 1;
        expect(api.misplacedLayers(doc.design, doc.companion), `seed ${seed} step ${step} ${undo ? 'undo' : name}`).toEqual([]);
        expect(api.surfaceOf(doc.design, doc.companion)).toEqual(entryOf(doc.companion));
      }
      // And what the layers show is on their sheets after a save, each whole.
      const saved = api.committedSheets(doc.design, doc.companion);
      if (!saved.uncommitted.length) for (const t of entryOf(doc.companion).textures) if ('stack' in t.source && t.place) expect(api.stackDrawer(doc.design, doc.companion, t.id).ok).toBe(true);
      doc.close();
    }
    for (const k of ['start', 'pack', 'merge', 'move', 'free', 'apply', 'atlas', 'paint', 'commit']) expect(done[k], k).toBeGreaterThan(3);
  });
});
