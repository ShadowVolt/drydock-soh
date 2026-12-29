// SPDX-License-Identifier: MIT
// Claude's room tools: rooms by name, each change one undo step. They take the place of the plain tools of the same edits
// (edits.ts ROOM_TOOL_OPS); apply_edits still names every edit. Over each tool: the api's calls behind it, and its answer.
import {
  adoptRoom as adoptRoomEdit, bayFit, facesOf, FIT_DEFAULTS, fitWalked, gameLoad, liftDependents, INTERIOR_CHECKS, isInsideFaces, platformHeight, roomSpace, keepAboard, keepInside, layBarrierFloor, letDrydockKeep, loadDesign, makeRoom, mergeRooms as mergeRoomsEdit, moveRooms as moveRoomsEdit,
  fitRoomToWalked, ownedStates, PART_TYPES, planFollow, problemKey, proposeRoom, refitWalked, regenerateInnerWalls as regenerateInnerWallsEdit, removeRoom, reshapeRoom, resizeRoom as resizeRoomEdit, roomContents, roomEdges, roomPlaced, roomUses, scaleRoom, setPartRoom as setPartRoomEdit, setRoom as setRoomEdit, setRoomEdge, splitRoom as splitRoomEdit,
  type BayCraft, type BayFit, type BayWhy, type Companion, type Corner, type Edit, type GravityHeight, type MakeRoomOptions, type FitResult, type FitTrouble, type GravityArea, type GravityDown, type LightArea, type Mat4, type OwnedJob, type Piece, type Problem, type RoomEdge, type RoomLink, type RoomPatch,
  type RoomProposal, type RoomRecord, type RoomRow, type RoomShape, type RoomSurfaces, type Space, type Vec2, type Vec3,
} from '@drydock-soh/core/api';
import { questions, type Pair } from '../questions';
import type { Session } from '../session';
import type { ToolDef, ToolResult } from '../tool';
import { jointLines, openRims } from './joints';
import { axis, applied, cornersOf, floorPoints, inverse, middleOf, placeOf, runLength, sidesOf, sizeOf, standing, sub, turnAbout, turned, piecesOf, unit } from './room-shapes';
import {
  asKept, at3, BULGE, calledOf, CORNERS, fitted, freeName, GAP_WORDS, keptRoom, keptRooms, linkNamed, linkWords, listed, madeIn, num, OWN_PICTURES, FLAT_COLOR, pairOf, plural, point, POINT, problemsOf, recordsOf, refuse, REPLACE_WALKED, ROOM,
  CUT_WALKED, roomNamed, ROOMS, roomsOf, roomStep, roomTool, walkedToo,
} from './room-tool';

const WALLS = { type: 'string', enum: ['plain', 'none'] } as const;
const LIGHT = { type: 'string', enum: ['Bright', 'Dim', 'Dark'] } as const;
/** What a room's store holds, by the game's byte (rust/src/model/settings.rs HOLD_ACCESS). */
const STORES = ['nothing', 'Armory', 'Bar', 'Feeder', 'Fuel Coupling', 'Vehicle Bay', 'Hold', 'Pantry', 'Pharmacy', 'Wardrobe'] as const;
const GRAVITY = {
  type: 'object',
  properties: {
    down: { type: 'string', enum: ['flat', 'out', 'in', 'floor', 'curve', 'from_curve', 'none'], description: "flat: straight down; out from or in to the point at, or the line along; floor: square to the floor; curve, from_curve: toward or away from path; none: weightless, where crew go up or down only on a ladder over the full height, its ends in rooms with gravity" },
    at: POINT,
    along: POINT,
    path: CORNERS,
    closed: { type: 'boolean', description: "the path's end joins its start" },
    middle: { type: 'string', enum: ['nobody', 'weightless'], description: "for out, in and curves, the middle where the downs meet: 'nobody' can be there (when left out), or people float there" },
    pieces: { type: 'array', items: { type: 'string' }, description: "these pieces alone, such as 'p2'" },
  },
  required: ['down'],
  additionalProperties: false,
} as const;
const SIZE = { ...POINT, description: 'width, length, height in feet' } as const;

const FLAT: GravityDown = { kind: 'flat', dir: [0, 0, -1] };
const GRAVITY_HEIGHT = { anyOf: [{ type: 'string', enum: ['jump_out', 'full'] }, { type: 'number' }] } as const;
const GRAVITY_HEIGHT_WORDS = "how high a platform's gravity goes: 'jump_out', so that the largest player can jump out of it (a new platform has this); 'full', up to the top of its room or the platform above; or feet";
const INNER_WALLS = "a room from a hull part: walls of its own, copied from the hull's inner faces. Without them nothing of it is seen, and from inside one looks through the hull into space. Taken away, they go with the paint on them";
const HULL_DISTANCE = 'feet people stay from the hull, from 0 to what there is room for';
function gravityHeight(tool: string, v: unknown): GravityHeight {
  if (v === 'jump_out') return 'jump-out';
  if (v === 'full') return 'full';
  if (typeof v === 'number' && v > 0 && Number.isFinite(v)) return v;
  return refuse(tool, "gravity_height is 'jump_out', 'full' or a height in feet over 0.");
}
const platformOf = (pair: Pair, key: string): boolean => rowOf(pair, key).platform;
const recordOf = (c: Companion, key: string): RoomRecord => recordsOf(c)!.rooms[key]! as RoomRecord;

// ------------------------------------------------------------------ words about a room

const surfaceWords = (s: RoomSurfaces): string => (s.floor === s.walls && s.walls === s.ceiling ? `walls ${s.walls}` : `floor ${s.floor}, walls ${s.walls}, ceiling ${s.ceiling}`);
const lightWords = (l: LightArea): string => `${l.light}${l.sunlit ? ' and sunlit' : ''}${l.pieces?.length ? ` in ${l.pieces.join(', ')}` : ''}`;
function gravityWords(g: GravityArea): string {
  const d = g.down;
  const way = d.kind === 'flat' ? 'straight down' : d.kind === 'floor' ? 'square to the floor' : d.kind === 'curve' ? (d.to === 'in' ? 'toward a curve' : 'away from a curve') : `${d.to === 'in' ? 'in to' : 'out from'} a ${d.kind === 'point' ? 'center' : 'line'}`;
  return `${g.mode === 'none' ? 'weightless' : way}${g.middle === 'weightless' ? ', weightless middle' : ''}${g.turnDeg ? `, ${num(g.turnDeg)} degrees a patch` : ''}${g.pieces?.length ? ` in ${g.pieces.join(', ')}` : ''}`;
}
function sizeWords(pair: Pair, row: RoomRow): string {
  const r = row.key === null ? undefined : recordOf(pair.companion, row.key);
  if (r?.seen.kind === 'run') return `${num(runLength(r.seen.run))} ft long, ${num(r.seen.run.width)} by ${num(r.seen.run.height)}`;
  const s = sizeOf(pair, row);
  return s ? `${s.map(num).join(' by ')} ft` : 'no size of its own';
}
const floorWords = (row: RoomRow): string => (row.floorFt === null ? 'no level floor' : `floor at ${num(row.floorFt)} ft`);
/** Where a room is, by the middle of its floor. */
const middleWords = (pair: Pair, row: RoomRow): string => {
  const at = middleOf(pair, row);
  return at ? `, middle ${point(at.map((k) => to(k, 2)))}` : '';
};
/** A room made from a hull part, whose space Drydock works out from the part. */
const isFilled = (r: RoomRecord): boolean => r.walked !== null && r.walked !== 'seen' && r.walked.kind === 'filled';
const gravityHeightWords = ({ design, companion }: Pair, key: string): string => {
  const h = platformHeight(design, companion, key);
  return h.shown ? `its gravity goes ${num(h.ft)} ft up` : 'its room has the same down, so it has no gravity height of its own';
};
const rowOf = ({ design, companion }: Pair, key: string): RoomRow => roomsOf(design, companion).find((r) => r.key === key)!;
const nameOf = (pair: Pair, key: string): string => recordOf(pair.companion, key).name;

const JOBS: Readonly<Record<OwnedJob, readonly [string, string]>> = {
  walked: ['walkable space', 'walkable spaces'], surfaces: ['set of surfaces', 'sets of surfaces'], light: ['light carrier', 'light carriers'], edge: ['edge barrier', 'edge barriers'], sight: ['sight barrier', 'sight barriers'], solid: ['object barrier', 'object barriers'],
  doorway: ['doorway part', 'doorway parts'], path: ['crew path', 'crew paths'], lining: ['lining', 'linings'], steps: ['flight of steps', 'flights of steps'], use: ['part of a use', 'parts of uses'], aboard: ['aboard shell', 'aboard shells'],
};
const IN_SLAB: readonly [string, string] = ['barrier in the slab', 'barriers in the slab'];
/** What a room brought with it, counted by what it is for. */
function broughtWords(r: RoomRecord): string {
  const by = new Map<readonly [string, string], number>();
  for (const p of r.parts) {
    if (p.part === null) continue;
    // A platform's barrier in the middle of its slab holds nobody at an edge.
    const words = p.job === 'edge' && p.key === 'under' ? IN_SLAB : JOBS[p.job];
    by.set(words, (by.get(words) ?? 0) + 1);
  }
  return by.size ? `It brought ${listed([...by].map(([words, n]) => `${n} ${words[n === 1 ? 0 : 1]}`), 12)}.` : 'It brought no parts.';
}

/** What is wrong with each room, by the row's place in the list: the interior's problems, and the last check's errors and warnings about its parts. */
const problemsByRoom = (s: Session, pair: Pair, rows: readonly RoomRow[]): Problem[][] =>
  byRoom(pair, rows, [...problemsOf(pair.design, pair.companion), ...s.lastProblems.filter((p) => p.severity !== 'note')]);

/** Those of `all` about each room, by the row's place in the list: about its parts, or those of a joint it has. */
export function byRoom({ design, companion }: Pair, rows: readonly RoomRow[], all: readonly Problem[]): Problem[][] {
  const at = new Map<number, Set<number>>();
  const put = (part: number | null, i: number): void => {
    if (part !== null) at.set(part, (at.get(part) ?? new Set()).add(i));
  };
  const place = new Map(rows.map((r, i) => [r.key, i] as const));
  rows.forEach((row, i) => {
    row.parts.forEach((p) => put(p, i));
    if (row.key !== null) recordOf(companion, row.key).parts.forEach((p) => put(p.part, i));
  });
  for (const l of Object.values(recordsOf(companion)?.links ?? {}) as RoomLink[]) {
    for (const e of l.ends) {
      const i = 'room' in e ? place.get(e.room) : undefined;
      if (i !== undefined) for (const p of [l.part, ...l.parts.map((x) => x.part)]) put(p, i);
    }
  }
  const out: Problem[][] = rows.map(() => []);
  for (const p of all) for (const i of new Set(p.parts.flatMap((id) => [...(at.get(id) ?? [])]))) out[i]!.push(p);
  return out;
}

/** The way to mend each problem of the interior that has one, by the check's fix (INTERIOR_CHECKS); explain_problem for the rest. */
const FIXES: Readonly<Record<string, string>> = {
  refitWalked: 'fix_room refit', setRoomEdge: 'set_room_edges', letDrydockKeep: "fix_room fit_room keeps the part; keep_again makes it anew", keepInside: 'fix_room cut_out', closeGap: 'rejoin_rooms', layBarrierFloor: 'fix_room thicken', setLiftLink: 'set_lift', keepAboard: 'fix_room keep_aboard', bakeRoomLight: 'bake_room_light', setRoom: 'set_room ceiling_glow',
};
const fixOf = (p: Problem): string => {
  const fix = INTERIOR_CHECKS[p.id]?.fix;
  if (fix && FIXES[fix]) return ` (${FIXES[fix]})`;
  // No one call mends it: what to do is explain_problem's to say. A key with many points in it is longer than what it leads to.
  const key = problemKey(p);
  return key.length <= 120 ? ` (explain_problem ${key})` : '';
};

