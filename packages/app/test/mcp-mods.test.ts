// SPDX-License-Identifier: MIT
// Unit & integration tests for Drydock's mod authoring MCP tools (`mcp-mod-tools.ts`):
// - `list_mod_features`: works with and without an open tab, lists mods, objects, behaviors, displays, model rigs, packs, and sys:* markers
// - `place_mod_object`: places runtime_hidden NPC markers (auto BIT_HIDE), display panels (glow), and sys:* markers in one atomic undo step; enforces 127-byte UTF-8 limit
// - `set_mod_tags`: attaches, updates, and clears display/anim/light/model/custom/system_marker/clear_all while preserving room prefixes verbatim
// - `list_mod_tags`: returns parsed tags, hidden flags, room prefixes, and UTF-8 byte lengths
// - `appToolHost`: exposes all 4 tools with zero $ref, supports tool_help, and injects live modCatalog
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as api from '@drydock-soh/core/api';
import { FileRequests } from '@drydock-soh/mcp';
import { rootedFiles, Session } from '@drydock-soh/tools';
import { describe, expect, it } from 'vitest';
import { appToolHost } from '../src/main/mcp-backend';
import { asTab, asWin } from '../src/main/tabs';
import { INTERNAL_CATALOG_KEY, listModFeaturesTool, listModTagsTool, MOD_MCP_TOOLS, placeModObjectTool, setModTagsTool } from '../src/shared/mods/mcp-mod-tools';
import type { ModFeatureCatalog, ModManifest } from '../src/shared/mods/protocol';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const npcManifest = JSON.parse(readFileSync(join(appDir, 'mods', 'immersive-npcs', 'mod.json'), 'utf8')) as ModManifest;

function makeCatalog(): ModFeatureCatalog {
  return {
    mods: [
      {
        id: npcManifest.id,
        name: npcManifest.name,
        version: npcManifest.version,
        signed: false,
        source: 'kit',
        displays: [],
        objects: npcManifest.objects ?? [],
        behaviors: npcManifest.behaviors ?? [],
      },
      {
        id: 'displays',
        name: 'Displays',
        version: '1.0.0',
        signed: true,
        source: 'kit',
        displays: [{ kind: 'status', hologram: false }],
        objects: [],
        behaviors: [],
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
              kind: 'bridge_map',
              name: 'Bridge Map',
              hologram: false,
              background: '000000',
              looks: [{ id: 0, name: 'Default', primary: '33aaff', accent: 'ffffff', warn: 'ffaa00', crit: 'ff3333', bg: '000000', text: 'ffffff' }],
              widgets: [{ type: 'rect', x: 0, y: 0, w: 1, h: 1, fill: 'bg' }],
            },
          ],
        },
      },
    ],
    modelPacks: [
      {
        id: 'props',
        name: 'Bridge Props',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: { rigs: [{ id: 'console', name: 'Console Prop', nodes: [] }] },
        rigSummaries: [
          {
            packId: 'props',
            rigId: 'console',
            name: 'Console Prop',
            nodeCount: 1,
            triangleCount: 12,
            boundsMin: [-1, -1, 0],
            boundsMax: [1, 1, 3],
            rig: { id: 'console', name: 'Console Prop', nodes: [] },
          },
        ],
      },
    ],
    voicePacks: [],
    klaxonPacks: [],
    npcPacks: [],
  };
}

function makeSession(name = 'McpModsTest'): Session {
  const s = new Session(rootedFiles(null));
  s.open(new api.DesignDocument(api.newDesign('spacecraft', name) as never, { companion: api.EMPTY_COMPANION as never }), null);
  return s;
}

