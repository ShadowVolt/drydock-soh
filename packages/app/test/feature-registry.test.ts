// SPDX-License-Identifier: MIT
import { describe, expect, it, vi } from 'vitest';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { buildModFallbackFaces } from '../src/renderer/mods/mod-geometry';
import type { ModFeatureCatalog } from '../src/shared/mods/protocol';

function sampleCatalog(): ModFeatureCatalog {
  return {
    mods: [
      {
        id: 'displays-core',
        name: 'Core Displays',
        version: '1.1.0',
        signed: true,
        source: 'kit',
        displays: [
          { kind: 'tactical', hologram: false },
          { kind: 'radar', hologram: true },
        ],
        objects: [
          {
            id: 'steam-vent',
            name: 'Steam Vent',
            description: 'Periodic steam jet.',
            category: 'effects',
            icon: 'flame',
            placement: 'surface',
            default_size_ft: [1, 1, 0.25],
            fallback: 'box',
            gizmo: { kind: 'cone', color: 'aaccee', range_param: 'reach', angle_deg: 25 },
            tag: { family: 'custom', prefix: '#osm1-x-displays-core-steam', format: '#osm1-x-displays-core-steam[-r{reach}]' },
            params: [{ id: 'reach', name: 'Reach', type: 'range', min: 1, max: 30, step: 1, default: 8 }],
          },
        ],
        behaviors: [
          {
            id: 'motion',
            name: 'Animated Motion',
            description: 'Moves a part.',
            category: 'motion',
            icon: 'motion',
            gizmo: { kind: 'motion' },
            tag: { family: 'anim', prefix: '#osm1-anim-', format: '#osm1-anim-{motion}' },
            params: [],
          },
        ],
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
              kind: 'eng_panel',
              name: 'Engineering Panel',
              hologram: false,
              background: '000000',
              looks: [
                { id: 0, name: 'Amber', primary: 'ffaa00', accent: 'ffcc66', warn: 'ffaa00', crit: 'ff3333', bg: '000000', text: 'ffffff' },
                { id: 1, name: 'Blue', primary: '4499ff', accent: '88ccff', warn: 'ffaa00', crit: 'ff3333', bg: '000000', text: 'ffffff' },
              ],
              widgets: [],
            },
          ],
        },
      },
    ],
    modelPacks: [
      {
        id: 'reactorpack',
        name: 'Reactor Pack',
        version: '1.0.0',
        signed: true,
        source: 'dev',
        pack: {
          rigs: [
            {
              id: 'warp_core',
              name: 'Warp Core',
              nodes: [{ name: 'base' }],
            },
          ],
        },
        rigSummaries: [
          {
            packId: 'reactorpack',
            rigId: 'warp_core',
            name: 'Warp Core',
            nodeCount: 1,
            triangleCount: 24,
            boundsMin: [-1, -2, 0],
            boundsMax: [1, 2, 6],
            rig: { id: 'warp_core', name: 'Warp Core', nodes: [{ name: 'base' }] },
          },
        ],
      },
    ],
    voicePacks: [],
    klaxonPacks: [],
  };
}

