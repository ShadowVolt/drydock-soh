// SPDX-License-Identifier: MIT
// Add › Prop (prop library plan, Task 10): the project's library read through main, the first placeable prop placed at
// once with its box bottom center on the 3D cursor (linked unless the panel says Appended), as one undo step; each row
// change amends that step (props/prop-panel.ts over add-panel.ts AddRun). Room parts take the room under the cursor
// (roomGroupAt), a door prop its two rooms (doorPropRooms). In a library design Add › Prop is grayed with one reason
// in main's menu, F3 and the action (shared/add-menu.ts addEntryAvailable). The runs go through a page over the two
// workers (helpers/loop-host.ts), so core's own edits, notes and undo answer.
import { describe, expect, it } from 'vitest';
import type { MenuItemConstructorOptions } from 'electron';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { searchEntries } from '../src/renderer/actions/search';
import { AddMemory } from '../src/renderer/model/add-panel';
import { registerAddActions } from '../src/renderer/model/model-workspace';
import { makeLibrary, propRows, propRun, readPropLibrary, type PropValues } from '../src/renderer/props/prop-panel';
import { menuTemplate } from '../src/main/menu';
import { addEntryAvailable, ADD_ENTRIES } from '../src/shared/add-menu';
import { LIBRARY_FILE, type LibraryRead } from '../src/shared/ipc';
import { KEYMAP } from '../src/shared/keys';
import { NO_PROPS } from '../src/shared/prop-menu';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

const typeOf = (p: api.Part): string => api.partTypeName(p.type);
const newIds = (before: api.Design, after: api.Design): number[] => {
  const had = new Set(before.parts.map((p) => p.id));
  return after.parts.map((p) => p.id).filter((id) => !had.has(id));
};

/**
 * The plan's library fixture, this file's own copy: `table` (three Mesh parts and one Hull part, two palette slots
 * used), `terminal` (one Mesh part with a lit face), and `door` (two rooms 1.5 ft apart, addDoorBetween's door with its
 * doorway void, walk path and lining, and a sign on the back room's wall in that room's group; the prop holds those, not
 * the rooms), with a library key holding the three props.
 */
function library(): { lib: api.LibraryInput; keys: Record<string, string>; bytes: Uint8Array; text: string } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
  const add = (e: api.Edit): number => {
    const before = doc.design as unknown as api.Design;
    doc.apply(api.commandOf(e) as never);
    return newIds(before, doc.design as unknown as api.Design)[0]!;
  };
  const table = [
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([3.7, 0, 0], [4, 0.3, 2.5]) })),
    add(api.addPartOfType('Hull', { faces: api.box([0, 1.7, 0], [4, 2, 2.5]) })),
  ];
  doc.apply(api.commandOf(api.setFaceAttributes(table[1]!, 'all', { texIndex: 2 })) as never);
  const terminal = add(api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 4]) }));
  doc.apply(api.commandOf(api.setFaceAttributes(terminal, [0], { selfIllumination: 1 })) as never);
  const back = add(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
  const front = add(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
  doc.apply(api.commandOf(api.addDoorBetween(back, front, { center: [20.75, 28, 4] })) as never);
  const door = (doc.design as unknown as api.Design).parts.find((p) => typeOf(p) === 'Door')!.id;
  const sign = add(api.addPartOfType('Mesh', { faces: api.box([19.6, 31, 5], [19.9, 32, 6]) }, undefined, { group: 'Bridge' }));
  const ce = (e: api.CompanionEdit) => api.commandOfCompanionEdit(e) as never;
  doc.apply(ce(api.makeProp('Table', table)));
  doc.apply(ce(api.makeProp('Terminal', [terminal])));
  doc.apply(ce(api.makeProp('Door', [door, sign])));
  const companion = doc.companion as unknown as api.Companion;
  const design = doc.design as unknown as api.Design;
  const keys = Object.fromEntries(Object.entries(api.libraryOf(companion)!.props).map(([k, p]) => [p.name, k]));
  return { lib: { design, companion, path: 'Props.SoH' }, keys, bytes: api.saveDesign(design), text: api.writeCompanion(companion) };
}

/** The target: Mess [0,0,0]-[20,16,12] and Galley [21.5,0,0]-[41.5,16,12], open in a page over the two workers. */
async function target() {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' }),
  ]).design;
  const doc = loopDoc();
  const { host } = await doc.open(api.saveDesign(d), null);
  await settle();
  return { doc, host };
}

