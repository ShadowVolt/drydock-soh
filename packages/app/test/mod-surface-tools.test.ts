// SPDX-License-Identifier: MIT
// Unit and integration tests for Surface -> Detailing Wave 2 mod tools (mod-surface-tools.ts):
// - face color extraction & ModLightTool color prefill
// - eligibility checks (unpainted, no-glow, non-planar, tilted hologram, non-Mesh, eligible quad)
// - multi-face extraction offer via api.extractFaceToPart
// - single-undo batch creation for "Flat Paint + Glow & Apply Display"
// - 127-byte UTF-8 budget refusal & tag preservation
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { buildModFallbackFaces, encodeModFaceAttr } from '../src/renderer/mods/mod-geometry';
import { partRows } from '../src/renderer/view/part-rows';
import {
  checkSurfaceDisplayEligibility,
  decodeFaceAttrInfo,
  extractFaceColorHex,
  inspectSelectedDisplayPart,
  ModDisplayTool,
  ModLightTool,
  planExtractFaceToDisplay,
  planModDisplayApply,
  planModLightApply,
} from '../src/renderer/surface/mod-surface-tools';
import type { ModFeatureCatalog } from '../src/shared/mods/protocol';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

function makeTestCatalog(): ModFeatureCatalog {
  return {
    mods: [
      {
        id: 'tactical',
        name: 'Tactical Mod',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        displays: [
          { kind: 'status', hologram: false },
          { kind: 'holo', hologram: true },
        ],
        objects: [],
        behaviors: [],
      },
    ],
    displayPacks: [
      {
        id: 'scifipack',
        name: 'Sci-Fi Displays',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          displays: [
            {
              kind: 'bridge_map',
              name: 'Bridge Map',
              hologram: false,
              background: '101820',
              looks: [{ id: 0, name: 'Default', primary: '33aaff', accent: 'ffffff', warn: 'ffaa00', crit: 'ff3333', bg: '101820', text: 'ffffff' }],
              widgets: [{ type: 'rect', x: 0, y: 0, w: 1, h: 1, fill: 'bg' }],
            },
          ],
        },
      },
    ],
    modelPacks: [],
    voicePacks: [],
    klaxonPacks: [],
  };
}

function makeQuadMeshDesign(opts: {
  group?: string;
  paintRgb?: readonly [number, number, number];
  glow?: boolean;
  selfIllum?: number;
  tilt?: 'level' | 'vertical' | 'bent';
  fallback?: 'panel' | 'box';
}): { d: api.Design; c: api.Companion; partId: number } {
  let d = api.newDesign('spacecraft', 'SurfaceModTest');
  const c = api.EMPTY_COMPANION;
  let faces: api.Face[];

  if (opts.fallback === 'box') {
    faces = buildModFallbackFaces('box', {
      sizeFt: [2, 2, 2],
      colorRgb: opts.paintRgb ?? [40, 120, 200],
      glow: opts.glow ?? false,
    });
  } else {
    const attr = encodeModFaceAttr({
      ...(opts.paintRgb ? { paintRgb: opts.paintRgb } : {}),
      ...(opts.selfIllum !== undefined ? { selfIllumination: opts.selfIllum } : {}),
    });
    const p0: [number, number, number] = [0, 0, 0];
    const p1: [number, number, number] = opts.tilt === 'vertical' ? [0, 0, 2] : [0, 2, 0];
    const p2: [number, number, number] =
      opts.tilt === 'vertical'
        ? [2, 0, 2]
        : opts.tilt === 'bent'
          ? [2, 2, 0.5]
          : [2, 2, 0];
    const p3: [number, number, number] = [2, 0, 0];
    const n: [number, number, number] = opts.tilt === 'vertical' ? [0, -1, 0] : [0, 0, 1];
    const extra = opts.glow ? new Uint8Array([0x10, 1, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0]) : new Uint8Array([0]);
    const v = (pos: [number, number, number], uv: [number, number]) => ({ pos, uv, normal: n, extra });
    faces = [
      {
        type: 2,
        attr,
        tris: [
          [v(p0, [0, 0]), v(p1, [0, 1]), v(p2, [1, 1])],
          [v(p0, [0, 0]), v(p2, [1, 1]), v(p3, [1, 0])],
        ],
        edges: [],
      },
    ];
  }

  const before = new Set(partRows(d).map((p) => p.id));
  const r = api.applyEdits(d, [api.addPartOfType('Mesh', { faces }, undefined, { group: opts.group ?? 'Bridge' })]);
  const createdId = partRows(r.design).find((p) => !before.has(p.id))!.id;
  d = r.design;
  return { d, c, partId: createdId };
}

