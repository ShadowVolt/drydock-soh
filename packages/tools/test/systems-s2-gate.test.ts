// SPDX-License-Identifier: MIT
// Systems S2 part 1's gate (plan Task 9, Step 1, as the controller's part 1 rulings set it): the user's jobs run end to
// end through the tools a user's Claude has, on a ship this file builds, and the numbers decide. Each job works in its
// own temp folder, never in resources.
//   1. modules on parts: a bay's and the shield station's module swapped, the report changes, undo to the start and
//      redo to the end, save and reopen: every figure the same.
//   2. crew_roles before and after the helm is walled off from its crew's berth, and after the wall is undone.
//   3. a console prop and a door prop from a prop library, each placed twice: the ties stay inside each copy, the notes
//      say what each new station needs, the checks see each placed door wired as a door built in place is, and
//      crew_roles has a row for each new station in its room.
//   4. a turret's gun moved alone with move_turret_piece, then its gunner's place: the gun's pose moves with the gun
//      only, the set member nearer the gunner's place follows the gunner and the one nearer the screen stays, and undo
//      returns the bytes (Task 1c).
//   5. finalize_design on the ship with its turret and the placed props: the final copy opens and passes the check.
// The turret test (turret_sweep, fire_turret) and the fight estimate (fight_estimate), the brief's steps 4 and 5, are
// S2 part 2's: its gate adds them.
import { afterEach, describe, expect, it } from 'vitest';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { rooted } from './helpers/rooted';
import { tools } from '../src/index';
// The turret is built as the game's designer stores one, with every piece; the api builds a turret's Base state only.
import { boxFaces, decodeTurret, encodeTurret, type TurretBody } from '../../../tools/test/parts';

const T = 1_200_000;
/** The game's own walk paths, in every room: generate_walk_paths lays them in rooms Drydock keeps, and this ship's were not made as such. */
const WALK_PATHS = { edits: [{ op: 'generateWalkPaths', args: [] }] };

const roots: string[] = [];
afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true });
});
const tempRoot = (): string => {
  const r = mkdtempSync(join(tmpdir(), 'drydock-gate-s2-'));
  roots.push(r);
  return r;
};

type Answer = { text: string; warnings?: string[]; changed?: number[] };
const call = async (s: Session, name: string, input: unknown = {}): Promise<Answer> => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  // Through JSON, as a client's call arrives.
  return (await t.handler(s, JSON.parse(JSON.stringify(input)))) as Answer;
};
const open = async (root: string, file: string): Promise<Session> => {
  const s = new Session(rootedFiles(root));
  s.projectRoot = root;
  await call(s, 'open_design', { path: file });
  return s;
};
/** Everything an answer says: its text and its warnings. */
const said = (r: Answer): string => [r.text, ...(r.warnings ?? [])].join('\n');

const box = (lo: api.Vec3, hi: api.Vec3) => api.box([...lo], [...hi]);
/** A design being built: add(edit) applies it and answers the id of the part it made. */
function builder(start: api.Design): { add: (e: api.Edit) => number; design: () => api.Design; set: (d: api.Design) => void } {
  let d = start;
  return {
    add: (e) => {
      const r = api.applyEdit(d, e);
      d = r.design;
      return (r.change as { added?: readonly number[] }).added?.[0] ?? d.parts.at(-1)!.id;
    },
    design: () => d,
    set: (x) => {
      d = x;
    },
  };
}

/**
 * The turret's pieces and points: a Base on the hull's back, a Gun above it firing along +y, and the gunner 10 ft below
 * in the hull, looking at a GunnerScreen 4 ft ahead. No two points are the same.
 */
