// SPDX-License-Identifier: MIT
// render_view's `join`: where two parts meet, seen close from either side, the two in different colors. One picture of two, side by side.
import { committedDesign, renderWithDescription, type CustomView, type RenderOptions, type Vec3 } from '@drydock-soh/core/api';
import type { JoinsTold } from '@drydock-soh/core-rs';
import { feetText, partText, placeText } from '../../part-words';
import { questions } from '../../questions';
import type { Session } from '../../session';
import { ToolRefused, type JsonSchema, type ToolResult } from '../../tool';

export const JOIN_SCHEMA: JsonSchema = {
  type: 'object',
  properties: { parts: { type: 'array', items: { type: 'integer' }, minItems: 2, maxItems: 2 }, at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 } },
  required: ['parts'],
  additionalProperties: false,
};

export interface JoinArgs { readonly a: number; readonly b: number; readonly at: Vec3 | null }

export function joinArgs(given: Record<string, unknown>): JoinArgs {
  const { parts, at, ...rest } = given;
  const extra = Object.keys(rest)[0];
  if (extra !== undefined) throw new ToolRefused(`render_view: join has no field "${extra}"; its fields are parts, at`);
  if (!Array.isArray(parts) || parts.length !== 2 || !parts.every((x) => Number.isInteger(x)) || parts[0] === parts[1]) throw new ToolRefused('render_view: join.parts must be the ids of two parts');
  if (at !== undefined && at !== null && !(Array.isArray(at) && at.length === 3 && at.every((x) => typeof x === 'number' && Number.isFinite(x)))) throw new ToolRefused('render_view: join.at must be three numbers, [x, y, z] in feet');
  return { a: parts[0] as number, b: parts[1] as number, at: (at as Vec3 | undefined | null) ?? null };
}

/** A strip half a foot wide is at least 4 pixels: a picture shows no more feet than its size in pixels over this. */
const MIN_PX_PER_FT = 8;

/** "above, port and ahead": the side of the ship an eye in direction `d` looks from. */
function sideText(d: Vec3): string {
  const words = ([[2, 'above', 'below'], [0, 'starboard', 'port'], [1, 'ahead', 'astern']] as const).flatMap(([k, plus, minus]) => (d[k] > 0.35 ? [plus] : d[k] < -0.35 ? [minus] : []));
  return words.length > 1 ? `${words.slice(0, -1).join(', ')} and ${words.at(-1)!}` : words[0] ?? 'one side';
}

/** A line for each fault of parts `a` and `b`, at its own place or at one of its images. */
function faultLines(told: JoinsTold, a: number, b: number, names: Readonly<Record<string, string>>): string[] {
  const ours = (x: { readonly part: number; readonly of: number }): boolean => (x.part === a && x.of === b) || (x.part === b && x.of === a);
  return told.added.flatMap(({ fault, also }) => {
    const here = ours(fault) ? fault : also.find(ours);
    if (!here) return [];
    const [long, wide, out] = fault.sizeFt;
    const part = partText(names, here.part), of = partText(names, here.of);
    const what = fault.kind === 'same-plane'
      ? `faces of ${part} and ${of} lie in one plane over each other, ${feetText(long)} by ${feetText(wide)}`
      : `${fault.kind === 'teeth' ? `${fault.count === 1 ? '1 tooth' : `${fault.count} teeth`} of` : 'a tongue of'} ${part} ${fault.count === 1 ? 'sticks' : 'stick'} out of ${of}, ${feetText(long)} long, ${feetText(wide)} wide, ${feetText(out)} high`;
    return [`- ${what}, at ${placeText(here.at)}`];
  });
}

/**
 * The two pictures: questions.joinPlace says where and from which sides; each is a render without perspective, `showFt` high, with colorParts [a, b] and the look `opts` has ('form' when
 * the call named none); questions.sideBySide puts them together. The text says the place, the sides, the colors, and the faults there (questions.joins on the whole ship, those of these two parts).
 */
export async function joinView(s: Session, join: JoinArgs, opts: RenderOptions): Promise<ToolResult> {
  const pair = s.pairNow(s.requireDoc('render_view'));
  const names: Readonly<Record<string, string>> = pair.companion.names;
  const place = questions.joinPlace(pair, join.a, join.b, join.at);
  const size = opts.size ?? 768;
  const high = Math.min(place.showFt, size / MIN_PX_PER_FT);
  const d = committedDesign(pair.design as never, pair.companion as never);
  const shots = place.from.map((from) => {
    const view: CustomView = {
      eye: [place.at[0] + from[0] * high, place.at[1] + from[1] * high, place.at[2] + from[2] * high],
      target: place.at,
      // Looked at from nearly straight above or below, the bow is up.
      up: Math.abs(from[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1],
      orthoHeight: high,
    };
    const shot = renderWithDescription(d, { ...opts, size, view, look: opts.look ?? 'form', colorParts: [join.a, join.b], state: { doors: 'stored', gear: 'stored', canUnlockDoors: true } });
    return { ...shot, side: sideText(from) };
  });
  const png = questions.sideBySide(shots.map((x) => ({ png: x.png, title: `From ${x.side}` })));
  const faults = faultLines(questions.joins(pair, null), join.a, join.b, names);
  const colors = shots[0]!.description.split('\n').find((l) => l.startsWith('Part colors:'));
  const text = [
    `The join of ${partText(names, join.a)} and ${partText(names, join.b)} at ${placeText(place.at)}, without perspective, each picture ${feetText(high)} high: left from ${shots[0]!.side}, right from ${shots[1]!.side}.`,
    ...(colors === undefined ? [] : [colors]),
    ...(faults.length ? ['Wrong at this join:', ...faults] : ['The join check finds nothing wrong at this join.']),
  ].join('\n');
  return { text, images: [{ png, description: text }] };
}
