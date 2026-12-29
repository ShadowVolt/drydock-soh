// SPDX-License-Identifier: MIT
// The answers behind the room list, the room panel and the problem strip.
import { runLength } from '../../shared/run-length';
import * as api from '@drydock-soh/core/api';
import { questions, type PlacedRoom } from '@drydock-soh/core-rs';
import { into } from '../../shared/joint-math';
import { isFound, nowOf, platformOf, roomIdOf, roomRefOf, type ChecksProblem, type InteriorProblem, type Mend, type RoomId, type RoomListRow, type RoomsView, type RoomView } from '../../shared/interior-protocol';
import type { AnswersOf, InteriorOn } from './index';
import { spaceParts, withKept } from './kept';
import { tellApart } from './namesakes';
import { inUserWords, problemSentence, tellingApart } from './problem-words';
import { planOf } from './room-plan';

type On = Pick<InteriorOn, 'design' | 'companion'>;

/** The design and companion alone, as `questions` take them: the rest of `on` can't cross to the core. */
const asked = ({ design, companion }: On): On => ({ design, companion });

/** The interior's problems of the design asked about last, which the list and the Checks tab both ask for. */
const problemsOf = new WeakMap<api.Design, { readonly companion: api.Companion; readonly problems: readonly api.Problem[] }>();
function interiorProblems(on: On): readonly api.Problem[] {
  const had = problemsOf.get(on.design);
  if (had?.companion === on.companion) return had.problems;
  const problems = api.interiorProblems(on.design, on.companion);
  problemsOf.set(on.design, { companion: on.companion, problems });
  return problems;
}

/** Those the user doesn't ignore, as the core parts them. */
function notIgnored(on: On, problems: readonly api.Problem[]): readonly api.Problem[] {
  if (!on.companion.ignored || !problems.length) return problems;
  const left = new Set(api.problemCauses(on.design, on.companion, problems).ignored.flatMap((x) => x.cause.problems));
  return problems.filter((_, i) => !left.has(i));
}

/** Every room, floor and problem, with whose each part is and the worst problem of each room (roomList, roomContents, roomFloors, interiorProblems, notRecovered). */
export function roomsView(whole: InteriorOn): RoomsView {
  const on = asked(whole);
  const plain = roomRows(on, api.roomList(on.design, on.companion));
  const apart = namesakes(on, plain);
  const rows = plain.map((r) => ({ ...r, apart: apart.get(r.id) ?? null }));
  const problems = rankedProblems(on, notIgnored(on, interiorProblems(on)), rows);
  // The first problem of a room is its worst, as they come errors first.
  const worst = new Map<RoomId, api.Problem['severity']>();
  for (const p of problems) for (const id of p.rooms) if (!worst.has(id) || RANK[p.problem.severity] < RANK[worst.get(id)!]) worst.set(id, p.problem.severity);
  return {
    rooms: rows.map((r) => ({ ...r, worst: worst.get(r.id) ?? null })),
    floors: api.roomFloors(on.design, on.companion),
    problems,
    lost: api.notRecovered(on.design, on.companion),
  };
}

