// SPDX-License-Identifier: MIT
// `soh` command line tool: info, check, paths, render, import, place, fit, roundtrip, gate (Gate1-14, and Gate13's and Gate14's renders). It calls the core's api, as the tools do (packages/tools/tsconfig.json says which core that is).
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import * as api from '@drydock-soh/core/api';
import {
  CHOICES, DOOR_STATES, GEAR_STATES, MAX_FILE_BYTES, PART_TYPES, REFERENCE_VIEWS,
  addDoor, addLandingGear, addPart, allocatedTotal, allocations, applyEdit, checkDesign, contactSheetWithNotes, deletePart,
  designProperties, doorInfo, explainProblem, facesOf, fitToReference, hullVolume, importMesh, memoryBreakdown, multiply,
  newDesign, partTypeName, pathEnds, placeKit, previewImport, readSettings, renderWithNotes, replaceGeometry, rotation,
  scaleShip, scaling, setDesignProperties, setFaceAttributes, setPaletteSlot, setPartSettings, setPartState, setVolumes,
  storedStates, transformDesign, transformParts, translation, withPngText,
  type ChangeEvent, type Design, type DesignState, type Edit, type Face, type ImportOptions, type KitPlacement,
  type MeshFormat, type Part, type ReferenceView, type RenderOptions, type ThemeColors,
  type Vec3, type ViewName,
} from '@drydock-soh/core/api';
import { displayCalculated } from './display';
import { splitSoh, withBlock } from '../companion-inside';
import { FEET_PER_METER, MAX_MEMORY_BYTES, OVER_LIMIT_BYTES, bytes, designName, designNameFrom, loadShip, packChecked, plainly, refused, rewritten } from './files';
import { gate14, type Gate14Palette } from './gate14';
import { cmdGateMax } from './gate14-max';

const HULL = PART_TYPES.Hull;
/** The omit bit in a part's header (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:2457-2460). */
const BIT_OMIT = 0x04;
const RED = { spec: 1, a: 0xffff, r: 0xffff, g: 0, b: 0, pad: 0 };

/** The angle past which an import's shading turns sharp unless --crease says otherwise: the core's own. */
const SMOOTH_CREASE_DEG = 40;
/** The state render draws a ship in when none is given. */
const PREVIEW_STATE: DesignState = { doors: 'stored', gear: 'extended', canUnlockDoors: true };

/** Bounding box of every vertex of every Hull part's faces. */
export function hullBounds(d: Design): { min: Vec3; max: Vec3 } {
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (const p of d.parts) {
    if (p.type !== HULL) continue;
    for (const f of p.faces) {
      for (const t of f.tris) {
        for (const v of t) {
          for (let i = 0; i < 3; i++) {
            if (v.pos[i]! < min[i]!) min[i] = v.pos[i]!;
            if (v.pos[i]! > max[i]!) max[i] = v.pos[i]!;
          }
        }
      }
    }
  }
  if (!Number.isFinite(min[0])) throw new Error('design has no Hull geometry');
  return { min, max };
}

/** A design under edits, one after another; what refuses one is said in the edit's own words. */
class Steps {
  constructor(public design: Design) {}
  apply(e: Edit): ChangeEvent {
    const r = plainly(['applyEdit', e.op], () => applyEdit(this.design, e));
    this.design = r.design;
    return r.change;
  }
}

/** The lowest id no part has, from 1. */
function nextPartId(d: Design): number {
  const used = new Set(d.parts.map((p) => p.id));
  let id = 1;
  while (used.has(id)) id++;
  return id;
}

/** A Mesh part of `faces`, with the header of `template` but its bits, at the part version the game writes. */
const meshPart = (d: Design, faces: readonly Face[], template: Part): Part => ({
  id: nextPartId(d), type: PART_TYPES.Mesh, header: { ...template.header, bits: 0, version: 0x11, longBits: true }, kind: 'list',
  faces, suffix: new Uint8Array(0), body: null,
}) as Part;

/** What the game's Design Properties dialog shows of a spacecraft; null when its properties can't be read. */
function properties(d: Design): ReturnType<typeof designProperties> | null {
  try {
    return designProperties(d);
  } catch (e) {
    if (refused(e)) return null;
    throw e;
  }
}

const CONSOLE_HELM = PART_TYPES.ConsoleHelm;
const ROOM = PART_TYPES.Room;

/** Scout edited through the api: every kind of edit the commands offer, in one file. */
function makeGate5(scout: Design): Design {
  const doc = new Steps(scout);
  const room = doc.design.parts.find((p) => p.type === ROOM);
  if (!room) throw new Error('Gate5 needs a Room part, and this design has none');
  const helm = doc.design.parts.find((p) => p.type === CONSOLE_HELM);
  if (!helm) throw new Error('Gate5 needs a ConsoleHelm part, and this design has none');
  const hulls = doc.design.parts.filter((p) => p.type === HULL);
  if (!hulls.length) throw new Error('Gate5 needs a Hull part, and this design has none');
  const hold = properties(doc.design) && allocations(doc.design).find((a) => a.key === 'hold')?.m3;
  if (typeof hold !== 'number') throw new Error('Gate5 needs a spacecraft design with readable properties');

  doc.apply(setDesignProperties({ name: 'Gate5 Edits', description: 'Made by Drydock-SoH' }));
  doc.apply(setPaletteSlot(2, { texLibId: 3, image: null, imageName: null }));
  // The largest Hull part (most faces; the lowest id on a tie) shows slot 2.
  const big = hulls.reduce((a, b) => (b.faces.length > a.faces.length || (b.faces.length === a.faces.length && b.id < a.id) ? b : a));
  doc.apply(setFaceAttributes(big.id, 'all', { texIndex: 2 }));
  const n = CHOICES.light!.length;
  doc.apply(setPartSettings(room.id, { light: (Number(readSettings(room).light) + 1) % n }));
  doc.apply(transformParts([helm.id], translation([5, 0, 0])));
  doc.apply(setDesignProperties({ props: { hold: hold + 100 } }));
  const hb = hullBounds(doc.design);
  const cx = (hb.min[0] + hb.max[0]) / 2;
  const cy = (hb.min[1] + hb.max[1]) / 2;
  const z0 = hb.max[2] + 20;
  const template = hulls[0]!;
  doc.apply(addPart(meshPart(doc.design, api.box([cx - 5, cy - 5, z0], [cx + 5, cy + 5, z0 + 10]), template)));
  return doc.design;
}

const ROOM_VOID = PART_TYPES.RoomVoid;
/** Scout's corridor room void (between the airlock and the bridge) and the bridge room void, walk path 46 runs through both. */
const CORRIDOR_VOID = 21;
const BRIDGE_VOID = 20;
const EPS_FT = 1e-6;

const cornersOf = (p: Part): Vec3[] => p.faces.flatMap((f) => f.tris.flat().map((v) => v.pos));

/** A room void of `d` by id, checked to be one; `gate` names the gate file in the error. */
function roomVoidOf(d: Design, id: number, gate: string): Part {
  const p = d.parts.find((q) => q.id === id);
  if (!p || p.type !== ROOM_VOID || p.kind !== 'list' || !p.faces.length) {
    throw new Error(`${gate} needs Scout's room void ${id}, and this design has none`);
  }
  return p;
}

/** The faces with every vertex coordinate `axis` equal to `from` moved to `to`. */
function moveCorners(faces: readonly Face[], axis: 0 | 1 | 2, from: number, to: number): Face[] {
  return faces.map((f) => ({
    ...f,
    tris: f.tris.map((t) =>
      t.map((v) => (Math.abs(v.pos[axis] - from) <= EPS_FT ? { ...v, pos: v.pos.map((x, i) => (i === axis ? to : x)) as unknown as Vec3 } : v)),
    ),
  }));
}

/**
 * Gate6: Scout's corridor room void grown on +x until it pokes 3 ft through the corridor's starboard wall (the Room
 * part's nearest wall beyond the void, 1 m from the centre line), into the gap between the room and the hull.
 */
function makeGate6(scout: Design): Design {
  const doc = new Steps(scout);
  const v = roomVoidOf(doc.design, CORRIDOR_VOID, 'Gate6');
  const room = doc.design.parts.find((p) => p.type === ROOM);
  if (!room) throw new Error('Gate6 needs a Room part, and this design has none');
  const vs = cornersOf(v);
  const xmax = Math.max(...vs.map((c) => c[0]));
  const [ylo, yhi] = [Math.min(...vs.map((c) => c[1])), Math.max(...vs.map((c) => c[1]))];
  // The room's wall beyond the void: the nearest room corner further out on +x, level with the void.
  const wall = Math.min(...cornersOf(room).filter((c) => c[1] >= ylo && c[1] <= yhi && c[0] > xmax + EPS_FT).map((c) => c[0]));
  if (!Number.isFinite(wall)) throw new Error("Gate6 can't find the room wall beyond the corridor void");
  doc.apply(setDesignProperties({ name: 'Gate6 Void Past Wall' }));
  doc.apply(replaceGeometry(v.id, moveCorners(v.faces, 0, xmax, wall + 3)));
  return doc.design;
}

/** Gate7: Scout's corridor room void shortened on +y so it ends 2 ft short of the bridge void, across walk path 46. */
function makeGate7(scout: Design): Design {
  const doc = new Steps(scout);
  const v = roomVoidOf(doc.design, CORRIDOR_VOID, 'Gate7');
  const bridge = roomVoidOf(doc.design, BRIDGE_VOID, 'Gate7');
  const ymax = Math.max(...cornersOf(v).map((c) => c[1]));
  const bridgeStart = Math.min(...cornersOf(bridge).map((c) => c[1]));
  doc.apply(setDesignProperties({ name: 'Gate7 Void Gap' }));
  doc.apply(replaceGeometry(v.id, moveCorners(v.faces, 1, ymax, bridgeStart - 2)));
  return doc.design;
}

/** Gate8: Scout's corridor room void with its starboard (+x) wall face removed. */
function makeGate8(scout: Design): Design {
  const doc = new Steps(scout);
  const v = roomVoidOf(doc.design, CORRIDOR_VOID, 'Gate8');
  const xmax = Math.max(...cornersOf(v).map((c) => c[0]));
  const side = v.faces.findIndex((f) => f.tris.flat().every((c) => Math.abs(c.pos[0] - xmax) <= EPS_FT));
  if (side < 0) throw new Error("Gate8 can't find the corridor void's starboard wall face");
  doc.apply(setDesignProperties({ name: 'Gate8 Void Open' }));
  doc.apply(replaceGeometry(v.id, v.faces.filter((_, i) => i !== side)));
  return doc.design;
}

