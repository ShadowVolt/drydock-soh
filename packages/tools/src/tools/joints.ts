// SPDX-License-Identifier: MIT
// Claude's tools for what joins rooms: doors, openings, windows, corridors, stairs, lifts and entrances, each change one undo
// step. add_door_between and add_window keep working beside them. A joint is named as list_rooms with room gives it.
import {
  addCorridor as addCorridorEdit, addEntrance as addEntranceEdit, addLiftLink, addRoomLink, addSteps as addStepsEdit, closeGap as closeGapEdit, DOOR_PLAY_SIZES, editCorridor, findAnotherWay, heightAboveFloor, heightOfCeiling, markEntrance, removeRoomLink, roomGrab, setLiftLink, setRoomLink, unmarkEntrance, wallsAt,
  type Corner, type Leg, type LiftLinkStop, type Mat4, type RoomLink, type RoomRecord, type RoomRow, type Run, type Vec3,
} from '@drydock-soh/core/api';
import type { Pair } from '../questions';
import type { ToolDef } from '../tool';
import { add, applied, axis, cornersOf, cross, doorway, dot, facing, facingDeg, facingWalls, floorAndCeilingAt, floorPoints, frameOf, inverse, level, nearestWall, onFloor, placeOf, runLength, sharedWall, sub, unit, upright, wallsOf, within } from './room-shapes';
import { at3, BULGE, calledOf, CORNERS, freeName, keptRoom, KIND_WORDS, linkNamed, linkWords, listed, madeIn, num, OWN_PICTURES, FLAT_COLOR, pairOf, plural, point, POINT, recordsOf, refuse, REPLACE_WALKED, ROOM, roomsOf, roomStep, roomTool, walkedToo, type KeptRoom } from './room-tool';

const JOINT = { type: 'string', required: true, description: 'the joint\'s key, such as "link-4", or its two rooms, "Galley - Hall"' } as const;
const CREW = { type: 'boolean', description: 'crew use it' } as const;
const FEET = { type: 'number', description: 'in feet' } as const;

/** A new opening's and window's size, and how high a window starts, where nobody said. */
const OPENING_FT = [5, 8] as const, WINDOW_FT = [4, 3] as const, SILL_FT = 3;
/** A new corridor's section: 2 m wide, 3 m high, as the core has it (rust/src/interior/corridors.rs). */
const CORRIDOR_FT = [6.561679790026247, 9.84251968503937] as const;

const linkOf = (pair: Pair, key: string): RoomLink => recordsOf(pair.companion)!.links[key]! as RoomLink;
const roomOf = (pair: Pair, key: string): RoomRecord => recordsOf(pair.companion)!.rooms[key]! as RoomRecord;
const upOf = (pair: Pair, key: string): Vec3 => axis(roomOf(pair, key).frame, 2);
const back = (v: Vec3): Vec3 => [-v[0], -v[1], -v[2]];
/** A box round an outline: its width, its height and how high it starts. */
function boxOf(o: readonly Corner[]): { width: number; height: number; low: number; middle: number } {
  const [xs, ys] = [o.map((c) => c.at[0]), o.map((c) => c.at[1])];
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  return { width: x1 - x0, height: y1 - y0, low: y0, middle: (x0 + x1) / 2 };
}

// ------------------------------------------------------------------ a joint in list_rooms

const fine = (x: number): number => Math.round(x * 100) / 100 || 0;
const finely = (p: readonly number[]): string => `(${p.map(fine).join(', ')})`;
/** Where an end of a joint is in the ship; null for one whose room is gone. */
function endAt(pair: Pair, e: RoomLink['ends'][number]): Mat4 | null {
  if (!('room' in e)) return e.at;
  const r = recordsOf(pair.companion)!.rooms[e.room];
  return r ? within(r.frame, e.at) : null;
}
/** What Drydock remembers of making a joint (rust/src/interior/keep.rs LinkMade), as far as it is told here. */
const madeOf = (l: RoomLink): { readonly stops?: readonly { readonly name?: string }[]; readonly size?: Vec3; readonly width?: number } => (l.extra as { made?: object } | undefined)?.made ?? {};

/** A joint of the room `from` with its place and size, as set_link, add_steps and set_lift take them; a lift with a line for each stop. */
export function jointLines(pair: Pair, key: string, from: string): string[] {
  const l = linkOf(pair, key);
  const head = `- ${linkWords(pair.companion, key, from)}`;
  const made = madeOf(l);
  if (l.kind === 'lift') {
    const rows = roomsOf(pair.design, pair.companion);
    const stops = l.ends.map((e, i) => {
      const name = made.stops?.[i]?.name;
      const at = endAt(pair, e);
      const row = 'room' in e ? rows.find((r) => r.key === e.room) : undefined;
      if (!at || !row || !('room' in e)) return `  no room at this stop${at ? `, ${finely(placeOf(at))}` : ''}: set_lift without it takes it out`;
      return `  ${JSON.stringify({ room: calledOf(row, rows), at: placeOf(at).map(fine), ...(name ? { name } : {}), facing_deg: fine(facingDeg(axis(at, 0), upOf(pair, e.room))) })}`;
    });
    return [`${head}; ${made.size ? `car ${made.size.map(fine).join(' by ')} ft, ` : ''}${l.crew ? 'for crew too' : 'for players only'}. Its stops, as set_lift takes them:`, ...stops];
  }
  const ends = l.ends.map((e) => endAt(pair, e));
  if (['stairs', 'ladder', 'slope'].includes(l.kind)) return [`${head}; from ${ends.map((m) => (m ? finely(placeOf(m)) : 'a room that is gone')).join(' to ')}${made.width ? `, ${fine(made.width)} ft wide` : ''}`];
  const at = ends[0];
  if (!at || !l.outline.length) return [head];
  const box = boxOf(l.outline);
  const lies = liesIn(pair, l);
  // The place set_link takes: in a floor or a ceiling the outline's own; else on the floor under it, also for an outline drawn about its middle.
  if (lies) return [`${head}; ${fine(box.width)} by ${fine(box.height)} ft in the ${lies} at ${finely(placeOf(at))}${rimWords(l, lies)}`];
  return [`${head}; ${fine(box.width)} by ${fine(box.height)} ft at ${finely(applied(at, [0, Math.min(box.low, 0), 0]))}${box.low > 0.01 ? `, ${fine(box.low)} ft over the floor` : ''}${rimWords(l, null)}`];
}