/** The rows of `rooms` with what each one's click takes and what moves with it; `worst` is roomsView's to fill. Budget: 400 rooms in the time one check may take. */
export function roomRows(on: On, rooms: readonly api.RoomRow[]): readonly RoomListRow[] {
  const records = on.companion.rooms?.rooms ?? {};
  // A found room is drawn by the Room parts and Meshes of its group: core takes them for its walls once it is kept.
  const found = rooms.filter((r) => r.key === null);
  const drawn = new Map<string, number[]>();
  const groupOf = new Map<number, string>();
  const meshes = new Set<number>();
  if (rooms.length) {
    const t = questions.partTable(on);
    t.id.forEach((id, i) => {
      const group = t.group[i] ? t.groups[t.group[i]! - 1]! : '';
      if (group === '') return;
      groupOf.set(id, group);
      if (t.type[i] === api.PART_TYPES.Mesh) meshes.add(id);
      if (t.type[i] === api.PART_TYPES.Room || t.type[i] === api.PART_TYPES.Mesh) {
        const of = drawn.get(group);
        if (of) of.push(id);
        else drawn.set(group, [id]);
      }
    });
  }
  const typeById = new Map<number, number>();
  if (rooms.length) {
    const t = questions.partTable(on);
    t.id.forEach((id, i) => typeById.set(id, t.type[i]!));
  }
  // How many found rooms have parts of a group: one that several share is nobody's alone.
  const sharing = new Map<string, number>();
  for (const f of found) for (const g of new Set(f.parts.flatMap((p) => groupOf.get(p) ?? []))) sharing.set(g, (sharing.get(g) ?? 0) + 1);
  return rooms.map((row) => {
    const id = roomIdOf(row);
    if (row.key === null) {
      const group = row.parts.map((p) => groupOf.get(p)).find((g) => g !== undefined);
      const parts = group === undefined || sharing.get(group)! > 1 ? row.parts : [...new Set([...row.parts, ...(drawn.get(group) ?? [])])];
      const walked = parts.filter((p) => typeById.get(p) === api.PART_TYPES.RoomVoid);
      const lights = parts.filter((p) => typeById.get(p) === api.PART_TYPES.Room);
      return {
        ...row, id, own: parts, contents: parts, worst: null, apart: null, plan: planOf(on, row),
        lining: [], walked, lights, emptyWalked: row.kind !== 'look-only' && walked.length === 0, hasInnerWalls: false, hasCustomParts: false,
        gameGroup: group ?? '',
      };
    }
    const r = records[row.key];
    const within = api.roomContents(on.design, on.companion, row.key).map((c) => c.part);
    // A room made elsewhere is still drawn by its Meshes once Drydock keeps track of it, as it was before.
    const theirs = r?.parts.some((p) => p.whose === 'user' && p.part !== null && (p.job === 'walked' || p.job === 'light')) ? new Set(r.light.map((l) => l.group)) : null;
    const looks = theirs ? within.filter((p) => theirs.has(groupOf.get(p) ?? '') && meshes.has(p)) : [];
    const own = [...new Set([...row.parts, ...(r ? [...r.parts.flatMap((p) => (p.part === null ? [] : [p.part])), ...spaceParts(r)] : []), ...looks])];
    const contents = [...new Set([...own, ...within])];
    const lining = [...new Set([
      ...(r ? r.parts.filter((p) => p.job === 'lining' && p.key === 'lining' && p.part !== null && typeById.has(p.part)).map((p) => p.part!) : []),
      ...(r && r.seen.kind === 'parts' && r.walked !== null && r.walked !== 'seen' && r.walked.kind === 'filled' ? r.seen.ids.filter((p) => typeById.get(p) === api.PART_TYPES.Mesh) : []),
    ])];
    const walked = [...new Set(own.filter((p) => typeById.get(p) === api.PART_TYPES.RoomVoid))];
    const lights = [...new Set([
      ...(r ? r.parts.filter((p) => p.job === 'light' && p.part !== null && typeById.has(p.part)).map((p) => p.part!) : []),
    ])];
    const hasInnerWalls = lining.length > 0;
    const hasCustomParts = r ? r.parts.some((p) => p.whose === 'user') : false;
    const emptyWalked = row.kind !== 'look-only' && walked.length === 0;
    const gameGroup =
      lights.map((p) => groupOf.get(p)).find((g): g is string => !!g) ??
      walked.map((p) => groupOf.get(p)).find((g): g is string => !!g) ??
      r?.light.find((l) => l.fix === undefined)?.group ??
      r?.light[0]?.group ??
      '';
    return { ...row, id, own, contents, worst: null, apart: null, plan: planOf(on, row), lining, walked, lights, emptyWalked, hasInnerWalls, hasCustomParts, gameGroup };
  });
}

/** What tells each room from the others of its name; only rooms that share one are looked at. */
function namesakes(on: On, rows: readonly RoomListRow[]): ReadonlyMap<RoomId, string | null> {
  const count = new Map<string, number>();
  for (const r of rows) count.set(r.name, (count.get(r.name) ?? 0) + 1);
  const shared = rows.flatMap((r) => {
    const box = count.get(r.name)! > 1 ? boxOf(on, r.parts.length ? r.parts : r.own) : null;
    return box ? [{ id: r.id, name: r.name, at: box.min.map((x, i) => (x + box.max[i]!) / 2) as unknown as api.Vec3 }] : [];
  });
  const words = tellApart(shared);
  return new Map(shared.map((r, i) => [r.id, words[i]!]));
}

