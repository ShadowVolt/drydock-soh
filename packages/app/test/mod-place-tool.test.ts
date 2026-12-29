// SPDX-License-Identifier: MIT
// Tests for Interior -> Furnish 8th shelf button (`Mods`) and `ModPlaceTool`.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  buildModShelfKinds,
  categoryHeadingForModObject,
  filterModObjects,
  FURNISH_BUTTONS,
  groupModObjectsByCategory,
  MOD_SEARCH_THRESHOLD,
  MOD_SHELF_CATEGORIES,
  setFurnishModRegistry,
  shouldShowModSearch,
} from '../src/renderer/interior/shelf-furnish';
import {
  buildModPlacementGroup,
  computeModPlacementFrame,
  FREE_TURN_STEP_DEG,
  isModPlaceActiveFor,
  isModPlaceToolRequested,
  ModPlaceTool,
  openModPlaceTool,
  WALL_NORMAL_OFFSET_FT,
  WALL_TURN_STEP_DEG,
} from '../src/renderer/interior/mod-place-tool';
import { Shelf } from '../src/renderer/interior/shelf';
import { TOOLS } from '../src/renderer/interior/tools';
import {
  ModFeatureRegistry,
  type RegisteredModObject,
} from '../src/renderer/mods/feature-registry';
import { serializeOsmm } from '../src/renderer/mods/osmm-mesh';
import { MAX_MOD_GROUP_BYTES, parseGroupTags } from '../src/renderer/mods/tag-codec';
import { bareHit, sidesFrom } from '../src/renderer/view/room-surfaces';
import { partRows } from '../src/renderer/view/part-rows';
import type { ModFeatureCatalog, ModObjectDef } from '../src/shared/mods/protocol';
import { hullBox } from './helpers/column-ship';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';
import { settle } from './helpers/loop-host';

vi.mock('../src/renderer/interior/app-settings', () => ({
  appSettings: async () => ({}),
  settingsSoFar: () => null,
  hallwayEnds: () => ({}),
}));

let rooms: () => api.RoomsEntry | null = () => null;
vi.mock('../src/renderer/view/landing', async (real) => ({
  ...(await real<object>()),
  surfaceHit: (_: unknown, ray: THREE.Ray) => bareHit(rooms(), ray),
}));

const BRIDGE = api.makeRoom(
  { starter: 'box', size: [20, 20, 10], frame: api.translation([0, 0, -10]) },
  { name: 'Bridge', surfaces: { floor: 'none', walls: 'none', ceiling: 'none' } },
);

function makeRegisteredObj(
  overrides: Partial<RegisteredModObject> & Pick<ModObjectDef, 'id' | 'name' | 'category' | 'placement' | 'tag'>,
): RegisteredModObject {
  const { id, name, category, placement, tag, ...rest } = overrides;
  return {
    id,
    qualifiedId: `testmod:${id}`,
    name,
    description: `${name} description`,
    category,
    icon: 'display',
    placement,
    fallback: placement === 'floor' ? 'hologram' : placement === 'wall' ? 'panel' : 'box',
    gizmo: { kind: placement === 'floor' ? 'hologram' : placement === 'wall' ? 'panel' : 'box' },
    tag,
    params: [],
    modId: 'testmod',
    modName: 'Test Mod',
    version: '1.0.0',
    signed: true,
    source: 'installed',
    synthesized: false,
    ...rest,
  };
}

function collectText(el: Element): string {
  const own = el.textContent ?? '';
  const children = [...el.children].map((c) => collectText(c)).join(' ');
  return [own, children].filter(Boolean).join(' ');
}