/** An axis this near a room's up is that of a floor or a ceiling (rust/src/interior/passage.rs HATCH). */
const HATCH = 0.9;
type Flat = 'floor' | 'ceiling';
/** Whether a joint is in the floor or the ceiling of its first room; null in a wall. */
function liesIn(pair: Pair, l: RoomLink): Flat | null {
  const e = l.ends[0];
  const at = e && endAt(pair, e);
  if (!at || !('room' in e)) return null;
  const along = dot(axis(at, 2), upOf(pair, e.room));
  return Math.abs(along) > HATCH ? (along > 0 ? 'floor' : 'ceiling') : null;
}
/** What holds people at an opening to space, by the barrier that is there (rust/src/interior/rim.rs). */
function rimWords(l: RoomLink, lies: Flat | null): string {
  if (l.kind !== 'opening' || !l.ends.some((e) => 'outside' in e)) return '';
  if (l.parts.some((p) => p.key === 'rim' && p.part !== null)) return ', people held at its rim';
  return lies === 'floor' ? ', nobody held at its rim' : '';
}
/** The openings to space of a room by which people can fall out, each with where it is. Nobody falls out through a ceiling, nor through one that starts too high for the barrier they asked for. */
export function openRims(pair: Pair, room: string): string[] {
  return Object.keys(recordsOf(pair.companion)!.links).flatMap((key) => {
    const l = linkOf(pair, key);
    if (l.kind !== 'opening' || !l.ends.some((e) => 'outside' in e) || !l.ends.some((e) => 'room' in e && e.room === room)) return [];
    const [rim, lies] = [l.parts.find((p) => p.key === 'rim'), liesIn(pair, l)];
    const held = rim ? rim.part !== null : (l.extra as { hold?: unknown } | undefined)?.hold === true;
    return held || lies === 'ceiling' ? [] : [`${key} in ${lies === 'floor' ? 'the floor' : 'a wall'}`];
  });
}

/** A place on a room's floor or ceiling, and the way into the room there. */
interface FlatSpot {
  readonly lies: Flat;
  readonly at: Vec3;
  readonly into: Vec3;
}
/** The floor or the ceiling of a room by a place, the nearer one when `lies` doesn't say. */
function flatSpot(pair: Pair, room: string, at: Vec3, lies: Flat | null): FlatSpot | null {
  const up = upOf(pair, room);
  const drawn = floorAndCeilingAt(roomOf(pair, room), at);
  // A model, a corridor or a hull's inside: what the game finds under and over the place.
  const PROBE_FT = 3;
  const found = (which: Flat): FlatSpot | null => {
    const k = which === 'floor' ? 1 : -1;
    const from = add(at, up, k * PROBE_FT);
    const far = which === 'floor' ? heightAboveFloor(pair.design, from, null, up) : heightOfCeiling(pair.design, from, null, up);
    return far > 0 ? { lies: which, at: add(from, up, -k * far), into: k > 0 ? up : back(up) } : null;
  };
  const of = (which: Flat): FlatSpot | null => (drawn ? { lies: which, ...drawn[which] } : found(which));
  const near = (['floor', 'ceiling'] as const).filter((x) => !lies || x === lies).flatMap((x) => of(x) ?? []).map((s) => ({ s, far: Math.hypot(...sub(s.at, at)) }));
  return near.filter((x) => x.far <= NEAR_FT).sort((a, b) => a.far - b.far)[0]?.s ?? null;
}
/** The frame of an opening in a floor or a ceiling: its x the room's own, its z into the room. In a ceiling its y runs to the room's back. */
function flatFrame(pair: Pair, room: string, s: FlatSpot): Mat4 {
  const fore = axis(roomOf(pair, room).frame, 1);
  const y = level(s.lies === 'floor' ? fore : back(fore), s.into)!;
  return frameOf(cross(y, s.into), y, s.into, s.at);
}
/** Corners as a tool takes them for a floor or a ceiling, seen from above, in the frame of the opening there. */
function flatCorners(list: readonly unknown[], lies: Flat, std: Mat4, frame: Mat4 = std): Corner[] {
  const given = cornersOf(list);
  const n = given.length;
  // Seen from below the outline runs the other way round, so each bend goes with the side it was on.
  const own = lies === 'floor' ? given : given.map((_, i) => ({ at: [given[n - 1 - i]!.at[0], -given[n - 1 - i]!.at[1]] as const, bulge: given[(2 * n - 2 - i) % n]!.bulge }));
  const to = inverse(frame);
  return own.map((c) => {
    const p = frame === std ? c.at : applied(to, applied(std, [c.at[0], c.at[1], 0]));
    return c.bulge ? { at: [p[0], p[1]] as const, bulge: c.bulge } : { at: [p[0], p[1]] as const };
  });
}
/** A box round the middle of a frame. */
const boxAbout = (width: number, height: number): Corner[] => doorway(width, height, -height / 2);

/** Where a joint of the room goes: on the floor in its wall, the way into the room, and how much wall there is. */
interface Spot {
  readonly at: Vec3;
  readonly into: Vec3;
  readonly up: Vec3;
  readonly width: number;
  readonly height: number;
}
/** How far off a wall or its floor a place may be and still mean it. */
const NEAR_FT = 4;

