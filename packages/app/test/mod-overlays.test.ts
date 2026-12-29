// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import type { MenuItemConstructorOptions } from 'electron';
import { menuTemplate, type MenuOptions } from '../src/main/menu';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { parseGroupTags } from '../src/renderer/mods/tag-codec';
import {
  computeModMotionTransform,
  computeModPivot,
  describeModOverlayGizmos,
  evalModTrigger,
  ModOverlays,
  type ModTriggerSimState,
} from '../src/renderer/view/mod-overlays';
import { KEYMAP } from '../src/shared/keys';
import type { ModBehaviorDef, ModFeatureCatalog } from '../src/shared/mods/protocol';
import { SYSTEM_MARKER_KEYS } from '../src/shared/mods/protocol';
import { TEXT } from '../src/shared/text';

function makeCustomBehavior(
  id: string,
  prefix: string,
  gizmo: ModBehaviorDef['gizmo'],
  params: ModBehaviorDef['params'] = [],
  format = prefix,
): ModBehaviorDef {
  return {
    id,
    name: `Behavior ${id}`,
    description: `Test behavior for ${gizmo.kind}`,
    category: 'effects',
    icon: 'wrench',
    gizmo,
    tag: { family: 'custom', prefix, format },
    params,
  };
}

function makeTestRegistry(): ModFeatureRegistry {
  const catalog: ModFeatureCatalog = {
    mods: [
      {
        id: 'testmod',
        name: 'Test Mod',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        displays: [
          { kind: 'tactical', hologram: false },
          { kind: 'holomap', hologram: true },
        ],
        objects: [],
        behaviors: [
          makeCustomBehavior(
            'g-sphere',
            '#osm1-x-testmod-sph',
            { kind: 'sphere', color: '33ccff', range_param: 'radius' },
            [{ id: 'radius', name: 'Radius', type: 'range', min: 1, max: 50, step: 1, default: 12, scale: 1 }],
            '#osm1-x-testmod-sph[-r{radius}]',
          ),
          makeCustomBehavior(
            'g-cone',
            '#osm1-x-testmod-cone',
            { kind: 'cone', color: 'ff8844', range_param: 'reach', angle_deg: 28 },
            [{ id: 'reach', name: 'Reach', type: 'range', min: 1, max: 40, step: 1, default: 10, scale: 1 }],
            '#osm1-x-testmod-cone[-r{reach}]',
          ),
          makeCustomBehavior(
            'g-pin',
            '#osm1-x-testmod-pin',
            { kind: 'pin', color: '88ff66' },
          ),
          makeCustomBehavior(
            'g-box',
            '#osm1-x-testmod-box',
            { kind: 'box', color: 'ddaa22', size_param: 'size' },
            [{ id: 'size', name: 'Size', type: 'range', min: 1, max: 20, step: 1, default: 4, scale: 1 }],
            '#osm1-x-testmod-box[-s{size}]',
          ),
        ],
      },
    ],
    displayPacks: [],
    modelPacks: [
      {
        id: 'demopack',
        name: 'Demo Models',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          rigs: [
            {
              id: 'reactor',
              name: 'Reactor Core',
              nodes: [{ name: 'root' }],
            },
          ],
        },
        rigSummaries: [
          {
            packId: 'demopack',
            rigId: 'reactor',
            name: 'Reactor Core',
            nodeCount: 1,
            triangleCount: 12,
            boundsMin: [-1, -1, 0],
            boundsMax: [1, 1, 4],
            rig: { id: 'reactor', name: 'Reactor Core', nodes: [{ name: 'root' }] },
          },
        ],
      },
    ],
    voicePacks: [],
    klaxonPacks: [],
  };
  return new ModFeatureRegistry(undefined, catalog);
}

