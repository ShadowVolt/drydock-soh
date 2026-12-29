// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import {
  formatAnimTag,
  formatCustomTag,
  formatDisplayTag,
  formatLightTag,
  formatModelTag,
  joinRoomAndModTags,
  MAX_MOD_GROUP_BYTES,
  parseGroupTags,
  removeBehaviorTag,
  splitRoomAndModTags,
  upsertBehaviorTag,
  utf8ByteLength,
} from '../src/renderer/mods/tag-codec';
import { RoomRow } from '../src/renderer/view/room-row';
import type { RoomListRow } from '../src/shared/interior-protocol';
import type { ModBehaviorDef, ModFeatureCatalog } from '../src/shared/mods/protocol';
import { installFakeDom } from './helpers/fake-dom';

const STEAM_BEHAVIOR: ModBehaviorDef = {
  id: 'steam-vent',
  name: 'Steam Vent',
  description: 'Emits periodic steam jets.',
  category: 'effects',
  icon: 'flame',
  placement: 'surface',
  fallback: 'box',
  gizmo: { kind: 'cone', color: 'aaccee', range_param: 'reach', angle_deg: 25 },
  tag: {
    family: 'custom',
    prefix: '#osm1-x-myfx-steam',
    format: '#osm1-x-myfx-steam[-r{reach}][-t{trigger}][-l{label}][-p{pack}][-m{mode}][-n{rate}][-c{tint}][-a{axis}][-on]',
  },
  params: [
    { id: 'reach', name: 'Reach', type: 'range', min: 1, max: 30, step: 1, default: 8, unit: 'ft', scale: 1 },
    { id: 'trigger', name: 'Trigger', type: 'trigger', default: 'pwr' },
    { id: 'label', name: 'Label', type: 'text', default: 'eng', max_length: 16 },
    { id: 'pack', name: 'SFX Pack', type: 'pack-ref', pack_type: 'klaxon', default: '' },
    {
      id: 'mode',
      name: 'Mode',
      type: 'choice',
      choices: [
        { value: 'a', name: 'Burst' },
        { value: 'b', name: 'Steady' },
      ],
      default: 'a',
    },
    { id: 'rate', name: 'Rate', type: 'number', min: 0.5, max: 10, step: 0.5, default: 2, unit: 'Hz', scale: 10 },
    { id: 'tint', name: 'Tint', type: 'color', default: 'aaccee' },
    { id: 'axis', name: 'Axis', type: 'axis', default: 'z' },
    { id: 'active', name: 'Active', type: 'toggle', default: false, on_token: '-on' },
  ],
};

const TOGGLE_BEHAVIOR: ModBehaviorDef = {
  id: 'vent-toggle',
  name: 'Vent Toggle',
  description: 'Simple toggle behavior.',
  category: 'effects',
  icon: 'flame',
  gizmo: { kind: 'pin' },
  tag: {
    family: 'custom',
    prefix: '#osm1-x-myfx-vt',
    format: '#osm1-x-myfx-vt[-r{reach}][{active}]',
  },
  params: [
    { id: 'reach', name: 'Reach', type: 'range', min: 1, max: 20, step: 1, default: 5, scale: 1 },
    { id: 'active', name: 'Active', type: 'toggle', default: false, on_token: '-on' },
  ],
};

function makeRegistry(): ModFeatureRegistry {
  const catalog: ModFeatureCatalog = {
    mods: [
      {
        id: 'myfx',
        name: 'My Effects',
        version: '1.0.0',
        signed: true,
        source: 'dev',
        displays: [{ kind: 'tactical', hologram: false }],
        objects: [],
        behaviors: [STEAM_BEHAVIOR, TOGGLE_BEHAVIOR],
      },
    ],
    displayPacks: [
      {
        id: 'lcars',
        name: 'LCARS Pack',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          displays: [
            {
              kind: 'bridge_holo',
              name: 'Bridge Holo',
              hologram: true,
              background: '000000',
              looks: [{ id: 0, name: 'Default', primary: '00d4ff', accent: 'ffaa00', warn: 'ffcc00', crit: 'ff3333', bg: '050c14', text: 'ffffff' }],
              widgets: [],
            },
          ],
        },
      },
    ],
    modelPacks: [],
    voicePacks: [],
    klaxonPacks: [],
  };
  return new ModFeatureRegistry(undefined, catalog);
}

