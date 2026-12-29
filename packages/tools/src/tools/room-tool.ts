// SPDX-License-Identifier: MIT
// What the room tools share: how a room and a joint are named, how a step is made and told, and the length every
// answer keeps. Claude names rooms as the user does, by name; part numbers are given only when asked for.
import {
  adoptRoom, checkDelta, interiorProblems, roomList, unanswered,
  type Companion, type Design, type Edit, type GapReason, type Problem, type RoomLink, type RoomRef, type RoomRow, type RoomsEntry, type Vec3,
} from '@drydock-soh/core/api';
import { questions, type Pair } from '../questions';
import type { Session } from '../session';
import { newParts, objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { scriptName } from '../names';

/** What Claude reads of the choice, in every tool that makes a room or changes one. */
export const OWN_PICTURES = "plain floor and ceiling show default pictures of their own (left out: true), up to two of the 15 slots, given back when a texture needs them; false: what the walls show";
export const FLAT_COLOR = 'plain walls, floor and ceiling show one flat color and no texture, and take no slot; own_pictures then means nothing';
/** For the tools that give a room another shape. The user's own setting for this is for their hand alone, so Claude says it in the call. */
export const REPLACE_WALKED = { type: 'boolean', description: 'the user agreed to lose a walkable space made outside Drydock: it is made again to fit. Left out, it stays as it is' } as const;
/** The same for a platform. The core refuses one where the space would come out in another shape (rust/src/interior/make.rs check_their_walk). */
export const CUT_WALKED = { type: 'boolean', description: 'for a platform: the user agreed that a walkable space of the room made outside Drydock, or changed by hand, is made again in the same shape, with the platform cut out of it. Without it a platform there is refused' } as const;
export const walkedToo = (yes: boolean | undefined): { walkedToo: true } | undefined => (yes === true ? { walkedToo: true } : undefined);

/** An answer holds at most this many characters, on a ship of 400 rooms too, unless `all` or a longer list is asked for. */
export const ANSWER_LIMIT = 1500;

type Fields = Parameters<typeof objectSchema>[0];
type Values<F extends Fields> = ReturnType<typeof readInput<F>>;

// ------------------------------------------------------------------ reading the input

const quoted = (l: readonly unknown[]): string => l.map((x) => (typeof x === 'string' ? `'${x}'` : String(x))).join(', ').replace(/, ([^,]*)$/, ' or $1');
const shownValue = (v: unknown): string => {
  const t = JSON.stringify(v) ?? 'nothing';
  return t.length > 60 ? `${t.slice(0, 57)}...` : t;
};

/** Refuses a value that isn't what its schema says, naming the field: readInput looks at a field's own type alone. */
function checkValue(tool: string, field: string, schema: JsonSchema, v: unknown): void {
  const refuse = (want: string): never => {
    throw new ToolRefused(`${tool}: ${field} must be ${want}, not ${shownValue(v)}. Nothing was changed.`);
  };
  if (schema.enum && !schema.enum.includes(v)) refuse(quoted(schema.enum));
  switch (schema.type) {
    case 'array': {
      if (!Array.isArray(v)) return refuse('a list');
      const [least, most] = [schema.minItems as number | undefined, schema.maxItems as number | undefined];
      if ((least !== undefined && v.length < least) || (most !== undefined && v.length > most)) refuse(least === most ? `a list of ${least}` : `a list of ${least ?? 0}${most === undefined ? ' or more' : ` to ${most}`}`);
      if (schema.items) v.forEach((x, i) => checkValue(tool, `${field}[${i}]`, schema.items!, x));
      return;
    }
    case 'object': {
      if (v === null || typeof v !== 'object' || Array.isArray(v)) return refuse('an object');
      const known = schema.properties ?? {};
      for (const [k, x] of Object.entries(v)) {
        if (!Object.hasOwn(known, k)) {
          if (schema.additionalProperties === false) throw new ToolRefused(`${tool}: ${field} has no ${k}; it takes ${Object.keys(known).join(', ')}. Nothing was changed.`);
          if (typeof schema.additionalProperties === 'object') checkValue(tool, `${field}.${k}`, schema.additionalProperties, x);
        } else if (x !== null && x !== undefined) checkValue(tool, `${field}.${k}`, known[k]!, x);
      }
      for (const k of schema.required ?? []) if ((v as Record<string, unknown>)[k] == null) throw new ToolRefused(`${tool}: ${field} needs its ${k}. Nothing was changed.`);
      return;
    }
    case 'number': return typeof v === 'number' && Number.isFinite(v) ? undefined : refuse('a number');
    case 'integer': return Number.isInteger(v) ? undefined : refuse('a whole number');
    case 'string': return typeof v === 'string' && v.trim() !== '' ? undefined : refuse('text');
    case 'boolean': return typeof v === 'boolean' ? undefined : refuse('true or false');
  }
}

/** A tool with its input read (readInput, then each field against its whole schema) and a design open; `run` answers. */
export function roomTool<F extends Fields>(name: string, description: string, fields: F, run: (s: Session, v: Values<F>) => ToolResult | Promise<ToolResult>): ToolDef {
  const inputSchema = objectSchema(fields);
  return {
    name,
    description,
    inputSchema,
    async handler(s, input) {
      const v = readInput(name, fields, input);
      for (const [k, x] of Object.entries(v)) checkValue(name, k, inputSchema.properties![k]!, x);
      s.requireDoc(name);
      try {
        return await run(s, v);
      } catch (e) {
        throw refusalOf(name, e);
      }
    },
  };
}

/** What a core refusal calls an edit, as the tool that makes it. */
const TOOL_OF: Readonly<Record<string, string>> = Object.freeze({
  adoptRoom: 'take_over_room', reshapeRoom: 'set_room_shape', scaleRoom: 'set_room_shape', setRoom: 'set_room', splitRoom: 'split_room', mergeRooms: 'merge_rooms', resizeRoom: 'resize_room', moveRooms: 'move_rooms', makeRoom: 'add_room', removeRoom: 'delete_room', setRoomEdge: 'set_room_edges', setFiringPoint: 'set_firing_point',
  letDrydockKeep: 'fix_room', refitWalked: 'fix_room', fitRoomToWalked: 'fix_room', keepAboard: 'fix_room', keepInside: 'fix_room', layBarrierFloor: 'fix_room',
  editCorridor: 'add_corridor', addCorridor: 'add_corridor', findAnotherWay: 'rejoin_rooms', closeGap: 'rejoin_rooms', addRoomLink: 'join_rooms', setRoomLink: 'set_room_joint', removeRoomLink: 'delete_room_joint', unmarkEntrance: 'delete_room_joint',
  addLiftLink: 'add_lift', setLiftLink: 'set_lift', addSteps: 'add_steps', markEntrance: 'add_entrance', addEntrance: 'add_entrance', addUse: 'add_station_or_berth', attachUse: 'attach_to_object', berthHere: 'add_station_or_berth', setSolid: 'set_collision', layCrewPaths: 'generate_walk_paths', keepCrewPaths: 'generate_walk_paths',
  bakeRoomLight: 'bake_room_light', clearBakedLight: 'clear_baked_light', applyDimFixes: 'fix_dim_room', removeDimFix: 'fix_dim_room',
  arrayContents: 'arrange_in_room', mirrorContents: 'arrange_in_room', alignContents: 'arrange_in_room', spaceContents: 'arrange_in_room', saveRoom: 'save_room_to_library', placeRoom: 'place_saved_room',
  pullRoom: 'pull_room_wall', roomToBody: 'convert_room_to_shape', duplicateRooms: 'duplicate_rooms', unlinkRooms: 'duplicate_rooms', arrayRooms: 'array_rooms',
  setPartRoom: 'set_part_room', syncRoomGroups: 'set_room', regenerateInnerWalls: 'regenerate_inner_walls', detachRoomPart: 'set_room',
});
const OPS = new RegExp(`\\b(${Object.keys(TOOL_OF).join('|')})\\b`, 'g');
/** Which edits each tool sends, for apply_edits and a script, which name the edits. */
export const SENDS: string = [...new Set(Object.values(TOOL_OF))].map((tool) => `${tool}: ${Object.keys(TOOL_OF).filter((op) => TOOL_OF[op] === tool).map(scriptName).join(', ')}`).join('; ');
/** The app's buttons in the core's notes, as the tools that do the same (interior/{links,cuts}.rs, build/prop_update.rs). */
const BUTTONS: readonly (readonly [string, string])[] = [
  ['Let Drydock keep this again hands them back', 'fix_room keep_again hands them back'],
  ['Join tries it again', 'rejoin_rooms tries it again'],
  ['Use Relocate to choose the file it came from', 'relocate_library points it at the file it came from'],
  ['Make Local turns them', 'make_prop_local turns them'],
  // Platforms in a room whose walkable space is somebody's own, and one on the room's floor (interior/make.rs check_their_walk, check_over_floor).
  ['Choose Rebuild walkable space in Preferences, under Rooms, and Drydock makes', 'Ask the user, then give replace_walked (walkedToo in apply_edits and run_script), and Drydock makes'],
  ['Use Fit Room to Walkable Space on', "Use fix_room with how: 'fit_room' on"],
  ['Use Refit to Room on the card of', "Use fix_room with how: 'refit' on"],
  ['it makes that space again as the room is', "it makes that space again as the room is, and what was changed is lost. how: 'fit_room' gives the room the shape of the space instead"],
  ['pull a wall in near its foot, as a Raised Floor', "pull a wall in near its foot by pull_room_wall with as: 'raised'"],
];
/** A note or a refusal of the core's as Claude can follow it. */
export const claudeWords = (note: string): string => BUTTONS.reduce((t, [button, tool]) => t.replaceAll(button, tool), note);
/** A sentence of the core's with the edits it names as the tools that make them. */
const toolWords = (text: string): string => claudeWords(text).replace(OPS, (op) => TOOL_OF[op]!);

/** Why the core refuses something, in words for Claude: without the edit's place in the list, which the caller never wrote. */
export const refusedWords = (e: unknown): string => toolWords((e instanceof Error ? e.message : String(e)).replace(/^(edit \d+ \(\w+\): )+/, ''));
/** The core's refusal as this tool's. */
function refusalOf(tool: string, e: unknown): ToolRefused {
  if (e instanceof ToolRefused) return e;
  const said = refusedWords(e);
  const text = said.startsWith(`${tool}:`) ? said : `${tool}: ${said}`;
  return new ToolRefused(/Nothing was changed\.?$/.test(text) ? text : `${text.replace(/\.$/, '')}. Nothing was changed.`);
}
export function refuse(tool: string, why: string): never {
  throw new ToolRefused(`${tool}: ${why} Nothing was changed.`);
}

// ------------------------------------------------------------------ words

export const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;
export const num = (x: number): string => {
  const r = Math.round(x * 10) / 10;
  return String(r === 0 ? 0 : r);
};
export const point = (p: readonly number[]): string => `(${p.map(num).join(', ')})`;
/** "a, b and c"; past `most`, how many more. */
export function listed(l: readonly string[], most = 8): string {
  if (l.length > most) return `${l.slice(0, most).join(', ')} and ${l.length - most} more`;
  return l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} and ${l.at(-1)}`;
}
/** Every reason a joint is apart, as the core words it after "aren't joined there:". */
export const GAP_WORDS: Readonly<Record<GapReason, string>> = Object.freeze({
  'far-end-gone': 'the room at the other end is gone',
  'not-a-corridor': 'neither room is a corridor, so nothing stretched to follow',
  edited: 'a part there was changed by hand, and Drydock leaves it as it is',
  'no-wall': 'a room has no wall under the opening',
  height: 'the floors are at different heights',
  'too-short': 'there is too little wall or corridor left there',
  'turns-back': 'the way would turn back on itself',
  'too-narrow': 'it would be too narrow for people',
  'through-room': 'another room is in the way',
  'through-hull': 'the hull is in the way',
});

// ------------------------------------------------------------------ names

export const pairOf = (s: Session, tool: string): Pair => {
  const doc = s.requireDoc(tool);
  return { design: doc.design as unknown as Design, companion: doc.companion as unknown as Companion };
};
export const recordsOf = (c: Companion): RoomsEntry | undefined => c.rooms as RoomsEntry | undefined;

/** One answer kept for the newest state of a ship: several names in one call ask for the same list. */
function kept<T>(of: (d: Design, c: Companion) => T): (d: Design, c: Companion) => T {
  const found = new WeakMap<Companion, { readonly d: WeakRef<Design>; readonly was: T }>();
  return (d, c) => {
    const hit = found.get(c);
    if (hit?.d.deref() === d) return hit.was;
    const was = of(d, c);
    found.set(c, { d: new WeakRef(d), was });
    return was;
  };
}
export const roomsOf: (d: Design, c: Companion) => readonly RoomRow[] = kept(roomList);
export const problemsOf: (d: Design, c: Companion) => readonly Problem[] = kept(interiorProblems);

const lowestPart = (row: RoomRow): number => row.parts.reduce((a, b) => Math.min(a, b), Infinity);
/** The room as every edit and question takes it. A found one goes by its lowest part, which is right before it is taken over and after. */
export const refOf = (row: RoomRow): RoomRef => row.key ?? lowestPart(row);
/** What to call a row so that it is found again: its name, or a part of it when another room has that name too. */
export function calledOf(row: RoomRow, rows: readonly RoomRow[]): string {
  const same = rows.filter((r) => r.name.toLowerCase() === row.name.toLowerCase()).length > 1;
  return same && row.parts.length ? `${row.name} (#${lowestPart(row)})` : row.name;
}

/** How many letters to change, add or drop to get from `a` to `b`. */
function apart(a: string, b: string): number {
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next.push(Math.min(row[j]! + 1, next[j - 1]! + 1, row[j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1)));
    row = next;
  }
  return row[b.length]!;
}
/** The names nearest to one that isn't there, nearest first. */
function nearest(name: string, names: readonly string[]): string[] {
  const n = name.toLowerCase();
  const far = (x: string): number => (x.includes(n) || n.includes(x) ? 0 : apart(n, x));
  return [...new Set(names)].map((x) => ({ x, far: far(x.toLowerCase()) })).filter((q) => q.far <= Math.max(2, n.length / 3)).sort((a, b) => a.far - b.far).slice(0, 5).map((q) => q.x);
}
function noneCalled(tool: string, what: string, name: string, names: readonly string[], list: string): never {
  const near = nearest(name, names);
  const all = names.length <= 8 ? (names.length ? ` There ${names.length === 1 ? 'is' : 'are'} ${listed(names)}.` : ` The ship has no ${what}s yet.`) : ` ${list} has them all.`;
  return refuse(tool, `there is no ${what} "${name}".${near.length && names.length > 8 ? ` Did you mean ${near.join(', ')}?` : ''}${all}`);
}
const same = (a: string, b: string): boolean => a.trim().toLowerCase() === b.trim().toLowerCase();