function sampleOsmmBytes(): Uint8Array {
  return serializeOsmm({
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
    normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
    uvs: new Float32Array([0, 0, 1, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
  });
}

let dom: ReturnType<typeof installFakeDom>;
const cleanups: (() => void)[] = [];

beforeEach(() => {
  dom = installFakeDom();
  Object.assign(globalThis.window as unknown as object, new FakeEl('window'), {
    addEventListener: FakeEl.prototype.addEventListener,
    removeEventListener: FakeEl.prototype.removeEventListener,
    fire: FakeEl.prototype.fire,
  });
  setFurnishModRegistry(null);
});

afterEach(() => {
  for (const fn of cleanups.splice(0).reverse()) fn();
  setFurnishModRegistry(null);
  rooms = () => null;
  dom.restore();
});

async function setupRoom() {
  const t = await furnishRig([hullBox(), BRIDGE]);
  cleanups.push(() => t.end());
  rooms = () => t.host.companion.rooms ?? null;
  sidesFrom((key) => api.roomSides(t.host.companion, key));

  let ray = new THREE.Ray(new THREE.Vector3(0, 0, -5), new THREE.Vector3(0, 0, -1));
  Object.assign(t.view.scene, {
    frameBox: () => ({ min: [-20, -43, -14], max: [20, 43, 14] }),
    cursor: [2, 3, -7] as api.Vec3,
  });
  Object.assign(t.view.viewport, {
    ray: () => ray,
    feetPerPixelAt: () => 0.05,
    inFront: () => true,
    project: (p: api.Vec3) => [p[0] * 20, p[1] * 20 + p[2] * 20],
  });

  const selectedCalls: number[][] = [];
  Object.assign(t.ctx.selection, {
    set: (ids: readonly number[]) => {
      t.ctx.selection.ids = [...ids];
      selectedCalls.push([...ids]);
    },
  });

  return {
    ...t,
    selectedCalls,
    parts: () => partRows(t.host.design).map((p) => p.id),
    look: (from: api.Vec3, dir: api.Vec3) => {
      ray = new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...dir));
    },
  };
}

