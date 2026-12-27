// SPDX-License-Identifier: MIT
// The interior tools: why a crew route works or fails (explain_route), the saved probes (list_probes), the station sets and the crew spots,
// and the edits to the companion file (station-set overrides, saved probes), each one undo step.
// Every answer comes from the core api; this file only reads the input and chooses the words. The station-set rule is
// "Station sets".
import {
  applyDimFixes, bakeRoomLight, clearBakedLight, crewSpots, deleteProbe, dimFixes, dropStaleEntries, FLIGHT_STATE, probeEndPlace, removeDimFix, routeInShip, saveProbe, setStationSet,
  stationSets, type BakeOn, type Companion, type Design, type DesignState, type DimFix, type ProbeEnd, type StaleEntry, type UvSelection, type Vec3,
} from '@drydock-soh/core/api';
import { questions } from '../questions';
import { wholeSelections } from './faces';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { companionTool } from './companion-tool';
import { floorPlace } from './room-shapes';
import { asKept, calledOf, fitted, keptRoom, listed, pairOf, refuse, ROOM, roomNamed, roomsOf, roomStep, roomTool } from './room-tool';

// ------------------------------------------------------------------ small helpers

const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;
const num = (x: number): string => {
  const r = Math.round(x * 100) / 100;
  return String(r === 0 ? 0 : r);
};
const point = (p: readonly number[]): string => `(${p.map(num).join(', ')})`;
const ids = (list: readonly number[]): string => (list.length ? list.join(', ') : 'none');

/** The stale entries, a line each, as the core words them. */
const staleLines = (stale: readonly StaleEntry[]): string[] =>
  stale.length
    ? [`${plural(stale.length, "companion entry can't", "companion entries can't")} be applied to the design as it is now; they stay in the file until delete_broken_records:`, ...stale.map((x) => `- ${x.text}`)]
    : [];

const END_SCHEMA: JsonSchema = {
  type: 'object',
  properties: {
    part: { type: 'integer', description: "a part id: the route starts or ends at that part's crew spot (list_crew_spots lists them)" },
    at: { type: 'array', items: { type: 'number' }, description: 'a point [x, y, z] in feet' },
  },
  additionalProperties: false,
};

const STATE_SCHEMA: JsonSchema = {
  type: 'object',
  properties: {
    doors: { type: 'string', enum: ['closed', 'open', 'stored'], description: "the doors: 'open' (as in flight), 'closed', or 'stored' (each door's own saved state)" },
    gear: { type: 'string', enum: ['retracted', 'extended', 'stored'], description: "the landing gear: 'retracted' (as in flight), 'extended' (landed), or 'stored'" },
    canUnlockDoors: { type: 'boolean', description: 'whether the crew can unlock locked doors; true when left out' },
    doorIs: { type: 'object', additionalProperties: { type: 'string', enum: ['open', 'closed', 'locked'] }, description: "single doors by part id, such as { '12': 'locked' }" },
    liftAt: { type: 'object', additionalProperties: { type: 'string' }, description: "the stop a lift stands at, by the lift's part id" },
  },
  additionalProperties: false,
};
const STATE_FIELD = {
  type: 'object',
  description: "the doors and landing gear: { doors, gear, canUnlockDoors }; each left out is as in flight (doors open, gear retracted, doors unlockable)",
  schema: STATE_SCHEMA,
} as const;

/** The state given, over the flight state; the core checks it. */
const stateOf = (given: Record<string, unknown> | undefined): DesignState =>
  (given === undefined ? FLIGHT_STATE : { ...FLIGHT_STATE, ...given }) as DesignState;

/** A route end as the tool takes it: { part } or { at }, exactly one. */
function endOf(tool: string, field: string, v: Record<string, unknown>): ProbeEnd {
  const keys = Object.keys(v);
  if (keys.length !== 1 || (keys[0] !== 'part' && keys[0] !== 'at')) {
    throw new ToolRefused(`${tool}: ${field} must be { part: id } or { at: [x, y, z] }, one of the two`);
  }
  if (keys[0] === 'part') {
    if (!Number.isInteger(v.part)) throw new ToolRefused(`${tool}: ${field}.part must be a part id (a whole number)`);
    return { part: v.part as number };
  }
  const at = v.at;
  if (!Array.isArray(at) || at.length !== 3 || !at.every((x) => typeof x === 'number' && Number.isFinite(x))) {
    throw new ToolRefused(`${tool}: ${field}.at must be a point [x, y, z] of three numbers`);
  }
  return { at: [at[0], at[1], at[2]] as Vec3 };
}