const DOOR = PART_TYPES.Door;
const LANDING_GEAR = PART_TYPES.LandingGear;
/** Scout's airlock door (the hull door at the aft end of the corridor) and the walk path through it. */
const SCOUT_DOOR = 7;
const SCOUT_DOOR_PATH = 47;

/** The id of the one part a command added. */
function addedId(change: ChangeEvent): number {
  if (change.kind !== 'parts' || change.added?.length !== 1) throw new Error('expected the command to add one part');
  return change.added[0]!;
}

/**
 * Gate9: Scout's door 7 deleted and rebuilt with addDoor from its Closed-state faces, its switches, access, stop,
 * bits and group. Every part tied to door 7 is tied to the new door; the walk path through it to the new Open state.
 */
function makeGate9(scout: Design): Design {
  const doc = new Steps(scout);
  const old = doc.design.parts.find((p) => p.id === SCOUT_DOOR);
  if (!old || old.type !== DOOR) throw new Error(`Gate9 needs Scout's door ${SCOUT_DOOR}, and this design has none`);
  const path = doc.design.parts.find((p) => p.id === SCOUT_DOOR_PATH);
  if (!path || path.type !== PATH_WALK || Number(readSettings(path).assoc_part) !== SCOUT_DOOR) {
    throw new Error(`Gate9 needs Scout's walk path ${SCOUT_DOOR_PATH} through door ${SCOUT_DOOR}, and this design has none`);
  }
  const stored = storedStates(doc.design, SCOUT_DOOR)?.states.find((m) => m.state === DOOR_STATES.Closed);
  if (!stored || stored.empty) throw new Error(`Gate9 needs door ${SCOUT_DOOR}'s Closed state faces, and it has none`);
  doc.apply(setDesignProperties({ name: 'Gate9 Door Rebuilt' }));
  const info = doorInfo(doc.design, SCOUT_DOOR)!, set = readSettings(old);
  const id = addedId(
    doc.apply(
      addDoor(facesOf(doc.design, SCOUT_DOOR, DOOR_STATES.Closed), {
        group: old.header.group ?? undefined,
        switch1: info.switches[0] ?? undefined,
        switch2: info.switches[1] ?? undefined,
        access: info.access,
        stop: String(set.door_stop ?? ''),
        // m_DoorBits (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4496-4498).
        doorBits: (set.door_locked ? 1 : 0) | (set.door_remote_ship ? 2 : 0) | (set.door_remote_vehicle ? 4 : 0),
      }),
    ),
  );
  const tied = doc.design.parts.filter(
    (p) => p.id !== SCOUT_DOOR_PATH && Number(readSettings(p).assoc_part ?? 0) === SCOUT_DOOR,
  );
  for (const p of tied) doc.apply(setPartSettings(p.id, { assoc_part: id }));
  doc.apply(setPartSettings(SCOUT_DOOR_PATH, { assoc_part: id, assoc_state: DOOR_STATES.Open }));
  doc.apply(deletePart(SCOUT_DOOR));
  return doc.design;
}

/**
 * Gate10: all of Scout mirrored across x (starboard and port swapped). The game measures the hull in a voxel grid that
 * doesn't mirror with it: Scout's 1,376 m³ comes out at 1,367 m³ mirrored, and its volumes fill the 1,376, so Drydock's
 * Finalize would refuse it. The extra comes off the sensors: the game's own fit (no framework to give) would take some
 * from the capacitor too, which then can't engage the FTL drive, a warning Scout doesn't have.
 */
function makeGate10(scout: Design): Design {
  const doc = new Steps(scout);
  doc.apply(setDesignProperties({ name: 'Gate10 Mirrored' }));
  doc.apply(transformDesign(scaling([-1, 1, 1])));
  const v = hullVolume(doc.design);
  const over = v === null ? 0 : allocatedTotal(allocations(doc.design)) - v;
  if (over > 0) {
    const sensors = allocations(doc.design).find((a) => a.key === 'sensors')!.m3;
    doc.apply(setVolumes([{ key: 'sensors', m3: sensors - over }], { rebalance: false }));
  }
  return doc.design;
}

/**
 * Gate11: the gear ship's landing gear with the lowest id deleted and rebuilt with addLandingGear from its Extended
 * faces and its group. Scout has no landing gear, so this one is built from another ship (SeledonShipMilitary).
 *
 * New gear is Retracted, as Make Landing Gear leaves it, and its Retracted state has no faces. Finalize keeps a gear
 * in its stored state, and gear with no faces touches nothing, so Finalize would report "Landing Gear N is separate
 * from the hull" (the source ship does too with that gear retracted). The rebuilt gear is therefore stored in the
 * state the old one was saved in, as a designer user would set it with the gear control before saving.
 */
function makeGate11(ship: Design): Design {
  const doc = new Steps(ship);
  const gears = doc.design.parts.filter((p) => p.type === LANDING_GEAR);
  if (!gears.length) throw new Error('Gate11 needs a design with landing gear, and this one has none');
  const old = gears.reduce((a, b) => (b.id < a.id ? b : a));
  const was = storedStates(doc.design, old.id);
  const extended = was?.states.find((m) => m.state === GEAR_STATES.Extended);
  if (!was || !extended || extended.empty) throw new Error(`Gate11 needs landing gear ${old.id}'s Extended state faces, and it has none`);
  doc.apply(setDesignProperties({ name: 'Gate11 Gear Rebuilt' }));
  const id = addedId(doc.apply(addLandingGear(facesOf(doc.design, old.id, GEAR_STATES.Extended), { group: old.header.group ?? undefined })));
  doc.apply(setPartState(id, was.current));
  doc.apply(deletePart(old.id));
  return doc.design;
}

const GATE12_SCALE = 1.25;

/**
 * Gate12: all of Scout scaled x1.25 with scaleShip. The volume allocations are design properties in m³ that don't
 * scale with the parts, so scaleShip scales every one (the FTL drives, bays, armour and skeleton too) by 1.25³, rounded
 * up; otherwise the bigger hull fails Finalize.
 */
function makeGate12(scout: Design): Design {
  const doc = new Steps(scout);
  if (!properties(doc.design)) throw new Error('Gate12 needs a spacecraft design with readable properties');
  doc.apply(setDesignProperties({ name: 'Gate12 Scaled' }));
  doc.apply(scaleShip(GATE12_SCALE));
  return doc.design;
}

/** The gate designs; Gate4 only with `sample`, Gate11 only with `gearShip` (a design with landing gear). */
export function makeGateDesigns(
  scout: Design,
  sample?: string,
  gearShip?: Design,
): { file: string; design: Design }[] {
  const out: { file: string; design: Design }[] = [];

  out.push({ file: 'Gate1-Resave.SoH', design: { ...scout, name: 'Gate1 Resave' } });

  const hb = hullBounds(scout);
  const cx = (hb.min[0] + hb.max[0]) / 2;
  const cy = (hb.min[1] + hb.max[1]) / 2;
  const z0 = hb.max[2] + 20;
  const box = meshPart(scout, api.box([cx - 10, cy - 10, z0], [cx + 10, cy + 10, z0 + 20]), scout.parts.find((p) => p.type === HULL)!);
  out.push({ file: 'Gate2-Box.SoH', design: { ...scout, name: 'Gate2 Box', parts: [...scout.parts, box] } });

  const g3 = new Steps({ ...scout, name: 'Gate3 Paint' });
  for (const p of scout.parts) if (p.type === HULL && p.faces.length) g3.apply(setFaceAttributes(p.id, 'all', { paint: RED }));
  out.push({ file: 'Gate3-Paint.SoH', design: g3.design });

  if (sample) {
    out.push({ file: 'Gate4-SampleResave.SoH', design: { ...loadShip(sample), name: 'Gate4 Sample Resave' } });
  }

  out.push({ file: 'Gate5-Edits.SoH', design: makeGate5(scout) });
  out.push({ file: 'Gate6-VoidPastWall.SoH', design: makeGate6(scout) });
  out.push({ file: 'Gate7-VoidGap.SoH', design: makeGate7(scout) });
  out.push({ file: 'Gate8-VoidOpen.SoH', design: makeGate8(scout) });
  out.push({ file: 'Gate9-DoorRebuilt.SoH', design: makeGate9(scout) });
  out.push({ file: 'Gate10-Mirrored.SoH', design: makeGate10(scout) });
  if (gearShip) out.push({ file: 'Gate11-GearRebuilt.SoH', design: makeGate11(gearShip) });
  out.push({ file: 'Gate12-Scaled.SoH', design: makeGate12(scout) });
  return out;
}

/**
 * Gate13: a two-room shuttle built from an empty spacecraft design through the curated api alone, as Claude would build
 * one. x is starboard, y forward, z up, in feet. One hull part: a box body (y -1 to 25) and a nose (y 25 to 40) whose
 * top slopes down to the front; inside, a Cabin (y 0 to 24, 10 ft high) and a Cockpit under the nose (y 24 to 36), its
 * ceiling sloping from 10 ft at the Cabin door to 7.5 ft at the front (low headroom there is a note, not a warning).
 * A door joins the rooms, a hull door opens the Cabin's port side, and three legs of landing gear stand under the hull.
 * The volume allocations are the least that pass Finalize with room to spare.
 */
