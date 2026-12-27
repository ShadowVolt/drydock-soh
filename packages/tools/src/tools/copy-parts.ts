// SPDX-License-Identifier: MIT
// copy_parts: Claude's paste. It copies parts of the open design to a point: the core's pasteParts on a clip of the
// design's own parts (clipOf), moved so the clip's box center (clipCenter) lands on the point, as one undo step. Claude
// never reads the user's clipboard; the user's Copy and Paste in the app run the same core edit on the app's clip.
// The copies are parts of their own: never linked, with no names or live symmetry (the companion doesn't change).
//
// Prior art: the game's own Copy and Paste, and Blender's Copy and Paste Objects; here the place is given as a point.
import { clipCenter, clipOf, clipSheets, linesOn, pasteParts, translation, type Vec3 } from '@drydock-soh/core/api';
import { questions } from '../questions';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { partsText, withSets } from './things';

const NAME = 'copy_parts_to_point';
const FIELDS = {
  ids: { type: 'array', required: true, description: 'the parts to copy, by id', items: { type: 'integer' } },
  to: { type: 'array', required: true, description: "where the copies' box center goes, [x, y, z] in feet", items: { type: 'number' } },
  alone: { type: 'boolean', description: 'true to copy the parts named only, without what belongs to them' },
} as const;

/** The start of the core's note when a copy's tie to a part not copied was cleared (build/paste.ts pasteParts). */
const TIES_CLEARED = 'ties to parts not copied were cleared';

const num = (x: number): string => String(Math.round(x * 100) / 100);
const copyPartsTool: ToolDef = {
  name: NAME,
  description:
    'Copies parts of the open design to a point: the copies get new ids and their box center lands on `to`. ' +
    "A hull's panel lines and the rest of a station's, console's or turret's set come along (alone: true leaves them); lines shared with hulls not copied stay. ",
  more: "Ties among the copied parts (a void's door, say) follow the copies; ties to parts not copied are cleared. Copies of linked copies are parts of their own. A captain's berth or headlight bulb, of which the game allows one, takes the place of the design's own. The user's clipboard is never read.",
  inputSchema: objectSchema(FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const v = readInput(NAME, FIELDS, input);
    const to = v.to as unknown[];
    if (to.length !== 3 || !to.every((x) => typeof x === 'number' && Number.isFinite(x))) throw new ToolRefused(`${NAME}: to must be a point [x, y, z] of three numbers`);
    const doc = s.requireDoc(NAME);
    let clip, center: Vec3;
    let ids = v.ids as number[];
    const along: number[] = [];
    let left: number[] = [];
    try {
      if (v.alone !== true && ids.every((id) => questions.part(doc.design, id))) {
        const whole = withSets(doc.design, doc.companion, ids);
        const lines = linesOn(doc.design, doc.companion, whole);
        const all = [...new Set([...whole, ...lines.filter((x) => x.all).map((x) => x.part)])];
        along.push(...all.filter((id) => !ids.includes(id)));
        left = lines.filter((x) => !x.all && !all.includes(x.part)).map((x) => x.part);
        ids = all;
      }
      clip = clipOf(doc.design, ids);
      center = clipCenter(clip);
    } catch (e) {
      throw new ToolRefused(`${NAME}: ${e instanceof Error ? e.message : String(e)}`);
    }
    const [x, y, z] = to as [number, number, number];
    const edit = pasteParts(clip, translation([x - center[0], y - center[1], z - center[2]]), null, clipSheets(doc.design, doc.companion, ids));
    const n = questions.partTable(clip).id.length;
    const label = n === 1 ? 'Paste' : `Paste ${n} parts`;
    const r = await s.edit(label, [edit]);
    if (!r.changed?.length) return r;
    // The session's line for the step gives way to this tool's one line; the check's line goes too when it found
    // nothing new and resolved nothing. Any other line stays.
    const cleared = (r.warnings ?? []).some((w) => w.startsWith(TIES_CLEARED));
    const line = `Copied ${n === 1 ? '1 part' : `${n} parts`} to (${[x, y, z].map(num).join(', ')}): ${partsText(r.changed)}${cleared ? `; ${TIES_CLEARED}` : ''}.`
      + (along.length ? ` With what was named came ${partsText(along)}, which belong to it.` : '')
      + (left.length ? ` Not copied: the panel lines of ${partsText(left)}, one part with the lines of other hulls.` : '');
    const quiet = r.delta !== undefined && !r.delta.added.length && !r.delta.resolved.length;
    const rest = r.text.split('\n').filter((l) => !l.startsWith(`${label}: `) && !(quiet && l.startsWith('Check: ')));
    return { ...r, text: [line, ...rest].join('\n') };
  },
};

/** The copy tools. */
export const copyPartsTools: readonly ToolDef[] = Object.freeze([copyPartsTool]);
