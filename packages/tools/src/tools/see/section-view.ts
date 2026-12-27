// SPDX-License-Identifier: MIT
// render_view's `section`: the ship sliced at a plane, as a picture and in words. The core slices and draws (questions.sectionPicture); section-words.ts says it.
import type { PlaneAsk } from '@drydock-soh/core-rs';
import type { Vec3 } from '@drydock-soh/core/api';
import type { Session } from '../../session';
import { ToolRefused, type JsonSchema, type ToolResult } from '../../tool';

const POINT: JsonSchema = { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 };
export const SECTION_SCHEMA: JsonSchema = {
  type: 'object',
  properties: {
    x: { type: 'number' }, y: { type: 'number' }, z: { type: 'number' },
    point: POINT, normal: POINT,
    parts: { type: 'array', items: { type: 'integer' } },
    numbers: { type: 'boolean' },
    reference: { type: 'string' },
  },
  additionalProperties: false,
};

/** `section` read: its plane, the parts asked for (null: all), whether the outlines are wanted as numbers, and a reference's id. */
export interface SectionArgs {
  readonly plane: PlaneAsk;
  readonly parts: readonly number[] | null;
  readonly numbers: boolean;
  readonly reference: string | null;
}

const no = (why: string): never => {
  throw new ToolRefused(`render_view: section ${why}`);
};

export function sectionArgs(given: Record<string, unknown>): SectionArgs {
  const g = Object.fromEntries(Object.entries(given).filter(([, v]) => v !== undefined && v !== null));
  const known = Object.keys(SECTION_SCHEMA.properties!);
  for (const k of Object.keys(g)) if (!known.includes(k)) no(`has no field "${k}"; its fields are ${known.join(', ')}`);
  const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
  const three = (k: string): Vec3 => {
    const v = g[k];
    return Array.isArray(v) && v.length === 3 && v.every(finite) ? (v as unknown as Vec3) : no(`${k} must be three numbers, [x, y, z]`);
  };
  const axes = (['x', 'y', 'z'] as const).filter((k) => g[k] !== undefined);
  let plane: PlaneAsk;
  if (axes.length === 1 && g.point === undefined && g.normal === undefined) {
    const at = g[axes[0]!];
    if (!finite(at)) no(`${axes[0]!} must be a number of feet`);
    const on = (n: number): Vec3 => [axes[0] === 'x' ? n : 0, axes[0] === 'y' ? n : 0, axes[0] === 'z' ? n : 0];
    plane = { at: on(at as number), normal: on(1) };
  } else if (axes.length === 0 && g.point !== undefined && g.normal !== undefined) plane = { at: three('point'), normal: three('normal') };
  else plane = no('is at one of x, y and z, in feet, or at a point with a normal');
  if (g.parts !== undefined && !(Array.isArray(g.parts) && g.parts.length > 0 && g.parts.every((x) => Number.isInteger(x)))) no('parts must be a list of part ids');
  if (g.numbers !== undefined && typeof g.numbers !== 'boolean') no('numbers must be true or false');
  if (g.reference !== undefined && typeof g.reference !== 'string') no("reference must be a reference picture's id, like ref-1");
  return { plane, parts: (g.parts as number[] | undefined) ?? null, numbers: g.numbers === true, reference: (g.reference as string | undefined) ?? null };
}

/** The section as render_view answers it: one picture `size` pixels a side, and sectionText. The reference is read with reference-lay.ts `laidPicture`. */
export async function sectionView(s: Session, args: SectionArgs, size: number): Promise<ToolResult> {
  void [s, args, size];
  throw new ToolRefused('render_view: not built yet: sections');
}
