// SPDX-License-Identifier: MIT
// Wave 2 extensible manifest, display pack, model pack, layout group[128], and feature metadata validation tests.
import { createHash } from 'node:crypto';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
  DISPLAY_KIND_RE,
  DISPLAY_PACK_ID_RE,
  MODEL_PACK_ID_RE,
  MODEL_RIG_ID_RE,
  readDisplaysJson,
  readManifest,
  readModelsJson,
  readModFeatureMetadata,
  RESERVED_DISPLAY_PACK_IDS,
} from '../src/main/mods';
import { LAYOUT } from '../src/shared/mods/layout';
import {
  MOD_GIZMO_KINDS,
  MOD_ICON_KEYS,
  MOD_PARAM_TYPES,
  MODS_CHANNELS,
  SYSTEM_MARKER_KEYS,
  compareSemver,
  parseSemver,
  type ModFeatureCatalog,
  type ModManifest,
} from '../src/shared/mods/protocol';
import { ModFeatureRegistry, type ModFeatureModEntryWithTagId } from '../src/renderer/mods/feature-registry';
import {
  formatDisplayTag,
  parseGroupTags,
  RESERVED_DISPLAY_PACK_IDS as CODEC_RESERVED_DISPLAY_PACK_IDS,
} from '../src/renderer/mods/tag-codec';

const dirs: string[] = [];
async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

function sha256(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function baseMod(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    id: 'myfx',
    name: 'My Effects Mod',
    description: 'Custom effects for testing.',
    version: '1.0.0',
    api: [1, 1],
    kind: 'mod',
    displays: [],
    uses: ['parts', 'effects'],
    native: 'myfx.dll',
    preview: 'myfx.wasm',
    options: [],
    mixins: [],
    files: {},
    ...over,
  };
}

function makeOsmmV1Box(min: [number, number, number], max: [number, number, number]): Uint8Array {
  // 8 vertices, 12 triangles (36 indices)
  const vCount = 8;
  const iCount = 36;
  const buf = new ArrayBuffer(16 + vCount * 32 + iCount * 4);
  const bytes = new Uint8Array(buf);
  const view = new DataView(buf);
  bytes[0] = 0x4f;
  bytes[1] = 0x53;
  bytes[2] = 0x4d;
  bytes[3] = 0x4d;
  view.setUint32(4, 1, true);
  view.setUint32(8, vCount, true);
  view.setUint32(12, iCount, true);
  const verts: [number, number, number][] = [
    [min[0], min[1], min[2]],
    [max[0], min[1], min[2]],
    [max[0], max[1], min[2]],
    [min[0], max[1], min[2]],
    [min[0], min[1], max[2]],
    [max[0], min[1], max[2]],
    [max[0], max[1], max[2]],
    [min[0], max[1], max[2]],
  ];
  verts.forEach(([x, y, z], i) => {
    view.setFloat32(16 + i * 12, x, true);
    view.setFloat32(16 + i * 12 + 4, y, true);
    view.setFloat32(16 + i * 12 + 8, z, true);
  });
  const indices = [
    0, 1, 2, 0, 2, 3,
    4, 5, 6, 4, 6, 7,
    0, 1, 5, 0, 5, 4,
    2, 3, 7, 2, 7, 6,
    1, 2, 6, 1, 6, 5,
    3, 0, 4, 3, 4, 7,
  ];
  indices.forEach((idx, i) => {
    view.setUint32(16 + vCount * 32 + i * 4, idx, true);
  });
  return bytes;
}

