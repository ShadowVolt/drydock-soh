// SPDX-License-Identifier: MIT
// A section, a distance and volumes in words. The numbers are the core's (geometry/section/, checks/part_volume.rs).
import type { Vec3 } from '@drydock-soh/core/api';
import type { Apart, PartVolumes, Relation, SectionLoop, ShipSection } from '@drydock-soh/core-rs';
import { feetText, partText, placeText } from '../../part-words';
import { plural } from '../room-tool';

type Names = Readonly<Record<string, string>>;

/** The most of each that an answer lists, the first ones being those that matter most; then how many more there are. */
const MOST_PARTS = 40, MOST_PAIRS = 24, MOST_POINTS = 400;
/** How far the core moves a plane that a face lies in (slice.rs HAIR_FT). */
const HAIR_FT = 1e-4;

/** A number with no more than `digits` places, and none that say nothing: 12, 12.25. */
const short = (x: number, digits: number): string => String(Math.round(x * 10 ** digits) / 10 ** digits + 0);
const middle = (a: Vec3, b: Vec3): Vec3 => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
const rest = (n: number, what: string): string[] => (n > 0 ? [`And ${plural(n, `more ${what}`)}.`] : []);

const AXES = ['x', 'y', 'z'] as const;
/** For a plane across x, y or z: where it is seen from, and which side of a face a hair along its normal is. */
const SEEN = [
  { from: 'starboard', hair: 'to starboard of' },
  { from: 'astern', hair: 'astern of' },
  { from: 'above', hair: 'above' },
] as const;

/** The axis a direction runs along, or null. */
function axisOf(v: Vec3): number | null {
  const k = v.findIndex((x) => Math.abs(x) > 1 - 1e-9);
  return k < 0 ? null : k;
}
/** "y", or for a direction along no axis "(0.6, 0.8, 0)". */
const wayText = (v: Vec3): string => {
  const k = axisOf(v);
  return k === null ? `(${v.map((x) => short(x, 3)).join(', ')})` : AXES[k]!;
};

/** Where the plane is, how it is seen, and whether it was moved a hair off a face that lies in it. */
function planeWords({ at, normal }: ShipSection['plane']): { readonly where: string; readonly seen: string; readonly hair: string | null } {
  const round = (p: readonly number[]): boolean => p.every((x) => Math.abs(x * 1000 - Math.round(x * 1000)) < 1e-5);
  const asked = at.map((x, k) => x - normal[k]! * HAIR_FT) as unknown as Vec3;
  const moved = !round(at) && round(asked);
  const p = moved ? asked : at;
  const k = axisOf(normal);
  const where = k === null ? `through ${placeText(p)}, facing ${wayText(normal)}` : `at ${AXES[k]!} ${short(p[k]!, 3)}`;
  return {
    where,
    seen: k === null ? '' : `, seen from ${SEEN[k]!.from}`,
    hair: moved ? `A face lies in that plane, so this is the slice a hair ${k === null ? 'to the side it faces' : `${SEEN[k]!.hair} it`}: what only reaches it from the other side isn't cut.` : null,
  };
}

/** Its points, [right, up] each. */
const pointsOf = (l: SectionLoop): (readonly [number, number])[] => Array.from({ length: l.points.length / 2 }, (_, i) => [l.points[2 * i]!, l.points[2 * i + 1]!] as const);

/** "y -20.0 to 40.0, z 3.0 to 9.0". */
function extentText(loops: readonly SectionLoop[], right: string, up: string): string {
  const all = loops.flatMap(pointsOf);
  const on = (k: 0 | 1): string => {
    const least = all.reduce((m, p) => Math.min(m, p[k]), Infinity), most = all.reduce((m, p) => Math.max(m, p[k]), -Infinity);
    return `${(least + 0).toFixed(1)} to ${(most + 0).toFixed(1)}`;
  };
  return `${right} ${on(0)}, ${up} ${on(1)}`;
}

