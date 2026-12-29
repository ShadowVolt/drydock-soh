// SPDX-License-Identifier: MIT
// Tests for System Markers (`#osm1-x-sys-<key>`): pure helpers, reading from both companion and hidden Mesh parts,
// all 9 canonical SYSTEM_MARKER_KEYS in Systems workspace UI, pin creation, 3D drag update (single undo step), and
// clear-to-auto (`null` when last marker cleared).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SYSTEM_MARKER_KEYS, type SystemMarkerKey } from '../src/shared/mods/protocol';
import {
  buildNextSystemMarkers,
  clearSystemMarker,
  extractSystemMarkerKey,
  formatMarkerCoords,
  readSystemMarkers,
  SYSTEM_MARKER_LABELS,
  SystemMarkerTool,
  type SystemMarkerViewLike,
} from '../src/renderer/systems/system-marker-tool';
import {
  missingSystemMarkerKeys,
  systemMarkerEntries,
  systemMarkerKeyForVolume,
} from '../src/renderer/systems/volume-rows';
import { Selection } from '../src/renderer/view/picking';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';
import type { DocumentHost } from '../src/renderer/worker-host';

vi.mock('../src/renderer/model/model-workspace', async (load) => {
  const real = await load<typeof import('../src/renderer/model/model-workspace')>();
  return { ...real, viewFrame: () => new FakeEl('div') };
});

function makeViewHarness() {
  const listeners = new Map<string, ((e: unknown) => void)[]>();
  const element = {
    addEventListener(type: string, fn: (e: unknown) => void) {
      listeners.set(type, [...(listeners.get(type) ?? []), fn]);
    },
    removeEventListener(type: string, fn: (e: unknown) => void) {
      listeners.set(type, (listeners.get(type) ?? []).filter((f) => f !== fn));
    },
    dispatchEvent: () => true,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 600 }),
    setPointerCapture: vi.fn(),
    releasePointerCapture: vi.fn(),
    style: { cursor: '' },
    fire(type: string, extra: Record<string, unknown>) {
      const ev = {
        type,
        button: 0,
        pointerId: 1,
        altKey: false,
        shiftKey: false,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
        ...extra,
      };
      for (const fn of listeners.get(type) ?? []) fn(ev);
      return ev;
    },
  };

  const overlays = new THREE.Group();
  const root = new THREE.Group();
  // Project world X,Y straight onto screen pixels centered at (400, 300) at 10 px/ft.
  const pxToWorld = (x: number, y: number): [number, number] => [(x - 400) / 10, (300 - y) / 10];
  const worldToPx = (x: number, y: number): [number, number] => [400 + x * 10, 300 - y * 10];

  const viewport = {
    orbit: { target: [0, 0, 0] as api.Vec3, distance: 60, yaw: 0, pitch: 0, ortho: false },
    beforeRender: null as (() => void) | null,
    ray: (px: readonly [number, number]) => {
      const [wx, wy] = pxToWorld(px[0], px[1]);
      return new THREE.Ray(new THREE.Vector3(wx, wy, 50), new THREE.Vector3(0, 0, -1));
    },
    project: (p: api.Vec3): [number, number] => worldToPx(p[0], p[1]),
    inFront: () => true,
    basis: () => ({ right: [1, 0, 0] as api.Vec3, up: [0, 1, 0] as api.Vec3, toward: [0, 0, 1] as api.Vec3 }),
    feetPerPixelAt: () => 0.1,
    invalidate: vi.fn(),
  };

  const view: SystemMarkerViewLike & { element: typeof element; scene: { root: THREE.Group; overlays: THREE.Group; clipPlanes: () => THREE.Plane[] } } = {
    element,
    scene: { root, overlays, clipPlanes: () => [] },
    viewport,
  };
  return { view, element, overlays, root, viewport, worldToPx };
}

function makeShipBytes(): Uint8Array {
  const hull = api.applyEdits(api.newDesign('spacecraft', 'Markers'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
  ]).design;
  return api.saveDesign(hull);
}