/** Where a route end is, as the core's probeEndPlace says; refused, with the reason, when it has no place. */
function placeOf(tool: string, d: Design, end: ProbeEnd): Vec3 {
  const at = probeEndPlace(d, end);
  if (at) return at as Vec3;
  const part = (end as { part: number }).part; // an `at` end always has a place
  if (!questions.part(d, part)) throw new ToolRefused(`${tool}: the design has no part ${part}; list_parts shows the ids`);
  throw new ToolRefused(`${tool}: part ${part} has no crew spot (stations, consoles, turrets, berths and posts have one); give a point as { at: [x, y, z] } instead`);
}

const endText = (end: ProbeEnd, at: Vec3): string => ('part' in end ? `part ${end.part} ${point(at)}` : point(at));

const stateText = (s: DesignState): string => {
  const apart = [...Object.entries(s.doorIs ?? {}).map(([id, is]) => `door ${id} ${is}`), ...Object.entries(s.liftAt ?? {}).map(([id, at]) => `lift ${id} at ${at}`)];
  return `doors ${s.doors}, gear ${s.gear}${s.canUnlockDoors ? '' : ', doors not unlockable'}${apart.length ? `, ${apart.join(', ')}` : ''}`;
};

// ------------------------------------------------------------------ explain_route

const ROUTE_END: JsonSchema = { ...END_SCHEMA, properties: { ...END_SCHEMA.properties, room: { type: 'string', description: "a room's name: the middle of its floor" } } };
const ROUTE_FIELDS = {
  from: { type: 'object', description: 'where the walk starts, one of part, at and room; needed with to unless probe is given', schema: ROUTE_END },
  to: { type: 'object', description: 'where it ends, given the same way', schema: ROUTE_END },
  state: STATE_FIELD,
  probe: { type: 'string', description: 'a saved probe by name, in place of the rest' },
  all: { type: 'boolean', description: 'every leg, however long the answer' },
} as const;

const LEG_WORDS: Readonly<Record<string, string>> = {
  direct: 'straight to the target',
  'to-network': 'to the walk-path network',
  walk: 'along walk path',
  ladder: 'up or down ladder path',
  lift: 'by lift',
  'around-hull': 'round the hull',
  'from-network': 'off the network to the target',
};