export function makeGate13(): Design {
  let d = api.newDesign('spacecraft', 'Gate13 Shuttle');
  const step = (e: api.Edit): void => {
    d = api.applyEdit(d, e).design;
  };
  const T = api.PART_TYPES;
  // The hull: one closed part, the side profile (y, z) swept across x, so no hull face stands inside a room (an open door
  // would show it as a wall): the box body to y 25, the chin to y 40, and the cap sloping down to the front.
  step(api.addPartOfType('Hull', { faces: api.extrude([[-1, -1], [40, -1], [40, 7], [25, 11], [-1, 11]], -8, 8, 'x') }, {}, { group: 'Body' }));
  // The movie set, inside the hull: the Cabin, and the Cockpit with its ceiling z = 15 - 2.5/12 y (10 ft at y 24).
  step(api.addRoom({ box: [[-7, 0, 0], [7, 24, 10]] }, { name: 'Cabin' }));
  step(api.addRoom({ footprint: [[-7, 24], [7, 24], [7, 36], [-7, 36]], floor: 0, ceiling: { z: 15, slopeX: 0, slopeY: -2.5 / 12 } }, { name: 'Cockpit' }));
  const room = (g: string): number => d.parts.find((p) => p.type === T.Room && p.header.group === g)!.id;
  const body = d.parts.find((p) => p.type === T.Hull && p.header.group === 'Body')!.id;
  step(api.addDoorBetween(room('Cabin'), room('Cockpit'), { center: [0, 24, 4] }, { texIndex: 1 }));
  step(api.addDoorBetween(room('Cabin'), body, { center: [-7, 12, 4] }, { hull: true, texIndex: 1 }));
  // Landing gear: two legs aft, one forward, each touching the hull's underside; new gear is saved Retracted, so extend it.
  for (const [x, y] of [[-4, 4], [4, 4], [0, 32]] as const) step(api.addLandingGear(api.box([x - 1, y - 1, -3], [x + 1, y + 1, -1])));
  for (const g of d.parts.filter((p) => p.type === T.LandingGear)) step(api.setPartState(g.id, api.GEAR_STATES.Extended));
  // Consoles, as Scout's bridge has them: floor spots, each the archive's 1 by 1.7 m, where the game stands a console
  // model with its chair. The helm and navigator face the nose side by side, the engineer faces port beside the door;
  // the transporter console and the berths are in the Cabin.
  const consoleAt = (type: string, at: api.Vec3, facing: api.Vec3, group: string): void =>
    step(api.addPartOfType(type, { at, facing }, {}, { group }));
  consoleAt('ConsoleHelm', [-2, 32.2, 0], [0, 1, 0], 'Cockpit');
  consoleAt('ConsoleNavigator', [2, 32.2, 0], [0, 1, 0], 'Cockpit');
  consoleAt('ConsoleEngineer', [-3.4, 27.6, 0], [-1, 0, 0], 'Cockpit');
  consoleAt('ConsoleTransporter', [4.5, 4, 0], [0, 1, 0], 'Cabin');
  step(api.addPartOfType('BerthCapt', { at: [-3.6, 18, 0], facing: [1, 0, 0] }, {}, { group: 'Cabin' }));
  step(api.addPartOfType('BerthOfficer', { at: [3.6, 18, 0], facing: [-1, 0, 0] }, {}, { group: 'Cabin' }));
  // Four crew berths, one for each crew console (the game counts the transporter too, and only crew berths against them).
  for (const [x, y, f] of [[-3.6, 3, 1], [-3.6, 8, 1], [3.6, 10, -1], [3.6, 14, -1]] as const) step(api.addPartOfType('BerthCrew', { at: [x, y, 0], facing: [f, 0, 0] }, {}, { group: 'Cabin' }));
  step(api.setDesignProperties({
    description: 'Made by Drydock-SoH through its api',
    // No FTL drive, so a Spaceship: a Starship needs one (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578).
    structure: 'Spaceship',
    props: { maneuverDrive: 20, powerPlant: 10, capacitor: 5, fuel: 10, lifeSupport: 10 },
  }));
  step(api.generateWalkPaths());
  return d;
}

/** Gate13's four PNG views, written next to the gate files: three outside views, and a cutaway with the voids and paths. */
export const GATE13_RENDERS: readonly { file: string; opts: api.RenderOptions }[] = Object.freeze([
  { file: 'Gate13-Shuttle-three-quarter.png', opts: { view: 'three-quarter' } },
  { file: 'Gate13-Shuttle-front.png', opts: { view: 'front' } },
  { file: 'Gate13-Shuttle-top.png', opts: { view: 'top', cutaway: true, overlays: ['voids'] } },
  { file: 'Gate13-Shuttle-cutaway.png', opts: { view: 'three-quarter', cutaway: true, overlays: ['voids', 'paths'] } },
]);

/**
 * Gate14: a detailed, textured small shuttle in the Starfleet style (registry "DS-14", an original design), built
 * through the curated api alone: a lofted hull with rounded corners, a raked windscreen and a narrower aft; nacelle
 * pods on swept pylons with lit grilles and bussard caps; an impulse glow; aztec plating, lit window rows, a mirrored
 * marking layer and greebles outside; a Cabin and a Cockpit inside with generated walls, decks and self-lit ceilings,
 * light strips, LCARS screens on Mesh desks, station quads leaned back 17 degrees and set dressing in each room's
 * group. Every texture is generated and placed by planPalette (see gate14.ts).
 */
export function makeGate14(): Design {
  return gate14().design;
}

/** What planPalette reported for Gate14: slots used and the palette's memory and compressed shares. */
export function gate14Palette(): Gate14Palette {
  return gate14().palette;
}

/** Gate14's five PNG views: four of the outside, and a cutaway of the inside. */
export const GATE14_RENDERS: readonly { file: string; opts: api.RenderOptions }[] = Object.freeze([
  { file: 'Gate14-Shuttle-three-quarter.png', opts: { view: 'three-quarter' } },
  { file: 'Gate14-Shuttle-rear.png', opts: { view: 'three-quarter-rear' } },
  { file: 'Gate14-Shuttle-port.png', opts: { view: 'left' } },
  { file: 'Gate14-Shuttle-top.png', opts: { view: 'top' } },
  { file: 'Gate14-Shuttle-cutaway.png', opts: { view: 'three-quarter', cutaway: true } },
]);

function walk(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir).sort()) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...walk(p));
    else if (name.toLowerCase().endsWith('.soh')) out.push(p);
  }
  return out;
}

function cmdInfo(file: string): number {
  const blob = bytes(file);
  const d = loadShip(file, blob);
  const counts = new Map<string, number>();
  for (const p of d.parts) counts.set(partTypeName(p.type), (counts.get(partTypeName(p.type)) ?? 0) + 1);
  console.log(`type:          ${d.designType === 1 ? 'spacecraft' : 'building'}`);
  console.log(`name:          ${d.name ?? '(none)'}`);
  // What the game's Design Properties dialog shows (designProperties); a value it can't show is printed as its number.
  const f = properties(d);
  if (f) {
    console.log(`structure:     ${f.structure}`);
    console.log(`streamlining:  ${f.streamlining}`);
    console.log(`description:   ${f.description === '' ? '(none)' : f.description.split('\n').join('\n               ')}`);
  }
  console.log(`file version:  ${blob[1]}`);
  console.log(`design version: ${d.verState >> 4}`);
  console.log(`type version:  ${d.typeVersion}`);
  console.log(`state:         ${d.verState & 0x0f}`);
  console.log(`parts:         ${d.parts.length}`);
  for (const [n, c] of [...counts].sort()) console.log(`  ${n}: ${c}`);
  return 0;
}

function cmdRoundtrip(dir: string): number {
  let ok = 0;
  let bad = 0;
  for (const f of walk(dir)) {
    let res: string;
    try {
      const { was: payload, is: re } = rewritten(bytes(f));
      let off = -1;
      const n = Math.min(re.length, payload.length);
      for (let i = 0; i < n; i++) {
        if (re[i] !== payload[i]) { off = i; break; }
      }
      if (off < 0 && re.length !== payload.length) off = n;
      res = off < 0 ? 'OK' : `DIFF @${off}`;
    } catch (e) {
      res = `ERR ${e instanceof Error ? e.message : String(e)}`;
    }
    if (res === 'OK') ok++;
    else bad++;
    console.log(`${res}  ${f}`);
  }
  console.log(`${ok} OK, ${bad} not OK`);
  return bad ? 1 : 0;
}

const fmtPoint = (p: readonly number[]): string => `(${p.map((x) => (Math.round(x * 10) / 10 + 0).toFixed(1)).join(', ')})`;

/** `soh check [--shape] <file>`: with --shape, the shape notes too (CheckOptions.shapeNotes). */
function cmdCheck(file: string, shapeNotes = false): number {
  const d = loadShip(file);
  const res = checkDesign(d, { shapeNotes });
  console.log(`design:   ${d.name ?? '(none)'}`);
  if (res.report === null) {
    console.log('NOT CHECKED: ship checks did not run on this design.');
  } else {
    const missing = res.notCheckable.filter((n) => n.blocksFinalize).length;
    let verdict = 'not blocked';
    if (res.finalizeBlocked) verdict = 'BLOCKED (at least one problem stops finalizing)';
    else if (!res.complete) {
      verdict =
        `not blocked by the checks run here; ${missing} check${missing === 1 ? '' : 's'} that can block could not ` +
        'run (see below)';
    }
    console.log(`Finalize: ${verdict}`);
    console.log('');
    if (!res.problems.length) console.log('no problems');
    for (const sev of ['error', 'warning', 'note'] as const) {
      const ps = res.problems.filter((p) => p.severity === sev);
      if (!ps.length) continue;
      console.log(`${sev.toUpperCase()} (${ps.length})`);
      for (const p of ps) {
        const lines = explainProblem(p).split('\n');
        const hidden = p.source === 'game' && !p.shownByGame ? ' (the game stops before showing this)' : '';
        const tag = `[${p.source}] ${lines[0]}${hidden}`;
        console.log(`  ${tag}`);
        for (const l of lines.slice(1)) console.log(`      ${l}`);
        if (p.source === 'designer') {
          // Where it is: the parts, then the first three points (feet) and how many more there are.
          if (p.parts.length) console.log(`      Parts: ${p.parts.join(', ')}`);
          const pts = p.points ?? [];
          if (pts.length) {
            const more = pts.length > 3 ? ` (and ${pts.length - 3} more)` : '';
            console.log(`      At: ${pts.slice(0, 3).map(fmtPoint).join(', ')} ft${more}`);
          }
        }
      }
    }
  }
  if (res.calculated && res.report) {
    console.log('');
    console.log("Calculated values, in the game's units and rounding");
    for (const v of displayCalculated(d, res.calculated, res.report)) console.log(`  ${v.label}: ${v.text}`);
  }
  console.log('');
  console.log('Not checked here');
  for (const n of res.notCheckable) console.log(`  ${n.id}: ${n.reason}${n.blocksFinalize ? ' (can block finalize)' : ''}`);
  return 0;
}

const PATH_WALK = PART_TYPES.PathWalk;
const PATH_LADDER = PART_TYPES.PathLadder;
const fmtMeters = (p: readonly number[]): string => `(${p.map((x) => (Math.round((x / FEET_PER_METER) * 100) / 100 + 0).toFixed(2)).join(', ')})`;

