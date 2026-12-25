// SPDX-License-Identifier: MIT
// File › Import's choices without the DOM: the defaults by format, the core options they make with the file's origin
// on the 3D cursor, and the size line from the preview's box. Prior art: Blender's File › Import (Wavefront OBJ, glTF
// 2.0, STL) with its scale and up axis options; core's own previewImport report.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';

/** The length one unit in the file stands for. */
export type ImportUnit = 'm' | 'cm' | 'mm' | 'ft' | 'in';

/** Feet per file unit, for core's unitsToFeet. */
export const IMPORT_UNITS: Readonly<Record<ImportUnit, number>> = Object.freeze({
  m: FEET_PER_METER,
  cm: FEET_PER_METER / 100,
  mm: FEET_PER_METER / 1000,
  ft: 1,
  in: 1 / 12,
});

/** What the import panel's rows choose. */
export interface ImportChoice {
  readonly unit: ImportUnit;
  readonly upAxis: 'y' | 'z';
  readonly target: 'hull' | 'mesh';
  readonly orient: 'keep' | 'outward' | 'file';
  /** One part per connected piece (core's splitComponents). */
  readonly split: boolean;
}

/**
 * The choices a file starts with: meters; Y up for OBJ and glTF (glTF's own axis, and Blender's OBJ export), Z up for
 * STL; the part type `type` (Hull when left out; the page passes the type the next shape is added as,
 * new-part-choice.ts); the file's winding kept; one part.
 */
export function importDefaults(format: api.MeshFormat, type: 'Hull' | 'Mesh' = 'Hull'): ImportChoice {
  return {
    unit: 'm',
    upAxis: format === 'stl' ? 'z' : 'y',
    target: type === 'Hull' ? 'hull' : 'mesh',
    orient: 'keep',
    split: false,
  };
}

/** Core's options for the choices, with the file's origin at `at` (the 3D cursor, feet). */
export function importOptions(format: api.MeshFormat, c: ImportChoice, at: api.Vec3): api.ImportOptions {
  return {
    format,
    unitsToFeet: IMPORT_UNITS[c.unit],
    upAxis: c.upAxis,
    target: c.target,
    orient: c.orient,
    splitComponents: c.split,
    offset: [at[0], at[1], at[2]],
  };
}

/** A box in feet. */
export interface Box {
  readonly min: api.Vec3;
  readonly max: api.Vec3;
}

/** The box round a preview's drawn parts (three numbers a corner), or null when they draw nothing. */
export function previewBox(parts: readonly { readonly positions: Float32Array }[]): Box | null {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const p of parts) {
    const a = p.positions;
    for (let i = 0; i + 2 < a.length; i += 3) {
      for (let k = 0; k < 3; k++) {
        const v = a[i + k]!;
        if (v < min[k]!) min[k] = v;
        if (v > max[k]!) max[k] = v;
      }
    }
  }
  return min[0] === Infinity ? null : { min: min as unknown as api.Vec3, max: max as unknown as api.Vec3 };
}

/** Each display unit's smaller one, for a model under 1 of it on every side, and how many of it make one. */
const SMALLER: Readonly<Record<Units, { unit: string; per: number }>> = { m: { unit: 'cm', per: 100 }, ft: { unit: 'in', per: 12 } };

/**
 * The size line: the box's width (x) by length (y) by height (z) in the window's unit, or in its smaller one (cm, in)
 * when every side is under 1, so a model at the wrong scale reads plainly; at most two decimals.
 */
export function sizeText(box: Box, u: Units): string {
  const sides = [0, 1, 2].map((k) => (u === 'm' ? (box.max[k]! - box.min[k]!) / FEET_PER_METER : box.max[k]! - box.min[k]!));
  const small = sides.every((s) => s < 1);
  const shown = small ? sides.map((s) => s * SMALLER[u].per) : sides;
  const word = (n: number): string => String(Number(n.toFixed(2)));
  return TEXT.importer.size(word(shown[0]!), word(shown[1]!), word(shown[2]!), small ? SMALLER[u].unit : u);
}