const TURRET_BODY: TurretBody = {
  current: 0,
  meshes: [
    { state: 0, faces: boxFaces([-40, 20, 40], [-36, 24, 42]) },
    { state: 1, faces: boxFaces([-38.5, 21, 42], [-37.5, 28, 43]) },
    { state: 2, faces: boxFaces([-40, 17.9, 31], [-36, 18, 34]) },
  ],
  baseAxis: [0, 0, 1], basePivot: [-38, 22, 40], basePivotMax: 1.5, basePivotMin: -1.5,
  gunAxis: [1, 0, 0], gunPivot: [-38, 22, 42.5], gunPivotMax: 0.75, gunPivotMin: -0.25, gunEmitLoc: [-38, 28, 42.5], gunEmitVec: [0, 1, 0],
  gunnerLocation: [-38, 14, 30], gunnerPosition: 2, gunnerFacing: [-38, 18, 32], gunSightLoc: [-38, 23, 43.25],
  module: 248,
};
/** Which of the turret's stored fields go with which piece (model/transform.ts TurretPiece), and which state is its shape. */
const GUN_FIELDS = ['gunAxis', 'gunPivot', 'gunPivotMax', 'gunPivotMin', 'gunEmitLoc', 'gunEmitVec', 'gunSightLoc'] as const;
const BASE_FIELDS = ['baseAxis', 'basePivot', 'basePivotMax', 'basePivotMin'] as const;
const GUNNER_FIELDS = ['gunnerLocation', 'gunnerFacing'] as const;

interface Ship {
  readonly d: api.Design;
  readonly helm: number;
  readonly navigator: number;
  readonly shield: number;
  readonly bays: readonly [number, number];
  readonly turret: number;
  /** The seat Mesh under the gunner's place, and the plate Mesh by the gunner screen: the turret's set. */
  readonly seat: number;
  readonly plate: number;
}

/**
 * A warp ship the game's checks take, in a 140 x 120 x 60 ft hull: a Bridge with the three flight stations, a sensor,
 * a shield station and two fire control stations; a crew berth 8 ft behind each flight station, so its crew walk a
 * clear straight line to it with no walk paths; and two pairs of rooms 1.5 ft apart for the door props, Mess and
 * Galley, Cabin and Hold. The turret sits on the hull's back, its seat and plate by its gunner. Modules: command and
 * control 234, sensor 263, kinetic shield 241, energy bays 252, Warp 2 drive 591, energy turret 248; volumes that
 * leave room in the hull.
 */
function builtShip(): Ship {
  const b = builder(api.newDesign('spacecraft', 'Gate S2'));
  b.add(api.addPartOfType('Hull', { faces: api.reverseFacing(box([-70, -60, -20], [70, 60, 40])) }));
  b.add(api.addRoom({ box: [[-60, -40, 0], [-10, 0, 12]] }, { name: 'Bridge' }));
  b.add(api.addRoom({ box: [[0, -40, 0], [16, -20, 12]] }, { name: 'Mess' }));
  b.add(api.addRoom({ box: [[0, -18.5, 0], [16, 1.5, 12]] }, { name: 'Galley' }));
  b.add(api.addRoom({ box: [[24, -40, 0], [40, -20, 12]] }, { name: 'Cabin' }));
  b.add(api.addRoom({ box: [[24, -18.5, 0], [40, 1.5, 12]] }, { name: 'Hold' }));
  const station = (type: string, x: number, y: number, module?: number): number =>
    b.add(api.addPartOfType(type, { at: [x, y, 2.4], facing: [0, 1, 0] }, module === undefined ? {} : { module }, { group: 'Bridge' }));
  const flight = [station('StationHelm', -55, -10, 234), station('StationNavigator', -45, -10), station('StationEngineer', -35, -10, 591)] as const;
  station('StationSensor', -25, -10, 263);
  const shield = station('StationShield', -15, -10, 241);
  const bays = [station('StationFireControl', -50, -30, 252), station('StationFireControl', -20, -30, 252)] as const;
  for (const id of flight) {
    const at = api.crewSpots(b.design(), id)[0]!.at;
    b.add(api.addPartOfType('BerthCrew', { at: [at[0], at[1] - 8, 0], facing: [0, 1, 0] }, {}, { group: 'Bridge' }));
  }
  const turret = b.add(api.addPartOfType('Turret', { faces: box([-40, 20, 40], [-36, 24, 42]) }));
  b.set({ ...b.design(), parts: b.design().parts.map((p) => (p.id === turret ? (encodeTurret(p, TURRET_BODY) as unknown as typeof p) : p)) });
  const seat = b.add(api.addPartOfType('Mesh', { faces: box([-38.5, 13.5, 28.5], [-37.5, 14.5, 29.5]) }));
  const plate = b.add(api.addPartOfType('Mesh', { faces: box([-39, 18.2, 32], [-37, 18.3, 33]) }));
  const d = api.applyEdit(b.design(), api.setDesignProperties({ props: {
    minQuality: 1, armor: 3000, skeleton: 4000, capacitor: 3000, cryoBerths: 10, fuel: 200, hold: 100, lifeSupport: 20, maneuverDrive: 5000, powerPlant: 4000,
    sensors: 100, shields: 150, bays: bays.map((partId) => ({ partId, m3: 1000 })), ftl: [{ partId: flight[2], m3: 4000 }],
  } })).design;
  return { d, helm: flight[0], navigator: flight[1], shield, bays, turret, seat, plate };
}