/** 'front' and the rest, by the way out of the room in its own frame: +y is the front, +x the right. */
const SIDES = { front: [0, 1], back: [0, -1], left: [-1, 0], right: [1, 0] } as const;
const sideName = (out: Vec2): string => Object.entries(SIDES).find(([, d]) => out[0] * d[0] + out[1] * d[1] > 0.95)?.[0] ?? '';

const to = (x: number, places: number): number => Math.round(x * 10 ** places) / 10 ** places || 0;

/** The ship's directions, by the way they go. */
const WAYS: readonly (readonly [string, Vec3])[] = [['starboard', [1, 0, 0]], ['port', [-1, 0, 0]], ['the bow', [0, 1, 0]], ['the stern', [0, -1, 0]], ['above', [0, 0, 1]], ['below', [0, 0, -1]]];
/** How a room stands that isn't square to the ship: where its front points, and its own x and y, which its corners, lines and steps are in; '' for one that is. */
function turnWords(frame: Mat4): string {
  const [x, y] = [axis(frame, 0), axis(frame, 1)];
  if (x[0] > 1 - 1e-9 && y[1] > 1 - 1e-9) return '';
  const fine = (v: Vec3): string => `(${v.map((k) => to(k, 4)).join(', ')})`;
  const front = WAYS.find(([, w]) => y[0] * w[0] + y[1] * w[1] + y[2] * w[2] > 0.999)?.[0];
  const turn = axis(frame, 2)[2] > 1 - 1e-9 ? `, turned ${num((Math.atan2(x[1], x[0]) * 180) / Math.PI)} degrees` : ', tilted';
  return `${turn}${front ? `, its front to ${front}` : ''}; in the ship its own x is ${fine(x)} and its y ${fine(y)}`;
}