const RANK: Readonly<Record<api.Problem['severity'], number>> = { error: 0, warning: 1, note: 2 };
/** The problems that keep people from where they are going, or drop them out of the ship. */
const STOPS = new Set(['room-not-walked', 'steps-not-walked', 'patch-gap', 'corridor-folds', 'walked-faces-coincide', 'walked-stacked', 'rooms-gap', 'floor-on-room-below', 'lift-stop-name-twice', 'lift-doorway-in-car', 'lift-doorway-idle', 'walked-off-ship', 'seat-arrival', 'room-no-way-in', 'walked-short', 'trim-short', 'rooms-apart']);

/** The Checks tab's problems, each with its words as the user says them, in the order given. The words are the strip's. */
export function checksWords(on: On, problems: readonly api.Problem[]): readonly ChecksProblem[] {
  if (!problems.length) return [];
  const rows = roomRows(on, api.roomList(on.design, on.companion));
  const apart = namesakes(on, rows);
  const ranked = rankedProblems(on, problems, rows.map((r) => ({ ...r, apart: apart.get(r.id) ?? null })));
  const words = new Map(ranked.map((r) => [r.problem, r]));
  const roomOf = roomOfParts(rows);
  const linkOf = linksOfParts(on);
  const plain = (said: string): string => {
    const out = inUserWords(on, said, (p) => rows.find((r) => r.id === roomOf.get(p))?.name ?? null, linkOf);
    return out === said ? said : out.charAt(0).toUpperCase() + out.slice(1);
  };
  return problems.map((p) => {
    const { rooms, at, link, mend, words: title } = words.get(p)!;
    return { ...p, said: { title, detail: plain(p.detail), fix: plain(p.fix) }, about: { rooms, at, link, mend } };
  });
}

/** The room each part is in; its own parts over what only stands in it. */
function roomOfParts(rows: readonly RoomListRow[]): ReadonlyMap<number, RoomId> {
  const roomOf = new Map<number, RoomId>();
  for (const r of rows) for (const p of r.contents) if (!roomOf.has(p)) roomOf.set(p, r.id);
  for (const r of rows) for (const p of r.own) roomOf.set(p, r.id);
  return roomOf;
}

/** The joint each part belongs to. */
function linksOfParts(on: On): ReadonlyMap<number, string> {
  const linkOf = new Map<number, string>();
  for (const [key, l] of Object.entries(on.companion.rooms?.links ?? {})) for (const p of [l.part, ...l.parts.map((x) => x.part)]) if (p !== null) linkOf.set(p, key);
  return linkOf;
}

/** The problems with the rooms they are about, most important first: errors, then by how many people each stops. */
export function rankedProblems(on: On, problems: readonly api.Problem[], rows: readonly RoomListRow[]): readonly InteriorProblem[] {
  if (!problems.length) return [];
  const byKey = new Map(rows.map((r) => [r.key, r]));
  const roomOf = roomOfParts(rows);
  const links = Object.entries(on.companion.rooms?.links ?? {});
  const linkOf = linksOfParts(on);
  const people = new Map<RoomId, number>();
  for (const s of api.crewSpots(on.design)) {
    const room = roomOf.get(s.partId);
    if (room !== undefined && s.kind !== 'patient') people.set(room, (people.get(room) ?? 0) + 1);
  }
  const ends = (key: string): RoomId[] => (on.companion.rooms?.links[key]?.ends ?? []).flatMap((e) => ('room' in e ? (byKey.get(e.room)?.id ?? []) : []));

  const out = problems.map((problem): InteriorProblem & { readonly stops: number } => {
    const at = problem.points?.[0] ?? null;
    // A gap says where it is and, when no part is left of it, nothing else.
    const link =
      problem.id === 'rooms-gap'
        ? (links.find(([, l]) => l.gap !== null && at !== null && l.gap.at.every((x, i) => Math.abs(x - at[i]!) < 1e-6))?.[0] ?? null)
        : (problem.parts.map((p) => linkOf.get(p)).find((k) => k !== undefined) ?? null);
    let rooms = [...new Set([...problem.parts.flatMap((p) => roomOf.get(p) ?? []), ...(link !== null ? ends(link) : [])])];
    // A patch that is gone has no part to go by: its room is named in the title.
    if (!rooms.length) rooms = rows.filter((r) => problem.title.includes(` ${r.name} `)).sort((a, b) => b.name.length - a.name.length).slice(0, 1).map((r) => r.id);
    const about = rooms.map((id) => rows.find((r) => r.id === id)!);
    const names = about.map((r) => r.name);
    return {
      problem,
      rooms,
      at,
      link,
      words: tellingApart(problemSentence(on, problem, names, (p) => rows.find((r) => r.id === roomOf.get(p))?.name ?? null, linkOf), about),
      mend: mendsOf(on, problem, rooms, roomOf),
      stops: problem.id === 'seat-arrival' ? 1 : STOPS.has(problem.id) ? 1 + rooms.reduce((n, r) => n + (people.get(r) ?? 0), 0) : 0,
    };
  });
  // Equals keep the checks' own order.
  out.sort((a, b) => RANK[a.problem.severity] - RANK[b.problem.severity] || b.stops - a.stops);
  return out.map(({ stops: _, ...p }) => p);
}