/** Every walk and ladder path the game holds: its ends in feet and metres, and the part and state it is tied to. */
function cmdPaths(file: string): number {
  const d = loadShip(file);
  console.log(`design:   ${d.name ?? '(none)'}`);
  // Of parts with one id the game holds the last in the file.
  const held = new Map(d.parts.map((p) => [p.id, p]));
  for (const p of d.parts) {
    if (held.get(p.id) !== p || (p.type !== PATH_WALK && p.type !== PATH_LADDER)) continue;
    const ends = pathEnds(d, p.id);
    const kind = p.type === PATH_WALK ? 'walk' : 'ladder';
    if (!ends) {
      console.log(`  ${kind} path ${p.id}: can't be read`);
      continue;
    }
    const s = readSettings(p);
    const tie = Number(s.assoc_part ?? 0) ? `, tied to part ${s.assoc_part} state ${s.assoc_state}` : '';
    console.log(`  ${kind} path ${p.id}: ${fmtPoint(ends[0])} to ${fmtPoint(ends[1])} ft = ${fmtMeters(ends[0])} to ${fmtMeters(ends[1])} m${tie}`);
  }
  return 0;
}

/** Gate11's default gear ship: SeledonShipMilitary, the only archive spacecraft with landing gear, in ../Pirates. */
const defaultGearShip = (scoutPath: string): string =>
  join(dirname(resolve(scoutPath)), '..', 'Pirates', 'SeledonShipMilitary.SoH');

function cmdGate(scoutPath: string, outDir: string, sample?: string, gear?: string): number {
  const gearPath = gear ?? defaultGearShip(scoutPath);
  if (!existsSync(gearPath)) {
    throw new Error(`Gate11 needs a spacecraft with landing gear, and ${gearPath} is not there; pass --gear <file>`);
  }
  const gates = makeGateDesigns(loadShip(scoutPath), sample, loadShip(gearPath));
  const shuttle = makeGate13();
  gates.push({ file: 'Gate13-Shuttle.SoH', design: shuttle });
  const packed = gates.map((g) => ({ file: g.file, blob: packChecked(g.design) }));
  const notes = new Set<string>();
  /** A render's file, its notes kept for printing. */
  const drawn = (file: string, d: Parameters<typeof api.render>[0], o: Parameters<typeof api.render>[1]) => {
    const { png, notes: said } = api.renderWithNotes(d, o);
    for (const n of said) notes.add(`${file}: ${n}`);
    return { file, blob: png };
  };
  const pngs = GATE13_RENDERS.map((r) => drawn(r.file, shuttle, r.opts));
  const built = gate14(), g14 = built.design;
  for (const n of built.palette.notes) notes.add(`Gate14-Shuttle.SoH: ${n}`);
  packed.push({ file: 'Gate14-Shuttle.SoH', blob: packChecked(g14) });
  pngs.push(...GATE14_RENDERS.map((r) => drawn(r.file, g14, { size: 1024, ...r.opts })));
  mkdirSync(outDir, { recursive: true });
  for (const p of [...packed, ...pngs]) {
    writeFileSync(join(outDir, p.file), p.blob);
    console.log(`wrote ${join(outDir, p.file)} (${p.blob.length} bytes)`);
  }
  for (const n of notes) console.log(`note: ${n}`);
  return 0;
}

const RENDER_USAGE =
  'render <file> <out.png> [--view v[,v...] | --eye x,y,z --target x,y,z] [--cutaway] [--overlays voids,paths,problems] [--size n] [--no-labels] ' +
  '[--look preview|edit|flight] [--background light|dark] [--textures full|flat] [--per-pixel] [--room-light on|off] [--no-outlines] ' +
  '[--empire name] [--flag file.png] [--single-user-empire] [--theme name=r,g,b]... [--doors open|closed|stored] [--gear extended|retracted|stored] [--door id=open|closed|0-14]... ' +
  '[--for-library]';

/**
 * `soh render` (RENDER_USAGE): one view, a camera's, or a contact sheet when several views are named. Each option is the
 * RenderOptions one of its name; the values are checked by the renderer, as any caller's are. --for-library writes the
 * design file's SHA-256 into the PNG (tEXt `drydock-soh-sha256`), so the library hook can tell the picture was made from
 * that file.
 */
function cmdRender(args: string[]): number {
  const pos: string[] = [];
  const o: { -readonly [K in keyof RenderOptions]: RenderOptions[K] } = { cutaway: false, labels: true };
  let views = ['three-quarter'], eye: Vec3 | null = null, target: Vec3 | null = null, forLibrary = false;
  const theme: Record<string, Vec3> = {}, doors: Record<string, 'open' | 'closed' | number> = {};
  const state: { doors?: string; gear?: string } = {}, empire: { name?: string; flag?: Uint8Array } = {};
  const point = (flag: string, v: string): Vec3 => {
    const p = v.split(',').map((x) => (x.trim() === '' ? NaN : Number(x)));
    if (p.length !== 3 || !p.every(Number.isFinite)) throw new Error(`${flag} is x,y,z in feet, not ${v}`);
    return p as unknown as Vec3;
  };
  const oneOf = (flag: string, v: string, of: readonly string[]): string => {
    if (!of.includes(v)) throw new Error(`${flag} is ${of.join(' or ')}, not ${v}`);
    return v;
  };
  const pair = (flag: string, v: string): [string, string] => {
    const at = v.indexOf('=');
    if (at < 1 || at === v.length - 1) throw new Error(`${flag} is name=value, not ${v}`);
    return [v.slice(0, at), v.slice(at + 1)];
  };
  const valued: Record<string, (v: string) => void> = {
    '--view': (v) => void (views = v.split(',')),
    '--eye': (v) => void (eye = point('--eye', v)),
    '--target': (v) => void (target = point('--target', v)),
    '--overlays': (v) => void (o.overlays = v.split(',') as RenderOptions['overlays']),
    '--size': (v) => void (o.size = Number(v)),
    '--look': (v) => void (o.look = oneOf('--look', v, ['preview', 'edit', 'flight']) as RenderOptions['look']),
    '--background': (v) => void (o.background = oneOf('--background', v, ['light', 'dark']) as 'light' | 'dark'),
    '--textures': (v) => void (o.textures = oneOf('--textures', v, ['full', 'flat']) as 'full' | 'flat'),
    '--room-light': (v) => void (o.roomLight = oneOf('--room-light', v, ['on', 'off']) === 'on'),
    '--empire': (v) => void (empire.name = v),
    '--flag': (v) => void (empire.flag = new Uint8Array(readFileSync(v))),
    '--theme': (v) => {
      const [k, c] = pair('--theme', v);
      theme[k] = point('--theme', c);
    },
    '--doors': (v) => void (state.doors = oneOf('--doors', v, ['open', 'closed', 'stored'])),
    '--gear': (v) => void (state.gear = oneOf('--gear', v, ['extended', 'retracted', 'stored'])),
    '--door': (v) => {
      const [k, s] = pair('--door', v);
      doors[k] = s === 'open' || s === 'closed' ? s : Number(s);
    },
  };
  for (let j = 0; j < args.length; j++) {
    const a = args[j]!;
    if (a === '--cutaway') o.cutaway = true;
    else if (a === '--no-labels') o.labels = false;
    else if (a === '--no-outlines') o.outlines = false;
    else if (a === '--per-pixel') o.perPixelLighting = true;
    else if (a === '--single-user-empire') o.empire = 'single-user';
    else if (a === '--for-library') forLibrary = true;
    else if (Object.hasOwn(valued, a)) {
      const v = args[++j];
      if (!v || v.startsWith('--')) throw new Error(`${a} needs a value`);
      valued[a]!(v);
    } else if (a.startsWith('--')) throw new Error(`unknown option ${a}`);
    else pos.push(a);
  }
  if (pos.length !== 2) throw new Error('soh render needs <file> and <out.png>');
  if ((eye === null) !== (target === null)) throw new Error('--eye and --target go together');
  if (Object.keys(theme).length) o.themeColors = theme as ThemeColors;
  if (Object.keys(doors).length) o.doors = doors;
  if (Object.keys(empire).length) {
    if (o.empire) throw new Error('--single-user-empire does not go with --empire or --flag');
    o.empire = empire;
  }
  // What isn't given of the two is as the Preview has it.
  if (state.doors || state.gear) o.state = { ...PREVIEW_STATE, ...(state as Partial<DesignState>) };
  const blob = bytes(pos[0]!), d = loadShip(pos[0]!, blob);
  // The problems overlay numbers each marker by its problem's place in this list, from 1; the key below matches.
  const problems = o.overlays?.includes('problems') ? checkDesign(d).problems : undefined;
  if (problems) o.problems = problems;
  const t0 = performance.now();
  const { png: drawn, notes } = plainly(['renderWithNotes', 'contactSheetWithNotes'], () => (eye && target
    ? renderWithNotes(d, { ...o, view: { eye, target } })
    : views.length === 1
      ? renderWithNotes(d, { ...o, view: views[0] as ViewName })
      : contactSheetWithNotes(d, views as ViewName[], o)));
  // The hash of the bytes the picture was drawn from, so a later change to the file shows as a mismatch.
  const png = forLibrary ? withPngText(drawn, api.LIBRARY_HASH_KEY, createHash('sha256').update(blob).digest('hex')) : drawn;
  mkdirSync(dirname(resolve(pos[1]!)), { recursive: true });
  writeFileSync(pos[1]!, png);
  console.log(`wrote ${pos[1]} (${png.length} bytes, ${Math.round(performance.now() - t0)} ms)`);
  for (const n of notes) console.log(`note: ${n}`);
  if (problems) {
    const marked = problems.map((pr, i) => [i + 1, pr] as const).filter(([, pr]) => (pr.points?.length ?? 0) > 0);
    console.log(marked.length ? 'Problem markers:' : 'Problem markers: none (no problem has a point)');
    for (const [n, pr] of marked) {
      const k = pr.points!.length;
      console.log(`  ${n}. ${pr.severity}: ${pr.title} (${k} point${k === 1 ? '' : 's'})`);
    }
  }
  return 0;
}

// ------------------------------------------------------------------ import and fit

const num = (n: number): string => n.toLocaleString('en-US');
const plural = (n: number, w: string): string => `${num(n)} ${w}${n === 1 ? '' : 's'}`;

/** A command's arguments: its files in order, the values each option was given, and the flags present. */
interface Parsed {
  pos: string[];
  values: Map<string, string[]>;
  flags: Set<string>;
}

/**
 * `args` read against the options a command takes: `flags` stand alone, `valued` take the argument after them (refused
 * when it's missing, empty or another option), and only those in `repeated` may be given more than once.
 */
