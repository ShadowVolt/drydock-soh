// SPDX-License-Identifier: MIT
// What a click takes. The user's ship is made of things and the file of parts: a click on any part takes the thing it is of.
// - A part's own thing is itself, or the part it belongs to (core's belongings, which guesses nothing beyond): panel lines are their
//   hull's, and what stands in a station's, console's or turret's set is that part's. The selection holds the thing's main part, so
//   every panel and tool works on it as before, and `along` names the parts that come with it.
// - A group the user made (Ctrl+G) is one thing. A double click goes inside it, where a click takes what is in it, one level at a
//   time; a click outside or Esc leaves.
// - A double click on a thing with no group left round it takes the very part under the pointer alone: panel lines without their hull.
// - A part that is set aside (hidden, locked, outside local view) is in nothing that is taken, and is never taken by way of
//   another: a click takes the rest of its group or set, and the lines of a locked hull are taken by themselves.
//
// Prior art: Figma's and Illustrator's groups (a click takes the outermost, a double click goes one level in, a click outside
// leaves), and what they show of it: a line that says where one is.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { rowOf } from './part-rows';
import { forgetPartNames } from './part-names';
import type { Selection } from './picking';

type Host = { readonly design: api.Design; readonly companion: api.Companion };
export type Groups = Readonly<Record<string, api.PartGroup>>;

/** What a click takes: the main parts, the one clicked last, and the group they are, if it is one. */
export interface Thing {
  readonly ids: readonly number[];
  readonly group: string | null;
}

/** core's belongings of a design, turned round for looking up. */
interface Belongs {
  /** The part a part belongs to. Lines over several hulls aren't in it. */
  readonly main: ReadonlyMap<number, number>;
  readonly by: ReadonlyMap<number, api.Belonging>;
  readonly shared: ReadonlyMap<number, readonly number[]>;
}

const NONE: ReadonlySet<number> = new Set();

/** The outermost of the groups all of whose parts are among `ids`, but for those `off`, which can't be among them. */
export function wholeGroups(g: Groups, ids: readonly number[], off: ReadonlySet<number> = NONE): string[] {
  const has = new Set(ids);
  const whole = (k: string | undefined): boolean => {
    if (k === undefined || g[k] === undefined) return false;
    const parts = groupParts(g, k);
    return parts.every((id) => has.has(id) || off.has(id)) && parts.some((id) => has.has(id));
  };
  return Object.keys(g).filter((k) => whole(k) && !whole(g[k]!.within));
}

const NO_GROUPS: Groups = Object.freeze({});
export const groupsOf = (c: api.Companion): Groups => c.groups ?? NO_GROUPS;

/** Each part's group, kept by the companion's groups: a search through them for each part costs the square of a large one. */
const homes = new WeakMap<Groups, ReadonlyMap<number, string>>();
function homesOf(g: Groups): ReadonlyMap<number, string> {
  let had = homes.get(g);
  if (had) return had;
  const map = new Map<number, string>();
  for (const k of Object.keys(g)) for (const id of g[k]!.parts) if (!map.has(id)) map.set(id, k);
  homes.set(g, map);
  return map;
}

/** The groups part `id` is in, the innermost first. */
export function groupChain(g: Groups, id: number): string[] {
  const out: string[] = [];
  let at = homesOf(g).get(id);
  while (at !== undefined && g[at] && !out.includes(at)) {
    out.push(at);
    at = g[at]!.within;
  }
  return out;
}

/** Every part of group `key`, those of the groups inside it too, ascending. */
export function groupParts(g: Groups, key: string): number[] {
  const inner = Object.keys(g).filter((k) => g[k]!.within === key);
  return [...new Set([...(g[key]?.parts ?? []), ...inner.flatMap((k) => groupParts(g, k))])].sort((a, b) => a - b);
}

