// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import {
  animTagToValues,
  DEFAULT_TRIGGER_SIM_STATE,
  defaultValuesForMotion,
  humanRangeToTenths,
  humanSpeedToTenths,
  isAnimTriggerActive,
  rangeUnitOf,
  showsRangeForMotion,
  speedUnitOf,
  tenthsToHumanRange,
  tenthsToHumanSpeed,
  toggleTriggerPill,
  TRIGGER_PILLS,
  valuesToAnimTag,
  type ModMotionType,
  type ModMotionValues,
  type ModTriggerSimState,
} from '../src/renderer/model/mod-motion-panel';
import {
  buildModObjectPlacementTag,
  modMotionMenuChoices,
  modObjectChoices,
  placeModFaces,
} from '../src/renderer/model/edit-menus';
import { parseGroupTags, upsertBehaviorTag } from '../src/renderer/mods/tag-codec';
import { buildModFallbackFaces } from '../src/renderer/mods/mod-geometry';
import type { RegisteredModObject } from '../src/renderer/mods/feature-registry';

const ALL_MOTIONS: readonly ModMotionType[] = ['spin', 'slide', 'hinge', 'bob', 'pulse'];

describe('mod-motion-panel unit conversion helpers', () => {
  it('encodes and decodes speed for all 5 motion kinds matching part_fx.cpp', () => {
    // Spin uses 1:1 deg/s (s90 = 90 deg/s).
    expect(humanSpeedToTenths('spin', 90)).toBe(90);
    expect(tenthsToHumanSpeed('spin', 90)).toBe(90);
    expect(speedUnitOf('spin')).toBe('deg/s');
    expect(humanSpeedToTenths('spin', 0)).toBe(0);
    expect(humanSpeedToTenths('spin', 12345)).toBe(9999);
    expect(humanSpeedToTenths('spin', -5)).toBe(0);

    // Slide, hinge, bob, pulse use Hz encoded in tenths (s15 = 1.5 Hz).
    for (const kind of ['slide', 'hinge', 'bob', 'pulse'] as const) {
      expect(speedUnitOf(kind)).toBe('Hz');
      expect(humanSpeedToTenths(kind, 1.5)).toBe(15);
      expect(tenthsToHumanSpeed(kind, 15)).toBe(1.5);
      expect(humanSpeedToTenths(kind, 0.25)).toBe(3);
      expect(tenthsToHumanSpeed(kind, 3)).toBe(0.3);
      expect(humanSpeedToTenths(kind, 9999)).toBe(9999);
      expect(humanSpeedToTenths(kind, -1)).toBe(0);
    }
  });

  it('encodes and decodes range for all 5 motion kinds and handles Spin visibility', () => {
    // Spin hides Range and returns 0 / null unit.
    expect(showsRangeForMotion('spin')).toBe(false);
    expect(rangeUnitOf('spin')).toBeNull();
    expect(humanRangeToTenths('spin', 45)).toBe(0);
    expect(tenthsToHumanRange('spin', 450)).toBe(0);

    const expectedUnits: Readonly<Record<Exclude<ModMotionType, 'spin'>, 'deg' | 'ft' | '%'>> = {
      hinge: 'deg',
      slide: 'ft',
      bob: 'ft',
      pulse: '%',
    };
    for (const kind of ['hinge', 'slide', 'bob', 'pulse'] as const) {
      expect(showsRangeForMotion(kind)).toBe(true);
      expect(rangeUnitOf(kind)).toBe(expectedUnits[kind]);
      expect(humanRangeToTenths(kind, 45)).toBe(450);
      expect(tenthsToHumanRange(kind, 450)).toBe(45);
      expect(humanRangeToTenths(kind, 2.5)).toBe(25);
      expect(tenthsToHumanRange(kind, 25)).toBe(2.5);
      expect(humanRangeToTenths(kind, Number.NaN)).toBe(0);
    }
  });

  it('provides sensible default values for every motion kind', () => {
    for (const kind of ALL_MOTIONS) {
      const def = defaultValuesForMotion(kind);
      expect(def.speed).toBeGreaterThan(0);
      if (kind === 'spin') expect(def.range).toBe(0);
      else expect(def.range).toBeGreaterThan(0);
    }
  });
});

