// SPDX-License-Identifier: MIT
// Tests for Stage 3G: Launch Workspace `ProblemsPanel` Mods group diagnostics &
// `Ship Mods & Bundled Packs` (`DRMODPK\x1a`) bundler panel.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { ModFeatureCatalog } from '../src/shared/mods/protocol';
import type { TabBundledPackView } from '../src/preload/mods-bridge';
import { collectModDiagnostics, MOD_GROUP_WARN_BYTES, type ModDiagnostic } from '../src/renderer/checks/problems';
import { ProblemsPanel } from '../src/renderer/checks/problems-panel';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import {
  buildCompanionModPackRefs,
  buildModPackPanelModel,
  collectShipReferencedPacks,
  computeNextBundledIds,
  formatMb,
  MAX_BUNDLED_PACK_BYTES,
  ModPacksPanel,
  type InstalledAssetPackInfo,
} from '../src/renderer/launch/mod-packs-panel';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const MB = 1024 * 1024;
const SHA_A = 'a'.repeat(64);
const SHA_B = 'b'.repeat(64);
const SHA_C = 'c'.repeat(64);
const SHA_D = 'd'.repeat(64);

function makeCatalog(): ModFeatureCatalog {
  return {
    mods: [
      {
        id: 'part-fx',
        name: 'Part FX',
        version: '1.1.0',
        signed: true,
        source: 'kit',
        displays: [],
        objects: [],
        behaviors: [],
      },
      {
        id: 'tactical',
        name: 'Tactical Displays',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        displays: [
          { kind: 'radar', hologram: false },
          { kind: 'holomap', hologram: true },
        ],
        objects: [],
        behaviors: [],
      },
      {
        id: 'devfx',
        name: 'Dev Effects',
        version: '0.1.0',
        signed: false,
        source: 'dev',
        displays: [],
        objects: [
          {
            id: 'steam',
            name: 'Steam Vent',
            description: 'Steam jet.',
            category: 'effects',
            icon: 'flame',
            placement: 'surface',
            fallback: 'box',
            gizmo: { kind: 'cone', angle_deg: 25 },
            tag: { family: 'custom', prefix: '#osm1-x-devfx-steam', format: '#osm1-x-devfx-steam[-r{range}]' },
            params: [{ id: 'range', name: 'Range', type: 'range', min: 1, max: 20, step: 1, default: 6 }],
          },
        ],
        behaviors: [],
      },
    ],
    displayPacks: [
      {
        id: 'lcars',
        name: 'LCARS Panels',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          displays: [
            {
              kind: 'bridge_status',
              name: 'Bridge Status',
              hologram: false,
              background: '000000',
              looks: [{ id: 0, name: 'Default', primary: 'ffaa00', accent: '00aaff', warn: 'ffdd00', crit: 'ff4444', bg: '111111', text: 'ffffff' }],
              widgets: [],
            },
          ],
        },
      },
    ],
    modelPacks: [
      {
        id: 'scifi',
        name: 'Sci-Fi Rigs',
        version: '1.2.0',
        signed: true,
        source: 'installed',
        pack: { rigs: [{ id: 'warp_core', name: 'Warp Core', nodes: [] }] },
        rigSummaries: [
          {
            packId: 'scifi',
            rigId: 'warp_core',
            name: 'Warp Core',
            nodeCount: 2,
            triangleCount: 1200,
            boundsMin: [-1, -1, 0],
            boundsMax: [1, 1, 6],
            rig: { id: 'warp_core', name: 'Warp Core', nodes: [] },
          },
        ],
      },
    ],
    voicePacks: [
      { id: 'aria', name: 'ARIA Voice', version: '1.0.0', signed: true, source: 'installed', packType: 'voice' },
      { id: 'customvoice', name: 'Custom Voice', version: '0.2.0', signed: false, source: 'dev', packType: 'voice' },
    ],
    klaxonPacks: [
      { id: 'redalert', name: 'Red Alert Klaxon', version: '1.0.0', signed: true, source: 'installed', packType: 'klaxon' },
    ],
  };
}

