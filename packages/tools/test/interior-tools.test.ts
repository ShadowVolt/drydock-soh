// SPDX-License-Identifier: MIT
// The interior tools: explain_route, station_sets, crew_spots, and the companion edits (set_station_set, save_probe, delete_probe, drop_stale_entries), each one undo step.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { liftStops, PART_TYPES, readCompanion } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { interiorTools } from '../src/tools/interior';
import type { ToolDef } from '../src/tool';
import { textInside } from './helpers/inside';

const here = dirname(fileURLToPath(import.meta.url));
const resources = resolve(here, '../../../resources');

let base: string;
let root: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-interior-'));
  root = join(base, 'project');
  mkdirSync(root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const find = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(name).handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** Two rooms, one above the other, with a helm in the lower one: and one station set. */
async function twoRooms(): Promise<{ s: Session; lower: number; helm: number }> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Stack' });
  await call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[0, 0, 0], [20, 16, 10]] }, { name: 'Lower' }] }] });
  await call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[0, 0, 12], [20, 16, 22]] }, { name: 'Upper' }] }] });
  await call(s, 'add_part_of_type', { type: 'StationHelm', geom: { at: [10, 14, 2.4], facing: [0, 1, 0] } });
  const parts = s.requireDoc('t').design.parts;
  const voids = parts.filter((p) => p.type === PART_TYPES.RoomVoid).map((p) => p.id);
  const helm = parts.find((p) => p.type === PART_TYPES.StationHelm)!.id;
  return { s, lower: voids[0]!, helm };
}