/**
 * What a section says, a line each: the parts it cuts with their sizes in the plane, then the relations: "part 12 (Nacelle) lies 1.0 ft deep in part 4, at (x, y, z)", "0.30 ft between part 4 and
 * part 7, at ...", "part 9 stands out by up to 0.50 ft". `colors`: each part's color in the picture, by the section's order; null without a picture. `numbers`: the outlines too, as [right, up] points
 * with what right and up are on the ship, at most 400 points in all and then how many more. A section that cuts nothing says so, and where the ship is: `ship`, its bounds.
 */
export function sectionText(section: ShipSection, names: Names, colors: readonly string[] | null, numbers: boolean, ship: { readonly min: Vec3; readonly max: Vec3 } | null = null): string {
  const { plane, parts, relations } = section;
  const { where, seen, hair } = planeWords(plane);
  const lines: string[] = [];
  if (!parts.length) {
    lines.push(`The section ${where} cuts nothing.${ship ? ` The ship reaches from ${placeText(ship.min)} to ${placeText(ship.max)}.` : ''}`);
    if (hair) lines.push(hair);
    return lines.join('\n');
  }
  const [right, up] = [wayText(plane.u), wayText(plane.v)];
  // A slanted plane's right and up are ways, too long to say with each part.
  const [r, u] = axisOf(plane.u) === null || axisOf(plane.v) === null ? ['right', 'up'] : [right, up];
  lines.push(`Section ${where}${seen}: ${plural(parts.length, 'part')} cut. Right is ${right}, up is ${up}, in feet.`);
  if (hair) lines.push(hair);

  for (const [i, p] of parts.slice(0, MOST_PARTS).entries()) {
    const color = colors?.[i] === undefined ? '' : `, ${colors[i]!}`;
    const extent = extentText(p.loops, r!, u!);
    const holes = p.loops.filter((l) => l.hole).length, open = p.loops.filter((l) => !l.closed).length;
    const pieces = p.loops.length - holes - open;
    const more = [`${p.areaFt2.toFixed(1)} sq ft`, ...(pieces > 1 ? [plural(pieces, 'piece')] : []), ...(holes ? [plural(holes, 'hole')] : [])];
    lines.push(open && !pieces ? `- ${partText(names, p.part)}${color}: ${extent}; not closed, so ${open === 1 ? 'a line' : `${open} lines`} with nothing inside` : `- ${partText(names, p.part)}${color}: ${extent}; ${more.join(', ')}`);
  }
  lines.push(...rest(parts.length - MOST_PARTS, 'part'));

  // A pair's second relation is its widest gap, told in one line with the first.
  const pairs = new Map<string, { readonly first: Relation; wide: Relation | null }>();
  for (const x of relations) {
    const key = `${x.a} ${x.b}`, had = pairs.get(key);
    if (had) had.wide ??= x;
    else pairs.set(key, { first: x, wide: null });
  }
  const area = new Map(parts.map((p) => [p.part, p.areaFt2]));
  const told = [...pairs.values()];
  for (const { first, wide } of told.slice(0, MOST_PAIRS)) lines.push(`${relationText(first, wide, names, area)}.`);
  lines.push(...rest(told.length - MOST_PAIRS, 'pair'));
  if (parts.length > 1 && !told.length) lines.push('No two of them meet or have a gap under 10 ft between them.');
  if (section.left) lines.push(`${plural(section.left, 'pair')} of parts near each other ${section.left === 1 ? "wasn't" : "weren't"} looked at, as there are too many; name some with parts.`);
  if (numbers) lines.push(...outlineLines(section, names, r!, u!));
  return lines.join('\n');
}

/** One pair, without its full stop. */
function relationText(x: Relation, wide: Relation | null, names: Names, area: ReadonlyMap<number, number>): string {
  const [a, b] = [partText(names, x.a), partText(names, x.b)];
  const at = placeText(middle(x.from, x.to));
  let said: string;
  if (x.kind === 'overlap') {
    // The smaller one is what lies in the other.
    const [inner, outer] = (area.get(x.b) ?? 0) < (area.get(x.a) ?? 0) ? [b, a] : [a, b];
    said = `${inner} lies ${feetText(x.ft)} deep in ${outer}, at ${at}`;
  } else said = x.kind === 'touch' ? `${a} and ${b} touch, at ${at}` : `${feetText(x.ft)} between ${a} and ${b}, at ${at}`;
  if (wide) said += `; up to ${feetText(wide.ft)} where they face each other, at ${placeText(middle(wide.from, wide.to))}`;
  if (x.standsOut !== null) said += `; ${partText(names, x.standsOut)} stands out by up to ${feetText(x.outFt)}${x.otherOutFt > 0 ? `, and ${partText(names, x.standsOut === x.a ? x.b : x.a)} by up to ${feetText(x.otherOutFt)}` : ''}`;
  return said;
}