describe('computeModPivot & computeModMotionTransform', () => {
  const min: readonly [number, number, number] = [-2, -4, 0];
  const max: readonly [number, number, number] = [6, 4, 8];

  it('computes c, lo, and hi pivots along the motion axis matching part_fx.cpp', () => {
    expect(computeModPivot(min, max, 'x', 'c')).toEqual([2, 0, 4]);
    expect(computeModPivot(min, max, 'x', 'lo')).toEqual([-2, 0, 4]);
    expect(computeModPivot(min, max, 'x', 'hi')).toEqual([6, 0, 4]);
    expect(computeModPivot(min, max, 'y', 'lo')).toEqual([2, -4, 4]);
    expect(computeModPivot(min, max, 'z', 'hi')).toEqual([2, 0, 8]);
  });

  it('returns identity transform when trigger is inactive or elapsed is zero', () => {
    const anim = { motion: 'spin' as const, axis: 'z' as const, speedTenths: 90, rangeTenths: 0 };
    const off = computeModMotionTransform(anim, 2.0, false, [2, 0, 4]);
    expect(off.active).toBe(false);
    expect(off.weight).toBe(0);
    expect(off.matrix.equals(new THREE.Matrix4())).toBe(true);

    const zero = computeModMotionTransform(anim, 0, true, [2, 0, 4]);
    expect(zero.active).toBe(false);
    expect(zero.matrix.equals(new THREE.Matrix4())).toBe(true);
  });

  it('matches part_fx.cpp math for spin around c, lo, and hi pivots', () => {
    const anim = { motion: 'spin' as const, axis: 'z' as const, speedTenths: 90, rangeTenths: 0 };
    for (const pivotKind of ['c', 'lo', 'hi'] as const) {
      const pivot = computeModPivot(min, max, 'z', pivotKind);
      const res = computeModMotionTransform(anim, 1.0, true, pivot);
      expect(res.active).toBe(true);
      expect(res.weight).toBeCloseTo(1 - Math.exp(-6.0), 5);
      // 90 deg/s * 1s = 90 deg, eased by weight.
      expect(res.rotationRad).toBeCloseTo((90 * Math.PI) / 180 * res.weight, 5);
      // Pivot point itself must stay fixed under the transform matrix.
      const p = new THREE.Vector3(...pivot).applyMatrix4(res.matrix);
      expect(p.x).toBeCloseTo(pivot[0], 5);
      expect(p.y).toBeCloseTo(pivot[1], 5);
      expect(p.z).toBeCloseTo(pivot[2], 5);
    }
  });

  it('handles slide and bob oscillations along the configured axis', () => {
    const slide = { motion: 'slide' as const, axis: 'x' as const, speedTenths: 10, rangeTenths: 40 }; // 1 Hz, 4 ft
    // At t = 0.25 s, sin(0.25 * 2pi) = 1.0, weight = 1 - exp(-1.5)
    const sRes = computeModMotionTransform(slide, 0.25, true, [0, 0, 0]);
    const expectedW = 1 - Math.exp(-1.5);
    expect(sRes.translation[0]).toBeCloseTo(4.0 * expectedW, 5);
    expect(sRes.translation[1]).toBe(0);
    expect(sRes.translation[2]).toBe(0);

    const bob = { motion: 'bob' as const, axis: 'z' as const, speedTenths: 10, rangeTenths: 25 }; // 1 Hz, 2.5 ft
    const bRes = computeModMotionTransform(bob, 0.75, true, [1, 2, 3]);
    expect(bRes.translation[2]).toBeCloseTo(-2.5 * (1 - Math.exp(-4.5)), 5);
    const origin = new THREE.Vector3(1, 2, 3).applyMatrix4(bRes.matrix);
    expect(origin.z).toBeCloseTo(3 + bRes.translation[2], 5);
  });

  it('handles hinge angle oscillation around lo and hi pivots', () => {
    const hinge = { motion: 'hinge' as const, axis: 'y' as const, speedTenths: 10, rangeTenths: 600 }; // 1 Hz, 60 deg
    const loPivot = computeModPivot(min, max, 'y', 'lo');
    const hiPivot = computeModPivot(min, max, 'y', 'hi');

    const loRes = computeModMotionTransform(hinge, 0.25, true, loPivot);
    const hiRes = computeModMotionTransform(hinge, 0.25, true, hiPivot);
    const expectedRad = (60 * Math.PI) / 180 * (1 - Math.exp(-1.5));
    expect(loRes.rotationRad).toBeCloseTo(expectedRad, 5);
    expect(hiRes.rotationRad).toBeCloseTo(expectedRad, 5);
    // Pivots stay fixed under their own hinge transforms; off-axis points swing by the expected arc.
    expect(new THREE.Vector3(...loPivot).applyMatrix4(loRes.matrix).distanceTo(new THREE.Vector3(...loPivot))).toBeLessThan(1e-4);
    expect(new THREE.Vector3(...hiPivot).applyMatrix4(hiRes.matrix).distanceTo(new THREE.Vector3(...hiPivot))).toBeLessThan(1e-4);
    const offAxis = new THREE.Vector3(loPivot[0] + 4, loPivot[1], loPivot[2]);
    const swung = offAxis.clone().applyMatrix4(loRes.matrix);
    expect(swung.x).toBeCloseTo(loPivot[0] + 4 * Math.cos(expectedRad), 4);
    expect(swung.z).toBeCloseTo(loPivot[2] - 4 * Math.sin(expectedRad), 4);

    // Distinct pivot translation along the axis is observable under pulse scaling: lo stays fixed under lo, moves under hi.
    const pulse = { motion: 'pulse' as const, axis: 'y' as const, speedTenths: 10, rangeTenths: 200 };
    const pLo = computeModMotionTransform(pulse, 0.25, true, loPivot);
    const pHi = computeModMotionTransform(pulse, 0.25, true, hiPivot);
    expect(new THREE.Vector3(...loPivot).applyMatrix4(pLo.matrix).distanceTo(new THREE.Vector3(...loPivot))).toBeLessThan(1e-4);
    expect(new THREE.Vector3(...loPivot).applyMatrix4(pHi.matrix).distanceTo(new THREE.Vector3(...loPivot))).toBeGreaterThan(1.0);
  });

  it('handles uniform pulse scaling around pivot', () => {
    const pulse = { motion: 'pulse' as const, axis: 'z' as const, speedTenths: 10, rangeTenths: 200 }; // 1 Hz, 20%
    const pivot = computeModPivot(min, max, 'z', 'c');
    const res = computeModMotionTransform(pulse, 0.25, true, pivot);
    expect(res.scale).toBeCloseTo(1 + 0.2 * (1 - Math.exp(-1.5)), 5);
    const moved = new THREE.Vector3(pivot[0] + 1, pivot[1], pivot[2]).applyMatrix4(res.matrix);
    expect(moved.x).toBeCloseTo(pivot[0] + res.scale, 5);
  });
});