const explainRouteTool: ToolDef = {
  name: 'check_crew_route',
  description:
    'Walks the crew route between two places as the game does, on foot and with the lifts crew ride: which of the two the game takes, each leg, and where and why it breaks. ' +
    'Doors open and gear up unless state says otherwise.',
  inputSchema: objectSchema(ROUTE_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { from, to, state, probe, all } = readInput('check_crew_route', ROUTE_FIELDS, input);
    const doc = s.requireDoc('check_crew_route');
    const d = doc.design;
    let a: ProbeEnd;
    let b: ProbeEnd;
    let st: DesignState;
    if (probe !== undefined) {
      if (from !== undefined || to !== undefined || state !== undefined) {
        throw new ToolRefused('check_crew_route: give a saved probe by name, or from and to, not both');
      }
      const saved = doc.companion.probes.find((p) => p.name === probe);
      if (!saved) {
        const names = doc.companion.probes.map((p) => `"${p.name}"`);
        throw new ToolRefused(`check_crew_route: there is no saved probe "${probe}"${names.length ? `; the saved probes are ${names.join(', ')}` : ' (none are saved; save_route keeps one)'}`);
      }
      a = saved.from;
      b = saved.to;
      st = saved.state;
    } else {
      if (from === undefined || to === undefined) throw new ToolRefused('check_crew_route: give from and to, or the name of a saved probe (list_routes shows them)');
      a = routeEnd(doc.design, doc.companion as unknown as Companion, 'from', from);
      b = routeEnd(doc.design, doc.companion as unknown as Companion, 'to', to);
      st = stateOf(state);
    }
    const pa = placeOf('check_crew_route', d, a);
    const pb = placeOf('check_crew_route', d, b);
    const r = routeInShip(d, doc.companion as unknown as Companion, pa, pb, st);
    // The way the game takes is the one told leg by leg; with none, where the way with lifts breaks, which goes further than the one on foot.
    const e = r.withLifts && (r.gameTakes === 'lift' || (r.gameTakes === null && r.withLifts.failure)) ? r.withLifts : r.walk;
    const length = e.legs.reduce((n, l) => n + l.lengthFt, 0);
    const named = (end: Record<string, unknown> | undefined, at: Vec3, was: ProbeEnd): string => (end?.room === undefined ? endText(was, at) : `${String(end.room)} ${point(at)}`);
    const by = r.gameTakes === 'lift' ? `by ${listed(r.lifts.map((l) => l.name))}` : 'on foot';
    const lines = [
      `Route from ${named(from, pa, a)} to ${named(to, pb, b)}, ${stateText(st)}: ${r.gameTakes !== null && e.ok ? `the crew can get there ${by}, ${plural(e.legs.length, 'leg')}, ${num(length)} ft.` : "the crew can't get there."}`,
    ];
    if (e.failure) lines.push(e.failure.text);
    lines.push(...r.notes);
    if (r.playersOnly !== null && !r.notes.some((n) => n.includes(r.playersOnly!))) lines.push(`${r.playersOnly} would close the break, but it is for players only.`);
    if (e.legs.length) lines.push(e.ok ? 'Legs:' : 'Legs walked before the game gave up:');
    for (const l of e.legs) {
      const climb = Math.abs(l.climbFt) >= 0.01 ? `, ${l.climbFt > 0 ? 'up' : 'down'} ${num(Math.abs(l.climbFt))} ft` : '';
      lines.push(`- ${LEG_WORDS[l.kind] ?? l.kind}${l.partId === null ? '' : ` ${l.partId}`}: ${point(l.from)} to ${point(l.to)}, ${num(l.lengthFt)} ft${climb}`);
    }
    return { text: all ? lines.join('\n') : fitted(lines, 'all: true gives every leg') };
  },
};
/** An end of explain_route: a probe's, or a room by name, which is a place on its floor. */
function routeEnd(d: Design, companion: Companion, field: string, v: Record<string, unknown>): ProbeEnd {
  if (!Object.hasOwn(v, 'room')) return endOf('check_crew_route', field, v);
  if (Object.keys(v).length !== 1 || typeof v.room !== 'string') throw new ToolRefused(`check_crew_route: ${field} must be one of { part }, { at } and { room: name }`);
  const { row } = roomNamed('check_crew_route', d, companion, v.room);
  const at = floorPlace({ design: d, companion }, row);
  if (!at) throw new ToolRefused(`check_crew_route: nobody can walk in ${row.name}, so no route starts or ends there`);
  return { at };
}

// ------------------------------------------------------------------ station_sets, crew_spots

/** How many sets or spots one answer lists. */
const PAGE = 20;
const OFFSET = { type: 'integer', description: `how many to skip; an answer lists ${PAGE}` } as const;
/** The rows of `all` from `offset` on that one answer lists, and what to say of the rest. */
function pageOf<T>(tool: string, all: readonly T[], offset: number): { readonly rows: readonly T[]; readonly said: string } {
  if (offset < 0 || (offset > 0 && offset >= all.length)) throw new ToolRefused(`${tool}: offset is from 0 to ${Math.max(all.length - 1, 0)} here`);
  const end = Math.min(offset + PAGE, all.length);
  return { rows: all.slice(offset, end), said: all.length <= PAGE ? '' : `, ${offset + 1} to ${end}${end < all.length ? ` (offset ${end} gives the next)` : ''}` };
}

const SETS_FIELDS = { station: { type: 'integer', description: 'only this station or console' }, offset: OFFSET } as const;