function parseOptions(args: readonly string[], flags: readonly string[], valued: readonly string[], repeated: readonly string[] = []): Parsed {
  const out: Parsed = { pos: [], values: new Map(), flags: new Set() };
  for (let j = 0; j < args.length; j++) {
    const a = args[j]!;
    if (flags.includes(a)) out.flags.add(a);
    else if (valued.includes(a)) {
      const v = args[++j];
      if (v === undefined || v === '' || v.startsWith('--')) throw new Error(`${a} needs a value`);
      const had = out.values.get(a) ?? [];
      if (had.length && !repeated.includes(a)) throw new Error(`${a} is given twice`);
      out.values.set(a, [...had, v]);
    } else if (a.startsWith('--')) throw new Error(`unknown option ${a}`);
    else out.pos.push(a);
  }
  return out;
}

/** A file's bytes; refused, before anything is read, when it isn't there, isn't a file, or is over `maxBytes`. */
function readInput(file: string, what: string, maxBytes = Infinity): Uint8Array {
  let size: number;
  try {
    const st = statSync(file);
    if (!st.isFile()) throw new Error(`${what} ${file} is a folder, not a file`);
    size = st.size;
  } catch (e) {
    if (e instanceof Error && e.message.startsWith(what)) throw e;
    throw new Error(`there is no file ${file} (${what})`);
  }
  if (size > maxBytes) throw new Error(`${what} ${file} is ${num(size)} bytes, more than the ${num(maxBytes)} this reads`);
  return bytes(file);
}

/** Whether `file` is there and is a folder. */
function isFolder(file: string): boolean {
  try {
    return statSync(file).isDirectory();
  } catch {
    return false;
  }
}

/** Why a file couldn't be written, from the system's error code, in words that don't name the part file. */
const WRITE_FAILURES: Readonly<Record<string, string>> = {
  EPERM: 'permission denied (it may be read-only, or open in another program)',
  EACCES: 'permission denied (it, or its folder, may be read-only)',
  EBUSY: 'it is in use by another program',
  ENOSPC: 'the disk is full',
  EDQUOT: 'the disk quota is used up',
  EROFS: 'the disk is read-only',
};

/**
 * `blob` written to `file` whole or not at all: to a file beside it first, then renamed over it, so a crash or a full
 * disk part way through leaves the old file as it was (which matters when --out is the --into design, the only copy).
 * When either step fails, the part file is removed and the error names `file` and says it is unchanged (or, when it
 * didn't exist, that nothing was written): the part file's name would only puzzle.
 */
function writeWhole(file: string, blob: Uint8Array): void {
  const part = join(dirname(resolve(file)), `.${basename(file)}.${process.pid}.part`);
  const existed = existsSync(file);
  try {
    // What Drydock keeps behind the design that is there (names, rooms, notes) stays with it: a command changes the design alone.
    const block = existed ? splitSoh(new Uint8Array(readFileSync(file))).block : null;
    writeFileSync(part, block === null ? blob : withBlock(blob, block));
    renameSync(part, file);
  } catch (e) {
    try {
      rmSync(part, { force: true });
    } catch {
      // Removing it is a courtesy; the error that matters is the one below.
    }
    const code = (e as NodeJS.ErrnoException).code;
    const why = (code && WRITE_FAILURES[code]) ?? (code ? `the system refused it (${code})` : e instanceof Error ? e.message.split(part).join(file) : String(e));
    throw new Error(existed ? `couldn't replace ${file}: ${why}. It is unchanged.` : `couldn't write ${file}: ${why}. Nothing was written.`);
  }
}

/** Whether two paths name the same file (case aside on Windows, whose file names ignore it). */
function samePath(a: string, b: string): boolean {
  const [x, y] = [resolve(a), resolve(b)];
  return process.platform === 'win32' ? x.toLowerCase() === y.toLowerCase() : x === y;
}

const MESH_FORMATS: Readonly<Record<string, MeshFormat>> = { '.obj': 'obj', '.stl': 'stl', '.gltf': 'gltf', '.glb': 'glb' };
const FORMAT_NAMES: Readonly<Record<MeshFormat, string>> = { obj: 'OBJ', stl: 'STL', gltf: 'glTF', glb: 'glTF binary' };

const IMPORT_USAGE =
  'import <mesh> --out <design.SoH> [--into <design.SoH>] [--name <name>] [--units m|ft|<feet per unit>] [--up y|z] [--target hull|mesh] [--split] [--crease <deg>] ' +
  '[--material <name>=<slot>]... [--self-illumination <name>=<0-1>]... [--opacity <name>=<0-1>]... [--group <name>] [--normals smooth|file] [--glow] [--winding keep|outward|file]';
const IMPORT_HELP = [
  `soh ${IMPORT_USAGE}`,
  '',
  'Turns an OBJ, STL, glTF or glb model into parts of a design: Hull parts by default, which block walking, or Mesh',
  "parts (--target mesh), which don't. Without --into it makes a new design; with --into it adds the parts to a copy of",
  'that design. Only --out is written, so --into is changed only when --out names the same file.',
  '',
  "A new design is named after the model file, made into a name the game takes: at most 30 characters, with",
  '/ \\ : ! | % < > & turned into spaces. --name gives the name yourself, for a new design or the copy of --into; a',
  "name the game wouldn't take is refused.",
  '',
  "First it shows what the model makes: the triangles, the faces turned round to match their neighbors, the parts, and",
  "the design's memory against the game's 120,000,000-byte limit. A model that takes the design past what the game",
  "accepts is still imported, with a warning that Finalize will refuse the design; only one past Drydock's safety",
  'limit (ten times the game\'s) is refused, and then nothing is written.',
  '',
  '  --units m|ft|n   what one unit in the file is: meters (m, the default, as glTF and Blender use), feet (ft), or n feet',
  "  --up y|z         the file's up axis: y (the default, glTF's) or z",
  "  --name name      the design's name, as the game's Properties dialog takes it (spaces at either end are dropped)",
  "  --target mesh    Mesh parts instead of Hull parts",
  '  --split          one part for each separate piece of the model, instead of one part for all of it',
  `  --crease deg     where shading turns sharp: an edge whose faces meet at more than this, 0 to 180 (${SMOOTH_CREASE_DEG} by default)`,
  '',
  'For interior kit pieces:',
  "  --material name=slot           faces of that material (OBJ usemtl, glTF material) show palette slot 0 to 14;",
  '                                 materials not listed stay on slot 0. Give it once for each material',
  '  --self-illumination name=n     faces of that material lit by themselves, 0 to 1 (1 for a screen or light panel)',
  '  --opacity name=n               faces of that material blended, 0 to 1 (0.99 for a decal with soft edges)',
  "  --group name                   every part made goes in this group (a room's name, to take its light)",
  "  --normals file                 keep the file's own normals (from Blender's custom or weighted normals) instead",
  '                                 of working them out; corners without one are worked out as usual. Not for STL',
  "  --glow                         a glTF's vertex colors become glow on each corner. Glow only adds light, so",
  '                                 darker-than-black values are raised to 0, and counted',
  "  --winding file                 every face keeps the winding the file gives it, and none is turned round. Use it",
  "                                 for pieces you've wound exactly as you want, like interior kit pieces seen from",
  '                                 one side. keep (the default) turns faces wound against the rest of their piece;',
  '                                 outward also turns each closed piece to face out (in, when it lies inside another)',
].join('\n');

/**
 * `--<flag> name=value` pairs: the material name (the text before the last '='), and the value checked by `ok`.
 * Refused, naming the flag, when there is no '=', no name, a value `ok` rejects, or a name given twice.
 */
function namedValues(flag: string, given: readonly string[] | undefined, what: string, ok: (n: number) => boolean): Record<string, number> {
  const out: Record<string, number> = {};
  for (const g of given ?? []) {
    const at = g.lastIndexOf('=');
    const name = at < 0 ? '' : g.slice(0, at);
    const text = at < 0 ? '' : g.slice(at + 1);
    const n = Number(text);
    if (at <= 0 || text.trim() === '' || !ok(n)) throw new Error(`${flag} is <material name>=<${what}>, not ${g}`);
    if (Object.hasOwn(out, name)) throw new Error(`${flag} gives material ${name} twice`);
    out[name] = n;
  }
  return out;
}