describe('Furnish 8th shelf button: Mods', () => {
  it('registers Mods as the 8th Furnish button with its own icon', () => {
    expect(FURNISH_BUTTONS).toHaveLength(8);
    expect(FURNISH_BUTTONS[7]!.id).toBe('mods');
    expect(FURNISH_BUTTONS[7]!.word).toBe('Mods');
    expect(FURNISH_BUTTONS[7]!.icon).toBe('mods');
  });

  it('groups mod objects by canonical category order and omits empty categories', () => {
    const objs = [
      makeRegisteredObj({ id: 'u1', name: 'Zone Marker', category: 'utility', placement: 'point', tag: { family: 'custom', prefix: '#osm1-x-testmod-zone', format: '#osm1-x-testmod-zone' } }),
      makeRegisteredObj({ id: 'm1', name: 'Warp Core', category: 'models', placement: 'floor', tag: { family: 'model', prefix: '#osm1-model-testmod-core', format: '#osm1-model-testmod-core' } }),
      makeRegisteredObj({ id: 'a1', name: 'Steam Vent', category: 'effects', placement: 'surface', tag: { family: 'custom', prefix: '#osm1-x-testmod-steam', format: '#osm1-x-testmod-steam' } }),
      makeRegisteredObj({ id: 'l1', name: 'Alert Strobe', category: 'lights', placement: 'surface', tag: { family: 'light', prefix: '#osm1-light-', format: '#osm1-light-{color}' } }),
      makeRegisteredObj({ id: 'd1', name: 'Tactical Panel', category: 'displays', placement: 'wall', tag: { family: 'display', prefix: '#osd1-tac', format: '#osd1-tac' } }),
      makeRegisteredObj({ id: 'au1', name: 'Emitter Audio', category: 'audio', placement: 'point', tag: { family: 'custom', prefix: '#osm1-x-testmod-sfx', format: '#osm1-x-testmod-sfx' } }),
      makeRegisteredObj({ id: 'mo1', name: 'Turntable', category: 'motion', placement: 'surface', tag: { family: 'anim', prefix: '#osm1-anim-spin', format: '#osm1-anim-spin' } }),
    ];

    expect(categoryHeadingForModObject(objs[4]!)).toBe('Displays & Holograms');
    expect(categoryHeadingForModObject(objs[3]!)).toBe('Lights');
    expect(categoryHeadingForModObject(objs[1]!)).toBe('3D Models');
    expect(categoryHeadingForModObject(objs[2]!)).toBe('Audio & Effects');
    expect(categoryHeadingForModObject(objs[5]!)).toBe('Audio & Effects');
    expect(categoryHeadingForModObject(objs[6]!)).toBe('Other Mods');
    expect(categoryHeadingForModObject(objs[0]!)).toBe('Other Mods');

    const groups = groupModObjectsByCategory(objs);
    expect(groups.map((g) => g.category)).toEqual([...MOD_SHELF_CATEGORIES]);
    expect(groups.find((g) => g.category === 'Audio & Effects')!.items.map((x) => x.id)).toEqual(['a1', 'au1']);
    expect(groups.find((g) => g.category === 'Other Mods')!.items.map((x) => x.id)).toEqual(['u1', 'mo1']);

    const onlyLights = groupModObjectsByCategory([objs[3]!]);
    expect(onlyLights.map((g) => g.category)).toEqual(['Lights']);
  });

  it('enforces search threshold strictly > 8 items and filters across name, mod, and category', () => {
    expect(MOD_SEARCH_THRESHOLD).toBe(8);
    expect(shouldShowModSearch(0)).toBe(false);
    expect(shouldShowModSearch(8)).toBe(false);
    expect(shouldShowModSearch(9)).toBe(true);

    const objs = Array.from({ length: 10 }, (_, i) =>
      makeRegisteredObj({
        id: `item_${i}`,
        name: i === 4 ? 'Plasma Conduit' : `Mod Item ${i}`,
        category: i === 4 ? 'effects' : 'displays',
        placement: 'wall',
        tag: { family: 'display', prefix: `#osd1-k${i}`, format: `#osd1-k${i}` },
      }),
    );

    expect(filterModObjects(objs, '')).toHaveLength(10);
    expect(filterModObjects(objs, 'plasma').map((x) => x.id)).toEqual(['item_4']);
    expect(filterModObjects(objs, 'audio & effects').map((x) => x.id)).toEqual(['item_4']);
    expect(buildModShelfKinds(objs, { query: 'nonexistent' }).map((k) => k.id)).toEqual(['mods-no-match']);
  });

  it('shows empty state with one-click Mod Manager button calling window.drydockMods.open()', () => {
    const openSpy = vi.fn();
    (globalThis as { drydockMods?: { open?: () => void } }).drydockMods = { open: openSpy };
    cleanups.push(() => {
      delete (globalThis as { drydockMods?: unknown }).drydockMods;
    });

    const kinds = buildModShelfKinds([]);
    expect(kinds).toHaveLength(2);
    expect(kinds[0]!.id).toBe('mods-empty');
    expect(typeof kinds[0]!.can?.({} as never)).toBe('string');
    expect(kinds[1]!.id).toBe('mods-open-manager');
    kinds[1]!.run({} as never);
    expect(openSpy).toHaveBeenCalledTimes(1);
  });

  it('populates Shelf menu headings when mods are registered in ModFeatureRegistry', async () => {
    const reg = new ModFeatureRegistry(undefined, {
      mods: [
        {
          id: 'fxmod',
          name: 'FX Mod',
          version: '1.0.0',
          signed: true,
          source: 'installed',
          displays: [{ kind: 'tac', hologram: false }],
          objects: [
            {
              id: 'vent',
              name: 'Steam Vent',
              description: 'Emits steam',
              category: 'effects',
              icon: 'flame',
              placement: 'surface',
              fallback: 'fixture',
              gizmo: { kind: 'cone', angle_deg: 25 },
              tag: { family: 'custom', prefix: '#osm1-x-fxmod-steam', format: '#osm1-x-fxmod-steam' },
              params: [],
            },
          ],
          behaviors: [],
        },
      ],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    });
    setFurnishModRegistry(reg);

    const view = new FakeEl('div');
    const place = new FakeEl('div');
    dom.body.append(view, place);
    const none = () => () => undefined;
    const d = {
      state: { tool: null, toolWith: {}, openTool: () => undefined },
      host: () => ({ design: null, companion: api.EMPTY_COMPANION }),
      ctx: {
        jobs: { interior: { now: 'furnish', onChange: none } },
        view: { element: view, mode: 'object', edit: { on: false, onChange: none, toggle: () => undefined } },
        keyTip: none,
        keymap: () => [],
        selection: { ids: [] },
        actions: { available: () => true, run: () => undefined },
      },
    } as never;
    const shelf = new Shelf(d, place as never);
    cleanups.push(() => shelf.dispose());

    const modsBtn = place.querySelector('[data-tool="mods"]')!;
    (globalThis.window as unknown as FakeEl).fire('pointerdown', { target: modsBtn });
    modsBtn.click();
    await settle();

    const menu = view.querySelector('.floating-menu')!;
    expect(menu).not.toBeNull();
    const headings = menu.querySelectorAll('.fm-note').map((n) => n.textContent);
    expect(headings).toEqual(['Displays & Holograms', 'Audio & Effects']);
    expect(menu.querySelectorAll('button').map((b) => b.dataset.id)).toEqual(['fxmod:display-tac', 'fxmod:vent']);
  });
});