/** The group parts `ids` are, all of it but for those `off` and nothing more; null for none. Of a group that holds just another, the outer. */
export function groupOfAll(g: Groups, ids: readonly number[], off: ReadonlySet<number> = NONE): string | null {
  if (!ids.length) return null;
  const has = new Set(ids);
  const want = [...has].sort((a, b) => a - b).join();
  return groupChain(g, ids[0]!).filter((k) => groupParts(g, k).filter((id) => has.has(id) || !off.has(id)).join() === want).at(-1) ?? null;
}

const kept = new WeakMap<api.Design, { readonly of: api.Companion; readonly belongs: Belongs }>();
function belongsIn(h: Host): Belongs {
  const had = kept.get(h.design);
  // A name or a sketch changes nothing here: the marks on lines and the changes to sets do.
  if (had && had.of.surface?.overlays === h.companion.surface?.overlays && had.of.stationSets === h.companion.stationSets) return had.belongs;
  const b = api.belongings(h.design, h.companion);
  const belongs: Belongs = {
    main: new Map(b.of.flatMap((x) => [...x.lines, ...x.set].map((id) => [id, x.part] as const))),
    by: new Map(b.of.map((x) => [x.part, x])),
    shared: new Map(b.shared.map((x) => [x.part, x.hulls])),
  };
  kept.set(h.design, { of: h.companion, belongs });
  return belongs;
}

export class Things {
  /** The group a double click went into: a click in it takes what it holds. */
  private inside: string | null = null;
  private readonly listeners = new Set<() => void>();

  private aside: () => ReadonlySet<number> = () => NONE;

  constructor(private readonly host: () => Host) {}

  /** From now on `fn` says which parts are set aside (part-flags.ts setAside). */
  keepOut(fn: () => ReadonlySet<number>): void {
    this.aside = fn;
  }

  /** The parts set aside now: never taken by way of another. */
  off(): ReadonlySet<number> {
    return this.aside();
  }

  /** The group one is inside of now; null for none, or for one that is gone. */
  get within(): string | null {
    return this.inside !== null && groupsOf(this.host().companion)[this.inside] ? this.inside : null;
  }