/** The built ship written as Ship.SoH in a fresh project folder, and opened. */
async function openedShip(): Promise<{ s: Session; root: string; ship: Ship }> {
  const root = tempRoot();
  const ship = builtShip();
  writeFileSync(join(root, 'Ship.SoH'), api.saveDesign(ship.d));
  return { s: await open(root, 'Ship.SoH'), root, ship };
}

const doc = (s: Session) => s.requireDoc('gate');
const hex = (b: Uint8Array): string => Buffer.from(b).toString('hex');
const partHex = (d: api.Design, id: number): string => hex(api.saveDesign({ ...d, parts: [api.getPart(d, id)!] }));
const settingOf = (d: api.Design, id: number, key: string): unknown => api.readSettings(api.getPart(d, id)!)[key];

/** Everything a module swap can change: the design's bytes, the companion, the report at Q125 and Q252, the crew and the volumes. */
async function snap(s: Session): Promise<{ bytes: string; companion: string; q125: string; q252: string; crew: string; volumes: unknown }> {
  const d = doc(s);
  return {
    bytes: hex(d.save()),
    companion: api.writeCompanion(d.companion),
    q125: (await call(s, 'systems_report', { quality: 125 })).text,
    q252: (await call(s, 'systems_report', { quality: 252 })).text,
    crew: (await call(s, 'list_crew_roles')).text,
    volumes: api.allocations(d.design),
  };
}

// ------------------------------------------------------------------ the prop library

/**
 * Props.SoH, a prop library of two props. "Door": a door between Fore and Aft, 1.5 ft apart, with a sign on Fore's
 * wall. "Gunnery console": a fire control station in Gunnery holding an energy bay module, the weapon service panel on
 * the wall ahead tied to it, and a lamp above it.
 */