describe('evalModTrigger & describeModOverlayGizmos', () => {
  it('evaluates all 7 trigger conditions accurately', () => {
    const base: ModTriggerSimState = {
      power: false,
      alert: false,
      ftl: false,
      gear: false,
      seat: false,
      dmg: false,
    };
    expect(evalModTrigger('always', base)).toBe(true);
    expect(evalModTrigger('pwr', base)).toBe(false);
    expect(evalModTrigger('pwr', { ...base, power: true })).toBe(true);
    expect(evalModTrigger('alert', { ...base, alert: true })).toBe(true);
    expect(evalModTrigger('ftl', { ...base, ftl: true })).toBe(true);
    expect(evalModTrigger('gear', { ...base, gear: true })).toBe(true);
    expect(evalModTrigger('seat', { ...base, seat: true })).toBe(true);
    expect(evalModTrigger('dmg', { ...base, dmg: true })).toBe(true);
  });

  it('describes all 9 canonical gizmo kinds including box and dynamic params', () => {
    const reg = makeTestRegistry();
    const cases: { group: string; expectedKind: string; check?: (g: ReturnType<typeof describeModOverlayGizmos>[number]) => void }[] = [
      { group: 'Bridge #osd1-tactical', expectedKind: 'panel', check: (g) => expect(g.hologram).toBe(false) },
      { group: 'Bridge #osd1-holomap-up', expectedKind: 'hologram', check: (g) => expect(g.hologram).toBe(true) },
      { group: 'Hull #osm1-anim-hinge-y-s15-r450-talert-plo', expectedKind: 'motion', check: (g) => expect(g.pivot).toBe('lo') },
      {
        group: 'Deck #osm1-light-ffaa22-r30-bpulse-c40',
        expectedKind: 'light',
        check: (g) => {
          expect(g.rangeFt).toBe(30);
          expect(g.coneDeg).toBe(40);
          expect(g.color).toBe(Number.parseInt('ffaa22', 16));
        },
      },
      {
        group: 'Eng #osm1-model-demopack-reactor-tpwr',
        expectedKind: 'model',
        check: (g) => {
          expect(g.missing).toBe(false);
          expect(g.pack).toBe('demopack');
          expect(g.rigId).toBe('reactor');
        },
      },
      {
        group: 'Room #osm1-x-testmod-sph-r18',
        expectedKind: 'sphere',
        check: (g) => {
          expect(g.rangeFt).toBe(18);
          expect(g.color).toBe(Number.parseInt('33ccff', 16));
        },
      },
      {
        group: 'Room #osm1-x-testmod-cone-r14',
        expectedKind: 'cone',
        check: (g) => {
          expect(g.rangeFt).toBe(14);
          expect(g.coneDeg).toBe(28);
          expect(g.color).toBe(Number.parseInt('ff8844', 16));
        },
      },
      {
        group: 'Room #osm1-x-testmod-pin',
        expectedKind: 'pin',
        check: (g) => expect(g.color).toBe(Number.parseInt('88ff66', 16)),
      },
      {
        group: 'Room #osm1-x-testmod-box-s7',
        expectedKind: 'box',
        check: (g) => {
          expect(g.sizeFt).toEqual([7, 7, 7]);
          expect(g.color).toBe(Number.parseInt('ddaa22', 16));
        },
      },
    ];

    const seenKinds = new Set<string>();
    for (const tc of cases) {
      const parsed = parseGroupTags(tc.group, reg);
      const gizmos = describeModOverlayGizmos(parsed, reg);
      expect(gizmos.length, tc.group).toBeGreaterThanOrEqual(1);
      expect(gizmos[0]!.kind, tc.group).toBe(tc.expectedKind);
      seenKinds.add(gizmos[0]!.kind);
      tc.check?.(gizmos[0]!);
    }
    expect(seenKinds.size).toBe(9);
  });

  it('flags missing model packs and emits pin gizmos for all 9 canonical system markers', () => {
    const reg = makeTestRegistry();
    const missingModel = describeModOverlayGizmos(parseGroupTags('Bay #osm1-model-missingpack-foo', reg), reg);
    expect(missingModel[0]?.kind).toBe('model');
    expect(missingModel[0]?.missing).toBe(true);

    for (const key of SYSTEM_MARKER_KEYS) {
      const pins = describeModOverlayGizmos(parseGroupTags(`#osm1-x-sys-${key}`, reg), reg);
      expect(pins).toHaveLength(1);
      expect(pins[0]!.kind).toBe('pin');
      expect(pins[0]!.source).toBe('system-marker');
      expect(pins[0]!.systemKey).toBe(key);
    }
  });
});