describe('mod-motion-panel tag round-trip', () => {
  it('round-trips all 5 motion kinds through formatAnimTag and parseGroupTags', () => {
    const cases: readonly ModMotionValues[] = [
      { motion: 'spin', axis: 'z', speed: 90, range: 0, trigger: 'always', pivot: 'c' },
      { motion: 'slide', axis: 'x', speed: 0.5, range: 2.5, trigger: 'pwr', pivot: 'lo' },
      { motion: 'hinge', axis: 'y', speed: 0.8, range: 45, trigger: 'gear', pivot: 'hi' },
      { motion: 'bob', axis: 'z', speed: 0.4, range: 1.2, trigger: 'ftl', pivot: 'c' },
      { motion: 'pulse', axis: 'z', speed: 1.5, range: 15, trigger: 'alert', pivot: 'c' },
    ];

    for (const input of cases) {
      const tag = valuesToAnimTag(input);
      if (input.motion === 'spin') {
        expect(tag).not.toMatch(/-r[0-9]/);
      } else {
        expect(tag).toMatch(/-r[0-9]/);
      }
      const group = `Bridge Prop ${tag}`;
      const parsed = parseGroupTags(group);
      expect(parsed.room).toBe('Bridge Prop');
      expect(parsed.anim).not.toBeNull();
      const decoded = animTagToValues(parsed.anim);
      expect(decoded).toEqual(input);
    }
  });

  it('preserves room prefix and sibling mod tags when updating anim tag', () => {
    const start = 'Main Bridge #osm1-light-ffaa22-r20-bon';
    const tag = valuesToAnimTag({ motion: 'hinge', axis: 'x', speed: 0.6, range: 30, trigger: 'seat', pivot: 'lo' });
    const res = upsertBehaviorTag(start, 'anim', tag);
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.group).toContain('Main Bridge');
      expect(res.group).toContain('#osm1-light-ffaa22-r20-bon');
      expect(res.group).toContain(tag);
    }
  });
});

describe('mod-motion-panel trigger test bar pills', () => {
  it('toggles all 6 trigger simulation pills cleanly without mutating previous state', () => {
    expect(TRIGGER_PILLS.map((p) => p.key)).toEqual(['power', 'alert', 'ftl', 'gear', 'seat', 'dmg']);
    let state: ModTriggerSimState = { ...DEFAULT_TRIGGER_SIM_STATE };
    expect(isAnimTriggerActive('always', state)).toBe(true);
    expect(isAnimTriggerActive('pwr', state)).toBe(true);
    expect(isAnimTriggerActive('alert', state)).toBe(false);

    for (const pill of TRIGGER_PILLS) {
      const before = state[pill.key];
      const next = toggleTriggerPill(state, pill.key);
      expect(next[pill.key]).toBe(!before);
      expect(state[pill.key]).toBe(before);
      state = next;
    }

    expect(isAnimTriggerActive('pwr', state)).toBe(false);
    expect(isAnimTriggerActive('alert', state)).toBe(true);
    expect(isAnimTriggerActive('ftl', state)).toBe(true);
    expect(isAnimTriggerActive('gear', state)).toBe(true);
    expect(isAnimTriggerActive('seat', state)).toBe(true);
    expect(isAnimTriggerActive('dmg', state)).toBe(true);
  });
});

