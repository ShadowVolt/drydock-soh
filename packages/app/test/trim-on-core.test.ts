// SPDX-License-Identifier: MIT
// The pane's strips on the core itself, from the first strip drawn to faces laid by one click: what trim-picture.test.ts
// asks of stand-ins. It needs the modules built with the trim sheets from a picture.
import { TEXT } from '../src/shared/text';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blocks, boxes, onSlot, pictured, pngOn } from '../../../tools/test/designs';
import type { SheetsDeps } from '../src/renderer/surface/sheets/form';
import { bestNow, forgetBest, mapBest, mapFaces, mapping, trimInfo } from '../src/renderer/surface/sheets/strips';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));
let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => (dom.restore(), forgetBest()));

/** An 8 ft box, all of it on slot 2, whose picture is 64 x 128 with a strip of 8 ft and one of 2 ft. */
function world() {
  const p = pictured(onSlot(boxes(1), 1, 2), blocks(3, 64, 128));
  const doc = new api.DesignDocument(p.d as never, { companion: p.c as never });
  const said: string[] = [];
  const host = {
    get design() {
      return doc.design as unknown as api.Design;
    },
    get companion() {
      return doc.companion as unknown as api.Companion;
    },
    lastVersion: 1,
    lastStepVersion: 1,
  };
  const faces: api.UvSelection[] = [{ part: 1, faces: [0, 1, 2, 3, 4, 5] }];
  const deps = {
    host: () => host as never, status: (x: string) => void said.push(x), units: () => 'ft', faces: () => faces, ask: async () => 0, sources: async () => ({}),
    commit: async (label: string, edits: readonly api.Edit[]) => (doc.apply(api.commandOfEdits(edits, label) as never), true),
  } as unknown as SheetsDeps;
  doc.apply(api.commandOfEdits([api.setTrimBands('tex-3', { size: [64, 128], pxPerFt: 8, bands: [{ name: 'Wall', top: 0, bottom: 64 }, { name: 'Skirting', top: 64, bottom: 80 }] })], 'Strips') as never);
  return { doc, host, deps, said, faces };
}

describe('what the strips are used for', () => {
  it('names the strips of the notes, with a row for each face of the texture', () => {
    const w = world();
    const u = api.trimUse(w.host.design, w.host.companion, 'tex-3');
    expect([u.from, u.sheet, u.size, u.pxPerFt]).toEqual(['notes', true, [64, 128], 8]);
    expect(u.places.map((p) => p.name)).toEqual(['Wall', 'Skirting']);
    for (const rows of [u.faceRows, u.storedRows, u.edgeOf]) expect(rows).toBeInstanceOf(Int32Array);
    for (const at of [u.edgeAt, u.edgeUv]) expect(at).toBeInstanceOf(Float32Array);
    const stored = api.facesWhere(w.host.design, w.host.companion, { texture: 'tex-3' }).reduce((n, s) => n + (s.faces as readonly number[]).length, 0);
    expect(u.storedRows).toHaveLength(stored * 4);
  });
});

/** Four 8 ft boxes, each laid round one of four strips of a picture, in a design that has no notes: the strips are to be found. */
function unkept() {
  const p = pictured([1, 2, 3, 4].reduce((d, part) => onSlot(d, part, 2), boxes(4)), blocks(3, 64, 128));
  const made = new api.DesignDocument(p.d as never, { companion: p.c as never });
  const bands = [0, 32, 64, 96].map((top, i) => ({ id: `band-${i + 1}`, name: `Strip ${i + 1}`, top, bottom: top + 24 }));
  const laid = bands.map((b, i) => api.mapToStrip([{ part: i + 1, faces: [0, 1, 2, 3, 4, 5] }], 'tex-3', b.id, { lay: 'fit' }));
  made.apply(api.commandOfEdits([api.setTrimBands('tex-3', { size: [64, 128], pxPerFt: 3, bands }), ...laid], 'Lay') as never);
  const doc = new api.DesignDocument(made.design as never, { companion: api.EMPTY_COMPANION as never });
  const steps: { label: string; ops: string[] }[] = [];
  const host = {
    get design() {
      return doc.design as unknown as api.Design;
    },
    get companion() {
      return doc.companion as unknown as api.Companion;
    },
  };
  const deps = {
    host: () => host as never, status: () => undefined, units: () => 'ft', faces: () => [], ask: async () => 0, sources: async () => ({}),
    commit: async (label: string, edits: readonly api.Edit[]) => (steps.push({ label, ops: edits.map((e) => e.op) }), doc.apply(api.commandOfEdits(edits, label) as never), true),
  } as unknown as SheetsDeps;
  return { doc, host, deps, steps };
}