/** One room whole. */
function roomLines(s: Session, live: Pair, row: RoomRow, withParts: boolean): (string | (() => string))[] {
  const pair = asKept(live, row);
  const { design, companion, key } = pair;
  const r = recordOf(companion, key);
  const lines: (string | (() => string))[] = [
    `${row.name}: ${row.platform ? `a platform${row.within === null ? '' : ` in ${nameOf(pair, row.within)}`}` : row.kind === 'look-only' ? 'a room only for looks' : row.kind === 'corridor' ? 'a corridor' : 'a room'}, ${floorWords(row)}, ${sizeWords(pair, rowOf(pair, key))}${middleWords(pair, rowOf(pair, key))}${turnWords(r.frame)}.`,
  ];
  if (row.key === null) lines.push('Found: it was made outside Drydock. Ask the user before take_over_room takes it over; what follows is how it would be then.');
  if (row.maybeCorridor) lines.push('It may be a corridor: it is long and has two doors.');
  const wrong = problemsByRoom(s, live, [row])[0]!;
  if (wrong.length) lines.push(`Wrong with it: ${wrong.length}.`, ...wrong.map((p) => `- ${p.title}${fixOf(p)}`));
  const more = [r.crew ? 'crew use it' : 'crew stay out', r.crawl ? 'a crawlspace' : '', r.sight ? 'its walls block sight' : '', r.access ? `it opens the ${STORES[r.access & 15] ?? 'store'}` : ''].filter(Boolean);
  lines.push(`${surfaceWords(r.surfaces)}; light ${r.light.filter((l) => l.pieces === null || l.pieces.length).map(lightWords).join('; ')}; down ${r.gravity.length ? r.gravity.map(gravityWords).join('; ') : 'straight down'}; ${more.join(', ')}.`);
  if (row.platform) lines.push(`Platform: ${gravityHeightWords(pair, key)}.`);
  if (isFilled(r)) {
    const space = roomSpace(design, companion, key);
    lines.push(`From a hull part${space ? `: people stop up to ${num(space.farthestFt)} ft from the hull` : ''}; ${r.seen.kind === 'hull' ? 'no walls of its own' : 'walls of its own'}.`);
  }
  if (r.note) lines.push(`Note: ${r.note.text}`);
  const links = Object.entries(recordsOf(companion)?.links ?? {}).filter(([, l]) => l.ends.some((e) => 'room' in e && e.room === key));
  lines.push(links.length ? 'Joints:' : 'It has no joints.', ...links.flatMap(([k]) => jointLines(pair, k, key)));
  const uses = roomUses(design, companion, key);
  if (uses.length) lines.push('For:', ...uses.map((u) => `- ${u.kind} ${u.name}${withParts ? ` #${u.parts.join(', #')}` : ''}${u.troubles.length ? `: ${u.troubles.join(' ')}` : ''}`));
  const load = gameLoad(design, companion, { room: key });
  lines.push(`Costs the game ${plural(load.walkedParts, 'walked part')}, ${plural(load.pathSegments, 'path segment')}, ${plural(load.parts, 'part')}, ${num(load.bytes / 1000)} kB.`);
  if (r.seen.kind === 'run') {
    const run = r.seen.run;
    const pts = floorPoints(run).map((p) => applied(r.frame, p));
    // Finer than other places: given back to add_corridor, the path is to be the same one.
    const fine = (p: Vec3, bulge?: number): string => `(${[...p.map((x) => to(x, 2)), ...(bulge ? [`bend ${to(bulge, 4)}`] : [])].join(', ')})`;
    lines.push(`Path${run.closed ? ', closed' : ''}: ${pts.map((p, i) => fine(p, i ? run.legs[i - 1]!.bulge : undefined)).join(' ')}`);
    let roll = 0;
    if (run.legs.some((l) => l.roll)) lines.push(`Rolled by the end of each leg: ${run.legs.map((l) => to(((roll += l.roll ?? 0) * 180) / Math.PI, 2)).join(', ')}`);
  }
  for (const p of piecesOf(r)) {
    lines.push(`${p.id}: sides ${sidesOf(p).map((x) => `${x.key}${sideName(x.out) ? ` ${sideName(x.out)}` : ''} ${num(x.length)} ft`).join(', ')}; corners ${p.outline.map((c) => `[${[...c.at.map((x) => to(x, 2)), ...(c.bulge ? [to(c.bulge, 4)] : [])].join(', ')}]`).join(' ')}`);
  }
  const edges = row.kind === 'look-only' ? [] : roomEdges(design, companion, key);
  // A platform's edges are open until somebody holds them: open is no choice anybody made there.
  const chosen = row.key !== null && !row.platform;
  for (const [how, words] of [['no', 'Nobody is held at'], ['open', chosen ? 'Left open on purpose' : 'Open edges'], ...(row.platform ? ([['barrier', 'Held edges']] as const) : [])] as const) {
    const at = edgesSaid(edges.filter((e) => e.holds === how));
    if (at.length) lines.push(`${words}: ${listed(at)}.`);
  }
  if (row.key !== null) {
    const changed = [key, ...links.map(([k]) => k)].flatMap((k) => ownedStates(design, companion, k).filter((o) => o.state === 'edited' || o.state === 'deleted').map((o) => `"${k === key ? '' : `${k} `}${o.job} ${o.key}" ${o.state === 'edited' ? 'changed' : 'deleted'}`));
    if (changed.length) lines.push(`By hand, so Drydock leaves them: ${listed(changed)}. fix_room keep_again gives one back.`);
  }
  if (withParts) {
    const parts = roomContents(design, companion, key);
    lines.push(`Walked parts ${row.parts.join(', ') || 'none'}. Moves with it: ${parts.map((p) => p.part).join(', ') || 'nothing'}.`);
  }
  return lines;
}

// roomList, roomContents, ownedStates, gameLoad. A line a room: name, floor, size, "found" for one not kept track of, what is wrong; with `room`, that one whole, its joints with their names among it.
const listRooms = roomTool(
  'list_rooms',
  'Lists rooms by name with the height of their floor, size, middle and what is wrong, those with problems first, platforms under their room, and the lifts crew need; with room, everything about that one, its joints and sides by key. Every room tool also takes "#81", the room part 81 is of.',
  {
    room: { ...ROOM, required: false },
    search: { type: 'string', description: 'only names with this in them' },
    parts: { type: 'boolean', description: 'part ids too' },
    all: { type: 'boolean', description: 'however long the answer' },
  },
  (s, v) => {
    const pair = pairOf(s, 'list_rooms');
    const { design, companion } = pair;
    // A record kept as it was read: the rooms it holds can't be listed, and an empty list would say there are none.
    const kept = companion.unused?.roomsValue;
    if (kept !== undefined) {
      const newer = Number((kept as { v?: unknown } | null)?.v) > 1;
      return { text: newer ? "The rooms of this ship were made by a newer Drydock, so they can't be listed or changed here. They are kept as they are, and everything else in the ship can be changed." : "Drydock's own record of this ship's rooms can't be read, so they can't be listed or changed here. The record is kept as it is, and everything else in the ship can be changed." };
    }
    const told = (lines: readonly (string | (() => string))[], more: string): ToolResult => ({ text: v.all ? lines.map((l) => (typeof l === 'string' ? l : l())).join('\n') : fitted(lines, more) });
    if (v.room !== undefined) return told(roomLines(s, pair, roomNamed('list_rooms', design, companion, v.room).row, v.parts === true), 'all: true gives everything');
    const every = roomsOf(design, companion);
    if (!every.length) return { text: 'The ship has no rooms yet. add_room makes one.' };
    const search = v.search?.toLowerCase() ?? '';
    const rows = every.filter((r) => r.name.toLowerCase().includes(search));
    const wrong = problemsByRoom(s, pair, rows);
    const all = rows.map((row, i) => ({ row, wrong: wrong[i]! }));
    // A platform stands under its room, and its problems bring the room up with it.
    const platformsOf = (key: string | null): typeof all => (key === null ? [] : all.filter((x) => x.row.within === key).flatMap((x) => [x, ...platformsOf(x.row.key)]));
    const troubled = (x: (typeof all)[number]): number => Number([x, ...platformsOf(x.row.key)].some((y) => y.wrong.length > 0));
    const order = all
      .filter((x) => x.row.within === null || !rows.some((r) => r.key === x.row.within))
      .sort((a, b) => troubled(b) - troubled(a))
      .flatMap((x) => [x, ...platformsOf(x.row.key)]);
    const found = rows.filter((r) => r.key === null).length;
    const bad = wrong.filter((w) => w.length).length;
    const platforms = rows.filter((r) => r.platform).length;
    const head = [plural(rows.length - platforms, 'room'), platforms ? plural(platforms, 'platform') : '', found ? `${found} found (made outside Drydock)` : '', bad ? `${bad} with problems` : ''].filter(Boolean).join(', ');
    return told(
      [
        `${head}.`,
        ...order.map(({ row, wrong: w }) => () => {
          const host = row.within === null ? undefined : every.find((r) => r.key === row.within);
          const kind = row.platform ? `, platform${host ? ` in ${host.name}` : ''}` : row.kind === 'corridor' ? ', corridor' : row.kind === 'look-only' ? ', for looks' : '';
          const parts = v.parts ? `, parts ${row.parts.join(' ')}` : '';
          return `${host ? '  ' : ''}${calledOf(row, every)}, ${floorWords(row)}, ${sizeWords(pair, row)}${middleWords(pair, row)}${kind}${row.key === null ? ', found' : ''}${parts}${w.length ? `; ${plural(w.length, 'problem')}: ${w[0]!.title}` : ''}`;
        }),
        ...(search ? [] : liftDependents(design, companion).flatMap((l) => (l.berths + l.stations ? [`Lift ${l.lift}: ${plural(l.berths, 'berth')} and ${plural(l.stations, 'station')} can't be reached on foot${l.players ? ", and crew don't ride it" : ', and need it'}.`] : []))),
      ],
      'narrow it with search, or all: true',
    );
  },
);

// ------------------------------------------------------------------ making and shaping

const pieceOf = (id: string, outline: readonly Corner[], height: number): Piece => ({ id, outline, floor: { z: 0, x: 0, y: 0 }, ceiling: { z: height, x: 0, y: 0 } });
const tooFew = (tool: string, field: string): never => refuse(tool, `${field} needs three corners or more.`);

/** The middle of the lowest face of the box round some parts, for a model that says no place of its own. */
function underParts(tool: string, pair: Pair, parts: readonly number[]): Vec3 {
  const boxes = parts.map((id) => (questions.part(pair.design, id) ? questions.shape(pair.design, id).box : refuse(tool, `the ship has no part ${id}.`))).filter((b) => b !== null);
  if (!boxes.length) return refuse(tool, 'those parts have no shape.');
  const lo = (k: 0 | 1 | 2): number => Math.min(...boxes.map((b) => b.min[k]));
  const hi = (k: 0 | 1 | 2): number => Math.max(...boxes.map((b) => b.max[k]));
  return [(lo(0) + hi(0)) / 2, (lo(1) + hi(1)) / 2, lo(2)];
}

/** What is round a place inside the ship: the closed Hull parts it lies in, and the space as a room would have it; null where none was found. */
function roundOf({ design, companion }: Pair, at: Vec3): { readonly hull: readonly number[]; readonly space: { readonly pieces: readonly Piece[]; readonly walked: Space | null; readonly frame: Mat4 } | null; readonly leaks: RoomProposal['leaks'] } {
  const found = proposeRoom(design, at, companion);
  // Its box first: that is quick, and the inside test alone would take a loose sheet under the place for a hull round it.
  const boxed = (id: number): boolean => {
    const b = questions.shape(design, id).box;
    return b !== null && at.every((x, k) => b.min[k]! < x && b.max[k]! > x);
  };
  const { id, type } = questions.partTable(design);
  const hull = Array.from(id).filter((p, i) => type[i] === PART_TYPES.Hull && boxed(p) && isInsideFaces(facesOf(design, p), at));
  return { hull, space: found.frame && (found.pieces.length || found.walked) ? { pieces: found.pieces, walked: found.walked, frame: found.frame } : null, leaks: found.leaks };
}
const leakWords = (leaks: RoomProposal['leaks']): string[] => leaks.map((l) => `It is open at ${point(l.at)}, ${num(l.widthFt)} ft wide.`);
const INSIDE = 'a place in the open inside a hull or a modeled space, 3 ft or so over its floor';

// proposeRoom. What add_room with inside would make there, and where the space is open.
const proposeRoomTool = roomTool(
  'preview_room',
  'Looks at the space round a place inside the ship and says what room add_room with inside would make of it. Changes nothing.',
  { at: { ...POINT, required: true, description: INSIDE } },
  (s, v) => {
    const at = at3(v.at);
    const { hull, space, leaks } = roundOf(pairOf(s, 'preview_room'), at);
    if (!hull.length && !space) return { text: fitted([`No closed space was found round ${point(at)}: it is outside the ship, inside something solid, or open on a side.`, ...leakWords(leaks)], '') };
    const all = space?.pieces.flatMap((p) => p.outline.map((c) => c.at)) ?? [];
    const wide = (k: 0 | 1): number => Math.max(...all.map((c) => c[k])) - Math.min(...all.map((c) => c[k]));
    // Over the corners: a floor and a ceiling may slope.
    const slope = (s: { readonly z: number; readonly x?: number; readonly y?: number }, [x, y]: Vec2): number => s.z + (s.x ?? 0) * x + (s.y ?? 0) * y;
    const high = Math.max(0, ...(space?.pieces ?? []).flatMap((p) => p.outline.map((c) => slope(p.ceiling, c.at) + ('rise' in p.ceiling ? p.ceiling.rise : 0) - slope(p.floor, c.at))));
    return {
      text: fitted(
        [
          space && !space.pieces.length
            ? 'People could be in all of it.'
            : space
            ? `People could walk in ${num(wide(0))} by ${num(wide(1))} ft there, up to ${num(high)} ft high, floor at ${point(placeOf(space.frame))}${space.pieces.length > 1 ? `, in ${space.pieces.length} pieces` : ''}.`
            : 'No floor was found that people could walk on: after add_room, set_room_shape with an outline and a height draws it.',
          hull.length ? `It is inside hull ${listed(hull.map((id) => `#${id}`))}, whose inner faces would be the walls. With line: true the room gets a copy of them as its own.` : 'No closed hull is round it: the room is that space alone, and the parts round it stay as they are.',
          ...(space?.walked ? ['The room would be all of that hull part\'s inside, and go with the part.'] : []),
          ...leakWords(leaks),
          'Nothing was changed.',
        ],
        'the other openings are not listed',
      ),
    };
  },
);

// makeRoom. "Made Galley, 20 by 14 by 9 ft, walls plain, light Bright.", then the edit's notes.
const addRoom = roomTool(
  'add_room',
  'Adds a room with the hidden parts the game needs. Always say walls and light: ask the user when they have not said. Its shape is a size, an outline with a height, parts already modeled, or the space round a place inside; set_room changes the rest, gravity too.',
  {
    name: { type: 'string', required: true, description: 'unique in the ship' },
    walls: { type: 'string', required: true, description: "'plain' (Drydock draws floor, walls and ceiling and keeps them right) or 'none' (an open space to model in)", schema: WALLS },
    light: { type: 'string', required: true, description: "'Bright', 'Dim' or 'Dark'", schema: LIGHT },
    at: { type: 'array', description: 'the middle of its floor', schema: POINT },
    up: { type: 'array', description: 'its own up, for a room that leans; [0, 0, 1] when left out', schema: POINT },
    turn_deg: { type: 'number', description: 'its turn about its up' },
    shape: { type: 'string', description: "for size; 'box' when left out", schema: { type: 'string', enum: ['box', 'round', 'dome'] } },
    size: { type: 'array', description: SIZE.description, schema: SIZE },
    outline: { type: 'array', description: `corners of its floor about at: ${BULGE}`, schema: CORNERS },
    height: { type: 'number', description: 'for outline' },
    parts: { type: 'array', items: { type: 'integer' }, description: 'Room and Mesh parts that are the room; then use fit_walked_space' },
    inside: { type: 'array', description: `the space round ${INSIDE}: preview_room says what it is. Needs walls 'none'`, schema: POINT },
    line: { type: 'boolean', description: "with inside, in a hull: copy the hull's inner faces as the room's own walls" },
    crew: { type: 'boolean', description: 'crew use it' },
    crawl: { type: 'boolean', description: 'a crawlspace: a low ceiling is meant' },
    own_pictures: { type: 'boolean', description: OWN_PICTURES },
    flat_color: { type: 'boolean', description: FLAT_COLOR },
  },
  (s, v) => {
    const tool = 'add_room';
    const pair = pairOf(s, tool);
    const name = freeName(tool, pair, v.name);
    const given = [v.size && 'size', v.outline && 'outline', v.parts && 'parts', v.inside && 'inside'].filter(Boolean);
    if (given.length !== 1) refuse(tool, given.length ? `give one shape, not ${listed(given as string[])}.` : 'give its shape: a size, an outline with a height, parts, or a place inside.');
    if (v.shape !== undefined && !v.size) refuse(tool, 'shape goes with a size.');
    if (v.height !== undefined && !v.outline) refuse(tool, 'height goes with an outline; a size has its own.');
    if (v.line !== undefined && !v.inside) refuse(tool, 'line goes with inside.');
    if (v.inside && (v.at || v.up || v.turn_deg !== undefined)) refuse(tool, 'a room made of the space inside stands where that is: leave at, up and turn_deg out.');
    if (v.inside && v.walls !== 'none') refuse(tool, "the space inside has walls of its own: walls is 'none' there. In a hull, line: true copies its inner faces.");
    const round = v.inside ? roundOf(pair, at3(v.inside)) : null;
    if (round && !round.hull.length && !round.space) refuse(tool, `no closed space was found round ${point(at3(v.inside))}. preview_room says where it is open.`);
    if (round && v.line && !round.hull.length) refuse(tool, 'no closed hull is round that place, so there is nothing to line it with.');
    if (!v.parts && !v.at && !round) refuse(tool, 'say where it stands: at, the middle of its floor.');
    const frame = round ? (round.space?.frame ?? standing(at3(v.inside), [0, 0, 1], 0)) : standing(v.at ? at3(v.at) : underParts(tool, pair, v.parts as number[]), unit(v.up ? at3(v.up) : [0, 0, 1]) ?? refuse(tool, 'up is a direction, not [0, 0, 0].'), v.turn_deg ?? 0);
    let shape: RoomShape;
    if (round) {
      const pieces = round.space ? ({ kind: 'pieces', pieces: round.space.pieces } as const) : null;
      shape = round.hull.length ? { seen: { kind: 'hull', ids: round.hull, at: applied(inverse(frame), at3(v.inside)) }, walked: round.space?.walked ?? pieces, frame } : { seen: pieces!, frame };
    } else if (v.size) shape = { starter: (v.shape ?? 'box') as 'box', size: at3(v.size), frame };
    else if (v.outline) {
      if (v.outline.length < 3) tooFew(tool, 'outline');
      if (v.height === undefined) refuse(tool, 'an outline needs a height, floor to ceiling.');
      shape = { seen: { kind: 'pieces', pieces: [pieceOf('p1', cornersOf(v.outline), v.height!)] }, frame };
    } else shape = { seen: { kind: 'parts', ids: v.parts as number[] }, frame };
    const walls = v.walls as 'plain' | 'none';
    const edit = makeRoom(shape, {
      name, surfaces: { floor: walls, walls, ceiling: walls }, light: v.light as LightArea['light'], ...(v.own_pictures === undefined ? {} : { ownPictures: v.own_pictures }), ...(v.flat_color === undefined ? {} : { flatColor: v.flat_color }),
      ...(v.crew === undefined ? {} : { crew: v.crew }), ...(v.crawl === undefined ? {} : { crawl: v.crawl }), ...(v.line ? { line: true } : {}),
    });
    return roomStep(s, tool, 'Add room', [edit], (after, before) => {
      const key = madeIn('rooms', before.companion, after.companion)[0]!;
      const r = recordOf(after.companion, key);
      return [
        `Made ${r.name}, ${sizeWords(after, rowOf(after, key))}, floor at ${point(placeOf(r.frame))}: walls ${v.walls}, light ${lightWords(r.light[0]!)}${r.gravity[0] && r.gravity[0].down.kind !== 'flat' ? `, down ${gravityWords(r.gravity[0])}` : ''}.`,
        ...(round?.hull.length ? [`Its walls are ${v.line ? 'a lining copied from' : 'the inner faces of'} hull ${listed(round.hull.map((id) => `#${id}`))}.`] : []),
        ...(round && !round.space ? ['Nobody can walk in it yet: draw where people walk with set_room_shape, an outline and a height.'] : []),
        ...leakWords(round?.leaks ?? []),
        ...(v.parts && walls === 'plain' ? ['Its walls are the model: Drydock draws plain ones only for a room with an outline.'] : []),
        `${broughtWords(r)} ${r.crew ? 'Crew use it.' : 'Crew stay out of it.'}`,
      ];
    });
  },
);

/** The room made from hull part `part` already, or null. */
function roomOfPart(companion: Companion, part: number): string | null {
  const has = (r: RoomRecord): boolean => (isFilled(r) && r.walked !== null && r.walked !== 'seen' && r.walked.kind === 'filled' && r.walked.of.includes(part)) || (r.seen.kind === 'hull' && r.seen.ids.length === 1 && r.seen.ids[0] === part);
  return Object.values(recordsOf(companion)?.rooms ?? {}).find((r) => has(r as RoomRecord))?.name ?? null;
}

// makeRoom({ inside }). One room that is the whole inside of a hull part.
const addRoomFromHull = roomTool(
  'add_room_from_hull',
  "Makes the whole inside of a Hull part one room, at any size: a cupola, a pod, a dome. People can be up to the hull, and float unless gravity is given. Nothing that shows is added. The room goes with the part when that is moved or reshaped in the model. A part that isn't closed, is too narrow for a person or is too complex is refused with the reason: then draw a room in it with add_room.",
  {
    part: { type: 'integer', required: true, description: 'the Hull part' },
    at: { type: 'array', description: 'a place inside it, in the ship, for a part with several insides; the roomiest when left out', schema: POINT },
    gravity: { type: 'object', description: "which way is down; at and along are in the ship, path is in the room's x and y. People float when left out", schema: GRAVITY },
    inner_walls: { type: 'boolean', description: INNER_WALLS },
    hull_distance: { type: 'number', description: `${HULL_DISTANCE}; left out: 2.35, and less in a part under 6.7 ft wide` },
    name: { type: 'string', description: 'unique in the ship' },
    light: { type: 'string', description: "'Bright', 'Dim' or 'Dark'; Bright when left out", schema: LIGHT },
  },
  (s, v) => {
    const tool = 'add_room_from_hull';
    const pair = pairOf(s, tool);
    if (!questions.part(pair.design, v.part)) refuse(tool, `the ship has no part ${v.part}.`);
    const there = roomOfPart(pair.companion, v.part);
    if (there !== null) refuse(tool, `${there} is made from part ${v.part} already. set_room changes it.`);
    const shape: RoomShape = { inside: v.part, ...(v.at ? { at: at3(v.at) } : {}), ...(v.hull_distance === undefined ? {} : { insetFt: v.hull_distance }) };
    const opts: MakeRoomOptions = {
      ...(v.name === undefined ? {} : { name: freeName(tool, pair, v.name) }),
      ...(v.light === undefined ? {} : { light: v.light as LightArea['light'] }),
      ...(v.inner_walls ? { line: true } : {}),
    };
    let gravity: GravityArea | undefined;
    if (v.gravity) {
      // A place in the ship is kept in the room's own frame, which the room has only once it is made: so it is made on trial first.
      const placed = v.gravity.at !== undefined || v.gravity.along !== undefined || v.gravity.path !== undefined;
      const tried = placed ? triedNotes(pair, makeRoom(shape, opts)).after.companion : null;
      const frame = tried ? recordOf(tried, madeIn('rooms', pair.companion, tried)[0]!).frame : standing([0, 0, 0], [0, 0, 1]);
      gravity = gravityArea(tool, { name: 'The room', frame } as RoomRecord, v.gravity);
    }
    return roomStep(s, tool, 'Add room', [makeRoom(shape, { ...opts, ...(gravity ? { gravity: [gravity] } : {}) })], (after, before) => {
      const key = madeIn('rooms', before.companion, after.companion)[0]!;
      const r = recordOf(after.companion, key);
      const row = rowOf(after, key);
      const space = roomSpace(after.design, after.companion, key);
      const down = r.gravity.length ? r.gravity.map(gravityWords).join('; ') : 'straight down';
      return [
        `Made ${r.name} from part ${v.part}, ${sizeWords(after, row)}${middleWords(after, row)}: light ${lightWords(r.light[0]!)}, ${down === 'weightless' ? 'weightless' : `down ${down}`}.`,
        ...(space ? [`People stop up to ${num(space.farthestFt)} ft from the hull.`] : []),
        v.inner_walls ? 'It has walls of its own, copied from the hull.' : 'Nothing of it is seen: from inside one looks through the hull into space. set_room inner_walls adds walls.',
        `${broughtWords(r)} ${r.crew ? 'Crew use it.' : 'Crew stay out of it.'}`,
      ];
    });
  },
);

/** How high the form of a platform is drawn to begin with: the core works it out from the room, up to whose top what one sees of it goes. */
const PLATFORM_DRAWN_FT = 9;

// makeRoom({ platform }). A floor with its own gravity in a room.
const addPlatform = roomTool(
  'add_platform',
  "Adds a platform to a room: a 1 ft slab to stand on, with a gravity of its own, for a room where people float or whose down is another way. It is a room of its own, named in every tool that takes one; move_rooms moves and turns it, delete_room gives its place back. Its edges are open: nobody is held until set_room_edges holds them. Give one of size, outline or whole_floor. A hallway or an opening joins it with joined_to.",
  {
    room: ROOM,
    at: { type: 'array', required: true, description: 'the middle of its top, in the ship; with whole_floor any place in the room at the height of its top', schema: POINT },
    size: { type: 'array', description: 'a box: [width, length] in feet', schema: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } },
    outline: { type: 'array', description: `corners of its top about at: ${BULGE}`, schema: { ...CORNERS, minItems: 3 } },
    whole_floor: { type: 'boolean', description: 'a floor from wall to wall of the room, out to the hull, which follows them' },
    turn_deg: { type: 'number', description: 'its turn about its up' },
    down: { type: 'array', description: "the way people on it fall, [x, y, z] in the ship; its floor is square to it. The room's own down when left out; [0, 0, 1] turns it over", schema: POINT },
    gravity_height: { type: 'any', description: GRAVITY_HEIGHT_WORDS, schema: GRAVITY_HEIGHT },
    edges: { type: 'string', description: "'open' (left out) or 'held': unseen barriers at its edges", schema: { type: 'string', enum: ['open', 'held'] } },
    joined_to: { type: 'string', description: 'a joint of the room, "link-4" or "Galley - Hall", that opens onto it from now on' },
    name: { type: 'string', description: 'unique in the ship' },
    light: { type: 'string', description: "'Bright', 'Dim' or 'Dark': a light of its own; the room's, and with it, when left out", schema: LIGHT },
    replace_walked: CUT_WALKED,
  },
  (s, v) => {
    const tool = 'add_platform';
    const pair = pairOf(s, tool);
    const host = keptRoom(tool, pair, v.room);
    const given = [v.size && 'size', v.outline && 'outline', v.whole_floor && 'whole_floor'].filter(Boolean) as string[];
    if (given.length !== 1) refuse(tool, given.length ? `give one of them, not ${listed(given)}.` : 'give its shape: a size, an outline, or whole_floor: true.');
    if (v.outline && v.outline.length < 3) tooFew(tool, 'outline');
    const up = v.down ? (unit(at3(v.down).map((x) => -x) as unknown as Vec3) ?? refuse(tool, 'down is a direction, not [0, 0, 0].')) : axis(recordOf(pair.companion, host.key).frame, 2);
    const frame = standing(at3(v.at), up, v.turn_deg ?? 0);
    const shape: RoomShape = v.outline
      ? { seen: { kind: 'pieces', pieces: [pieceOf('p1', cornersOf(v.outline), PLATFORM_DRAWN_FT)] }, frame }
      : { starter: 'box', size: [...((v.size as [number, number] | undefined) ?? [4, 4]), PLATFORM_DRAWN_FT], frame };
    const make = makeRoom(shape, {
      ...(v.name === undefined ? {} : { name: freeName(tool, pair, v.name) }),
      ...(v.light === undefined ? {} : { light: v.light as LightArea['light'] }),
      platform: {
        in: host.key,
        ...(v.gravity_height === undefined ? {} : { gravityHeight: gravityHeight(tool, v.gravity_height) }),
        ...(v.whole_floor ? { whole: true } : {}),
        ...(v.joined_to === undefined ? {} : { joint: linkNamed(tool, pair.design, pair.companion, v.joined_to) }),
        ...walkedToo(v.replace_walked),
      },
    });
    const edits: Edit[] = [make];
    // Held edges are asked of the platform by its key, which a trial gives.
    if (v.edges === 'held') edits.push(setRoomEdge(madeIn('rooms', pair.companion, triedNotes(pair, make).after.companion)[0]!, 'all', false));
    return roomStep(s, tool, 'Add platform', edits, (after, before) => {
      const key = madeIn('rooms', before.companion, after.companion)[0]!;
      const row = rowOf(after, key);
      return [
        `Made ${row.name}, a platform in ${host.row.name}, ${sizeWords(after, row)}${middleWords(after, row)}: ${gravityHeightWords(after, key)}. Its edges are ${v.edges === 'held' ? 'held' : 'open'}.`,
        broughtWords(recordOf(after.companion, key)),
      ];
    });
  },
);

/** An edge as Claude reads it: by its key, or by its middle in the ship where the key is a place in the room's own frame (rust/src/interior/edges.rs name_at). */
const edgeSaid = (e: RoomEdge): string => (e.key.startsWith('at ') ? point(e.a.map((x, k) => (x + e.b[k]!) / 2)) : e.key);
const edgesSaid = (edges: readonly RoomEdge[]): string[] => [...new Set(edges.map(edgeSaid))];
const noEdge = (tool: string, room: string, edges: readonly RoomEdge[], name: string): never => refuse(tool, `${room} has no edge ${name}; ${edges.length ? `its edges are ${listed(edgesSaid(edges), 16)}` : 'it has none'}.`);
/** The key of the edge called `name`, as it is said or as the core has it; undefined for none. */
function edgeNamed(edges: readonly RoomEdge[], name: string): string | undefined {
  const bare = (s: string): string => s.replace(/[\s()]/g, '');
  return edges.find((e) => e.key === name || bare(edgeSaid(e)) === bare(name))?.key;
}

// setRoomEdge.
const setRoomEdges = roomTool(
  'set_room_edges',
  "Holds people at edges of a room or a platform with unseen barriers, or leaves those edges open, so that one steps or jumps off. A platform's edges are open until held. list_rooms with room gives the open edges by key, or by their place. The rim of an opening to space is no edge: set_room_joint with hold holds people there.",
  {
    room: ROOM,
    edges: { type: 'array', required: true, items: { type: 'string' }, description: "their keys, such as 'p1.3', or places, such as '(-38, 0, 2)', as list_rooms gives them; or ['all']" },
    open: { type: 'boolean', required: true, description: 'true: nobody is held there; false: people are held' },
  },
  (s, v) => {
    const tool = 'set_room_edges';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    const names = [...new Set(v.edges as string[])];
    const all = names.includes('all');
    if (!names.length || (all && names.length > 1)) refuse(tool, "give the edges' keys, or 'all' alone.");
    const edges = roomEdges(pair.design, pair.companion, key);
    const keys = all ? ['all'] : [...new Set(names.map((n) => edgeNamed(edges, n) ?? noEdge(tool, row.name, edges, n)))];
    const what = all ? `all edges of ${row.name}` : `${listed(names)} of ${row.name}`;
    return roomStep(s, tool, keys.length === 1 && !all ? 'Change an edge' : 'Change edges', keys.map((k) => setRoomEdge(key, k, v.open)), (after) => {
      if (v.open) return `Open now: ${what}.`;
      const bare = edgesSaid(roomEdges(after.design, after.companion, key).filter((e) => (all || keys.includes(e.key)) && e.holds === 'no'));
      const rims = openRims(after, key);
      return [
        bare.length ? `Drydock is to hold ${what}, but people still fall off somewhere along ${listed(bare)}.` : `People are held at ${what}.`,
        ...(rims.length ? [`Still open to space, so people can fall out there: ${listed(rims)}. set_room_joint with hold: true holds them at ${rims.length === 1 ? 'it' : 'each'}.`] : []),
      ];
    });
  },
);

/** A room's drawn space with one piece in another shape: what people walk in for a model, else what its walls enclose. */
function reshaped(tool: string, r: RoomRecord, piece: string | undefined, outline: readonly unknown[] | undefined, height: number | undefined): RoomShape {
  if (r.seen.kind === 'run') refuse(tool, `${r.name} is a corridor: add_corridor changes its path, width and height.`);
  if (outline && outline.length < 3) tooFew(tool, 'outline');
  const model = r.seen.kind !== 'pieces';
  const was: readonly Piece[] = piecesOf(r);
  if (!was.length && (!outline || height === undefined)) refuse(tool, `${r.name} is a model with no walkable space drawn: give an outline and a height.`);
  if (piece !== undefined && !was.some((p) => p.id === piece)) refuse(tool, `${r.name} has no piece ${piece}; it has ${listed(was.map((p) => p.id))}.`);
  if (was.length > 1 && piece === undefined) refuse(tool, `${r.name} is drawn in ${was.length} pieces, ${listed(was.map((p) => p.id))}: say which in piece. list_rooms with the room gives their corners.`);
  const id = piece ?? was[0]?.id ?? 'p1';
  const old = was.find((p) => p.id === id);
  const next: Piece = {
    ...(old ?? pieceOf(id, [], height ?? 0)),
    ...(outline ? { outline: cornersOf(outline) } : {}),
    // A new height is over the floor's own, whatever its slope; a dome keeps its rise.
    ...(height === undefined || !old ? {} : { ceiling: 'rise' in old.ceiling ? { z: old.floor.z + Math.max(height - old.ceiling.rise, 0), rise: Math.min(old.ceiling.rise, height) } : { ...old.ceiling, z: old.floor.z + height } }),
  };
  const drawn: Space = { kind: 'pieces', pieces: old ? was.map((p) => (p.id === id ? next : p)) : [next] };
  if (!model) return { seen: drawn };
  return { seen: r.seen.kind === 'fit' ? { kind: 'parts', ids: r.seen.of } : r.seen, walked: drawn };
}

// reshapeRoom, scaleRoom. The new size, and what was changed by hand and so left as it was.
const editRoom = roomTool(
  'set_room_shape',
  'Gives a room another floor outline or height, or scales a modeled one. Paint, joints and what was changed by hand stay. In a modeled room the outline is where people walk.',
  {
    room: ROOM,
    outline: { type: 'array', description: `the new corners, in its own frame as list_rooms gives them: ${BULGE}`, schema: CORNERS },
    height: { type: 'number', description: 'floor to ceiling in feet' },
    piece: { type: 'string', description: "which piece, such as 'p2', when it has several" },
    scale: { type: 'array', description: 'how much larger, [x, y, z]', schema: { ...POINT, description: 'how much larger, [x, y, z]' } },
    with_contents: { type: 'boolean', description: 'scale what is in it too, for a room only for looks' },
    replace_walked: REPLACE_WALKED,
  },
  (s, v) => {
    const tool = 'set_room_shape';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    const shape = v.outline !== undefined || v.height !== undefined;
    if (shape === (v.scale !== undefined)) refuse(tool, shape ? 'give an outline or height, or a scale, not both.' : 'say what to change: an outline, a height or a scale.');
    if (v.with_contents !== undefined && !v.scale) refuse(tool, 'with_contents goes with a scale.');
    if (v.replace_walked !== undefined && v.scale) refuse(tool, 'replace_walked goes with an outline or height: a scale takes the walkable space along.');
    const edit = v.scale ? scaleRoom(key, at3(v.scale), v.with_contents ? { contents: true } : undefined) : reshapeRoom(key, reshaped(tool, recordOf(pair.companion, key), v.piece, v.outline, v.height), walkedToo(v.replace_walked));
    return roomStep(s, tool, v.scale ? 'Scale room' : 'Reshape room', [edit], (after, before) => `${row.name} is ${sizeWords(after, rowOf(after, key))} now; it was ${sizeWords(before, rowOf(before, key))}.`);
  },
);

// ------------------------------------------------------------------ settings

/** A gravity area as the room's record has it, from Claude's words; places come in the ship and are kept in the room's frame. */
function gravityArea(tool: string, r: RoomRecord, g: Record<string, unknown>): GravityArea {
  // What a way down has no use for is refused, so nobody thinks that it counted.
  const uses: readonly string[] = g.down === 'out' || g.down === 'in' ? ['at', 'along', 'middle'] : g.down === 'curve' || g.down === 'from_curve' ? ['path', 'at', 'closed', 'middle'] : [];
  const extra = Object.keys(g).filter((k) => g[k] != null && !['down', 'pieces', ...uses].includes(k));
  if (extra.length) refuse(tool, `down '${String(g.down)}' takes ${uses.length ? listed(uses) : 'no place'}, not ${listed(extra)}.`);
  const to = inverse(r.frame);
  const at = (): Vec3 => (g.at ? applied(to, at3(g.at)) : refuse(tool, `down '${String(g.down)}' needs at, the center or a point of the line, in the ship.`));
  let down: GravityDown = FLAT;
  if (g.down === 'out' || g.down === 'in') down = g.along ? { kind: 'line', at: at(), along: turned(to, at3(g.along)), to: g.down } : { kind: 'point', at: at(), to: g.down };
  else if (g.down === 'floor') down = { kind: 'floor' };
  else if (g.down === 'curve' || g.down === 'from_curve') {
    if (!g.path) refuse(tool, `down '${g.down}' needs its path, in the room's own x and y.`);
    // The path lies flat in the room, at the height of `at` when that is given.
    const high = g.at ? applied(to, at3(g.at))[2] : 0;
    down = { kind: 'curve', frame: standing([0, 0, high], [0, 0, 1]), path: cornersOf(g.path as unknown[]), closed: g.closed === true, to: g.down === 'curve' ? 'in' : 'out' };
  }
  return { mode: g.down === 'none' ? 'none' : 'on', down, middle: (g.middle as 'nobody') ?? 'nobody', pieces: (g.pieces as string[] | undefined) ?? null };
}
/** `list` with `area` put in: over the whole room in place of all, or on its own pieces, which the others give up. */
function withArea<A extends { readonly pieces: readonly string[] | null }>(list: readonly A[], area: A): A[] {
  if (area.pieces === null) return [{ ...area, pieces: null }];
  const taken = new Set(area.pieces);
  const rest = list.map((a, i) => (i === 0 || !a.pieces?.length ? a : { ...a, pieces: a.pieces.filter((p) => !taken.has(p)) })).filter((a, i) => i === 0 || a.pieces?.length || !list[i]!.pieces?.length);
  return [...rest, area];
}
function checkPieces(tool: string, r: RoomRecord, ids: readonly string[] | undefined): void {
  const have = piecesOf(r).map((p) => p.id);
  const bad = ids?.find((id) => !have.includes(id));
  if (bad !== undefined) refuse(tool, `${r.name} has no piece ${bad}; it has ${have.length ? listed(have) : 'none'}.`);
}
/** A light area's group, which no other light in the ship has: areas that share one share their light. */
function lightGroup(c: Companion, base: string): string {
  const used = new Set(Object.values(recordsOf(c)!.rooms).flatMap((r) => r.light.map((l) => l.group.toLowerCase())));
  for (let n = 2; ; n++) if (!used.has(`${base} ${n}`.toLowerCase())) return `${base} ${n}`;
}

// setRoom (its patch), with paintLost named first. What changed, and the number of walked parts when gravity did.
const setRoom = roomTool(
  'set_room',
  "Changes a room's settings; what is left out stays.",
  {
    room: ROOM,
    name: { type: 'string', description: 'a new name' },
    walls: { type: 'object', description: "each 'plain' or 'none'; paint on one set to none is lost, and the answer says so", schema: { type: 'object', properties: { floor: WALLS, walls: WALLS, ceiling: WALLS }, additionalProperties: false } },
    light: { type: 'string', description: "'Bright', 'Dim' or 'Dark'", schema: LIGHT },
    light_pieces: { type: 'array', items: { type: 'string' }, description: 'light these pieces alone so' },
    sunlit: { type: 'boolean', description: 'lit by the sun and the light outside, which come in even through a closed hull. A new room is so only while it has a window to the outside; once you change this, the room keeps what you gave' },
    gravity: { type: 'object', description: "which way is down; at and along are in the ship, path is in the room's x and y", schema: GRAVITY },
    turn_deg: { type: 'number', description: 'the turn of down from one walked part to the next; smaller is smoother and costs the game more', schema: { type: 'number', enum: [15, 22.5, 30, 45] } },
    crew: { type: 'boolean', description: 'crew use it' },
    crawl: { type: 'boolean', description: 'a crawlspace: a low ceiling is meant' },
    store: { type: 'string', description: 'what people open here', schema: { type: 'string', enum: STORES } },
    blocks_sight: { type: 'boolean', description: 'walls that are not plain block sight' },
    corridor: { type: 'boolean', description: 'stretches when a room at its end moves' },
    own_pictures: { type: 'boolean', description: OWN_PICTURES },
    flat_color: { type: 'boolean', description: FLAT_COLOR },
    ceiling_glow: { type: 'boolean', description: "its plain ceiling glows as a new room's does, about as bright as the walls; without it a ceiling is black, since the game's room light comes from above only" },
    note: { type: 'string', description: "'-' takes it away" },
    gravity_height: { type: 'any', description: GRAVITY_HEIGHT_WORDS, schema: GRAVITY_HEIGHT },
    inner_walls: { type: 'boolean', description: INNER_WALLS },
    hull_distance: { type: 'number', description: `a room from a hull part, or one trimmed to the hull: ${HULL_DISTANCE}` },
    add_parts: { type: 'array', items: { type: 'integer' }, description: 'parts that move with it from now on' },
    drop_parts: { type: 'array', items: { type: 'integer' }, description: 'parts that no longer do' },
  },
  (s, v) => {
    const tool = 'set_room';
    const pair = pairOf(s, tool);
    const { key } = keptRoom(tool, pair, v.room);
    const r = recordOf(pair.companion, key);
    const said: string[] = [];
    const patch: { -readonly [K in keyof RoomPatch]: RoomPatch[K] } = {};
    if (v.name !== undefined) patch.name = freeName(tool, pair, v.name, key);
    if (v.walls) {
      patch.surfaces = { ...r.surfaces, ...(v.walls as Partial<RoomSurfaces>) };
      said.push(surfaceWords(patch.surfaces));
    }
    if (v.own_pictures !== undefined) {
      patch.ownPictures = v.own_pictures;
      if (v.flat_color !== true) said.push(v.own_pictures ? 'floor and ceiling with pictures of their own' : 'floor and ceiling as the walls');
    }
    if (v.flat_color !== undefined) {
      patch.flatColor = v.flat_color;
      said.push(v.flat_color ? 'one flat color with no texture' : 'no flat color');
    }
    if (v.ceiling_glow !== undefined) {
      patch.ceilingGlows = v.ceiling_glow;
      said.push(v.ceiling_glow ? 'a ceiling that glows' : 'a ceiling that does not glow');
    }
    if (v.light_pieces !== undefined && v.light === undefined && v.sunlit === undefined) refuse(tool, 'light_pieces needs the light they get.');
    if (v.light !== undefined || v.sunlit !== undefined) {
      checkPieces(tool, r, v.light_pieces as string[] | undefined);
      const first = r.light[0]!;
      const lit = { ...(v.light === undefined ? {} : { light: v.light as LightArea['light'] }), ...(v.sunlit === undefined ? {} : { sunlit: v.sunlit }) };
      patch.light = v.light_pieces === undefined ? r.light.map((l) => ({ ...l, ...lit })) : withArea(r.light, { ...first, ...lit, group: lightGroup(pair.companion, first.group), pieces: v.light_pieces as string[] });
      said.push(`light ${lightWords(v.light_pieces === undefined ? patch.light[0]! : patch.light.at(-1)!)}`);
    }
    if (v.gravity || v.turn_deg !== undefined) {
      let areas = r.gravity.length ? r.gravity : [{ mode: 'on', down: FLAT, middle: 'nobody', pieces: null } as GravityArea];
      if (v.gravity) {
        const made = gravityArea(tool, r, v.gravity);
        checkPieces(tool, r, made.pieces ?? undefined);
        // The turn from one patch to the next is the room's own: another way down keeps it.
        const was = areas.find((a) => made.pieces && a.pieces?.some((p) => made.pieces!.includes(p))) ?? areas[0]!;
        const area = was.turnDeg === undefined ? made : { ...made, turnDeg: was.turnDeg };
        areas = withArea(areas, area);
      }
      patch.gravity = v.turn_deg === undefined ? areas : areas.map((a) => ({ ...a, turnDeg: v.turn_deg! }));
      said.push(`down ${patch.gravity.map(gravityWords).join('; ')}`);
    }
    if (v.gravity_height !== undefined) {
      if (!platformOf(pair, key)) refuse(tool, `gravity_height is for a platform, and ${r.name} is none. add_platform makes one.`);
      patch.gravityHeight = gravityHeight(tool, v.gravity_height);
      said.push(`gravity height ${patch.gravityHeight === 'jump-out' ? 'Jump Out' : patch.gravityHeight === 'full' ? 'Full Height' : `${num(patch.gravityHeight)} ft`}`);
    }
    if (v.inner_walls !== undefined) {
      if (!isFilled(r) && r.seen.kind !== 'hull') refuse(tool, `inner_walls is for a room made from a hull part, and ${r.name} is none. walls sets what it has.`);
      patch.innerWalls = v.inner_walls;
      said.push(v.inner_walls ? 'walls of its own, copied from the hull' : 'no walls of its own');
    }
    if (v.hull_distance !== undefined) {
      patch.insetFt = v.hull_distance;
      said.push(`${num(v.hull_distance)} ft from the hull`);
    }
    if (v.crew !== undefined) said.push((patch.crew = v.crew) ? 'crew use it' : 'crew stay out');
    if (v.crawl !== undefined) said.push((patch.crawl = v.crawl) ? 'a crawlspace' : 'no crawlspace');
    if (v.store !== undefined) {
      // The rest of the byte says who may open it, and stays.
      patch.access = (r.access & ~15) | STORES.indexOf(v.store as (typeof STORES)[number]);
      said.push(`it opens ${v.store === 'nothing' ? 'nothing' : `the ${v.store}`}`);
    }
    if (v.blocks_sight !== undefined) said.push((patch.sight = v.blocks_sight) ? 'its walls block sight' : 'its walls let sight through where they are not plain');
    if (v.corridor !== undefined) said.push((patch.corridor = v.corridor) ? 'a corridor' : 'no corridor');
    if (v.note !== undefined) {
      patch.note = v.note.trim() === '-' ? null : { text: v.note, pictures: r.note?.pictures ?? [] };
      said.push(patch.note ? 'note kept' : 'note taken away');
    }
    if (v.add_parts || v.drop_parts) {
      const [more, less] = [(v.add_parts ?? []) as number[], (v.drop_parts ?? []) as number[]];
      const gone = [...more, ...less].find((id) => !questions.part(pair.design, id));
      if (gone !== undefined) refuse(tool, `the ship has no part ${gone}.`);
      const twice = more.find((id) => less.includes(id));
      if (twice !== undefined) refuse(tool, `part ${twice} is in add_parts and in drop_parts.`);
      patch.belongs = { add: [...new Set([...r.belongs.add.filter((id) => !less.includes(id)), ...more])], remove: [...new Set([...r.belongs.remove.filter((id) => !more.includes(id)), ...less])] };
      said.push([more.length ? `${plural(more.length, 'part')} more move${more.length === 1 ? 's' : ''} with it` : '', less.length ? `${plural(less.length, 'part')} no longer ${less.length === 1 ? 'does' : 'do'}` : ''].filter(Boolean).join(', '));
    }
    if (!Object.keys(patch).length) refuse(tool, 'say what to change.');
    return roomStep(s, tool, 'Change room', [setRoomEdit(key, patch)], (after) => `${patch.name === undefined ? r.name : `${r.name} is ${nameOf(after, key)} now`}${said.length ? `: ${said.join('; ')}` : ''}.`);
  },
);

// ------------------------------------------------------------------ moving, resizing, splitting

/** The notes of an edit that was only tried. */
const triedNotes = (pair: Pair, edit: Edit): { after: Pair; notes: readonly string[] } => {
  const { design, companion, change } = questions.applied(pair, { one: edit });
  return { after: { design, companion }, notes: change.notes ?? [] };
};

// moveRooms; planFollow before it for the words. Where they are now, what stretched, and each gap with its reason.
const moveRooms = roomTool(
  'move_rooms',
  'Moves or turns rooms as one with everything in them. Corridors stretch to follow; a joint that cannot follow stays as a gap with its reason.',
  {
    rooms: ROOMS,
    by: { type: 'array', description: 'how far, [x, y, z] in feet', schema: POINT },
    turn_deg: { type: 'number', description: 'a turn about their middle' },
    try: { type: 'boolean', description: 'say what would follow, and change nothing' },
  },
  (s, v) => {
    const tool = 'move_rooms';
    const pair = pairOf(s, tool);
    const { design, companion } = pair;
    if (!v.by && !v.turn_deg) refuse(tool, 'say how far (by) or how much they turn (turn_deg).');
    if (!v.rooms.length) refuse(tool, 'name the rooms to move.');
    const rooms = [...new Map(keptRooms(tool, pair, v.rooms as string[]).map((r) => [r.key, r])).values()];
    const frames = rooms.map((r) => recordOf(companion, r.key).frame);
    const middle = [0, 1, 2].map((k) => frames.reduce((n, f) => n + placeOf(f)[k]!, 0) / frames.length) as unknown as Vec3;
    const matrix = turnAbout(axis(frames[0]!, 2), v.turn_deg ?? 0, middle, v.by ? at3(v.by) : [0, 0, 0]);
    const plan = planFollow(design, companion, rooms.map((r) => ({ room: r.key, matrix })));
    const links = (l: readonly string[]): string => listed(l.map((k) => linkWords(companion, k)));
    const follow = [
      ...(plan.stretches.length ? [`Stretched to follow: ${listed(plan.stretches.map((x) => nameOf(pair, x.room)))}.`] : []),
      ...(plan.steps.length ? [`Built again: ${links(plan.steps)}.`] : []),
      ...(plan.lifts.length ? [`Lift stops moved: ${links(plan.lifts)}.`] : []),
    ];
    const edit = moveRoomsEdit(rooms.map((r) => r.key), matrix);
    const names = listed(rooms.map((r) => r.row.name));
    const where = (after: Pair): string[] => rooms.map(({ key, row }) => `${row.name} at ${point(middleOf(after, rowOf(after, key)) ?? placeOf(recordOf(after.companion, key).frame))}`);
    if (v.try) {
      const { after, notes } = triedNotes(pair, edit);
      const out = rooms.filter(({ key }) => roomPlaced(after.design, after.companion, key).outsideHull.length > 0).map((r) => r.row.name);
      return {
        text: fitted([
          `Only tried, nothing was changed. It would put ${listed(where(after))}.`,
          ...follow.map((l) => l.replace('Stretched to', 'Would stretch to').replace('Built again', 'Would be built again').replace('Lift stops moved', 'Lift stops that would move')),
          ...plan.gaps.map((g) => `Would come apart: ${linkWords(companion, g.link)}: ${GAP_WORDS[g.why]}.${g.offers.length ? ` Then ${listed(g.offers.map((o) => (o === 'lift' ? 'add_lift' : `add_steps ${o === 'slope' ? 'ramp' : o}`)))} can join it.` : ''}`),
          ...(plan.closes.length ? [`Would join again: ${links(plan.closes)}.`] : []),
          ...(out.length ? [`Would reach out of the hull: ${listed(out)}.`] : []),
          ...notes,
        ], ''),
      };
    }
    return roomStep(s, tool, rooms.length === 1 ? 'Move room' : 'Move rooms', [edit], (after) => [`Moved ${names}: ${listed(where(after))}.`, ...follow]);
  },
);

// resizeRoom.
const resizeRoom = roomTool(
  'resize_room',
  'Moves one side of a room with what stands by it. Nothing is scaled.',
  {
    room: ROOM,
    side: { type: 'string', required: true, description: "'floor', 'ceiling', 'front' (its +y), 'back', 'left', 'right' (its +x), or a side's key from list_rooms, such as 'p1.2'" },
    by: { type: 'number', required: true, description: 'feet outward; under 0, inward' },
    replace_walked: REPLACE_WALKED,
  },
  (s, v) => {
    const tool = 'resize_room';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    let side = v.side.trim().toLowerCase();
    if (Object.hasOwn(SIDES, side)) {
      const way = SIDES[side as keyof typeof SIDES];
      const all = piecesOf(recordOf(pair.companion, key)).flatMap(sidesOf);
      const hits = all.filter((x) => x.out[0] * way[0] + x.out[1] * way[1] > 0.95);
      if (hits.length !== 1) refuse(tool, hits.length ? `${row.name} has ${hits.length} sides at the ${side}: name one of ${listed(hits.map((x) => x.key))}.` : `${row.name} has no straight side at the ${side}; its sides are ${all.length ? listed(all.map((x) => x.key), 16) : 'a model or a path, not drawn'}.`);
      side = hits[0]!.key;
    }
    return roomStep(s, tool, 'Resize room', [resizeRoomEdit(key, side, v.by, walkedToo(v.replace_walked))], (after) => `The ${/^p\d/.test(side) && v.side !== side ? `${v.side} (${side})` : side} of ${row.name} moved ${num(Math.abs(v.by))} ft ${v.by < 0 ? 'in' : 'out'}. It is ${sizeWords(after, rowOf(after, key))} now.`);
  },
);

// splitRoom. The two names.
const splitRoom = roomTool(
  'split_room',
  'Splits a room in two along a line across its floor. Each half keeps what is in it.',
  { room: ROOM, line: { type: 'array', required: true, description: "two points or more [x, y] in the room's own frame, as list_rooms gives its corners", schema: { ...CORNERS, items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } } }, name: { type: 'string', description: "the new half's name" } },
  (s, v) => {
    const tool = 'split_room';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    const name = v.name === undefined ? undefined : freeName(tool, pair, v.name);
    const split = splitRoomEdit(key, v.line as Vec2[]);
    // The new half gets its name in the same step, so its key is looked up on a trial first.
    const half = name === undefined ? undefined : madeIn('rooms', pair.companion, triedNotes(pair, split).after.companion)[0];
    return roomStep(s, tool, 'Split room', half === undefined ? [split] : [split, setRoomEdit(half, { name: name! })], (after, before) => {
      const keys = [key, ...madeIn('rooms', before.companion, after.companion)].filter((k) => recordsOf(after.companion)!.rooms[k]);
      return `Split ${row.name}: ${listed(keys.map((k) => `${nameOf(after, k)}, ${sizeWords(after, rowOf(after, k))}`))}.`;
    });
  },
);

// mergeRooms.
const mergeRooms = roomTool('merge_rooms', 'Makes several rooms one.', { rooms: ROOMS, name: { type: 'string', description: "its name; the first one's when left out" } }, (s, v) => {
  const tool = 'merge_rooms';
  const pair = pairOf(s, tool);
  const rooms = keptRooms(tool, pair, v.rooms as string[]);
  if (new Set(rooms.map((r) => r.key)).size < 2) refuse(tool, 'name two rooms or more.');
  const first = rooms[0]!.key;
  // The name of one of them is free once they are one.
  const mine = rooms.find((r) => r.row.name.toLowerCase() === v.name?.trim().toLowerCase());
  const name = v.name === undefined ? undefined : mine ? v.name.trim() : freeName(tool, pair, v.name);
  return roomStep(s, tool, 'Merge rooms', [mergeRoomsEdit(rooms.map((r) => r.key), name)], (after) => `${listed(rooms.map((r) => r.row.name))} are one room now: ${nameOf(after, first)}, ${sizeWords(after, rowOf(after, first))}.`);
});

// removeRoom. What went with it, and the joints that are gaps now. A room made outside Drydock is deleted only as the user says.
const deleteRoom = roomTool(
  'delete_room',
  'Deletes a room with the parts Drydock keeps for it; its platforms go with it. What stands in it stays unless contents is true.',
  { room: ROOM, contents: { type: 'boolean', description: 'delete what stands in it too' }, parts: { type: 'boolean', description: "for a room made outside Drydock, the user's choice: true deletes its own parts too, false only stops keeping track" } },
  (s, v) => {
    const tool = 'delete_room';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    // Made outside Drydock: the space people walk in, or a look-only room's Room part, is the user's, so that the room
    // would be listed again. A surface or a doorway of the user's in a room of Drydock's own is no such case.
    const main: OwnedJob = row.kind === 'look-only' ? 'light' : 'walked';
    const theirs = recordOf(pair.companion, key).parts.some((p) => p.job === main && p.whose === 'user' && p.part !== null);
    if (theirs && v.parts === undefined) refuse(tool, `${row.name} was made outside Drydock. Ask the user which they want: parts: true deletes its parts too; parts: false only stops keeping track of it, and it is listed again.`);
    const opts = { ...(v.contents ? { contents: true } : {}), ...(v.parts ? { parts: true } : {}) };
    const rows = roomsOf(pair.design, pair.companion);
    // Its platforms, and those that stand on them.
    const platformsOf = (host: string): RoomRow[] => rows.filter((r) => r.within === host).flatMap((r) => [r, ...(r.key === null ? [] : platformsOf(r.key))]);
    return roomStep(s, tool, 'Delete room', [removeRoom(key, Object.keys(opts).length ? opts : undefined)], (after) => {
      const gone = platformsOf(key).filter((r) => r.key !== null && !Object.hasOwn(recordsOf(after.companion)?.rooms ?? {}, r.key)).map((r) => r.name);
      const along = gone.length ? ` ${gone.length === 1 ? 'Its platform' : 'Its platforms'} ${listed(gone)} went with it.` : '';
      return (theirs && !v.parts ? `Drydock no longer keeps track of ${row.name}. Its own parts stay, and it is listed again.` : `Deleted ${row.name}.`) + along;
    });
  },
);

// adoptRoom.
const adoptRoom = roomTool(
  'take_over_room',
  'Has Drydock keep track of rooms made outside it, so that the room tools can change them. Their parts stay as they are. Ask the user first.',
  { rooms: { ...ROOMS, required: false }, all: { type: 'boolean', description: 'every found room' }, name: { type: 'string', description: "one room's name from now on" }, split: { type: 'boolean', description: 'a room for each of its walked parts' }, corridor: { type: 'boolean', description: 'it is a corridor' } },
  (s, v) => {
    const tool = 'take_over_room';
    const pair = pairOf(s, tool);
    const every = roomsOf(pair.design, pair.companion);
    if ((v.rooms !== undefined) === (v.all === true)) refuse(tool, 'name the rooms, or give all: true, one of the two.');
    if (v.all && v.corridor) refuse(tool, 'corridor is for rooms given by name: with all, every one would be a corridor.');
    const rows = v.rooms ? [...new Set((v.rooms as string[]).map((n) => roomNamed(tool, pair.design, pair.companion, n).row))] : every.filter((r) => r.key === null);
    const mine = rows.filter((r) => r.key !== null);
    if (mine.length) refuse(tool, `Drydock keeps track of ${listed(mine.map((r) => r.name))} already.`);
    if (!rows.length) refuse(tool, 'Drydock keeps track of every room already.');
    if (v.name !== undefined && (rows.length > 1 || v.split)) refuse(tool, 'one name goes with one room.');
    const name = v.name === undefined ? undefined : rows[0]!.name.toLowerCase() === v.name.trim().toLowerCase() ? v.name.trim() : freeName(tool, pair, v.name);
    const opts = { ...(name === undefined ? {} : { name }), ...(v.split ? { split: true } : {}), ...(v.corridor ? { corridor: true } : {}) };
    return roomStep(s, tool, rows.length === 1 && !v.split ? 'Track room' : 'Track rooms', rows.map((r) => adoptRoomEdit(r.parts, opts)), (after, before) => {
      const names = madeIn('rooms', before.companion, after.companion).map((k) => nameOf(after, k));
return names.length === 1
        ? `Drydock keeps track of ${names[0]!} now. Its parts are the user's, so none is made again.`
        : `Drydock keeps track of ${names.length} more rooms now: ${listed(names)}. Their parts are the user's, so none is made again.`;
    });
  },
);

// letDrydockKeep, refitWalked, setRoomEdge, keepAboard, keepInside, layBarrierFloor: the remedies the interior's problems name.
const mendRoom = roomTool(
  'fix_room',
  'Does the one thing that mends a problem of a room; list_rooms with the room says which.',
  {
    room: ROOM,
    how: {
      type: 'string', required: true, description: 'keep_again: part goes back to Drydock, which makes it again; refit: its walkable space is made again; fit_room: the room takes the shape of its own walkable space; hold_edge, open_edge: people are held at edge, or it is open on purpose; keep_aboard: an unseen shell keeps people on the ship; cut_out: it is cut out of other, the room round it; thicken: a barrier in the slab between it and other',
      schema: { type: 'string', enum: ['keep_again', 'refit', 'fit_room', 'hold_edge', 'open_edge', 'keep_aboard', 'cut_out', 'thicken'] },
    },
    part: { type: 'string', description: 'for keep_again, as list_rooms names it' },
    replace_theirs: { type: 'boolean', description: 'the user agreed to lose a part made outside Drydock' },
    edge: { type: 'string', description: "such as 'p1.3'" },
    other: { type: 'string', description: "the other room's name" },
  },
  (s, v) => {
    const tool = 'fix_room';
    const pair = pairOf(s, tool);
    const { key, row } = keptRoom(tool, pair, v.room);
    const other = (): { ref: string | number; name: string } => {
      if (v.other === undefined) return refuse(tool, `${v.how} needs the other room, in other.`);
      if (v.how === 'cut_out') {
        const o = keptRoom(tool, pair, v.other);
        return { ref: o.key, name: o.row.name };
      }
      const o = roomNamed(tool, pair.design, pair.companion, v.other);
      return { ref: o.ref, name: o.row.name };
    };
    const edge = (open: boolean): Promise<ToolResult> => {
      const name = v.edge ?? refuse(tool, `${v.how} needs the edge's key, in edge.`);
      const edges = roomEdges(pair.design, pair.companion, key);
      const at = edgeNamed(edges, name) ?? noEdge(tool, row.name, edges, name);
      return roomStep(s, tool, 'Change an edge', [setRoomEdge(key, at, open)], (after) => {
        if (open) return `${name} of ${row.name} is open on purpose.`;
        const bare = roomEdges(after.design, after.companion, key).some((e) => e.key === at && e.holds === 'no');
        return bare ? `Drydock is to hold ${name} of ${row.name}, but people still fall off somewhere along it.` : `People are held at ${name} of ${row.name}.`;
      });
    };
    const step = (label: string, edit: Edit, said: string): Promise<ToolResult> => roomStep(s, tool, label, [edit], () => said);
    /** A part made outside Drydock is the user's: made again only with their yes. */
    const agreed = (theirs: readonly string[]): void => {
      if (theirs.length && v.replace_theirs !== true) {
        refuse(tool, `${listed(theirs)} of ${row.name} ${theirs.length === 1 ? 'was' : 'were'} made outside Drydock, and ${v.how} would put Drydock's own in ${theirs.length === 1 ? 'its' : 'their'} place. Ask the user; with a yes, give replace_theirs: true. fit_room keeps what they made, and takes the room's shape from it.`);
      }
    };
    const theirWalked = (): string[] => ownedStates(pair.design, pair.companion, key).filter((o) => o.job === 'walked' && o.state === 'not-made-here').map((o) => `"walked ${o.key}"`);
    switch (v.how) {
      case 'keep_again': {
        const c = pair.companion;
        const links = Object.entries(recordsOf(c)!.links).filter(([, l]) => l.ends.some((e) => 'room' in e && e.room === key)).map(([k]) => k);
        const all = [key, ...links].flatMap((owner) => ownedStates(pair.design, c, owner).filter((o) => o.state !== 'follows').map((o) => ({ owner, ...o, called: `${owner === key ? '' : `${owner} `}${o.job} ${o.key}` })));
        if (!all.length) refuse(tool, `Drydock keeps every part of ${row.name} already.`);
        const want = v.part?.trim().replace(/^"|"$/g, '').toLowerCase();
        const hits = want === undefined ? all : all.filter((o) => o.called.toLowerCase() === want || o.key.toLowerCase() === want);
        const hit = hits.length === 1 ? hits[0]! : refuse(tool, `${want === undefined ? 'say which part' : hits.length ? 'more than one part is called that' : `there is no such part`}: ${listed((hits.length ? hits : all).map((o) => `"${o.called}"`))}.`);
        // The walked space is made as one, so with any of it the user's, all of it comes back.
        const theirs = hit.job === 'walked' && hit.owner === key ? theirWalked() : hit.state === 'not-made-here' ? [`"${hit.called}"`] : [];
        agreed(theirs);
        return step('Reset part', letDrydockKeep(hit.owner, hit.job, hit.key), theirs.length ? `Drydock made "${hit.called}" of ${row.name} in place of the user's part, and keeps it now.` : `Drydock keeps "${hit.called}" of ${row.name} again, and made it anew.`);
      }
      case 'refit': {
        const theirs = theirWalked();
        agreed(theirs);
        return step('Refit walkable space to room', refitWalked(key), `The walkable space of ${row.name} is made from the room again${theirs.length ? ", in place of the user's part" : ''}.`);
      }
      case 'fit_room': return step('Fit room to walkable space', fitRoomToWalked(key), `The outline of ${row.name} is read from its walkable space again.`);
      case 'hold_edge': return edge(false);
      case 'open_edge': return edge(true);
      case 'keep_aboard': return step('Add outer barrier', keepAboard(key), `An unseen shell keeps people in ${row.name} aboard.`);
      case 'cut_out': {
        const o = other();
        return step('Cut out room', keepInside(key, o.ref), `${row.name} is cut out of ${o.name}, and stays so as either moves.`);
      }
      default: {
        const o = other();
        const [lower, upper] = under(pair, row, roomNamed(tool, pair.design, pair.companion, v.other!).row) ? [key, o.ref] : [o.ref, key];
        return step('Add floor barrier', layBarrierFloor(lower, upper), `A barrier is in the slab between ${row.name} and ${o.name}.`);
      }
    }
  },
);
/** Whether a room stands under another, by the ups of their floors' places in the ship. */
function under(pair: Pair, a: RoomRow, b: RoomRow): boolean {
  const [p, q] = [asKept(pair, a), asKept(pair, b)].map((x) => recordOf(x.companion, x.key).frame) as [Mat4, Mat4];
  const [d, up] = [sub(placeOf(q), placeOf(p)), axis(p, 2)];
  return d[0] * up[0] + d[1] * up[1] + d[2] * up[2] > 0;
}

// ------------------------------------------------------------------ fitting

const POOR: Readonly<Record<FitTrouble, string>> = {
  'little-floor': 'there is little floor people can stand on', 'split-floors': 'its floors are in pieces that don\'t meet', 'rough-floor': 'the floor is rough', leaky: 'the model is open in places', 'no-floor': 'no floor was found that people can stand on', edge: 'the floor ends where nothing holds people',
};
/** Whether a fitted floor is far enough off the model's for people to notice: from about half a meter, the step the fit itself takes. */
const isOff = (f: FitResult): boolean => f.floorErrorFt >= 1.6;
/** What makes a fit poor. A rough floor is named only where people notice it; less than that is told by the figure alone. */
const poorOf = (f: FitResult): FitTrouble[] => f.poor.filter((p) => p !== 'rough-floor' || isOff(f));
const fitWords = (f: FitResult, frame: Mat4): string[] => [
  `The floor people walk on is ${f.floorErrorFt > 0.5 ? `up to ${num(f.floorErrorFt)} ft off the ground${f.floorErrorAt ? ` at ${point(applied(frame, f.floorErrorAt))}` : ''}` : `at most ${num(f.floorErrorFt)} ft off the model's`}, and ${Math.round(f.keptShare * 100)}% of the floor they could stand on is kept, in ${plural(f.shells.reduce((n, x) => n + x.faces.length, 0), 'face')}.`,
  ...(f.mended ? [`${plural(f.mended, 'open place')} of the model ${f.mended === 1 ? 'was' : 'were'} taken as closed.`] : []),
  ...(poorOf(f).length ? [`It fits poorly: ${listed(poorOf(f).map((p) => POOR[p]))}. Drawing the walkable space is better: set_room_shape with an outline and a height.`] : []),
];

/** What is said of a fit that was put in. `had`: the room had a walkable space before, which undo brings back. */
export const fitDone = (name: string, f: FitResult, frame: Mat4, had: boolean): string[] => {
  const back = had ? '; undo brings the old one back' : '';
  return [isOff(f) ? `${name} isn't done: its walkable space doesn't follow the floor. The new one is in place${back}.` : `The walkable space of ${name} is fitted and in place${back}.`, ...fitWords(f, frame)];
};

// fitWalked, then reshapeRoom with { seen: { kind: 'fit' } }. How far off it is, how many faces, and what makes it poor.
const fitWalkedSpace = roomTool(
  'fit_walked_space',
  'Fits the space people walk in to a modeled room, which can take seconds, and says how well it fits. Close a room of parts with its roof first: an open one takes minutes.',
  { room: ROOM, headroom: { type: 'number', description: 'the least height people need, in feet' }, slope_deg: { type: 'number', description: 'the steepest floor people walk on' }, try: { type: 'boolean', description: 'only the figures: change nothing' } },
  (s, v) => {
    const tool = 'fit_walked_space';
    const live = pairOf(s, tool);
    const row = v.try ? roomNamed(tool, live.design, live.companion, v.room).row : keptRoom(tool, live, v.room).row;
    const pair = asKept(live, row);
    const r = recordOf(pair.companion, pair.key);
    const of = r.seen.kind === 'parts' ? r.seen.ids : r.seen.kind === 'fit' ? r.seen.of : refuse(tool, r.seen.kind === 'hull' ? `${r.name} is the hull's own inside: draw where people walk with set_room_shape.` : `${r.name} is drawn, not modeled, so its walkable space follows its walls.`);
    const options = { ...FIT_DEFAULTS, ...(r.seen.kind === 'fit' ? r.seen.options : {}), ...(v.headroom === undefined ? {} : { headroomFt: v.headroom }), ...(v.slope_deg === undefined ? {} : { maxSlopeDeg: v.slope_deg }) };
    const fit = fitWalked(pair.design, of, { frame: r.frame, options });
    if (v.try) return { text: fitted([`Only tried on ${r.name}, nothing was changed.`, ...fitWords(fit, r.frame)], '') };
    if (!fit.shells.length) refuse(tool, `${fitWords(fit, r.frame).at(-1)!}`);
    const had = ownedStates(pair.design, pair.companion, pair.key).some((o) => o.job === 'walked');
    return roomStep(s, tool, 'Fit walkable space', [reshapeRoom(pair.key, { seen: { kind: 'fit', of, options, pieces: fit.pieces }, walked: 'seen' })], () => fitDone(r.name, fit, r.frame, had));
  },
);

const WHY: Readonly<Record<BayWhy, string>> = {
  'pivot-not-in-room': "the ship's pivot doesn't come to rest in the room", 'no-floor': 'there is no floor under its pivot', 'starts-inside-hull': 'the way in starts inside the hull', 'door-shut-on-line': 'a door on the way in stays shut', 'line-blocked': 'something blocks the way in', 'height-not-known': "the vehicle's height isn't known, so neither where its pivot rests nor the ceiling is judged",
};
function bayLines(room: string, craft: string, f: BayFit, hasWay: boolean): string[] {
  const { game: g, hull: h } = f;
  const takes = g.joins && g.rests;
  const at = f.rest && point(placeOf(f.rest));
  return [
    `${craft} in ${room}:`,
    ...(f.tried > 1 && at ? [takes && h.clear ? `Its place: pivot at ${at}, of ${f.tried} places tried on the floor the nearest to the opening that does.` : `None of ${f.tried} places on the floor does. The one that comes nearest to it, pivot at ${at}:`] : []),
    ...(f.way && f.way.length > 2 ? [`Its pivot's way in: ${f.way.map(point).join(', then ')}.`] : []),
    `The game's rule: ${takes ? 'it goes in and rests' : 'it does not work'}${g.why.length ? `${takes ? ', but' : ', since'} ${listed(g.why.map((w) => WHY[w]))}` : ''}. ${g.moors === true ? 'It moors.' : g.moors === false ? "It doesn't moor." : "Without a gravity module aboard it moors only in an atmosphere."} The game follows the ship's pivot alone and never tests its size.`,
    `Drydock's rule, the whole hull with 1 ft to spare: ${h.clear ? 'clear' : 'not clear'}. The tightest place has ${num(h.tightestFt)} ft${h.at ? ` at ${point(h.at)}` : ''}${h.alongFt === null ? '' : `, ${num(h.alongFt)} ft along the way in`}.${h.hits.length ? ` It meets ${plural(h.hits.length, 'part')}.` : h.clear ? '' : " That is the room's own wall, floor or ceiling."}`,
    ...(hasWay ? [] : ['The room has no door or opening for it.']),
    ...(f.launchers.some((l) => !l.clear) ? [`${plural(f.launchers.filter((l) => !l.clear).length, 'launcher')} here ${f.launchers.filter((l) => !l.clear).length === 1 ? 'has' : 'have'} no clear line out.`] : []),
    'Nothing was changed.',
  ];
}

// bayFit with the file read through s.files, which asks for access. Both rules with their reasons, the tightest place, and that the game checks only the pivot.
const tryShipInRoom = roomTool(
  'try_ship_in_room',
  "Says whether a ship, a box or a vehicle fits a room, at rest and on its way in, by the game's rule and by Drydock's stricter one. It tries places all over the floor where the middle doesn't do, or lies over the opening, and gives the one that works, or why none does. Changes nothing.",
  {
    room: ROOM,
    file: { type: 'string', description: 'a design file' },
    size: { type: 'array', description: 'or a box', schema: SIZE },
    vehicle: { type: 'string', description: 'or a kind of vehicle', schema: { type: 'string', enum: ['ground', 'water', 'space', 'rocket'] } },
    gear: { type: 'string', description: "the file's landing gear; 'down' when left out", schema: { type: 'string', enum: ['down', 'up'] } },
  },
  async (s, v) => {
    const tool = 'try_ship_in_room';
    if ([v.file, v.size, v.vehicle].filter((x) => x !== undefined).length !== 1) refuse(tool, 'give one of file, size and vehicle.');
    if (v.gear !== undefined && v.file === undefined) refuse(tool, 'gear goes with a file.');
    // The name first: a wrong one is said before a file is read.
    const first = pairOf(s, tool);
    roomNamed(tool, first.design, first.companion, v.room);
    let craft: BayCraft;
    let called: string;
    if (v.file !== undefined) {
      const design = loadDesign(await s.files.read(v.file));
      craft = { design, gear: v.gear === 'up' ? 'retracted' : 'extended' };
      called = `${design.name || (await s.readPath(v.file))}, gear ${v.gear ?? 'down'},`;
    } else if (v.size) {
      craft = { box: at3(v.size) };
      called = `A box of ${(v.size as number[]).map(num).join(' by ')} ft`;
    } else {
      craft = { vehicle: v.vehicle as 'ground' };
      called = `A ${v.vehicle} vehicle, by the size of its parking spot's drawing until real sizes are known,`;
    }
    const live = pairOf(s, tool);
    const { row } = roomNamed(tool, live.design, live.companion, v.room);
    const pair = asKept(live, row);
    const hasWay = Object.values(recordsOf(pair.companion)?.links ?? {}).some((l) => ['entrance', 'door', 'opening'].includes(l.kind) && l.ends.some((e) => 'room' in e && e.room === pair.key));
    return { text: fitted(bayLines(row.name, called, bayFit(pair.design, pair.companion, pair.key, craft), hasWay), '') };
  },
);

const setPartRoomTool = roomTool(
  'set_part_room',
  "Moves eligible parts into another room (updating their lighting group and belongs membership) or clears them to exterior with room: null. Refuses Hull, RoomVoid, and Room lighting markers.",
  {
    ids: { type: 'array', description: 'part ids to reassign', schema: { type: 'array', items: { type: 'integer', minimum: 0 } } },
    room: {
      type: 'any',
      description: 'target room name, key, or part id; omit or pass null to clear to exterior',
      schema: { anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0 }, { type: 'null' }] },
    },
  },
  async (s, v) => {
    const tool = 'set_part_room';
    const pair = pairOf(s, tool);
    const ids = v.ids as number[];
    if (!Array.isArray(ids) || !ids.length) refuse(tool, 'give at least one part id.');
    const target = v.room === null || v.room === undefined
      ? null
      : typeof v.room === 'number'
        ? (roomsOf(pair.design, pair.companion).find((r) => r.parts.includes(v.room as number)) ?? roomNamed(tool, pair.design, pair.companion, String(v.room)).row)
        : roomNamed(tool, pair.design, pair.companion, v.room as string).row;
    const ref = target === null ? null : (target.key ?? target.parts[0]!);
    const label = target === null ? 'Remove from room' : `Move to ${target.name}`;
    return roomStep(s, tool, label, [setPartRoomEdit(ids, ref)], () =>
      target === null
        ? `Moved ${plural(ids.length, 'part')} out of its room.`
        : `Moved ${plural(ids.length, 'part')} to ${target.name}.`,
    );
  },
);