describe('ModPlaceTool placement transforms & group tags', () => {
  it('computes wall transform flush with +0.01 ft normal offset and right-handed basis', () => {
    const f0 = computeModPlacementFrame(
      'wall',
      { at: [10, 2, -5], normal: [-1, 0, 0], up: [0, 0, 1] },
      0,
    );
    expect(f0.origin[0]).toBeCloseTo(10 - WALL_NORMAL_OFFSET_FT, 5);
    expect(f0.origin[1]).toBeCloseTo(2, 5);
    expect(f0.origin[2]).toBeCloseTo(-5, 5);
    expect(f0.zAxis).toEqual([-1, 0, 0]);
    expect(f0.yAxis[2]).toBeCloseTo(1, 5);
    // cross(x, y) == z (right-handed)
    const cx = f0.xAxis[1] * f0.yAxis[2] - f0.xAxis[2] * f0.yAxis[1];
    const cy = f0.xAxis[2] * f0.yAxis[0] - f0.xAxis[0] * f0.yAxis[2];
    const cz = f0.xAxis[0] * f0.yAxis[1] - f0.xAxis[1] * f0.yAxis[0];
    expect(cx).toBeCloseTo(f0.zAxis[0], 5);
    expect(cy).toBeCloseTo(f0.zAxis[1], 5);
    expect(cz).toBeCloseTo(f0.zAxis[2], 5);

    const f90 = computeModPlacementFrame(
      'wall',
      { at: [10, 2, -5], normal: [-1, 0, 0], up: [0, 0, 1] },
      90,
    );
    expect(Math.abs(f90.yAxis[1])).toBeCloseTo(1, 5);
    expect(f90.yAxis[2]).toBeCloseTo(0, 5);
  });

  it('computes floor transform strictly level with +Z regardless of sloped hit normal', () => {
    const f = computeModPlacementFrame(
      'floor',
      { at: [1, 2, -10], normal: [0.3, 0.2, 0.9], up: [0.3, 0.2, 0.9] },
      15,
    );
    expect(f.zAxis).toEqual([0, 0, 1]);
    expect(f.normal).toEqual([0, 0, 1]);
    expect(f.yAxis[2]).toBeCloseTo(0, 5);
    expect(f.xAxis[2]).toBeCloseTo(0, 5);
    expect(f.origin).toEqual([1, 2, -10]);
  });

  it('computes surface transform aligned to arbitrary normal and rotates around it', () => {
    const normal: api.Vec3 = [0, 0.6, 0.8];
    const f = computeModPlacementFrame('surface', { at: [0, 5, -3], normal, up: [0, 0, 1] }, 15);
    expect(f.zAxis[0]).toBeCloseTo(0, 5);
    expect(f.zAxis[1]).toBeCloseTo(0.6, 5);
    expect(f.zAxis[2]).toBeCloseTo(0.8, 5);
    expect(f.origin).toEqual([0, 5, -3]);
    // xAxis, yAxis, zAxis mutually perpendicular
    expect(f.xAxis[0] * f.zAxis[0] + f.xAxis[1] * f.zAxis[1] + f.xAxis[2] * f.zAxis[2]).toBeCloseTo(0, 5);
    expect(f.yAxis[0] * f.zAxis[0] + f.yAxis[1] * f.zAxis[1] + f.yAxis[2] * f.zAxis[2]).toBeCloseTo(0, 5);
  });

  it('computes point transform on height plane with optional offset', () => {
    const f = computeModPlacementFrame('point', { at: [4, -2, -8], normal: [0, 0, 1], up: [0, 0, 1] }, 30, { heightOffsetFt: 2.5 });
    expect(f.origin).toEqual([4, -2, -5.5]);
    expect(f.zAxis).toEqual([0, 0, 1]);
  });

  it('preserves room prefix (incl. UTF-8 Brücke) and enforces 127-byte UTF-8 budget', () => {
    const disp = makeRegisteredObj({
      id: 'display-tac',
      name: 'Tactical Panel',
      category: 'displays',
      placement: 'wall',
      tag: { family: 'display', prefix: '#osd1-tac', format: '#osd1-tac[-{look}][{high}][-z{scale}][{up}]' },
      params: [
        { id: 'look', name: 'Look', type: 'number', min: 0, max: 9, step: 1, default: 0 },
        { id: 'high', name: 'High', type: 'toggle', default: false, on_token: 'h' },
        { id: 'scale', name: 'Scale', type: 'range', min: 10, max: 500, step: 5, default: 100 },
        { id: 'up', name: 'Up', type: 'toggle', default: true, on_token: '-up' },
      ],
    });

    const okRes = buildModPlacementGroup(disp, 'Brücke #osm1-anim-spin-z', { look: 0, high: false, scale: 100, up: true });
    expect(okRes.ok).toBe(true);
    if (okRes.ok) {
      expect(okRes.group).toBe('Brücke #osd1-tac-up');
      expect(parseGroupTags(okRes.group).room).toBe('Brücke');
      expect(parseGroupTags(okRes.group).display?.up).toBe(true);
    }

    const hugeRoom = 'ü'.repeat(60); // 120 UTF-8 bytes
    const overRes = buildModPlacementGroup(disp, hugeRoom, { look: 0, high: false, scale: 100, up: true });
    expect(overRes.ok).toBe(false);
    if (!overRes.ok) {
      expect(overRes.byteLength).toBeGreaterThan(MAX_MOD_GROUP_BYTES);
    }
  });
});