describe('strips of a picture on the core', () => {
  it('the first Map on a found sheet keeps the strips in the same step, and undo takes both', async () => {
    const w = unkept();
    const use = () => api.trimUse(w.host.design, w.host.companion, 'tex-3');
    const bytes = () => Buffer.from(api.saveDesign(w.host.design));
    const found = use(), before = bytes(), notes = JSON.stringify(w.host.companion);
    expect([found.from, found.sheet, found.places.length]).toEqual(['faces', true, 4]);
    const ids = found.places.map((p) => p.id);
    const face: api.UvSelection[] = [{ part: 1, faces: [2] }];
    mapping.lay = 'proportions';
    expect(await mapFaces(w.deps, 'tex-3', ids[2]!, face, found)).toBe(true);
    expect(w.steps.map((s) => s.ops)).toEqual([['setTrimBands', 'mapToStrip']]);
    const kept = use();
    expect([kept.from, kept.places.map((p) => p.id)]).toEqual(['notes', ids]);
    expect(api.stripsOfFaces(w.host.design, w.host.companion, face).map((x) => x.strip)).toEqual([ids[2]]);
    // The next one on it is a step of its own, without them.
    expect(await mapFaces(w.deps, 'tex-3', ids[1]!, face, kept)).toBe(true);
    expect(w.steps[1]!.ops).toEqual(['mapToStrip']);
    w.doc.undo();
    w.doc.undo();
    expect(bytes().equals(before)).toBe(true);
    expect(JSON.stringify(w.host.companion)).toBe(notes);
    const again = use();
    expect([again.from, again.places.map((p) => p.id)]).toEqual(['faces', ids]);
  });

  it('Map lays a face on the strip, and the eyedropper reads it back', async () => {
    const w = world();
    const [wall] = api.trimOf(w.host.design, w.host.companion, 'tex-3')!.strips;
    mapping.lay = 'proportions';
    expect(await mapFaces(w.deps, 'tex-3', wall!.id, [{ part: 1, faces: [2] }])).toBe(true);
    expect(api.stripsOfFaces(w.host.design, w.host.companion, [{ part: 1, faces: [2] }]).map((x) => x.strip)).toEqual([wall!.id]);
    expect(api.placementOf(w.host.design, w.host.companion, { part: 1, faces: [2] })).toMatchObject({ texture: 'tex-3', strip: wall!.id, flip: false });
  });

  it('the best strips are one step, which undo takes back; the strip as high as the walls is chosen', async () => {
    const w = world(), before = Buffer.from(api.saveDesign(w.host.design));
    expect(await mapBest(w.deps, 'tex-3')).toBe(true);
    const got = bestNow(w.host as never)!.got, info = trimInfo(w.host, 'tex-3')!;
    expect(got.strips.map((s) => info.strips.find((x) => x.id === s.strip)!.name)).toEqual(['Wall']);
    expect(w.said.at(-1)!.startsWith(TEXT.surface.sheets.strips.laid(String(got.faces), got.faces, 1, '0', 0))).toBe(true);
    w.doc.undo();
    expect(Buffer.from(api.saveDesign(w.host.design)).equals(before)).toBe(true);
  });

  it('a moved edge moves no face, and the faces are fitted again from where it was', () => {
    const w = world();
    const { bands } = w.host.companion.surface!.textures[0]!.trim!;
    w.doc.apply(api.commandOfEdits([api.mapToStrip([{ part: 1, faces: [2] }], 'tex-3', bands[0]!.id, { lay: 'proportions' })], 'Map') as never);
    const uv = () => JSON.stringify(api.facesOf(w.host.design, 1)[2]!.tris.map((t) => t.map((v) => v.uv)));
    const was = uv();
    w.doc.apply(api.commandOfEdits([api.setTrimBands('tex-3', { size: [64, 128], bands: [{ ...bands[0]!, bottom: 60 }, { ...bands[1]!, top: 60 }] })], 'Edge') as never);
    expect(uv()).toBe(was);
    expect(w.host.companion.surface!.textures[0]!.trim!.pxPerFt).toBe(8);
    w.doc.apply(api.commandOfEdits([api.refitStrip('tex-3', bands[0]!.id, { was: [0, 0, 64, 64] })], 'Fit') as never);
    expect(uv()).not.toBe(was);
  });

  it('another picture keeps the strips: as they are at the same shape, their share of it at another', () => {
    const w = world();
    const [wall] = w.host.companion.surface!.textures[0]!.trim!.bands;
    w.doc.apply(api.commandOfEdits([api.mapToStrip([{ part: 1, faces: [2] }], 'tex-3', wall!.id, { lay: 'proportions' })], 'Map') as never);
    const uv = () => JSON.stringify(api.facesOf(w.host.design, 1)[2]!.tris.map((t) => t.map((v) => v.uv)));
    const was = uv();
    for (const [size, bottom] of [[[128, 256], 64], [[64, 64], 32]] as const) {
      const png = pngOn(pictured(onSlot(boxes(1), 1, 2), blocks(5, size[0], size[1])).d, 2)!;
      w.doc.apply(api.commandOfEdits([api.replaceTextureImage('tex-3', png)], 'Replace') as never);
      expect(api.trimOf(w.host.design, w.host.companion, 'tex-3')!.strips[0]).toMatchObject({ rect: [0, 0, 64, bottom], faces: 1, off: 0 });
      expect(uv()).toBe(was);
      w.doc.undo();
    }
  });

  it('at true size a wall higher than the strip is cut on a yes, and stays whole on a no', async () => {
    const w = world(), asked: string[] = [], faces = [{ part: 1, faces: [2] }];
    const { id } = w.host.companion.surface!.textures[0]!.trim!.bands[1]!;
    const deps = (answer: number): SheetsDeps => ({ ...w.deps, ask: async (q: string) => (asked.push(q), answer) }) as SheetsDeps;
    const count = () => api.facesOf(w.host.design, 1).length, whole = count();
    // The box's other sides show the whole picture, whose middle is on this strip.
    const { off } = api.trimOf(w.host.design, w.host.companion, 'tex-3')!.strips[1]!;
    mapping.lay = 'true';
    try {
      expect(api.tooTall(w.host.design, w.host.companion, faces, 'tex-3', id, { lay: 'true' })).toMatchObject({ stripFt: 2, tallestFt: 8, faces: [{ part: 1 }] });
      expect(await mapFaces(deps(1), 'tex-3', id, faces)).toBe(false);
      expect(count()).toBe(whole);
      expect(await mapFaces(deps(0), 'tex-3', id, faces)).toBe(true);
    } finally {
      mapping.lay = 'proportions';
    }
    expect(asked).toHaveLength(2);
    expect(count()).toBeGreaterThan(whole);
    expect(api.trimOf(w.host.design, w.host.companion, 'tex-3')!.strips[1]).toMatchObject({ faces: off - 1 + 4, off: off - 1 });
  });
});
