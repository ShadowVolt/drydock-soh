// SPDX-License-Identifier: MIT
// The prop tools (prop library plan, Task 7): list_props, place_prop, make_prop_local, reload_library,
// relocate_library and set_prop, over a project folder holding Props.SoH and its companion.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { editTools } from '../src/tools/edits';
import { propTools } from '../src/tools/props';
import { tools } from '../src/index';
import type { ToolDef } from '../src/tool';
import { rooted } from './helpers/rooted';

const find = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(name).handler(s, JSON.parse(JSON.stringify(input)));
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}
/** The lowest coordinate on `axis` over a part's corners. */
const minOf = (part: { faces: unknown }, axis: 0 | 1 | 2): number => Math.min(...(part.faces as { tris: { pos: number[] }[][] }[]).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[axis]!))));
const ce = (e: api.CompanionEdit): never => api.commandOfCompanionEdit(e) as never;

/** A prop library design in code: Table (two Mesh parts), Terminal (one Mesh part) and a door prop-less library key. */
function libraryDoc(id = 'lib-test', tableName = 'Table'): InstanceType<typeof api.DesignDocument> {
  let d = api.newDesign('spacecraft', 'Props');
  for (const [lo, hi] of [[[0, 0, 2.5], [4, 2, 3]], [[0, 0, 0], [0.3, 0.3, 2.5]], [[10, 0, 0], [11, 1, 4]]] as const) {
    d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([...lo], [...hi]) })).design;
  }
  const doc = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, library: { id, next: 1, props: {} } } as never });
  doc.apply(ce(api.makeProp(tableName, [1, 2])));
  doc.apply(ce(api.makeProp('Terminal', [3])));
  return doc;
}
/** Writes the library design and its companion at `path` (from `base`). */
function writeLibrary(base: string, path: string, doc: InstanceType<typeof api.DesignDocument>): void {
  const file = join(base, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, api.saveDesign(doc.design as never));
  writeFileSync(api.companionPathOf(file), api.writeCompanion(doc.companion as never));
}

let base: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-props-'));
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

/** A session on an empty design in the project folder: untitled, or saved as `path` when given. */
async function session(path?: string): Promise<{ s: Session; doc: ReturnType<Session['requireDoc']> }> {
  const s = new Session(rootedFiles(base));
  s.projectRoot = base;
  await call(s, 'new_design', {});
  if (path !== undefined) s.path = path;
  return { s, doc: s.requireDoc('t') };
}

