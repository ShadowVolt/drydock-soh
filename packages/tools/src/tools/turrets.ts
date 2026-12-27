// SPDX-License-Identifier: MIT
// Claude's tools for turrets: make one, set where it turns and who mans it, take a piece out or put one in, and ask where
// it can shoot. The edits are the core's (api/turret.ts), whose own one-edit tools aren't listed (edits.ts); these take
// their schemas from the core and add what a caller needs round them. Angles are in degrees here.
import {
  changedTurretPoints, EDIT_DOCS, LANDED_STATE, makeTurret, partReference, setTurretGunner, setTurretPoints, sweepPose, takeOutTurretPiece, turretDefaults, turretInfo, turretPose,
  turretSweep, useAsTurretPiece, clearTurretFrames,
  type Design, type DesignState, type Edit, type MakeTurretOptions, type TurretGunnerChange, type TurretInfo, type TurretPoints, type TurretPointsChange, type TurretSweep, type Vec3,
} from '@drydock-soh/core/api';
import { questions } from '../questions';
import type { Session } from '../session';
import { otherWork } from './preview';
import { objectSchema, readInput, ToolRefused, withoutExtensions, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { pairOf } from './room-tool';

const num = (x: number): string => String(Math.round(x * 100) / 100);
const point = (p: Vec3): string => `[${p.map(num).join(', ')}]`;
const deg = (rad: number): number => Math.round((rad * 180) / Math.PI);
const percent = (share: number): string => (share > 0 && share < 0.01 ? 'under 1%' : `${Math.round(share * 100)}%`);

/** The ship's side nearest to a direction, in words. */
function side([x, y, z]: Vec3): string {
  const [ax, ay, az] = [Math.abs(x), Math.abs(y), Math.abs(z)];
  if (ay >= ax && ay >= az) return y >= 0 ? 'forward' : 'aft';
  return ax >= az ? (x >= 0 ? 'to starboard' : 'to port') : z >= 0 ? 'up' : 'down';
}

/** " (Room)" after a part's id. */
const named = (d: Design, id: number): string => {
  const p = questions.part(d, id);
  return p ? `part ${id} (${partReference(p.type).title})` : `part ${id}`;
};

const partSchema = (op: 'setTurretPoints' | 'setTurretGunner', name: string): JsonSchema => withoutExtensions(EDIT_DOCS[op].params[name] as JsonSchema);
const POINTS = partSchema('setTurretPoints', 'points');
const GUNNER = partSchema('setTurretGunner', 'gunner');
const ID = { type: 'integer', required: true, description: 'the turret part id' } as const;
const IDS = { type: 'array', items: { type: 'integer', minimum: 0 } } as const;

function pointLines(p: TurretPoints): string[] {
  return [
    `Base turns about ${point(p.basePivot)}, axis ${point(p.baseAxis)}. Gun tilts about ${point(p.gunPivot)}, ${p.gunAxis ? `axis ${point(p.gunAxis)}` : 'no axis: give points.gunAxis'}.`,
    `Muzzle ${point(p.barrel.muzzle)}, firing along ${point(p.barrel.dir)}${p.sight ? `; the gunner looks from ${point(p.sight)}` : ''}.`,
  ];
}

/** Turret `id` in a few lines. */
export function infoLines(id: number, i: TurretInfo): string[] {
  const piece = (word: string, faces: number | null): string => (faces === null ? `no ${word}` : faces === 0 ? `${word} taken out` : `${word} ${faces} faces`);
  const lines = [`Turret ${id}: ${piece('base', i.pieces.base)}, ${piece('gun', i.pieces.gun)}, ${piece('screen', i.pieces.screen)}; range ${i.facts.rangeM} m.`, ...pointLines(i.points)];
  if (i.facts.problem !== null) lines.push(i.facts.problem);
  if (i.drawn) lines.push(`As modeled the gun points ${side(i.drawn.dir)}.`);
  lines.push(
    i.manned ? `Gunner at ${point(i.gunner.at)}, ${i.gunner.posture ?? 'posture unknown'}; when someone sits down there the gun turns ${side(i.manned.dir)}.`
    : i.screen === null ? "No gunner screen, so nobody can man it: give gunner.on, a place on a floor inside the ship."
    : `Gunner at ${point(i.gunner.at)}.`,
  );
  if (i.facts.viewUpsideDown) lines.push('The gunner sees the ship upside down; aiming still works.');
  if (i.frames.count) lines.push(`${i.frames.count} firing and reloading frames the game never shows add ${num(i.frames.bytes / 1_000_000)} MB; drop_frames: true removes them.`);
  return lines;
}

// ------------------------------------------------------------------ make_turret

const MAKE_FIELDS = {
  parts: { type: 'array', required: true, items: IDS.items, description: 'the Mesh and Hull parts of the whole turret, by id' },
  gun: { type: 'array', items: IDS.items, description: 'which of them are the gun, [] for none; left out, Drydock picks the long one' },
  points: { type: 'object', description: 'in place of what Drydock proposes, any of the points', schema: POINTS },
  module: { type: 'integer', description: "the weapon's module by commodity id; the energy turret module when left out" },
  dry_run: { type: 'boolean', description: 'true: say what would be made, and change nothing' },
} as const;

const makeTool: ToolDef = {
  name: 'make_turret',
  description:
    'Makes Mesh and Hull parts into one turret: a base that turns all the way round and a gun that tilts up and down on it. Drydock proposes the pivots, axes and muzzle (feet; x starboard, y bow, z up) and says them. ' +
    'Then call set_turret with gunner.on to place the gunner, and check_turret_arcs to see what it can hit.',
  more: "A turret is no hull, so hull volume goes down when Hull parts go in.",
  inputSchema: objectSchema(MAKE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const v = readInput('make_turret', MAKE_FIELDS, input);
    const { design, companion } = pairOf(s, 'make_turret');
    const d = turretDefaults(design, companion, v.parts as number[], v.gun as number[] | undefined);
    const volume = (m3: number | null): string => (m3 === null ? 'not measured' : `${m3.toLocaleString('en-US')} m³`);
    const picked = `Base: parts ${d.base.join(', ')}. ${d.gun.length ? `Gun: parts ${d.gun.join(', ')}.` : 'No gun: it is all base.'}`;
    if (v.dry_run) {
      return { text: [`Dry run, nothing is changed. ${picked}`, ...pointLines(v.points ? changedTurretPoints(d.points, v.points as TurretPointsChange) : d.points), `Hull volume ${volume(d.volumeBefore)} now, ${volume(d.volumeAfter)} after.`].join('\n') };
    }
    const opts: MakeTurretOptions = {
      ...(d.gun.length ? { gun: d.gun } : {}),
      ...(v.points ? { points: v.points as TurretPointsChange } : {}),
      ...(v.module !== undefined ? { module: v.module } : {}),
    };
    const r = await s.edit('make turret', [makeTurret(d.base, opts)]);
    const id = r.changed?.find((c) => questions.part(s.requireDoc('make_turret').design, c)?.type === partReference('Turret').type);
    const now = s.requireDoc('make_turret');
    const [first, ...rest] = r.text.split('\n');
    const about = id === undefined ? [] : infoLines(id, turretInfo(now.design, now.companion, id));
    return { ...r, text: [first!, picked, ...about, ...rest].join('\n') };
  },
};

// ------------------------------------------------------------------ set_turret

const SET_FIELDS = {
  id: ID,
  points: { type: 'object', description: 'where it turns, tilts and fires', schema: POINTS },
  gunner: { type: 'object', description: "the gunner's place, facing, posture and screen", schema: GUNNER },
  drop_frames: { type: 'boolean', description: 'true: remove the firing and reloading frames' },
} as const;

const setTool: ToolDef = {
  name: 'set_turret',
  description:
    'Reads or changes one turret: with only id, says its pieces, points, range, gunner and which way the gun points, and changes nothing. points moves where it turns, tilts and fires (feet; directions any length); gunner places who mans it, and gunner.on, a floor point inside the ship, is all that is usually needed. ' +
    'The gun turns to the way the gunner faces when they sit down. ' +
    "Then call check_turret_arcs.",
  more: "transform_parts on the turret moves the gunner's place and screen with it, but not their seat or console: to move only the gun outside, use move_turret_piece on 'base' and 'gun'. " + "find_hinge_line gives the line through edges of the base or gun, for an axis; of the two ways along it, baseAxis is the one away from the hull, the side crew fire on.",
  inputSchema: objectSchema(SET_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { id, points, gunner, drop_frames } = readInput('set_turret', SET_FIELDS, input);
    const edits: Edit[] = [];
    if (points) edits.push(setTurretPoints(id, points as TurretPointsChange));
    if (gunner) edits.push(setTurretGunner(id, gunner as TurretGunnerChange));
    if (drop_frames) edits.push(clearTurretFrames(id));
    const r: ToolResult | null = edits.length ? await s.edit('set turret', edits) : null;
    const { design, companion } = pairOf(s, 'set_turret');
    const about = infoLines(id, turretInfo(design, companion, id));
    if (!r) return { text: about.join('\n') };
    const [first, ...rest] = r.text.split('\n');
    return { ...r, text: [first!, ...about, ...rest].join('\n') };
  },
};

// ------------------------------------------------------------------ turret_piece

const PIECE_FIELDS = {
  id: ID,
  action: { type: 'string', required: true, description: "'out' or 'in'", schema: { type: 'string', enum: ['out', 'in'] } },
  piece: { type: 'string', required: true, description: "'base' or 'gun'", schema: { type: 'string', enum: ['base', 'gun'] } },
  ids: { type: 'array', items: IDS.items, description: "with 'in': the Mesh and Hull parts to use" },
} as const;

const pieceTool: ToolDef = {
  name: 'edit_turret_piece',
  description:
    "Takes the base or the gun out of a turret as a Mesh part that every modeling tool works on (action 'out'), or makes parts the base or the gun (action 'in'; a shape that was there comes out as a Mesh part). " +
    "After 'out', change the Mesh part, then call this with 'in'. While a piece is out the turret has no shape there.",
  more: "The pivots and muzzle stay, except that a first gun, on a turret that had none, gets its gun pivot, muzzle and direction proposed from its shape, and loses a gunner camera that was set.",
  inputSchema: objectSchema(PIECE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { id, action, piece, ids } = readInput('edit_turret_piece', PIECE_FIELDS, input);
    if (action !== 'out' && action !== 'in') throw new ToolRefused("edit_turret_piece: action is 'out' or 'in'");
    if (piece !== 'base' && piece !== 'gun') throw new ToolRefused("edit_turret_piece: piece is 'base' or 'gun'");
    if ((action === 'in') !== (ids !== undefined && ids.length > 0)) throw new ToolRefused("edit_turret_piece: ids names the parts to use, with action 'in' only");
    s.requireDoc('edit_turret_piece');
    return s.edit(action === 'out' ? `take out the turret's ${piece}` : `use as the turret's ${piece}`, [action === 'out' ? takeOutTurretPiece(id, piece) : useAsTurretPiece(id, piece, ids as number[])]);
  },
};

// ------------------------------------------------------------------ turret_sweep

/** A stretch of the map stopped by one part in one way: the cells that touch, with what it covers. */
export interface SweepArc {
  readonly part: number;
  /** True where a shot hits the ship, false where only crew hold fire. */
  readonly hits: boolean;
  /** Its share of all the ways the gun can point, each cell weighed by the solid angle it covers. */
  readonly share: number;
  /** Degrees. Turn runs leftward from `from` to `to`, which may pass 180; both null when it goes all the way round. */
  readonly turn: { readonly from: number; readonly to: number } | null;
  readonly tilt: { readonly from: number; readonly to: number };
  /** The cell at the middle of its spread, for the way it points. */
  readonly mid: { readonly turn: number; readonly tilt: number };
}

/** Places in a row at which the barrel's height is read. */
const ROW_SAMPLES = 4;

/** The solid angle of each row of tilt: how far the barrel's height along the base axis moves over it, as core weighs a row (turret_fire.rs row_weight). */
function rowWeights(tilts: number, height: (tilt: number) => number): number[] {
  const at = (row: number): number => height((row / tilts - 0.5) * Math.PI);
  const weights = Array.from({ length: tilts }, (_, j) => {
    let [sum, last] = [0, at(j)];
    for (let k = 1; k <= ROW_SAMPLES; k++) {
      const h = at(j + k / ROW_SAMPLES);
      sum += Math.abs(h - last);
      last = h;
    }
    return sum;
  });
  // A barrel that never leaves one height goes round one circle: every row weighs the same.
  return weights.some((w) => w > 1e-4) ? weights : weights.map(() => 1);
}

/** The blocked stretches of a sweep, largest first. `height`: the barrel's along the base axis at a tilt; a barrel square to it when left out. */
export function sweepArcs(s: Pick<TurretSweep, 'turns' | 'tilts' | 'cells' | 'parts'>, height: (tilt: number) => number = Math.sin): SweepArc[] {
  const { turns, tilts, cells, parts } = s;
  const weights = rowWeights(tilts, height);
  const all = weights.reduce((a, w) => a + w, 0) * turns;
  const seen = new Uint8Array(turns * tilts);
  const out: SweepArc[] = [];
  for (let start = 0; start < cells.length; start++) {
    if (cells[start] === 0 || seen[start]) continue;
    const kind = cells[start]!;
    const part = parts[start]!;
    const columns = new Set<number>();
    let [low, high, weight] = [tilts, -1, 0];
    const stack = [start];
    seen[start] = 1;
    while (stack.length) {
      const at = stack.pop()!;
      const i = at % turns;
      const j = (at - i) / turns;
      columns.add(i);
      low = Math.min(low, j);
      high = Math.max(high, j);
      weight += weights[j]!;
      // Turn goes round; tilt doesn't.
      for (const next of [j * turns + ((i + 1) % turns), j * turns + ((i + turns - 1) % turns), at + turns, at - turns]) {
        if (next < 0 || next >= cells.length || seen[next] || cells[next] !== kind || parts[next] !== part) continue;
        seen[next] = 1;
        stack.push(next);
      }
    }
    // The arc of turn starts after the widest run of columns it leaves out.
    const sorted = [...columns].sort((a, b) => a - b);
    let [first, gap] = [sorted[0]!, sorted[0]! + turns - sorted[sorted.length - 1]! - 1];
    for (let k = 1; k < sorted.length; k++) {
      const g = sorted[k]! - sorted[k - 1]! - 1;
      if (g > gap) [first, gap] = [sorted[k]!, g];
    }
    const span = turns - gap;
    const turnAt = (column: number): number => {
      const d = (column / turns) * 360 - 180;
      return Math.round(d > 180 ? d - 360 : d);
    };
    out.push({
      part,
      hits: kind === 1,
      share: weight / all,
      turn: gap === 0 ? null : { from: turnAt(first), to: turnAt(first + span) },
      tilt: { from: Math.round((low / tilts) * 180 - 90), to: Math.round(((high + 1) / tilts) * 180 - 90) },
      mid: { turn: (first + Math.floor(span / 2)) % turns, tilt: Math.floor((low + high) / 2) },
    });
  }
  return out.sort((a, b) => b.share - a.share);
}

const MAX_ARCS = 12;
const MAX_PARTS = 10;

const STATES: Readonly<Record<string, DesignState | undefined>> = { flight: undefined, landed: LANDED_STATE, stored: { doors: 'stored', gear: 'stored', canUnlockDoors: true } };

const SWEEP_FIELDS = {
  id: ID,
  state: { type: 'string', description: 'flight (gear up, doors shut; the default), landed (gear down, doors open) or stored (as the file has them)', schema: { type: 'string', enum: Object.keys(STATES) } },
  fine: { type: 'boolean', description: 'true: a finer map, in cells of 2 degrees instead of 6; about nine times as long' },
} as const;

const sweepTool: ToolDef = {
  name: 'check_turret_arcs',
  description:
    "Where a turret can shoot past its own ship: the shares of its aim that are clear and that hit the ship, for a player (aims anywhere) and for crew (fire only on the side the base axis points to), up to 12 blocked arcs, and the parts in the way, largest first. " +
    "Only energy turrets can hit their own ship; Mesh parts stop no shot. Takes some seconds on a large ship. " +
    "Changes nothing.",
  more: "To open an arc, move the parts in the way, or move the turret outside without its gunner: apply_edits with { op: 'moveTurretPiece', args: [id, 'base', matrix] } and the same matrix for 'gun', both in one call. Then call this again. " + "Turn is in degrees, 0 as modeled, positive to the gunner's left; tilt is positive toward the base axis. An arc's turn runs leftward from the first number to the second.",
  inputSchema: objectSchema(SWEEP_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { id, state = 'flight', fine = false } = readInput('check_turret_arcs', SWEEP_FIELDS, input);
    if (!Object.hasOwn(STATES, state)) throw new ToolRefused(`check_turret_arcs: state is ${Object.keys(STATES).join(', ')}`);
    const { design, companion } = pairOf(s, 'check_turret_arcs');
    // Throws the turret's own reason when its shots can't be worked out.
    let sweep = turretSweep(design, id, STATES[state], 6);
    let cut = false;
    if (fine) {
      // The user's edits and saves get their turn before the long part.
      await otherWork();
      cut = s.requireDoc('check_turret_arcs').design !== design;
      if (!cut) sweep = turretSweep(design, id, STATES[state], 2);
    }
    const lines = [
      `Turret ${id}, ${state}: a player is clear ${percent(sweep.player.clear)}, hits the ship ${percent(sweep.player.hits)}. ` +
        (sweep.crew.clear + sweep.crew.stopped > 0 ? `Crew, on the mount's side: clear ${percent(sweep.crew.clear)}.` : "The gun never points to the mount's side, so crew never fire it."),
    ];
    if (cut) lines.unshift('Cut short: the design changed while this ran, so the finer map was not made. This is the map in cells of 6 degrees, of the design as it was. Call again.');
    const axis = turretInfo(design, companion, id).points.baseAxis;
    const height = (tilt: number): number => {
      const dir = turretPose(design, id, { tilt }).muzzle?.dir;
      return dir ? dir[0] * axis[0] + dir[1] * axis[1] + dir[2] * axis[2] : Math.sin(tilt);
    };
    const arcs = sweepArcs(sweep, height);
    if (arcs.length) lines.push('Blocked arcs:');
    for (const a of arcs.slice(0, MAX_ARCS)) {
      const way = turretPose(design, id, sweepPose(sweep, a.mid.turn, a.mid.tilt)).muzzle;
      const turn = a.turn ? `turn ${a.turn.from} to ${a.turn.to}` : 'all the way round';
      lines.push(`- ${turn}, tilt ${a.tilt.from} to ${a.tilt.to}${way ? ` (${side(way.dir)})` : ''}: ${a.hits ? 'hits' : 'crew hold fire for'} ${named(design, a.part)}, ${percent(a.share)}`);
    }
    if (arcs.length > MAX_ARCS) lines.push(`and ${arcs.length - MAX_ARCS} smaller arcs.`);
    if (sweep.blockers.length) {
      const more = sweep.blockers.length - MAX_PARTS;
      lines.push(`In the way: ${sweep.blockers.slice(0, MAX_PARTS).map((b) => `${named(design, b.part)} ${percent(b.share)}`).join(', ')}${more > 0 ? `, and ${more} more` : ''}.`);
    } else lines.push('Nothing on the ship is in the way.');
    return { text: lines.join('\n') };
  },
};

export const turretTools: readonly ToolDef[] = Object.freeze([makeTool, setTool, pieceTool, sweepTool]);