describe('Wave 2 layout & protocol constants', () => {
  it('bumps OsmTaggedPart.group to 128 bytes and total size to 164', () => {
    expect(LAYOUT.OsmTaggedPart.bytes).toBe(164);
    expect(LAYOUT.OsmTaggedPart.group).toEqual([36, 'text', 128]);
    expect(LAYOUT.OsmTaggedPart.group[0] + LAYOUT.OsmTaggedPart.group[2]).toBe(LAYOUT.OsmTaggedPart.bytes);
  });

  it('exports reserved IDs, regexes, icons, gizmos, params, system markers, and IPC channels', () => {
    expect([...RESERVED_DISPLAY_PACK_IDS].sort()).toEqual(['anim', 'light', 'model', 'sys', 'x']);
    expect([...CODEC_RESERVED_DISPLAY_PACK_IDS].sort()).toEqual(['anim', 'light', 'model', 'sys', 'x']);
    expect(MODEL_RIG_ID_RE.test('warp_core')).toBe(true);
    expect(MODEL_RIG_ID_RE.test('warp-core')).toBe(false);
    expect(DISPLAY_KIND_RE.test('eng_status')).toBe(true);
    expect(DISPLAY_KIND_RE.test('eng-status')).toBe(false);
    expect(DISPLAY_PACK_ID_RE.test('starfleet1')).toBe(true);
    expect(DISPLAY_PACK_ID_RE.test('star-fleet')).toBe(false);
    expect(MODEL_PACK_ID_RE.test('myrig1')).toBe(true);
    expect(MODEL_PACK_ID_RE.test('my-rig')).toBe(false);
    expect(MOD_ICON_KEYS).toContain('flame');
    expect(MOD_ICON_KEYS).toContain('zone');
    expect(MOD_GIZMO_KINDS).toContain('box');
    expect(MOD_PARAM_TYPES).toContain('text');
    expect(MOD_PARAM_TYPES).toContain('pack-ref');
    expect(SYSTEM_MARKER_KEYS).toEqual([
      'power',
      'shields',
      'capacitor',
      'maneuver',
      'sensors',
      'life_support',
      'fuel',
      'hold',
      'ftl',
    ]);
    expect(MODS_CHANNELS.catalogFeatures).toBe('mods:catalog-features');
    expect(MODS_CHANNELS.listDevFolders).toBe('mods:list-dev-folders');
    expect(MODS_CHANNELS.addDevFolder).toBe('mods:add-dev-folder');
    expect(MODS_CHANNELS.removeDevFolder).toBe('mods:remove-dev-folder');
    expect(MODS_CHANNELS.validateDevFolders).toBe('mods:validate-dev-folders');
    expect(MODS_CHANNELS.packBuilderOpen).toBe('mods:pack-builder-open');
    expect(MODS_CHANNELS.packBuilderSaveFolder).toBe('mods:pack-builder-save-folder');
    expect(MODS_CHANNELS.packBuilderExportZip).toBe('mods:pack-builder-export-zip');
    expect(MODS_CHANNELS.packBuilderInstallLocal).toBe('mods:pack-builder-install-local');
    expect(MODS_CHANNELS.bundledPacksList).toBe('mods:bundled-packs-list');
    expect(MODS_CHANNELS.bundledPacksSet).toBe('mods:bundled-packs-set');
    expect(MODS_CHANNELS.installCatalogEntry).toBe('mods:install-catalog-entry');
  });

  it('parses and compares strict semver strings including multi-digit components and invalid inputs', () => {
    expect(parseSemver('0.0.0')).toEqual([0, 0, 0]);
    expect(parseSemver('1.0.0')).toEqual([1, 0, 0]);
    expect(parseSemver('1.10.23')).toEqual([1, 10, 23]);
    expect(parseSemver('01.0.0')).toBeNull();
    expect(parseSemver('1.02.0')).toBeNull();
    expect(parseSemver('1.0')).toBeNull();
    expect(parseSemver('v1.0.0')).toBeNull();
    expect(parseSemver('1.0.0-alpha')).toBeNull();
    expect(parseSemver('1.0.0.0')).toBeNull();
    expect(parseSemver('')).toBeNull();

    const ordered = ['0.0.0', '0.9.9', '1.0.0', '1.0.1', '1.2.0', '1.10.0', '2.0.0', '10.0.0'];
    for (let i = 0; i < ordered.length; i++) {
      expect(compareSemver(ordered[i]!, ordered[i]!)).toBe(0);
      for (let j = i + 1; j < ordered.length; j++) {
        expect(compareSemver(ordered[i]!, ordered[j]!)).toBe(-1);
        expect(compareSemver(ordered[j]!, ordered[i]!)).toBe(1);
      }
    }
    expect(compareSemver('invalid', '1.0.0')).toBe(0);
    expect(compareSemver('1.0.0', 'v1.0.0')).toBe(0);
    expect(compareSemver('', '')).toBe(0);
  });
});

