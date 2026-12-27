// SPDX-License-Identifier: MIT
// measure's `apart`, the distance between two parts, and hull_volume's `by_part`. The words are see/section-words.ts'.
import type { Vec3 } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { ToolRefused, type JsonSchema } from '../tool';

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

/** `apart` read. Refuses, naming measure, anything but two part ids with nothing more, one point `at`, or a line `from` and `to`. */
export function apartArgs(given: Record<string, unknown>): ApartArgs {
  void given;
  throw new ToolRefused('measure: not built yet: the distance between two parts');
}

/** What measure says of it: questions.apart in words. */
export function apartLines(s: Session, given: Record<string, unknown>): string {
  void s;
  return String(apartArgs(given));
}

/** What hull_volume adds with by_part: questions.volumes in words, after the ship's own volume. */
export function volumeLines(s: Session): string {
  void s;
  throw new ToolRefused('hull_volume: not built yet: volume by part');
}