/**
 * The room called `name`, ignoring case, or with that key; "#81" is the room part 81 is of. Refused for `tool` when there
 * is none, with the nearest names, and when two rooms share the name, with a part of each to tell them by.
 */
export function roomNamed(tool: string, d: Design, c: Companion, name: string): { readonly ref: RoomRef; readonly row: RoomRow } {
  const rows = roomsOf(d, c);
  const give = (row: RoomRow): { ref: RoomRef; row: RoomRow } => ({ ref: refOf(row), row });
  const part = /^(?:.*\()?#(\d+)\)?$/.exec(name.trim());
  if (part) {
    const id = Number(part[1]);
    const records = recordsOf(c)?.rooms ?? {};
    const has = (key: string): boolean => {
      const r = records[key]!;
      return r.parts.some((p) => p.part === id) || r.belongs.add.includes(id) || (r.seen.kind === 'parts' && r.seen.ids.includes(id)) || (r.seen.kind === 'fit' && r.seen.of.includes(id));
    };
    const row = rows.find((r) => r.parts.includes(id)) ?? rows.find((r) => r.key !== null && has(r.key));
    return row ? give(row) : refuse(tool, `part ${id} is no part of a room.`);
  }
  const hits = rows.filter((r) => same(r.name, name));
  if (hits.length === 1) return give(hits[0]!);
  if (hits.length > 1) return refuse(tool, `${hits.length} rooms are called "${name}". Name the one you mean by a part of it: ${listed(hits.filter((r) => r.parts.length).map((r) => `"#${lowestPart(r)}"${r.key === null ? ' (found)' : ''}`))}.`);
  const byKey = rows.find((r) => r.key === name);
  return byKey ? give(byKey) : noneCalled(tool, 'room', name, rows.map((r) => r.name), 'list_rooms');
}

/** A room Drydock keeps track of, with its key. */
export interface KeptRoom {
  readonly key: string;
  readonly row: RoomRow;
}
/**
 * The rooms called `names`, for a change to them. A room found in the ship is the user's to give: refused, all of them at
 * once, with what to ask and the call that takes them over.
 */
export function keptRooms(tool: string, { design, companion }: Pair, names: readonly string[]): readonly KeptRoom[] {
  const rows = names.map((n) => roomNamed(tool, design, companion, n).row);
  const found = [...new Set(rows.filter((r) => r.key === null))];
  if (found.length) {
    const called = found.map((r) => calledOf(r, roomsOf(design, companion)));
    const one = found.length === 1;
    refuse(tool, `${listed(called)} ${one ? 'was' : 'were'} made outside Drydock, and Drydock doesn't keep track of ${one ? 'it' : 'them'} yet. Ask the user whether it may: ${one ? 'its' : 'their'} parts stay as they are. With a yes, call take_over_room, then this again.`);
  }
  return rows.map((row) => ({ key: row.key!, row }));
}
export const keptRoom = (tool: string, pair: Pair, name: string): KeptRoom => keptRooms(tool, pair, [name])[0]!;

/** A room to ask about: a found one as it would be once it was taken over, on a trial nobody sees. */
export function asKept(pair: Pair, row: RoomRow): Pair & { readonly key: string } {
  if (row.key !== null) return { ...pair, key: row.key };
  const { design, companion } = questions.applied(pair, { one: adoptRoom(row.parts) });
  const key = roomsOf(design, companion).find((r) => r.key !== null && r.parts.includes(lowestPart(row)))!.key!;
  return { design, companion, key };
}

/** Refuses a name another room has, ignoring case. `but`: the key of the room that is to have it. */
export function freeName(tool: string, { design, companion }: Pair, name: string, but: string | null = null): string {
  const t = name.trim();
  const other = roomsOf(design, companion).find((r) => same(r.name, t) && (but === null || r.key !== but));
  if (other) refuse(tool, `there is a room called "${other.name}" already. Give this one another name.`);
  return t;
}

const OUTSIDE = 'outside';
const roomName = (c: Companion, key: string): string => recordsOf(c)?.rooms[key]?.name ?? 'a room that is gone';
/** What each end of a joint is on, by name. */
export const endsOf = (c: Companion, l: RoomLink): string[] => l.ends.map((e) => ('room' in e ? roomName(c, e.room) : OUTSIDE));
export const KIND_WORDS: Readonly<Record<RoomLink['kind'], string>> = Object.freeze({ door: 'door', opening: 'opening', window: 'window', lift: 'lift', ladder: 'ladder', stairs: 'stairs', slope: 'ramp', entrance: 'entrance' });
/** A joint in a few words: "link-4, a door to Hall", from the room `from`, or between all it joins. */
export function linkWords(c: Companion, key: string, from?: string): string {
  const l = recordsOf(c)!.links[key]! as RoomLink;
  const far = l.ends.filter((e) => !('room' in e) || e.room !== from).map((e) => ('room' in e ? roomName(c, e.room) : OUTSIDE));
  const kind = `${l.planned ? 'marked ' : ''}${KIND_WORDS[l.kind]}`;
  const why = l.gap ? `, apart: ${GAP_WORDS[l.gap.why]}` : '';
  return `${key}: ${kind}${far.length ? ` ${from === undefined ? 'between' : 'to'} ${listed(far)}` : ''}${why}`;
}

/** The joint `list_rooms` with `room` gives as "link-4", or the only one between two rooms given as "Galley - Hall". */
export function linkNamed(tool: string, d: Design, c: Companion, name: string): string {
  const links = recordsOf(c)?.links ?? {};
  const t = name.trim();
  if (Object.hasOwn(links, t)) return t;
  const parts = t.split(' - ');
  // A room's name may hold the dash itself, so every way to take the text apart is tried.
  const pairs = parts.slice(1).map((_, i) => [parts.slice(0, i + 1).join(' - '), parts.slice(i + 1).join(' - ')] as const);
  const hits = Object.keys(links).filter((k) => {
    const ends = endsOf(c, links[k]! as RoomLink);
    return pairs.some(([a, b]) => ends.some((x, i) => same(x, a) && ends.some((y, j) => i !== j && same(y, b))));
  });
  if (hits.length === 1) return hits[0]!;
  if (hits.length > 1) return refuse(tool, `${hits.length} joints are between those two: ${listed(hits.map((k) => linkWords(c, k)))}. Name one by its key.`);
  return refuse(tool, `there is no joint "${t}". list_rooms with a room gives that room's joints by key, such as "link-4".`);
}

// ------------------------------------------------------------------ answers

/** `lines` within ANSWER_LIMIT: what doesn't fit is counted in a last line that says how to ask for it. A line given as a function is made only when there is room for it. */
export function fitted(lines: readonly (string | (() => string))[], more: string): string {
  const out: string[] = [];
  const last = (n: number): string => `${n} more${more ? `: ${more}` : ''}.`;
  const reserve = last(9999).length + 1;
  let used = 0;
  for (const [i, l] of lines.entries()) {
    let text = typeof l === 'string' ? l : l();
    // One line alone may not take it all.
    if (text.length > 600) text = `${text.slice(0, 597)}...`;
    const left = lines.length - i - 1;
    if (used + text.length + 1 > ANSWER_LIMIT - (left ? reserve : 0)) return [...out, last(left + 1)].join('\n');
    out.push(text);
    used += text.length + 1;
  }
  return out.join('\n');
}

/** Problems by title, those of one kind past the second only counted. */
export function problemLines(list: readonly Problem[], mark: string): string[] {
  const of = new Map<string, Problem[]>();
  for (const p of list) of.set(p.id, [...(of.get(p.id) ?? []), p]);
  return [...of.values()].flatMap((l) => [...l.slice(0, 2).map((p) => `${mark} ${p.title}`), ...(l.length > 2 ? [`${mark} ${l.length - 2} more like it`] : [])]);
}

/** What a step brought besides its own words. */
export interface StepExtra {
  /** Lines after the head, before the notes. */
  readonly lines?: readonly string[];
  /** Problems of the interior the step added and cleared. */
  readonly added?: readonly Problem[];
  readonly cleared?: readonly Problem[];
}
/** A step's answer: what was made or changed by name, then the new parts' ids in runs, the edit's notes and the problems it added or cleared. */
export function stepAnswer(r: ToolResult, head: string, x: StepExtra = {}): ToolResult {
  const { warnings = [], ...rest } = r;
  const added = [...(r.delta?.added ?? []), ...(x.added ?? [])];
  const cleared = [...(r.delta?.resolved ?? []), ...(x.cleared ?? [])];
  // What the session says of a check that didn't finish, or that has the user's own changes in it.
  const session = r.text.split('\n').filter((l) => l.startsWith("The check didn't finish") || l.startsWith('The user changed the design'));
  const lines = [
    head,
    ...(x.lines ?? []),
    ...[newParts(r.added)].filter(Boolean),
    ...warnings.map(toolWords),
    ...session,
    ...(added.length ? [`New problems: ${added.length}.`, ...problemLines(added, '-')] : []),
    ...(cleared.length ? [`Problems cleared: ${cleared.length}.`] : []),
  ];
  const text = fitted(lines, 'check and list_rooms have the rest');
  const lost = warnings.map(toolWords).filter((w) => !text.includes(w.slice(0, 590))).length;
  // A note is said once, so the answer may not send anyone to look for it.
  return { ...rest, text: lost ? text.replace(/check and list_rooms have the rest\.$/, `${plural(lost, 'note')} among them can't be had again; check and list_rooms have the problems.`) : text };
}

/** The gaps a step opened and closed, a line each. */
function gapLines(before: Companion, after: Companion): string[] {
  const [was, now] = [recordsOf(before)?.links ?? {}, recordsOf(after)?.links ?? {}];
  const opened = Object.keys(now).filter((k) => now[k]!.gap && was[k] && !was[k]!.gap);
  const closed = Object.keys(now).filter((k) => !now[k]!.gap && was[k]?.gap);
  return [
    ...opened.map((k) => `Apart now: ${linkWords(after, k)}.${now[k]!.gap!.why === 'height' ? ' add_steps or add_lift can join the two floors.' : now[k]!.gap!.why === 'through-room' || now[k]!.gap!.why === 'through-hull' ? ' rejoin_rooms with another_way looks for a way round.' : ''}`),
    ...(closed.length ? [`Joined again: ${listed(closed.map((k) => linkWords(after, k)))}.`] : []),
  ];
}

/** The keys `after` has in one part of the record that `before` hasn't. */
export const madeIn = (part: 'rooms' | 'links', before: Companion, after: Companion): string[] => {
  const was = recordsOf(before)?.[part] ?? {};
  return Object.keys(recordsOf(after)?.[part] ?? {}).filter((k) => !Object.hasOwn(was, k));
};

/**
 * Makes `edits` one undo step named `label` and tells it: `head` from the ship after and before, then what the core says, the
 * joints that came apart or met again, and the problems the step added or cleared, those of the interior among them.
 */
export async function roomStep(s: Session, tool: string, label: string, edits: readonly Edit[], head: (after: Pair, before: Pair) => string | readonly string[]): Promise<ToolResult> {
  const before = pairOf(s, tool);
  if (s.companionUnreadable) refuse(tool, "the design's companion file couldn't be read when it was opened, so what rooms and joints are can't be saved: that would write over the file. Fix or remove it, then open the design again.");
  // No edit of the interior reads a file first, so the step is made in this turn, and what is read next is what it made.
  const running = s.edit(label, [...edits]);
  const after = pairOf(s, tool);
  const r = await running;
  if (after.design === before.design && after.companion === before.companion) return { ...r, text: [`${label}: nothing changed, so no undo step was added.`, ...(r.warnings ?? []).map(toolWords)].join('\n'), warnings: [] };
  const d = checkDelta(problemsOf(before.design, before.companion), problemsOf(after.design, after.companion));
  const told = r.delta ? { ...r, delta: { ...r.delta, added: [...unanswered(after.design, after.companion, r.delta.added)] } } : r;
  const [first, ...rest] = [head(after, before)].flat() as string[];
  // A joint that is apart is said by name already.
  return stepAnswer(told, first!, { lines: [...rest, ...gapLines(before.companion, after.companion)], added: d.added.filter((p) => p.id !== 'rooms-gap'), cleared: d.resolved });
}

// ------------------------------------------------------------------ fields the tools share

const numbers = (n: number, description: string) => ({ type: 'array', items: { type: 'number' }, minItems: n, maxItems: n, description }) as const;
export const POINT = numbers(3, '[x, y, z] in feet');
export const ROOM = { type: 'string', required: true, description: "the room's name" } as const;
export const ROOMS = { type: 'array', required: true, items: { type: 'string' }, description: 'their names' } as const;
/** Corners in plan, [x, y] or [x, y, bulge]: the bulge (tan of a quarter of the arc's angle) bends the side after the corner. */
export const CORNERS = { type: 'array', items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 3 }, minItems: 2 } as const;
/** What a corner is, for the description beside CORNERS. */
export const BULGE = 'each [x, y], or [x, y, bulge] to bend the side after it (bulge: tan of a quarter of the arc\'s angle)';
/** A point field's value. */
export const at3 = (v: unknown): Vec3 => v as Vec3;