function writeLibrary(root: string): Library {
  const b = builder(api.newDesign('spacecraft', 'Props'));
  const fore = b.add(api.addRoom({ box: [[0, 0, 0], [16, 20, 12]] }, { name: 'Fore' }));
  const aft = b.add(api.addRoom({ box: [[0, 21.5, 0], [16, 41.5, 12]] }, { name: 'Aft' }));
  b.add(api.addRoom({ box: [[40, 0, 0], [56, 16, 12]] }, { name: 'Gunnery' }));
  const station = b.add(api.addPartOfType('StationFireControl', { at: [48, 8, 2.4], facing: [0, 1, 0] }, { module: 252 }, { group: 'Gunnery' }));
  const panel = b.add(api.addPartOfType('PanelWeapon', { at: [48, 15.9, 5], facing: [0, -1, 0] }, { assoc_part: station }, { group: 'Gunnery' }));
  const lamp = b.add(api.addPartOfType('LightBulb', { at: [48, 8, 11], facing: [1, 0, 0] }, {}, { group: 'Gunnery' }));
  const lib = new api.DesignDocument(b.design() as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'gate-s2-lib', next: 1, props: {} } } as never });
  lib.apply(api.commandOf(api.addDoorBetween(fore, aft, { center: [8, 20.75, 4] })));
  const door = lib.design.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
  const had = new Set(lib.design.parts.map((p) => p.id));
  lib.apply(api.commandOf(api.addPartOfType('Mesh', { faces: box([10, 19.6, 5], [11, 19.9, 6]) }, undefined, { group: 'Fore' })));
  const sign = lib.design.parts.map((p) => p.id).find((id) => !had.has(id))!;
  lib.apply(api.commandOfCompanionEdit(api.makeProp('Door', [door, sign])));
  lib.apply(api.commandOfCompanionEdit(api.makeProp('Gunnery console', [station, panel, lamp])));
  const file = join(root, 'Props.SoH');
  writeFileSync(file, api.saveDesign(lib.design));
  writeFileSync(api.companionPathOf(file), api.writeCompanion(lib.companion));
  const props = Object.entries(api.libraryOf(lib.companion)!.props);
  const of = (name: string) => {
    const [key, p] = props.find(([, x]) => x.name === name)!;
    return { key, frame: p.frame as api.Mat4 };
  };
  return { door: of('Door'), console: of('Gunnery console') };
}
/** A prop's key, and its frame: from the prop's own coordinates to the library's. */
interface LibraryProp { readonly key: string; readonly frame: api.Mat4 }
interface Library { readonly door: LibraryProp; readonly console: LibraryProp }
/** The matrix place_prop takes to put prop `p` where the library has it, moved by `by`. */
const movedBy = (p: LibraryProp, by: api.Vec3): api.Mat4 => api.multiply(api.translation(by), p.frame);

/** The library's door at Fore/Aft moved onto Mess/Galley (pair 0) or Cabin/Hold (pair 1); its doorway center. */
const DOOR_MOVES: readonly api.Vec3[] = [[0, -40, 0], [24, -40, 0]];
const doorCenter = (i: number): api.Vec3 => [8 + DOOR_MOVES[i]![0], 20.75 + DOOR_MOVES[i]![1], 4];
/** The library's Gunnery console moved into Galley (copy 0) or Hold (copy 1). */
const CONSOLE_MOVES: readonly api.Vec3[] = [[-40, -16.5, 0], [-16, -16.5, 0]];
const CONSOLE_ROOMS = ['Galley', 'Hold'] as const;

/**
 * The problems a placed prop's door may add that a door built in place doesn't: a prop's door doesn't cut the rooms'
 * walls, so it stands in a wall with no opening, its leaf passes through the wall, and its doorway void stands outside
 * the Room parts (the prop library's ruling; core's place-props.test.ts reads them the same way). The placed consoles'
 * bays at 0 m³ and their operators with no seat are the console's own.
 */
const PROP_DOOR_ONLY = new Set(['door-wall-uncut', 'door-leaf-hits', 'void-without-room']);
const CONSOLE_ONLY = new Set(['weapon-bay-no-volume', 'skipping-detailed-analysis', 'operator-no-seat']);
const problemIds = (d: api.Design): string[] => [...new Set(api.checkDesign(d).problems.map((p) => p.id))].sort();

/** Places both props twice through place_prop, the doors first; what each placement made. */
async function placeAll(s: Session, lib: Library): Promise<{ doors: Answer[]; consoles: Answer[] }> {
  const doors: Answer[] = [];
  for (const move of DOOR_MOVES) doors.push(await call(s, 'place_prop', { prop: lib.door.key, matrix: movedBy(lib.door, move) }));
  const consoles: Answer[] = [];
  for (const move of CONSOLE_MOVES) consoles.push(await call(s, 'place_prop', { prop: lib.console.key, matrix: movedBy(lib.console, move) }));
  return { doors, consoles };
}

