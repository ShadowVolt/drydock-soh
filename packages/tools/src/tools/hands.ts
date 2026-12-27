// SPDX-License-Identifier: MIT
// Claude's tools for rooms by hand: pull_room, room_to_body, duplicate_rooms (linked or not) and array_rooms. A room and a wall are named as in the other room
// tools (room-tool.ts); what a pull means is the core's own answer (pullMeans), so Claude gets the pulls that the mouse has.
import {
  arrayRooms as arrayRoomsEdit, duplicateRooms as duplicateRoomsEdit, getPart, linkedWith, PART_TYPES, pullMeans, pullRoom as pullRoomEdit, roomGrab, roomToBody as roomToBodyEdit, unlinkRooms,
  type As, type Edit, type Grab, type PullTo, type Vec3,
} from '@drydock-soh/core/api';
import { questions, type Pair } from '../questions';
import type { ToolDef } from '../tool';
import { axis, placeOf, turnAbout } from './room-shapes';
import { at3, keptRoom, keptRooms, listed, madeIn, num, pairOf, plural, POINT, recordsOf, refuse, ROOM, ROOMS, refusedWords, roomStep, roomTool, walkedToo, CUT_WALKED, type KeptRoom } from './room-tool';

const recordOf = (p: Pair, key: string) => recordsOf(p.companion)!.rooms[key]!;
const nameOf = (p: Pair, key: string): string => recordsOf(p.companion)?.rooms[key]?.name ?? key;
/** The rooms `after` has more than `before`, by name. */
const newRooms = (after: Pair, before: Pair): string[] => madeIn('rooms', before.companion, after.companion).map((k) => nameOf(after, k));

// ------------------------------------------------------------------ pull_room

const AS: readonly As[] = ['bay', 'hallway', 'room', 'ledge', 'raised', 'platform', 'wall', 'slope', 'stairs', 'tiers', 'balcony', 'height', 'opening', 'move', 'longer', 'bend', 'twist', 'closed'];
/** How near to an edge still takes it, for a place given in feet. */
const NEAR_FT = 0.5;

const pullRoom = roomTool(
  'pull_room_wall',
  "Pulls a wall, an edge, a floor, an opening's rim or a hallway's end, as the user does by mouse, and makes what that means: a bay, a hallway, a ledge, a platform (a floor with its own gravity, from a wall pulled in or an opening's rim), a raised floor, a slope, a bend. One undo step. Name the thing by of or by a place on it (at).",
  {
    room: ROOM,
    of: { type: 'string', description: "'p1.2' a wall of piece p1, 'p1.floor', 'p1.ceiling', 'p1.2/floor' (ceiling) an edge, a hallway's 'start', 'end' or leg 'l3', 'link-4.top' (bottom, left, right) an opening's rim. The walls of a room made from a hull part or a model have no names: give at" },
    at: { type: 'array', description: 'a place on it in the ship, in feet. A hallway out of a wall of a hull part or a model begins at its height', schema: POINT },
    stretch: { type: 'array', description: 'how much of a wall comes along: [from, to] in feet from its middle', schema: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } },
    whole: { type: 'boolean', description: 'all of the wall: it moves' },
    out: { type: 'number', description: 'feet out of the room, square to the thing; under 0, inward' },
    by: { type: 'array', description: 'or how far in the ship: [x, y, z] in feet', schema: POINT },
    turn_deg: { type: 'number', description: "a hallway's end turned about its way" },
    bend_deg: { type: 'array', description: "a hallway's leg bent [to the side, up], in degrees; 360 closes it", schema: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } },
    as: { type: 'string', description: 'what it is to be, if it could be several', schema: { type: 'string', enum: AS } },
    twin: { type: 'boolean', description: 'on both sides of the ship, as twins' },
    replace_walked: CUT_WALKED,
    try: { type: 'boolean', description: 'say what it would make, and change nothing' },
  },
  async (s, v) => {
    const tool = 'pull_room_wall';
    const pair = pairOf(s, tool);
    const room = keptRoom(tool, pair, v.room);
    const grab = grabOf(tool, pair, room, v.of, v.at && at3(v.at), v.whole === true, v.stretch as readonly [number, number] | undefined);
    if (v.out !== undefined && v.by) refuse(tool, 'give out or by, not both.');
    const by = v.by ? at3(v.by) : v.out === undefined ? undefined : (grab.out.map((x) => x * v.out!) as unknown as Vec3);
    if (!by && v.turn_deg === undefined && !v.bend_deg && v.as === undefined) refuse(tool, 'say how far (out or by), or the turn_deg or bend_deg of a hallway.');
    const to: PullTo = {
      ...(by ? { by } : {}), ...(v.turn_deg === undefined ? {} : { turnDeg: v.turn_deg }), ...(v.bend_deg ? { bendDeg: v.bend_deg as unknown as readonly [number, number] } : {}),
      ...(v.as === undefined ? {} : { as: v.as as As }), ...(v.twin === undefined ? {} : { twin: v.twin }), ...walkedToo(v.replace_walked),
    };
    const means = pullMeans(pair.design, pair.companion, grab, to);
    if (means.why !== null && !v.try) refuse(tool, refusedWords(means.why));
    const other = means.others.length ? ` With as it could be ${listed(means.others, 20)}.` : '';
    const joins = means.joins === null ? '' : `, joining ${nameOf(pair, means.joins)}`;
    const cost = means.walked ? ` ${plural(means.walked.parts, 'walked part')}${means.walked.crew ? '' : ', and crew no longer go there'}.` : '';
    // The word had another meaning before, and an old script may still mean that.
    const low = v.as === 'platform' ? " A platform is a floor with its own gravity. The low step is as: 'raised'." : '';
    if (v.try) {
      // What it means says nothing of what else is there, as another platform in the same place: that the edit itself tells, on a copy.
      const why = means.why === null ? refusedOnCopy(pair, pullRoomEdit(grab, to)) : refusedWords(means.why);
      return { text: `Only tried, nothing was changed. ${why === null ? `It would be: ${means.what}${joins}.${cost}${other}${low}` : `It would be refused: ${why}`}` };
    }
    return roomStep(s, tool, 'Pull room', [pullRoomEdit(grab, to)], (after, before) => {
      const made = newRooms(after, before);
      return `Pulled ${grab.of} of ${room.row.name}: ${means.what}${joins}.${made.length ? ` New: ${listed(made)}.` : ''}${cost}${other}${low}`;
    });
  },
);

