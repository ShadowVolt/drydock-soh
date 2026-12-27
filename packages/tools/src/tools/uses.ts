// SPDX-License-Identifier: MIT
// Claude's tools for what rooms are for and how people move: uses, solid objects and crew paths, each change one undo step.
// explain_route stays in interior.ts, with single doors and lifts and the way with lifts.
import { addUse as addUseEdit, attachUse as attachUseEdit, berthHere, keepCrewPaths, firingPoint, layCrewPaths, pathScore, PART_TYPES, roomUses, setFiringPoint, setSolid as setSolidEdit, useFrame, type Companion, type Design, type Edit, type FireFrom, type RoomRecord, type Solidity, type UseSpec, type Vec3 } from '@drydock-soh/core/api';
import { questions, type Pair } from '../questions';
import type { ToolDef } from '../tool';
import { axis, facing } from './room-shapes';
import { at3, keptRoom, keptRooms, listed, pairOf, plural, point, POINT, recordsOf, refuse, ROOM, roomsOf, roomStep, roomTool } from './room-tool';

const roomOf = (pair: Pair, key: string): RoomRecord => recordsOf(pair.companion)!.rooms[key]! as RoomRecord;

/** The stations that fire a bay, which have a firing point. */
const FIRES: ReadonlySet<number> = new Set([PART_TYPES.StationFireControl, PART_TYPES.ConsoleFireControl]);
/** Where `station` fires from, in words; null for a part that fires nothing. */
export function firingWords(d: Design, c: Companion, station: number): string | null {
  const type = questions.part(d, station)?.type;
  if (type === undefined || !FIRES.has(type)) return null;
  const f = firingPoint(d, c, station);
  const where = f.atStation ? 'at the station' : f.lost ? 'where it was; the part it was picked on is deleted' : f.part === null ? 'in open space' : `on part ${f.part}, which it goes with`;
  return `Firing point ${point(f.at)}, ${where}.`;
}
const PICKED_PART = { type: 'integer', description: 'the part the point is on, such as a crystal in front of the bay: the point goes with it when it moves' } as const;

// addUse, berthHere, and setRoom's access for storage. What was added and what is still wrong with it (roomUses).
const addUse = roomTool(
  'add_station_or_berth',
  'Adds what a room is for, with the hidden parts it needs. set_room store opens a store, and add_entrance hangar makes a hangar.',
  {
    room: ROOM,
    kind: { type: 'string', required: true, description: 'which', schema: { type: 'string', enum: ['station', 'screen', 'seat', 'berth', 'post', 'launcher', 'runway', 'parking'] } },
    type: { type: 'string', description: 'its part type name; left out where there are several, the answer names them' },
    at: { type: 'array', description: 'its place in the ship: the middle of a screen, or for what lies on the floor a point of the floor', schema: POINT },
    facing_deg: { type: 'number', description: "the way it faces: 0 is the ship's +x, 90 its +y. A station or screen faces its user; a console, berth, post or parking spot faces the way its person or craft looks, a launcher the way it throws, a runway the way craft come in" },
    attach_to: { type: 'integer', description: 'a part it takes its place from and moves with' },
    whole_place: { type: 'boolean', description: 'for a station: with a plain desk under its screen, and a seat where its user sits, all in one step' },
    on_station: { type: 'integer', description: 'for a berth, in place of at: the station whose crew member starts there' },
    firing_point: { type: 'array', description: 'for a fire control station or console: where its shots start, in the ship; at the station when left out', schema: POINT },
    firing_part: PICKED_PART,
  },
  (s, v) => {
    const tool = 'add_station_or_berth';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    if (v.firing_part !== undefined && !v.firing_point) refuse(tool, 'firing_part goes with a firing_point.');
    if (v.firing_point && v.kind !== 'station') refuse(tool, 'firing_point goes with a fire control station or console.');
    if (v.on_station !== undefined) {
      if (v.kind !== 'berth') refuse(tool, 'on_station goes with a berth.');
      if (v.at || v.type !== undefined || v.facing_deg !== undefined || v.attach_to !== undefined) refuse(tool, 'a berth on a station takes its kind and place from the station: give on_station alone.');
      if (!roomUses(pair.design, pair.companion, key).some((u) => u.parts.includes(v.on_station!))) refuse(tool, `part ${v.on_station} is no station in ${row.name}. Give the room that station stands in.`);
      return roomStep(s, tool, 'Berth on station', [berthHere(v.on_station)], () => `Added a berth on station ${v.on_station}, so its crew member starts there and never has to walk to it. Crew still need paths to answer orders or fight intruders elsewhere in the ship.`);
    }
    if (v.whole_place && v.kind !== 'station') refuse(tool, 'whole_place goes with a station.');
    if (!v.at) refuse(tool, 'say where it goes: at.');
    if (v.facing_deg === undefined && ['station', 'screen', 'seat', 'launcher', 'runway'].includes(v.kind)) refuse(tool, `say which way the ${v.kind} faces: facing_deg.`);
    const up: Vec3 = axis(roomOf(pair, key).frame, 2);
    // What has no type yet is a launcher or a runway, or refused by the edit, which names the types.
    const type = v.type === undefined ? undefined : /^\d+$/.test(v.type) ? Number(v.type) : v.type;
    const number = typeof type === 'number' ? type : (PART_TYPES as Readonly<Record<string, number>>)[type ?? 'SpaceVehicleLauncher'] ?? 0;
    const spec: UseSpec = { kind: v.kind as UseSpec['kind'], at: useFrame(number, at3(v.at), facing(v.facing_deg ?? 0, up), up), ...(type === undefined ? {} : { type }), ...(v.whole_place ? { desk: 'block' as const, ...(STANDING.has(number) ? {} : { seat: 'block' as const }) } : {}), ...(v.attach_to === undefined ? {} : { attachTo: v.attach_to }) };
    const add = addUseEdit(key, spec);
    const edits: Edit[] = [add];
    if (v.firing_point) {
      // The station's id is what a trial gives it.
      const tried = questions.applied(pair, { one: add });
      const had = new Set(roomUses(pair.design, pair.companion, key).flatMap((u) => u.parts));
      const station = roomUses(tried.design, tried.companion, key).flatMap((u) => u.parts).find((id) => !had.has(id) && questions.part(tried.design, id)?.type === number)!;
      edits.push(setFiringPoint(station, { at: at3(v.firing_point), ...(v.firing_part === undefined ? {} : { part: v.firing_part }) }));
    }
    return roomStep(s, tool, 'Add to room', edits, (after, before) => {
      const had = new Set(roomUses(before.design, before.companion, key).flatMap((u) => u.parts));
      const made = roomUses(after.design, after.companion, key).filter((u) => u.parts.some((p) => !had.has(p)));
      const fires = v.firing_point ? made.flatMap((u) => u.parts).map((id) => firingWords(after.design, after.companion, id)).filter((w) => w !== null) : [];
      return [`Added a ${v.kind}${v.type === undefined ? '' : ` (${v.type})`} to ${row.name} at ${point(v.at as number[])}${made.length ? `, part ${made[0]!.parts[0]}` : ''}.`, ...fires, ...(MARKS[v.kind] ? [MARKS[v.kind]!] : []), ...made.flatMap((u) => u.troubles)];
    });
  },
);

