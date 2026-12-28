// SPDX-License-Identifier: MIT
// Tools with a name of their own for what is an option of another tool: a name is often all that is read of a tool, and an
// option of one is then never found. Each hands its input to the tool that has the option, which does the work and says
// what is wrong with it; only the name a refusal opens with is this tool's.
import { objectSchema, readInput, type ToolDef } from '../tool';
import type { Session } from '../session';
import { editTools } from './edits';
import { inspectTools } from './inspect';
import { referenceTools } from './references';
import { seeTools } from './see';

type Fields = Parameters<typeof objectSchema>[0];

const POINT = { type: 'array', items: { type: 'number' } } as const;
const TWO = { type: 'array', required: true, items: { type: 'integer' }, description: 'the two part ids' } as const;
const SIZE = { type: 'integer', description: "the picture's size in pixels" } as const;
const SHOW = { type: 'boolean', description: 'false, with save: the picture is only saved and not sent back' } as const;
const SAVE = { type: 'string', description: "a .png file to write it to as well, relative to the design's folder" } as const;

/** The tool `name`, reading `fields` and calling `under` of `family` with what `to` makes of them. */
function thin<F extends Fields>(name: string, description: string, fields: F, family: readonly ToolDef[], under: string, to: (v: ReturnType<typeof readInput<F>>) => object, prefix = `${under}: `): ToolDef {
  const base = family.find((t) => t.name === under)!;
  return {
    name,
    description,
    inputSchema: objectSchema(fields),
    async handler(s: Session, input) {
      const given = to(readInput(name, fields, input));
      try {
        return await base.handler(s, JSON.parse(JSON.stringify(given)));
      } catch (e) {
        if (!(e instanceof Error)) throw e;
        // The same error with other words: its class says what kind of refusal it is (the app leaves its own note out for one).
        e.message = e.message.replace(prefix, `${name}: `).replace(`${under}: `, `${name}: `);
        throw e;
      }
    },
  };
}

export const thinTools: readonly ToolDef[] = Object.freeze([
  thin(
    'see_section',
    'Draws the ship cut through at one station, and says the gaps, depths and heights between the parts there, in feet. Give one of x, y and z, or point and normal.',
    {
      x: { type: 'number', description: 'cut at this x, seen from starboard' },
      y: { type: 'number', description: 'cut at this y, seen from astern' },
      z: { type: 'number', description: 'cut at this z, seen from above' },
      point: { type: 'array', items: { type: 'number' }, schema: POINT, description: 'a point of a slanting cut' },
      normal: { type: 'array', items: { type: 'number' }, schema: POINT, description: 'its normal' },
      parts: { type: 'array', items: { type: 'integer' }, description: 'these parts alone' },
      numbers: { type: 'boolean', description: 'true for the outlines as points too' },
      reference: { type: 'string', description: "a reference picture's id, its outline drawn in" },
      size: SIZE,
      save: SAVE,
      show: SHOW,
    },
    seeTools,
    'render_view',
    ({ size, save, show, ...section }) => ({ section, size, save, show }),
    'render_view: section ',
  ),
  thin(
    'see_join',
    'Draws where two parts meet, close from both sides, and says what is wrong there.',
    {
      parts: TWO,
      at: { type: 'array', items: { type: 'number' }, description: '[x, y, z] near the spot; found when left out' },
      height_ft: { type: 'number', description: 'how many feet high each picture is, 1 to 5000, for a wider look' },
      look: { type: 'string', description: 'as in render_view' },
      size: SIZE,
      save: SAVE,
      show: SHOW,
    },
    seeTools,
    'render_view',
    ({ parts, at, height_ft, look, size, save, show }) => ({ join: { parts, at, height_ft }, look, size, save, show }),
    'render_view: join ',
  ),
  thin(
    'see_before_after',
    'Draws the ship before the last change beside the ship now, from one camera.',
    {
      view: { type: 'string', description: 'as in render_view' },
      camera: { type: 'object', description: 'as in render_view' },
      camera_name: { type: 'string', description: 'a camera kept by render_view' },
      look: { type: 'string', description: 'as in render_view' },
      size: SIZE,
      save: SAVE,
      show: SHOW,
    },
    seeTools,
    'render_view',
    (v) => ({ ...v, before_after: true }),
  ),
  thin(
    'see_loft_sections',
    "Draws a loft's section profiles, points numbered, before anything is made.",
    { spec: { type: 'object', required: true, description: 'the spec add_section_loft takes; along an axis, [u, v] is [y, z] for x, [z, x] for y, [x, y] for z' } },
    editTools,
    'add_section_loft',
    ({ spec }) => ({ spec, preview: true }),
  ),
  thin(
    'see_beside_reference',
    'Draws a reference picture and the ship beside it, from the same side at the same scale: for what an outline score cannot judge.',
    { id: { type: 'string', required: true, description: "the reference's id, from list_references" }, size: SIZE },
    referenceTools,
    'read_reference',
    (v) => ({ ...v, beside: true }),
  ),
  thin(
    'measure_between_parts',
    'Says the gap between two parts or how deep one lies in the other, and which stands out, where nearest, at a point or along a line.',
    {
      parts: TWO,
      at: { type: 'array', items: { type: 'number' }, description: 'at this point [x, y, z]' },
      from: { type: 'array', items: { type: 'number' }, description: 'or along a line from here' },
      to: { type: 'array', items: { type: 'number' }, description: 'to here' },
    },
    inspectTools,
    'measure',
    (apart) => ({ apart }),
    'measure: apart ',
  ),
  thin(
    'unite_parts',
    'Makes two parts one skin (boolean union): the faces inside go, the second part is deleted, and the seam can then be rounded.',
    { id: { type: 'integer', required: true, description: 'the part kept' }, with: { type: 'integer', required: true, description: 'the part joined into it' } },
    editTools,
    'cut_part',
    ({ id, with: other }) => ({ id, cutter: { part: other }, opts: { mode: 'union' } }),
  ),
  thin(
    'replace_loft',
    'Lofts a part again from new sections: it keeps its id, name, twin, group and cuts.',
    {
      part: { type: 'integer', required: true, description: 'the Hull or Mesh part' },
      spec: { type: 'object', required: true, description: 'the spec add_section_loft takes; along an axis, [u, v] is [y, z] for x, [z, x] for y, [x, y] for z' },
      clear_cuts: { type: 'boolean', description: 'true to drop its cuts' },
    },
    editTools,
    'add_section_loft',
    ({ part, spec, clear_cuts }) => ({ spec, opts: { replace: part, clearCuts: clear_cuts } }),
  ),
]);