/** The ways out of a problem. A walked space of the user's that no longer fits its room has two: it is made anew, or the room follows it. */
function mendsOf(on: On, p: api.Problem, rooms: readonly RoomId[], roomOf: ReadonlyMap<number, RoomId>): readonly Mend[] {
  const edits = mendOf(on, p, rooms, roomOf);
  if (!edits?.length || p.repair === undefined) return [];
  const own = p.repair === 'letDrydockKeep' && edits.some((e) => e.args[1] === 'walked');
  return [{ by: p.repair, edits }, ...(own ? [{ by: 'fitRoomToWalked', edits: [api.fitRoomToWalked(roomRefOf(rooms[0]!))] }] : [])];
}

/** The edits that mend a problem, or null when only the user can: a name to choose, a wall to move. A gap's remedies are its offers, which cost a search. */
function mendOf(on: On, p: api.Problem, rooms: readonly RoomId[], roomOf: ReadonlyMap<number, RoomId>): readonly api.Edit[] | null {
  const room = rooms[0];
  if (room === undefined) return null;
  const ref = roomRefOf(room);
  const states = (): ReturnType<typeof api.ownedStates> => (typeof ref === 'string' ? api.ownedStates(on.design, on.companion, ref) : []);
  switch (p.repair) {
    case 'refitWalked':
      // Offered for a space the user made too: core refuses that one, and says what to do instead.
      return typeof ref === 'string' ? [api.refitWalked(ref)] : null;
    case 'bakeRoomLight':
      return [api.bakeRoomLight([ref])];
    case 'keepAboard':
      return [api.keepAboard(ref)];
    case 'setRoom':
      // The dark ceilings: one finding for all their rooms, and one step.
      return p.id === 'room-dark-ceiling' ? rooms.filter((r) => !isFound(r)).map((r) => api.setRoom(roomRefOf(r), { ceilingGlows: true })) : null;
    case 'letDrydockKeep': {
      // Its title names the parts and surfaces that no longer fit, by their keys.
      const named = new Set(p.title.match(/\bp\d+(?:\.\d+)?\b|\b(?:floor|ceiling|wall) p\d+(?:\.\d+)?\b/g) ?? []);
      const theirs = states().filter((s) => (s.state === 'edited' || (s.state === 'not-made-here' && s.job === 'walked')) && (named.has(s.key) || p.title.startsWith(`${s.key} of `)));
      // Handed over, one part of a walked space brings the others.
      const edits = theirs.filter((s, i) => s.job !== 'walked' || theirs.findIndex((x) => x.job === 'walked') === i).map((s) => api.letDrydockKeep(String(ref), s.job, s.key));
      return edits.length ? edits : null;
    }
    case 'layBarrierFloor': {
      const [low, high] = p.parts.map((x) => roomOf.get(x));
      return low !== undefined && high !== undefined && low !== high ? [api.layBarrierFloor(roomRefOf(low), roomRefOf(high))] : null;
    }
    case 'keepInside': {
      // Only a room that stands wholly in the other can be cut out of it.
      const [a, b] = p.parts;
      if (a === undefined || b === undefined) return null;
      const [ra, rb] = [roomOf.get(a), roomOf.get(b)];
      const [ba, bb] = [boxOf(on, [a]), boxOf(on, [b])];
      if (ra === undefined || rb === undefined || ra === rb || !ba || !bb) return null;
      if (within(ba, bb)) return [api.keepInside(roomRefOf(ra), roomRefOf(rb))];
      return within(bb, ba) ? [api.keepInside(roomRefOf(rb), roomRefOf(ra))] : null;
    }
    default:
      return null;
  }
}