describe('readManifest extensible objects[] & behaviors[]', () => {
  it('accepts Steam Vent object and custom behavior covering flame, zone, box, text, pack-ref, and all param types', () => {
    const manifest = readManifest(
      JSON.stringify(
        baseMod({
          objects: [
            {
              id: 'steam-vent',
              name: 'Steam Vent',
              description: 'Emits periodic steam jets in engineering rooms.',
              category: 'effects',
              icon: 'flame',
              placement: 'surface',
              default_size_ft: [1, 1, 0.25],
              fallback: 'box',
              gizmo: { kind: 'cone', color: 'aaccee', range_param: 'reach', angle_deg: 25 },
              tag: {
                family: 'custom',
                prefix: '#osm1-x-myfx-steam',
                format: '#osm1-x-myfx-steam[-r{reach}][-t{trigger}][-l{label}][-p{pack}][-m{mode}][-n{rate}][-c{tint}][-a{axis}][-g{active}]',
              },
              params: [
                { id: 'reach', name: 'Jet Reach', type: 'range', min: 1, max: 30, step: 1, default: 8, unit: 'ft', scale: 1 },
                { id: 'trigger', name: 'Trigger', type: 'trigger', default: 'pwr' },
                { id: 'label', name: 'Label', type: 'text', default: 'eng', max_length: 16 },
                { id: 'pack', name: 'SFX Pack', type: 'pack-ref', pack_type: 'klaxon', default: '' },
                { id: 'mode', name: 'Mode', type: 'choice', choices: [{ value: 'a', name: 'Burst' }, { value: 'b', name: 'Steady' }], default: 'a' },
                { id: 'rate', name: 'Rate', type: 'number', min: 0.5, max: 10, step: 0.5, default: 2, unit: 'Hz', scale: 10 },
                { id: 'tint', name: 'Tint', type: 'color', default: 'aaccee' },
                { id: 'axis', name: 'Axis', type: 'axis', default: 'z' },
                { id: 'active', name: 'Enabled', type: 'toggle', default: true, on_token: '-on' },
              ],
            },
          ],
          behaviors: [
            {
              id: 'aura-zone',
              name: 'Aura Zone',
              description: 'Marks a 3D box zone.',
              category: 'utility',
              icon: 'zone',
              attach_filter: 'any',
              gizmo: { kind: 'box', color: '44ddff', size_param: 'size' },
              tag: {
                family: 'custom',
                prefix: '#osm1-x-myfx-zone',
                format: '#osm1-x-myfx-zone[-s{size}]',
              },
              params: [{ id: 'size', name: 'Size', type: 'number', min: 1, max: 50, step: 1, default: 5, unit: 'ft' }],
            },
          ],
        }),
      ),
    );
    expect(typeof manifest).toBe('object');
    const m = manifest as ModManifest;
    expect(m.objects).toHaveLength(1);
    expect(m.behaviors).toHaveLength(1);
    expect(m.objects![0]!.icon).toBe('flame');
    expect(m.behaviors![0]!.gizmo.kind).toBe('box');
  });

  it('rejects custom tag prefix not starting with #osm1-x-<mod.id>-', () => {
    const res = readManifest(
      JSON.stringify(
        baseMod({
          objects: [
            {
              id: 'bad-prefix',
              name: 'Bad',
              description: 'Missing -x- namespace.',
              category: 'effects',
              icon: 'flame',
              placement: 'point',
              fallback: 'box',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-other-foo', format: '#osm1-other-foo' },
              params: [],
            },
          ],
        }),
      ),
    );
    expect(typeof res).toBe('string');
    expect(res).toContain('#osm1-x-myfx-');
  });

  it('rejects reserved display pack ids ("x", "anim") and hyphenated displays pack id', () => {
    const reservedX = readManifest(
      JSON.stringify(
        baseMod({
          id: 'x',
          kind: 'assets',
          pack_type: 'displays',
          native: null,
          preview: null,
          uses: [],
        }),
      ),
    );
    expect(typeof reservedX).toBe('string');
    expect(RESERVED_DISPLAY_PACK_IDS.has('x')).toBe(true);

    const reservedAnim = readManifest(
      JSON.stringify(
        baseMod({
          id: 'anim',
          kind: 'assets',
          pack_type: 'displays',
          native: null,
          preview: null,
          uses: [],
        }),
      ),
    );
    expect(typeof reservedAnim).toBe('string');
    expect(reservedAnim).toContain('reserved');

    const hyphenDisplay = readManifest(
      JSON.stringify(
        baseMod({
          id: 'my-displays',
          kind: 'assets',
          pack_type: 'displays',
          native: null,
          preview: null,
          uses: [],
        }),
      ),
    );
    expect(typeof hyphenDisplay).toBe('string');
    expect(hyphenDisplay).toContain('hyphens');
  });

  it('rejects text param with whitespace or >32 chars, >16 params, and >64 objects/behaviors', () => {
    const spaceText = readManifest(
      JSON.stringify(
        baseMod({
          behaviors: [
            {
              id: 'bad-text',
              name: 'Bad Text',
              description: 'Has whitespace.',
              category: 'utility',
              icon: 'wrench',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-x-myfx-txt', format: '#osm1-x-myfx-txt[-v{val}]' },
              params: [{ id: 'val', name: 'Value', type: 'text', default: 'has space' }],
            },
          ],
        }),
      ),
    );
    expect(typeof spaceText).toBe('string');

    const longText = readManifest(
      JSON.stringify(
        baseMod({
          behaviors: [
            {
              id: 'long-text',
              name: 'Long Text',
              description: 'Too long.',
              category: 'utility',
              icon: 'wrench',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-x-myfx-txt', format: '#osm1-x-myfx-txt' },
              params: [{ id: 'val', name: 'Value', type: 'text', default: 'a'.repeat(33) }],
            },
          ],
        }),
      ),
    );
    expect(typeof longText).toBe('string');

    const tooManyObjects = readManifest(
      JSON.stringify(
        baseMod({
          objects: Array.from({ length: 65 }, (_, i) => ({
            id: `obj-${i}`,
            name: `Obj ${i}`,
            description: 'Desc',
            category: 'utility',
            icon: 'wrench',
            placement: 'point',
            fallback: 'box',
            gizmo: { kind: 'pin' },
            tag: { family: 'custom', prefix: `#osm1-x-myfx-o${i}`, format: `#osm1-x-myfx-o${i}` },
            params: [],
          })),
        }),
      ),
    );
    expect(typeof tooManyObjects).toBe('string');

    const tooManyParams = readManifest(
      JSON.stringify(
        baseMod({
          behaviors: [
            {
              id: 'many-p',
              name: 'Many Params',
              description: 'Too many params.',
              category: 'utility',
              icon: 'wrench',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-x-myfx-mp', format: '#osm1-x-myfx-mp' },
              params: Array.from({ length: 17 }, (_, i) => ({
                id: `p${i}`,
                name: `P${i}`,
                type: 'toggle',
                default: false,
              })),
            },
          ],
        }),
      ),
    );
    expect(typeof tooManyParams).toBe('string');
  });

  it('rejects duplicate ids across objects[] and behaviors[] and assets packs with objects', () => {
    const dup = readManifest(
      JSON.stringify(
        baseMod({
          objects: [
            {
              id: 'shared',
              name: 'Obj',
              description: 'Desc',
              category: 'lights',
              icon: 'light',
              placement: 'surface',
              fallback: 'fixture',
              gizmo: { kind: 'light' },
              tag: { family: 'light', prefix: '#osm1-light-', format: '#osm1-light-' },
              params: [],
            },
          ],
          behaviors: [
            {
              id: 'shared',
              name: 'Beh',
              description: 'Desc',
              category: 'lights',
              icon: 'light',
              gizmo: { kind: 'light' },
              tag: { family: 'light', prefix: '#osm1-light-', format: '#osm1-light-' },
              params: [],
            },
          ],
        }),
      ),
    );
    expect(typeof dup).toBe('string');
    expect(dup).toContain('duplicate id');

    const assetObj = readManifest(
      JSON.stringify(
        baseMod({
          id: 'myassets',
          kind: 'assets',
          pack_type: 'voice',
          native: null,
          preview: null,
          uses: [],
          objects: [
            {
              id: 'nope',
              name: 'No',
              description: 'Desc',
              category: 'audio',
              icon: 'audio',
              placement: 'point',
              fallback: 'box',
              gizmo: { kind: 'sphere' },
              tag: { family: 'custom', prefix: '#osm1-x-myassets-n', format: '#osm1-x-myassets-n' },
              params: [],
            },
          ],
        }),
      ),
    );
    expect(typeof assetObj).toBe('string');
  });
});

