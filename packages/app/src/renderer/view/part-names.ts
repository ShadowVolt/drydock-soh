// SPDX-License-Identifier: MIT
// A part in words, what it is and where: "Hull, port, aft", "Door, Corridor", "Helm, Cockpit". Every place that shows a
// part to the user reads it here, through picking.ts (partLabel, rowLabel, labelOf) and the parts list.
//
// A name the user gave wins; where several parts share one, it takes the place of the kind ("Chair, Bridge 2"). What was placed
// from a library goes by its prop's name: a linked one is in the companion's props, one placed plain got it as its name. "Where" is the room the part stands in or joins, else its side and length on the ship; top or
// bottom is added only where it tells two apart. Parts that still read alike get a small number, which a part keeps while
// the ship is edited. The part's own number shows only with Show Game Parts on.
//
// Worked out for the whole ship at once (core's partPlaces, one question) and kept until something it reads changes, so a
// list of 5,000 parts asks the core once.
//
// Prior art: Blender numbers objects of one name (Cube.001) and never renumbers the others; the room list and the operator
// panel tell namesakes apart by side and length (worker/interior/namesakes.ts).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { inUserWords } from '../../worker/interior/problem-words';
import { partRows, rowOf, type PartRow } from './part-rows';

export interface PartName {
  /** What it is and where, with its number among those that read the same; the name the user gave when it has one. */
  readonly words: string;
  /** What a search finds it by, lower case: kind, place, room and name. */
  readonly search: string;
}

interface Ship {
  readonly companion: api.Companion;
  readonly names: ReadonlyMap<number, PartName>;
}

/** Whether Show Game Parts is on: then a label ends in the part's number, and its group. */
let numbers = false;
/** Counts the changes of `numbers`, so that names worked out under the other setting are worked out again. */
let setting = 0;
const kept = new WeakMap<api.Design, Ship & { readonly setting: number }>();
/** Each part's number among its namesakes, as last given: what keeps it while the ship is edited. */
const given = new Map<number, { readonly base: string; readonly n: number }>();

export function showPartNumbers(on: boolean): void {
  if (on === numbers) return;
  numbers = on;
  setting++;
}

/** Another design is open: its parts' numbers mean other parts. */
export function forgetPartNames(): void {
  given.clear();
}

/** A type's kind in words: the game's title ('Helm Station' as 'Helm', 'Jig, Door' as 'Door Jig'). */
export function kindWords(type: number, typeName: string): string {
  if (typeName === '?') return TEXT.parts.unknown(0);
  if (typeName === 'StationHelm') return TEXT.parts.helm;
  const title = api.PART_REFERENCE[type]?.title ?? typeName.replace(/([a-z])([A-Z])/g, '$1 $2');
  return title.split(', ').reverse().join(' ');
}

/** The label of a part with no design to place it in (another ship's, in the fight panel). */
export function looseLabel(type: number, typeName: string, id: number, name: string | null, group: string): string {
  return numbered(name || kindWords(type, typeName), id, group);
}

const numbered = (words: string, id: number, group: string): string => {
  if (!numbers) return words;
  const out = TEXT.parts.numbered(words, id);
  return group ? TEXT.parts.grouped(out, group) : out;
};

/** Where each part is; none when the core can't say (a record of a newer Drydock), so that parts keep their kind's words. */
function placesOf(d: api.Design, c: api.Companion): ReadonlyMap<number, api.PartPlace> {
  try {
    return new Map(api.partPlaces(d, c).map((p) => [p[0], p]));
  } catch (err) {
    console.error('the parts could not be placed', err);
    return new Map();
  }
}

/** A companion that differs only in what no name reads keeps them. */
const reads = (a: api.Companion, b: api.Companion): boolean => a === b || (a.names === b.names && a.rooms === b.rooms && a.doors === b.doors && a.stationSets === b.stationSets && a.props === b.props);

interface Draft {
  readonly row: PartRow;
  readonly name: string | null;
  readonly kind: string;
  readonly room: string | null;
  /** The words of its side and length; none for a part with no place. */
  readonly place: readonly string[];
  readonly high: number;
  base: string;
}

/** The names that read alike get top or bottom, where that tells two of them apart. */
function byHeight(drafts: readonly Draft[]): void {
  for (const group of byBase(drafts).values()) {
    if (new Set(group.map((x) => x.high)).size < 2) continue;
    for (const x of group) if (x.high) x.base = `${x.base}, ${x.high > 0 ? TEXT.parts.top : TEXT.parts.bottom}`;
  }
}

function byBase(drafts: readonly Draft[]): Map<string, Draft[]> {
  const out = new Map<string, Draft[]>();
  for (const x of drafts) {
    const of = out.get(x.base);
    if (of) of.push(x);
    else out.set(x.base, [x]);
  }
  return out;
}