function boxOf(on: On, parts: readonly number[]): api.Box | null {
  return questions.figures(on, { picks: parts.map((part) => ({ part, state: null, faces: null, elements: null })), drawn: false, want: ['box'], along: null }).box;
}
const within = (a: api.Box, b: api.Box): boolean => a.min.every((x, i) => x >= b.min[i]! - 0.01) && a.max.every((x, i) => x <= b.max[i]! + 0.01);

// ------------------------------------------------------------------ one room

/** One room for its panel: its record, or a found room's figures read from its parts. */
export function roomView(on: InteriorOn, room: api.RoomRef): RoomView {
  return withKept(on, room, (o, key, found) => {
    const r = o.companion.rooms?.rooms[key];
    if (!r) {
      api.roomEdges(o.design, o.companion, room); // refuses a room that isn't there
      throw new Error(`the room ${key} has no record`);
    }
    const box = boxInFrame(o, r);
    return structuredClone({
      id: found ? `read:${room}` : key,
      record: found ? null : r,
      name: r.name,
      size: sizeOf(r, box),
      middle: middleOf(r, box),
      frame: r.frame,
      seen: r.seen,
      walked: r.walked,
      now: nowOf(r),
      owned: found ? [] : api.ownedStates(o.design, o.companion, key),
      placed: floorOutside(questions.roomPlaced(o, key), r),
      load: api.gameLoad(o.design, o.companion, { room: key }),
    });
  });
}

/** So near to its floor a corner of a platform is one of the floor's, in feet. */
const FLOOR_FT = 0.1;
/**
 * How a room fits, of a platform by its floor alone: its record goes up to the room's ceiling all round, where the hull may be long since narrower, and nothing of it is there. A
 * Whole Floor ends at the walls, so no corner of it is outside.
 */
export function floorOutside(p: PlacedRoom, r: api.RoomRecord | undefined): PlacedRoom {
  const platform = platformOf(r);
  if (!r || !platform || !p.outsideHull.length) return p;
  const s = r.seen;
  const low = Math.min(...(s.kind === 'pieces' ? s.pieces.map((x) => x.floor.z) : [0]));
  const corners = Array.from({ length: Math.floor(p.outsideHull.length / 3) }, (_, i) => [p.outsideHull[3 * i]!, p.outsideHull[3 * i + 1]!, p.outsideHull[3 * i + 2]!] as const);
  return { ...p, outsideHull: Float64Array.from(platform.whole ? [] : corners.filter((c) => Math.abs(into(r.frame, c)[2] - low) < FLOOR_FT).flat()) };
}

/** Width, length and height in the room's frame: of what was drawn, a corridor's along its way, a model's as it is. */
function sizeOf(r: api.RoomRecord, box: api.Box | null): api.Vec3 {
  const s = r.seen;
  if (s.kind === 'run') return [s.run.width, runLength(s.run), s.run.height];
  return box ? [box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]] : [0, 0, 0];
}