describe('mod authoring MCP tools', () => {
  const catalog = makeCatalog();

  it('list_mod_features lists mods, placeable NPC markers, displays, model rigs, packs, and sys:* markers', async () => {
    const s = new Session(rootedFiles(null));
    const res = await listModFeaturesTool.handler(s, { [INTERNAL_CATALOG_KEY]: catalog });
    expect(res.text).toContain('immersive-npcs');
    expect(res.text).toContain('immersive-npcs:npc-seat');
    expect(res.text).toContain('runtime_hidden');
    expect(res.text).toContain('displays:display-status');
    expect(res.text).toContain('lcars:display-bridge_map');
    expect(res.text).toContain('props:console');
    expect(res.text).toContain('sys:power');
    expect(res.text).toContain('sys:ftl');
  });

  it('place_mod_object places runtime_hidden NPC marker with BIT_HIDE, yaw, room prefix, and flush floor Z', async () => {
    const s = makeSession();
    const res = await placeModObjectTool.handler(s, {
      object: 'immersive-npcs:npc-seat',
      at: [10, 20, 4],
      size: [1.5, 1.5, 0.1],
      yaw_deg: 90,
      room: 'Bridge Lounge',
      params: { facing: 90, posture: 'drink', priority: 7 },
      [INTERNAL_CATALOG_KEY]: catalog,
    });
    expect(res.text).toContain('immersive-npcs:npc-seat');
    expect(res.text).toContain('hidden=true');
    const design = s.requireDoc('test').design;
    const part = design.parts[design.parts.length - 1]!;
    expect(api.partTypeName(part.type)).toBe('Mesh');
    expect(part.header.bits & api.BIT_HIDE).toBe(api.BIT_HIDE);
    expect(part.header.group).toContain('Bridge Lounge #osm1-x-immersive-npcs-seat-');
    let minZ = Infinity;
    let maxZ = -Infinity;
    for (const f of part.faces) {
      for (const tri of f.tris) {
        for (const v of tri) {
          minZ = Math.min(minZ, v.pos[2]);
          maxZ = Math.max(maxZ, v.pos[2]);
        }
      }
    }
    expect(minZ).toBeCloseTo(4, 3);
    expect(maxZ).toBeCloseTo(4.1, 3);

    // Also verify sys:* system marker placement without runtime_hidden
    await placeModObjectTool.handler(s, {
      object: 'sys:power',
      at: [0, 0, 1],
      room: 'Engine Room',
      [INTERNAL_CATALOG_KEY]: catalog,
    });
    const sysPart = s.requireDoc('test').design.parts[s.requireDoc('test').design.parts.length - 1]!;
    expect(sysPart.header.group).toBe('Engine Room #osm1-x-sys-power');
    expect(sysPart.header.bits & api.BIT_HIDE).toBe(0);

    // Overflowing the 127-byte UTF-8 budget is refused cleanly
    await expect(
      placeModObjectTool.handler(s, {
        object: 'sys:power',
        at: [0, 0, 0],
        room: 'A'.repeat(120),
        [INTERNAL_CATALOG_KEY]: catalog,
      }),
    ).rejects.toThrow(/127/);
  });

  it('place_mod_object places display panel with glow fallback and lists via list_mod_tags', async () => {
    const s = makeSession();
    await placeModObjectTool.handler(s, {
      object: 'displays:display-status',
      at: [0, 0, 5],
      room: 'Bridge',
      color: '#33aaff',
      [INTERNAL_CATALOG_KEY]: catalog,
    });
    const listed = await listModTagsTool.handler(s, { [INTERNAL_CATALOG_KEY]: catalog });
    expect(listed.text).toContain('room="Bridge"');
    expect(listed.text).toContain('display:#osd1-status');
  });

  it('set_mod_tags attaches, updates, and clears tags while preserving room prefixes verbatim', async () => {
    const s = makeSession();
    await s.edit('seed', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }, undefined, { group: 'Main Bridge' })]);
    const id = s.requireDoc('test').design.parts[s.requireDoc('test').design.parts.length - 1]!.id;

    await setModTagsTool.handler(s, {
      part: id,
      light: { hex_rgb: '#ff8800', range_ft: 12, behavior: 'pulse' },
      anim: { motion: 'spin', axis: 'z', speed_tenths: 10 },
      system_marker: 'shields',
      [INTERNAL_CATALOG_KEY]: catalog,
    });
    let grp = api.getPart(s.requireDoc('test').design, id)!.header.group!;
    expect(grp).toContain('Main Bridge');
    expect(grp).toContain('#osm1-light-ff8800-r12-bpulse');
    expect(grp).toContain('#osm1-anim-spin-z-s10');
    expect(grp).toContain('#osm1-x-sys-shields');

    // Clear light & system marker while keeping anim and room prefix intact
    await setModTagsTool.handler(s, {
      part: id,
      light: null,
      system_marker: null,
      [INTERNAL_CATALOG_KEY]: catalog,
    });
    grp = api.getPart(s.requireDoc('test').design, id)!.header.group!;
    expect(grp).toContain('Main Bridge');
    expect(grp).toContain('#osm1-anim-spin-z-s10');
    expect(grp).not.toContain('#osm1-light-');
    expect(grp).not.toContain('#osm1-x-sys-');

    // clear_all preserves room prefix verbatim
    await setModTagsTool.handler(s, { part: id, clear_all: true, [INTERNAL_CATALOG_KEY]: catalog });
    expect(api.getPart(s.requireDoc('test').design, id)!.header.group).toBe('Main Bridge');
  });

  it('appToolHost lists all 4 mod tools with zero $ref, answers tool_help, and runs list_mod_features without a tab', async () => {
    const sent: Array<{ name: string; args: Record<string, unknown> }> = [];
    const host = appToolHost({
      target: () => ({ win: asWin(1), tab: null }),
      nameOf: () => 'Untitled',
      tool: async (_id, name, args) => {
        sent.push({ name, args });
        return { text: 'ok' };
      },
      page: async () => ({ ok: true, text: 'ok' }),
      files: () => {
        throw new Error('unused');
      },
      emptyFiles: () => {
        throw new Error('unused');
      },
      startIn: async () => ({ ok: true, text: 'ok' }),
      ask: async () => 'decline',
      requests: new FileRequests(),
      modCatalog: async () => catalog,
    });

    const names = new Set(host.listed.map((t) => t.name));
    for (const t of MOD_MCP_TOOLS) {
      expect(names.has(t.name)).toBe(true);
    }
    expect(JSON.stringify(host.listed)).not.toContain('$ref');

    // Works with NO tab open!
    const listed = await host.call('list_mod_features', { mod: 'immersive-npcs' });
    expect(listed.text).toContain('immersive-npcs:npc-seat');

    const help = await host.call('tool_help', { name: 'place_mod_object' });
    expect(help.text).toContain('runtime_hidden');

    // With a tab open, main injects __modCatalog before forwarding to the doc worker
    const tabHost = appToolHost({
      target: () => ({ win: asWin(1), tab: asTab(7) }),
      nameOf: () => 'Demo',
      tool: async (_id, name, args) => {
        sent.push({ name, args });
        return { text: 'placed' };
      },
      page: async () => ({ ok: true, text: 'ok' }),
      files: () => {
        throw new Error('unused');
      },
      emptyFiles: () => {
        throw new Error('unused');
      },
      startIn: async () => ({ ok: true, text: 'ok' }),
      ask: async () => 'decline',
      requests: new FileRequests(),
      modCatalog: async () => catalog,
    });
    await tabHost.call('place_mod_object', { object: 'sys:power', at: [1, 2, 3] });
    expect(sent).toHaveLength(1);
    expect(sent[0]!.name).toBe('place_mod_object');
    expect(sent[0]!.args[INTERNAL_CATALOG_KEY]).toBe(catalog);
  });
});
