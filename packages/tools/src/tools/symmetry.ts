// SPDX-License-Identifier: MIT
// set_live_symmetry: Claude's switch for a part's live symmetry, the one the user has in the app's header. The plane
// comes from api.livePlaneFor, the app's own rule. A part whose halves differ is refused unless make_symmetric is
// given, which rebuilds it from the kept half and turns the switch on as one undo step, as the app's "Make symmetric
// now" does; Claude has no "turn on anyway", since the next edit would drop the far half's own shape.
//
// Prior art: Blender's Mirror modifier with Clipping, added to an object, and its Symmetrize, which makes the halves
// match first.
import { partTypeName, setLiveSymmetry, symmetrizePart } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { halfName, liveSymmetryFeet, planeFeet } from '../live-mirror';
import { questions } from '../questions';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

const NAME = 'set_live_symmetry';
const AXES = ['x', 'y', 'z'] as const;
type Axis = (typeof AXES)[number];
/** make_symmetric's undo step, named as the app's own Symmetrize names it (TEXT.symmetry.makeSymmetricStep). */
const MAKE_SYMMETRIC = 'Symmetrize';

const FIELDS = {
  part: { type: 'integer', required: true, description: 'the Hull or Mesh part, by id' },
  on: { type: 'boolean', required: true, description: 'true turns live symmetry on, false turns it off' },
  axis: { type: 'string', description: "the axis the plane is square to: 'x' (the default, port and starboard), 'y' or 'z'", schema: { type: 'string', enum: [...AXES] } },
  make_symmetric: { type: 'boolean', description: 'true rebuilds a part whose halves differ from its kept half first, in the same undo step' },
} as const;

/** The tool's own words for a refusal from core or the session. */
const refused = (e: unknown): never => {
  if (e instanceof ToolRefused) throw e;
  throw new ToolRefused(`${NAME}: ${e instanceof Error ? e.message : String(e)}`);
};

const setLiveSymmetryTool: ToolDef = {
  name: NAME,
  description:
    "Turns live symmetry on or off for a Hull or Mesh part, as the switch in the app's header does. While it is on, every edit to the part's shape " +
    'rebuilds the far half from the kept half, and elements named on the far half act on their mirror. The plane goes where the app puts it: ' +
    "on the ship's centerline when the part crosses it, else through the middle of the part on that axis; the kept half is the larger one. " +
    'A part whose halves differ is refused unless make_symmetric is true.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const v = readInput(NAME, FIELDS, input);
    const doc = s.requireDoc(NAME);
    const axis = (v.axis ?? 'x') as Axis;
    if (!AXES.includes(axis)) throw new ToolRefused(`${NAME}: axis must be 'x', 'y' or 'z'`);
    const id = v.part;
    if (v.make_symmetric === true && !v.on) throw new ToolRefused(`${NAME}: make_symmetric goes with on: true`);
    const part = questions.part(doc.design, id);
    if (!part) throw new ToolRefused(`${NAME}: the design has no part ${id}`);
    const type = partTypeName(part.type);
    if (type !== 'Hull' && type !== 'Mesh') throw new ToolRefused(`${NAME}: part ${id} is a ${type}; live symmetry works on Hull and Mesh parts only`);

    if (!v.on) {
      if (!Object.hasOwn(doc.companion.symmetry, String(id))) return { text: `Part ${id} has no live symmetry, so nothing changed.` };
      const r = await s.companionEdit(setLiveSymmetry(id, null)).catch(refused);
      return { ...r, text: `Live symmetry is off for part ${id}.` };
    }

    const { plane, mirrored } = questions.symmetryPlane(doc.design, id, axis);
    const on = setLiveSymmetry(id, plane);
    if (mirrored) {
      const was = doc.companion;
      const r = await s.companionEdit(on).catch(refused);
      const said = doc.companion === was ? 'was already on' : 'is on';
      return { ...r, text: `Live symmetry ${said} for part ${id}: ${liveSymmetryFeet(plane)}.` };
    }
    if (v.make_symmetric !== true) {
      throw new ToolRefused(
        `${NAME}: part ${id}'s halves differ about ${planeFeet(plane)}; give make_symmetric: true to rebuild it from the ${halfName(plane, plane.keep)} half first`,
      );
    }
    const r = await s.edit(MAKE_SYMMETRIC, [symmetrizePart(id, plane)], { companion: on }).catch(refused);
    // The session reports the step on a line of its own that starts with the step's name. This tool's first line
    // takes its place; every other line (a lead the session puts before it, the check's lines after it) stays.
    const lines = r.text.split('\n');
    const own = lines.findIndex((l) => l.startsWith(`${MAKE_SYMMETRIC}: `));
    const rest = own < 0 ? lines : lines.filter((_, k) => k !== own);
    return { ...r, text: [`Made part ${id} symmetric from its ${halfName(plane, plane.keep)} half; live symmetry is on: ${liveSymmetryFeet(plane)}.`, ...rest].join('\n') };
  },
};

/** The live symmetry tools. */
export const symmetryTools: readonly ToolDef[] = Object.freeze([setLiveSymmetryTool]);