describe('edit-menus Mod Motion & Mod Object helpers', () => {
  it('computes Mod Motion menu choices for non-anim, anim, and ineligible selections', () => {
    const none = modMotionMenuChoices({ eligible: false, hasAnim: false, partId: null, why: 'No part.' }, false);
    expect(none.map((c) => c.id)).toEqual(['modMotion.add', 'modMotion.edit', 'modMotion.play', 'modMotion.remove']);
    expect(none.find((c) => c.id === 'modMotion.add')?.heading).toBe('Mod Motion');
    expect(none.find((c) => c.id === 'modMotion.add')?.enabled).toBe(false);
    expect(none.find((c) => c.id === 'modMotion.edit')?.enabled).toBe(false);
    expect(none.find((c) => c.id === 'modMotion.play')?.enabled).toBe(true);
    expect(none.find((c) => c.id === 'modMotion.remove')?.enabled).toBe(false);

    const noAnim = modMotionMenuChoices({ eligible: true, hasAnim: false, partId: 7 }, false);
    expect(noAnim.find((c) => c.id === 'modMotion.add')?.enabled).toBe(true);
    expect(noAnim.find((c) => c.id === 'modMotion.edit')?.enabled).toBe(false);
    expect(noAnim.find((c) => c.id === 'modMotion.remove')?.enabled).toBe(false);

    const withAnim = modMotionMenuChoices({ eligible: true, hasAnim: true, partId: 7 }, true);
    expect(withAnim.find((c) => c.id === 'modMotion.add')?.enabled).toBe(false);
    expect(withAnim.find((c) => c.id === 'modMotion.edit')?.enabled).toBe(true);
    expect(withAnim.find((c) => c.id === 'modMotion.play')?.label).toBe('Stop Mod Motion');
    expect(withAnim.find((c) => c.id === 'modMotion.play')?.current).toBe(true);
    expect(withAnim.find((c) => c.id === 'modMotion.remove')?.enabled).toBe(true);
  });

  it('filters/groups Mod Object picker entries and builds placement tags + faces', () => {
    const sampleObjects: RegisteredModObject[] = [
      {
        id: 'display-tactical',
        qualifiedId: 'core:display-tactical',
        modId: 'core',
        modName: 'Ship Displays',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        synthesized: true,
        name: 'Tactical Display',
        description: 'Shows tactical radar.',
        category: 'displays',
        icon: 'display',
        placement: 'wall',
        fallback: 'panel',
        gizmo: { kind: 'panel' },
        tag: { family: 'display', prefix: '#osd1-tactical', format: '#osd1-tactical' },
        params: [],
      },
      {
        id: 'light-fixture',
        qualifiedId: 'fx:light-fixture',
        modId: 'fx',
        modName: 'Part FX',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        synthesized: false,
        name: 'Light Fixture',
        description: 'Dynamic ship light.',
        category: 'lights',
        icon: 'light',
        placement: 'surface',
        fallback: 'fixture',
        gizmo: { kind: 'light' },
        tag: { family: 'light', prefix: '#osm1-light-', format: '#osm1-light-{color}-r{range}-b{behavior}' },
        params: [
          { id: 'color', name: 'Color', type: 'color', default: 'ffd27a' },
          { id: 'range', name: 'Range', type: 'number', min: 1, max: 500, step: 1, default: 24 },
        ],
      },
    ];

    const all = modObjectChoices(sampleObjects);
    expect(all.map((c) => c.id)).toEqual(['core:display-tactical', 'fx:light-fixture']);
    expect(all[0]!.heading).toBe('Displays & Holograms');
    expect(all[1]!.heading).toBe('Lights');

    const filtered = modObjectChoices(sampleObjects, 'radar');
    expect(filtered.map((c) => c.id)).toEqual(['core:display-tactical']);

    expect(buildModObjectPlacementTag(sampleObjects[0]!)).toBe('#osd1-tactical');
    expect(buildModObjectPlacementTag(sampleObjects[1]!)).toBe('#osm1-light-ffd27a-r24-bon');

    const faces = buildModFallbackFaces('panel', { sizeFt: [4, 2, 0.1] });
    const placed = placeModFaces(faces, [10, 0, 5], [1, 0, 0], 0.01);
    expect(placed.length).toBe(1);
    const v0 = placed[0]!.tris[0]![0]!;
    expect(v0.pos[0]).toBeCloseTo(10.01, 4);
    expect(v0.normal[0]).toBeCloseTo(1, 4);
  });
});