/** `at` on the wall's plane, and on its floor when it is near it. */
function onWall(at: Vec3, foot: Vec3, out: Vec3, up: Vec3): Vec3 {
  const p = add(at, out, -dot(sub(at, foot), out));
  const high = dot(sub(p, foot), up);
  return Math.abs(high) < 1.5 ? add(p, up, -high) : p;
}
/** The wall of a room from a hull part or a model at a place higher up than a foot of it is near: the one that people would run into there. Null for none, and in a drawn room. */
function wallHigherUp(pair: Pair, room: string, at: Vec3): Spot | null {
  const { frame, seen } = roomOf(pair, room);
  if (seen.kind === 'pieces' || seen.kind === 'run') return null;
  const up = axis(frame, 2);
  const g = roomGrab(pair.design, pair.companion, { room, of: 'hull', at, toward: sub(add(placeOf(frame), up), at), nearFt: NEAR_FT });
  const into = g && g.held === 'wall' ? level(back(g.out), up) : null;
  if (!g || !into || Math.hypot(...sub(g.at, at)) > NEAR_FT) return null;
  return { at: g.at, into, up, width: Infinity, height: Infinity };
}
function spotFor(tool: string, pair: Pair, from: KeptRoom, to: KeptRoom | null, at: Vec3 | undefined): Spot {
  const mine = wallsOf(pair, from.key);
  const shared = to && sharedWall(mine, wallsOf(pair, to.key), at);
  if (shared && at && Math.hypot(...sub(onWall(at, shared.at, shared.out, shared.up), shared.at)) > shared.width / 2 + NEAR_FT) refuse(tool, `${from.row.name} and ${to!.row.name} don't share a wall at ${point(at)}; the middle of the wall they share is at ${point(shared.at)}.`);
  if (shared) return { at: at ? onWall(at, shared.at, shared.out, shared.up) : shared.at, into: back(shared.out), up: shared.up, width: shared.width, height: shared.height };
  if (!at) return refuse(tool, to ? `${from.row.name} and ${to.row.name} share no wall. by 'corridor' joins rooms that stand apart, move_rooms brings them together, and at says a place of your own.` : `say where: at, on the floor in a wall of ${from.row.name}.`);
  const near = nearestWall(mine, at);
  if (!near || near.far > NEAR_FT) return wallHigherUp(pair, from.key, at) ?? refuse(tool, `there is no wall of ${from.row.name} at ${point(at)}${near ? `; the foot of the nearest is at ${point(near.at)}, and sill says how high over it a joint starts` : ''}.`);
  const w = near.wall;
  return { at: onWall(at, near.at, w.out, w.up), into: back(w.out), up: w.up, width: dot(sub(w.b, w.a), sub(w.b, w.a)) ** 0.5, height: w.height };
}

/** The words for a joint's own outline, where a box won't do. */
const SHAPE = { type: 'array', description: `its outline in the room, in place of width, height and sill: ${BULGE}. In a wall x and y from the middle on the floor; in a floor or a ceiling seen from above, x along the room's x and y along its y, from at`, schema: { ...CORNERS, minItems: 3 } } as const;
const HOLD = { type: 'boolean', description: "an opening to the outside: an unseen barrier keeps people from stepping off its rim, and a ship comes in over it. Left out: nobody is held" } as const;
const WIDTH = { type: 'number', description: "in feet; in a floor or a ceiling along the room's x" } as const;
const HEIGHT = { type: 'number', description: "in feet; in a floor or a ceiling along the room's y" } as const;
/** For a joint to the outside: the shape it has where it comes out of the hull. */
const OUTER = { type: 'array', description: `to the outside: its outline at the hull; the shaft between the two is made to fit, and again when the hull changes. In the plane of the opening in the room, x and y as for shape: ${BULGE}. As in the room when left out`, schema: { ...CORNERS, minItems: 3 } } as const;

/** Where a joint to the outside goes in a floor or a ceiling; null for one in a wall. */
function flatFor(tool: string, pair: Pair, from: KeptRoom, at: Vec3 | undefined, lies: Flat | 'wall' | undefined): FlatSpot | null {
  if (lies === 'wall') return null;
  if (!at) return lies ? refuse(tool, `say where: at, on the ${lies} of ${from.row.name}.`) : null;
  const near = lies ? null : nearestWall(wallsOf(pair, from.key), at);
  if (near && near.far <= NEAR_FT) return null;
  const spot = flatSpot(pair, from.key, at, lies ?? null);
  if (!spot && !lies && wallHigherUp(pair, from.key, at)) return null;
  if (!spot) return refuse(tool, `there is no ${lies ?? 'wall, floor or ceiling'} of ${from.row.name} within ${NEAR_FT} ft of ${point(at)}${near ? `; the foot of the nearest wall is at ${point(near.at)}, and sill says how high over it a joint starts` : ''}.`);
  return spot;
}

