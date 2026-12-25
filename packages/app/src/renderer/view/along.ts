// SPDX-License-Identifier: MIT
// Which parts out of sight (view/game-parts.ts, while View › Show Game Parts is off) go along when much is taken at once,
// and which stay behind when something is moved. One rule, for a box, Invert, Select Linked and a range in the list: a
// part out of sight goes along when nothing in sight that it touches is left behind. A part that holds the whole pick (the
// hull round a room) isn't counted as left behind. And a room taken whole takes its own with it whatever it touches: the parts
// out of sight that carry its group's name, once every part of that group in sight is taken. By the parts'
// boxes, so a slanted neighbor may count as touched when it is only near: then the part stays, and that is said.
import type { Box } from './ship-scene';

/** A part this near another's box, in feet, still lies inside it. */
const SPARE_FT = 0.5;
/** A neighbor that reaches less than this into a part's box, in feet, only lies against it: the wall of the next room. */
const AGAINST_FT = 0.1;

type Boxes = ReadonlyMap<number, Box>;
const AXES = [0, 1, 2] as const;

const holds = (out: Box, b: Box): boolean => AXES.every((k) => b.min[k]! >= out.min[k]! - SPARE_FT && b.max[k]! <= out.max[k]! + SPARE_FT);
/** Whether `b` lies inside `out` seen from above: a walked space is higher than the floor and furniture picked under it. */
const holdsPlan = (out: Box, b: Box): boolean => ([0, 1] as const).every((k) => b.min[k]! >= out.min[k]! - SPARE_FT && b.max[k]! <= out.max[k]! + SPARE_FT);
const touch = (a: Box, b: Box): boolean => AXES.every((k) => a.min[k]! <= b.max[k]! && b.min[k]! <= a.max[k]!);
/** `b` with every side drawn in by AGAINST_FT, a thinner one to its middle. */
function drawnIn(b: Box): Box {
  const by = AXES.map((k) => Math.min(AGAINST_FT, (b.max[k]! - b.min[k]!) / 2));
  return { min: AXES.map((k) => b.min[k]! + by[k]!) as unknown as Box['min'], max: AXES.map((k) => b.max[k]! - by[k]!) as unknown as Box['max'] };
}
const bulk = (b: Box): number => AXES.reduce<number>((n, k) => n * Math.max(b.max[k]! - b.min[k]!, AGAINST_FT), 1);

function union(boxes: readonly Box[]): Box | null {
  if (!boxes.length) return null;
  const min: number[] = [Infinity, Infinity, Infinity];
  const max: number[] = [-Infinity, -Infinity, -Infinity];
  for (const b of boxes) for (const k of AXES) [min[k], max[k]] = [Math.min(min[k]!, b.min[k]!), Math.max(max[k]!, b.max[k]!)];
  return { min: min as unknown as Box['min'], max: max as unknown as Box['max'] };
}

/** Each part's group; '' for none. */
type GroupOf = (id: number) => string;
const NO_GROUP: GroupOf = () => '';

/** Those of the parts out of sight `out` that go along with the parts in sight `picked`; `others` are the user's parts that aren't picked. */
export function goAlong(out: readonly number[], picked: readonly number[], others: readonly number[], boxes: Boxes, group: GroupOf = NO_GROUP): number[] {
  if (!picked.length) return [];
  if (!others.length) return [...out];
  const of = (ids: readonly number[]): Box[] => ids.flatMap((id) => boxes.get(id) ?? []);
  const [mine, theirs] = [of(picked), of(others)];
  const all = union(mine);
  if (!all) return [];
  const whole = new Set(picked.map(group));
  for (const id of others) whole.delete(group(id));
  whole.delete('');
  const size = bulk(all);
  // What is bigger than the pick and holds it isn't a neighbor left behind.
  const near = theirs.filter((b) => !(bulk(b) > size && holds(b, all)));
  return out.filter((id) => {
    if (whole.has(group(id))) return true;
    const b = boxes.get(id);
    if (!b || !mine.some((m) => touch(m, b))) return false;
    const inner = drawnIn(b);
    if (near.some((n) => touch(n, inner))) return false;
    // One that reaches past the pick to the side goes along only when nothing at all is left round it.
    return holdsPlan(all, b) || !theirs.some((n) => touch(n, inner));
  });
}

/** Those of the parts out of sight `out` that belong to what is picked and aren't in the pick: they lie inside one picked part, or would have gone along. */
export function leftInside(out: readonly number[], picked: readonly number[], others: readonly number[], boxes: Boxes, group: GroupOf = NO_GROUP): number[] {
  const along = new Set(goAlong(out, picked, others, boxes, group));
  const mine = picked.flatMap((id) => boxes.get(id) ?? []);
  return out.filter((id) => along.has(id) || (boxes.has(id) && mine.some((m) => holds(m, boxes.get(id)!))));
}

/** Whether two boxes are the same to the eye: a step left the part where it was. */
export const sameBox = (a: Box, b: Box): boolean => AXES.every((k) => Math.abs(a.min[k]! - b.min[k]!) < 1e-4 && Math.abs(a.max[k]! - b.max[k]!) < 1e-4);

/** Those of parts `ids` (each with its box in `boxes`) that touch one of parts `by`. */
export function touching(ids: readonly number[], by: readonly number[], boxes: Boxes): Set<number> {
  const theirs = by.flatMap((id) => boxes.get(id) ?? []);
  return new Set(ids.filter((id) => boxes.has(id) && theirs.some((b) => touch(b, boxes.get(id)!))));
}