describe('splitRoomAndModTags / joinRoomAndModTags', () => {
  it('splits trailing #osd* and #osm* tokens verbatim and preserves internal spaces in room names', () => {
    expect(splitRoomAndModTags('Main Bridge #osd1-tactical #osm1-x-myfx-steam-r8')).toEqual({
      room: 'Main Bridge',
      tags: '#osd1-tactical #osm1-x-myfx-steam-r8',
    });
    expect(splitRoomAndModTags('Engine Room')).toEqual({ room: 'Engine Room', tags: '' });
    expect(splitRoomAndModTags('#osm1-light-ffaa22-r20')).toEqual({ room: '', tags: '#osm1-light-ffaa22-r20' });
    expect(splitRoomAndModTags('Brücke   #OSD1-status  #OSM1-x-sys-power  ')).toEqual({
      room: 'Brücke',
      tags: '#OSD1-status  #OSM1-x-sys-power',
    });
    expect(joinRoomAndModTags('Main Bridge', '#osd1-tactical')).toBe('Main Bridge #osd1-tactical');
    expect(joinRoomAndModTags('', '#osd1-tactical')).toBe('#osd1-tactical');
    expect(joinRoomAndModTags('Main Bridge', '')).toBe('Main Bridge');
  });
});

describe('parseGroupTags', () => {
  it('parses all 4 canonical families, custom #osm1-x- tags, system markers, and preserves unknown tags', () => {
    const registry = makeRegistry();
    const group =
      'Main Bridge #osd1-tactical-2h-z120-up #osm1-anim-spin-z-s90-r10-tftl-plo #osm1-light-ffaa22-r40-bpulse-c35 #osm1-model-myrig-warp_core-tpwr #osm1-x-sys-power #osm1-x-myfx-vt-r12-on #osm1-unknown-custom-foo';
    const parsed = parseGroupTags(group, registry);

    expect(parsed.room).toBe('Main Bridge');
    expect(parsed.display).toEqual({
      raw: '#osd1-tactical-2h-z120-up',
      version: 1,
      pack: null,
      kind: 'tactical',
      look: 2,
      high: true,
      holo: false,
      scale100: 120,
      up: true,
      raise10: 0,
    });
    expect(parsed.anim).toEqual({
      raw: '#osm1-anim-spin-z-s90-r10-tftl-plo',
      motion: 'spin',
      axis: 'z',
      speedTenths: 90,
      rangeTenths: 10,
      trigger: 'ftl',
      pivot: 'lo',
    });
    expect(parsed.light).toEqual({
      raw: '#osm1-light-ffaa22-r40-bpulse-c35',
      hexRgb: 'ffaa22',
      rangeFt: 40,
      behavior: 'pulse',
      coneDeg: 35,
    });
    expect(parsed.model).toEqual({
      raw: '#osm1-model-myrig-warp_core-tpwr',
      pack: 'myrig',
      rigId: 'warp_core',
      trigger: 'pwr',
    });
    expect(parsed.systemMarkers).toEqual(['#osm1-x-sys-power']);
    expect(parsed.systemMarkerKeys).toEqual(['power']);
    expect(parsed.custom).toHaveLength(1);
    expect(parsed.custom[0]!.behaviorId).toBe('vent-toggle');
    expect(parsed.custom[0]!.values).toEqual({ reach: 12, active: true });
    expect(parsed.unknownTags).toEqual(['#osm1-unknown-custom-foo']);
  });

  it('parses display-pack #osm1-<pack>-<kind> tokens and rejects reserved pack ids into unknownTags', () => {
    const ok = parseGroupTags('Bridge #osm1-lcars-bridge_holo-1h-z90-up');
    expect(ok.display).toEqual({
      raw: '#osm1-lcars-bridge_holo-1h-z90-up',
      version: 1,
      pack: 'lcars',
      kind: 'bridge_holo',
      look: 1,
      high: true,
      holo: false,
      scale100: 90,
      up: true,
      raise10: 0,
    });
    expect(ok.unknownTags).toEqual([]);

    const reserved = parseGroupTags('Bridge #osm1-x-notregistered-1 #osm1-anim-bogus');
    expect(reserved.display).toBeNull();
    expect(reserved.anim).toBeNull();
    expect(reserved.unknownTags).toEqual(['#osm1-x-notregistered-1', '#osm1-anim-bogus']);
  });
});

