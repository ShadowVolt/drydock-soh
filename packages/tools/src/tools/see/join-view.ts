// SPDX-License-Identifier: MIT
// render_view's `join`: where two parts meet, seen close from either side, the two in different colors. One picture of two, side by side.
import type { RenderOptions, Vec3 } from '@drydock-soh/core/api';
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

/**
 * The two pictures: questions.joinPlace says where and from which sides; each is a render without perspective, `showFt` high, with colorParts [a, b] and the look `opts` has ('form' when
 * the call named none); questions.sideBySide puts them together. The text says the place, the sides, the colors, and the faults there (questions.joins on the whole ship, those of these two parts).
 */
export async function joinView(s: Session, join: JoinArgs, opts: RenderOptions): Promise<ToolResult> {
  void [s, join, opts];
  throw new ToolRefused('render_view: not built yet: pictures of a join');
}
