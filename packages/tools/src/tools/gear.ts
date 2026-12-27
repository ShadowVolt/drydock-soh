// SPDX-License-Identifier: MIT
// Claude's tools for landing gear that folds. The edits (make_gear, set_gear_motion, take_out_gear, put_back_gear,
// set_gear_step, mirror_gear) are made from the core's registry (edits.ts) and take their words from here; this file
// adds what a caller needs round them: what a gear is made of and where its pieces stand (gear_info), what make_gear
// would do (gear_defaults), and the hinge line that edges name (gear_hinge).
//
// Prior art: Onshape's revolute mate picked on an edge; glTF's node tree, a piece's place being its parent's times its
// own.
import { applyPoint, gearDefaults, gearHinge, gearInfo, gearPose, type EditOp, type GearInfo, type GearPose, type MeshElements, type Vec3 } from '@drydock-soh/core/api';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { pairOf } from './room-tool';

const num = (x: number, places = 2): string => String(Math.round(x * 10 ** places) / 10 ** places || 0);
const point = (p: Vec3): string => `[${p.map((x) => num(x)).join(', ')}]`;
/** A place, a way and a hinge's direction as they are given back to make_gear and set_gear_motion: a direction is off by less than a thousandth of a degree. */
const place = (p: Vec3): string => `[${p.map((x) => num(x, 4)).join(', ')}]`;
const direction = (p: Vec3): string => `[${p.map((x) => num(x, 6)).join(', ')}]`;
const span = ([a, b]: readonly [number, number]): string => `${num(a, 4)} to ${num(b, 4)}`;
const mb = (bytes: number): string => `${num(bytes / 1_000_000)} MB`;
const sizes = (list: GearInfo['sizes']): string => list.map((s) => `${s.between.length} steps between ${mb(s.bytes)}`).join(', ');

/** The words of the gear edits, in place of the core's one line: the description, and what tool_help adds. */
export const GEAR_EDIT_TEXTS: Partial<Record<EditOp, { readonly description: string; readonly more: string }>> = {
  makeGear: {
    description:
      'Makes Mesh and Hull parts into one landing gear that folds, a piece each. Call preview_gear first for the cost, and find_hinge_line for the point and direction of a hinge. ' +
      'In spec, a piece is named by the id of its part, and every move is given as the gear stands landed, even for a part modeled flying (say modeled: "flying" for it). Then read gear_info to see that each piece ends where you meant.',
    more:
      'Time runs from 0, landed, to 1, flying. A move has go [start, end]; a cover that opens and shuts again has back [start, end] too. "on" makes a piece ride on another. ' +
      'Wrong: a piece named by a number that is no picked part; moves placed where the flying pose has the piece; a hinge axis pointing the wrong way, which turns the piece the opposite way (give the negated axis, not a negative angle); a back that starts before go ends. ' +
      'Hull parts that become gear are no hull any more, so hull volume goes down. Rooms, seats and stations inside them do not move.',
  },
  setGearMotion: {
    description:
      'Changes how landing gear folds. A piece is named by its key from gear_info, not by a part id. A piece you name keeps every setting you leave out, but "moves" replaces its whole list, so give all of them.',
    more:
      'Wrong: a part id as "piece"; sending one new move for a piece that has two, which drops the other; leaving a key in "leave" that another piece rides on. Steps the user modeled stay as they are and may no longer fit the motion. A cover that stays open keeps doing so when you give its moves anew: staysOpen: false shuts it. "modeled" alone moves nothing; it says which pose stays when the moves change next.',
  },
  takeOutGear: {
    description:
      "Takes the landed pieces ('pieces'), or one step, out of landing gear as Mesh parts that every modeling tool works on. The gear cannot be finalized until put_back_gear.",
    more: 'Wrong: changing the gear part itself to reshape a piece; calling it again while something of this gear is out; forgetting to put the parts back.',
  },
  putBackGear: {
    description:
      'Puts what was taken out of landing gear back as it is now and makes the steps again. "add" takes further Mesh or Hull parts into the gear, each a new piece, modeled landed and without moves.',
    more: 'Wrong: naming in "add" a part that was taken out of this gear (it goes back by itself). A piece whose parts were all deleted is gone, and what rode on it rides on what it rode on. Parts in "add" can go in with nothing out, but not while a step is out. Moving a piece does not move its hinge: set_gear_motion does.',
  },
  setGearStep: {
    description: "Has Drydock make one stored step of landing gear again ('made'), or leaves it without faces ('empty'). State 1 to 9 is a step, 10 the flying pose.",
    more: "Wrong: 'made' on a step the user modeled by hand without their word, as their work on it is lost.",
  },
  mirrorGear: {
    description: 'Makes the same landing gear on the other side of the ship, a part of its own. Used again after a change, it brings that one up to date and keeps its id.',
    more: 'Wrong: duplicating the gear and mirroring the copy instead, which ties nothing; mirroring a gear that already stands on both sides.',
  },
};

