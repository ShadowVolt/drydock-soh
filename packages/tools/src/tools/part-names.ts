// SPDX-License-Identifier: MIT
// name_part: Claude's rename of a part, the one the user has in the app's part list: a display name kept in the
// design's companion file, shown by list_parts and get_part. The game's group field is not touched. A companion edit,
// as the interior tools' are (companionTool).
//
// Prior art: Blender's object names, renamed in the Outliner (F2); here the name is Drydock's alone.
import { setPartName } from '@drydock-soh/core/api';
import type { ToolDef } from '../tool';
import { companionTool } from './companion-tool';

const namePartTool = companionTool(
  'name_part',
  "Gives a part a display name, shown by list_parts, get_part and the app's part list; the game's group field is not changed. 1 to 64 characters, no line break, trimmed. A name left out, null or only spaces takes the part's name away.",
  {
    id: { type: 'integer', required: true, description: 'the part, by id' },
    name: { type: 'string', schema: { anyOf: [{ type: 'string' }, { type: 'null' }] }, description: "the part's name; null or left out to take its name away" },
  },
  (v) => setPartName(v.id as number, (v.name as string | undefined) ?? null),
  { oneLine: true },
);

/** The part name tools. */
export const partNameTools: readonly ToolDef[] = Object.freeze([namePartTool]);