describe('the prop tools', () => {
  it('list_props lists the library and, after place_prop, the placed prop with status current and no overrides', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s } = await session();
    const before = (await call(s, 'list_props')).text;
    expect(before).toContain('Props.SoH: 2 props.');
    expect(before).toContain('prop-1 "Table": 2 parts');
    expect(before).toContain('prop-4 "Terminal": 1 part');
    expect(before).toContain('This design places no linked props.');
    await call(s, 'place_prop', { prop: 'Table', at: [5, 5, 0] });
    const after = (await call(s, 'list_props')).text;
    expect(rooted(after, base)).toMatch(/- placed-1: "Table" \(prop-1\) from <root>\/Props\.SoH, parts 1 and 2, current, no overrides\./);
  });

  it('place_prop by name at a point: one undo step, the answer names the prop and the parts', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s, doc } = await session();
    const r = await call(s, 'place_prop', { prop: 'Table', at: [5, 5, 0] });
    expect(rooted(r.text, base).split('\n')[0]).toBe('Placed prop "Table" (prop-1) from <root>/Props.SoH, linked: parts 1 and 2.');
    expect(doc.design.parts.length).toBe(2);
    // The box's bottom center is at the point.
    expect(Math.min(...doc.design.parts.map((p) => minOf(p as never, 2)))).toBeCloseTo(0);
    expect(doc.undoLabel).toBe('place prop');
    doc.undo();
    expect(doc.design.parts.length).toBe(0);
    expect(doc.canUndo).toBe(false);
    // The cursor is where it goes when no point is given; a key works as a name does.
    doc.setCursor([30, 0, 0]);
    await call(s, 'place_prop', { prop: 'prop-4' });
    expect(minOf(doc.design.parts[0] as never, 0)).toBeCloseTo(29.5);
    expect(await refusal(call(s, 'place_prop', { prop: 'Nothing' }))).toMatch(/Nothing/);
    expect(await refusal(call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0], matrix: new Array(16).fill(0) }))).toMatch(/at or matrix/);
    expect(await refusal(call(s, 'place_prop', { prop: 'Table', back_group: 'Hold' }))).toMatch(/back_group is for a door prop/);
  });

  it('with no library, the refusals say who makes one', async () => {
    const { s } = await session();
    for (const [name, input] of [['place_prop', { prop: 'Table' }], ['save_room_to_library', { rooms: ['Cabin'], name: 'Cabin' }], ['define_prop', { name: 'Table', ids: [1] }]] as const) {
      expect(await refusal(call(s, name, input)), name).toMatch(/The user makes the library.*File > Prop Library > Open Prop Library/);
    }
  });

  it('save_room_to_library takes a room from a ship file into the open library', async () => {
    const ship = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    ship.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [12, 10, 9] }, { name: 'Cabin' })));
    writeLibrary(base, 'Ship.SoH', ship as never);
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s } = await session();
    await call(s, 'open_design', { path: 'Props.SoH' });
    await call(s, 'save_room_to_library', { rooms: ['Cabin'], name: 'Cabin', from: 'Ship.SoH' });
    expect(Object.values(api.libraryOf(s.requireDoc('test').companion as never)!.props).map((p) => p.name)).toContain('Cabin');
  });

  it('reload_library does not call a prop up to date that is gone from its library', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    const lib = libraryDoc();
    lib.apply(api.commandOfCompanionEdit(api.dissolveProp('prop-1')) as never);
    writeLibrary(base, 'Props.SoH', lib);
    const before = doc.design;
    const r = await call(s, 'reload_library');
    expect(doc.design).toBe(before);
    expect(r.warnings!.join(' ')).toMatch(/no longer in .*make_prop_local/);
    expect(r.text).not.toMatch(/(is|are) up to date/);
  });

  it('place_prop appended adds no props key', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s, doc } = await session();
    const r = await call(s, 'place_prop', { prop: 'Terminal', linked: false });
    expect(rooted(r.text, base).split('\n')[0]).toBe('Appended prop "Terminal" (prop-4) from <root>/Props.SoH: part 1.');
    expect(doc.design.parts.length).toBe(1);
    expect(doc.companion.props).toBeUndefined();
    expect(doc.undoLabel).toBe('append prop');
  });

  it('reload_library after the library file changed: one step and the note; again: "up to date" and no step', async () => {
    const lib = libraryDoc();
    writeLibrary(base, 'Props.SoH', lib);
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    expect((await call(s, 'reload_library')).text).toBe('Every prop is up to date.');
    expect(doc.undoLabel).toBe('place prop');
    lib.apply(api.commandOf(api.setFaceAttributes(1, 'all', { texIndex: 2 })) as never);
    writeLibrary(base, 'Props.SoH', lib);
    expect((await call(s, 'list_props')).text).toContain('out of date');
    const r = await call(s, 'reload_library');
    expect(doc.undoLabel).toBe('update props');
    expect(r.warnings?.length).toBeGreaterThan(0);
    expect(r.warnings!.join(' ')).toMatch(/Table/);
    expect((await call(s, 'list_props')).text).toContain('current');
    const steps = doc.undoLabel;
    expect((await call(s, 'reload_library')).text).toBe('Every prop is up to date.');
    expect(doc.undoLabel).toBe(steps);
    expect(await refusal(call(s, 'reload_library', { library: 'Other.SoH' }))).toMatch(/places no props from "Other\.SoH"/);
  });

  it("relocate_library to a moved copy keeps the links; to another library is refused in core's words", async () => {
    const lib = libraryDoc();
    writeLibrary(base, 'Props.SoH', lib);
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    writeLibrary(base, 'moved/Props.SoH', lib);
    writeLibrary(base, 'Other.SoH', libraryDoc('another-id'));
    expect(await refusal(call(s, 'relocate_library', { library: 'lib-1', to: 'Other.SoH' }))).toMatch(/different prop library/);
    expect(api.placedPropsOf(doc.companion as never).libraries['lib-1']!.path).toBe('Props.SoH');
    const r = await call(s, 'relocate_library', { library: 'Props.SoH', to: 'moved/Props.SoH' });
    expect(api.placedPropsOf(doc.companion as never).libraries['lib-1']!.path).toBe('moved/Props.SoH');
    expect(Object.keys(api.placedPropsOf(doc.companion as never).placed)).toEqual(['placed-1']);
    expect(rooted(r.text, base)).toContain('lib-1 now <root>/moved/Props.SoH');
    expect(r.text).toContain('up to date');
    expect(await refusal(call(s, 'relocate_library', { library: 'lib-9', to: 'moved/Props.SoH' }))).toMatch(/places no props from "lib-9"/);
  });

  it('make_prop_local takes exactly one of part and placed; the generated revert_prop_overrides takes { placed } or { part }', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    await call(s, 'place_prop', { prop: 'Terminal', at: [20, 0, 0] });
    expect(await refusal(call(s, 'make_prop_local', {}))).toMatch(/exactly one of part/);
    expect(await refusal(call(s, 'make_prop_local', { part: 1, placed: 'placed-1' }))).toMatch(/exactly one of part/);
    await call(s, 'make_prop_local', { part: 3 });
    expect(Object.keys(api.placedPropsOf(doc.companion as never).placed)).toEqual(['placed-1']);
    await call(s, 'make_prop_local', { placed: 'placed-1' });
    expect(Object.keys(api.placedPropsOf(doc.companion as never).placed)).toEqual([]);
    // Revert Overrides reaches the design's companion through the session: a painted placed part is set back.
    await call(s, 'place_prop', { prop: 'Terminal', at: [40, 0, 0] });
    const part = Math.max(...doc.design.parts.map((p) => p.id));
    await call(s, 'set_face_attributes', { id: part, faces: 'all', patch: { opacity: 0.5 } });
    expect([...api.propOverrides(doc.design as never, doc.companion as never).keys()]).toEqual([part]);
    expect((await call(s, 'list_props')).text).toContain(`overrides: part ${part} paint`);
    await call(s, 'revert_prop_overrides', { target: { part } });
    expect(api.propOverrides(doc.design as never, doc.companion as never).size).toBe(0);
    await call(s, 'set_face_attributes', { id: part, faces: 'all', patch: { opacity: 0.5 } });
    await call(s, 'revert_prop_overrides', { target: { placed: Object.keys(api.placedPropsOf(doc.companion as never).placed).at(-1) } });
    expect(api.propOverrides(doc.design as never, doc.companion as never).size).toBe(0);
  });

  it('list_props names a swapped module and a moved crew spot as what they are, alone and with paint', async () => {
    // A library holding a shield station on its own, as a prop.
    let d = api.newDesign('spacecraft', 'Props');
    d = api.applyEdit(d, api.addPartOfType('StationShield', { at: [0, 0, 0], facing: [0, 1, 0] }, { module: 240 })).design;
    const lib = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as never });
    lib.apply(ce(api.makeProp('Shield', [1])));
    writeLibrary(base, 'Props.SoH', lib);
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Shield', at: [0, 0, 0] });
    const part = Math.max(...doc.design.parts.map((p) => p.id));
    const listed = async (): Promise<string> => /overrides: [^.]*|no overrides/.exec((await call(s, 'list_props')).text)![0];
    doc.apply(api.commandOf(api.setPartModule(part, 241)) as never);
    expect(await listed()).toBe(`overrides: part ${part} module`);
    doc.apply(api.commandOf(api.setPartModule(part, 240)) as never);
    doc.apply(api.commandOf(api.setOperatorPlace(part, { at: [1, 2, 0] })) as never);
    expect(await listed()).toBe(`overrides: part ${part} crew spot`);
    doc.apply(api.commandOf(api.setPartModule(part, 241)) as never);
    await call(s, 'set_face_attributes', { id: part, faces: 'all', patch: { opacity: 0.5 } });
    expect(await listed()).toBe(`overrides: part ${part} paint, module and crew spot`);
  });

  it("place_prop dead center in a doorway takes the door's stored front, read from the design's companion", async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const placedGroup = async (turned: boolean): Promise<string | null> => {
      const { s, doc } = await session();
      doc.apply(api.commandOf(api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' })) as never);
      doc.apply(api.commandOf(api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' })) as never);
      const [mess, galley] = doc.design.parts.filter((p) => p.type === api.PART_TYPES.Room).map((p) => p.id);
      doc.apply(api.commandOf(api.addDoorBetween(mess!, galley!, { center: [20.75, 8, 4] })) as never);
      const door = doc.design.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
      const doorway = doc.design.parts.find((p) => p.type === api.PART_TYPES.RoomVoid && api.readSettings(p as never).assoc_part === door)!.id;
      // Turned half round about the leaf's middle: the leaf's faces read the same, the door's stored front now faces Mess.
      const turn = api.multiply(api.translation([20.75, 8, 0]), api.multiply(api.rotation([0, 0, 1], 180), api.translation([-20.75, -8, 0])));
      if (turned) doc.apply(api.commandOf(api.transformParts([door, doorway], turn)) as never);
      // The terminal (4 ft tall) with its middle on the leaf's middle.
      const r = await call(s, 'place_prop', { prop: 'Terminal', at: [20.75, 8, 2] });
      return doc.design.parts.find((p) => p.id === r.changed!.at(-1))!.header.group;
    };
    expect(await placedGroup(false)).toBe('Galley');
    expect(await placedGroup(true)).toBe('Mess');
  });

  it('no tool name here is also a generated edit tool name, and place_props and update_props are not generated', () => {
    const generated = new Set(editTools.map((t) => t.name));
    expect(propTools.map((t) => t.name).filter((n) => generated.has(n))).toEqual([]);
    expect(generated.has('place_props')).toBe(false);
    expect(generated.has('update_props')).toBe(false);
    expect(propTools.map((t) => t.name)).toEqual(['list_props', 'place_prop', 'make_prop_local', 'reload_library', 'relocate_library', 'define_prop', 'save_room_to_library', 'place_saved_room']);
    for (const t of propTools) expect(tools.filter((x) => x.name === t.name).length).toBe(1);
  });

  it('define_prop makes a prop in a library design, redefines one only when prop is named, and refuses in a design without a library key', async () => {
    const s = new Session(rootedFiles(base));
    s.projectRoot = base;
    await call(s, 'new_design', {});
    const plain = s.requireDoc('t');
    await call(s, 'add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [1, 1, 1]] }] } } });
    expect(await refusal(call(s, 'define_prop', { name: 'Chair', ids: [1] }))).toMatch(/isn't a prop library/);
    expect(plain.companion.library).toBeUndefined();
    // A library design: one with the library key and two parts.
    let d = api.newDesign('spacecraft', 'Props');
    for (const x of [0, 3]) d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 1, 1, 1]) })).design;
    const lib = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'x', next: 1, props: {} } } as never });
    s.attach(lib, null, { companionUnreadable: false });
    s.setBaseline(lib.design, api.allChecks(lib.design).problems);
    const made = await call(s, 'define_prop', { name: 'Chair', ids: [1] });
    expect(made.text).toMatch(/^[^\n]*"Chair"/);
    expect(Object.keys(api.libraryOf(lib.companion as never)!.props)).toEqual(['prop-1']);
    // Making another from the same part is refused; redefining names the prop and gives the notes.
    expect(await refusal(call(s, 'define_prop', { name: 'Seat', ids: [1] }))).toMatch(/already belongs to the prop "Chair"/);
    const redefined = await call(s, 'define_prop', { name: 'Chair', ids: [1, 2], prop: 'prop-1' });
    expect(redefined.warnings?.join(' ')).toMatch(/joined the prop "Chair"/);
    expect(Object.keys(api.libraryOf(lib.companion as never)!.props)).toEqual(['prop-1']);
    expect(await refusal(call(s, 'define_prop', { name: 'x', ids: null }))).toMatch(/prop \(its key\) is needed/);
    await call(s, 'define_prop', { name: 'Chair', ids: null, prop: 'prop-1' });
    expect(Object.keys(api.libraryOf(lib.companion as never)!.props)).toEqual([]);
    expect(lib.design.parts.length).toBe(2);
  });

  it("with Props.SoH in both the project root and the design's folder, list_props reads the project root's", async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc('lib-test', 'Root Table'));
    writeLibrary(base, 'sub/Props.SoH', libraryDoc('lib-test', 'Beside Table'));
    const { s } = await session('sub/design.SoH');
    const text = (await call(s, 'list_props')).text;
    expect(text).toContain('Root Table');
    expect(text).not.toContain('Beside Table');
    // The ref is relative to the design's folder.
    expect(rooted(text, base)).toContain('<root>/Props.SoH: 2 props.');
    await call(s, 'place_prop', { prop: 'Root Table', at: [0, 0, 0] });
    expect(api.placedPropsOf(s.requireDoc('t').companion as never).libraries['lib-1']!.path).toBe('../Props.SoH');
    // Named, the library comes from the design's folder.
    expect((await call(s, 'list_props', { library: 'Props.SoH' })).text).toContain('Beside Table');
  });

  it('an untitled design reads Props.SoH from the project root', async () => {
    writeLibrary(base, 'Props.SoH', libraryDoc());
    const { s } = await session();
    expect(s.path).toBeNull();
    expect((await call(s, 'list_props')).text).toContain('Props.SoH: 2 props.');
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    expect(api.placedPropsOf(s.requireDoc('t').companion as never).libraries['lib-1']!.path).toBe('Props.SoH');
  });

  it("Make Prop's and Update Prop's notes reach the answer of a companion edit", async () => {
    const s = new Session(rootedFiles(base));
    s.projectRoot = base;
    await call(s, 'new_design', {});
    const lib = libraryDoc();
    lib.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) })) as never);
    s.attach(lib, null, { companionUnreadable: false });
    s.setBaseline(lib.design, api.allChecks(lib.design).problems);
    const r = await call(s, 'define_prop', { name: 'Table', ids: [1, 2, 4], prop: 'prop-1' });
    expect(r.warnings?.join(' ')).toMatch(/Part 4 joined the prop "Table"/);
  });

  /** A library with one door prop (Door: a door between two rooms and a sign on the back room's wall), as the core's tests build it. */
  function doorLibrary(): InstanceType<typeof api.DesignDocument> {
    let d = api.newDesign('spacecraft', 'Props');
    const doc = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'door-lib', next: 1, props: {} } } as never });
    const add = (e: api.Edit): number => {
      const had = new Set(doc.design.parts.map((p) => p.id));
      doc.apply(api.commandOf(e) as never);
      return doc.design.parts.map((p) => p.id).find((id) => !had.has(id))!;
    };
    const back = add(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
    const front = add(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
    doc.apply(api.commandOf(api.addDoorBetween(back, front, { center: [20.75, 28, 4] })) as never);
    const door = doc.design.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const sign = add(api.addPartOfType('Mesh', { faces: api.box([19.6, 31, 5], [19.9, 32, 6]) }, undefined, { group: 'Bridge' }));
    doc.apply(ce(api.makeProp('Door', [door, sign])));
    return doc;
  }

  it('place_prop places a door prop whole: the rooms found on each side are the defaults, back_group and room_group override, and no path lands in the generated paths group', async () => {
    const lib = doorLibrary();
    writeLibrary(base, 'Props.SoH', lib);
    const key = 'prop-1';
    // The library's door prop moved 20 ft down y, between a target's Mess and Galley rooms (as the core's own tests do).
    const frame = [...api.libraryOf(lib.companion as never)!.props[key]!.frame];
    const matrix = frame.map((v, i) => (i === 7 ? v - 20 : v));
    const targetRooms = async (): Promise<Awaited<ReturnType<typeof session>>> => {
      const t = await session();
      t.doc.apply(api.commandOf(api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' })) as never);
      t.doc.apply(api.commandOf(api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' })) as never);
      return t;
    };
    const groups = (doc: ReturnType<Session['requireDoc']>, ids: readonly number[]) => {
      const parts = ids.map((id) => doc.design.parts.find((p) => p.id === id)!);
      const door = parts.find((p) => p.type === api.PART_TYPES.Door)!;
      const lining = doc.design.parts.find((p) => p.id === api.doorRecordOf(doc.companion as never, door.id)!.made.lining[0])!;
      const sign = parts.find((p) => p.type === api.PART_TYPES.Mesh && p.id !== lining.id)!;
      const doorway = parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!;
      return { doorway: doorway.header.group, lining: lining.header.group, sign: sign.header.group };
    };
    const a = await targetRooms();
    expect(api.doorPropRooms(a.doc.design as never, { design: lib.design, companion: lib.companion, path: 'Props.SoH' } as never, key, matrix as never)).toEqual(['Galley', 'Mess']);
    const r = await call(a.s, 'place_prop', { prop: 'Door', matrix });
    expect(rooted(r.text, base).split('\n')[0]).toMatch(/^Placed prop "Door" \(prop-1\) from <root>\/Props\.SoH, linked: parts /);
    // Defaults: the front side's room takes the doorway void and the lining, the back side's room the sign.
    expect(groups(a.doc, r.changed!)).toEqual({ doorway: 'Galley', lining: 'Galley', sign: 'Mess' });
    expect(a.doc.design.parts.some((p) => p.header.group === 'Generated walk paths')).toBe(false);
    expect(r.warnings?.join(' ')).toMatch(/walk path/);
    // Named, room_group is the front and back_group the back: swapped from the defaults they swap the result.
    const b = await targetRooms();
    const swapped = await call(b.s, 'place_prop', { prop: 'Door', matrix, room_group: 'Mess', back_group: 'Galley' });
    expect(groups(b.doc, swapped.changed!)).toEqual({ doorway: 'Mess', lining: 'Mess', sign: 'Galley' });
    // Only room_group named: the back side still takes its default.
    const c = await targetRooms();
    const front = await call(c.s, 'place_prop', { prop: 'Door', matrix, room_group: 'Mess' });
    expect(groups(c.doc, front.changed!)).toEqual({ doorway: 'Mess', lining: 'Mess', sign: 'Mess' });
    // Placed again from the same placed props: both are listed as current.
    expect((await call(a.s, 'list_props')).text).toMatch(/placed-1: "Door" \(prop-1\).*current/);
  });

  it("an unfound side reads the same from place_prop as from core's placedRooms: the library's group, with one note", async () => {
    const lib = doorLibrary();
    writeLibrary(base, 'Props.SoH', lib);
    const key = 'prop-1';
    // The door in Mess's outer wall at x = 0 with a hull round the rooms: one side Mess, the other Outside.
    const frame = [...api.libraryOf(lib.companion as never)!.props[key]!.frame];
    const matrix = frame.map((v, i) => (i === 3 ? v - 20.75 : i === 7 ? v - 20 : v));
    const ship = async (): Promise<Awaited<ReturnType<typeof session>>> => {
      const t = await session();
      t.doc.apply(api.commandOf(api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' })) as never);
      t.doc.apply(api.commandOf(api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' })) as never);
      t.doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-1, -1, -1], [43, 17, 13])) })) as never);
      return t;
    };
    const input = { design: lib.design, companion: lib.companion, path: 'Props.SoH' } as never;
    const a = await ship();
    const rooms = api.placedRooms(a.doc.design as never, input, key, matrix as never);
    expect(rooms.unfound).toHaveLength(1);
    const r = await call(a.s, 'place_prop', { prop: 'Door', matrix });
    const side = rooms.unfound[0]!;
    const kept = (r.warnings ?? []).filter((n) => n.startsWith('No room was'));
    expect(kept).toHaveLength(1);
    expect(kept[0]).toContain(`for the ${side} of the door`);
    // The same parts, byte for byte, as core's placement with placedRooms' answer.
    const b = await ship();
    b.doc.apply(api.commandOf(api.placeProps(input, [{ prop: key, matrix: matrix as never, roomGroup: rooms.room, backGroup: rooms.back }])) as never);
    expect(Buffer.from(api.saveDesign(a.doc.design as never)).equals(Buffer.from(api.saveDesign(b.doc.design as never)))).toBe(true);
  });

  it('list_props and reload_library on a library that is gone: the props stay as last read, the reason is said once, and no step is made', async () => {
    const lib = libraryDoc();
    writeLibrary(base, 'Props.SoH', lib);
    const { s, doc } = await session();
    await call(s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    await call(s, 'place_prop', { prop: 'Table', at: [10, 0, 0] });
    rmSync(join(base, 'Props.SoH'));
    const listed = (await call(s, 'list_props')).text;
    expect(listed.match(/couldn't be read/g)?.length).toBe(1);
    expect(listed).toMatch(/placed-1: .*library missing/);
    expect(listed).toMatch(/placed-2: .*library missing/);
    const label = doc.undoLabel;
    const parts = doc.design.parts;
    const r = await call(s, 'reload_library');
    expect(rooted(r.text, base)).toContain("Couldn't read <root>/Props.SoH");
    expect(r.text).toContain('so its props stay as last read');
    expect(r.text).not.toMatch(/^Every prop is up to date/);
    expect(doc.undoLabel).toBe(label);
    expect(doc.design.parts).toBe(parts);
    // A ref the design doesn't hold is refused, by key or by path.
    expect(rooted(await refusal(call(s, 'reload_library', { library: 'lib-9' })), base)).toMatch(/places no props from "lib-9"; its libraries are lib-1 \(<root>\/Props\.SoH\)/);
    expect(await refusal(call(s, 'reload_library', { library: 'Elsewhere.SoH' }))).toMatch(/places no props from "Elsewhere\.SoH"/);
    // A design with no linked props has nothing to reload.
    const empty = await session();
    expect((await call(empty.s, 'reload_library')).text).toMatch(/places no linked props/);
  });

  it('define_prop allows null for ids in its schema, answers with the new prop key, and relocate_library says how many undo steps it made', async () => {
    const schema = find('define_prop').inputSchema.properties!.ids as { anyOf: { type: string }[] };
    expect(schema.anyOf.map((x) => x.type)).toEqual(['array', 'null']);
    const s = new Session(rootedFiles(base));
    s.projectRoot = base;
    await call(s, 'new_design', {});
    const lib = libraryDoc();
    s.attach(lib, null, { companionUnreadable: false });
    s.setBaseline(lib.design, api.allChecks(lib.design).problems);
    lib.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) })) as never);
    const made = await call(s, 'define_prop', { name: 'Stool', ids: [4] });
    const key = Object.entries(api.libraryOf(lib.companion as never)!.props).find(([, p]) => p.name === 'Stool')![0];
    expect(made.text.split('\n')[0]).toContain(`(${key} "Stool")`);
    expect((await call(s, 'define_prop', { name: 'Stool', ids: [4], prop: key })).text.split('\n')[0]).toContain(`(${key} "Stool")`);

    const t = libraryDoc();
    writeLibrary(base, 'Props.SoH', t);
    const placed = await session();
    await call(placed.s, 'place_prop', { prop: 'Table', at: [0, 0, 0] });
    writeLibrary(base, 'moved/Props.SoH', t);
    const same = await call(placed.s, 'relocate_library', { library: 'lib-1', to: 'moved/Props.SoH' });
    expect(same.text.split('\n')[0]).toContain('That took 1 undo step: Relocate Library.');
    t.apply(api.commandOf(api.setFaceAttributes(1, 'all', { texIndex: 2 })) as never);
    writeLibrary(base, 'moved2/Props.SoH', t);
    const changed = await call(placed.s, 'relocate_library', { library: 'lib-1', to: 'moved2/Props.SoH' });
    expect(changed.text.split('\n')[0]).toContain('That took 2 undo steps: Relocate Library, then Update Props.');
  });
});

describe("Drydock's furniture set", () => {
  it('is listed and placed with no library in the project, as plain parts', async () => {
    const { s, doc } = await session();
    expect((await call(s, 'list_props', { library: 'drydock:furniture' })).text).toContain("Drydock's furniture set: 24 props.");
    await call(s, 'place_prop', { prop: 'Chair', library: 'drydock:furniture' });
    expect(Object.keys(api.placedPropsOf(doc.companion as never).placed)).toEqual([]);
    expect(await refusal(call(s, 'place_prop', { prop: 'Chair', library: 'drydock:furniture', linked: true }))).toContain('plain parts');
  });
});