const regenerateInnerWallsTool = roomTool(
  'regenerate_inner_walls',
  "Copies a room's inner wall mesh from its linked or enclosing closed Hull part. Keeps drawn rooms' shape intact and resets inner-wall ownership to Auto.",
  {
    room: ROOM,
    hull: { type: 'number', description: 'optional source closed Hull part id for rooms not backed by a Hull Interior' },
  },
  async (s, v) => {
    const tool = 'regenerate_inner_walls';
    const pair = pairOf(s, tool);
    const { row } = roomNamed(tool, pair.design, pair.companion, v.room);
    const ref = row.key ?? row.parts[0]!;
    const opts = typeof v.hull === 'number' ? { hull: v.hull } : undefined;
    return roomStep(s, tool, 'Regenerate inner walls', [regenerateInnerWallsEdit(ref, opts)], () => `Regenerated inner walls for ${row.name}.`);
  },
);

export const roomTools: readonly ToolDef[] = Object.freeze([listRooms, proposeRoomTool, addRoom, addRoomFromHull, addPlatform, setRoomEdges, editRoom, setRoom, setPartRoomTool, regenerateInnerWallsTool, moveRooms, resizeRoom, splitRoom, mergeRooms, deleteRoom, adoptRoom, mendRoom, fitWalkedSpace, tryShipInRoom]);