describe('system marker pure helpers', () => {
  it('defines labels for all 9 canonical SYSTEM_MARKER_KEYS', () => {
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
    for (const key of SYSTEM_MARKER_KEYS) {
      expect(typeof SYSTEM_MARKER_LABELS[key]).toBe('string');
      expect(SYSTEM_MARKER_LABELS[key].length).toBeGreaterThan(0);
    }
  });

  it('maps volume keys and reports missing canonical marker keys', () => {
    expect(systemMarkerKeyForVolume('powerPlant')).toBe('power');
    expect(systemMarkerKeyForVolume('shields')).toBe('shields');
    expect(systemMarkerKeyForVolume('capacitor')).toBe('capacitor');
    expect(systemMarkerKeyForVolume('maneuverDrive')).toBe('maneuver');
    expect(systemMarkerKeyForVolume('sensors')).toBe('sensors');
    expect(systemMarkerKeyForVolume('lifeSupport')).toBe('life_support');
    expect(systemMarkerKeyForVolume('fuel')).toBe('fuel');
    expect(systemMarkerKeyForVolume('hold')).toBe('hold');
    expect(systemMarkerKeyForVolume('ftl:42')).toBe('ftl');
    expect(systemMarkerKeyForVolume('framework')).toBeNull();
    expect(systemMarkerKeyForVolume('armor')).toBeNull();
    expect(systemMarkerKeyForVolume('bay:7')).toBeNull();

    const entries = systemMarkerEntries([
      { key: 'powerPlant' },
      { key: 'capacitor' },
      { key: 'fuel' },
      { key: 'hold' },
      { key: 'lifeSupport' },
      { key: 'maneuverDrive' },
    ]);
    expect(entries).toHaveLength(9);
    expect(missingSystemMarkerKeys([
      { key: 'powerPlant' },
      { key: 'capacitor' },
      { key: 'fuel' },
      { key: 'hold' },
      { key: 'lifeSupport' },
      { key: 'maneuverDrive' },
    ])).toEqual(['shields', 'sensors', 'ftl']);
  });

  it('extracts canonical keys from #osm1-x-sys-<key> group strings only', () => {
    for (const key of SYSTEM_MARKER_KEYS) {
      expect(extractSystemMarkerKey(`#osm1-x-sys-${key}`)).toBe(key);
      expect(extractSystemMarkerKey(`Engine Room #osm1-x-sys-${key} #osm1-anim-spin`)).toBe(key);
    }
    expect(extractSystemMarkerKey('#osm1-x-sys-unknown')).toBeNull();
    expect(extractSystemMarkerKey('#osm1-x-myfx-steam')).toBeNull();
    expect(extractSystemMarkerKey('Bridge')).toBeNull();
    expect(extractSystemMarkerKey('')).toBeNull();
  });

  it('formats custom [x, y, z] coordinates and Auto fallback', () => {
    expect(formatMarkerCoords(null)).toBe('Auto');
    expect(formatMarkerCoords(undefined)).toBe('Auto');
    expect(formatMarkerCoords([12, -4.5, -0])).toBe('[12.0, -4.5, 0.0] ft');
    expect(formatMarkerCoords([1.26, 2.34, 3.0])).toBe('[1.3, 2.3, 3.0] ft');
  });

  it('builds next marker map cleanly for all 9 keys and clears to null when last is removed', () => {
    let map: Record<string, api.Vec3> | null = {};
    for (let i = 0; i < SYSTEM_MARKER_KEYS.length; i++) {
      const key = SYSTEM_MARKER_KEYS[i]!;
      map = buildNextSystemMarkers(map, key, [i + 1, -(i + 2), i * 0.5]);
    }
    expect(Object.keys(map)).toHaveLength(9);
    expect(map.power).toEqual([1, -2, 0]);
    expect(map.ftl).toEqual([9, -10, 4]);

    // Update one key without disturbing others.
    const updated = buildNextSystemMarkers(map, 'sensors', [10.1234, 20.5678, -3]);
    expect(updated.sensors).toEqual([10.123, 20.568, -3]);
    expect(updated.power).toEqual([1, -2, 0]);
    // Input not mutated.
    expect(map.sensors).toEqual([5, -6, 2]);

    // Clear down to empty -> returns null on the very last key.
    let remaining: Record<string, api.Vec3> | null = updated;
    for (let i = 0; i < SYSTEM_MARKER_KEYS.length - 1; i++) {
      remaining = clearSystemMarker(remaining, SYSTEM_MARKER_KEYS[i]!);
      expect(remaining).not.toBeNull();
    }
    const lastKey = SYSTEM_MARKER_KEYS[SYSTEM_MARKER_KEYS.length - 1]!;
    expect(clearSystemMarker(remaining, lastKey)).toBeNull();
    expect(clearSystemMarker(null, 'power')).toBeNull();
  });

  it('rejects non-finite coordinates', () => {
    expect(() => buildNextSystemMarkers(null, 'power', [Number.NaN, 0, 0])).toThrow();
    expect(() => buildNextSystemMarkers(null, 'power', [0, Number.POSITIVE_INFINITY, 0])).toThrow();
  });

  it('prefers hidden #osm1-x-sys-<key> Mesh part centers over companion.systemMarkers', () => {
    const base = api.newDesign('spacecraft', 'Precedence');
    const hiddenRes = api.applyEdits(base, [
      api.addPartOfType(
        'Mesh',
        { faces: api.box([11.875, 21.875, 5.875], [12.125, 22.125, 6.125]) },
        undefined,
        { group: '#osm1-x-sys-power' },
      ),
    ]);
    const addedId = hiddenRes.change.added![0]!;
    const withHide = api.applyEdits(hiddenRes.design, [
      api.setPartFlags([addedId], { hidden: true }),
    ]).design;

    const comp: api.Companion = {
      ...api.EMPTY_COMPANION,
      systemMarkers: {
        power: [1, 2, 3],
        shields: [4, 5, 6],
      },
    };
    const merged = readSystemMarkers(withHide, comp);
    expect(merged.power).toEqual([12, 22, 6]);
    expect(merged.shields).toEqual([4, 5, 6]);
  });
});