// wallsAt, addRoomLink, addCorridor({ join }). What was made and where, or the reason it can't be, with what would.
const joinRooms = roomTool(
  'join_rooms',
  'Joins two rooms, or a room and the outside, by a door, opening or window in their wall or by a corridor between them, with the hidden parts it needs. To the outside it goes through a wall, a floor or a ceiling, at any size: an opening there is a bay without a door that ships fly into.',
  {
    from: ROOM,
    to: { type: 'string', required: true, description: "the other room's name, or 'outside'" },
    by: { type: 'string', required: true, description: 'how', schema: { type: 'string', enum: ['door', 'opening', 'window', 'corridor'] } },
    at: { type: 'array', description: 'where in the wall: on the floor, or higher up, where it is to start; to the outside also a place on a floor or a ceiling. The middle of the shared wall when left out', schema: POINT },
    in: { type: 'string', description: 'to the outside: what of the room it goes through. Left out: a wall within 4 ft of at, else the floor or the ceiling there', schema: { type: 'string', enum: ['wall', 'floor', 'ceiling'] } },
    width: WIDTH,
    height: HEIGHT,
    shape: SHAPE,
    sill: { type: 'number', description: 'how high it starts over the floor; 3 for a window' },
    door_part: { type: 'integer', description: 'a door part that is there already' },
    outer: OUTER,
    hold: HOLD,
    crew: CREW,
  },
  (s, v) => {
    const tool = 'join_rooms';
    const pair = pairOf(s, tool);
    const outside = v.to.trim().toLowerCase() === 'outside';
    const from = keptRoom(tool, pair, v.from);
    const to = outside ? null : keptRoom(tool, pair, v.to);
    const names = `${from.row.name} and ${to ? to.row.name : 'the outside'}`;
    if (to && to.key === from.key) refuse(tool, 'name two rooms. add_steps joins two levels of one room.');
    if (v.outer && (!outside || v.by === 'corridor')) refuse(tool, 'outer goes with a joint to the outside.');
    if (v.door_part !== undefined && v.by !== 'door') refuse(tool, 'door_part goes with a door.');
    if (v.in !== undefined && !outside) refuse(tool, 'in goes with a joint to the outside; add_steps joins two rooms through a floor.');
    if (v.hold !== undefined && (!outside || v.by !== 'opening')) refuse(tool, 'hold goes with an opening to the outside.');
    if (v.shape && v.by === 'corridor') refuse(tool, 'shape goes with a door, an opening or a window.');
    if (v.shape && (v.width !== undefined || v.height !== undefined || v.sill !== undefined)) refuse(tool, 'shape says the size, so leave out width, height and sill.');
    if (v.by === 'corridor') {
      if (!to) return refuse(tool, 'a corridor runs between two rooms; add_corridor draws one that ends anywhere.');
      if (v.sill !== undefined || v.crew !== undefined) refuse(tool, "sill and crew don't go with a corridor; set_room changes who uses it.");
      const two = facingWalls(wallsOf(pair, from.key), wallsOf(pair, to.key), v.at && at3(v.at));
      if (!two) return refuse(tool, `no wall of ${from.row.name} or ${to.row.name} is wide enough for a corridor.`);
      const join = two.map((d) => upright(d.at, back(d.wall.out), d.wall.up)) as unknown as readonly [Mat4, Mat4];
      return roomStep(s, tool, 'Add corridor', [addCorridorEdit({ join, rooms: [from.key, to.key], ...(v.width === undefined ? {} : { width: v.width }), ...(v.height === undefined ? {} : { height: v.height }) })], (after, before) => {
        const key = madeIn('rooms', before.companion, after.companion)[0]!;
        return `Joined ${names} by ${corridorWords(after, key)}, its openings at ${listed(two.map((d) => point(d.at)))}: ${listed(madeIn('links', before.companion, after.companion))}.`;
      });
    }
    const kind = v.by as 'door' | 'opening' | 'window';
    const flat = outside ? flatFor(tool, pair, from, v.at && at3(v.at), v.in as Flat | 'wall' | undefined) : null;
    const door = outside ? DOOR_PLAY_SIZES.hatch : DOOR_PLAY_SIZES.interior;
    const [w, h] = kind === 'door' ? [door.widthFt, door.heightFt] : kind === 'opening' ? OPENING_FT : WINDOW_FT;
    const said = (after: Pair, before: Pair, size: string, where: string): string => {
      const key = madeIn('links', before.companion, after.companion)[0]!;
      const by = kind === 'opening' ? 'an opening' : `a ${kind}`;
      return `${linkOf(after, key).gap ? `Put ${names} ${by} between, but not joined` : `Joined ${names} by ${by}`}, ${key}, ${size} ${where}.`;
    };
    const uncut = (at: Mat4, outline: readonly Corner[]): string[] => wallsAt(pair.design, pair.companion, at, outline).filter((x) => !x.canCut)
      .map((x) => `The wall of part ${x.part} is not cut there: ${x.whyNot ?? 'it can\'t be'}. Cut it yourself, or the opening stays shut.`);
    const more = { ...(v.door_part === undefined ? {} : { door: v.door_part }), ...(v.hold === undefined ? {} : { hold: v.hold }), ...(v.crew === undefined ? {} : { crew: v.crew }) };
    const sizeOf = (o: readonly Corner[]): string => `${num(boxOf(o).width)} by ${num(boxOf(o).height)} ft`;
    if (flat) {
      if (v.sill !== undefined) refuse(tool, `sill goes with a wall, and this is in the ${flat.lies}.`);
      const at = flatFrame(pair, from.key, flat);
      const [width, height] = [v.width ?? w, v.height ?? h];
      if (width <= 0 || height <= 0) refuse(tool, 'width and height are over 0.');
      const outline = v.shape ? flatCorners(v.shape, flat.lies, at) : boxAbout(width, height);
      const whole = uncut(at, outline);
      return roomStep(s, tool, `Add ${kind}`, [addRoomLink({ kind, from: from.key, to: 'outside', at, outline, ...(v.outer ? { outer: flatCorners(v.outer, flat.lies, at) } : {}), ...more })], (after, before) => [said(after, before, sizeOf(outline), `in the ${flat.lies} at ${point(flat.at)}`), ...whole]);
    }
    const spot = spotFor(tool, pair, from, to, v.at && at3(v.at));
    const sill = v.sill ?? (kind === 'window' ? Math.min(SILL_FT, Math.max(0, spot.height - (v.height ?? h) - 0.5)) : 0);
    // A size nobody gave is no larger than the wall; one that was given is taken as it is, and the core says what it thinks of it.
    const [width, height] = [v.width ?? Math.min(w, Math.max(spot.width - 0.5, 1)), v.height ?? Math.min(h, Math.max(spot.height - sill - 0.2, 1))];
    if (width <= 0 || height <= 0) refuse(tool, 'width and height are over 0.');
    const at = upright(spot.at, spot.into, spot.up);
    const outline = v.shape ? cornersOf(v.shape) : doorway(width, height, sill);
    const whole = uncut(at, outline);
    return roomStep(
      s, tool, `Add ${kind}`,
      [addRoomLink({ kind, from: from.key, to: to ? to.key : 'outside', at, outline, ...(v.outer ? { outer: cornersOf(v.outer) } : {}), ...more })],
      (after, before) => [said(after, before, sizeOf(outline), `at ${point(spot.at)}`), ...whole],
    );
  },
);