/** The design `--into` names, or a refusal saying what's wrong with it. */
function loadInto(file: string): Design {
  const blob = readInput(file, 'the design to add to (--into)');
  try {
    return loadShip(file, blob);
  } catch (e) {
    throw new Error(`--into ${file} can't be read as a design: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/** `soh import` (IMPORT_HELP): the preview's numbers first; then the design written, or a refusal and nothing written. */
function cmdImport(args: readonly string[]): number {
  if (args.includes('--help')) {
    console.log(IMPORT_HELP);
    return 0;
  }
  const perMaterial = ['--material', '--self-illumination', '--opacity'];
  const o = parseOptions(args, ['--split', '--glow'], ['--out', '--into', '--name', '--units', '--up', '--target', '--crease', '--group', '--normals', '--winding', ...perMaterial], perMaterial);
  const one = (k: string): string | undefined => o.values.get(k)?.[0];
  if (o.pos.length !== 1) throw new Error(`soh import takes one model file, and was given ${o.pos.length} (soh import --help)`);
  const mesh = o.pos[0]!;
  const out = one('--out');
  if (out === undefined) throw new Error('soh import needs --out <design.SoH>, the file to write (soh import --help)');
  if (extname(out).toLowerCase() !== '.soh') throw new Error(`--out is the .SoH file to write, not ${out}`);
  if (isFolder(out)) throw new Error(`--out ${out} is a folder; give the .SoH file to write`);
  const format = MESH_FORMATS[extname(mesh).toLowerCase()];
  if (!format) throw new Error(`${mesh} isn't a model this reads: it reads .obj, .stl, .gltf or .glb files`);
  const units = one('--units') ?? 'm';
  const unitsToFeet = units === 'm' ? FEET_PER_METER : units === 'ft' ? 1 : Number(units);
  if (!Number.isFinite(unitsToFeet) || unitsToFeet <= 0) throw new Error(`--units is m, ft or a number of feet per unit above 0, not ${units}`);
  const up = one('--up') ?? 'y';
  if (up !== 'y' && up !== 'z') throw new Error(`--up is y or z, not ${up}`);
  const target = one('--target') ?? 'hull';
  if (target !== 'hull' && target !== 'mesh') throw new Error(`--target is hull or mesh, not ${target}`);
  const crease = one('--crease');
  const creaseDeg = crease === undefined ? undefined : Number(crease);
  if (creaseDeg !== undefined && !(Number.isFinite(creaseDeg) && creaseDeg >= 0 && creaseDeg <= 180)) {
    throw new Error(`--crease is an angle from 0 to 180 degrees, not ${crease}`);
  }
  // A slot past 14 is left to the importer, whose refusal names the slots a design has.
  const materials = namedValues('--material', o.values.get('--material'), 'palette slot', Number.isInteger);
  const unit01 = (n: number): boolean => n >= 0 && n <= 1;
  const lit = namedValues('--self-illumination', o.values.get('--self-illumination'), '0 to 1', unit01);
  const opacity = namedValues('--opacity', o.values.get('--opacity'), '0 to 1', unit01);
  const materialAttributes: Record<string, { selfIllumination?: number; opacity?: number }> = {};
  for (const [k, v] of Object.entries(lit)) (materialAttributes[k] ??= {}).selfIllumination = v;
  for (const [k, v] of Object.entries(opacity)) (materialAttributes[k] ??= {}).opacity = v;
  const group = one('--group');
  const normals = one('--normals');
  if (normals !== undefined && normals !== 'smooth' && normals !== 'file') throw new Error(`--normals is smooth or file, not ${normals}`);
  const glow = o.flags.has('--glow');
  const winding = one('--winding');
  if (winding !== undefined && winding !== 'keep' && winding !== 'outward' && winding !== 'file') {
    throw new Error(`--winding is keep, outward or file, not ${winding}`);
  }
  const into = one('--into');
  const data = readInput(mesh, 'the model', MAX_FILE_BYTES);
  const nameGiven = one('--name');
  let name: string | null | undefined;
  try {
    name = nameGiven === undefined ? undefined : designName(nameGiven);
  } catch (e) {
    if (refused(e)) throw new Error(`--name: ${e.message}`);
    throw e;
  }
  // Without --name, a new design takes the model file's name, made into one the game takes (or the game's default).
  const base = into === undefined
    ? newDesign('spacecraft', name ?? (designNameFrom(basename(mesh, extname(mesh))) || undefined))
    : { ...loadInto(into), ...(name === undefined ? {} : { name }) };
  const opts: ImportOptions = {
    format, unitsToFeet, upAxis: up, target, splitComponents: o.flags.has('--split'), ...(creaseDeg === undefined ? {} : { creaseDeg }),
    ...(Object.keys(materials).length ? { materials } : {}),
    ...(Object.keys(materialAttributes).length ? { materialAttributes } : {}),
    ...(group === undefined ? {} : { group }),
    ...(normals === undefined ? {} : { normals }),
    ...(glow ? { glow } : {}),
    ...(winding === undefined ? {} : { orient: winding }),
  };
  const unitText = units === 'm' ? 'meters' : units === 'ft' ? 'feet' : `units of ${unitsToFeet} ft`;
  const kind = target === 'hull' ? 'Hull' : 'Mesh';
  console.log(`Importing ${mesh} (${FORMAT_NAMES[format]}, in ${unitText}, ${up.toUpperCase()} up) as ${kind} parts${into === undefined ? '' : `, into the design in ${into}`}`);
  let report;
  try {
    report = plainly(['previewImport'], () => previewImport(base, data, opts));
  } catch (e) {
    if (refused(e)) throw new Error(`${e.message} Nothing was written.`);
    throw e;
  }
  const after = MAX_MEMORY_BYTES - report.budgetLeftAfter;
  // Rounded down, so a design the game refuses never reads as 100.99 % and one it takes never as 101 %.
  const pct = `${(Math.floor((10000 * after) / MAX_MEMORY_BYTES) / 100).toFixed(2)} %`;
  console.log(`  triangles: ${num(report.triangles)} (${num(report.dropped)} dropped as degenerate)`);
  console.log(`  turned round: ${num(report.flippedToCw)} (faces wound against the rest of their piece)`);
  console.log(`  parts: ${num(report.parts)}${group === undefined ? '' : `, in group ${group}`}`);
  if (report.materialsUsed.length) {
    const where = report.materialsUsed.map((m) => `${m} (slot ${Object.hasOwn(materials, m) ? materials[m] : '0, not listed'})`);
    console.log(`  materials: ${where.join(', ')}`);
  }
  const unused = [...Object.keys(materials), ...Object.keys(materialAttributes)].filter((m) => !report.materialsUsed.includes(m));
  if (unused.length) console.log(`  not in this model: ${[...new Set(unused)].join(', ')}`);
  if (glow) console.log(`  glow: ${num(report.glowClampedCorners)} corners darker than black, raised to 0`);
  if (normals === 'file') console.log(`  normals: ${num(report.fileNormalsFlipped)} of the file's turned to face their surface`);
  console.log(`  memory: adds ${num(report.bytesEstimate)} bytes, so the design comes to ${num(after)}: ${pct} of the game's ${num(MAX_MEMORY_BYTES)}-byte limit`);
  if (report.warning) console.log(`warning: ${report.warning}`);
  const doc = new Steps(base);
  try {
    doc.apply(plainly(['importMesh'], () => importMesh(data, opts)));
  } catch (e) {
    // Past Drydock's safety limit for one import (ten times the game's limit).
    if (refused(e)) throw new Error(`${e.message.replace(/ Nothing was changed\./, '')} Nothing was written.`);
    throw e;
  }
  const blob = packChecked(doc.design);
  const existed = existsSync(out);
  mkdirSync(dirname(resolve(out)), { recursive: true });
  writeWhole(out, blob);
  const made = plural(report.parts, `${kind} part`);
  if (into === undefined) console.log(`${existed ? 'Replaced' : 'Wrote'} ${out}: a new design, "${doc.design.name ?? ''}", with ${made}.`);
  else if (samePath(into, out)) console.log(`Saved ${out}: ${made} added to the ${plural(base.parts.length, 'part')} it had.`);
  else console.log(`${existed ? 'Replaced' : 'Wrote'} ${out}: the design from ${into} with ${made} added to its ${plural(base.parts.length, 'part')}. ${into} itself is unchanged.`);
  return 0;
}

const PLACE_USAGE = 'place <design.SoH> --library <kit.SoH> --plan <placements.json> --out <design.SoH>';
const PLACE_HELP = [
  `soh ${PLACE_USAGE}`,
  '',
  "Places interior kit pieces from a library design into a design. A piece is the set of the library's parts that share",
  'a group name (soh import --group makes them). Only --out is written, so the design is changed only when --out names',
  'the same file. Every placement is made in one step; when any of them is refused, nothing is written.',
  '',
  'The plan is a JSON list, one entry for each copy:',
  '  { "piece": "Console", "position": [12, -3, 0.5], "rotateZDeg": 90, "mirrorX": false, "group": "Cockpit" }',
  "  piece        the piece's name in the library",
  "  position     where the piece's origin goes, in feet",
  '  rotateZDeg   a turn about the z axis, in degrees, counter-clockwise seen from above (0 if left out)',
  '  mirrorX      true to mirror the piece in x about its own origin first (false if left out)',
  "  group        the group its parts go in: the room's name, whose Room part lights them",
  '',
  'The textures the pieces use come along. A picture the design has already is used where it is, and any other goes onto',
  'a shared sheet. A repeating image or a library texture takes a free slot. When the slots run out, the whole palette is',
  'packed. When it does not fit even then, nothing is placed, and the message says how many slots are missing.',
].join('\n');

/** The most bytes of a placements file read: far more than any plan needs. A choice. */
const MAX_PLAN_BYTES = 16 * 1024 * 1024;
const PLAN_KEYS = ['piece', 'position', 'rotateZDeg', 'mirrorX', 'group'];

/** The placements in a plan file's text, each as a matrix: mirrored in x first, turned about z, then moved to position. */
function readPlan(file: string, text: string): KitPlacement[] {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch (e) {
    throw new Error(`the plan ${file} isn't JSON: ${e instanceof Error ? e.message : String(e)}`);
  }
  if (!Array.isArray(data)) {
    throw new Error(`the plan ${file} must be a list of placements, [{ "piece": ..., "position": [x, y, z], "group": ... }, ...] (soh place --help)`);
  }
  return data.map((e: unknown, i) => {
    const at = `the plan's placement ${i + 1}`;
    if (e === null || typeof e !== 'object' || Array.isArray(e)) throw new Error(`${at} must be an object with piece, position and group`);
    const o = e as Record<string, unknown>;
    const odd = Object.keys(o).filter((k) => !PLAN_KEYS.includes(k));
    if (odd.length) throw new Error(`${at} has ${odd.map((k) => JSON.stringify(k)).join(', ')}, which a placement doesn't take; it takes ${PLAN_KEYS.join(', ')}`);
    if (typeof o.piece !== 'string' || o.piece === '') throw new Error(`${at} needs "piece": the piece's name`);
    const pos = o.position;
    if (!Array.isArray(pos) || pos.length !== 3 || !pos.every((x) => typeof x === 'number' && Number.isFinite(x))) {
      throw new Error(`${at} needs "position": [x, y, z], three numbers in feet`);
    }
    const deg = o.rotateZDeg ?? 0;
    if (typeof deg !== 'number' || !Number.isFinite(deg)) throw new Error(`${at}: "rotateZDeg" is a number of degrees`);
    const mirror = o.mirrorX ?? false;
    if (typeof mirror !== 'boolean') throw new Error(`${at}: "mirrorX" is true or false`);
    if (typeof o.group !== 'string' || o.group === '') throw new Error(`${at} needs "group": the name of the room its parts go in`);
    let m = multiply(translation(pos as unknown as Vec3), rotation([0, 0, 1], deg));
    if (mirror) m = multiply(m, scaling([-1, 1, 1]));
    return { piece: o.piece, matrix: m, group: o.group };
  });
}

/** `soh place` (PLACE_HELP): the design with the plan's pieces placed written to --out, or a refusal and nothing written. */
function cmdPlace(args: readonly string[]): number {
  if (args.includes('--help')) {
    console.log(PLACE_HELP);
    return 0;
  }
  const o = parseOptions(args, [], ['--library', '--plan', '--out']);
  const one = (k: string): string | undefined => o.values.get(k)?.[0];
  if (o.pos.length !== 1) throw new Error(`soh place takes one design, and was given ${o.pos.length} (soh place --help)`);
  const file = o.pos[0]!;
  const libFile = one('--library');
  const planFile = one('--plan');
  const out = one('--out');
  if (libFile === undefined) throw new Error('soh place needs --library <kit.SoH>, the design the pieces come from (soh place --help)');
  if (planFile === undefined) throw new Error('soh place needs --plan <placements.json> (soh place --help)');
  if (out === undefined) throw new Error('soh place needs --out <design.SoH>, the file to write (soh place --help)');
  if (extname(out).toLowerCase() !== '.soh') throw new Error(`--out is the .SoH file to write, not ${out}`);
  if (isFolder(out)) throw new Error(`--out ${out} is a folder; give the .SoH file to write`);
  const read = (f: string, what: string): Design => {
    const blob = readInput(f, what);
    try {
      return loadShip(f, blob);
    } catch (e) {
      throw new Error(`${what} ${f} can't be read as a design: ${e instanceof Error ? e.message : String(e)}`);
    }
  };
  const base = read(file, 'the design');
  const library = read(libFile, 'the library (--library)');
  const plan = readPlan(planFile, new TextDecoder().decode(readInput(planFile, 'the plan (--plan)', MAX_PLAN_BYTES)));
  if (!plan.length) throw new Error(`the plan ${planFile} holds no placements, so there is nothing to place. Nothing was written.`);
  console.log(`Placing ${plural(plan.length, 'kit piece')} from ${libFile} into the design in ${file}`);
  const doc = new Steps(base);
  let change;
  try {
    change = doc.apply(plainly(['placeKit'], () => placeKit(library, plan)));
  } catch (e) {
    if (refused(e)) throw new Error(`${e.message.replace(/ Nothing was changed\.$/, '')} Nothing was written.`);
    throw e;
  }
  const addedParts = doc.design.parts.length - base.parts.length;
  console.log(`  parts: ${num(addedParts)} added`);
  for (const n of change.notes ?? []) console.log(`  ${n}`);
  const after = memoryBreakdown(doc.design).total;
  // Rounded down, as soh import rounds it.
  const pct = `${(Math.floor((10000 * after) / MAX_MEMORY_BYTES) / 100).toFixed(2)} %`;
  console.log(`  memory: the design comes to ${num(after)} bytes: ${pct} of the game's ${num(MAX_MEMORY_BYTES)}-byte limit`);
  // Past the game's limit the placements are still written: Finalize is where the game holds it.
  if (after >= OVER_LIMIT_BYTES) console.log(`warning: the design is over the game's ${num(MAX_MEMORY_BYTES)}-byte limit, so Finalize will refuse the design until it is under ${num(OVER_LIMIT_BYTES)} bytes`);
  const blob = packChecked(doc.design);
  const existed = existsSync(out);
  mkdirSync(dirname(resolve(out)), { recursive: true });
  writeWhole(out, blob);
  const made = `${plural(plan.length, 'kit piece')} placed (${plural(addedParts, 'part')} added)`;
  if (samePath(file, out)) console.log(`Saved ${out}: ${made}.`);
  else console.log(`${existed ? 'Replaced' : 'Wrote'} ${out}: the design from ${file} with ${made}. ${file} itself is unchanged.`);
  return 0;
}

/** The sizes a fit takes, in feet: the finest pixel, and well over the largest design the game takes. */
const FIT_MIN_FT = 0.1, FIT_MAX_FT = 10_000;
/** The most pixels along the longest side of anything scored; past it a pixel is more than FIT_MIN_FT. */
const FIT_MAX_SIDE_PX = 4000;

/** The feet a pixel a fit of `d` is made at: a tenth of a foot, coarser for a ship, as stated or as built, past FIT_MAX_SIDE_PX of them. */
function fitResolution(d: Design, sizes: readonly number[], parts: 'hull' | 'hull+mesh'): number {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (const p of d.parts) {
    if ((p.type !== HULL && !(parts === 'hull+mesh' && p.type === PART_TYPES.Mesh)) || p.kind !== 'list' || (p.header.bits & BIT_OMIT) !== 0) continue;
    for (const f of p.faces) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
      const c = v.pos[a]!;
      if (!Number.isFinite(c)) continue;
      lo[a] = Math.min(lo[a]!, c);
      hi[a] = Math.max(hi[a]!, c);
    }
  }
  const built = Math.max(0, ...hi.map((h, a) => h - lo[a]!).filter(Number.isFinite));
  return Math.max(FIT_MIN_FT, Math.max(...sizes, built) / FIT_MAX_SIDE_PX);
}

/**
 * The size in pixels of the shape a drawing holds. A fit says only how large it is once scaled, so the drawing is fitted
 * to an empty design at a tenth of a foot a pixel: seen from ahead it is scaled by its width, from above by its height,
 * which then come out whole however large it is.
 */
function shapeSize(png: Uint8Array, read: { contrast?: number }): { width: number; height: number } {
  const none = newDesign('spacecraft'), at = (view: ReferenceView): readonly [number, number] => fitToReference(none, [{ view, png, ftPerPx: FIT_MIN_FT }], read).views[0]!.referenceFt;
  return { width: Math.round(at('front')[0] / FIT_MIN_FT), height: Math.round(at('top')[1] / FIT_MIN_FT) };
}

/** The largest reference file read: far more than a PNG of decodePng's most pixels needs. A choice. */
const MAX_REFERENCE_BYTES = 512 * 1024 * 1024;
const FIT_USAGE = 'fit <design.SoH> --ref <view>=<png>... --length-ft <n> [--beam-ft <n>] [--height-ft <n>] [--contrast <n>] [--out <dir>] [--parts hull|hull+mesh]';
const FIT_HELP = [
  `soh ${FIT_USAGE}`,
  '',
  "Scores how well a design's outline matches drawings of the ship, one view at a time.",
  '',
  '  --ref view=file.png  a drawing of the ship from one side, as a solid shape on a plain background. The view is front',
  '                       (seen from ahead), back, left (from port, nose to the left), right (from starboard, nose to',
  '                       the right), top (from above, nose up the page) or bottom (from below, nose up the page, so',
  '                       starboard is on the left). Give each view you have, once. A side view drawn facing the other',
  '                       way is fine: it is tried as drawn and mirrored, and the better one is used and named.',
  '  --length-ft n        the length you have chosen for the ship, nose to tail; side, top and bottom drawings are scaled',
  '                       to it. Each size is from 0.1 to 10,000 ft (no design the game takes is over 5,249 ft across)',
  '  --beam-ft n          its width; front and back drawings are scaled to it, so they need it',
  "  --height-ft n        its height: not used for scaling, only checked against each scaled front, back or side drawing",
  "  --contrast n         how far a pixel's color is from the background's to count as ship, 1 to 441; 40 when left out.",
  '                       A lower one reads a pale drawing',
  '  --out dir            writes <view>-overlay.png for each view: gray where the two agree, red where only the',
  '                       drawing is, blue where only the design is. The two are laid where most of their edges agree;',
  '                       when that is not center on center, as they are scored, the distance is printed',
  '  --parts hull+mesh    counts Mesh parts in the outline as well as Hull parts',
  '',
  "The sizes are the ship's size as you've chosen it. They needn't match any published figure: the ship has to work in",
  "the game, so choose a size that plays well, and the drawings are fitted to that.",
  '',
  'iou is the share of the two outlines, laid together, that both cover: 1.000 is a perfect match. "Reference only" and',
  '"design only" are the shares only one of them covers.',
  '',
  "A drawing's resolution caps the score. Its soft (anti-aliased) edge pixels count as solid wherever they stand out from",
  'the background, so even a design that is exactly the shape drawn shows a thin, even fringe of "reference only" all',
  'round, and scores under 1.000. Measured on a slim hull, a tenth as tall as it is long: about 0.96 for a drawing 300 px',
  'along the length, and about 0.99 at 1,200 px. Stockier, straighter shapes score a little higher. So use drawings at',
  'least about 1,000 px along the length, and read an even red fringe as the drawing\'s edge, not a hull too thin: don\'t',
  'fatten the hull to close it.',
  '',
  'A drawing is read as the shapes that stand out from the color',
  'at its corners, with holes filled. Every separate piece at least 5 % the size of the largest is kept (sizes in',
  'pixels), so a ship drawn in separate pieces, such as nacelles apart from the hull, is read whole, and a small label',
  'or arrow apart from the ship is left out. But a label or arrow apart from the ship at 5 % of its size or more (6 %,',
  'say) is kept too, and one touching the ship becomes part of it; either widens the drawing and lowers the score.',
  'Check the pieces and sizes printed for each reference, and the overlays.',
  '',
  'A drawing that fills less than a quarter of the box round it is warned about, as it may be an outline (line art)',
  "rather than a solid shape: if its line has a gap, only the line is read. A solid shape made mostly of thin parts, such",
  "as narrow nacelles on long pylons, can draw the warning too. The warning doesn't change the score.",
].join('\n');

const ft1 = (px: number, ftPerPx: number): string => (px * ftPerPx).toFixed(1);
const size = (m: { width: number; height: number }): string => `${m.width}×${m.height} px`;
const score3 = (x: number): string => x.toFixed(3);
/** The most pieces piecesLine names one by one. */
const PIECES_LISTED = 6;

/**
 * A mask's pieces as soh fit prints them, `where` after the count: "one piece<where>, 36,000 px", or "3 pieces<where>:
 * 18,000 px, 4,000 px (22 % of the largest) and 4,000 px (22 %)", the largest first, the first PIECES_LISTED named and
 * the rest counted.
 */
function piecesLine(sizes: readonly number[], where: string): string {
  if (sizes.length === 1) return `one piece${where}, ${num(sizes[0]!)} px`;
  const pct = (k: number): string => `${Math.floor((100 * sizes[k]!) / sizes[0]!)} %`;
  const named = sizes.slice(0, PIECES_LISTED).map((v, k) => (k === 0 ? `${num(v)} px` : `${num(v)} px (${pct(k)}${k === 1 ? ' of the largest' : ''})`));
  const rest = sizes.length - named.length;
  const list = rest > 0 ? `${named.join(', ')} and ${num(rest)} more` : `${named.slice(0, -1).join(', ')} and ${named[named.length - 1]!}`;
  return `${num(sizes.length)} pieces${where}: ${list}`;
}

/** `soh fit` (FIT_HELP): every reference read and every score made before any overlay is written. */
function cmdFit(args: readonly string[]): number {
  if (args.includes('--help')) {
    console.log(FIT_HELP);
    return 0;
  }
  const o = parseOptions(args, [], ['--ref', '--length-ft', '--beam-ft', '--height-ft', '--contrast', '--out', '--parts'], ['--ref']);
  if (o.pos.length !== 1) throw new Error(`soh fit takes one design file, and was given ${o.pos.length} (soh fit --help)`);
  const feet = (flag: string, what: string): number | undefined => {
    const v = o.values.get(flag)?.[0];
    if (v === undefined) return undefined;
    const n = Number(v);
    if (!Number.isFinite(n) || n < FIT_MIN_FT || n > FIT_MAX_FT) {
      throw new Error(`${flag} is a ${what} in feet from ${FIT_MIN_FT} to ${num(FIT_MAX_FT)}, not ${v}`);
    }
    return n;
  };
  const length = feet('--length-ft', 'length');
  const beam = feet('--beam-ft', 'width');
  const height = feet('--height-ft', 'height');
  const contrast = o.values.get('--contrast')?.[0];
  if (contrast !== undefined && !(Number(contrast) >= 1 && Number(contrast) <= 441)) throw new Error(`--contrast is a number from 1 to 441, not ${contrast}`);
  const read = contrast === undefined ? {} : { contrast: Number(contrast) };
  const parts = o.values.get('--parts')?.[0] ?? 'hull';
  if (parts !== 'hull' && parts !== 'hull+mesh') throw new Error(`--parts is hull or hull+mesh, not ${parts}`);
  const refs = o.values.get('--ref') ?? [];
  if (!refs.length) throw new Error('soh fit needs at least one --ref view=file.png (soh fit --help)');
  if (length === undefined) throw new Error("soh fit needs --length-ft, the ship's length as you've chosen it, in feet (soh fit --help)");
  const views = new Map<ReferenceView, string>();
  for (const r of refs) {
    const at = r.indexOf('=');
    const view = r.slice(0, at), file = r.slice(at + 1);
    if (at < 1 || !file) throw new Error(`--ref is view=file.png, not ${r}`);
    if (!(REFERENCE_VIEWS as readonly string[]).includes(view)) throw new Error(`--ref's view is front, back, left, right, top or bottom, not ${view}`);
    if (views.has(view as ReferenceView)) throw new Error(`--ref ${view} is given twice`);
    if ((view === 'front' || view === 'back') && beam === undefined) {
      throw new Error(`the ${view} view is scaled to the ship's width, so it needs --beam-ft`);
    }
    views.set(view as ReferenceView, file);
  }
  const outDir = o.values.get('--out')?.[0];
  if (outDir !== undefined && existsSync(outDir) && !isFolder(outDir)) {
    throw new Error(`--out ${outDir} is a file; give the folder to write the overlays in`);
  }
  const designFile = o.pos[0]!;
  const blob = readInput(designFile, 'the design');
  let d: Design;
  try {
    d = loadShip(designFile, blob);
  } catch (e) {
    throw new Error(`the design ${designFile} can't be read as a design: ${e instanceof Error ? e.message : String(e)}`);
  }

  // Every reference read first, so a bad one is refused before anything is scored or written.
  const images = [...views].map(([view, file]) => {
    const what = `the ${view} reference`;
    const png = readInput(file, what, MAX_REFERENCE_BYTES);
    let m: { width: number; height: number };
    try {
      m = shapeSize(png, read);
    } catch (e) {
      if (!refused(e)) throw e;
      const why = e.message.replace(/^(fitToReference: )?the \w+ reference /, '');
      throw new Error(why.startsWith('has no shape') ? `${what} ${file} ${why}` : `${what} ${file} can't be read: ${why.replace(/^can't be read: /, '')}`);
    }
    return { view, file, png, m };
  });

  // The resolution: a tenth of a foot a pixel, coarser for a ship (as stated or as built) past FIT_MAX_SIDE_PX of them.
  const ftPerPx = fitResolution(d, [length, beam ?? 0, height ?? 0], parts);
  const partsName = parts === 'hull' ? 'Hull' : 'Hull or Mesh';
  const stated = [`${length} ft long`, ...(beam === undefined ? [] : [`${beam} ft wide`])].join(', ');
  console.log(`Fitting ${designFile} (its ${partsName} parts) to ${plural(images.length, 'reference view')}, scaled to ${stated}, at ${Number(ftPerPx.toPrecision(3))} ft a pixel`);

  const results = images.map(({ view, file, png, m }) => {
    // One view a call, so that each drawing is held to the limits alone.
    const f = plainly(['fitToReference'], () => fitToReference(d, [{ view, png }], {
      lengthFt: length, ...(beam === undefined ? {} : { beamFt: beam }), ...(height === undefined ? {} : { heightFt: height }), ...read, parts,
    })).views[0]!;
    // Which way the drawing faces, said as where its nose is: a left view has it on the left, a right view on the right.
    const nose = view === 'left' ? 'left' : 'right', away = view === 'left' ? 'right' : 'left';
    const facing = f.flipped ? `flipped: the drawing has the nose to the ${away}, and a ${view} view has it to the ${nose}` : `as drawn, nose to the ${nose}`;
    const other = f.otherFacingIou === null ? null : { facing: f.flipped ? 'as drawn' : 'flipped', iou: f.otherFacingIou };
    const px = ([w, h]: readonly [number, number]): { width: number; height: number } => ({ width: Math.round(w / ftPerPx), height: Math.round(h / ftPerPx) });
    return { view, file, m, fit: f, ref: px(f.referenceFt), design: px(f.designFt ?? [0, 0]), facing, other };
  });

  for (const r of results) {
    const { view, ref, design, fit: s } = r;
    console.log('');
    console.log(`${view} reference: ${size(r.m)} in the image, scaled to ${size(ref)} = ${ft1(ref.width, ftPerPx)} × ${ft1(ref.height, ftPerPx)} ft (${r.file})`);
    // The pieces kept, so a label or a stray mark that was kept is easy to see.
    console.log(`${view} reference: ${piecesLine(s.referencePieces, ' in the image')}`);
    if (design.width) {
      const n = s.designPieces;
      console.log(`${view} design: ${size(design)} = ${ft1(design.width, ftPerPx)} × ${ft1(design.height, ftPerPx)} ft, ${n === 1 ? 'one piece' : `${num(n)} pieces`}`);
    } else console.log(`${view} design: nothing to draw`);
    const facing = r.other ? ` (${r.facing}; ${r.other.facing} ${score3(r.other.iou)})` : '';
    console.log(`${view}: iou ${score3(s.iou)}, reference only ${score3(s.referenceOnly)}, design only ${score3(s.designOnly)}${facing}`);
    if (!design.width) console.log(`${view}: the design has no ${partsName} faces to draw from the ${view}, so it scores 0`);
    const check = (what: string, px: number, given: number, word: string): void => {
      const got = px * ftPerPx, off = (100 * (got - given)) / given;
      console.log(`${view}: ${what} check: the scaled reference is ${got.toFixed(1)} ft ${word}, against the ${given} ft given (${off >= 0 ? '+' : ''}${off.toFixed(1)} %)`);
    };
    if (view === 'top' || view === 'bottom') {
      if (beam !== undefined) check('width', ref.width, beam, 'across');
    } else if (height !== undefined) check('height', ref.height, height, 'tall');
    if (s.laid !== null) console.log(`${view}: ${s.laid}`);
    // A kept piece well under the largest may be a label or a mark the 5 % keep rule let through; it counts in the score.
    for (const w of s.warnings) console.log(`warning: ${w}`);
  }
  const mean = results.reduce((t, r) => t + r.fit.iou, 0) / results.length;
  console.log('');
  console.log(`mean iou over ${plural(results.length, 'view')}: ${score3(mean)}`);

  if (outDir !== undefined) {
    const pngs = results.map((r) => ({ file: join(outDir, `${r.view}-overlay.png`), png: r.fit.overlay }));
    mkdirSync(outDir, { recursive: true });
    for (const p of pngs) {
      writeFileSync(p.file, p.png);
      console.log(`wrote ${p.file}`);
    }
    console.log('In the overlays, gray is where both are, red the reference only, blue the design only.');
  }
  return 0;
}

/** Every command, one a line: what `soh help` prints, and what a command soh doesn't know prints to stderr. */
const USAGE = [
  'info <file>',
  'check [--shape] <file>',
  'paths <file>',
  RENDER_USAGE,
  IMPORT_USAGE,
  PLACE_USAGE,
  FIT_USAGE,
  'roundtrip <dir>',
  'gate <Scout.SoH> <outdir> [--sample <file>] [--gear <file>]',
  'gate --max <outdir>',
].map((c, i) => `${i === 0 ? 'usage:' : '      '} soh ${c}`).join('\n') + '\n\nsoh import --help, soh place --help and soh fit --help say more about those three.';

export function main(argv: string[]): number {
  const [cmd, ...rest] = argv;
  if ((cmd === 'help' || cmd === '--help' || cmd === '-h') && !rest.length) {
    console.log(USAGE);
    return 0;
  }
  try {
    if (cmd === 'info' && rest.length === 1) return cmdInfo(rest[0]!);
    if (cmd === 'check' && rest.length === 1) return cmdCheck(rest[0]!);
    if (cmd === 'check' && rest.length === 2 && rest.includes('--shape')) {
      const file = rest.find((a) => a !== '--shape');
      if (file) return cmdCheck(file, true);
    }
    if (cmd === 'paths' && rest.length === 1) return cmdPaths(rest[0]!);
    if (cmd === 'roundtrip' && rest.length === 1) return cmdRoundtrip(rest[0]!);
    if (cmd === 'render' && rest.length >= 2) return cmdRender(rest);
    if (cmd === 'import' && rest.length) return cmdImport(rest);
    if (cmd === 'place' && rest.length) return cmdPlace(rest);
    if (cmd === 'fit' && rest.length) return cmdFit(rest);
    if (cmd === 'gate' && rest[0] === '--max' && rest.length === 2) return cmdGateMax(rest[1]!);
    if (cmd === 'gate') {
      const flags = new Map<string, string>();
      const pos: string[] = [];
      for (let j = 0; j < rest.length; j++) {
        const a = rest[j]!;
        if (a !== '--sample' && a !== '--gear') {
          pos.push(a);
          continue;
        }
        const v = rest[j + 1];
        if (!v || v.startsWith('--')) throw new Error(`${a} needs a file`);
        flags.set(a, v);
        j++;
      }
      if (pos.length === 2) return cmdGate(pos[0]!, pos[1]!, flags.get('--sample'), flags.get('--gear'));
    }
  } catch (e) {
    console.error(`error: ${e instanceof Error ? e.message : String(e)}`);
    return 1;
  }
  console.error(USAGE);
  return 2;
}

if (process.argv[1] && resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase()) {
  process.exitCode = main(process.argv.slice(2));
}