const ID = { type: 'integer', required: true, description: 'the landing gear part id' } as const;

/** The box round each piece, landed and at each pose given: one line a piece. */
function boxes(s: Session, id: number, starts: readonly number[], poses: readonly (readonly [string, GearPose])[]): string[] {
  const t = questions.topology(pairOf(s, 'gear_info').design, id, 0);
  if (!t) return [];
  const faces = t.faceStarts.length - 1;
  return starts.map((first, i) => {
    const end = starts[i + 1] ?? faces;
    const points: Vec3[] = [];
    for (let at = t.faceStarts[first]!; at < t.faceStarts[end]!; at++) {
      const p = t.faceIds[at]! * 3;
      points.push([t.points[p]!, t.points[p + 1]!, t.points[p + 2]!]);
    }
    const box = (list: readonly Vec3[]): string => {
      // One by one: a piece may have more corners than a call takes arguments.
      const of = (f: (a: number, b: number) => number): Vec3 => list.reduce<Vec3>((m, p) => [f(m[0], p[0]), f(m[1], p[1]), f(m[2], p[2])], list[0] ?? [0, 0, 0]);
      return `${point(of(Math.min))} to ${point(of(Math.max))}`;
    };
    const posed = poses.map(([word, pose]) => `; ${word} ${box(points.map((p) => applyPoint(pose.matrices[i]!, p)))}`);
    return `  piece ${i + 1} box landed ${box(points)}${posed.join('')}`;
  });
}

const INFO_FIELDS = {
  id: ID,
  at: { type: 'number', description: 'also give each piece its box at this time, from 0 landed to 1 flying' },
} as const;

const infoTool: ToolDef = {
  name: 'gear_info',
  description:
    "What a landing gear is made of and how it folds: each piece with its key, what it rides on, its moves and the box round it landed and flying; whose each stored state is; the size by number of steps; the lowest points. Read it after every change to a gear's motion. Changes nothing.",
  inputSchema: objectSchema(INFO_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { id, at } = readInput('gear_info', INFO_FIELDS, input);
    if (at !== undefined && (at < 0 || at > 1)) throw new ToolRefused('gear_info: at is from 0 (landed) to 1 (flying)');
    const { design, companion } = pairOf(s, 'gear_info');
    const info = gearInfo(design, companion, id);
    const f = info.folding;
    const lines = [info.recorded ? `Gear ${id}: ${f.pieces.length} pieces.` : `Gear ${id} has no record: it is one piece and its states are the user's. set_gear_motion makes it gear that folds.`];
    f.pieces.forEach((p, i) => {
      const rides = p.on === undefined ? '' : `, rides on key ${p.on}`;
      lines.push(`- piece ${i + 1}, key ${p.key}${p.name ? ` "${p.name}"` : ''}: ${p.faces} stored faces${rides}${p.modeled ? ', modeled flying' : ''}${p.moves.length ? '' : ', no moves'}`);
      const guess = info.hinges[i];
      if (!p.moves.length && guess) lines.push(`    a hinge could start at ${place(guess.at)}, axis ${direction(guess.axis)}`);
      for (const m of p.moves) {
        const how = m.kind === 'hinge' ? `hinge at ${place(m.at)}, axis ${direction(m.axis)}, ${num(m.angleDeg, 4)} degrees` : `slide by ${place(m.by)} ft`;
        lines.push(`    ${how}, go ${span(m.go)}${m.back ? `, back ${span(m.back)}` : ''}${m.opens ? `, a cover that stays open (opens ${span(m.opens)})` : ''}`);
      }
    });
    if (info.recorded && !f.out?.length) {
      const poses: [string, GearPose][] = [['flying', gearPose(design, companion, id, 1)]];
      if (at !== undefined) poses.push([`at ${num(at)}`, gearPose(design, companion, id, at)]);
      // The flying boxes are the motion's: where the user made the flying pose by hand, the game draws that one.
      const own = info.states.some((x) => x.state === 10 && x.of === 'yours');
      lines.push(own ? "Boxes, ft (flying is where the motion ends; the flying state is the user's own and may stand elsewhere):" : 'Boxes, ft:', ...boxes(s, id, info.starts, poses));
    }
    lines.push(`States (0 landed, 10 flying): ${info.states.map((x) => `${x.state} ${x.of}${x.differs ? ' (changed elsewhere)' : ''}`).join(', ')}.`);
    lines.push(`Size ${mb(info.bytes)}. By number of steps: ${sizes(info.sizes)}.`);
    const low = (v: number | null): string => (v === null ? 'no faces' : `${num(v)} ft`);
    lines.push(`Lowest point: landed ${low(info.lowestLanded)}, flying ${low(info.lowestFlying)}.`);
    for (const k of info.skipped) lines.push(`Move ${k.index + 1} of the piece with key ${k.piece} is over between two stored steps, so it is never seen under way.`);
    if (f.out?.length) lines.push(`Taken out: ${f.out.map((o) => `part ${o.part} (${'piece' in o ? `piece key ${o.piece}` : `step ${o.step}`})`).join(', ')}. put_back_gear puts them back.`);
    if (f.twin) lines.push(`mirror_gear keeps gear ${f.twin.part} as its other side (${f.twin.axis} = ${num(f.twin.at)}).`);
    return { text: lines.join('\n') };
  },
};

