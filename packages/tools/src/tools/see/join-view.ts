// SPDX-License-Identifier: MIT
// render_view's `join`: where two parts meet, seen close from either side, the two in different colors. One picture of two, side by side.
import { committedDesign, renderWithDescription, type CustomView, type RenderOptions, type Vec3 } from '@drydock-soh/core/api';
import { faultText, notLooked } from '../../join-words';
import { feetText, partText, placeText } from '../../part-words';
import { questions, type Pair } from '../../questions';
import type { Session } from '../../session';
import { ToolRefused, type JsonSchema, type ToolResult } from '../../tool';
import { checkSize } from './cameras';

export const JOIN_SCHEMA: JsonSchema = {
  type: 'object',
  properties: { parts: { type: 'array', items: { type: 'integer' }, minItems: 2, maxItems: 2 }, at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 }, height_ft: { type: 'number' } },
  required: ['parts'],
  additionalProperties: false,
};

export interface JoinArgs { readonly a: number; readonly b: number; readonly at: Vec3 | null; readonly heightFt: number | null }

export function joinArgs(given: Record<string, unknown>): JoinArgs {
  const { parts, at, height_ft: high, ...rest } = given;
  const extra = Object.keys(rest)[0];
  if (extra !== undefined) throw new ToolRefused(`render_view: join has no field "${extra}"; its fields are parts, at, height_ft`);
  if (!Array.isArray(parts) || parts.length !== 2 || !parts.every((x) => Number.isInteger(x)) || parts[0] === parts[1]) throw new ToolRefused('render_view: join parts must be the ids of two parts, like [12, 14]');
  if (at !== undefined && at !== null && !(Array.isArray(at) && at.length === 3 && at.every((x) => typeof x === 'number' && Number.isFinite(x)))) throw new ToolRefused('render_view: join at must be three numbers, [x, y, z] in feet');
  if (high !== undefined && high !== null && !(typeof high === 'number' && high >= 1 && high <= MAX_HIGH_FT)) throw new ToolRefused(`render_view: join height_ft must be from 1 to ${MAX_HIGH_FT}, how many feet high each picture is`);
  return { a: parts[0] as number, b: parts[1] as number, at: (at as Vec3 | undefined | null) ?? null, heightFt: (high as number | undefined | null) ?? null };
}

/** A strip half a foot wide is at least 4 pixels: a picture shows no more feet than its size in pixels over this. */
const MIN_PX_PER_FT = 8;
/** The tallest picture that may be asked for by height_ft, which is taken as given, however few pixels a foot gets. */
const MAX_HIGH_FT = 5000;
/** A place shown this far from the one asked for is said to be another. */
const MOVED_FT = 0.5;

/** "above, port and ahead": the side of the ship an eye in direction `d` looks from. */
function sideText(d: Vec3): string {
  const words = ([[2, 'above', 'below'], [0, 'starboard', 'port'], [1, 'ahead', 'astern']] as const).flatMap(([k, plus, minus]) => (d[k] > 0.35 ? [plus] : d[k] < -0.35 ? [minus] : []));
  return words.length > 1 ? `${words.slice(0, -1).join(', ')} and ${words.at(-1)!}` : words[0] ?? 'one side';
}

/**
 * The pictures: questions.joinPlace says where and from which sides; each is a render without perspective, `height_ft` high or else `showFt`, with colorParts [a, b] and the look `opts` has ('form' when
 * the call named none), and lines over faces that lie in one plane; questions.sideBySide puts two together. The text says the place, and how far it is from the one asked for; the sides, the
 * colors, and the faults of these two parts, in the words of `check`. Where the join check can't look at a part, or left pairs unlooked at, that is said, and never that nothing is wrong.
 */
export async function joinView(s: Session, join: JoinArgs, opts: RenderOptions): Promise<ToolResult> {
  const size = opts.size ?? 768;
  const pair = s.pairNow(s.requireDoc('render_view'));
  checkSize(opts.size);
  const names = pair.companion.names;
  const place = questions.joinPlace(pair, join.a, join.b, join.at);
  const high = join.heightFt ?? Math.min(place.showFt, size / MIN_PX_PER_FT);
  const d = committedDesign(pair.design as never, pair.companion as never);
  const shots = place.from.map((from) => {
    const view: CustomView = {
      eye: [place.at[0] + from[0] * high, place.at[1] + from[1] * high, place.at[2] + from[2] * high],
      target: place.at,
      // Looked at from nearly straight above or below, the bow is up.
      up: Math.abs(from[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1],
      orthoHeight: high,
    };
    const marks: Partial<RenderOptions> = place.marks.length ? { overlays: ['sketches'], sketches: place.marks } : {};
    const shot = renderWithDescription(d, { ...opts, size, view, labels: false, ruler: true, look: opts.look ?? 'form', colorParts: [join.a, join.b], state: { doors: 'stored', gear: 'stored', canUnlockDoors: true }, ...marks });
    return { ...shot, side: sideText(from) };
  });
  const [first, second] = [shots[0]!, shots[1]];
  const png = second ? questions.sideBySide(shots.map((x) => ({ png: x.png, title: `From ${x.side}` }))) : first.png;
  const { added, left, skipped } = questions.joins(pair, null, [join.a, join.b]);
  const colors = first.description.split('\n').find((l) => l.startsWith('Part colors:'));
  const moved = join.at === null ? 0 : Math.hypot(...place.at.map((x, k) => x - join.at![k]!));
  const [a, b] = [partText(names, join.a), partText(names, join.b)];
  const text = [
    `The join of ${a} and ${b} at ${placeText(place.at)}, without perspective, ${second ? `each picture ${feetText(high)} high: left from ${first.side}, right from ${second.side}` : `${feetText(high)} high, from ${first.side}: it can be seen from one side only`}.`,
    ...(moved > MOVED_FT ? [`That is ${feetText(moved)} from ${placeText(join.at!)}, where you asked: the nearest place on the join.`] : []),
    ...(place.gapFt > 0 ? [`They don't touch: ${feetText(place.gapFt)} apart here.`] : []),
    ...(colors === undefined ? [] : [colors]),
    ...(place.marks.length ? ['Lines are drawn over the faces of the two that lie in one plane.'] : []),
    ...(added.length ? ['Wrong at this join:', ...added.map((t) => `- ${faultText(names, t)}`)] : []),
    ...skipped.map((id) => `The join check doesn't look at ${partText(names, id)}: it looks at closed Hull parts that are drawn.`),
    ...(left ? [`${added.length ? '' : 'This join may not have been checked: '}${notLooked(left)}; call check to go on.`] : []),
    ...(added.length || skipped.length || left ? [] : ['The join check finds nothing wrong at this join.']),
  ].join('\n');
  return { text, images: [{ png, description: text }] };
}