/** The middle of a room's floor in the ship: halfway across what was drawn, at its lowest. The frame's origin only marks where the drawing began. */
function middleOf(r: api.RoomRecord, box: api.Box | null): api.Vec3 {
  const f = r.frame;
  const [x, y, z] = box ? [(box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, box.min[2]] : [0, 0, 0];
  return [f[0]! * x + f[1]! * y + f[2]! * z + f[3]!, f[4]! * x + f[5]! * y + f[6]! * z + f[7]!, f[8]! * x + f[9]! * y + f[10]! * z + f[11]!];
}

/** The box of what was drawn, in the room's frame; null when there is nothing to measure. */
function boxInFrame(on: On, r: api.RoomRecord): api.Box | null {
  const s = r.seen;
  const at: api.Vec3[] = [];
  if (s.kind === 'run') {
    // Along its way, curves as they bulge; its width is left out, as it reaches to both sides alike.
    const { start, legs, height } = s.run;
    const way = [start, ...legs.map((l) => l.to)];
    const low = way.reduce((m, p) => Math.min(m, p[2]), Infinity);
    for (const [x, y] of outlinePoints(way.map((p, i) => ({ at: [p[0], p[1]], bulge: legs[i]?.bulge ?? 0 })))) at.push([x, y, low], [x, y, low + height]);
  } else if (s.kind === 'body') {
    // As it is drawn, since a curve goes farther out than its points.
    const { positions } = api.bodyView(s.body);
    for (let i = 0; i < positions.length; i += 3) at.push([positions[i]!, positions[i + 1]!, positions[i + 2]!]);
  } else if (s.kind === 'pieces') {
    for (const p of s.pieces) {
      for (const [x, y] of outlinePoints(p.outline)) {
        at.push([x, y, p.floor.z + p.floor.x * x + p.floor.y * y]);
        at.push([x, y, 'rise' in p.ceiling ? p.ceiling.z + p.ceiling.rise : p.ceiling.z + p.ceiling.x * x + p.ceiling.y * y]);
      }
    }
  } else {
    // Where people walk counts too: the hull's own inside has no size of its own, and the one Room part of a found room may
    // be there for its light alone.
    const ids = new Set([...(s.kind === 'parts' ? s.ids : s.kind === 'fit' || s.kind === 'filled' ? s.of : []), ...r.parts.flatMap((p) => (p.job === 'walked' && p.part !== null ? [p.part] : []))]);
    const f = r.frame;
    for (const id of ids) {
      if (!api.getPart(on.design, id)) continue;
      const c = questions.corners(on, id);
      for (let i = 0; i < c.length; i += 3) {
        const [x, y, z] = [c[i]! - f[3]!, c[i + 1]! - f[7]!, c[i + 2]! - f[11]!];
        at.push([f[0]! * x + f[4]! * y + f[8]! * z, f[1]! * x + f[5]! * y + f[9]! * z, f[2]! * x + f[6]! * y + f[10]! * z]);
      }
    }
  }
  if (!at.length) return null;
  const end = (pick: (a: number, b: number) => number, from: number): api.Vec3 => [0, 1, 2].map((k) => at.reduce((m, p) => pick(m, p[k]!), from)) as unknown as api.Vec3;
  return { min: end(Math.min, Infinity), max: end(Math.max, -Infinity) };
}

/** An outline's corners, and enough of its curves between them to see how far they reach. */
function outlinePoints(outline: readonly api.Corner[]): api.Vec2[] {
  return outline.flatMap((c, i) => {
    const b = outline[(i + 1) % outline.length]!.at;
    const [ax, ay] = c.at;
    if (!c.bulge) return [c.at];
    // The circle through both ends that turns by 4 atan(bulge).
    const turn = 4 * Math.atan(c.bulge);
    const off = (1 - c.bulge * c.bulge) / (4 * c.bulge);
    const [mx, my] = [(ax + b[0]) / 2 - (b[1] - ay) * off, (ay + b[1]) / 2 + (b[0] - ax) * off];
    const [r, from] = [Math.hypot(ax - mx, ay - my), Math.atan2(ay - my, ax - mx)];
    const angles = Array.from({ length: 24 }, (_, k) => from + (turn * k) / 24);
    // Where the circle reaches furthest along each axis, so that a round room reads its whole width.
    for (let q = -8; q <= 8; q++) if ((q * Math.PI) / 2 > Math.min(from, from + turn) && (q * Math.PI) / 2 < Math.max(from, from + turn)) angles.push((q * Math.PI) / 2);
    return [c.at, ...angles.map((t): api.Vec2 => [mx + r * Math.cos(t), my + r * Math.sin(t)])];
  });
}

export const roomAnswers: AnswersOf<'rooms' | 'room' | 'contents' | 'paintLost' | 'problems' | 'roomCosts' | 'edges' | 'hullSpace'> = {
  hullSpace: (on, a) => api.roomSpace(on.design, on.companion, a.room),
  edges: (on, a) => withKept(on, a.room, (o, key) => api.roomEdges(o.design, o.companion, key)),
  roomCosts: (on) => api.roomCosts(on.design, on.companion),
  rooms: (on) => roomsView(on),
  room: (on, a) => roomView(on, a.room),
  contents: (on, a) => withKept(on, a.room, (o, key) => api.roomContents(o.design, o.companion, key).map((c) => c.part)),
  paintLost: (on, a) => withKept(on, a.room, (o, key) => api.paintLost(o.design, o.companion, key, a.surfaces, a.innerWalls)),
  problems: (on, a) => checksWords(asked(on), [...api.unanswered(on.design, on.companion, a.checks), ...interiorProblems(asked(on)), ...(on.companion.folding ? api.gearProblems(on.design, on.companion) : [])]),
};