describe('upsertBehaviorTag & removeBehaviorTag', () => {
  it('round-trips canonical and custom tags without dropping unknownTags or system markers', () => {
    const registry = makeRegistry();
    let group = 'Br #osm1-foo #osm1-x-sys-ftl';

    const d = upsertBehaviorTag(group, 'display', formatDisplayTag({ kind: 'tac', look: 1 }), registry);
    expect(d.ok).toBe(true);
    if (!d.ok) return;
    group = d.group;

    const a = upsertBehaviorTag(group, 'anim', { motion: 'hinge', axis: 'y', speedTenths: 5, rangeTenths: 450, pivot: 'lo' }, registry);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    group = a.group;

    const l = upsertBehaviorTag(group, 'light', { hexRgb: '#FF8800', rangeFt: 30 }, registry);
    expect(l.ok).toBe(true);
    if (!l.ok) return;
    group = l.group;

    const m = upsertBehaviorTag(group, 'model', { pack: 'rk', rigId: 'core', trigger: 'pwr' }, registry);
    expect(m.ok).toBe(true);
    if (!m.ok) return;
    group = m.group;

    expect(group).toContain('Br');
    expect(group).toContain('#osm1-foo');
    expect(group).toContain('#osm1-x-sys-ftl');
    expect(utf8ByteLength(group)).toBeLessThanOrEqual(MAX_MOD_GROUP_BYTES);

    const parsed = parseGroupTags(group, registry);
    expect(parsed.display?.kind).toBe('tac');
    expect(parsed.anim?.motion).toBe('hinge');
    expect(parsed.light?.hexRgb).toBe('ff8800');
    expect(parsed.model?.rigId).toBe('core');
    expect(parsed.systemMarkerKeys).toEqual(['ftl']);
    expect(parsed.unknownTags).toEqual(['#osm1-foo']);

    // Adding an extra verbose tag that pushes total length past 127 bytes refuses cleanly.
    const tooLong = upsertBehaviorTag(group, 'custom', '#osm1-x-myfx-steam-r25-talert-lengineering');
    expect(tooLong.ok).toBe(false);
    expect(tooLong.byteLength).toBeGreaterThan(MAX_MOD_GROUP_BYTES);

    // Remove anim only; everything else remains verbatim.
    const removed = removeBehaviorTag(group, 'anim', registry);
    expect(removed).not.toContain('#osm1-anim-');
    expect(removed).toContain('#osm1-foo');
    expect(removed).toContain('#osm1-x-sys-ftl');
    expect(removed).toContain('#osm1-light-ff8800-r30');
    expect(removed).toContain('#osm1-model-rk-core-tpwr');
    expect(removed).toContain('#osd1-tac-1');
  });

  it('formats custom #osm1-x- tags with all 9 param types and validates text params', () => {
    const formatted = formatCustomTag(STEAM_BEHAVIOR, {
      reach: 10,
      trigger: 'alert',
      label: 'port1',
      pack: 'alarm-pack',
      mode: 'b',
      rate: 2.5,
      tint: '#11aaff',
      axis: 'y',
    });
    expect(formatted.ok).toBe(true);
    if (formatted.ok) {
      expect(formatted.tag).toBe('#osm1-x-myfx-steam-r10-talert-lport1-palarm-pack-mb-n25-c11aaff-ay');
    }

    const badSpace = formatCustomTag(STEAM_BEHAVIOR, { label: 'two words' });
    expect(badSpace.ok).toBe(false);

    const badLong = formatCustomTag(STEAM_BEHAVIOR, { label: 'a'.repeat(17) });
    expect(badLong.ok).toBe(false);

    // Round-trip toggle behavior via upsertBehaviorTag.
    const registry = makeRegistry();
    const added = upsertBehaviorTag('Eng', TOGGLE_BEHAVIOR, { reach: 9, active: true }, registry);
    expect(added.ok).toBe(true);
    if (!added.ok) return;
    expect(added.group).toBe('Eng #osm1-x-myfx-vt-r9-on');

    const updated = upsertBehaviorTag(added.group, TOGGLE_BEHAVIOR, { reach: 14, active: false }, registry);
    expect(updated.ok).toBe(true);
    if (!updated.ok) return;
    expect(updated.group).toBe('Eng #osm1-x-myfx-vt-r14');
  });

  it('counts multi-byte UTF-8 bytes (Brücke) and refuses cleanly above 127 bytes (Review Focus #1)', () => {
    expect('Brücke'.length).toBe(6);
    expect(utf8ByteLength('Brücke')).toBe(7);

    // Pad with "Brücke" prefix so JS `.length` is <= 127 while UTF-8 byteLength is exactly 127 vs 128.
    const animTag = formatAnimTag({ motion: 'spin', axis: 'z', speedTenths: 90, rangeTenths: 10, trigger: 'alert', pivot: 'lo' });
    // Target: base + ' ' + animTag has UTF-8 byte length 128 (so JS length is 127 because 'ü' is 2 bytes!).
    const neededPrefixBytes = MAX_MOD_GROUP_BYTES + 1 - 1 - utf8ByteLength(animTag);
    const prefix = 'Brücke ' + 'a'.repeat(neededPrefixBytes - utf8ByteLength('Brücke '));
    expect(utf8ByteLength(prefix)).toBe(neededPrefixBytes);
    expect(prefix.length).toBe(neededPrefixBytes - 1);

    const refused = upsertBehaviorTag(prefix, 'anim', animTag);
    expect(refused.ok).toBe(false);
    expect(refused.byteLength).toBe(128);
    if (!refused.ok) {
      expect(refused.error).toContain('127');
    }

    // One byte shorter MUST succeed at exactly 127 UTF-8 bytes.
    const fittingPrefix = prefix.slice(0, -1);
    const accepted = upsertBehaviorTag(fittingPrefix, 'anim', animTag);
    expect(accepted.ok).toBe(true);
    expect(accepted.byteLength).toBe(127);
    if (accepted.ok) {
      expect(utf8ByteLength(accepted.group)).toBe(127);
    }
  });

  it('preserves canonical formatting helpers', () => {
    expect(formatLightTag({ hexRgb: '#00AAFF', rangeFt: 25, behavior: 'ftl' })).toBe('#osm1-light-00aaff-r25-bftl');
    expect(formatModelTag({ pack: 'myrig', rigId: 'core', trigger: 'always' })).toBe('#osm1-model-myrig-core');
    expect(formatModelTag({ pack: 'myrig', rigId: 'core', trigger: 'ftl' })).toBe('#osm1-model-myrig-core-tftl');
  });
});