function makeQuadFace(
  pts: [[number, number, number], [number, number, number], [number, number, number], [number, number, number]],
): api.Face {
  const mkV = (pos: [number, number, number]) => ({ pos, uv: [0, 0] as [number, number], normal: [0, 0, 1] as [number, number, number], extra: new Uint8Array([0]) });
  return {
    type: 2,
    attr: new Uint8Array([0]),
    tris: [
      [mkV(pts[0]), mkV(pts[1]), mkV(pts[2])],
      [mkV(pts[0]), mkV(pts[2]), mkV(pts[3])],
    ],
    edges: [],
  } as unknown as api.Face;
}

describe('collectModDiagnostics', () => {
  const emptyDesign = {} as api.Design;
  const emptyCompanion = { version: 1 } as unknown as api.Companion;

  it('reports unpainted, no-glow, non-planar, and tilted hologram display faces', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());

    const flatQuad = makeQuadFace([[0, 0, 0], [0, 2, 0], [2, 2, 0], [2, 0, 0]]);
    const tiltedQuad = makeQuadFace([[0, 0, 0], [0, 2, 1], [2, 2, 1], [2, 0, 0]]);
    const bentQuad = makeQuadFace([[0, 0, 0], [0, 2, 0], [2, 2, 1], [2, 0, 0]]);

    const diags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [
        { id: 1, typeName: 'Mesh', group: 'Bridge #osd1-radar' },
        { id: 2, typeName: 'Mesh', group: 'Ops #osd1-radar' },
        { id: 3, typeName: 'Mesh', group: 'Eng #osd1-radar' },
        { id: 4, typeName: 'Mesh', group: 'Holo #osd1-holomap' },
      ],
      facesOf: (_d, id) => {
        if (id === 3) return [bentQuad];
        if (id === 4) return [tiltedQuad];
        return [flatQuad];
      },
      faceAttributes: () => ({ opacity: 1 }),
      cornerGlow: () => [0, 0, 0],
    });

    const d1 = diags.find((d) => d.partIds.includes(1) && d.kind === 'display-unpainted');
    expect(d1?.severity).toBe('error');
    expect(d1?.quickFix).toBe('paint-and-glow');

    const d3 = diags.find((d) => d.partIds.includes(3) && d.kind === 'display-non-planar');
    expect(d3?.severity).toBe('error');

    const d4 = diags.find((d) => d.partIds.includes(4) && d.kind === 'display-tilted-hologram');
    expect(d4?.severity).toBe('error');

    // Now test painted-but-no-glow diagnostic with enable-glow quick-fix.
    const noGlowDiags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [{ id: 10, typeName: 'Mesh', group: 'Bridge #osd1-radar' }],
      facesOf: () => [flatQuad],
      faceAttributes: () => ({ opacity: 1, paint: { spec: 1, a: 65535, r: 10000, g: 20000, b: 30000, pad: 0 } }),
      cornerGlow: () => [0, 0, 0],
    });
    const ng = noGlowDiags.find((d) => d.kind === 'display-no-glow');
    expect(ng).toBeDefined();
    expect(ng?.severity).toBe('warning');
    expect(ng?.quickFix).toBe('enable-glow');
  });

  it('reports missing model pack, display pack, code display, and custom mod while ignoring #osm1-x-sys-*', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const flatQuad = makeQuadFace([[0, 0, 0], [0, 2, 0], [2, 2, 0], [2, 0, 0]]);

    const diags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [
        { id: 1, typeName: 'Mesh', group: 'Core #osm1-model-ghostpack-reactor' },
        { id: 2, typeName: 'Mesh', group: 'Wall #osm1-ghostdisp-status' },
        { id: 3, typeName: 'Mesh', group: 'Vent #osm1-x-ghostmod-steam' },
        { id: 4, typeName: 'Mesh', group: 'Panel #osd1-unknownkind' },
        { id: 5, typeName: 'Mesh', group: 'Power #osm1-x-sys-power' },
      ],
      facesOf: () => [flatQuad],
      faceAttributes: () => ({
        opacity: 1,
        selfIllumination: 1,
        paint: { spec: 1, a: 65535, r: 65535, g: 65535, b: 65535, pad: 0 },
      }),
      cornerGlow: () => [255, 255, 255],
    });

    expect(diags.some((d) => d.partIds.includes(1) && d.kind === 'missing-pack' && d.modId === 'ghostpack')).toBe(true);
    expect(diags.some((d) => d.partIds.includes(2) && d.kind === 'missing-pack' && d.modId === 'ghostdisp')).toBe(true);
    expect(diags.some((d) => d.partIds.includes(3) && d.kind === 'missing-mod' && d.modId === 'ghostmod')).toBe(true);
    expect(diags.some((d) => d.partIds.includes(4) && d.kind === 'missing-display')).toBe(true);
    // System marker must NOT be flagged as missing mod!
    expect(diags.some((d) => d.partIds.includes(5))).toBe(false);
  });

  it('reports unsigned mods/packs with multiplayer RFC1918 guidance', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const diags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [
        { id: 1, typeName: 'Mesh', group: 'Pipe #osm1-x-devfx-steam-r6' },
        { id: 2, typeName: 'Mesh', group: 'Pipe #osm1-x-devfx-steam-r8' },
      ],
    });

    const unsigned = diags.filter((d) => d.kind === 'unsigned-mod');
    expect(unsigned).toHaveLength(1);
    expect(unsigned[0]!.modId).toBe('devfx');
    expect(unsigned[0]!.severity).toBe('warning');
    expect(unsigned[0]!.detail).toMatch(/signed packs/i);
    expect(unsigned[0]!.detail).toMatch(/RFC1918/);
    expect(unsigned[0]!.partIds).toEqual([1, 2]);
  });

  it('warns at >= 105 UTF-8 bytes and errors at > 127 UTF-8 bytes (multi-byte safe)', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    // "Brücke " = 8 UTF-8 bytes (7 JS chars because ü is 2 UTF-8 bytes).
    const nearRoom = 'Brücke_' + 'a'.repeat(MOD_GROUP_WARN_BYTES - 8); // 105 bytes exactly
    const overRoom = 'Brücke_' + 'a'.repeat(128 - 8); // 128 bytes exactly (127 JS chars!)
    expect(overRoom.length).toBe(127);

    const diags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [
        { id: 1, typeName: 'Mesh', group: nearRoom },
        { id: 2, typeName: 'Mesh', group: overRoom },
      ],
    });

    const near = diags.find((d) => d.partIds.includes(1));
    expect(near?.kind).toBe('group-bytes-near-limit');
    expect(near?.severity).toBe('warning');
    expect(near?.detail).toContain('105 / 127 UTF-8 bytes');

    const over = diags.find((d) => d.partIds.includes(2));
    expect(over?.kind).toBe('group-bytes-exceeded');
    expect(over?.severity).toBe('error');
    expect(over?.detail).toContain('128 / 127 UTF-8 bytes');
  });
});