const DEFAULTS_FIELDS = {
  ids: { type: 'array', required: true, items: { type: 'integer', minimum: 0 }, description: 'the Mesh and Hull parts that would be the pieces, in order' },
} as const;

const defaultsTool: ToolDef = {
  name: 'preview_gear',
  description:
    'What make_gear would do with these parts, before it does: the panel lines that go with each, where a hinge would start, the hull volume before and after, what stands inside them and does not move, and the size by number of steps. It refuses what make_gear refuses. Changes nothing.',
  inputSchema: objectSchema(DEFAULTS_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { ids } = readInput('preview_gear', DEFAULTS_FIELDS, input);
    const { design, companion } = pairOf(s, 'preview_gear');
    const d = gearDefaults(design, companion, ids as number[]);
    const lines = d.picks.map((p) => `- part ${p.part}${p.lines.length ? `, with panel lines and decals ${p.lines.join(', ')}` : ''}${p.hinge ? `; a hinge could start at ${place(p.hinge.at)}, axis ${direction(p.hinge.axis)}` : ''}`);
    const volume = (v: number | null): string => (v === null ? 'not measured' : `${v.toLocaleString('en-US')} m³`);
    lines.push(`Hull volume: ${volume(d.volumeBefore)} now, ${volume(d.volumeAfter)} after.`);
    if (d.standing.length) lines.push(`Inside these parts and not moving with them: parts ${d.standing.join(', ')}.`);
    if (d.unlinked.length) lines.push(`Linked copies or symmetry end on parts ${d.unlinked.join(', ')}.`);
    lines.push(`Size by number of steps: ${sizes(d.sizes)}.`);
    lines.push('The game pads gear by 2 ft on every side, so it blocks more than its shape; height and blocking change at once while the picture still moves.');
    return { text: lines.join('\n') };
  },
};

const HINGE_FIELDS = {
  part: { type: 'integer', required: true, description: 'the gear or turret, or before make_gear the part that will be the piece' },
  edges: { type: 'array', items: { type: 'object' }, description: 'edges of the landed shape of gear, each { a: [x,y,z], b: [x,y,z] } or { near: [x,y,z] }: one edge, or all the edges round a round end' },
  points: { type: 'array', items: { type: 'array', items: { type: 'number' } }, description: 'or two corners [x,y,z] the line goes through' },
} as const;

const hingeTool: ToolDef = {
  name: 'find_hinge_line',
  description:
    'The point and direction of a hinge line, for a hinge in make_gear or set_gear_motion, or an axis of a turret (set_turret), along edges of its base or gun: along one edge, through two corners, or through the middle of a round end. Give edges or points, not both. Changes nothing.',
  inputSchema: objectSchema(HINGE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { part, edges, points } = readInput('find_hinge_line', HINGE_FIELDS, input);
    if ((edges === undefined) === (points === undefined)) throw new ToolRefused('find_hinge_line: give edges or points, one of the two');
    const { design } = pairOf(s, 'find_hinge_line');
    const h = gearHinge(design, part, (edges ? { edges } : { points }) as unknown as MeshElements);
    return { text: `at ${place(h.at)}, axis ${direction(h.axis)}. A turn about it is counterclockwise seen from the end the axis points to; negate the axis to turn the other way.` };
  },
};

export const gearTools: readonly ToolDef[] = Object.freeze([infoTool, defaultsTool, hingeTool]);