describe('readDisplaysJson', () => {
  it('accepts valid displays.json with all 7 widget types and hologram projection matching displays.schema.json', () => {
    const parsed = readDisplaysJson(
      JSON.stringify({
        displays: [
          {
            kind: 'bridge_holo',
            name: 'Bridge Hologram',
            hologram: true,
            background: '081018',
            looks: [
              {
                id: 0,
                name: 'Tactical',
                bg: '050c14',
                primary: '00d4ff',
                accent: 'ffaa00',
                warn: 'ffcc00',
                crit: 'ff3333',
                text: 'e8f4ff',
                h: {
                  bg: '000000',
                  primary: 'ffffff',
                  accent: 'ffff00',
                  warn: 'ffaa00',
                  crit: 'ff0000',
                  text: 'ffffff',
                },
              },
            ],
            projection: { height_ft: 4.5, spin_dps: 15, opacity: 0.75, tilt_deg: 10 },
            widgets: [
              { type: 'rect', x: 0, y: 0, w: 1, h: 1, fill: 'bg', border: '00d4ff', radius: 0.05 },
              { type: 'label', x: 0.05, y: 0.05, w: 0.5, h: 0.1, text: 'HULL {hull_pct}% {alert}', color: 'text', size: 0.08, align: 'left', bold: true },
              { type: 'bar', x: 0.05, y: 0.2, w: 0.4, h: 0.08, metric: 'hull', label: 'Hull', orientation: 'horizontal', color: 'primary' },
              { type: 'alert_banner', x: 0.5, y: 0.05, w: 0.45, h: 0.1, text_green: 'GREEN', text_yellow: 'YELLOW', text_red: 'RED' },
              { type: 'system_list', x: 0.05, y: 0.35, w: 0.45, h: 0.55, max_rows: 6, compact: false },
              { type: 'shield_ring', x: 0.55, y: 0.3, w: 0.35, h: 0.4, show_labels: true, color: 'accent' },
              { type: 'image', x: 0.55, y: 0.75, w: 0.2, h: 0.2, file: 'emblem.png', opacity: 0.9, fit: 'stretch' },
            ],
          },
        ],
      }),
    );
    expect(typeof parsed).toBe('object');
    if (typeof parsed !== 'string') {
      expect(parsed.displays).toHaveLength(1);
      expect(parsed.displays[0]!.widgets).toHaveLength(7);
      expect(parsed.displays[0]!.looks[0]!.h?.bg).toBe('000000');
      expect(parsed.displays[0]!.projection?.spin_dps).toBe(15);
    }
  });

  it('rejects hyphenated display kind, invalid widget colors, empty widgets, and unknown keys (additionalProperties: false)', () => {
    const validLook = {
      id: 0,
      name: 'Standard',
      bg: '000000',
      primary: 'ffffff',
      accent: '00ff00',
      warn: 'ffaa00',
      crit: 'ff0000',
      text: 'ffffff',
    };
    const validLabel = { type: 'label', x: 0, y: 0, w: 1, h: 0.1, text: 'OK' };

    const hyphen = readDisplaysJson(
      JSON.stringify({
        displays: [{ kind: 'bridge-holo', name: 'Bad', hologram: false, background: '000000', looks: [validLook], widgets: [validLabel] }],
      }),
    );
    expect(typeof hyphen).toBe('string');

    const badColor = readDisplaysJson(
      JSON.stringify({
        displays: [{ kind: 'ok_kind', name: 'Bad Color', hologram: false, background: '#000000', looks: [validLook], widgets: [validLabel] }],
      }),
    );
    expect(typeof badColor).toBe('string');

    const emptyWidgets = readDisplaysJson(
      JSON.stringify({
        displays: [{ kind: 'ok_kind', name: 'Empty', hologram: false, background: '000000', looks: [validLook], widgets: [] }],
      }),
    );
    expect(typeof emptyWidgets).toBe('string');

    const unknownRoot = readDisplaysJson(
      JSON.stringify({
        extra: true,
        displays: [{ kind: 'ok_kind', name: 'Extra Root', hologram: false, background: '000000', looks: [validLook], widgets: [validLabel] }],
      }),
    );
    expect(typeof unknownRoot).toBe('string');
    expect(unknownRoot).toContain('unknown field');

    const unknownProj = readDisplaysJson(
      JSON.stringify({
        displays: [{
          kind: 'ok_kind',
          name: 'Legacy Proj',
          hologram: true,
          background: '000000',
          looks: [validLook],
          projection: { spin_deg_s: 15, tint: '00d4ff' },
          widgets: [validLabel],
        }],
      }),
    );
    expect(typeof unknownProj).toBe('string');
    expect(unknownProj).toContain('unknown field');

    const unknownWidgetFields = [
      { type: 'rect', x: 0, y: 0, w: 1, h: 1, stroke: 'accent' },
      { type: 'label', x: 0, y: 0, w: 1, h: 0.1, text: 'OK', font_size: 0.08 },
      { type: 'label', x: 0, y: 0, w: 1, h: 0.1, text: 'OK', opacity: 0.5 },
      { type: 'bar', x: 0, y: 0, w: 1, h: 0.1, metric: 'hull', track_color: 'bg' },
      { type: 'alert_banner', x: 0, y: 0, w: 1, h: 0.1, show_text: true },
      { type: 'system_list', x: 0, y: 0, w: 1, h: 0.5, systems: ['power'] },
      { type: 'shield_ring', x: 0, y: 0, w: 0.5, h: 0.5, stroke_width: 2 },
      { type: 'image', x: 0, y: 0, w: 0.5, h: 0.5, file: 'a.png', fit: 'fill' },
    ];
    for (const w of unknownWidgetFields) {
      const res = readDisplaysJson(
        JSON.stringify({
          displays: [{ kind: 'ok_kind', name: 'Bad Widget', hologram: false, background: '000000', looks: [validLook], widgets: [w] }],
        }),
      );
      expect(typeof res, JSON.stringify(w)).toBe('string');
    }
  });
});