// setRoomLink.
const setLink = roomTool('set_room_joint', 'Moves or changes a door, opening or window. The old hole closes and the new one is cut. A new width or height makes its shape a plain box. door puts a plain door into an opening, or takes the door out and leaves the opening.', { link: JOINT, at: { type: 'array', description: 'its new place, on the floor in the wall, or on the floor or the ceiling it is in', schema: POINT }, width: WIDTH, height: HEIGHT, shape: SHAPE, door: { type: 'boolean', description: 'with a door or without' }, outer: OUTER, hold: HOLD, crew: CREW }, (s, v) => {
  const tool = 'set_room_joint';
  const pair = pairOf(s, tool);
  const key = linkNamed(tool, pair.design, pair.companion, v.link);
  const l = linkOf(pair, key);
  if (!['door', 'opening', 'window', 'entrance'].includes(l.kind)) refuse(tool, `${key} is ${l.kind === 'lift' ? 'a lift: set_lift changes it' : 'steps: delete_room_joint and add_steps lay them anew'}.`);
  const sized = v.width !== undefined || v.height !== undefined;
  if (!v.at && !sized && !v.shape && !v.outer && v.door === undefined && v.hold === undefined && v.crew === undefined) refuse(tool, 'say what to change: at, width, height, shape, door, outer, hold or crew.');
  if (v.shape && sized) refuse(tool, 'shape says the size, so leave out width and height.');
  if (v.outer && !l.ends.some((e) => 'outside' in e)) refuse(tool, `${key} doesn't go to the outside, so it has no outer.`);
  const was = boxOf(l.outline);
  const [width, height] = [v.width ?? was.width, v.height ?? was.height];
  if (width <= 0 || height <= 0) refuse(tool, 'width and height are over 0.');
  const lies = liesIn(pair, l);
  // A new size keeps the sill and the middle, and is a plain box. In a floor or a ceiling it keeps the middle both ways.
  let outline: readonly Corner[] | undefined = sized ? doorway(width, height, lies ? was.low + (was.height - height) / 2 : was.low).map((c) => ({ at: [c.at[0] + was.middle, c.at[1]] as const })) : undefined;
  let outer: readonly Corner[] | undefined;
  let at: Mat4 | undefined;
  let place = '';
  if (lies) {
    const end = l.ends[0] as { readonly room: string };
    const old = endAt(pair, l.ends[0]!)!;
    let spot: FlatSpot = { lies, at: placeOf(old), into: axis(old, 2) };
    if (v.at) {
      spot = flatSpot(pair, end.room, at3(v.at), lies) ?? refuse(tool, `there is no ${lies} of ${roomOf(pair, end.room).name} within ${NEAR_FT} ft of ${point(at3(v.at))}.`);
      // Turned as it was.
      const y = level(axis(old, 1), spot.into)!;
      at = frameOf(cross(y, spot.into), y, spot.into, spot.at);
      place = ` in the ${lies} at ${point(spot.at)}`;
    }
    const std = flatFrame(pair, end.room, spot);
    if (v.shape) outline = flatCorners(v.shape, lies, std, at ?? old);
    if (v.outer) outer = flatCorners(v.outer, lies, std, at ?? old);
  } else {
    if (v.shape) outline = cornersOf(v.shape);
    if (v.outer) outer = cornersOf(v.outer);
  }
  if (v.at && !lies) {
    const end = l.ends[0];
    if (!end || !('room' in end)) return refuse(tool, `the first room of ${key} is gone, so there is no wall to put it in.`);
    const row = (k: string): KeptRoom => ({ key: k, row: { name: roomOf(pair, k).name } as RoomRow });
    const far = l.ends[1];
    const spot = spotFor(tool, pair, row(end.room), far && 'room' in far && recordsOf(pair.companion)!.rooms[far.room] ? row(far.room) : null, at3(v.at));
    // An outline drawn about its middle stands on the floor all the same.
    at = upright(add(spot.at, spot.up, was.low < 0 ? -was.low : 0), spot.into, spot.up);
    place = ` at ${point(spot.at)}`;
  }
  const boxed = sized && (l.outline.length !== 4 || l.outline.some((c) => c.bulge)) ? ' Its shape is a plain box now.' : '';
  return roomStep(s, tool, 'Change connection', [setRoomLink(key, { ...(at ? { at } : {}), ...(outline ? { outline } : {}), ...(v.door === undefined ? {} : { door: v.door ? {} : 'none' }), ...(outer ? { outer } : {}), ...(v.hold === undefined ? {} : { hold: v.hold }), ...(v.crew === undefined ? {} : { crew: v.crew }) })], (after) => {
    const now = boxOf(linkOf(after, key).outline);
    return `${linkWords(after.companion, key)}, now ${num(now.width)} by ${num(now.height)} ft${place}${v.crew === undefined ? '' : v.crew ? ', for crew too' : ', not for crew'}.${boxed}`;
  });
});

// removeRoomLink, unmarkEntrance.
const removeLink = roomTool('delete_room_joint', 'Deletes a joint of any kind with the parts Drydock keeps for it, and closes the hole in the wall.', { link: JOINT }, (s, v) => {
  const tool = 'delete_room_joint';
  const pair = pairOf(s, tool);
  const key = linkNamed(tool, pair.design, pair.companion, v.link);
  const planned = linkOf(pair, key).planned;
  return roomStep(s, tool, planned ? 'Remove placeholder' : 'Remove connection', [planned ? unmarkEntrance(key) : removeRoomLink(key)], () => `Deleted ${linkWords(pair.companion, key)}.`);
});

// closeGap, findWay and findAnotherWay. Joined, or the one reason why not and what is offered.
const closeGap = roomTool('rejoin_rooms', 'Joins the two sides of a gap again, or says why they do not meet.', { link: JOINT, another_way: { type: 'boolean', description: "lay a blocked corridor round what is in its way" } }, (s, v) => {
  const tool = 'rejoin_rooms';
  const pair = pairOf(s, tool);
  const key = linkNamed(tool, pair.design, pair.companion, v.link);
  const gap = linkOf(pair, key).gap;
  if (!gap) return { text: `${linkWords(pair.companion, key)}: it is joined already. Nothing was changed.` };
  return roomStep(s, tool, v.another_way ? 'Reroute hallway' : 'Join', [v.another_way ? findAnotherWay(key) : closeGapEdit(key)], (after) => (linkOf(after, key).gap ? `Still apart: ${linkWords(after.companion, key)}.` : v.another_way ? 'The corridor is laid another way.' : `The two sides of ${key} meet.`));
});

/** "Passage, 30 ft long, 6.6 by 9.8 ft". */
function corridorWords(pair: Pair, key: string): string {
  const r = roomOf(pair, key);
  return r.seen.kind === 'run' ? `${r.name}, ${num(runLength(r.seen.run))} ft long, ${num(r.seen.run.width)} by ${num(r.seen.run.height)} ft` : r.name;
}

/** As near as list_rooms gives a path: a point this close to an old one is that one. */
const LISTED_FT = 0.01;
const nearly = (a: readonly number[], b: readonly number[], far = 0.5): boolean => Math.hypot(a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!) < far;

/**
 * The run of a path of points in the corridor's frame, `turns` what each leg rolls it by. A leg that ends where one did before is that leg still, so the
 * doors in its side stay; one whose two ends both stay keeps the way its ends face and what a stretch added.
 */
