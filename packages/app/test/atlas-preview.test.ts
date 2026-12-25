// SPDX-License-Identifier: MIT
// Atlas into One Sheet's preview (Surface B Task 5): what the atlas would do, in words, before anything changes.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { grouped } from '../src/renderer/status-budget';
import { atlasLines, AtlasPreview } from '../src/renderer/surface/atlas-preview';
import { atlasNow, type PaletteDeps } from '../src/renderer/surface/palette-panel';
import type { AtlasPlanView } from '../src/shared/doc-protocol';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const PLAN: AtlasPlanView = {
  textures: ['tex-1', 'tex-2', 'tex-4'],
  faces: 14,
  sheetPx: [512, 256],
  pxPerFt: 23.16,
  waste: 0.214,
  decodedBytes: 131_072,
  compressedBytes: 40_960,
  freedSlots: [4, 6],
  tilingLost: [],
  refused: [],
  notes: [],
  thumb: new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
};
const NAMES = new Map([['tex-1', 'Deck sign'], ['tex-2', 'Hull plates'], ['tex-4', 'Door plate']]);

describe("the atlas preview", () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    (globalThis as Record<string, unknown>).URL = Object.assign(Object.create(URL), { createObjectURL: () => 'blob:x', revokeObjectURL: () => undefined });
  });
  afterEach(() => dom.restore());

  it('the preview lists density, waste, cost, compressed size and freed slots', () => {
    const t = TEXT.surface.uv.atlas;
    const lines = atlasLines(PLAN, NAMES);
    expect(lines).toEqual([
      t.textures(3),
      t.sheet(512, 256),
      t.density('23.2'),
      t.waste('21.4'),
      t.cost(grouped(131_072)),
      t.compressed(grouped(40_960)),
      t.freed('4, 6'),
    ]);
    expect(atlasLines({ ...PLAN, freedSlots: [] }, NAMES)).toContain(t.nothingFreed);
    // Faces left out are named with why (an overlay never goes into an atlas).
    expect(atlasLines({ ...PLAN, refused: [{ part: 7, why: 'it is an overlay' }] }, NAMES).at(-1)).toBe(t.refused('7', 'it is an overlay'));
  });

  it('it says when tiling is lost and suggests leaving it on its own slot', () => {
    const t = TEXT.surface.uv.atlas;
    const lines = atlasLines({ ...PLAN, tilingLost: [{ texture: 'tex-2', pxPerFt: 11.5 }] }, NAMES);
    expect(lines).toContain(t.tilingLost('Hull plates', '11.5'));
    expect(lines).toContain(t.keepTiled);
    expect(lines.indexOf(t.keepTiled)).toBe(lines.indexOf(t.tilingLost('Hull plates', '11.5')) + 1);
    // Without lost tiling there is no suggestion.
    expect(atlasLines(PLAN, NAMES)).not.toContain(t.keepTiled);
  });

  it('Apply sends one atlasTextures', async () => {
    const sent: { label: string; edits: { op: string; args: unknown[] }[] }[] = [];
    const asked: unknown[] = [];
    const BYTES = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 9);
    const h = {
      design: api.newDesign('spacecraft', 'Atlas'),
      companion: { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Deck sign', source: { file: 'textures/sign.png' }, depth: 8, dither: false, repeats: false, place: { slot: 9 } }], pins: [0, 1], repeatSize: null } },
      async planAtlas(target: unknown, sources: unknown) {
        asked.push({ target, sources });
        return { ok: true as const, plan: PLAN };
      },
      async edit(label: string, edits: { op: string; args: unknown[] }[]) {
        sent.push({ label, edits: [...edits] });
        return { kind: 'design', notes: [] };
      },
    };
    const d = { host: () => h, status: () => undefined, ask: async () => 0, readSources: async () => ({ 'textures/sign.png': BYTES }), unplace: async () => undefined, keep: () => undefined } as unknown as PaletteDeps;
    // The preview in a fake page: Apply answers yes.
    const preview = new AtlasPreview(() => NAMES);
    const yes = (plan: AtlasPlanView): Promise<boolean> => {
      const p = preview.open(plan);
      void Promise.resolve().then(() => (dom.body.querySelector('[data-action="apply"]') as FakeEl).click());
      return p;
    };
    expect(await atlasNow(d, { textures: ['tex-1'] }, yes)).toBe(true);
    expect(asked).toEqual([{ target: { textures: ['tex-1'] }, sources: { 'tex-1': BYTES } }]);
    expect(sent).toHaveLength(1);
    expect(sent[0]!.label).toBe(TEXT.surface.uv.atlas.step);
    expect(sent[0]!.edits).toHaveLength(1);
    expect(sent[0]!.edits[0]!.op).toBe('atlasTextures');
    expect(sent[0]!.edits[0]!.args).toEqual([{ textures: ['tex-1'] }, { sources: { 'tex-1': BYTES } }]);
    // The dialog is gone; Cancel sends nothing.
    expect(dom.body.querySelector('dialog')).toBeNull();
    const no = (plan: AtlasPlanView): Promise<boolean> => {
      const p = preview.open(plan);
      void Promise.resolve().then(() => (dom.body.querySelector('[data-action="cancel"]') as FakeEl).click());
      return p;
    };
    expect(await atlasNow(d, { textures: ['tex-1'] }, no)).toBe(false);
    expect(sent).toHaveLength(1);
  });
});