describe('readModelsJson', () => {
  it('accepts valid rigs with underscore IDs and rejects hyphenated rig IDs', () => {
    const ok = readModelsJson(
      JSON.stringify({
        rigs: [
          {
            id: 'warp_core',
            name: 'Warp Core',
            nodes: [
              { name: 'base', mesh: 'base.osmm', pivot: 'c', offset: [0, 0, 0] },
              {
                name: 'rotor',
                parent: 'base',
                mesh: 'rotor.osmm',
                texture: 'rotor.png',
                pivot: 'lo',
                offset: [0, 0, 2],
                emissive: 1.5,
                double_sided: true,
                motion: { kind: 'spin', axis: 'z', speed: 45, trigger: 'pwr' },
                light: { color: '00aaff', range_ft: 20, behavior: 'pulse', cone_deg: 45 },
              },
            ],
          },
        ],
      }),
    );
    expect(typeof ok).toBe('object');
    if (typeof ok !== 'string') {
      expect(ok.rigs[0]!.id).toBe('warp_core');
      expect(ok.rigs[0]!.nodes).toHaveLength(2);
    }

    const bad = readModelsJson(
      JSON.stringify({
        rigs: [{ id: 'warp-core', nodes: [{ name: 'root' }] }],
      }),
    );
    expect(typeof bad).toBe('string');
    expect(bad).toContain('no hyphens');

    const badParent = readModelsJson(
      JSON.stringify({
        rigs: [{ id: 'warp_core', nodes: [{ name: 'child', parent: 'missing' }] }],
      }),
    );
    expect(typeof badParent).toBe('string');
    expect(badParent).toContain('unknown parent');
  });
});