describe('ModFeatureRegistry', () => {
  it('registers declared objects/behaviors and auto-synthesizes displays[], displays.json, and models.json rigs', async () => {
    const loader = vi.fn().mockResolvedValue(sampleCatalog());
    const registry = new ModFeatureRegistry(loader);
    const onChange = vi.fn();
    const unsub = registry.onChange(onChange);

    await registry.refresh();
    expect(loader).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledTimes(1);

    // Display kinds: 2 from code mod + 1 from display pack
    const displays = registry.getDisplayKinds();
    expect(displays).toHaveLength(3);
    expect(displays.map((d) => d.key)).toEqual(['tactical', 'radar', 'lcars:eng_panel']);
    expect(displays[1]!.hologram).toBe(true);
    expect(displays[2]!.packId).toBe('lcars');

    // Model rigs: 1 from model pack
    const rigs = registry.getModelRigs();
    expect(rigs).toHaveLength(1);
    expect(rigs[0]!.rigId).toBe('warp_core');

    // Objects: 1 declared (steam-vent) + 2 synthesized code displays + 1 synthesized display pack + 1 synthesized rig
    const objs = registry.getObjects();
    expect(objs).toHaveLength(5);
    expect(objs.find((o) => o.qualifiedId === 'displays-core:steam-vent')?.synthesized).toBe(false);
    expect(objs.find((o) => o.qualifiedId === 'displays-core:display-tactical')?.synthesized).toBe(true);
    expect(objs.find((o) => o.qualifiedId === 'displays-core:display-radar')?.icon).toBe('hologram');
    expect(objs.find((o) => o.qualifiedId === 'lcars:display-eng_panel')?.tag.prefix).toBe('#osm1-lcars-eng_panel');
    const rigObj = objs.find((o) => o.qualifiedId === 'reactorpack:model-warp_core');
    expect(rigObj?.tag.prefix).toBe('#osm1-model-reactorpack-warp_core');
    expect(rigObj?.default_size_ft).toEqual([2, 4, 6]);
    expect(rigObj?.fallback).toBe('model-bounds');

    // Behaviors: 1 declared (motion) + 2 code displays + 1 display pack + 1 rig
    const behs = registry.getBehaviors();
    expect(behs).toHaveLength(5);
    expect(registry.getById('displays-core:motion')?.name).toBe('Animated Motion');
    expect(registry.getById('reactorpack:warp_core')?.name).toBe('Warp Core');
    expect(registry.getById('lcars:eng_panel')?.name).toBe('Engineering Panel');

    // Custom tag matcher picks up steam-vent
    const matchers = registry.getCustomTagMatchers();
    expect(matchers).toHaveLength(1);
    expect(matchers[0]!.prefix).toBe('#osm1-x-displays-core-steam');

    // Unsubscribe stops further notifications
    unsub();
    await registry.refresh();
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('sorts custom tag matchers longest-prefix-first', () => {
    const registry = new ModFeatureRegistry(undefined, {
      mods: [
        {
          id: 'fx',
          name: 'FX',
          version: '1.0.0',
          signed: true,
          source: 'dev',
          displays: [],
          objects: [],
          behaviors: [
            {
              id: 'a',
              name: 'Short',
              description: 'Short prefix',
              category: 'effects',
              icon: 'flame',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-x-fx-s', format: '#osm1-x-fx-s' },
              params: [],
            },
            {
              id: 'b',
              name: 'Long',
              description: 'Longer prefix',
              category: 'effects',
              icon: 'flame',
              gizmo: { kind: 'pin' },
              tag: { family: 'custom', prefix: '#osm1-x-fx-steam', format: '#osm1-x-fx-steam' },
              params: [],
            },
          ],
        },
      ],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    });

    expect(registry.getCustomTagMatchers().map((m) => m.prefix)).toEqual([
      '#osm1-x-fx-steam',
      '#osm1-x-fx-s',
    ]);
  });
});

describe('buildModFallbackFaces', () => {
  it('builds valid emitting quad faces for panel and hologram and 6-face boxes for fixture, box, and model-bounds', () => {
    const panel = buildModFallbackFaces('panel', { sizeFt: [6, 3, 0.1] });
    expect(panel).toHaveLength(1);
    expect(panel[0]!.type).toBe(2);
    expect(panel[0]!.tris).toHaveLength(2);
    // Glow/selfIllumination bit (0x20) + paint bit (0x08)
    expect(panel[0]!.attr[0]! & 0x20).toBe(0x20);
    expect(panel[0]!.attr[0]! & 0x08).toBe(0x08);
    expect(panel[0]!.tris[0]![0]!.extra[0]).toBe(0x10);

    const holo = buildModFallbackFaces('hologram');
    expect(holo).toHaveLength(1);
    expect(holo[0]!.attr[0]! & 0x20).toBe(0x20);

    const fixture = buildModFallbackFaces('fixture');
    expect(fixture).toHaveLength(6);
    expect(fixture[0]!.attr[0]! & 0x20).toBe(0x20);

    const box = buildModFallbackFaces('box');
    expect(box).toHaveLength(6);
    expect(box[0]!.attr[0]! & 0x20).toBe(0);

    const modelBounds = buildModFallbackFaces('model-bounds', { bounds: [[-1, -2, 0], [3, 4, 5]] });
    expect(modelBounds).toHaveLength(6);
    const xs = modelBounds.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[0])));
    expect(Math.min(...xs)).toBe(-1);
    expect(Math.max(...xs)).toBe(3);
  });
});