function legsOf(first: readonly number[], points: readonly (readonly number[])[], turns: readonly number[] | undefined, was: Run | null): { start: Vec3; legs: Leg[] } {
  const before = was?.legs ?? [];
  const starts = before.map((_, i) => (i ? before[i - 1]!.to : was!.start));
  const places = [...(was ? [was.start] : []), ...before.map((l) => l.to)];
  const snap = (p: readonly number[]): Vec3 => places.find((q) => nearly(p, q, LISTED_FT)) ?? [p[0]!, p[1]!, p[2]!];
  const left = before.map((_, i) => i);
  const take = (i: number): number | undefined => (i < 0 ? undefined : left.splice(i, 1)[0]);
  const near = points.map((p) => take(left.findIndex((k) => nearly(p, before[k]!.to))));
  let most = before.reduce((n, l) => Math.max(n, Number(/^l(\d+)$/.exec(l.id)?.[1] ?? 0)), 0);
  const start = snap(first);
  let from = start;
  const legs = points.map((p, i) => {
    const k = near[i] ?? take(0);
    const old = k === undefined ? undefined : before[k];
    const end = snap(p);
    const same = k !== undefined && nearly(from, starts[k]!, LISTED_FT) && nearly(end, old!.to, LISTED_FT);
    from = end;
    const roll = turns ? turns[i] : old?.roll;
    const bulge = p[3] ? (same && old!.bulge !== undefined && Math.abs(old!.bulge - p[3]) < 1e-4 ? old!.bulge : p[3]) : 0;
    return { id: old?.id ?? `l${++most}`, to: end, ...(bulge ? { bulge } : {}), ...(roll ? { roll } : {}), ...(same && old!.facing ? { facing: old!.facing } : {}), ...(same && old!.jog ? { jog: old!.jog } : {}) };
  });
  return { start, legs };
}

// addCorridor({ run }), editCorridor for one that is there.
const addCorridor = roomTool(
  'add_corridor',
  'Lays a corridor along a path of points, or changes one that is there. It stretches when a room at its end moves, and has an opening of the size of a door where an end meets a room.',
  {
    corridor: { type: 'string', description: 'one that is there, to change' },
    name: { type: 'string', description: "a new one's name" },
    path: { type: 'array', description: 'left out, it stays. The middle of its floor, [x, y, z] in the ship, where it is rolled too; a fourth number bends the leg to that point (tan of a quarter of the arc\'s angle)', schema: { type: 'array', items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 4 }, minItems: 2 } },
    closed: { type: 'boolean', description: 'it ends where it starts' },
    width: { type: 'number', description: '6.6 when left out' },
    height: { type: 'number', description: '9.8 when left out' },
    roll_deg: { type: 'array', items: { type: 'number' }, description: 'how far it is rolled in all by the end of each leg, clockwise as one walks along it: [180] turns it over. To turn a hall over, give one leg' },
    walls: { type: 'string', description: "for a new one: 'plain' or 'none'", schema: { type: 'string', enum: ['plain', 'none'] } },
    own_pictures: { type: 'boolean', description: `for a new one: ${OWN_PICTURES}` },
    flat_color: { type: 'boolean', description: `for a new one: ${FLAT_COLOR}` },
    replace_walked: REPLACE_WALKED,
  },
  (s, v) => {
    const tool = 'add_corridor';
    const pair = pairOf(s, tool);
    const old = v.corridor === undefined ? null : keptRoom(tool, pair, v.corridor);
    const r = old && roomOf(pair, old.key);
    const was = r?.seen.kind === 'run' ? r.seen.run : null;
    if (r && !was) refuse(tool, `${r.name} isn't drawn as a path, so it has none to change; set_room_shape gives it another outline.`);
    if (old && (v.name !== undefined || v.walls !== undefined || v.own_pictures !== undefined || v.flat_color !== undefined)) refuse(tool, 'name, walls, own_pictures and flat_color are for a new corridor; set_room changes them on one that is there.');
    if (!old && v.replace_walked !== undefined) refuse(tool, 'replace_walked is for a corridor that is there.');
    if (!old && v.walls === undefined) refuse(tool, "say its walls: 'plain' (Drydock draws them) or 'none' (an open space to model in). Ask the user when they have not said.");
    if (!v.path && !old) refuse(tool, 'say where it runs: path.');
    if (!v.path && v.closed !== undefined) refuse(tool, 'closed goes with a path.');
    if (!v.path && v.width === undefined && v.height === undefined && !v.roll_deg) refuse(tool, 'say what to change: path, width, height or roll_deg.');
    const to = r ? inverse(r.frame) : null;
    const rolls = v.roll_deg as number[] | undefined;
    // The core adds each leg's roll to those before it.
    const turns = rolls?.map((deg, i) => ((deg - (i ? rolls[i - 1]! : 0)) * Math.PI) / 180);
    // A path is given and listed by its floor, which the core's own line leaves where the section is rolled.
    const floor = was && floorPoints(was);
    const seen: Run | null = was && { ...was, legs: was.legs.map((l, i) => ({ ...l, to: floor![i + 1]! })) };
    const oneEach = (legs: number): void => {
      if (rolls && rolls.length !== legs) refuse(tool, `roll_deg takes one number a leg: ${legs} here.`);
    };
    const drawn = (): Pick<Run, 'start' | 'legs' | 'closed'> => {
      if (!v.path) {
        oneEach(was!.legs.length);
        return { start: seen!.start, legs: turns ? seen!.legs.map(({ roll: _, ...l }, i) => (turns[i] ? { ...l, roll: turns[i]! } : l)) : seen!.legs, closed: seen!.closed };
      }
      const pts = (v.path as number[][]).map((p) => [...(to ? applied(to, [p[0]!, p[1]!, p[2]!]) : p.slice(0, 3)), p[3] ?? 0]);
      const closed = v.closed ?? was?.closed ?? false;
      if (closed && !nearly(pts[0]!, pts.at(-1)!, LISTED_FT)) pts.push([...pts[0]!.slice(0, 3), 0]);
      oneEach(pts.length - 1);
      return { ...legsOf(pts[0]!, pts.slice(1), turns, seen), closed };
    };
    const { start, legs, closed } = drawn();
    const asked: Run = { start, legs, closed, width: v.width ?? was?.width ?? CORRIDOR_FT[0], height: v.height ?? was?.height ?? CORRIDOR_FT[1], ...(was?.down ? { down: was.down } : {}), ...(was?.shape ? { shape: was.shape } : {}) };
    // The width alone moves no floor: the legs that are there stay.
    const made: Run = !v.path && v.height === undefined && !rolls ? { ...was!, width: asked.width } : onFloor(asked);
    const floors = floorPoints(made);
    if ([start, ...legs.map((l) => l.to)].some((p, i) => Math.hypot(...sub(floors[i]!, p as Vec3)) > 0.1))
      refuse(tool, `The legs are too short for that turn. ${legs.length > 1 ? 'Give one leg.' : 'Give a longer leg.'}`);
    // A point that stays is the very same one.
    const run: Run = { ...made, legs: made.legs.map((l) => ({ ...l, to: was?.legs.find((o) => nearly(o.to, l.to, 1e-6))?.to ?? l.to })) };
    if (old) return roomStep(s, tool, 'Change corridor', [editCorridor(old.key, run, walkedToo(v.replace_walked))], (after) => `Changed ${corridorWords(after, old.key)}.`);
    const name = v.name === undefined ? undefined : freeName(tool, pair, v.name);
    const walls = v.walls as 'plain';
    return roomStep(s, tool, 'Add corridor', [addCorridorEdit({ run, surfaces: { floor: walls, walls, ceiling: walls }, ...(v.own_pictures === undefined ? {} : { ownPictures: v.own_pictures }), ...(v.flat_color === undefined ? {} : { flatColor: v.flat_color }), ...(name === undefined ? {} : { name }) })], (after, before) => {
      const links = madeIn('links', before.companion, after.companion);
      return [`Laid ${corridorWords(after, madeIn('rooms', before.companion, after.companion)[0]!)}, walls ${walls}.`, links.length ? `Its openings: ${listed(links.map((k) => linkWords(after.companion, k)))}.` : closed ? 'It closes on itself; join_rooms joins its side to a room.' : 'No room is at its ends, so it has no openings yet; join_rooms adds them.'];
    });
  },
);