/** Why an edit would be refused, tried on a copy; null when it would be made. */
function refusedOnCopy(pair: Pair, edit: Edit): string | null {
  try {
    questions.applied(pair, { one: edit });
    return null;
  } catch (e) {
    return refusedWords(e).replace(/ Nothing was changed\.$/, '');
  }
}

/** The thing Claude names, by its key or by a place on it. */
function grabOf(tool: string, pair: Pair, room: KeptRoom, of: string | undefined, at: Vec3 | undefined, whole: boolean, stretch: readonly [number, number] | undefined): Grab {
  const noName = (): never => refuse(tool, `the walls of ${room.row.name} are a hull part's or a model's and have no names. Give a place on the wall with at.`);
  if (of === 'hull') noName();
  if ((of === undefined) === (at === undefined)) refuse(tool, 'name the thing by of, or give a place on it with at: one of the two.');
  const { frame, seen } = recordOf(pair, room.key);
  const from = placeOf(frame);
  const ask = { room: room.key, ...(whole ? { whole } : {}), ...(stretch ? { stretch } : {}), nearFt: NEAR_FT };
  // By its name it is found wherever one looks from; a place is looked at from the middle of the room's floor, a little over it.
  const up = axis(frame, 2);
  const eye = from.map((x, k) => x + up[k]!) as unknown as Vec3;
  const g = of !== undefined ? roomGrab(pair.design, pair.companion, { ...ask, of, at: from, toward: up }) : roomGrab(pair.design, pair.companion, { ...ask, at: at!, toward: eye.map((x, k) => x - at![k]!) as unknown as Vec3 });
  if (!g && of !== undefined && (seen.kind === 'hull' || seen.kind === 'parts' || seen.kind === 'fit')) noName();
  return g ?? refuse(tool, of !== undefined ? `${room.row.name} has no ${of}. list_rooms with room gives its walls by key.` : `nothing of ${room.row.name} is at (${at!.map(num).join(', ')}).`);
}

// ------------------------------------------------------------------ room_to_body

const roomToBody = roomTool(
  'convert_room_to_shape',
  "Makes what one sees of a room a shape of points, lines and areas, which the hull's tools then work on through the room's Room part: push-pull, bevel, smooth, cut. Where people can be follows it. Name, light, down, joints, paint and contents stay. A hallway can't be bent or twisted along its path afterward; tell the user first.",
  { room: ROOM },
  (s, v) => {
    const tool = 'convert_room_to_shape';
    const room = keptRoom(tool, pairOf(s, tool), v.room);
    return roomStep(s, tool, 'Room to body', [roomToBodyEdit(room.key)], (after) => {
      const part = recordOf(after, room.key).parts.find((p) => p.part !== null && getPart(after.design, p.part)?.type === PART_TYPES.Room);
      return `${room.row.name} is a body now.${part ? ` The hull's tools take it as part ${part.part}.` : ''}`;
    });
  },
);

// ------------------------------------------------------------------ copies

const LINKED = "a change to one changes them all: shape, light, looks and contents";