describe('SystemMarkerTool 3D pin, drag, and clear workflow', () => {
  it('commits pin creation, drag update, and clear-to-auto (null) each as a single undo step via api.setSystemMarkers', async () => {
    const doc = loopDoc();
    const { host } = await doc.open(makeShipBytes(), null);
    const companionSpy = vi.spyOn(host, 'companionEdit');
    const harness = makeViewHarness();
    const statuses: string[] = [];

    const tool = new SystemMarkerTool({
      host: () => host,
      view: harness.view,
      status: (msg) => void statuses.push(msg),
    });

    // 1. Arm and click in view to place `power` pin at world (5, 2, 0).
    tool.togglePin('power');
    expect(tool.activeKey).toBe('power');
    const [px, py] = harness.worldToPx(5, 2);
    harness.element.fire('pointerdown', { clientX: px, clientY: py, pointerId: 1 });
    harness.element.fire('pointerup', { clientX: px, clientY: py, pointerId: 1 });
    await settle();

    expect(companionSpy).toHaveBeenCalledTimes(1);
    expect(companionSpy).toHaveBeenLastCalledWith(api.setSystemMarkers({ power: [5, 2, 0] }));
    expect(tool.activeKey).toBeNull();
    expect(tool.markers().power).toEqual([5, 2, 0]);
    expect(harness.overlays.children[0]!.children).toHaveLength(1);

    // 2. Directly drag the existing `power` pin to world (-3, 4, 0) -> single undo step on release.
    const [dx, dy] = harness.worldToPx(-3, 4);
    harness.element.fire('pointerdown', { clientX: px, clientY: py, pointerId: 2 });
    expect(tool.busy()).toBe(true);
    harness.element.fire('pointermove', { clientX: dx, clientY: dy, pointerId: 2 });
    expect(companionSpy).toHaveBeenCalledTimes(1); // preview only, no edit committed during drag!
    harness.element.fire('pointerup', { clientX: dx, clientY: dy, pointerId: 2 });
    await settle();

    expect(tool.busy()).toBe(false);
    expect(companionSpy).toHaveBeenCalledTimes(2);
    expect(companionSpy).toHaveBeenLastCalledWith(api.setSystemMarkers({ power: [-3, 4, 0] }));
    expect(tool.markers().power).toEqual([-3, 4, 0]);

    // 3. Pin a second key (`ftl`), then clear `power`, then clear last (`ftl` -> null).
    await tool.pin('ftl', [0, -10, 2]);
    await settle();
    expect(tool.markers().power).toEqual([-3, 4, 0]);
    expect(tool.markers().ftl).toEqual([0, -10, 2]);

    await tool.clear('power');
    await settle();
    expect(companionSpy).toHaveBeenLastCalledWith(api.setSystemMarkers({ ftl: [0, -10, 2] }));
    expect(tool.markers().power).toBeUndefined();
    expect(tool.markers().ftl).toEqual([0, -10, 2]);

    await tool.clear('ftl');
    await settle();
    expect(companionSpy).toHaveBeenLastCalledWith(api.setSystemMarkers(null));
    expect(tool.markers()).toEqual({});
    expect(harness.overlays.children[0]!.children).toHaveLength(0);

    // Escape cancels armed state cleanly without committing.
    tool.startPin('sensors');
    expect(tool.key({ code: 'Escape' })).toBe(true);
    expect(tool.activeKey).toBeNull();
    expect(tool.key({ code: 'Escape' })).toBe(false);

    tool.dispose();
    expect(harness.overlays.children).toHaveLength(0);
  });
});