const stationSetsTool: ToolDef = {
  name: 'list_station_sets',
  description:
    "Lists each station's and console's set: the parts that make one terminal with it (desk, seat, screens nearby in its room), by id, with the companion's adds and removes. Moving a set means transform_parts on its members. set_station_set changes one.",
  inputSchema: objectSchema(SETS_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { station, offset = 0 } = readInput('list_station_sets', SETS_FIELDS, input);
    const doc = s.requireDoc('list_station_sets');
    const r = stationSets(doc.design, doc.companion);
    const sets = station === undefined ? r.sets : r.sets.filter((x) => x.station === station);
    if (station !== undefined && !sets.length) throw new ToolRefused(`list_station_sets: part ${station} is no station or console`);
    const page = pageOf('list_station_sets', sets, offset);
    const lines = [sets.length ? `${plural(sets.length, 'station set')}${page.said}:` : 'The design has no stations or consoles.'];
    for (const x of page.rows) {
      const changed = [x.added.length ? `added ${ids(x.added)}` : '', x.removed.length ? `taken out ${ids(x.removed)}` : ''].filter(Boolean).join(', ');
      lines.push(`- station ${x.station}: members ${ids(x.members)}${changed ? ` (companion: ${changed})` : ''}`);
    }
    if (station === undefined && !offset) lines.push(...staleLines(r.stale));
    return { text: lines.join('\n') };
  },
};

const SPOTS_FIELDS = { part: { type: 'integer', description: "only this part's crew spots" }, offset: OFFSET } as const;

const crewSpotsTool: ToolDef = {
  name: 'list_crew_spots',
  description:
    "Where each part's crew are and the way they face, as the game places them: a station's operator, a console's user, a turret's gunner, a berth's sleeper, a post's occupant, a medic station's patient. A seated body's place is its hips, a standing one's its feet. Every part's, or one part's.",
  inputSchema: objectSchema(SPOTS_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { part, offset = 0 } = readInput('list_crew_spots', SPOTS_FIELDS, input);
    const d = s.requireDoc('list_crew_spots').design;
    if (part !== undefined && !questions.part(d, part)) throw new ToolRefused(`list_crew_spots: the design has no part ${part}; list_parts shows the ids`);
    const spots = crewSpots(d, part);
    if (!spots.length) return { text: part === undefined ? 'The design has no crew spots.' : `Part ${part} has no crew spot.` };
    const page = pageOf('list_crew_spots', spots, offset);
    const lines = [`${plural(spots.length, 'crew spot')}${page.said}:`];
    for (const x of page.rows) {
      lines.push(`- part ${x.partId} ${x.kind}: at ${point(x.at)}, facing ${point(x.facing)}${x.posture ? `, ${x.posture}` : ''}${x.facesScreen ? ', facing its screen' : ''}`);
    }
    return { text: lines.join('\n') };
  },
};

// ------------------------------------------------------------------ the companion edits

/** Exactly one of `a` (given) and `remove: true`. */
function oneOf(tool: string, given: boolean, remove: unknown, what: string): boolean {
  if (given === (remove === true)) throw new ToolRefused(`${tool}: give ${what}, or remove: true, one of the two`);
  return given;
}

const ID_LIST = { type: 'integer' } as const;
const setStationSetTool = companionTool(
  'set_station_set',
  "Changes which parts make one terminal with a station or console: the part ids to add to its set and to take out, replacing any change made before; remove: true goes back to the set Drydock works out.",
  {
    station: { type: 'integer', required: true, description: 'the station or console' },
    add: { type: 'array', items: ID_LIST, description: 'part ids to add to the set' },
    take_out: { type: 'array', items: ID_LIST, description: 'part ids to take out of the set' },
    remove: { type: 'boolean', description: 'true to drop the change and go back to the derived set' },
  },
  (v) => {
    const given = v.add !== undefined || v.take_out !== undefined;
    if (!oneOf('set_station_set', given, v.remove, 'add or take_out')) return setStationSet(v.station as number, null);
    return setStationSet(v.station as number, { add: (v.add ?? []) as number[], remove: (v.take_out ?? []) as number[] });
  },
);