// setFiringPoint.
const setFiring = roomTool(
  'set_firing_point',
  "Moves where a fire control station or console fires from: its shots, flash and sound start there. Any place will do, since shots pass through your own ship. Give at, with part to tie the point to what is there, or at_station: true to put it back. Moving the station leaves a picked point where it is.",
  {
    station: { type: 'integer', required: true, description: 'the fire control station or console, by part id' },
    at: { type: 'array', description: 'the point, in the ship', schema: POINT },
    part: PICKED_PART,
    at_station: { type: 'boolean', description: 'back to the middle of the station, and with it from then on' },
  },
  (s, v) => {
    const tool = 'set_firing_point';
    if ((v.at === undefined) === (v.at_station !== true)) refuse(tool, 'give at, or at_station: true, one of the two.');
    if (v.part !== undefined && !v.at) refuse(tool, 'part goes with at.');
    const { design } = pairOf(s, tool);
    for (const id of [v.station, v.part]) if (id !== undefined && !questions.part(design, id)) refuse(tool, `the ship has no part ${id}.`);
    const from: FireFrom = v.at ? { at: at3(v.at), ...(v.part === undefined ? {} : { part: v.part }) } : 'station';
    return roomStep(s, tool, 'Move firing point', [setFiringPoint(v.station, from)], (after) => `Part ${v.station}: ${firingWords(after.design, after.companion, v.station) ?? 'its firing point is moved.'}`);
  },
);

// attachUse.
const attachUse = roomTool('attach_to_object', 'Has a station, screen, seat or berth take its place from an object and move with it.', { part: { type: 'integer', required: true, description: 'the station, screen, seat or berth' }, to: { type: 'integer', description: 'the object; left out, it stays where it is from then on' } }, (s, v) =>
  roomStep(s, 'attach_to_object', v.to === undefined ? 'Detach' : 'Attach', [attachUseEdit(v.part, v.to)], () => (v.to === undefined ? `Part ${v.part} stays where it is now.` : `Part ${v.part} moves with part ${v.to} now.`)));

/** The stations whose user stands: they get no seat. */
const STANDING: ReadonlySet<number> = new Set(Object.entries(PART_TYPES as Readonly<Record<string, number>>).filter(([n]) => /^Station(Medic|Transporter)/.test(n)).map(([, t]) => t));
/** A use is a place in the game, and what people see there is a model of its own. */
const MARKS: Readonly<Record<string, string>> = {
  station: 'It is the place someone works at, not furniture: whole_place adds a plain desk and seat, or they are models of your own (place_prop, or Mesh parts in the room\'s group).',
  seat: 'It is the place someone sits at, not furniture: the seat is a model of your own (place_prop, or Mesh parts in the room\'s group).',
  berth: 'It is where one crew member starts, not a bed: a bed is a model of your own, and several berths may share one spot.',
  post: 'It is where someone stands, with nothing to see there.',
};

