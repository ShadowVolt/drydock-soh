// SPDX-License-Identifier: MIT
// unlink_part: Claude's Unlink, the one the user has in the app's Object menu: a linked copy (duplicate_linked) leaves
// its group and is edited on its own from then on. A companion edit, as the interior tools' are (companionTool).
//
// Prior art: Blender's Make Single User, which gives an object its own copy of a mesh it shared.
import { unlinkPart } from '@drydock-soh/core/api';
import type { ToolDef } from '../tool';
import { companionTool } from './companion-tool';

const unlinkTool = companionTool(
  'unlink_part',
  "Takes a linked copy (made by duplicate_linked, or array_part with linked: true) out of its group: it keeps its shape, and edits to it or to the other copies no longer change both. A group left with one part ends. Refused for a part that isn't a linked copy.",
  { part: { type: 'integer', required: true, description: 'the linked copy, by part id' } },
  (v) => unlinkPart(v.part as number),
);

/** The linked copy tools (duplicate_linked is the edit's own tool, edits.ts). */
export const linkTools: readonly ToolDef[] = Object.freeze([unlinkTool]);
