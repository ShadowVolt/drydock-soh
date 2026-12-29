// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { ModFeatureCatalog } from '../src/shared/mods/protocol';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { deriveModOutlinerInfo } from '../src/renderer/outliner/scene-parts';
import { SceneOutliner } from '../src/renderer/outliner/scene-outliner';
import type { ScenePartInfo } from '../src/renderer/outliner/tree';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

function makeRegistry(): ModFeatureRegistry {
  const catalog: ModFeatureCatalog = {
    mods: [
      {
        id: 'tactical',
        name: 'Tactical Pack',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        displays: [{ kind: 'tactical', hologram: false }],
        objects: [],
        behaviors: [],
      },
    ],
    displayPacks: [
      {
        id: 'hud',
        name: 'HUD Pack',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          displays: [
            { kind: 'sensor', name: 'Sensor Hologram', hologram: true, background: '000000', looks: [], widgets: [] },
          ],
        },
      },
    ],
    modelPacks: [
      {
        id: 'warp',
        name: 'Warp Pack',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: { rigs: [{ id: 'core', name: 'Warp Core', nodes: [] }] },
        rigSummaries: [
          {
            packId: 'warp',
            rigId: 'core',
            name: 'Warp Core',
            nodeCount: 2,
            triangleCount: 100,
            boundsMin: [-1, -1, -1],
            boundsMax: [1, 1, 1],
            rig: { id: 'core', name: 'Warp Core', nodes: [] },
          },
        ],
      },
    ],
    voicePacks: [],
    klaxonPacks: [],
  };
  return new ModFeatureRegistry(undefined, catalog);
}

function makePart(id: number, label: string, group: string): ScenePartInfo {
  return {
    id,
    type: api.PART_TYPES.Mesh,
    typeName: 'Mesh',
    label,
    group,
    hidden: false,
    locked: false,
    gameKind: null,
    searchText: `${label} mesh ${group} #${id}`.toLowerCase(),
  };
}

describe('scene-parts mod identity and Outliner Mods filter', () => {
  let dom: ReturnType<typeof installFakeDom>;

  beforeEach(() => {
    dom = installFakeDom();
  });

  afterEach(() => {
    dom.restore();
  });

  it('derives clean friendly names, badges, and icons for mod-tagged parts', () => {
    const reg = makeRegistry();

    const disp = deriveModOutlinerInfo('#osd1-tactical', false, reg);
    expect(disp).toEqual({ defaultName: 'Tactical', badges: [], icon: 'display', hasCustomName: false });

    const holo = deriveModOutlinerInfo('#osm1-hud-sensor', false, reg);
    expect(holo).toEqual({ defaultName: 'Sensor Hologram', badges: [], icon: 'hologram', hasCustomName: false });

    const light = deriveModOutlinerInfo('#osm1-light-22aa44-r30-bon', false, reg);
    expect(light).toEqual({ defaultName: 'Mod Light', badges: [], icon: 'light', hasCustomName: false });

    const rig = deriveModOutlinerInfo('#osm1-model-warp-core', false, reg);
    expect(rig).toEqual({ defaultName: 'Warp Core Rig', badges: [], icon: 'model', hasCustomName: false });

    const stackedCustom = deriveModOutlinerInfo('Bridge #osm1-anim-spin-z-s60 #osm1-light-22aa44-r30-bon', true, reg);
    expect(stackedCustom).toEqual({ defaultName: 'Mod Light', badges: ['Light', 'Motion'], icon: 'light', hasCustomName: true });

    const sysMarker = deriveModOutlinerInfo('#osm1-x-sys-power', false, reg);
    expect(sysMarker).toEqual({ defaultName: 'System Marker (Power)', badges: [], icon: 'mod', hasCustomName: false });

    expect(deriveModOutlinerInfo('Plain Hull', false, reg)).toBeNull();
  });

  it('renders mod icons, subtle badges, and filters to mod parts with the Mods chip', () => {
    const reg = makeRegistry();
    const parts: ScenePartInfo[] = [
      makePart(1, 'Hull #1', ''),
      makePart(2, 'Sensor Hologram', '#osm1-hud-sensor'),
      makePart(3, 'Main Dish', 'Bridge #osm1-anim-spin-z-s60 #osm1-light-22aa44-r30-bon'),
      makePart(4, 'Warp Core Rig', '#osm1-model-warp-core'),
    ];
    const companion = { names: { '3': 'Main Dish' } } as unknown as api.Companion;
    const design = {} as api.Design;

    const outliner = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => parts,
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: async () => [],
      registry: () => reg,
      viewportHeight: 400,
    });

    const root = outliner.element as unknown as FakeEl;
    expect(root.querySelectorAll('.sol-kind-part')).toHaveLength(4);

    // Check dedicated mod icons rendered.
    const row2 = root.querySelector('[data-part-id="2"]')!;
    expect(row2.querySelector('[data-mod-icon="hologram"]')).not.toBeNull();
    const row3 = root.querySelector('[data-part-id="3"]')!;
    expect(row3.querySelector('[data-mod-icon="light"]')).not.toBeNull();
    expect(row3.querySelector('[data-badge="mod"]')!.textContent).toBe('Light · Motion');
    const row4 = root.querySelector('[data-part-id="4"]')!;
    expect(row4.querySelector('[data-mod-icon="model"]')).not.toBeNull();

    // Toggle Mods filter chip on -> plain Hull #1 hidden.
    const chip = root.querySelector('[data-filter="mods"]')!;
    expect(chip.textContent).toBe('Mods');
    chip.click();
    expect(chip.getAttribute('aria-pressed')).toBe('true');
    expect(root.querySelectorAll('.sol-kind-part')).toHaveLength(3);
    expect(root.querySelector('[data-part-id="1"]')).toBeNull();

    // Toggle Mods filter chip off -> all 4 parts visible again.
    chip.click();
    expect(root.querySelectorAll('.sol-kind-part')).toHaveLength(4);

    outliner.dispose();
  });
});