describe('readModFeatureMetadata', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('loads displays.json metadata and computes model rig OSMM v1 bounds and triangle counts', async () => {
    const dDir = await makeTemp('drydock-disp-');
    const displaysJson = Buffer.from(
      JSON.stringify({
        displays: [
          {
            kind: 'tac_map',
            name: 'Tac Map',
            hologram: false,
            background: '000000',
            looks: [{ id: 0, name: 'Default', bg: '000000', primary: '00ff00', accent: '00aa00', warn: 'ffaa00', crit: 'ff0000', text: 'ffffff' }],
            widgets: [{ type: 'image', x: 0, y: 0, w: 1, h: 1, file: 'icon.png' }],
          },
        ],
      }),
      'utf8',
    );
    const pngStub = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    await writeFile(join(dDir, 'displays.json'), displaysJson);
    await writeFile(join(dDir, 'icon.png'), pngStub);
    const dManifest = readManifest(
      JSON.stringify(
        baseMod({
          id: 'tacpack',
          kind: 'assets',
          pack_type: 'displays',
          native: null,
          preview: null,
          uses: [],
          files: {
            'displays.json': sha256(displaysJson),
            'icon.png': sha256(pngStub),
          },
        }),
      ),
    ) as ModManifest;
    const dMeta = await readModFeatureMetadata(dDir, dManifest);
    expect(dMeta.error).toBeUndefined();
    expect(dMeta.displayPack?.displays[0]?.kind).toBe('tac_map');
    expect(dMeta.displayImages?.['icon.png']?.byteLength).toBe(8);

    const mDir = await makeTemp('drydock-model-');
    const baseMesh = makeOsmmV1Box([-1, -2, 0], [1, 2, 2]);
    const capMesh = makeOsmmV1Box([-0.5, -0.5, 0], [0.5, 0.5, 3]);
    const modelsJson = Buffer.from(
      JSON.stringify({
        rigs: [
          {
            id: 'reactor_rig',
            name: 'Reactor Rig',
            nodes: [
              { name: 'base', mesh: 'base.osmm', offset: [0, 0, 0] },
              { name: 'cap', parent: 'base', mesh: 'cap.osmm', offset: [0, 0, 2] },
            ],
          },
        ],
      }),
      'utf8',
    );
    await writeFile(join(mDir, 'models.json'), modelsJson);
    await writeFile(join(mDir, 'base.osmm'), baseMesh);
    await writeFile(join(mDir, 'cap.osmm'), capMesh);
    const mManifest = readManifest(
      JSON.stringify(
        baseMod({
          id: 'reactorpack',
          kind: 'assets',
          pack_type: 'models',
          native: null,
          preview: null,
          uses: [],
          files: {
            'models.json': sha256(modelsJson),
            'base.osmm': sha256(baseMesh),
            'cap.osmm': sha256(capMesh),
          },
        }),
      ),
    ) as ModManifest;
    const mMeta = await readModFeatureMetadata(mDir, mManifest);
    expect(mMeta.error).toBeUndefined();
    expect(mMeta.rigSummaries).toHaveLength(1);
    const s = mMeta.rigSummaries![0]!;
    expect(s.rigId).toBe('reactor_rig');
    expect(s.nodeCount).toBe(2);
    expect(s.triangleCount).toBe(24);
    expect(s.boundsMin).toEqual([-1, -2, 0]);
    expect(s.boundsMax).toEqual([1, 2, 5]);
  });
});