/** A run's calls, with what it was told kept. */
function calls() {
  const told = { closed: 0, took: [] as api.ChangeEvent[], built: [] as Record<string, unknown>[] };
  return { told, calls: { closed: () => told.closed++, took: (c: api.ChangeEvent) => told.took.push(c), built: (v: Readonly<Record<string, unknown>>) => told.built.push({ ...v }) } };
}

/** The box round parts `ids` of `d`. */
function boxOf(d: api.Design, ids: readonly number[]): { min: number[]; max: number[] } {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const id of ids) for (const f of api.getPart(d, id)!.faces) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
    min[a] = Math.min(min[a]!, v.pos[a]!);
    max[a] = Math.max(max[a]!, v.pos[a]!);
  }
  return { min, max };
}

/** The ids the placement added, from the run's first change. */
const addedOf = (told: { took: api.ChangeEvent[] }): number[] => [...((told.took[0] as { added?: number[] }).added ?? [])];

/** Where the cursor goes for the door prop to stand between Mess and Galley: its library spot moved 20 ft down in y. */
function doorSpot(lib: api.LibraryInput, key: string): api.Vec3 {
  const frame = api.libraryOf(lib.companion)!.props[key]!.frame;
  const b = api.propsIn(lib).find((p) => p.key === key)!.bounds;
  const bottom = [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, b.min[2]];
  return [frame[3]! + bottom[0]!, frame[7]! - 20 + bottom[1]!, frame[11]! + bottom[2]!];
}