  onWithin(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private go(key: string | null): void {
    if (key === this.inside) return;
    this.inside = key;
    for (const fn of [...this.listeners]) fn();
  }

  /** A new design. */
  forget(): void {
    forgetPartNames();
    this.go(null);
  }

  // ------------------------------------------------------------ what belongs to what

  /** The part that `id` belongs to, or itself. Lines over several hulls are of the first of `near` that is one of them (what lies behind the pointer, or a box's parts), else of the first hull. */
  mainOf(id: number, near: readonly number[] = []): number {
    const b = belongsIn(this.host());
    const hulls = b.shared.get(id);
    return hulls ? (near.find((x) => hulls.includes(x)) ?? hulls[0]!) : (b.main.get(id) ?? id);
  }

  /** The panel lines that go with parts `ids`: those of a hull among them, and those over several hulls once all of these are, or are in `gone`. */
  linesOf(ids: readonly number[], gone: ReadonlySet<number> = new Set()): number[] {
    const b = belongsIn(this.host());
    const has = new Set(ids);
    const out = ids.flatMap((id) => b.by.get(id)?.lines ?? []);
    for (const [line, hulls] of b.shared) if (hulls.some((h) => has.has(h)) && hulls.every((h) => has.has(h) || gone.has(h))) out.push(line);
    return [...new Set(out)].filter((id) => !has.has(id));
  }

  /** The other parts of the sets of the stations, consoles and turrets among `ids`. */
  setOf(ids: readonly number[]): number[] {
    const b = belongsIn(this.host());
    const has = new Set(ids);
    return [...new Set(ids.flatMap((id) => b.by.get(id)?.set ?? []))].filter((id) => !has.has(id));
  }

  /** How many parts of panel lines lie on the hulls among `ids` and on others too, so that they don't go with these. */
  linesLeft(ids: readonly number[]): number {
    const has = new Set(ids);
    return [...belongsIn(this.host()).shared].filter(([line, hulls]) => !has.has(line) && hulls.some((h) => has.has(h)) && !hulls.every((h) => has.has(h))).length;
  }

  /** Every part of panel lines that lies on one of the hulls `ids`, on others too or not. */
  linesTouching(ids: readonly number[]): number[] {
    const has = new Set(ids);
    const shared = [...belongsIn(this.host()).shared].filter(([line, hulls]) => !has.has(line) && hulls.some((h) => has.has(h))).map(([line]) => line);
    return [...new Set([...this.linesOf(ids), ...shared])];
  }

  /** Whether part `id` is panel lines, and of which hulls. */
  hullsUnder(id: number): readonly number[] {
    const b = belongsIn(this.host());
    const main = b.main.get(id);
    return b.shared.get(id) ?? (main !== undefined && b.by.get(main)!.lines.includes(id) ? [main] : []);
  }

  /**
   * Of parts `ids`, each that goes with another of them when both turn or grow about middles of their own, and that one: the rest of a
   * station's set, and what core takes along with a part by itself (its trim, what is attached to it). Each would be turned twice otherwise.
   * `alone`: the parts were taken by themselves, so that a set isn't one thing; what core takes along goes all the same.
   */
  leads(ids: readonly number[], alone = false): ReadonlyMap<number, number> {
    const h = this.host();
    const has = new Set(ids);
    const by = new Map(api.carriedBy(h.design, h.companion, ids).map((x) => [x.part, x.by]));
    const out = new Map<number, number>();
    for (const id of ids) {
      const main = alone ? id : this.mainOf(id);
      const own = has.has(main) ? main : id;
      const lead = by.get(own) ?? own;
      if (lead !== id) out.set(id, lead);
    }
    return out;
  }

  // ------------------------------------------------------------ what a click takes

  /** The part `id` is taken as, and the group taken with it: `near` as in mainOf. */
  private taken(id: number, near: readonly number[], off: ReadonlySet<number>): { readonly part: number; readonly group: string | undefined } {
    const groups = groupsOf(this.host().companion);
    // Lines or a chair that somebody put in a group by itself are in that one.
    const own = groupChain(groups, id);
    const main = this.mainOf(id, near);
    // Of a hull or a station that is set aside, what belongs to it is taken by itself.
    const [part, chain] = own.length || (off.has(main) && !off.has(id)) ? [id, own] : [main, groupChain(groups, main)];
    const here = this.within === null ? -1 : chain.indexOf(this.within);
    return { part, group: here < 0 ? chain.at(-1) : chain[here - 1] };
  }

  /** The parts of group `key` that can be taken, but for `part`. */
  private members(key: string, part: number, off: ReadonlySet<number>): number[] {
    return groupParts(groupsOf(this.host().companion), key).filter((x) => x !== part && !off.has(x));
  }

  /** The thing part `id` is of, from where one is: `near` as in mainOf. A click outside the group one is inside of takes what it takes from outside. */
  at(id: number, near: readonly number[] = [], off: ReadonlySet<number> = this.off()): Thing {
    const { part, group } = this.taken(id, near, off);
    return group === undefined ? { ids: [part], group: null } : { ids: [...this.members(group, part, off), part], group };
  }

  /** The things parts `ids` are of, all their main parts, the last one's last: a box's. */
  all(ids: readonly number[]): number[] {
    const out = new Set<number>();
    const done = new Set<string>();
    const off = this.off();
    for (const id of ids) {
      const { part, group } = this.taken(id, ids, off);
      if (group === undefined) {
        if (!out.has(part)) out.add(part);
        continue;
      }
      // A group's parts go in once; a later part of it only moves to the end.
      if (!done.has(group)) for (const x of this.members(group, part, off)) out.add(x);
      done.add(group);
      out.delete(part);
      out.add(part);
    }
    return [...out];
  }

  /** The things under the pointer, nearest first, each once. */
  under(hits: readonly number[]): Thing[] {
    const seen = new Set<string>();
    const off = this.off();
    return hits.flatMap((id, i) => {
      const t = this.at(id, hits.slice(i + 1), off);
      const key = t.group ?? String(t.ids.at(-1));
      if (seen.has(key)) return [];
      seen.add(key);
      return [t];
    });
  }

  /** A click took a part: one outside the group one was inside of leaves it. */
  clicked(id: number | null): void {
    const w = this.within;
    if (w === null || (id !== null && groupChain(groupsOf(this.host().companion), id).includes(w))) return;
    this.go(null);
  }

  /**
   * A double click on `t`, the thing the first click took, with part `id` of it under the pointer: what is taken now, one level in. Null where
   * there is nothing inside, as for a part by itself.
   */
  into(t: Thing, id: number): { readonly ids: readonly number[]; readonly alone: boolean } | null {
    if (t.group !== null) {
      this.go(t.group);
      return { ids: this.at(id, t.ids).ids, alone: false };
    }
    const main = t.ids.at(-1)!;
    return id !== main || this.linesOf([main]).length || this.setOf([main]).length ? { ids: [id], alone: true } : null;
  }

  /** Esc: one level out, the group left being picked whole. Null when one is in none. */
  out(): readonly number[] | null {
    const w = this.within;
    if (w === null) return null;
    const groups = groupsOf(this.host().companion);
    this.go(groups[w]!.within ?? null);
    const off = this.off();
    return groupParts(groups, w).filter((id) => !off.has(id));
  }

  // ------------------------------------------------------------ in words

  /** What part `id` is a piece of, for the label at the pointer and in the lists: "panel lines of Hull #12", "in Left nacelle"; '' for nothing. */
  words(id: number, name: (id: number) => string): string {
    const of = this.belongsTo(id, name);
    const groups = groupsOf(this.host().companion);
    const outer = groupChain(groups, id).at(-1) ?? groupChain(groups, this.mainOf(id)).at(-1);
    return [of, outer === undefined ? '' : TEXT.things.inGroup(groups[outer]!.name)].filter(Boolean).join(', ');
  }

  /** The hull or the station part `id` goes with, in words; '' for none. */
  belongsTo(id: number, name: (id: number) => string): string {
    const hulls = this.hullsUnder(id);
    const main = belongsIn(this.host()).main.get(id);
    return hulls.length ? (hulls.length === 1 ? TEXT.things.linesOf(name(hulls[0]!)) : TEXT.things.linesOfSeveral(hulls.length)) : main === undefined ? '' : TEXT.things.setOf(name(main));
  }

  /**
   * What a step on the parts `ids` leaves of the groups it takes whole, in words; null for nothing. A group of which
   * only some parts were picked on purpose says nothing.
   */
  leftOfGroups(ids: readonly number[], how: 'changed' | 'copied'): string | null {
    const groups = groupsOf(this.host().companion);
    const off = this.off();
    if (!off.size) return null;
    const has = new Set(ids);
    const said = wholeGroups(groups, ids, off).flatMap((key) => {
      const n = groupParts(groups, key).filter((id) => !has.has(id)).length;
      return n ? [TEXT.things.stayed(groups[key]!.name, n, how)] : [];
    });
    return said.length ? said.join(' ') : null;
  }

  /** The selection as one thing, for the status bar: a group by its name, or a part by `label` with what comes with it; null for several things. */
  selected(s: Pick<Selection, 'ids' | 'along' | 'alone'>, label: string): string | null {
    const t = TEXT.things;
    const groups = groupsOf(this.host().companion);
    const off = this.off();
    const g = groupOfAll(groups, s.ids, off);
    const where = this.within === null ? '' : t.inside(groups[this.within]!.name);
    const put = (what: string): string => (where ? `${where} ${what}` : what);
    if (g !== null) {
      const has = new Set(s.ids);
      const left = groupParts(groups, g).filter((id) => !has.has(id)).length;
      return put(left ? `${t.group(groups[g]!.name, s.ids.length)} ${t.leftOut(left)}` : t.group(groups[g]!.name, s.ids.length));
    }
    if (s.ids.length !== 1) return where ? where : null;
    if (s.alone) return put(t.alone(label));
    const id = s.ids[0]!;
    if (!s.along.length) return where ? put(label) : null;
    return put(rowOf(this.host().design, id) && this.setOf([id]).length ? t.withSet(label, s.along.length) : t.withLines(label));
  }
}