// addSteps.
const addSteps = roomTool(
  'add_steps',
  'Adds stairs, a ladder or a ramp between two floors. The same room at both ends joins two of its levels.',
  { kind: { type: 'string', required: true, description: 'which', schema: { type: 'string', enum: ['stairs', 'ladder', 'ramp'] } }, from: ROOM, from_at: { type: 'array', required: true, description: 'its foot, on the floor there', schema: POINT }, to: ROOM, to_at: { type: 'array', required: true, description: 'its other end, on the floor there', schema: POINT }, width: FEET },
  (s, v) => {
    const tool = 'add_steps';
    const pair = pairOf(s, tool);
    const [from, to] = [keptRoom(tool, pair, v.from), keptRoom(tool, pair, v.to)];
    return roomStep(s, tool, `Add ${v.kind}`, [addStepsEdit({ kind: v.kind === 'ramp' ? 'slope' : (v.kind as 'stairs'), from: { room: from.key, at: at3(v.from_at) }, to: { room: to.key, at: at3(v.to_at) }, ...(v.width === undefined ? {} : { width: v.width }) })], (after, before) => {
      const key = madeIn('links', before.companion, after.companion)[0]!;
      return `Added ${v.kind === 'stairs' ? 'stairs' : `a ${v.kind}`}, ${key}, ${from.key === to.key ? `between two levels of ${from.row.name}` : `from ${from.row.name} to ${to.row.name}`}.`;
    });
  },
);

const STOPS = {
  type: 'array',
  items: {
    type: 'object',
    properties: {
      room: { type: 'string' },
      at: { ...POINT, description: "the middle of the car's floor, just behind a wall of the room" },
      name: { type: 'string', description: "its room's when left out" },
      facing_deg: { type: 'number', description: "the way its door faces: 0 is the ship's +x, 90 its +y; into the room when left out" },
    },
    required: ['room', 'at'],
    additionalProperties: false,
  },
  minItems: 2,
  maxItems: 31,
} as const;
const CAR = { type: 'array', description: "the car's inside: width, depth, height in feet", schema: POINT } as const;

/** Claude's stops as the core takes them: upright in the room, the door toward it unless a way is given. One of the lift `was` given back as list_rooms has it stays just where it is. */
function stopsOf(tool: string, pair: Pair, stops: readonly unknown[], was?: RoomLink): LiftLinkStop[] {
  return (stops as readonly { room: string; at: Vec3; name?: string; facing_deg?: number }[]).map((x) => {
    const room = keptRoom(tool, pair, x.room);
    const up = upOf(pair, room.key);
    const wall = x.facing_deg == null ? nearestWall(wallsOf(pair, room.key), x.at)?.wall : undefined;
    const way = (wall && level(back(wall.out), up)) ?? facing(x.facing_deg ?? 0, up);
    const old = was?.ends.filter((e) => 'room' in e && e.room === room.key).map((e) => endAt(pair, e)!).find((m) => nearly(placeOf(m), x.at, LISTED_FT) && dot(axis(m, 0), way) > 1 - 1e-7);
    return { room: room.key, at: old ?? frameOf(way, cross(up, way), up, x.at), ...(x.name == null ? {} : { name: x.name }) };
  });
}

// addLiftLink. The stops with their rooms and names, and that crew don't ride it unless told so. In place of the plain addLift tool.
const addLift = roomTool(
  'add_lift',
  'Adds a lift between rooms: the car, and at each stop a door with what the game needs. It is for players unless crew is true: crew walk where they can.',
  { stops: { type: 'array', required: true, description: 'its stops', schema: STOPS }, size: CAR, crew: { type: 'boolean', description: 'crew ride it' }, name: { type: 'string', description: 'its name' } },
  (s, v) => {
    const tool = 'add_lift';
    const stops = stopsOf(tool, pairOf(s, tool), v.stops);
    return roomStep(s, tool, 'Add lift', [addLiftLink({ stops, ...(v.size ? { size: at3(v.size) } : {}), ...(v.crew === undefined ? {} : { crew: v.crew }), ...(v.name === undefined ? {} : { name: v.name }) })], (after, before) => `Added ${v.name ?? 'a lift'}, ${madeIn('links', before.companion, after.companion)[0]}, with ${plural(stops.length, 'stop')}, ${v.crew ? 'for crew too' : 'for players only'}.`);
  },
);

// setLiftLink.
const setLift = roomTool('set_lift', "Changes a lift's stops, given whole, its size or whether crew ride it.", { link: JOINT, stops: { type: 'array', description: 'all of its stops, as list_rooms with a room gives them', schema: STOPS }, size: CAR, crew: { type: 'boolean', description: 'crew ride it' } }, (s, v) => {
  const tool = 'set_lift';
  const pair = pairOf(s, tool);
  const key = linkNamed(tool, pair.design, pair.companion, v.link);
  if (linkOf(pair, key).kind !== 'lift') refuse(tool, `${linkWords(pair.companion, key)}: it is no lift.`);
  if (!v.stops && !v.size && v.crew === undefined) refuse(tool, 'say what to change: stops, size or crew.');
  return roomStep(s, tool, 'Change lift', [setLiftLink(key, { ...(v.stops ? { stops: stopsOf(tool, pair, v.stops, linkOf(pair, key)) } : {}), ...(v.size ? { size: at3(v.size) } : {}), ...(v.crew === undefined ? {} : { crew: v.crew }) })], (after) => `${key}: a lift with ${plural(linkOf(after, key).ends.length, 'stop')}, ${linkOf(after, key).crew ? 'for crew too' : 'for players only'}.`);
});