describe('ModPlaceTool interactive lifecycle & single-undo commit', () => {
  it('commits wall display + room assignment as single undo step, selects placed part, stays active, and rotates 90 deg', async () => {
    const t = await setupRoom();
    const dispObj = makeRegisteredObj({
      id: 'display-tac',
      name: 'Tactical Panel',
      category: 'displays',
      placement: 'wall',
      fallback: 'panel',
      gizmo: { kind: 'panel' },
      tag: { family: 'display', prefix: '#osd1-tac', format: '#osd1-tac[-{look}][{high}][-z{scale}][{up}]' },
      default_size_ft: [4, 2.5, 0.1],
      params: [
        { id: 'look', name: 'Look', type: 'number', min: 0, max: 9, step: 1, default: 0 },
        { id: 'high', name: 'High', type: 'toggle', default: false, on_token: 'h' },
        { id: 'scale', name: 'Scale', type: 'range', min: 10, max: 500, step: 5, default: 100 },
        { id: 'up', name: 'Up', type: 'toggle', default: false, on_token: '-up' },
      ],
    });

    openModPlaceTool(t.d, dispObj);
    expect(isModPlaceToolRequested(t.d)).toBe(true);
    const tool = TOOLS.thing(t.d) as ModPlaceTool;
    cleanups.push(() => tool.dispose());
    expect(isModPlaceActiveFor(t.d, dispObj.qualifiedId)).toBe(true);

    const beforeParts = t.parts();
    const beforeUndo = t.host.undoLabel;

    // R rotates by 90 deg on wall placement.
    expect(tool.key({ code: 'KeyR', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false } as KeyboardEvent)).toBe(true);
    expect(WALL_TURN_STEP_DEG).toBe(90);

    // Aim at the +X wall of Bridge (x = 10) from inside.
    t.look([0, 0, -5], [1, 0, 0]);
    tool.hover([10, 10]);
    expect(tool.click([10, 10])).toBe(true);
    await t.wait(10);

    const added = t.parts().filter((id) => !beforeParts.includes(id));
    expect(added).toHaveLength(1);
    const placedPart = t.host.design.parts.find((p) => p.id === added[0]!)!;
    expect(api.partTypeName(placedPart.type)).toBe('Mesh');
    expect(placedPart.header.group).toContain('Bridge');
    expect(placedPart.header.group).toContain('#osd1-tac');
    expect(t.selectedCalls.at(-1)).toEqual(added);
    expect(t.host.undoLabel).toBe('Place Tactical Panel');
    // Stays active for multi-placement.
    expect(t.state.tool).toBe('thing');
    expect(isModPlaceActiveFor(t.d, dispObj.qualifiedId)).toBe(true);

    // Single undo removes the placed part completely.
    await t.host.undo();
    await t.wait(6);
    expect(t.parts()).toEqual(beforeParts);
    expect(t.host.undoLabel).toBe(beforeUndo);
  });

  it('builds OSMM v1 rig mesh ghost when model pack is present and rotates 15 deg on surface placement', async () => {
    const t = await setupRoom();
    const catalog: ModFeatureCatalog = {
      mods: [],
      displayPacks: [],
      modelPacks: [
        {
          id: 'corepack',
          name: 'Core Pack',
          version: '1.0.0',
          signed: true,
          source: 'installed',
          pack: {
            rigs: [
              {
                id: 'beacon',
                name: 'Beacon Rig',
                nodes: [{ name: 'root', mesh: 'beacon.osmm' }],
              },
            ],
          },
          rigSummaries: [
            {
              packId: 'corepack',
              rigId: 'beacon',
              name: 'Beacon Rig',
              nodeCount: 1,
              triangleCount: 1,
              boundsMin: [0, 0, 0],
              boundsMax: [1, 1, 0.5],
              rig: {
                id: 'beacon',
                name: 'Beacon Rig',
                nodes: [{ name: 'root', mesh: 'beacon.osmm' }],
              },
            },
          ],
          meshes: { 'beacon.osmm': sampleOsmmBytes() },
        },
      ],
      voicePacks: [],
      klaxonPacks: [],
    };
    const reg = new ModFeatureRegistry(undefined, catalog);
    const rigObj = {
      ...reg.getObjects()[0]!,
      placement: 'surface' as const,
    };

    openModPlaceTool(t.d, rigObj, reg);
    const tool = TOOLS.thing(t.d) as ModPlaceTool;
    cleanups.push(() => tool.dispose());

    const ghostGroup = t.d.overlay.children.find((c) => c.name === `mod-place-ghost-${rigObj.id}`) as THREE.Group;
    expect(ghostGroup).toBeDefined();
    let meshCount = 0;
    ghostGroup.traverse((child) => {
      if ((child as THREE.Mesh).isMesh) meshCount++;
    });
    expect(meshCount).toBe(1);

    expect(FREE_TURN_STEP_DEG).toBe(15);
    expect(tool.key({ code: 'KeyR', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false } as KeyboardEvent)).toBe(true);
    // Panel includes Size input and Turn degree hint with 15°.
    const panelText = collectText(tool.panel);
    expect(panelText).toContain('Size');
    expect(panelText).toContain('15°');
  });

  it('floor hologram shows -up rising-plate toggle and commits #osm1-* display tag with -up', async () => {
    const t = await setupRoom();
    const holoObj = makeRegisteredObj({
      id: 'display-holo',
      name: 'Sector Holo',
      category: 'displays',
      placement: 'floor',
      fallback: 'hologram',
      gizmo: { kind: 'hologram' },
      tag: { family: 'display', prefix: '#osd1-holo', format: '#osd1-holo[-{look}][{high}][-z{scale}][{up}]' },
      params: [
        { id: 'look', name: 'Look', type: 'number', min: 0, max: 9, step: 1, default: 0 },
        { id: 'high', name: 'High', type: 'toggle', default: false, on_token: 'h' },
        { id: 'scale', name: 'Scale', type: 'range', min: 10, max: 500, step: 5, default: 100 },
        { id: 'up', name: 'Up', type: 'toggle', default: true, on_token: '-up' },
      ],
    });

    openModPlaceTool(t.d, holoObj);
    const tool = TOOLS.thing(t.d) as ModPlaceTool;
    cleanups.push(() => tool.dispose());

    expect(collectText(tool.panel)).toContain('Rise Up (-up)');
    const beforeParts = t.parts();
    t.look([0, 0, -5], [0, 0, -1]);
    tool.click([5, 5]);
    await t.wait(10);

    const added = t.parts().filter((id) => !beforeParts.includes(id));
    expect(added).toHaveLength(1);
    const part = t.host.design.parts.find((p) => p.id === added[0]!)!;
    expect(part.header.group).toContain('#osd1-holo-up');
  });

  it('point object places on fallback cursor when ray misses surfaces', async () => {
    const t = await setupRoom();
    const ptObj = makeRegisteredObj({
      id: 'marker',
      name: 'Nav Marker',
      category: 'utility',
      placement: 'point',
      fallback: 'box',
      gizmo: { kind: 'pin' },
      tag: { family: 'custom', prefix: '#osm1-x-testmod-nav', format: '#osm1-x-testmod-nav' },
    });

    openModPlaceTool(t.d, ptObj);
    const tool = TOOLS.thing(t.d) as ModPlaceTool;
    cleanups.push(() => tool.dispose());

    const beforeParts = t.parts();
    // Point straight up outside room hits nothing -> falls back to 3D cursor [2, 3, -7].
    t.look([0, 0, 200], [0, 0, 1]);
    tool.click([0, 0]);
    await t.wait(10);

    const added = t.parts().filter((id) => !beforeParts.includes(id));
    expect(added).toHaveLength(1);
    const part = t.host.design.parts.find((p) => p.id === added[0]!)!;
    expect(part.header.group).toContain('#osm1-x-testmod-nav');
  });
});