describe('ProblemsPanel Mods group', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('renders the Mods heading, Select Part button, and quick-fix button', () => {
    const selectModPart = vi.fn();
    const applyModQuickFix = vi.fn();
    const modDiagnostics: ModDiagnostic[] = [
      {
        key: 'mod:display-no-glow:7',
        kind: 'display-no-glow',
        severity: 'warning',
        title: 'Mesh #7: mod display face has no glow',
        detail: 'Tag #osd1-radar needs self-illumination.',
        partIds: [7],
        quickFix: 'enable-glow',
      },
    ];
    const problems = {
      checks: { failed: null, updating: false },
      list: null,
      details: false,
      opened: null,
      modDiagnostics,
      onChange: () => () => undefined,
      selectModPart,
      applyModQuickFix,
    };
    const panel = new ProblemsPanel({} as never, problems as never);
    const root = panel.element as unknown as FakeEl;
    const modsHeader = root.querySelector('[data-group="mods"]');
    expect(modsHeader).not.toBeNull();
    expect(modsHeader!.text()).toContain('Mods');

    const row = root.querySelector('[data-mod-diagnostic="display-no-glow"]');
    expect(row).not.toBeNull();
    const selectBtn = row!.querySelector('.show')!;
    const fixBtn = row!.querySelector('.fix-all')!;
    expect(selectBtn.textContent).toBe('Select Part');
    expect(fixBtn.textContent).toBe('Enable Glow');

    const prevElement = (globalThis as Record<string, unknown>).Element;
    (globalThis as Record<string, unknown>).Element = FakeEl;
    try {
      root.fire('click', { target: selectBtn });
      expect(selectModPart).toHaveBeenCalledWith(7);
      root.fire('click', { target: fixBtn });
      expect(applyModQuickFix).toHaveBeenCalledWith(modDiagnostics[0]);
    } finally {
      if (prevElement === undefined) delete (globalThis as Record<string, unknown>).Element;
      else (globalThis as Record<string, unknown>).Element = prevElement;
    }
  });
});