describe('ModOverlays state & View menu toggle', () => {
  it('manages visibility, play state, trigger simulation, and per-part fallback toggles', () => {
    const reg = makeTestRegistry();
    let invalidations = 0;
    const overlays = new ModOverlays({
      registry: reg,
      invalidate: () => { invalidations++; },
    });

    expect(overlays.isVisible()).toBe(true);
    overlays.setVisible(false);
    expect(overlays.isVisible()).toBe(false);
    expect(overlays.group.visible).toBe(false);
    overlays.setVisible(true);
    expect(overlays.group.visible).toBe(true);

    expect(overlays.isPlayActive()).toBe(false);
    overlays.setPlayActive(true);
    expect(overlays.isPlayActive()).toBe(true);

    overlays.setTriggerState({ alert: true, ftl: true });
    expect(overlays.getTriggerState()).toEqual({
      power: true,
      alert: true,
      ftl: true,
      gear: false,
      seat: false,
      dmg: false,
    });

    expect(overlays.isShowingFallback(42)).toBe(false);
    overlays.setShowFallback(42, true);
    expect(overlays.isShowingFallback(42)).toBe(true);
    overlays.setShowFallback(42, false);
    expect(overlays.isShowingFallback(42)).toBe(false);

    overlays.setShowSystemMarkers(true);
    expect(invalidations).toBeGreaterThan(0);

    // Paused tick returns false.
    overlays.setPlayActive(false);
    expect(overlays.tick(0.016)).toBe(false);

    overlays.dispose();
  });

  it('exposes View › Show Mod Overlays checkbox defaulting to true in menuTemplate', () => {
    const base: MenuOptions = { platform: 'win32', dev: false, keymap: KEYMAP, clip: false, command: () => undefined };
    const findItem = (t: MenuItemConstructorOptions[]) => {
      const view = t.find((m) => m.label === TEXT.menu.view);
      return (view?.submenu as MenuItemConstructorOptions[]).find((i) => i.label === 'Show Mod Overlays');
    };

    const defaultItem = findItem(menuTemplate(base));
    expect(defaultItem).toBeDefined();
    expect(defaultItem?.type).toBe('checkbox');
    expect(defaultItem?.checked).toBe(true);

    const toggled: boolean[] = [];
    const offItem = findItem(menuTemplate({ ...base, modOverlays: false, setModOverlays: (v) => toggled.push(v) }));
    expect(offItem?.checked).toBe(false);
    (offItem?.click as () => void)();
    expect(toggled).toEqual([true]);

    const qItem = findItem(menuTemplate({ ...base, questionUp: true }));
    expect(qItem?.enabled).toBe(false);
  });
});