describe('Add › Prop', () => {
  it('the panel opens on the first prop, placed linked at the cursor, room group from roomGroupAt; switching to Appended amends the one step', async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const { told, calls: c } = calls();
    const at: api.Vec3 = [5, 8, 0];
    const run = propRun(host, lib, at, c);
    expect(run.values).toEqual({ prop: keys.Table, linked: true, roomGroup: 'Mess', backGroup: null });
    expect(await run.start()).toBe(true);
    await settle();
    expect(host.undoLabel).toBe(TEXT.props.place);
    // Its box's bottom center sits on the cursor, and its Mesh parts are in the room under it.
    const ids = addedOf(told);
    expect(ids).toHaveLength(4);
    const box = boxOf(host.design, ids);
    expect((box.min[0]! + box.max[0]!) / 2).toBeCloseTo(at[0], 6);
    expect((box.min[1]! + box.max[1]!) / 2).toBeCloseTo(at[1], 6);
    expect(box.min[2]).toBeCloseTo(at[2], 6);
    for (const id of ids) if (typeOf(api.getPart(host.design, id)!) === 'Mesh') expect(api.getPart(host.design, id)!.header.group).toBe('Mess');
    expect(Object.values(api.placedPropsOf(host.companion).placed)).toHaveLength(1);
    // Appended: the same step amended, now plain parts with no placed prop.
    await run.set('link', 'appended');
    await settle();
    expect(run.open).toBe(true);
    expect(run.values.linked).toBe(false);
    expect(host.undoLabel).toBe(TEXT.props.append);
    expect(Object.values(api.placedPropsOf(host.companion).placed)).toHaveLength(0);
    await host.undo();
    await settle();
    expect(host.undoLabel).toBeNull();
    expect(told.closed).toBe(1);
  });

  it("choosing the door prop shows Front and Back rows defaulting to doorPropRooms; changing Back amends the one step and moves the back side's group", async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const key = keys.Door!;
    const { told, calls: c } = calls();
    const run = propRun(host, lib, doorSpot(lib, key), c);
    const listing = api.propsIn(lib);
    // The table first: one Room row.
    expect(propRows(listing, run.roomGroups, run.door).map((r) => r.key)).toEqual(['prop', 'link', 'roomGroup']);
    expect(await run.start()).toBe(true);
    await settle();
    await run.set('prop', key);
    await settle();
    expect(run.door).toBe(true);
    expect(run.values).toEqual({ prop: key, linked: true, roomGroup: 'Galley', backGroup: 'Mess' });
    const rows = propRows(listing, run.roomGroups, run.door);
    expect(rows.map((r) => [r.key, r.label])).toEqual([['prop', TEXT.props.prop], ['link', TEXT.props.link], ['roomGroup', TEXT.props.front], ['backGroup', TEXT.props.back]]);
    expect(host.undoLabel).toBe(TEXT.props.place);
    const placed = (): api.Part[] => {
      const ids = (told.took[told.took.length - 1] as { added?: number[]; changed?: number[] });
      return [...(ids.added ?? []), ...(ids.changed ?? [])].map((id) => api.getPart(host.design, id)!).filter(Boolean);
    };
    const sign = (): api.Part => placed().find((p) => typeOf(p) === 'Mesh' && p.faces.length === 6 && boxOf(host.design, [p.id]).max[2]! - boxOf(host.design, [p.id]).min[2]! < 1.5)!;
    expect(sign().header.group).toBe('Mess');
    await run.set('backGroup', 'Galley');
    await settle();
    expect(run.values.backGroup).toBe('Galley');
    expect(host.undoLabel).toBe(TEXT.props.place);
    expect(sign().header.group).toBe('Galley');
    // One undo takes the door prop away whole.
    await host.undo();
    await settle();
    expect(host.design.parts.some((p) => typeOf(p) === 'Door')).toBe(false);
    expect(host.undoLabel).toBeNull();
  });

  it("a door side with no room starts as Keep the library's, as core's placedRooms gives it, and its room parts keep their group", async () => {
    const { lib, keys } = library();
    const key = keys.Door!;
    // Mess and Galley in a hull; the door in Mess's outer wall at x = 0: its back is Outside.
    const d = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' }),
      api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-1, -1, -1], [43, 17, 13])) }),
    ]).design;
    const { host } = await loopDoc().open(api.saveDesign(d), null);
    await settle();
    const spot = doorSpot(lib, key);
    const at: api.Vec3 = [spot[0] - 20.75, spot[1], spot[2]];
    const { told, calls: c } = calls();
    const run = propRun(host, lib, at, c, { prop: key, linked: true, roomGroup: null, backGroup: null });
    // The panel's matrix: the prop's box bottom center (in its own frame) onto the cursor.
    const b = api.propsIn(lib).find((p) => p.key === key)!.bounds;
    const matrix = api.translation([at[0] - (b.min[0] + b.max[0]) / 2, at[1] - (b.min[1] + b.max[1]) / 2, at[2] - b.min[2]]);
    const rooms = api.placedRooms(host.design, lib, key, matrix);
    expect(rooms).toEqual({ room: 'Mess', back: null, unfound: ['back'], door: true });
    expect(run.values).toEqual({ prop: key, linked: true, roomGroup: 'Mess', backGroup: null });
    expect(run.shown('backGroup')).toBe('');
    expect(await run.start()).toBe(true);
    await settle();
    // The sign, on the door's back, keeps the group it has in the library.
    const ids = addedOf(told);
    const signs = ids.map((id) => api.getPart(host.design, id)!).filter((p) => typeOf(p) === 'Mesh' && p.header.group === 'Bridge');
    expect(signs).toHaveLength(1);
  });

  it('changing Prop amends to the other prop; undo takes it away in one step', async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const { told, calls: c } = calls();
    const run = propRun(host, lib, [5, 8, 0], c);
    await run.start();
    await settle();
    await run.set('prop', keys.Terminal);
    await settle();
    expect(run.values.prop).toBe(keys.Terminal);
    expect(host.undoLabel).toBe(TEXT.props.place);
    // The table's four parts are gone, the terminal's one is there.
    const meshes = host.design.parts.filter((p) => typeOf(p) === 'Mesh' || typeOf(p) === 'Hull');
    expect(meshes).toHaveLength(1);
    expect(Object.values(api.placedPropsOf(host.companion).placed).map((p) => p.prop)).toEqual([keys.Terminal]);
    expect(told.closed).toBe(0);
    await host.undo();
    await settle();
    expect(host.design.parts.filter((p) => typeOf(p) === 'Mesh' || typeOf(p) === 'Hull')).toHaveLength(0);
    expect(host.undoLabel).toBeNull();
  });

  it("switching between two props with no door: the Room row takes core's placedRooms for the new prop, unless the user chose a room", async () => {
    const { lib, keys } = library();
    // One room on another, with the cursor 4.1 ft up: the table's middle (1.5 ft above it) is in Low, the terminal's (2 ft above) in High.
    const d = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 6]] }, { name: 'Low' }),
      api.addRoom({ box: [[0, 0, 6], [20, 16, 12]] }, { name: 'High' }),
    ]).design;
    const { host } = await loopDoc().open(api.saveDesign(d), null);
    await settle();
    const at: api.Vec3 = [5, 8, 4.1];
    const before = host.design;
    const matrix = (key: string): api.Mat4 => {
      const b = api.propsIn(lib).find((p) => p.key === key)!.bounds;
      return api.translation([at[0] - (b.min[0] + b.max[0]) / 2, at[1] - (b.min[1] + b.max[1]) / 2, at[2] - b.min[2]]);
    };
    const core = (key: string): string | null => api.placedRooms(before, lib, key, matrix(key), host.companion).room;
    expect([core(keys.Table!), core(keys.Terminal!)]).toEqual(['Low', 'High']);
    const { calls: c } = calls();
    const run = propRun(host, lib, at, c);
    expect(run.values.roomGroup).toBe('Low');
    await run.start();
    await settle();
    await run.set('prop', keys.Terminal);
    await settle();
    expect(run.values.roomGroup).toBe(core(keys.Terminal!));
    // A room the user chose stays through a switch.
    await run.set('roomGroup', 'Low');
    await settle();
    await run.set('prop', keys.Table);
    await settle();
    await run.set('prop', keys.Terminal);
    await settle();
    expect(run.values.roomGroup).toBe('Low');
  });

  it('a click puts it elsewhere in the same step: its bottom center goes there and it is in the room there, and a changed prop stays there', async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const before = host.design;
    const run = propRun(host, lib, [5, 8, 0], calls().calls);
    await run.start();
    await settle();
    const stands = (): number[] => {
      const { min, max } = boxOf(host.design, newIds(before, host.design));
      return [(min[0]! + max[0]!) / 2, (min[1]! + max[1]!) / 2, min[2]!].map((x) => Math.round(x * 1e4) / 1e4);
    };
    await run.set('at', [30, 6, 0]);
    await settle();
    expect([stands(), run.values.roomGroup]).toEqual([[30, 6, 0], 'Galley']);
    await run.set('prop', keys.Terminal);
    await settle();
    expect([stands(), run.values.roomGroup]).toEqual([[30, 6, 0], 'Galley']);
    await host.undo();
    await settle();
    expect(host.undoLabel).toBeNull();
  });

  it("dead center in a doorway, the Room row takes the door's stored front from the design's companion", async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const [mess, galley] = host.design.parts.filter((p) => typeOf(p) === 'Room').map((p) => p.id);
    await host.edit('Door', [api.addDoorBetween(mess!, galley!, { center: [20.75, 8, 4] })]);
    await settle();
    const door = host.design.parts.find((p) => typeOf(p) === 'Door')!.id;
    const doorway = host.design.parts.find((p) => typeOf(p) === 'RoomVoid' && api.readSettings(p).assoc_part === door)!.id;
    const opened = (): string | null => propRun(host, lib, [20.75, 8, 2], calls().calls, { prop: keys.Terminal!, linked: true, roomGroup: null, backGroup: null }).values.roomGroup;
    // The terminal's middle on the leaf's middle: the door's front, Galley.
    expect(opened()).toBe('Galley');
    // Turned half round about the leaf's middle, the faces read the same and the stored front faces Mess.
    const turn = api.multiply(api.translation([20.75, 8, 0]), api.multiply(api.rotation([0, 0, 1], 180), api.translation([-20.75, -8, 0])));
    await host.edit('Turn', [api.transformParts([door, doorway], turn)]);
    await settle();
    expect(opened()).toBe('Mess');
  });

  it("a prop with a problem is listed, but choosing it is refused under the row and the placed prop stays", async () => {
    const { lib, keys } = library();
    // The terminal's member gone from the library design: listed with its problem.
    const broken: api.LibraryInput = { ...lib, design: api.applyEdit(lib.design, api.deletePart(Object.values(api.libraryOf(lib.companion)!.props[keys.Terminal!]!.members)[0]!)).design };
    const { host } = await target();
    const { calls: c } = calls();
    const run = propRun(host, broken, [5, 8, 0], c);
    expect(propRows(api.propsIn(broken), run.roomGroups, false)[0]).toMatchObject({ key: 'prop', kind: 'select' });
    await run.start();
    await settle();
    await run.set('prop', keys.Terminal);
    await settle();
    expect(run.refusal?.key).toBe('prop');
    expect(run.refusal?.say('m')).toContain('Terminal');
    expect(run.values.prop).toBe(keys.Table);
  });

  it('no library: the panel offers to make one; Cancel says nothing and leaves no step', async () => {
    const { host } = await target();
    const said: string[] = [];
    const say = (t: string): void => void said.push(t);
    expect(await readPropLibrary({ readLibrary: async (): Promise<LibraryRead> => ({ ok: false, reason: 'none' }) })).toEqual({ blocked: { why: TEXT.props.noLibrary, mend: 'make' } });
    await makeLibrary({ createLibrary: async () => ({ ok: false as const, reason: 'cancelled' as const }) }, say);
    expect(said).toEqual([]);
    expect(host.undoLabel).toBeNull();
    // Made: the library opens in its own tab, and the status line says what comes next.
    await makeLibrary({ createLibrary: async () => ({ ok: true }) as never }, say);
    expect(said).toEqual([TEXT.props.createdNext]);
  });

  it('no project: the panel says how to open a folder, and offers it', async () => {
    expect(await readPropLibrary({ readLibrary: async (): Promise<LibraryRead> => ({ ok: false, reason: 'noProject' }) })).toEqual({ blocked: { why: TEXT.props.noProject, mend: 'folder' } });
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the words for no project name the menu entry that opens a folder', () => {
    expect(TEXT.props.noProject).toContain(`${TEXT.menu.file} › Open Folder`);
  });

  it('a library read: its props listed; with none to place, the panel offers to open it', async () => {
    const { lib, bytes, text } = library();
    const read = await readPropLibrary({ readLibrary: async () => ({ ok: true, ref: '../Props.SoH', bytes, companionText: text }) });
    if ('blocked' in read) throw new Error(read.blocked.why);
    expect(read.lib.path).toBe('../Props.SoH');
    expect(read.listing.map((p) => p.name)).toEqual(['Table', 'Terminal', 'Door']);
    const empty = api.writeCompanion({ ...api.EMPTY_COMPANION, library: { id: 'lib-x', next: 1, props: {} } } as api.Companion);
    expect(await readPropLibrary({ readLibrary: async () => ({ ok: true, ref: 'Props.SoH', bytes: api.saveDesign(lib.design), companionText: empty }) })).toEqual({ blocked: { why: TEXT.props.noPlaceable, mend: 'open' } });
    // Main's other reasons, in the same line.
    const bad = await readPropLibrary({ readLibrary: async () => ({ ok: false, reason: 'unreadable', detail: 'Bad bytes.' }) });
    expect('blocked' in bad && bad.blocked.why).toContain('Bad bytes.');
  });

  it('the furniture set is placed as plain parts: its panel has no Link row', () => {
    expect(propRows([], [], false, new Set(), undefined, null, true).map((r) => r.key)).toEqual(['prop', 'roomGroup']);
  });

  it('in the library itself, furniture is grayed with the no-nesting reason and add.prop opens its panel, in the menu and F3', () => {
    let library = true;
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerAddActions(r, () => undefined, () => library);
    expect(r.available('add.furniture', 'object')).toBe(TEXT.props.noNesting);
    expect(searchEntries(r, KEYMAP, 'object').find((e) => e.id === 'add.furniture')?.available).toBe(TEXT.props.noNesting);
    expect(r.available('add.prop', 'object')).toBe(true);
    // Every other Add entry stays on in a library.
    for (const e of ADD_ENTRIES) if (e.action !== 'add.furniture') expect(addEntryAvailable(e.action, { library: true }), e.action).toBe(true);
    const addMenu = (lib: boolean) =>
      menuTemplate({
        platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false,
        model: { mode: 'object', parts: 0, picked: 0, linked: false, props: { ...NO_PROPS, library: lib } },
      }).find((m) => m.label === TEXT.menu.add)!.submenu as MenuItemConstructorOptions[];
    expect(addMenu(true).find((i) => i.label === TEXT.actions['add.furniture'])!.enabled).toBe(false);
    expect(addMenu(true).find((i) => i.label === TEXT.actions['add.prop'])!.enabled).toBe(true);
    expect(addMenu(false).find((i) => i.label === TEXT.actions['add.prop'])!.enabled).toBe(true);
    library = false;
    expect(r.available('add.furniture', 'object')).toBe(true);
  });

  it('Repeat Last places the last prop again with its values', async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const memory = new AddMemory();
    const { told, calls: c } = calls();
    const first = propRun(host, lib, [5, 8, 0], { ...c, built: (v) => memory.keepProp(v as PropValues) });
    await first.start();
    await settle();
    await first.set('prop', keys.Terminal);
    await first.set('link', 'appended');
    await settle();
    expect(memory.prop()).toEqual({ prop: keys.Terminal, linked: false, roomGroup: 'Mess', backGroup: null });
    first.close();
    const again = propRun(host, lib, [10, 8, 0], calls().calls, memory.prop()!);
    expect(again.values).toEqual({ prop: keys.Terminal, linked: false, roomGroup: 'Mess', backGroup: null });
    await again.start();
    await settle();
    expect(host.undoLabel).toBe(TEXT.props.append);
    expect(host.design.parts.filter((p) => typeOf(p) === 'Mesh')).toHaveLength(2);
    expect(told.took.length).toBeGreaterThan(0);
    // A remembered room the design doesn't have goes back to the room under the cursor.
    expect(propRun(host, lib, [30, 8, 0], calls().calls, { prop: keys.Table!, linked: true, roomGroup: 'Brig', backGroup: null }).values.roomGroup).toBe('Galley');
  });

  it('Repeat Last at a new spot works the rooms out again there, and keeps only the rooms the user chose in the panel', async () => {
    const { lib, keys } = library();
    const { host } = await target();
    const memory = new AddMemory();
    const keep = { ...calls().calls, built: (v: Readonly<Record<string, unknown>>) => memory.keepProp(v as PropValues) };
    // Placed in Mess with its default room: repeated in Galley, it goes in Galley.
    const first = propRun(host, lib, [5, 8, 0], keep);
    await first.start();
    await settle();
    first.close();
    expect(memory.prop()).toMatchObject({ prop: keys.Table, roomGroup: 'Mess' });
    expect(propRun(host, lib, [30, 8, 0], calls().calls, memory.prop()!).values.roomGroup).toBe('Galley');
    // The room picked in the panel (Galley, placing in Mess) stays picked when repeated anywhere.
    const picked = propRun(host, lib, [5, 8, 0], keep);
    await picked.start();
    await settle();
    await picked.set('roomGroup', 'Galley');
    await settle();
    picked.close();
    expect(memory.prop()).toMatchObject({ roomGroup: 'Galley', chosen: ['roomGroup'] });
    const again = propRun(host, lib, [10, 8, 0], calls().calls, memory.prop()!);
    expect(again.values).toMatchObject({ roomGroup: 'Galley', chosen: ['roomGroup'] });
    // "Keep the library's" picked is a choice too.
    expect(propRun(host, lib, [10, 8, 0], calls().calls, { prop: keys.Table!, linked: true, roomGroup: null, backGroup: null, chosen: ['roomGroup'] }).values.roomGroup).toBeNull();
    // A door prop: Front and Back worked out at the new spot unless the user set them.
    const key = keys.Door!;
    const at = doorSpot(lib, key);
    expect(propRun(host, lib, at, calls().calls, { prop: key, linked: true, roomGroup: 'Mess', backGroup: 'Galley' }).values).toMatchObject({ roomGroup: 'Galley', backGroup: 'Mess' });
    expect(propRun(host, lib, at, calls().calls, { prop: key, linked: true, roomGroup: 'Mess', backGroup: 'Galley', chosen: ['backGroup'] }).values).toMatchObject({ roomGroup: 'Galley', backGroup: 'Galley' });
    // A new prop chosen in the panel starts its rooms afresh: what was picked for the last prop isn't carried.
    const door = propRun(host, lib, at, keep, { prop: key, linked: true, roomGroup: null, backGroup: null });
    expect(door.door).toBe(true);
    await door.start();
    await settle();
    await door.set('roomGroup', 'Mess');
    await door.set('prop', keys.Terminal);
    await settle();
    expect(door.values.chosen ?? []).toEqual([]);
    door.close();
  });

  it("a library on another drive says so; a library tab's unsaved changes are said", async () => {
    const { lib, bytes, text } = library();
    expect(await readPropLibrary({ readLibrary: async () => ({ ok: false, reason: 'otherDrive' }) })).toEqual({ blocked: { why: TEXT.props.why.otherDrive(LIBRARY_FILE), mend: 'open' } });
    const read = await readPropLibrary({ readLibrary: async () => ({ ok: true, ref: 'Props.SoH', bytes, companionText: text, unsaved: true }) });
    expect('note' in read && read.note).toBe(TEXT.props.libraryUnsaved);
    const saved = await readPropLibrary({ readLibrary: async () => ({ ok: true, ref: 'Props.SoH', bytes, companionText: text }) });
    expect('note' in saved && saved.note).toBeNull();
    expect(lib.path).toBe(LIBRARY_FILE);
  });
});