/** The outlines as numbers, to a hundredth of a foot. */
function outlineLines({ parts }: ShipSection, names: Names, right: string, up: string): string[] {
  const lines = [`Outlines as [${right}, ${up}]:`];
  let left = MOST_POINTS, out = 0;
  for (const p of parts) {
    for (const l of p.loops) {
      const points = pointsOf(l), some = points.slice(0, left);
      left -= some.length;
      out += points.length - some.length;
      if (!some.length) continue;
      const kind = l.hole ? 'hole' : l.closed ? 'outline' : 'line';
      lines.push(`${partText(names, p.part)}, ${kind}: ${some.map((q) => `[${short(q[0], 2)}, ${short(q[1], 2)}]`).join(' ')}${some.length < points.length ? ' ...' : ''}`);
    }
  }
  return [...lines, ...rest(out, 'point')];
}

/** "At (x, y, z): 0.30 ft between part 12 and part 14; part 12 stands out by 0.50 ft." for each point. */
export function apartText(found: readonly Apart[], a: number, b: number, names: Names): string {
  const [first, second] = [partText(names, a), partText(names, b)];
  return found
    .map((x) => {
      const how = x.inside !== null ? `${partText(names, x.inside)} lies wholly inside ${x.inside === a ? second : first}, up to ${feetText(-x.ft)} deep` : x.ft < 0 ? `${first} and ${second} lie ${feetText(-x.ft)} deep in each other` : x.ft === 0 ? `${first} and ${second} touch` : `${feetText(x.ft)} between ${first} and ${second}`;
      return `At ${placeText(x.at)}: ${how}${x.standsOut === null ? '' : `; ${partText(names, x.standsOut)} stands out by ${x.outAt ? `up to ${feetText(x.outFt)}, at ${placeText(x.outAt)}` : feetText(x.outFt)}`}.`;
    })
    .join('\n');
}

/** "812.3 m3"; under 10, where a tenth is a lot, "3.42 m3". */
const cubic = (m3: number): string => `${(m3 + 0).toFixed(Math.abs(m3) < 9.995 ? 2 : 1)} m3`;

/** Each part's volume, what every two share, and what is counted twice in all, in cubic meters. */
export function volumesText(v: PartVolumes, names: Names): string {
  if (!v.parts.length) return 'By part: there is no closed hull part to measure.';
  // The largest first; one that isn't closed has none, and comes last.
  const parts = [...v.parts].sort((x, y) => (y.m3 ?? -1) - (x.m3 ?? -1));
  const sum = parts.reduce((n, p) => n + (p.m3 ?? 0), 0);
  return [
    "By part, from each closed part's own shape (the game goes by outlines from three sides, which fill hollows, so its figure is another):",
    ...parts.slice(0, MOST_PARTS).map((p) => `- ${partText(names, p.part)}: ${p.m3 === null ? 'not closed, so it has no volume' : cubic(p.m3)}`),
    ...rest(parts.length - MOST_PARTS, 'part'),
    ...v.shared.slice(0, MOST_PAIRS).map((s) => `${partText(names, s.a)} and ${partText(names, s.b)} share ${cubic(s.m3)}.`),
    ...rest(v.shared.length - MOST_PAIRS, 'pair'),
    v.twiceM3 < 0.005 ? `The parts add up to ${cubic(sum)}; nothing is counted twice.` : `The parts add up to ${cubic(sum)}, of which ${cubic(v.twiceM3)} is counted twice where they overlap; together they hold ${cubic(v.togetherM3)}.`,
  ].join('\n');
}
