// SPDX-License-Identifier: MIT
// What tells rooms of one name apart in the list: the side of the ship, and which is nearer the bow or higher.
// Each word is given only where it separates two of them, so a room whose name is its own gets none.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';

export interface Placed {
  readonly name: string;
  /** The middle of its parts, in the ship. */
  readonly at: api.Vec3;
}

/** Nearer the middle line than this, in feet, a room stands amidships; and two places this close are one. */
const NEAR = 1;

const side = (r: Placed): string => TEXT.interior.rooms.apart.sides[r.at[0] < -NEAR ? 'port' : r.at[0] > NEAR ? 'starboard' : 'center'];

/** Splits each group by `key` where that makes two groups or more of it, and gives its rooms that word. */
function split(groups: number[][], words: Map<number, string[]>, key: (i: number, group: readonly number[]) => string | null): number[][] {
  return groups.flatMap((group) => {
    const by = new Map<string | null, number[]>();
    if (group.length > 1) for (const i of group) by.set(key(i, group), [...(by.get(key(i, group)) ?? []), i]);
    if (by.size < 2) return [group];
    for (const [word, of] of by) if (word !== null) for (const i of of) words.get(i)!.push(word);
    return [...by.values()];
  });
}

/** For each room what tells it from the others of its name, in words; null when nothing has to or nothing does. */
export function tellApart(rooms: readonly Placed[]): readonly (string | null)[] {
  const t = TEXT.interior.rooms.apart;
  const byName = new Map<string, number[]>();
  rooms.forEach((r, i) => byName.set(r.name, [...(byName.get(r.name) ?? []), i]));
  const words = new Map(rooms.map((_, i) => [i, [] as string[]]));
  /** The place of room `i` among `group` along `axis`, largest first; places within NEAR of each other share one. */
  const rank = (axis: 1 | 2, two: readonly [string, string], more: (n: number) => string) => (i: number, group: readonly number[]): string => {
    const steps: number[] = [];
    for (const v of group.map((k) => rooms[k]!.at[axis]).sort((a, b) => b - a)) if (!steps.length || steps.at(-1)! - v > NEAR) steps.push(v);
    const n = steps.findIndex((v) => v - rooms[i]!.at[axis] <= NEAR);
    return steps.length === 2 ? two[n]! : more(n + 1);
  };
  let groups = [...byName.values()].filter((g) => g.length > 1);
  groups = split(groups, words, (i) => side(rooms[i]!));
  groups = split(groups, words, rank(1, [t.fore, t.aft], t.fromBow));
  split(groups, words, rank(2, [t.upper, t.lower], t.fromTop));
  return rooms.map((_, i) => words.get(i)!.join(', ') || null);
}

/** tellApart where no two may read the same: those it leaves alike are numbered from port, and from the bow. */
export function tellAll(of: readonly Placed[]): readonly (string | null)[] {
  const words = [...tellApart(of)];
  const alike = new Map<string, number[]>();
  of.forEach((p, i) => alike.set(JSON.stringify([p.name, words[i]]), [...(alike.get(JSON.stringify([p.name, words[i]])) ?? []), i]));
  for (const group of alike.values()) {
    if (group.length < 2) continue;
    group.sort((a, b) => of[a]!.at[0] - of[b]!.at[0] || of[b]!.at[1] - of[a]!.at[1]);
    group.forEach((i, n) => (words[i] = [words[i], String(n + 1)].filter(Boolean).join(', ')));
  }
  return words;
}