describe('ModPacksPanel model & DRMODPK bundling', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('formats MB budget and enforces signed-only checkbox gating', () => {
    expect(formatMb(0)).toBe('0.0');
    expect(formatMb(25 * MB)).toBe('25.0');
    expect(formatMb(12.5 * MB)).toBe('12.5');

    const catalog = makeCatalog();
    const installedAssets = new Map<string, InstalledAssetPackInfo>([
      ['lcars', { id: 'lcars', name: 'LCARS Panels', version: '1.0.0', packType: 'displays', signed: true, sizeBytes: 4 * MB, sha256: SHA_A }],
      ['customvoice', { id: 'customvoice', name: 'Custom Voice', version: '0.2.0', packType: 'voice', signed: false, sizeBytes: 2 * MB }],
    ]);

    const model = buildModPackPanelModel({
      referenced: [
        { id: 'lcars', packType: 'displays', sourceTags: ['#osm1-lcars-bridge_status'], partIds: [1] },
        { id: 'customvoice', packType: 'voice', sourceTags: [], partIds: [] },
        { id: 'tactical', packType: 'mod', sourceTags: ['#osd1-radar'], partIds: [2] },
        { id: 'missingpack', packType: 'models', sourceTags: ['#osm1-model-missingpack-core'], partIds: [3] },
      ],
      catalog,
      bundled: [],
      installedAssets,
    });

    const lcars = model.rows.find((r) => r.id === 'lcars')!;
    expect(lcars.statusLabel).toBe('Installed & Signed');
    expect(lcars.bundleable).toBe(true);
    expect(lcars.disabled).toBe(false);

    const unsigned = model.rows.find((r) => r.id === 'customvoice')!;
    expect(unsigned.statusLabel).toBe('Installed (Unsigned)');
    expect(unsigned.bundleable).toBe(false);
    expect(unsigned.disabled).toBe(true);
    expect(unsigned.disabledReason).toMatch(/unsigned/i);

    const codeMod = model.rows.find((r) => r.id === 'tactical')!;
    expect(codeMod.statusLabel).toBe('Installed & Signed');
    expect(codeMod.bundleable).toBe(false);
    expect(codeMod.disabled).toBe(true);
    expect(codeMod.disabledReason).toMatch(/code mods/i);

    const missing = model.rows.find((r) => r.id === 'missingpack')!;
    expect(missing.statusLabel).toBe('Missing');
    expect(missing.bundleable).toBe(false);
    expect(missing.disabled).toBe(true);
  });

  it('disables adding a pack that would exceed the 25 MB cap with clear explanation', () => {
    const catalog = makeCatalog();
    const installedAssets = new Map<string, InstalledAssetPackInfo>([
      ['lcars', { id: 'lcars', name: 'LCARS Panels', version: '1.0.0', packType: 'displays', signed: true, sizeBytes: 18 * MB, sha256: SHA_A }],
      ['scifi', { id: 'scifi', name: 'Sci-Fi Rigs', version: '1.2.0', packType: 'models', signed: true, sizeBytes: 10 * MB, sha256: SHA_B }],
    ]);
    const bundled: TabBundledPackView[] = [
      { id: 'lcars', version: '1.0.0', sha256: SHA_A, status: 'installed', sizeBytes: 18 * MB },
    ];

    const model = buildModPackPanelModel({
      referenced: [
        { id: 'lcars', packType: 'displays', sourceTags: [], partIds: [1] },
        { id: 'scifi', packType: 'models', sourceTags: [], partIds: [2] },
      ],
      catalog,
      bundled,
      installedAssets,
      totalBytesOverride: 18 * MB,
      maxBytes: MAX_BUNDLED_PACK_BYTES,
    });

    expect(model.budget.usedMbText).toBe('18.0');
    expect(model.budget.maxMbText).toBe('25.0');

    const scifi = model.rows.find((r) => r.id === 'scifi')!;
    expect(scifi.wouldExceedCap).toBe(true);
    expect(scifi.disabled).toBe(true);
    expect(scifi.disabledReason).toContain('25.0 MB');

    const denied = computeNextBundledIds(['lcars'], 'scifi', true, model);
    expect(denied.ok).toBe(false);
    if (!denied.ok) expect(denied.reason).toContain('25.0 MB');
  });

  it('preserves untouched uninstalled bundled entries and allows explicit uncheck (Review Focus #4)', () => {
    const catalog = makeCatalog();
    const installedAssets = new Map<string, InstalledAssetPackInfo>([
      ['redalert', { id: 'redalert', name: 'Red Alert Klaxon', version: '1.0.0', packType: 'klaxon', signed: true, sizeBytes: 3 * MB, sha256: SHA_D }],
    ]);
    const bundled: TabBundledPackView[] = [
      { id: 'legacyaudio', version: '1.0.0', sha256: SHA_C, status: 'missing', sizeBytes: 5 * MB },
    ];

    const model = buildModPackPanelModel({
      referenced: [{ id: 'redalert', packType: 'klaxon', sourceTags: [], partIds: [] }],
      catalog,
      bundled,
      installedAssets,
      totalBytesOverride: 5 * MB,
    });

    const legacy = model.rows.find((r) => r.id === 'legacyaudio')!;
    expect(legacy.status).toBe('bundled-not-installed');
    expect(legacy.statusLabel).toBe('Bundled (not installed)');
    expect(legacy.checked).toBe(true);
    expect(legacy.disabled).toBe(false);
    expect(legacy.bundleable).toBe(true);

    // Adding another pack preserves `legacyaudio` in the list.
    const added = computeNextBundledIds(model.bundledIds, 'redalert', true, model);
    expect(added).toEqual({ ok: true, nextIds: ['legacyaudio', 'redalert'] });

    // Explicitly unchecking removes `legacyaudio`.
    const removed = computeNextBundledIds(model.bundledIds, 'legacyaudio', false, model);
    expect(removed).toEqual({ ok: true, nextIds: [] });

    // Companion modPacks refs include both entries with valid sha256.
    const refs = buildCompanionModPackRefs(model, [
      { id: 'redalert', name: 'Red Alert Klaxon', description: '', kind: 'assets', pack_type: 'klaxon', version: '1.0.0', sha256: SHA_D, size: 3 * MB, url: 'https://example.com/r.zip', uses: [], preview: false },
    ]);
    expect(refs.some((r) => r.id === 'legacyaudio' && r.sha256 === SHA_C)).toBe(true);
    expect(refs.some((r) => r.id === 'redalert' && r.sha256 === SHA_D)).toBe(true);
  });

  it('calls window.drydockMods.bundledPacksSet and syncs companion.modPacks when toggled in DOM', async () => {
    const bundledPacksSet = vi.fn(async (ids: readonly string[]) => ({
      ok: true,
      packs: ids.includes('redalert')
        ? [
            { id: 'legacyaudio', version: '1.0.0', sha256: SHA_C, status: 'missing' as const, sizeBytes: 5 * MB },
            { id: 'redalert', version: '1.0.0', sha256: SHA_D, status: 'installed' as const, sizeBytes: 3 * MB },
          ]
        : [{ id: 'legacyaudio', version: '1.0.0', sha256: SHA_C, status: 'missing' as const, sizeBytes: 5 * MB }],
      totalBytes: ids.includes('redalert') ? 8 * MB : 5 * MB,
      maxBytes: MAX_BUNDLED_PACK_BYTES,
    }));
    const onSyncCompanionModPacks = vi.fn();

    const prevMods = (globalThis as Record<string, unknown>).drydockMods;
    (globalThis as Record<string, unknown>).drydockMods = {
      bundledPacksList: async () => ({
        ok: true,
        packs: [{ id: 'legacyaudio', version: '1.0.0', sha256: SHA_C, status: 'missing' as const, sizeBytes: 5 * MB }],
        totalBytes: 5 * MB,
        maxBytes: MAX_BUNDLED_PACK_BYTES,
        dirty: false,
      }),
      catalog: async () => ({
        entries: [
          { id: 'redalert', name: 'Red Alert Klaxon', description: '', kind: 'assets', pack_type: 'klaxon', version: '1.0.0', sha256: SHA_D, size: 3 * MB, url: 'https://example.com/r.zip', uses: [], preview: false },
        ],
      }),
      status: async () => ({
        installed: [
          { id: 'redalert', signed: true, broken: null, manifest: { name: 'Red Alert Klaxon', version: '1.0.0', kind: 'assets', pack_type: 'klaxon' } },
        ],
      }),
      bundledPacksSet,
    };

    try {
      const registry = new ModFeatureRegistry(undefined, makeCatalog());
      const ctx = {
        session: {
          host: {
            design: {} as api.Design,
            companion: { version: 1, modPacks: [{ id: 'redalert', version: '1.0.0', sha256: SHA_D }] } as unknown as api.Companion,
            onChange: () => () => undefined,
          },
          onState: () => () => undefined,
        },
      };
      const panel = new ModPacksPanel(ctx as never, { registry, onSyncCompanionModPacks });
      await panel.refresh();

      const root = panel.element as unknown as FakeEl;
      expect(root.querySelector('.mod-packs-budget-text')?.textContent).toBe('5.0 / 25.0 MB');

      const redCb = root.querySelector('[data-bundle-pack="redalert"]')!;
      expect(redCb.disabled).toBe(false);
      expect(redCb.checked).toBe(false);
      redCb.checked = true;
      redCb.fire('change');

      await vi.waitFor(() => {
        expect(bundledPacksSet).toHaveBeenCalledWith(['legacyaudio', 'redalert']);
        expect(onSyncCompanionModPacks).toHaveBeenCalled();
        expect(root.querySelector('.mod-packs-budget-text')?.textContent).toBe('8.0 / 25.0 MB');
      });

      panel.dispose();
    } finally {
      if (prevMods === undefined) delete (globalThis as Record<string, unknown>).drydockMods;
      else (globalThis as Record<string, unknown>).drydockMods = prevMods;
    }
  });

  it('collectShipReferencedPacks extracts model, display, custom, and companion refs without system markers', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const refs = collectShipReferencedPacks(
      {} as api.Design,
      { version: 1, modPacks: [{ id: 'redalert', version: '1.0.0', sha256: SHA_D }] } as unknown as api.Companion,
      registry,
      () => [
        { id: 1, group: 'Eng #osm1-model-scifi-warp_core' },
        { id: 2, group: 'Bridge #osm1-lcars-bridge_status' },
        { id: 3, group: 'Pipe #osm1-x-devfx-steam-r6' },
        { id: 4, group: 'Power #osm1-x-sys-power' },
      ],
    );

    const ids = refs.map((r) => r.id).sort();
    expect(ids).toEqual(['devfx', 'lcars', 'redalert', 'scifi']);
  });
});

describe('Stage 3G theme invariant', () => {
  it('contains zero literal hex colors across all Stage 3G source files', () => {
    const hexRe = /\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/;
    const files = [
      'src/renderer/checks/problems.ts',
      'src/renderer/checks/problems-panel.ts',
      'src/renderer/launch/mod-packs-panel.ts',
      'src/renderer/launch/launch-workspace.ts',
    ];
    for (const rel of files) {
      const content = readFileSync(join(appDir, rel), 'utf8');
      expect(content, rel).not.toMatch(hexRe);
    }
  });
});