describe('RoomRow with tagged part groups (Review Focus #2)', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  it('matches the room prefix of a part with trailing #osd/#osm tags', () => {
    const doc = new api.DesignDocument(
      api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0],
    );
    doc.apply(
      api.commandOfEdits(
        [api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] })],
        'Hull',
      ),
    );
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Brücke' })], 'Brücke'));
    doc.apply(
      api.commandOfEdits(
        [
          api.addPartOfType(
            'Mesh',
            { faces: api.shapeFaces('box', [[0, 0, 0], [2, 2, 2]]) as api.Face[] },
            {},
            { group: 'Brücke #osd1-tactical #osm1-x-myfx-steam' },
          ),
        ],
        'Tagged Mesh',
      ),
    );
    const meshId = doc.design.parts
      .filter((p) => p.type === api.PART_TYPES.Mesh)
      .map((p) => p.id)
      .pop()!;

    const room: RoomListRow = {
      key: 'room-1',
      id: 'room-1',
      name: 'Brücke',
      gameGroup: 'Brücke',
      parts: [],
      kind: 'room',
      floorFt: 0,
      maybeCorridor: false,
      platform: false,
      within: null,
      own: [],
      contents: [],
      worst: null,
      apart: null,
      plan: null,
      lining: [],
      walked: [],
      lights: [],
      emptyWalked: false,
      hasInnerWalls: false,
      hasCustomParts: false,
    };

    const row = new RoomRow({
      host: () => ({ design: doc.design, companion: doc.companion }),
      rooms: () => [room],
      onAssign: vi.fn(),
    });
    row.show([meshId]);
    expect(row.element.hidden).toBe(false);
    expect(row.currentValue).toBe('room-1');
  });
});