const saveProbeTool = companionTool(
  'save_route',
  'Keeps a route probe by name, to walk again later with check_crew_route: its two ends and the state of doors and gear. A probe of the same name is replaced.',
  {
    name: { type: 'string', required: true, description: "the probe's name" },
    from: { type: 'object', required: true, description: 'where the walk starts: { part: id } or { at: [x, y, z] }', schema: END_SCHEMA },
    to: { type: 'object', required: true, description: 'where the walk ends: { part: id } or { at: [x, y, z] }', schema: END_SCHEMA },
    state: STATE_FIELD,
  },
  (v) =>
    saveProbe({
      name: v.name as string,
      from: endOf('save_route', 'from', v.from as Record<string, unknown>),
      to: endOf('save_route', 'to', v.to as Record<string, unknown>),
      state: stateOf(v.state as Record<string, unknown> | undefined),
    }),
);

const deleteProbeTool = companionTool(
  'delete_route',
  'Removes a saved probe by its name.',
  { name: { type: 'string', required: true, description: "the probe's name" } },
  (v) => deleteProbe(v.name as string),
);

const dropStaleTool = companionTool(
  'delete_broken_records',
  "Removes the companion entries that can't be applied to the design as it is now, and nothing else: station-set changes that list_station_sets reports (a part the design no longer holds, a change that can't be made), and saved probes that start or end at a part the design no longer holds.",
  {},
  () => dropStaleEntries(),
);

const listProbesTool: ToolDef = {
  name: 'list_routes',
  description: 'Lists the route probes saved with the design (save_route keeps them): the name of each, its two ends and the state of doors and gear. check_crew_route walks one by name.',
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('list_routes', {}, input);
    const probes = s.requireDoc('list_routes').companion.probes;
    if (!probes.length) return { text: 'There are no saved probes. save_route keeps one.' };
    const end = (e: ProbeEnd): string => ('part' in e ? `part ${e.part}` : point(e.at));
    return {
      text: [
        `${plural(probes.length, 'saved probe')}:`,
        ...probes.map((p) => `- "${p.name}": from ${end(p.from)} to ${end(p.to)}, ${stateText(p.state)}`),
      ].join('\n'),
    };
  },
};

// ------------------------------------------------------------------ bake_room_light, clear_baked_light, dim_room_fixes

const BAKE_ON_FIELDS = {
  rooms: { type: 'array', items: { type: 'string' }, description: "the rooms' names; rooms or parts" },
  parts: { type: 'array', items: { type: 'integer' }, description: "in place of rooms: ids of parts that a room's light falls on (Room and Mesh parts)" },
} as const;

/** What a bake or a clear is about, and how the answer calls it. */
function bakeOn(s: Session, tool: string, rooms: unknown, parts: unknown): { readonly on: BakeOn; readonly called: string } {
  const [names, ids] = [(rooms ?? []) as string[], (parts ?? []) as number[]];
  if (!names.length === !ids.length) refuse(tool, 'give rooms or parts, one of the two.');
  if (ids.length) return { on: ids.map((part) => ({ part })), called: `${ids.length === 1 ? 'part' : 'parts'} ${listed(ids.map(String))}` };
  const { design, companion } = pairOf(s, tool);
  const found = names.map((n) => roomNamed(tool, design, companion, n));
  return { on: found.map((r) => r.ref), called: listed(found.map((r) => calledOf(r.row, roomsOf(design, companion)))) };
}