describe('API 1.2 #osd2-, -f, -holo, reserved sys, and tag_id routing', () => {
  it('parses and formats #osd1-, #osd2-, and #osm1- display tags with -f and -holo in canonical order', () => {
    const p1 = parseGroupTags('Bridge #osd1-status-2h-z120-up');
    expect(p1.display).toMatchObject({
      version: 1,
      pack: null,
      kind: 'status',
      look: 2,
      high: true,
      scale100: 120,
      raise10: 0,
      holo: false,
      up: true,
    });
    expect(formatDisplayTag({ kind: 'status', look: 2, high: true, scale100: 120, up: true })).toBe('#osd1-status-2h-z120-up');

    const p2 = parseGroupTags('Bridge #osd2-navmap-4h-z80-f45-holo-up');
    expect(p2.display).toMatchObject({
      version: 2,
      pack: null,
      kind: 'navmap',
      look: 4,
      high: true,
      scale100: 80,
      raise10: 45,
      holo: true,
      up: true,
    });
    // Auto-upgrades #osd1- to #osd2- when raise10 > 0 or holo === true.
    expect(formatDisplayTag({ version: 1, kind: 'navmap', look: 4, high: true, scale100: 80, raise10: 45, holo: true, up: true })).toBe('#osd2-navmap-4h-z80-f45-holo-up');
    expect(formatDisplayTag({ version: 1, kind: 'navmap', raise10: 5 })).toBe('#osd2-navmap-f05');
    expect(formatDisplayTag({ version: 1, kind: 'navmap', raise10: 0, holo: false })).toBe('#osd1-navmap');
    expect(formatDisplayTag({ version: 2, kind: 'status', raise10: 0, holo: false })).toBe('#osd2-status');

    const pm = parseGroupTags('Deck #osm1-dd-navmap-4h-z80-f25-holo-up');
    expect(pm.display).toMatchObject({
      version: 1,
      pack: 'dd',
      kind: 'navmap',
      look: 4,
      high: true,
      scale100: 80,
      raise10: 25,
      holo: true,
      up: true,
    });
    expect(formatDisplayTag({ pack: 'dd', kind: 'navmap', look: 4, high: true, scale100: 80, raise10: 25, holo: true, up: true })).toBe('#osm1-dd-navmap-4h-z80-f25-holo-up');
  });

  it('refuses #osd1- with -f/-holo, malformed #osd2- ordering, #osd3-, #osm2-, and reserved sys pack id', () => {
    const refused = [
      '#osd1-navmap-f45',
      '#osd1-navmap-holo',
      '#osd2-status-f00',
      '#osd2-navmap-holo-f45',
      '#osd2-navmap-f45-z60',
      '#osd3-status',
      '#osm2-dd-status',
      '#osm1-sys-status',
    ];
    for (const tag of refused) {
      const parsed = parseGroupTags(`Bridge ${tag}`);
      expect(parsed.display, tag).toBeNull();
      expect(parsed.unknownTags, tag).toContain(tag);
    }
  });

  it('registers code mods by tag_id, emits #osm1-dd-<kind> for displays, keeps backwards compat, and supports shared tag_id', () => {
    const modA: ModFeatureModEntryWithTagId = {
      id: 'displays',
      tag_id: 'dd',
      name: 'Bundled Displays',
      version: '1.2.0',
      signed: true,
      source: 'kit',
      displays: [{ kind: 'status', hologram: false }],
      objects: [],
      behaviors: [],
    };
    const modB: ModFeatureModEntryWithTagId = {
      id: 'displays_ext',
      tag_id: 'dd',
      name: 'Displays Extension',
      version: '1.0.0',
      signed: true,
      source: 'installed',
      displays: [{ kind: 'navmap', hologram: true }],
      objects: [],
      behaviors: [],
    };
    const catalog: ModFeatureCatalog = {
      mods: [modA, modB],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    };
    const reg = new ModFeatureRegistry(undefined, catalog);
    expect(reg.getModsByTagId('dd').map((m) => m.id)).toEqual(['displays', 'displays_ext']);

    const statusObj = reg.getObjects().find((o) => o.id === 'display-status');
    const navObj = reg.getObjects().find((o) => o.id === 'display-navmap');
    expect(statusObj?.tag.prefix).toBe('#osm1-dd-status');
    expect(navObj?.tag.prefix).toBe('#osm1-dd-navmap');

    // Backwards compatibility lookups.
    expect(reg.resolveDisplayByTag('dd', 'status')?.modId).toBe('displays');
    expect(reg.resolveDisplayByTag('displays', 'status')?.modId).toBe('displays');
    expect(reg.resolveDisplayByTag(null, 'status')?.modId).toBe('displays');
    expect(reg.resolveDisplayByTag('dd', 'navmap')?.modId).toBe('displays_ext');
  });

  it('produces zero duplicate objects/behaviors when displays declares #osm1-dd-<kind>, and has no displays -> dd magic without tag_id', () => {
    const displaysWithExplicitTag: ModFeatureModEntryWithTagId = {
      id: 'displays',
      tag_id: 'dd',
      name: 'Bundled Displays',
      version: '1.2.0',
      signed: true,
      source: 'kit',
      displays: [{ kind: 'status', hologram: false }],
      objects: [
        {
          id: 'status',
          name: 'Status Display',
          description: 'Status wall panel.',
          category: 'displays',
          icon: 'display',
          placement: 'wall',
          default_size_ft: [4, 2.5, 0.1],
          fallback: 'panel',
          gizmo: { kind: 'panel' },
          tag: { family: 'display', prefix: '#osm1-dd-status', format: '#osm1-dd-status[-{look}]' },
          params: [],
        },
      ],
      behaviors: [
        {
          id: 'status-surface',
          name: 'Status Display',
          description: 'Turns a flat surface into a Status Display.',
          category: 'displays',
          icon: 'display',
          attach_filter: 'flat-quad',
          gizmo: { kind: 'panel' },
          tag: { family: 'display', prefix: '#osm1-dd-status', format: '#osm1-dd-status[-{look}]' },
          params: [],
        },
      ],
    };

    const regWithTag = new ModFeatureRegistry(undefined, {
      mods: [displaysWithExplicitTag],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    });
    expect(regWithTag.getObjects()).toHaveLength(1);
    expect(regWithTag.getBehaviors()).toHaveLength(1);
    expect(regWithTag.getObjects()[0]?.synthesized).toBe(false);
    expect(regWithTag.getBehaviors()[0]?.synthesized).toBe(false);
    expect(regWithTag.getObjects()[0]?.tag.prefix).toBe('#osm1-dd-status');
    expect(regWithTag.getBehaviors()[0]?.tag.prefix).toBe('#osm1-dd-status');

    // Without tag_id, even mod.id === 'displays' gets NO hardcoded 'dd' tag_id.
    const displaysNoTag: ModFeatureModEntryWithTagId = {
      id: 'displays',
      name: 'Bundled Displays',
      version: '1.2.0',
      signed: true,
      source: 'kit',
      displays: [{ kind: 'status', hologram: false }],
      objects: [],
      behaviors: [],
    };
    const regNoTag = new ModFeatureRegistry(undefined, {
      mods: [displaysNoTag],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    });
    expect(regNoTag.getModsByTagId('dd')).toEqual([]);
    expect(regNoTag.getDisplayKinds()[0]?.tagId).toBeUndefined();
    expect(regNoTag.getDisplayKinds()[0]?.packId).toBeNull();
    expect(regNoTag.getObjects()[0]?.tag.prefix).toBe('#osd1-status');
  });
});