const SOLID: Readonly<Record<Solidity, string>> = { through: 'People walk through', block: 'One box stops people at', shape: 'People are stopped by the shape of' };
// setSolid, solidityOf.
const setSolid = roomTool('set_collision', 'Sets how objects meet people.', { parts: { type: 'array', required: true, items: { type: 'integer' }, description: 'the objects' }, how: { type: 'string', required: true, description: 'through: people walk through; block: one box stops them; shape: its shape does, so people pass under an arch', schema: { type: 'string', enum: ['through', 'block', 'shape'] } } }, (s, v) => {
  if (!v.parts.length) refuse('set_collision', 'name an object or more.');
  const ids = (v.parts as number[]).map(String);
  return roomStep(s, 'set_collision', 'Change how objects meet people', [setSolidEdit(v.parts as number[], v.how as Solidity)], () => `${SOLID[v.how as Solidity]} ${ids.length === 1 ? 'part' : 'parts'} ${listed(ids)} now.`);
});

// layCrewPaths, pathScore. In place of the plain generateWalkPaths tool. Paths laid and kept, and the berths and stations still not reached, by room.
const generateWalkPaths = roomTool('generate_walk_paths', "Lays the crew's paths through the rooms they use, in few and long legs. Paths that still pass stay, and those laid by hand always do.", { rooms: { type: 'array', items: { type: 'string' }, description: 'these rooms alone, by name' }, replace: { type: 'boolean', description: 'lay all the paths Drydock keeps anew' }, keep: { type: 'boolean', description: 'lay them again when rooms change, kept with the ship; given alone, it only sets this' } }, (s, v) => {
  const tool = 'generate_walk_paths';
  if (v.keep !== undefined && !v.rooms && !v.replace) {
    return roomStep(s, tool, v.keep ? 'Turn on automatic crew paths' : 'Turn off automatic crew paths', [keepCrewPaths(v.keep)], () => [v.keep ? 'Drydock lays the crew paths again when rooms change, from now on.' : 'Drydock leaves the crew paths as they are when rooms change, from now on.']);
  }
  const pair = pairOf(s, tool);
  const rows = roomsOf(pair.design, pair.companion);
  const found = rows.filter((r) => r.key === null && r.kind !== 'look-only');
  if (!v.rooms && !rows.some((r) => r.key !== null) && found.length) refuse(tool, `all ${plural(found.length, 'room')} of this ship ${found.length === 1 ? 'was' : 'were'} made outside Drydock, which lays paths only in rooms it keeps track of. Ask the user whether it may; with a yes, call take_over_room with all: true, then this again.`);
  const rooms = v.rooms ? keptRooms(tool, pair, v.rooms as string[]).map((r) => r.key) : undefined;
  if (rooms && !rooms.length) refuse(tool, 'name a room or more, or leave rooms out for the whole ship.');
  return roomStep(s, tool, 'Lay crew paths', [layCrewPaths({ ...(rooms ? { rooms } : {}), ...(v.replace ? { replace: true } : {}) }), ...(v.keep === undefined ? [] : [keepCrewPaths(v.keep)])], (after, before) => {
    const [was, now] = [before, after].map((p) => pathScore(p.design, p.companion));
    // A part each: what the record says of the paths tells which are new, which stayed and which are the user's.
    const paths = (p: Pair): Map<number, string> => new Map(Object.values(recordsOf(p.companion)?.rooms ?? {}).flatMap((r) => r.parts.filter((x) => x.job === 'path' && x.part !== null).map((x) => [x.part!, x.whose] as const)));
    const [old, all] = [paths(before), paths(after)];
    const moved = new Set(questions.between(before.design, after.design).changed);
    const fresh = [...all.keys()].filter((id) => !old.has(id) || moved.has(id)).length;
    const lines = [`Crew paths: ${fresh} laid, ${all.size - fresh} kept as they were.`];
    if (was!.unreached !== now!.unreached) lines.push(`Trips from a berth to a station with no way: ${now!.unreached}, ${was!.unreached} before.`);
    if (now!.stopped) lines.push(`Trips over a path that runs into something: ${now!.stopped}. The check names the paths.`);
    if (!v.rooms && found.length) lines.push(`${plural(found.length, 'room')} made outside Drydock ${found.length === 1 ? 'was' : 'were'} left out: ${listed(found.map((r) => r.name), 4)}. take_over_room takes them over, with the user's yes.`);
    return lines;
  });
});

export const useTools: readonly ToolDef[] = Object.freeze([addUse, setFiring, attachUse, setSolid, generateWalkPaths]);