/** Each part's number among its namesakes: the one it had while it reads the same, else the lowest that is free. */
function number(drafts: readonly Draft[]): Map<number, number> {
  const out = new Map<number, number>();
  for (const [base, group] of byBase(drafts)) {
    const taken = new Set<number>();
    for (const x of group) {
      const had = given.get(x.row.id);
      if (had?.base !== base || taken.has(had.n)) continue;
      taken.add(had.n);
      out.set(x.row.id, had.n);
    }
    let n = 1;
    for (const x of group) {
      if (out.has(x.row.id)) continue;
      while (taken.has(n)) n++;
      taken.add(n);
      out.set(x.row.id, n);
    }
    for (const x of group) given.set(x.row.id, { base, n: out.get(x.row.id)! });
  }
  return out;
}

/** The bodies of linked props, by the prop's name. The stations, voids and paths among a prop's parts keep their kind. */
function propKinds(c: api.Companion): ReadonlyMap<number, string> {
  const out = new Map<number, string>();
  for (const p of Object.values(c.props?.placed ?? {})) {
    const name = c.props?.libraries[p.library]?.cache[p.prop]?.name;
    if (name) for (const x of p.parts) out.set(x.id, name);
  }
  return out;
}
const isBody = (type: number): boolean => type === api.PART_TYPES.Mesh || type === api.PART_TYPES.Hull;

function work(d: api.Design, c: api.Companion): ReadonlyMap<number, PartName> {
  const places = placesOf(d, c);
  const t = TEXT.parts;
  const props = propKinds(c);
  const named = new Map<string, number>();
  for (const row of partRows(d)) {
    const name = nameOf(c, row.id);
    if (name !== null) named.set(name, (named.get(name) ?? 0) + 1);
  }
  const drafts: Draft[] = [...partRows(d)]
    .sort((a, b) => a.id - b.id)
    .map((row) => {
      const at = places.get(row.id);
      const [, room, side, long, high] = at ?? [row.id, null, 0, 0, 0];
      const place = at ? [t.side[side + 1]!, ...(side === 0 && long === 0 ? [] : [t.long[long + 1]!])] : [];
      const kind = (isBody(row.type) ? props.get(row.id) : undefined) ?? kindWords(row.type, row.typeName);
      const name = nameOf(c, row.id);
      const shared = name !== null && named.get(name)! > 1;
      const base = [shared ? name : kind, ...(room === null ? place : [room])].join(', ');
      return { row, name: shared ? null : name, kind: shared ? `${name} ${kind}` : kind, room, place, high: room === null ? high : 0, base };
    });
  // A part with a name that no other has is told by it, and takes no number.
  const unnamed = drafts.filter((x) => x.name === null);
  byHeight(unnamed);
  const ns = number(unnamed);
  return new Map(
    drafts.map((x) => {
      const n = ns.get(x.row.id) ?? 1;
      const words = x.name ?? (n > 1 ? t.twin(x.base, n) : x.base);
      const label = numbered(words, x.row.id, x.row.group);
      const search = [label, x.kind, x.row.typeName, ...x.place, x.room, x.row.group].filter(Boolean).join(' ').toLowerCase();
      return [x.row.id, { words: label, search }];
    }),
  );
}

const nameOf = (c: api.Companion, id: number): string | null => (c.names ?? {})[String(id)] ?? null;

/** Every part of `d` in words, by id. */
export function partNames(d: api.Design, c: api.Companion): ReadonlyMap<number, PartName> {
  const had = kept.get(d);
  if (had && had.setting === setting && reads(had.companion, c)) return had.names;
  const names = work(d, c);
  kept.set(d, { companion: c, names, setting });
  return names;
}

/** Part `id` of `d` in words, or null when there is none. */
export function partWords(d: api.Design, c: api.Companion, id: number): string | null {
  return rowOf(d, id) ? (partNames(d, c).get(id)?.words ?? null) : null;
}

/** The core's own id of a texture, a layer, a strip or a stack, behind its name in brackets or by itself; none in a file's name. */
const BRACKETED = / \((?:tex|layer|strip|stack)-\d+\)/g;
const BARE = /(?<![\w./\\-])(tex|layer)-\d+(?![\w-]|\.\w)/g;

/** `said` without those ids: the name alone, where there is one. */
function withoutIds(c: api.Companion, said: string): string {
  const layers = (): readonly api.PaintLayer[] => Object.values(c.surface?.stacks ?? {}).flatMap((s) => s.layers);
  return said.replace(BRACKETED, '').replace(BARE, (id: string, kind: string) => {
    if (kind === 'tex') return c.surface?.textures.find((t) => t.id === id)?.name ?? id;
    // Every stack counts its own layers.
    const names = new Set(layers().filter((l) => l.id === id).map((l) => l.name));
    return names.size === 1 ? [...names][0]! : id;
  });
}

/** `said`, words of the core's that call parts by number ("part 12", "Hulls 3 and 5"), with the parts called as the list calls them, but with Show Game Parts on; and never with an id of a texture or a layer. */
export function partsInWords(d: api.Design, c: api.Companion, said: string): string {
  const plain = withoutIds(c, said);
  return numbers ? plain : inUserWords({ design: d, companion: c }, plain, () => null, NO_LINKS, (id) => partWords(d, c, id));
}
const NO_LINKS: ReadonlyMap<number, string> = new Map();