const duplicateRooms = roomTool(
  'duplicate_rooms',
  "Copies rooms with what is in them and the joints between them, one undo step.",
  {
    rooms: ROOMS,
    by: { type: 'array', description: 'how far the copies go, [x, y, z] in feet', schema: POINT },
    turn_deg: { type: 'number', description: "and a turn about the rooms' middle" },
    linked: { type: 'boolean', description: LINKED },
    unlink: { type: 'boolean', description: 'copy nothing, and let these rooms go from their linked copies' },
  },
  (s, v) => {
    const tool = 'duplicate_rooms';
    const pair = pairOf(s, tool);
    const rooms = named(tool, pair, v.rooms as string[]);
    const names = listed(rooms.map((r) => r.row.name));
    if (v.unlink) {
      if (v.by || v.turn_deg || v.linked) refuse(tool, 'unlink copies nothing: give it with rooms alone.');
      if (!rooms.some((r) => linkedWith(pair.companion, r.key).length)) refuse(tool, `${names} ${rooms.length === 1 ? 'has' : 'have'} no linked copies.`);
      return roomStep(s, tool, 'Unlink rooms', [unlinkRooms(rooms.map((r) => r.key))], () => `Unlinked ${names}. The other copies go on following each other.`);
    }
    if (!v.by && !v.turn_deg) refuse(tool, 'say where the copies go: by, turn_deg or both.');
    const frames = rooms.map((r) => recordOf(pair, r.key).frame);
    const middle = [0, 1, 2].map((k) => frames.reduce((n, f) => n + placeOf(f)[k]!, 0) / frames.length) as unknown as Vec3;
    const matrix = turnAbout(axis(frames[0]!, 2), v.turn_deg ?? 0, middle, v.by ? at3(v.by) : [0, 0, 0]);
    return roomStep(s, tool, v.linked ? 'Duplicate linked rooms' : 'Duplicate rooms', [duplicateRoomsEdit(rooms.map((r) => r.key), matrix, v.linked ? { linked: true } : undefined)], (after, before) => `Copied ${names}${v.linked ? ', linked' : ''}: ${listed(newRooms(after, before))}.`);
  },
);

const arrayRooms = roomTool(
  'array_rooms',
  `Repeats rooms in a row, along a wall or in a ring, one undo step. The copies are linked: ${LINKED}. The rooms themselves are the first.`,
  {
    rooms: ROOMS,
    count: { type: 'integer', required: true, description: 'how many, counting the rooms themselves' },
    step: { type: 'array', description: "a row: each [x, y, z] ft from the last in the first room's axes; with wall, x is right as one faces it", schema: POINT },
    wall: { type: 'object', description: 'the wall a row runs along', schema: { type: 'object', properties: { room: { type: 'string' }, side: { type: 'string', description: "a wall's key, such as 'p1.3'" } }, required: ['room', 'side'], additionalProperties: false } },
    through: { type: 'array', description: 'a ring: its middle, in the ship', schema: POINT },
    axis: { type: 'array', description: "a ring: its axis, in the first room's axes; its up when left out", schema: POINT },
    sweep_deg: { type: 'number', description: 'a ring: part of a circle; 360 when left out' },
  },
  (s, v) => {
    const tool = 'array_rooms';
    const pair = pairOf(s, tool);
    const rooms = named(tool, pair, v.rooms as string[]);
    if ((v.step === undefined) === (v.through === undefined)) refuse(tool, 'give step for a row or through for a ring: one of the two.');
    if (v.count < 2) refuse(tool, 'count takes 2 or more, as the rooms themselves are the first.');
    const wall = v.wall as { room: string; side: string } | undefined;
    if (wall && !v.step) refuse(tool, 'only a row runs along a wall.');
    const spec = v.step
      ? { line: { count: v.count, step: at3(v.step) }, ...(wall ? { along: { room: keptRoom(tool, pair, wall.room).key, side: wall.side } } : {}) }
      : { radial: { count: v.count, through: at3(v.through), ...(v.axis ? { axis: at3(v.axis) } : {}), ...(v.sweep_deg === undefined ? {} : { sweepDeg: v.sweep_deg }) } };
    return roomStep(s, tool, 'Array of rooms', [arrayRoomsEdit(rooms.map((r) => r.key), spec)], (after, before) => `Repeated ${listed(rooms.map((r) => r.row.name))} ${v.count} times, linked: ${listed(newRooms(after, before))}.`);
  },
);

/** The rooms named, each once; refused with none. */
function named(tool: string, pair: Pair, names: readonly string[]): readonly KeptRoom[] {
  if (!names.length) refuse(tool, 'name the rooms.');
  return [...new Map(keptRooms(tool, pair, names).map((r) => [r.key, r])).values()];
}

export const handTools: readonly ToolDef[] = Object.freeze([pullRoom, roomToBody, duplicateRooms, arrayRooms]);