describe('the interior tools', () => {
  it('are in the tool list, each with an object schema', () => {
    expect(interiorTools.map((t) => t.name).sort()).toEqual([
      'bake_room_light', 'clear_baked_light', 'list_crew_spots', 'delete_route', 'fix_dim_room', 'delete_broken_records', 'check_crew_route', 'list_routes', 'save_route', 'set_station_set', 'list_station_sets',
    ].sort());
    for (const t of interiorTools) {
      expect(tools.map((x) => x.name)).toContain(t.name);
      expect(t.inputSchema.type).toBe('object');
    }
  });

  it('a companion edit that changes nothing adds no undo step', async () => {
    const { s, lower } = await twoRooms();
    await call(s, 'name_part', { id: lower, name: 'Cargo hold' });
    const label = s.doc!.undoLabel;
    const r = await call(s, 'name_part', { id: lower, name: 'Cargo hold' });
    expect(r.text).toMatch(/nothing changed/);
    expect(s.doc!.undoLabel).toBe(label);
  });

  it('set_station_set, save_route, delete_route and delete_broken_records each make one undo step', async () => {
    const { s, lower, helm } = await twoRooms();
    await call(s, 'add_part_of_type', { type: 'ConsoleHelm', geom: { at: [5, 14, 2.4], facing: [0, 1, 0] } });
    const console = s.requireDoc('t').design.parts.find((p) => p.type === PART_TYPES.ConsoleHelm)!.id;
    await call(s, 'set_station_set', { station: helm, add: [lower] });
    expect(s.doc!.companion.stationSets[String(helm)]).toMatchObject({ add: [lower], remove: [] });
    await call(s, 'save_route', { name: 'up', from: { part: helm }, to: { at: [10, 8, 13] } });
    expect(s.doc!.companion.probes.map((p) => p.name)).toEqual(['up']);
    await call(s, 'delete_route', { name: 'up' });
    expect(s.doc!.companion.probes).toEqual([]);
    // An override that names another station can't be made: drop_stale_entries removes it as one step.
    await call(s, 'set_station_set', { station: helm, add: [console] });
    await call(s, 'delete_broken_records');
    expect(s.doc!.companion.stationSets).toEqual({});
    await call(s, 'undo');
    expect(s.doc!.companion.stationSets[String(helm)]).toMatchObject({ add: [console] });
    for (let i = 0; i < 4; i++) await call(s, 'undo');
    expect(s.doc!.companion.stationSets).toEqual({});
  });

  it('delete_broken_records removes a station-set override that adds another station', async () => {
    const { s, helm } = await twoRooms();
    await call(s, 'add_part_of_type', { type: 'ConsoleHelm', geom: { at: [5, 14, 2.4], facing: [0, 1, 0] } });
    const console = s.requireDoc('t').design.parts.find((p) => p.type === PART_TYPES.ConsoleHelm)!.id;
    await call(s, 'set_station_set', { station: helm, add: [console] });
    expect((await call(s, 'list_station_sets')).text).toMatch(/until delete_broken_records/);
    await call(s, 'delete_broken_records');
    expect(s.doc!.companion.stationSets).toEqual({});
    expect((await call(s, 'list_station_sets')).text).not.toMatch(/delete_broken_records/);
  });

  it('list_station_sets and list_crew_spots read the open design', async () => {
    const { s, helm } = await twoRooms();
    expect((await call(s, 'list_station_sets')).text).toMatch(new RegExp(`station ${helm}\\b`));
    const spots = (await call(s, 'list_crew_spots', { part: helm })).text;
    expect(spots).toMatch(new RegExp(`part ${helm}.*operator`));
  });

  it('list_station_sets and list_crew_spots list 20 an answer, with the offset of the next', async () => {
    const { s, helm } = await twoRooms();
    const more = Array.from({ length: 24 }, (_, i) => ({ op: 'addPartOfType', args: ['StationHelm', { at: [2 + (i % 8) * 2, 2 + Math.floor(i / 8) * 4, 14.4], facing: [0, 1, 0] }] }));
    await call(s, 'apply_edits', { edits: more });
    for (const name of ['list_station_sets', 'list_crew_spots']) {
      const first = (await call(s, name)).text;
      expect(first, name).toMatch(/^25 .*, 1 to 20 \(offset 20 gives the next\):/);
      expect(first.split('\n').filter((l) => l.startsWith('- ')), name).toHaveLength(20);
      expect((await call(s, name, { offset: 20 })).text.split('\n').filter((l) => l.startsWith('- ')), name).toHaveLength(5);
    }
    expect((await call(s, 'list_station_sets', { station: helm })).text).toMatch(/^1 station set:/);
  });

  it('check_crew_route takes points and part ids, and refuses a part with no crew spot', async () => {
    const { s, lower, helm } = await twoRooms();
    const r = await call(s, 'check_crew_route', { from: { part: helm }, to: { at: [10, 8, 13] } });
    expect(r.text).toMatch(/route/i);
    expect(await refusal(call(s, 'check_crew_route', { from: { part: lower }, to: { at: [1, 1, 1] } }))).toMatch(new RegExp(`part ${lower}`));
  });

  const lancer = join(resources, 'Lancer.SoH');
  it.skipIf(!existsSync(lancer))('check_crew_route on Lancer names the dropped Flight Deck stop', async () => {
    const s = new Session(rootedFiles(resources));
    await call(s, 'open_design', { path: lancer });
    // What the core says first: lift 631 drops its "Flight Deck" stop, since that door's path is tied to the lift.
    const dropped = liftStops(s.doc!.design).filter((x) => !x.linked);
    expect(dropped).toEqual([{ liftId: 631, stop: 'Flight Deck', linked: false, reason: 'no-open-path-into-lift' }]);
    // The bridge's command console (211) to a passenger berth on the lower deck (803), as the core's own test walks it.
    const r = await call(s, 'check_crew_route', { from: { part: 211 }, to: { part: 803 } });
    expect(r.text).toMatch(/can't get there|cannot get there|fails/i);
    expect(r.text).toMatch(/Lift 631 stop "Flight Deck" is dropped by the game/);
  }, 60_000);

  it('list_routes shows the saved probes after a reopen, and check_crew_route walks one by its name', async () => {
    const { s, helm } = await twoRooms();
    expect((await call(s, 'list_routes')).text).toMatch(/no saved routes/i);
    await call(s, 'save_route', { name: 'up', from: { part: helm }, to: { at: [10, 8, 13] }, state: { doors: 'closed' } });
    const file = join(root, 'Stack.SoH');
    await call(s, 'save_design', { path: file });
    const t = new Session(rootedFiles(root));
    await call(t, 'open_design', { path: file });
    const listed = (await call(t, 'list_routes')).text;
    expect(listed).toMatch(/up/);
    expect(listed).toContain(`part ${helm}`);
    expect(listed).toMatch(/doors closed/);
    const byName = await call(t, 'check_crew_route', { probe: 'up' });
    const byEnds = await call(t, 'check_crew_route', { from: { part: helm }, to: { at: [10, 8, 13] }, state: { doors: 'closed' } });
    expect(byName.text).toBe(byEnds.text);
    expect(await refusal(call(t, 'check_crew_route', { probe: 'nope' }))).toMatch(/no saved route "nope".*up/);
    expect(await refusal(call(t, 'check_crew_route', { probe: 'up', from: { part: helm } }))).toMatch(/probe|from/);
    expect(await refusal(call(t, 'check_crew_route', {}))).toMatch(/from and to|probe/);
  });
});
