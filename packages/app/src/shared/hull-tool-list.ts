// SPDX-License-Identifier: MIT
// The hull tools by hand, by edit name and the mode each works in ('both': object and edit mode alike): main's menu
// reads this list (it can't import the renderer's hull-tools.ts), the page's shelf, Shift+Space and right-click menus
// read it through hull-tools.ts. Each tool's name is TEXT.hullTools[op]. Plan 1b-2b adds the tools in turn: Subdivide
// first (Task 11), then Slice, Cut and Plates (Task 13), then Loop cut, Push-pull, Inset, Bevel and Bridge (Task 14), then
// Decimate, Shell, Deform, Array, Symmetrize and Fillet (Task 15), each working on whole parts.
// Smooth by angle (whole parts too) changes the shading only: it stands with Shading in the Object and Mesh menus, not
// among the tools that shape, so it is off the shelf and out of the menus' lists of hull tools.
// Bridge works in both modes so its panel stays open while edit mode moves to a second part for End B.

import { offered } from './detail-tools';

export type HullToolMode = 'object' | 'edit' | 'both';

/** Every hull tool there is or is being written. */
const ALL = Object.freeze([
  { op: 'subdivideParts', mode: 'object' },
  { op: 'slicePart', mode: 'both' },
  { op: 'cutPart', mode: 'object' },
  { op: 'addPlates', mode: 'object' },
  { op: 'loopCut', mode: 'edit' },
  { op: 'pushPull', mode: 'edit' },
  { op: 'inset', mode: 'edit' },
  { op: 'bevelEdges', mode: 'edit' },
  { op: 'knifeCut', mode: 'edit' },
  { op: 'bridge', mode: 'both' },
  { op: 'decimateParts', mode: 'object' },
  { op: 'shellPart', mode: 'object' },
  { op: 'deformPart', mode: 'object' },
  { op: 'arrayPart', mode: 'object' },
  { op: 'symmetrizePart', mode: 'object' },
  { op: 'filletParts', mode: 'object' },
  { op: 'conformToSurface', mode: 'both' },
  { op: 'smoothParts', mode: 'both', shading: true },
] as const satisfies readonly { op: string; mode: HullToolMode; shading?: true }[]);

/** The hull tools offered (detail-tools.ts). */
export const HULL_TOOL_LIST: readonly { readonly op: HullToolOp; readonly mode: HullToolMode; readonly shading?: true }[] = Object.freeze(ALL.filter((t) => offered(`hull.${t.op}`)));

/** The hull tools' edit names; hull-tools.ts checks them against core's EditOp. */
export type HullToolOp = (typeof ALL)[number]['op'];

/** Whether a tool listed for `mode` works in the view's mode `now`. */
export const worksIn = (mode: HullToolMode, now: 'object' | 'edit'): boolean => mode === 'both' || mode === now;

/** The hull tools that shape, of one mode, in the list's order: those of that mode and those of both. */
export function hullToolsOf(mode: 'object' | 'edit'): readonly { op: HullToolOp; mode: HullToolMode }[] {
  return HULL_TOOL_LIST.filter((t) => !t.shading && worksIn(t.mode, mode));
}