describe('mod-surface-tools pure helpers', () => {
  it('decodes face paint color and handles truncated attribute buffers safely', () => {
    const attr = encodeModFaceAttr({ paintRgb: [0x33, 0x66, 0xff], opacity: 0.75, selfIllumination: 0.5 });
    const info = decodeFaceAttrInfo(attr);
    expect(info.paintRgb).toEqual([51, 102, 255]);
    expect(info.paintHex).toBe('3366ff');
    expect(info.opacity).toBeCloseTo(0.75, 4);
    expect(info.selfIllumination).toBeCloseTo(0.5, 4);

    // Truncated buffer returns safe empty info.
    const truncated = decodeFaceAttrInfo(new Uint8Array([0x08, 1, 2]));
    expect(truncated.paintHex).toBeNull();
    expect(decodeFaceAttrInfo(undefined).paintHex).toBeNull();
  });

  it('extracts 6-hex RGB color from selected painted face and returns null when unpainted', () => {
    const painted = makeQuadMeshDesign({ paintRgb: [250, 100, 20] });
    expect(extractFaceColorHex(painted.d, painted.c, painted.partId, 0)).toBe('fa6414');
    expect(extractFaceColorHex(painted.d, painted.c, painted.partId, null)).toBe('fa6414');

    const unpainted = makeQuadMeshDesign({});
    expect(extractFaceColorHex(unpainted.d, unpainted.c, unpainted.partId, 0)).toBeNull();
  });

  it('evaluates display eligibility for valid, unpainted, no-glow, non-planar, and tilted hologram faces', () => {
    // Valid level glowing panel
    const good = makeQuadMeshDesign({ paintRgb: [30, 120, 200], glow: true, selfIllum: 1, tilt: 'level' });
    const goodRes = inspectSelectedDisplayPart(good.d, good.c, good.partId, [0], { hologram: true });
    expect(goodRes.eligible).toBe(true);
    expect(goodRes.glowHint).toBe(false);
    expect(goodRes.singleQuad).toBe(true);
    expect(goodRes.canExtractFace).toBe(false);

    // Unpainted face
    const unpainted = makeQuadMeshDesign({ glow: false, tilt: 'level' });
    const unpaintedRes = inspectSelectedDisplayPart(unpainted.d, unpainted.c, unpainted.partId, [0], { hologram: false });
    expect(unpaintedRes.eligible).toBe(false);
    expect(unpaintedRes.painted).toBe(false);
    expect(unpaintedRes.glowHint).toBe(true);

    // Painted without glow
    const noGlow = makeQuadMeshDesign({ paintRgb: [80, 90, 100], glow: false, tilt: 'level' });
    const noGlowRes = inspectSelectedDisplayPart(noGlow.d, noGlow.c, noGlow.partId, [0], { hologram: false });
    expect(noGlowRes.eligible).toBe(true);
    expect(noGlowRes.glow).toBe(false);
    expect(noGlowRes.glowHint).toBe(true);

    // Non-planar (bent) quad
    const bent = makeQuadMeshDesign({ paintRgb: [80, 90, 100], glow: true, selfIllum: 1, tilt: 'bent' });
    const bentRes = inspectSelectedDisplayPart(bent.d, bent.c, bent.partId, [0], { hologram: false });
    expect(bentRes.eligible).toBe(false);
    expect(bentRes.flat).toBe(false);

    // Tilted vertical quad allowed for panel, rejected for hologram
    const vert = makeQuadMeshDesign({ paintRgb: [80, 90, 100], glow: true, selfIllum: 1, tilt: 'vertical' });
    expect(inspectSelectedDisplayPart(vert.d, vert.c, vert.partId, [0], { hologram: false }).eligible).toBe(true);
    const vertHolo = inspectSelectedDisplayPart(vert.d, vert.c, vert.partId, [0], { hologram: true });
    expect(vertHolo.eligible).toBe(false);
    expect(vertHolo.level).toBe(false);

    // Pure non-Mesh check
    const nonMesh = checkSurfaceDisplayEligibility({
      isMesh: false,
      faceCount: 1,
      selectedFaceCount: 1,
      flat: true,
      singleQuad: true,
      rectangular: true,
      painted: true,
      glow: true,
      level: true,
      hologram: false,
    });
    expect(nonMesh.eligible).toBe(false);
    expect(nonMesh.canExtractFace).toBe(false);
  });

  it('offers multi-face extraction when selected face belongs to a multi-face mesh', () => {
    const box = makeQuadMeshDesign({ fallback: 'box', paintRgb: [40, 120, 200] });
    const res = inspectSelectedDisplayPart(box.d, box.c, box.partId, [0], { hologram: false });
    expect(res.faceCount).toBe(6);
    expect(res.canExtractFace).toBe(true);

    const extractEdit = planExtractFaceToDisplay({ partId: box.partId, faces: [0] });
    expect(extractEdit.op).toBe('extractFaceToPart');
    expect(extractEdit.args).toEqual([box.partId, [0], 'Mesh']);
  });

  it('plans a single-undo Flat Paint + Glow & Apply Display batch preserving room prefix & sibling tags', () => {
    const plan = planModDisplayApply({
      partId: 42,
      currentGroup: 'Bridge #osm1-anim-pulse-z-s10',
      kind: 'bridge_map',
      pack: 'scifipack',
      look: 1,
      high: true,
      scale100: 120,
      up: true,
      faces: [0],
      flatPaintAndGlow: true,
      colorHex: '204080',
    });
    expect(plan.ok).toBe(true);
    if (!plan.ok) return;
    expect(plan.tag).toBe('#osm1-scifipack-bridge_map-1h-z120-up');
    expect(plan.nextGroup).toBe('Bridge #osm1-anim-pulse-z-s10 #osm1-scifipack-bridge_map-1h-z120-up');
    expect(plan.edits.map((e) => e.op)).toEqual([
      'applyLook',
      'setFinish',
      'setCornerGlow',
      'setPartGroup',
    ]);
    expect(plan.label).toBe('Flat Paint + Glow & Apply Mod Display');
  });

  it('rejects edits exceeding the 127-byte UTF-8 group budget', () => {
    const longUtf8Room = 'Brücke-'.repeat(16); // > 120 UTF-8 bytes
    const displayRes = planModDisplayApply({
      partId: 7,
      currentGroup: longUtf8Room,
      kind: 'status',
      flatPaintAndGlow: true,
    });
    expect(displayRes.ok).toBe(false);
    if (!displayRes.ok) {
      expect(displayRes.byteLength).toBeGreaterThan(127);
    }

    const lightRes = planModLightApply({
      partId: 7,
      currentGroup: longUtf8Room,
      hexRgb: 'ff8800',
      rangeFt: 40,
      behavior: 'pulse',
    });
    expect(lightRes.ok).toBe(false);
  });

  it('plans Mod Light tag attachment preserving sibling tags', () => {
    const res = planModLightApply({
      partId: 9,
      currentGroup: 'Engineering #osd1-status',
      hexRgb: '33ccff',
      rangeFt: 45,
      behavior: 'alert',
      coneDeg: 35,
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.tag).toBe('#osm1-light-33ccff-r45-balert-c35');
    expect(res.nextGroup).toBe('Engineering #osd1-status #osm1-light-33ccff-r45-balert-c35');
    expect(res.edits.map((e) => e.op)).toEqual(['setPartGroup']);
  });
});

describe('ModDisplayTool & ModLightTool slot integration', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  function makeMockCtx(d: api.Design, c: api.Companion, partId: number) {
    const sent: { label: string; edits: readonly api.Edit[] }[] = [];
    const said: string[] = [];
    const host = {
      design: d,
      companion: c,
      mark: 'm',
      onChange: () => () => undefined,
      edit: async (label: string, edits: readonly api.Edit[]) => {
        sent.push({ label, edits });
        return { kind: 'design', notes: [] };
      },
    };
    const slot = new ToolSlot();
    const ctx = {
      session: { host, onState: () => () => undefined },
      selection: { ids: [partId], lines: [], onChange: () => () => undefined },
      view: { edit: { on: true, part: partId, selection: null, onChange: () => () => undefined } },
      status: (msg: string) => void said.push(msg),
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }),
      slot,
    };
    return { ctx, slot, sent, said };
  }

  it('ModDisplayTool lists code + pack displays, shows extract offer on multi-face mesh, and commits single-undo batch', async () => {
    const box = makeQuadMeshDesign({ fallback: 'box', paintRgb: [10, 200, 100], group: 'Bridge' });
    const mock = makeMockCtx(box.d, box.c, box.partId);
    const registry = new ModFeatureRegistry(async () => makeTestCatalog(), makeTestCatalog());
    const tool = new ModDisplayTool(
      mock.ctx as never,
      () => [{ part: box.partId, faces: [0] }],
      { registry },
    );

    tool.open();
    const panel = mock.slot.now!.tool.element as unknown as FakeEl;
    const select = panel.querySelector('[data-field="mod-display-kind"]')!;
    const options = select.querySelectorAll('option').map((o) => o.value);
    expect(options).toEqual(['status', 'holo', 'scifipack:bridge_map']);

    // Multi-face mesh offers Extract Face to Display Part.
    const extractBtn = panel.querySelector('[data-action="extractFaceToDisplay"]')!;
    expect(extractBtn).not.toBeNull();
    extractBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(mock.sent.at(-1)?.edits[0]?.op).toBe('extractFaceToPart');

    // One-click Flat Paint + Glow & Apply Display sends all 4 edits in ONE undo step.
    const applyAllBtn = panel.querySelector('[data-action="flatPaintGlowApplyDisplay"]')!;
    applyAllBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(mock.sent.at(-1)?.label).toBe('Flat Paint + Glow & Apply Mod Display');
    expect(mock.sent.at(-1)?.edits.map((e) => e.op)).toEqual([
      'applyLook',
      'setFinish',
      'setCornerGlow',
      'setPartGroup',
    ]);
    tool.putDown();
  });

  it('ModLightTool pre-fills color picker from selected face paint and commits #osm1-light- tag', async () => {
    const painted = makeQuadMeshDesign({ paintRgb: [18, 171, 205], group: 'Deck1' });
    const mock = makeMockCtx(painted.d, painted.c, painted.partId);
    const tool = new ModLightTool(
      mock.ctx as never,
      () => [{ part: painted.partId, faces: [0] }],
    );

    tool.open();
    const panel = mock.slot.now!.tool.element as unknown as FakeEl;
    const colorInput = panel.querySelectorAll('input').find((el) => el.type === 'color')!;
    expect(colorInput.value.toLowerCase()).toBe('#12abcd');

    const applyBtn = panel.querySelector('[data-action="applyModLight"]')!;
    applyBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(mock.sent).toHaveLength(1);
    expect(mock.sent[0]!.edits).toEqual([
      api.setPartGroup(painted.partId, 'Deck1 #osm1-light-12abcd-r20-bon'),
    ]);
    tool.putDown();
  });
});