describe('Systems S2 part 1 gate', () => {
  it("1. a bay's and the shield's module swapped: the report changes; undo to the start, redo to the end, save and reopen: every figure the same", async () => {
    const { s, root, ship } = await openedShip();
    const other = (id: number) => {
      const pm = api.partModule(doc(s).design, id)!;
      return pm.fits.find((m) => m.cid !== pm.module)!;
    };
    const bayModule = other(ship.bays[0]);
    const shieldModule = other(ship.shield);
    const steps = [{ part: ship.bays[0], module: bayModule.cid }, { part: ship.shield, module: shieldModule.cid }];
    const states = [await snap(s)];
    for (const st of steps) {
      const r = await call(s, 'swap_module', st);
      // The answer names the report lines that change; there are some.
      expect(r.text).toMatch(/\nReport lines at Q125:\n {2}\S/);
      states.push(await snap(s));
    }
    // Each swap changed the bytes and the report, and the part holds the module asked for.
    for (let i = 1; i < states.length; i++) {
      expect(states[i]!.bytes).not.toBe(states[i - 1]!.bytes);
      expect(states[i]!.q125).not.toBe(states[i - 1]!.q125);
      expect(states[i]!.q252).not.toBe(states[i - 1]!.q252);
    }
    expect(api.partModule(doc(s).design, ship.bays[0])!.module).toBe(bayModule.cid);
    expect(api.partModule(doc(s).design, ship.shield)!.module).toBe(shieldModule.cid);
    // The other bay, and the volumes, are as they were.
    expect(api.partModule(doc(s).design, ship.bays[1])!.module).toBe(252);
    expect(states.at(-1)!.volumes).toEqual(states[0]!.volumes);
    // Crew reads the new modules.
    expect(states.at(-1)!.crew).toContain(`Fire control: part ${ship.bays[0]}, Fire Control Station in Bridge, module ${bayModule.name}`);
    expect(states.at(-1)!.crew).toContain(`Shields: part ${ship.shield}, Shield Station in Bridge, module ${shieldModule.name}`);

    // Undo step by step to the start: each undo returns the exact state before its step, one step per swap.
    for (let i = steps.length - 1; i >= 0; i--) {
      await call(s, 'undo');
      expect(await snap(s)).toEqual(states[i]);
    }
    expect((await call(s, 'undo')).text).toBe('Nothing to undo.');
    for (let i = 1; i <= steps.length; i++) {
      await call(s, 'redo');
      expect(await snap(s)).toEqual(states[i]);
    }
    expect((await call(s, 'redo')).text).toBe('Nothing to redo.');

    // Save and reopen: the modules, the volumes, both reports and the crew are the same.
    await call(s, 'save_design');
    const end = await snap(s);
    const again = await open(root, 'Ship.SoH');
    expect(api.partModule(doc(again).design, ship.bays[0])!.module).toBe(bayModule.cid);
    expect(api.partModule(doc(again).design, ship.shield)!.module).toBe(shieldModule.cid);
    expect(await snap(again)).toEqual(end);
  }, T);

  it('2. list_crew_roles: the ship flies itself; with the helm walled off from its berth it does not; a wall elsewhere and undo leave it flying', async () => {
    const { s, ship } = await openedShip();
    const before = (await call(s, 'list_crew_roles')).text;
    expect(before.split('\n')[0]).toBe('Flies itself: yes. Navigator, helm and engineer stations all have crew who can reach them.');
    expect(before).toMatch(new RegExp(`\\n {2}Helm: part ${ship.helm}, Helm Station in Bridge\\n`));
    const bytes = hex(doc(s).save());
    // The helm's crew stand 8 ft behind it, at y = -20.33; its operator place is at y = -12.33. A barrier wall across
    // the helm's side of the Bridge, between the two, and short of the navigator 10 ft along.
    await call(s, 'add_barrier_box', { min: [-60, -17, 0], max: [-50, -16, 12] });
    const walled = (await call(s, 'list_crew_roles')).text;
    expect(walled.split('\n')[0]).toBe('Flies itself: no. Every flight job has a station, but crew can not reach all of them: walk paths or a berth within reach of the station are missing.');
    // Only the summary changes: the rows are the rows they were.
    expect(walled.split('\n').slice(1)).toEqual(before.split('\n').slice(1));
    await call(s, 'undo');
    expect(hex(doc(s).save())).toBe(bytes);
    expect((await call(s, 'list_crew_roles')).text).toBe(before);
    // The same wall behind the berths blocks nobody's line.
    await call(s, 'add_barrier_box', { min: [-60, -25, 0], max: [-50, -24, 12] });
    expect((await call(s, 'list_crew_roles')).text).toBe(before);
  }, T);

  it('3. a console prop and a door prop, each placed twice: ties inside each copy, the notes, the doors wired, the crew rows', async () => {
    const { s, root } = await openedShip();
    const keys = writeLibrary(root);
    const { doors, consoles } = await placeAll(s, keys);
    const d = doc(s).design;
    const listed = (await call(s, 'list_props')).text;
    expect(listed).toContain("This design's placed props (4):");
    expect(listed.match(/, current, no overrides\./g)).toHaveLength(4);

    // Each console copy: its own station, its panel tied to that station, the notes on what the new station needs.
    const stations: number[] = [];
    for (const [i, r] of consoles.entries()) {
      expect(rooted(r.text, root).split('\n')[0]).toMatch(/^Placed prop "Gunnery console" \(prop-\d+\) from <root>\/Props\.SoH, linked: parts /);
      const made = r.changed!;
      const station = made.find((id) => api.getPart(d, id)!.type === api.PART_TYPES.StationFireControl)!;
      const panel = made.find((id) => api.getPart(d, id)!.type === api.PART_TYPES.PanelWeapon)!;
      expect(made).toHaveLength(3);
      expect(settingOf(d, panel, 'assoc_part')).toBe(station);
      expect(api.partModule(d, station)!.module).toBe(252);
      // Every part of the copy takes the room it is placed in.
      for (const id of made) expect(api.getPart(d, id)!.header.group, `copy ${i} part ${id}`).toBe(CONSOLE_ROOMS[i]);
      // The bay it brings starts at 0 m³ and the note says so; the panel's tie came with it, so no note asks for one.
      expect(said(r)).toContain(`Weapon bay ${station} from the prop "Gunnery console" has 0 m³ until you give it volume.`);
      expect(said(r)).not.toMatch(/is tied to nothing here/);
      stations.push(station);
    }
    expect(new Set(stations).size).toBe(2);

    // Each door copy: its own door, every helper tied to it, none to the other copy's door or the library's.
    const placedDoors: number[] = [];
    for (const [i, r] of doors.entries()) {
      expect(rooted(r.text, root).split('\n')[0], `door ${i}`).toMatch(/^Placed prop "Door" \(prop-\d+\) from <root>\/Props\.SoH, linked: parts /);
      const made = r.changed!;
      const door = made.find((id) => api.getPart(d, id)!.type === api.PART_TYPES.Door)!;
      const tied = made.filter((id) => id !== door && Number(settingOf(d, id, 'assoc_part') ?? 0) !== 0);
      expect(tied.length, `door ${i}`).toBeGreaterThan(0);
      for (const id of tied) expect(settingOf(d, id, 'assoc_part'), `door ${i} part ${id}`).toBe(door);
      // Its record is its own, its helpers among the parts this copy made.
      const record = api.doorRecordOf(doc(s).companion, door)!;
      for (const id of [...record.made.voids, ...record.made.paths, ...record.made.lining]) expect(made, `door ${i} helper ${id}`).toContain(id);
      placedDoors.push(door);
    }
    expect(new Set(placedDoors).size).toBe(2);

    // The checks see the placed doors wired as doors built in place are, once the walk paths are made.
    await call(s, 'apply_edits', WALK_PATHS);
    const built = await openedShip();
    const rooms = (name: string): number => doc(built.s).design.parts.find((p) => p.type === api.PART_TYPES.Room && p.header.group === name)!.id;
    for (const [i, [front, back]] of [['Mess', 'Galley'], ['Cabin', 'Hold']].entries()) {
      await call(built.s, 'add_door_to_raw_rooms', { roomA: rooms(front!), roomB: rooms(back!), at: { center: doorCenter(i) } });
    }
    await call(built.s, 'apply_edits', WALK_PATHS);
    const placed = problemIds(doc(s).design);
    const inPlace = problemIds(doc(built.s).design);
    // Every problem of the doors built in place is there; the placed copies add only what the ruling names.
    expect(inPlace.filter((id) => !placed.includes(id) && id !== 'success')).toEqual([]);
    expect(placed.filter((id) => !inPlace.includes(id) && !PROP_DOOR_ONLY.has(id) && !CONSOLE_ONLY.has(id))).toEqual([]);
    // And no placed door is left unwired: each has its walk path, tied to it, and is used.
    for (const id of placed) expect(id).not.toMatch(/^(door-no-path|door-path-untied|door-unused|door-no-open-state|door-open-no-room-void|path-|lift-)/);
    // Crew: a row for each new station, in its room, with its module.
    const crew = (await call(s, 'list_crew_roles')).text;
    for (const [i, id] of stations.entries()) expect(crew).toMatch(new RegExp(`\\n {2}Fire control: part ${id}, Fire Control Station in ${CONSOLE_ROOMS[i]}, module Energy Weapon Bay Module[;\\n]`));
    expect(crew).toContain('Bays crewed: ');
    expect(crew).toMatch(/Bays crewed: \d+ of 4\./);
  }, T);

  it("4. move_turret_piece: the gun alone, then the gunner's place; the set member by the gunner follows it, the one by the screen stays; undo returns the bytes", async () => {
    const { s, ship } = await openedShip();
    const d0 = doc(s).design;
    const start = hex(doc(s).save());
    // The set: the seat is on the gunner's side, the plate on the screen's.
    expect(api.turretSetSides(d0, ship.turret)).toEqual({ screen: [ship.plate], gunner: [ship.seat] });
    const others = (d: api.Design, but: readonly number[]): Record<number, string> =>
      Object.fromEntries(d.parts.filter((p) => !but.includes(p.id)).map((p) => [p.id, partHex(d, p.id)]));
    const othersBefore = others(d0, [ship.turret, ship.seat]);

    // The gun alone, 1 ft along x, 2 ft back and half a foot up.
    const gunBy: api.Vec3 = [1, -2, 0.5];
    const g = await call(s, 'move_turret_piece', { id: ship.turret, piece: 'gun', matrix: api.translation(gunBy) });
    expect(g.text.split('\n')[0]).toBe('move turret piece: 1 part changed.');
    const d1 = doc(s).design;
    const was = TURRET_BODY;
    const gun = decodeTurret(api.getPart(d1, ship.turret)!);
    const plus = (p: readonly number[], by: api.Vec3): number[] => p.map((x, i) => x + by[i]!);
    // The gun's points move by the offset; its directions and limits stay; every other field is as it was.
    expect(gun.gunPivot).toEqual(plus(was.gunPivot, gunBy));
    expect(gun.gunEmitLoc).toEqual(plus(was.gunEmitLoc, gunBy));
    expect(gun.gunSightLoc).toEqual(plus(was.gunSightLoc!, gunBy));
    for (const k of ['gunAxis', 'gunEmitVec', 'gunPivotMax', 'gunPivotMin'] as const) expect(gun[k], k).toEqual(was[k]);
    for (const k of [...BASE_FIELDS, ...GUNNER_FIELDS, 'module', 'gunnerPosition', 'current'] as const) expect(gun[k], k).toEqual(was[k]);
    // The Gun's shape moved; the Base and the GunnerScreen did not.
    const shape = (b: TurretBody, state: number) => b.meshes.find((m) => m.state === state)!.faces;
    expect(shape(gun, 0)).toEqual(shape(was, 0));
    expect(shape(gun, 2)).toEqual(shape(was, 2));
    expect(shape(gun, 1).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos)))).toEqual(shape(was, 1).flatMap((f) => f.tris.flatMap((t) => t.map((v) => plus(v.pos, gunBy)))));
    // No other part moved, the set included.
    expect(others(d1, [ship.turret])).toEqual(others(d0, [ship.turret]));

    // The gunner's place, 3 ft back: the gunner's points move, the seat by the gunner goes with them, the plate stays.
    const gunnerBy: api.Vec3 = [0, -3, 0];
    const p = await call(s, 'move_turret_piece', { id: ship.turret, piece: 'gunner', matrix: api.translation(gunnerBy) });
    expect(p.text.split('\n')[0]).toMatch(/^move turret piece: 2 parts changed\. Changed: parts \d+ and \d+\.$/);
    const d2 = doc(s).design;
    const moved = decodeTurret(api.getPart(d2, ship.turret)!);
    expect(moved.gunnerLocation).toEqual(plus(was.gunnerLocation, gunnerBy));
    expect(moved.gunnerFacing).toEqual(plus(was.gunnerFacing!, gunnerBy));
    for (const k of [...GUN_FIELDS, ...BASE_FIELDS] as const) expect(moved[k], k).toEqual(gun[k]);
    expect(moved.meshes).toEqual(gun.meshes);
    const corners = (dd: api.Design, id: number) => api.getPart(dd, id)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos)));
    expect(corners(d2, ship.seat)).toEqual(corners(d0, ship.seat).map((q) => plus(q, gunnerBy)));
    expect(others(d2, [ship.turret, ship.seat])).toEqual(othersBefore);
    // The set the rule gives afterward is the one it gave before.
    expect(api.turretSetSides(d2, ship.turret)).toEqual({ screen: [ship.plate], gunner: [ship.seat] });

    // Two undos: the bytes the design opened with; two redos: the bytes after the gunner's move.
    const after = hex(doc(s).save());
    await call(s, 'undo');
    expect(hex(doc(s).save())).toBe(hex(api.saveDesign(d1)));
    await call(s, 'undo');
    expect(hex(doc(s).save())).toBe(start);
    await call(s, 'redo');
    await call(s, 'redo');
    expect(hex(doc(s).save())).toBe(after);
  }, T);

  it('5. finalize_design on the ship with its turret and the placed props writes a final copy that opens and passes the check', async () => {
    const { s, root, ship } = await openedShip();
    const keys = writeLibrary(root);
    const { consoles } = await placeAll(s, keys);
    // The placed bays get volume, as their notes ask; the hull still holds every volume.
    const placedBays = consoles.map((r) => r.changed!.find((id) => api.getPart(doc(s).design, id)!.type === api.PART_TYPES.StationFireControl)!);
    await call(s, 'set_volumes', { volumes: { bays: Object.fromEntries(placedBays.map((id) => [id, 500])) } });
    const check = (await call(s, 'check')).text;
    expect(check).toMatch(/; 0 block Finalize\./);
    await call(s, 'save_design');
    const working = hex(new Uint8Array(readFileSync(join(root, 'Ship.SoH'))));
    const r = await call(s, 'finalize_design');
    expect(r.text).toMatch(/^Wrote .*Ship\.final\.SoH \([\d,]+ bytes\)\. The design itself is unchanged\./);
    expect(hex(new Uint8Array(readFileSync(join(root, 'Ship.SoH'))))).toBe(working);
    expect(existsSync(join(root, 'Ship.final.drydock.json'))).toBe(false);
    const final = api.loadDesign(new Uint8Array(readFileSync(join(root, 'Ship.final.SoH'))));
    const result = api.checkDesign(final);
    expect(result.finalizeBlocked).toBe(false);
    // The turret and every placed part are in the copy as in the design: the same pieces, modules and ties.
    const turret = decodeTurret(api.getPart(final, ship.turret)!);
    const own = decodeTurret(api.getPart(doc(s).design, ship.turret)!);
    expect(turret.module).toBe(248);
    expect(turret.meshes.map((m) => m.state)).toEqual(own.meshes.map((m) => m.state));
    for (const id of placedBays) expect(api.partModule(final, id)!.module).toBe(252);
    expect(api.allocations(final).filter((a) => placedBays.some((id) => a.key === `bay:${id}`)).map((a) => a.m3)).toEqual([500, 500]);
    expect(final.parts.length).toBeGreaterThanOrEqual(doc(s).design.parts.length);
    // Opened in a session as a person would: the check passes.
    const opened = await open(root, 'Ship.final.SoH');
    expect((await call(opened, 'check')).text).toMatch(/; 0 block Finalize\./);
  }, T);
});