// markEntrance, addEntrance, entranceDrop. The drop to the ground, and whether the way down reaches it.
const addEntrance = roomTool(
  'add_entrance',
  'Builds an entrance in the hull with its door and the way down to the ground, or only marks where it will be.',
  {
    room: { ...ROOM, required: false, description: 'the room it leads into' },
    link: { ...JOINT, required: false, description: "a marked entrance's key, to build it" },
    at: { type: 'array', description: 'the middle of its sill', schema: POINT },
    facing: { type: 'array', description: "the way into the ship, [x, y, z]; the room's wall decides when left out", schema: POINT },
    outline: { type: 'array', description: `standing on the sill, y up: ${BULGE}; a plain door when left out`, schema: CORNERS },
    mark_only: { type: 'boolean', description: 'no parts are made' },
    way_down: { type: 'string', description: 'needed to build it', schema: { type: 'string', enum: ['none', 'ladder', 'ramp', 'stairs'] } },
    with_gear: { type: 'boolean', description: 'the way down is there only while the landing gear is down' },
    hangar: { type: 'string', description: 'who can open it as a hangar door', schema: { type: 'string', enum: ['ships', 'ships_and_vehicles'] } },
  },
  (s, v) => {
    const tool = 'add_entrance';
    const pair = pairOf(s, tool);
    if (v.mark_only && (v.way_down !== undefined || v.with_gear !== undefined || v.hangar !== undefined)) refuse(tool, 'a mark has no parts: way_down, with_gear and hangar go with building it.');
    const by = v.way_down as 'none' | undefined;
    if (!v.mark_only && by === undefined) refuse(tool, "say how people get down: way_down 'none', 'ladder', 'ramp' or 'stairs'.");
    const down = { by: by ?? 'none', ...(v.with_gear === undefined ? {} : { withGear: v.with_gear }), ...(v.hangar === undefined ? {} : { hangar: { remoteVehicle: v.hangar === 'ships_and_vehicles' } }) } as const;
    if (v.link !== undefined) {
      if (v.mark_only || v.room !== undefined || v.at || v.facing || v.outline) refuse(tool, 'a marked entrance keeps its room, place and outline: give link with the way down alone.');
      const key = linkNamed(tool, pair.design, pair.companion, v.link);
      const l = linkOf(pair, key);
      if (l.kind !== 'entrance' || !l.planned) refuse(tool, `${linkWords(pair.companion, key)}: it is ${l.kind === 'entrance' ? 'built already' : `a ${KIND_WORDS[l.kind]}, not an entrance`}.`);
      return roomStep(s, tool, 'Build entrance', [addEntranceEdit({ link: key }, down)], (after) => `Built ${linkWords(after.companion, key)}, way down: ${down.by}.`);
    }
    if (!v.at) return refuse(tool, 'say where: at, the middle of its sill.');
    if (v.room === undefined && !v.mark_only) refuse(tool, 'say which room it leads into.');
    if (v.outline && v.outline.length < 3) refuse(tool, 'outline needs three corners or more.');
    if (v.hangar !== undefined && !v.outline) refuse(tool, 'a hangar door needs its outline: a plain door lets no ship through.');
    const room = v.room === undefined ? null : keptRoom(tool, pair, v.room);
    const up: Vec3 = room ? upOf(pair, room.key) : [0, 0, 1];
    const wall = v.facing || !room ? null : nearestWall(wallsOf(pair, room.key), at3(v.at));
    let axisY: Vec3;
    let axisZ: Vec3;
    if (v.facing) {
      const dir = unit(at3(v.facing));
      if (!dir) return refuse(tool, 'facing must not be zero.');
      const horiz = level(dir, up);
      if (horiz && Math.abs(dot(dir, up)) <= 0.9) {
        axisY = up;
        axisZ = horiz;
      } else {
        // Ventral/dorsal floor or ceiling entrance: build a horizontal opening frame using the room's forward axis as local y.
        const fwd: Vec3 = room ? axis(roomOf(pair, room.key).frame, 1) : [0, 1, 0];
        axisZ = dir;
        axisY = level(fwd, axisZ) ?? level([0, 1, 0], axisZ) ?? level([1, 0, 0], axisZ)!;
      }
    } else {
      const into = wall && level(back(wall.wall.out), up);
      if (!into) return refuse(tool, 'say which way is into the ship: facing.');
      axisY = up;
      axisZ = into;
    }
    const axisX = cross(axisY, axisZ);
    const outline = v.outline ? cornersOf(v.outline) : doorway(DOOR_PLAY_SIZES.hatch.widthFt, DOOR_PLAY_SIZES.hatch.heightFt);
    const box = boxOf(outline);
    const origin = at3(v.at);
    const at = frameOf(axisX, axisY, axisZ, origin);
    const where = `${num(box.width)} by ${num(box.height)} ft at ${point(placeOf(at))}`;
    if (v.mark_only) {
      // A mark is kept by its middle and its size.
      return roomStep(s, tool, 'Add placeholder', [markEntrance(room?.key ?? null, frameOf(axisX, axisY, axisZ, add(origin, axisY, box.low + box.height / 2)), [box.width, box.height])], (after, before) => `Marked an entrance${room ? ` to ${room.row.name}` : ''}, ${madeIn('links', before.companion, after.companion)[0]}, ${where}. add_entrance with this link and a way_down builds it.`);
    }
    return roomStep(s, tool, 'Build entrance', [addEntranceEdit({ room: room!.key, at, outline }, down)], (after, before) => `Built an entrance to ${room!.row.name}, ${madeIn('links', before.companion, after.companion)[0]}, ${where}, way down: ${down.by}${v.hangar === undefined ? '' : `, a hangar door for ships${v.hangar === 'ships' ? '' : ' and vehicles'}`}.`);
  },
);

export const jointTools: readonly ToolDef[] = Object.freeze([joinRooms, setLink, removeLink, closeGap, addCorridor, addSteps, addLift, setLift, addEntrance]);
