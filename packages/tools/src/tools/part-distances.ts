// SPDX-License-Identifier: MIT
// measure's `apart`, the distance between two parts, and hull_volume's `by_part`. The words are see/section-words.ts'.
import type { Vec3 } from '@drydock-soh/core/api';
import { SohError } from '@drydock-soh/core-rs';
import { questions, type Pair } from '../questions';
import type { Session } from '../session';
import { ToolRefused, type JsonSchema } from '../tool';
import { apartText, volumesText } from './see/section-words';

const POINT: JsonSchema = { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 };
export const APART_SCHEMA: JsonSchema = {
  type: 'object',
  properties: { parts: { type: 'array', items: { type: 'integer' }, minItems: 2, maxItems: 2 }, at: POINT, from: POINT, to: POINT },
  required: ['parts'],
  additionalProperties: false,
};

/** Along a line from `from` to `to`, this many points, both ends among them. */
export const STATIONS = 9;

export interface ApartArgs { readonly a: number; readonly b: number; readonly points: readonly Vec3[] }

const no = (why: string): never => {
  throw new ToolRefused(`measure: apart ${why}`);
};

/** `apart` read. Refuses, naming measure, anything but two part ids with nothing more, one point `at`, or a line `from` and `to`. */
export function apartArgs(given: Record<string, unknown>): ApartArgs {
  const g = Object.fromEntries(Object.entries(given).filter(([, v]) => v !== undefined && v !== null));
  const known = Object.keys(APART_SCHEMA.properties!);
  for (const k of Object.keys(g)) if (!known.includes(k)) no(`has no field "${k}"; its fields are ${known.join(', ')}`);
  const { parts } = g;
  if (!Array.isArray(parts) || parts.length !== 2 || !parts.every((x) => Number.isInteger(x))) return no('needs parts, the ids of two parts: [12, 14]');
  const [a, b] = parts as [number, number];
  if (a === b) no(`is between two parts, and part ${a} is given twice`);
  const three = (k: string): Vec3 => {
    const v = g[k];
    return Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === 'number' && Number.isFinite(x)) ? (v as unknown as Vec3) : no(`${k} must be three numbers, [x, y, z] in feet`);
  };
  if ((g.from === undefined) !== (g.to === undefined)) no('needs both from and to for a line');
  if (g.at !== undefined && g.from !== undefined) no('takes one point, at, or a line, from and to, but not both');
  if (g.at !== undefined) return { a, b, points: [three('at')] };
  if (g.from === undefined) return { a, b, points: [] };
  const [from, to] = [three('from'), three('to')];
  const on = (i: number, k: 0 | 1 | 2): number => from[k] + ((to[k] - from[k]) * i) / (STATIONS - 1);
  return { a, b, points: Array.from({ length: STATIONS }, (_, i): Vec3 => [on(i, 0), on(i, 1), on(i, 2)]) };
}

/** What `ask` says of the open design; what the core refuses is `tool`'s refusal. */
function asked(s: Session, tool: string, ask: (on: Pair) => string): string {
  const { design, companion } = s.requireDoc(tool);
  try {
    return ask({ design, companion });
  } catch (e) {
    if (e instanceof SohError) throw new ToolRefused(`${tool}: ${e.message}`);
    throw e;
  }
}

/** What measure says of it: questions.apart in words. */
export function apartLines(s: Session, given: Record<string, unknown>): string {
  const { a, b, points } = apartArgs(given);
  return asked(s, 'measure', (on) => apartText(questions.apart(on, a, b, points), a, b, on.companion.names));
}

/** What hull_volume adds with by_part: questions.volumes in words, after the ship's own volume. */
export function volumeLines(s: Session): string {
  return asked(s, 'hull_volume', (on) => volumesText(questions.volumes(on, null), on.companion.names));
}
