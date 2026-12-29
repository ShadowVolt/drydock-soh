// SPDX-License-Identifier: MIT
// What a click takes. The user's ship is made of things and the file of parts: a click on any part takes the thing it is of.
// - A part's own thing is itself, or the part it belongs to (core's belongings, which guesses nothing beyond): panel lines are their
//   hull's, and what is explicitly attached in a station's, console's or turret's set is that part's. The selection holds the thing's
//   main part, so every panel and tool works on it as before, and `along` names the parts that come with it.
// - User Collections (companion.groups) do NOT lock 3D clicks together: clicking a part in 3D selects that part (plus its hull lines
//   or explicit station set), never its whole Collection. Collections are selected via their Outliner row.
// - A double click on a thing takes the very part under the pointer alone: panel lines without their hull, or an attached part alone.
// - A part that is set aside (hidden, locked, outside local view) is in nothing that is taken, and is never taken by way of
//   another: the lines of a locked hull are taken by themselves.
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

  /** Kept for compatibility with callers; 3D clicks never enter user Collections. */
  get within(): string | null {
    return null;
  }

  onWithin(_fn: () => void): () => void {
    return () => undefined;
  }

  /** A new design. */
  forget(): void {
    forgetPartNames();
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

  /** The part `id` is taken as: `near` as in mainOf. User Collections never expand a 3D click. */
  private taken(id: number, near: readonly number[], off: ReadonlySet<number>): number {
    const main = this.mainOf(id, near);
    // Of a hull or a station that is set aside, what belongs to it is taken by itself.
    return off.has(main) && !off.has(id) ? id : main;
  }

  /** The thing part `id` is of: `near` as in mainOf. Clicking a part never expands its user Collection. */
  at(id: number, near: readonly number[] = [], off: ReadonlySet<number> = this.off()): Thing {
    return { ids: [this.taken(id, near, off)], group: null };
  }

  /** The things parts `ids` are of, all their main parts, the last one's last: a box's. */
  all(ids: readonly number[]): number[] {
    const out = new Set<number>();
    const off = this.off();
    for (const id of ids) {
      const part = this.taken(id, ids, off);
      out.delete(part);
      out.add(part);
    }
    return [...out];
  }

  /** The things under the pointer, nearest first, each once. */
  under(hits: readonly number[]): Thing[] {
    const seen = new Set<number>();
    const off = this.off();
    return hits.flatMap((id, i) => {
      const t = this.at(id, hits.slice(i + 1), off);
      const key = t.ids.at(-1)!;
      if (seen.has(key)) return [];
      seen.add(key);
      return [t];
    });
  }

  /** Kept for compatibility with callers; 3D clicks never enter user Collections. */
  clicked(_id: number | null): void {}

  /**
   * A double click on `t`, the thing the first click took, with part `id` of it under the pointer: takes the single part alone
   * when it has panel lines or an explicit stationSet. Null where there is nothing inside, as for a part by itself.
   */
  into(t: Thing, id: number): { readonly ids: readonly number[]; readonly alone: boolean } | null {
    const main = t.ids.at(-1)!;
    return id !== main || this.linesOf([main]).length || this.setOf([main]).length ? { ids: [id], alone: true } : null;
  }

  /** Kept for compatibility with callers; 3D clicks never enter user Collections. */
  out(): readonly number[] | null {
    return null;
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
    if (g !== null) {
      const has = new Set(s.ids);
      const left = groupParts(groups, g).filter((id) => !has.has(id)).length;
      return left ? `${t.group(groups[g]!.name, s.ids.length)} ${t.leftOut(left)}` : t.group(groups[g]!.name, s.ids.length);
    }
    if (s.ids.length !== 1) return null;
    if (s.alone) return t.alone(label);
    const id = s.ids[0]!;
    if (!s.along.length) return null;
    return rowOf(this.host().design, id) && this.setOf([id]).length ? t.withSet(label, s.along.length) : t.withLines(label);
  }
}