const bakeRoomLightTool = roomTool(
  'bake_room_light',
  "Bakes the light of shining faces (lamps, panels) into the glow of a room's corners, in place of the last bake there. The game gives a room one even light, so this is how light gets a place. Paint and textures stay; clear_baked_light takes it off. It hardly shows unless the room is Dim.",
  {
    ...BAKE_ON_FIELDS,
    lights: {
      type: 'array',
      description: "the faces that shine, by number, each whole; the rooms' self-illuminated faces (0.5 or more) when left out",
      schema: { type: 'array', items: { type: 'object', properties: { part: { type: 'integer' }, faces: { type: 'array', items: { type: 'integer' } } }, required: ['part'], additionalProperties: false } },
    },
    strength: { type: 'number', description: '0 to 10; 1 when left out' },
    bounce: { type: 'boolean', description: 'some light off the floor for faces that look down; on when left out' },
    turned: { type: 'boolean', description: "where a room's down isn't the ship's, the light it would have upright; on when left out" },
    dim: { type: 'boolean', description: 'also set the rooms to Dim (clearing gives their light back); off when left out; rooms only' },
  },
  (s, v) => {
    const { on, called } = bakeOn(s, 'bake_room_light', v.rooms, v.parts);
    const given = { lights: v.lights === undefined ? undefined : wholeSelections(s.requireDoc('bake_room_light').design, v.lights as UvSelection[]), strength: v.strength, bounce: v.bounce, turned: v.turned, dim: v.dim };
    const opts = Object.fromEntries(Object.entries(given).filter(([, x]) => x !== undefined));
    return roomStep(s, 'bake_room_light', 'Bake room light', [bakeRoomLight(on, opts)], () => `Baked the light of ${called}.`);
  },
);

const clearBakedLightTool = roomTool(
  'clear_baked_light',
  'Takes baked room light off rooms or parts. Glow painted since stays, and a room the bake set to Dim gets its light back.',
  { ...BAKE_ON_FIELDS },
  (s, v) => {
    const { on, called } = bakeOn(s, 'clear_baked_light', v.rooms, v.parts);
    return roomStep(s, 'clear_baked_light', 'Clear baked light', [clearBakedLight(on)], () => `Took the baked light off ${called}.`);
  },
);

/** A fix on a line: its key, what it does, and what it adds to the ship. */
const fixLine = ({ key, made, note, cost }: DimFix): string =>
  `- "${key}"${made ? ' (made)' : ''}: ${note} ${made ? 'Costs' : 'Would add'} ${plural(cost.parts, 'part')}, ${plural(cost.faces, 'face')}, ${plural(cost.bytes, 'byte')}.`;

const KEYS = { type: 'array', items: { type: 'string' } } as const;

const dimRoomFixesTool = roomTool(
  'fix_dim_room',
  'What keeps a Dim room readable: windows that glow on the inside and seats in bright light. With the room alone, lists these fixes and what each costs, and changes nothing. make and remove take their keys, one undo step.',
  { room: ROOM, make: { ...KEYS, description: 'keys of fixes to make' }, remove: { ...KEYS, description: 'keys of fixes to take away' } },
  (s, v) => {
    const tool = 'fix_dim_room';
    const [make, remove] = [(v.make ?? []) as string[], (v.remove ?? []) as string[]];
    const { design, companion } = pairOf(s, tool);
    if (make.length || remove.length) {
      const { key, row } = keptRoom(tool, { design, companion }, v.room);
      const edits = [...remove.map((k) => removeDimFix(key, k)), ...(make.length ? [applyDimFixes(key, make)] : [])];
      return roomStep(s, tool, 'Dim room fixes', edits, () => [`${row.name}:`, make.length ? `made ${listed(make)}.` : '', remove.length ? `took away ${listed(remove)}.` : ''].filter(Boolean).join(' '));
    }
    const { row } = roomNamed(tool, design, companion, v.room);
    const trial = asKept({ design, companion }, row);
    const fixes = dimFixes(trial.design, trial.companion, trial.key);
    if (!fixes.length) return { text: `${row.name} has no fix to offer: it isn't Dim, or it has no window and no seat.` };
    return { text: fitted([`${row.name}, ${plural(fixes.length, 'fix', 'fixes')}:`, ...fixes.map(fixLine)], 'make some, then ask again') };
  },
);

/** The interior tools. */
export const interiorTools: readonly ToolDef[] = Object.freeze([
  explainRouteTool,
  listProbesTool,
  stationSetsTool,
  crewSpotsTool,
  setStationSetTool,
  saveProbeTool,
  deleteProbeTool,
  dropStaleTool,
  bakeRoomLightTool,
  clearBakedLightTool,
  dimRoomFixesTool,
]);