describe('Systems workspace System Markers UI', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('shows all 9 canonical system marker rows with Pin Location and Clear buttons', async () => {
    const { systemsWorkspace } = await import('../src/renderer/systems/systems-workspace');
    const doc = loopDoc();
    const { host } = await doc.open(makeShipBytes(), null);
    const harness = makeViewHarness();
    const listeners = new Set<() => void>();
    const session = {
      host: host as DocumentHost,
      onState: (fn: () => void) => (listeners.add(fn), () => void listeners.delete(fn)),
    };
    const jobs = {
      element: new FakeEl('div'),
      now: 'volumes',
      set(job: string) {
        this.now = job;
      },
      onChange: () => () => undefined,
    };
    const layout = { now: { reportWidth: 700 }, change: () => undefined };
    const ctx = {
      session,
      selection: new Selection(),
      status: () => undefined,
      units: () => 'ft' as const,
      keymap: () => [],
      view: harness.view,
      actions: { run: () => undefined },
      row: { put: () => () => undefined },
      jobs: { systems: jobs },
      layout,
    };
    const el = new FakeEl('main');
    systemsWorkspace.mount(el as never, ctx as never);
    await settle();

    // Every single one of the 9 canonical keys must be present and pinnable.
    const rows = el.querySelectorAll('.sys-marker-row');
    expect(rows.map((r) => r.dataset.sysMarker)).toEqual([...SYSTEM_MARKER_KEYS]);

    for (const key of SYSTEM_MARKER_KEYS as readonly SystemMarkerKey[]) {
      const row = el.querySelector(`[data-sys-marker="${key}"]`)!;
      expect(row).not.toBeNull();
      const pinBtn = row.querySelector(`[data-sys-marker-pin="${key}"]`)!;
      const clearBtn = row.querySelector(`[data-sys-marker-clear="${key}"]`)!;
      expect(pinBtn.textContent).toBe('Pin Location');
      expect(clearBtn.hidden).toBe(true);
      expect(row.dataset.markerState).toBe('auto');
    }

    // Arm `shields` (a key with no volume row on this hull) and click the viewport to place it.
    const shieldsPin = el.querySelector('[data-sys-marker-pin="shields"]')!;
    shieldsPin.click();
    expect(shieldsPin.getAttribute('aria-pressed')).toBe('true');
    expect(shieldsPin.textContent).toBe('Cancel Pin');

    const [px, py] = harness.worldToPx(8, -6);
    harness.element.fire('pointerdown', { clientX: px, clientY: py, pointerId: 7 });
    harness.element.fire('pointerup', { clientX: px, clientY: py, pointerId: 7 });
    await settle();

    const shieldsRow = el.querySelector('[data-sys-marker="shields"]')!;
    expect(shieldsRow.dataset.markerState).toBe('custom');
    expect(shieldsRow.querySelector('.sys-marker-status')!.textContent).toBe('[8.0, -6.0, 0.0] ft');
    const shieldsClear = shieldsRow.querySelector('[data-sys-marker-clear="shields"]')!;
    expect(shieldsClear.hidden).toBe(false);

    // Clear returns `shields` to Auto and sends `null` (last marker cleared).
    const spy = vi.spyOn(host, 'companionEdit');
    shieldsClear.click();
    await settle();
    expect(spy).toHaveBeenCalledWith(api.setSystemMarkers(null));
    expect(shieldsRow.dataset.markerState).toBe('auto');
    expect(shieldsClear.hidden).toBe(true);

    systemsWorkspace.unmount();
  });
});
