// SPDX-License-Identifier: MIT
// Whole faces for Claude: list_faces tells what a part's faces are (number, size, direction, place, corners, holes), and
// wholeSelections makes a face number in a UV or texture edit take the whole face, as it does in the shape edits.
// A face is what the user clicks: one stored face, or several joined (core-rs build/hull/FACES.md). Its number is its
// lowest stored face, and any stored face of it names it. The core says which is which (draw.topology).
import type { Design, Edit, Vec3 } from '@drydock-soh/core/api';
import { questions, type Topology } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

// ------------------------------------------------------------------ a face's figures

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a: Vec3): Vec3 => {
  const l = Math.hypot(...a);
  return l > 0 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 0, 0];
};

interface FaceFigures {
  number: number;
  stored: number[];
  /** Its outline, then its holes; none for a face that has no outline. */
  loops: Vec3[][];
  area: number;
  /** Out of the drawn side; zeros for a face with no area. */
  out: Vec3;
  /** Along its longest side and across, ft. */
  size: [number, number];
  lo: Vec3;
  hi: Vec3;
  bent: boolean;
}

/** Every face of a part's mesh, by number. */
function faceFigures(t: Topology): FaceFigures[] {
  const at = (p: number): Vec3 => [t.points[3 * p]!, t.points[3 * p + 1]!, t.points[3 * p + 2]!];
  const stored = new Map<number, number[]>();
  t.face.forEach((n, s) => (stored.get(n) ?? stored.set(n, []).get(n)!).push(s));
  const loops = new Map<number, Vec3[][]>();
  t.loopFaces.forEach((n, k) => {
    const loop = Array.from(t.loopPoints.subarray(t.loopStarts[k]!, t.loopStarts[k + 1]!), at);
    (loops.get(n) ?? loops.set(n, []).get(n)!).push(loop);
  });
  return [...stored].sort((a, b) => a[0] - b[0]).map(([number, its]) => {
    const mine = loops.get(number) ?? [];
    const points = mine.length ? mine.flat() : its.flatMap((s) => Array.from(t.faceIds.subarray(t.faceStarts[s]!, t.faceStarts[s + 1]!), at));
    const lo: Vec3 = [0, 1, 2].map((i) => points.reduce((m, p) => Math.min(m, p[i]!), Infinity)) as unknown as Vec3;
    const hi: Vec3 = [0, 1, 2].map((i) => points.reduce((m, p) => Math.max(m, p[i]!), -Infinity)) as unknown as Vec3;
    // Twice the area, square to the face. Stored loops run clockwise seen from outside, holes the other way.
    const twice: [number, number, number] = [0, 0, 0];
    for (const loop of mine) {
      loop.forEach((p, i) => {
        const c = cross(sub(p, points[0]!), sub(loop[(i + 1) % loop.length]!, points[0]!));
        twice[0] += c[0];
        twice[1] += c[1];
        twice[2] += c[2];
      });
    }
    const out = unit([-twice[0], -twice[1], -twice[2]]);
    let side: Vec3 = [0, 0, 0];
    for (const [i, p] of (mine[0] ?? []).entries()) {
      const e = sub(mine[0]![(i + 1) % mine[0]!.length]!, p);
      if (Math.hypot(...e) > Math.hypot(...side)) side = e;
    }
    const u = unit(side);
    const extent = (axis: Vec3): number => {
      const d = points.map((p) => dot(sub(p, points[0]!), axis));
      return d.length ? d.reduce((m, x) => Math.max(m, x), -Infinity) - d.reduce((m, x) => Math.min(m, x), Infinity) : 0;
    };
    const middle: Vec3 = points.length
      ? [0, 1, 2].map((i) => points.reduce((s, p) => s + p[i]!, 0) / points.length) as unknown as Vec3
      : [0, 0, 0];
    return {
      number, stored: its, loops: mine, area: Math.hypot(...twice) / 2, out, size: [extent(u), extent(unit(cross(out, u)))], lo, hi,
      // core-rs FACE_FLAT_FT, here from a plane through the middle of its points.
      bent: points.some((p) => Math.abs(dot(sub(p, middle), out)) > 0.001),
    };
  });
}

// ------------------------------------------------------------------ whole faces in UV and texture edits

/**
 * The edits that leave every face there is its number: a selection after one of them still means what it meant before.
 * An edit that changes, joins or deletes faces, or may (a wall cut for a door, a part made again, one put in a state),
 * isn't here; the test of this file names those, so that each new edit is put with the one or the other.
 */
export const KEEPS_NUMBERS: ReadonlySet<string> = new Set([
  'applyTexture', 'applyLook', 'alignUVs', 'atlasTextures', 'atlasUV', 'autoUV', 'bakeRoomLight', 'clearBakedLight', 'clearPendingSeams', 'flipUVs',
  'markSeams', 'packIslands', 'pinUVs', 'projectUV', 'projectPartUV', 'seamsFromAngle', 'setCornerGlow', 'setDetail', 'setEffectIntensity',
  'setEffectUV', 'setFaceAttributes', 'setFinish', 'setOwnTexels', 'setUVs', 'snapUVsToTexel', 'stitchUVs', 'stripUV', 'transformUV', 'unwrap',
  'weldUVs', 'tieToSystem', 'setPaletteSlot', 'addTexture', 'renameTexture', 'setTextureKind', 'packPalette', 'clearSlots', 'moveSlot', 'mergeSlots',
  'freeSlot', 'pinSlot', 'replaceTextureImage', 'startStack', 'addLayer', 'setLayer', 'removeLayer', 'moveLayer', 'resizeStack', 'setLayerImage',
  'commitTexture', 'commitTextures', 'smoothParts', 'flattenParts', 'shadeFaces', 'markEdges', 'setOverlay', 'addPart', 'addPartOfType',
  'duplicatePart', 'duplicateLinked', 'addScreenPlate', 'addBarrierBox', 'addLandingGear', 'addDoor', 'pasteParts', 'placeKit',
  'duplicatePlacedProps', 'transformParts', 'transformDesign', 'scaleShip', 'moveTurretPiece', 'setPartFlags', 'setPartSettings', 'setPathEnds',
  'setOperatorPlace', 'setStationPads', 'setPartModule', 'setDesignProperties', 'setVolumes', 'fitVolumes', 'setModule', 'groupParts', 'groupRooms', 'unlinkRooms', 'setGroup',
  'ungroup', 'setPropFoot', 'setTurretPoints', 'setTrimSheet', 'mapToStrip', 'snapToStrip', 'setTrimBands', 'refitStrip', 'mapToBest', 'mirrorTwin', 'addScreen', 'setScreenStyle', 'setDesignColors',
  'addMark', 'placeDecal', 'copyToDecal', 'addForm', 'setStandsOn', 'addBody', 'conformToSurface', 'makeWindowFromPart', 'wrapHull',
]);

/**
 * `value` with every UV selection in it ({ part, faces: number[] }) taking whole faces: each number brings every stored face
 * of its face. A part the design hasn't, or one with no faces, and a number past its faces, are left for the core to refuse.
 */
export function wholeSelections<T>(d: Design, value: T): T {
  if (Array.isArray(value)) return value.map((v: unknown) => wholeSelections(d, v)) as T;
  if (value === null || typeof value !== 'object' || Object.getPrototypeOf(value) !== Object.prototype) return value;
  const o = value as Record<string, unknown>;
  const out: Record<string, unknown> = Object.fromEntries(Object.entries(o).map(([k, v]) => [k, wholeSelections(d, v)]));
  const { part, faces, state } = o;
  if (Number.isInteger(part) && Array.isArray(faces) && faces.length && faces.every((f) => Number.isInteger(f))) {
    const t = questions.part(d, part as number) && questions.topology(d, part as number, typeof state === 'number' ? state : null);
    if (t) {
      const given = faces as number[];
      const named = new Set(given.map((f) => t.face[f]).filter((n) => n !== undefined));
      const whole = new Set(given);
      t.face.forEach((n, s) => void (named.has(n) && whole.add(s)));
      out.faces = [...whole].sort((a, b) => a - b);
    }
  }
  return out as T;
}

/** Edits about to run in turn, their UV selections whole. From the first edit that can renumber faces on, as given. */
export function wholeEdits(d: Design, edits: readonly Edit[]): Edit[] {
  let same = true;
  return edits.map((e) => {
    same &&= KEEPS_NUMBERS.has((e as { op?: string } | null)?.op ?? '');
    return same ? wholeSelections(d, e) : e;
  });
}

// ------------------------------------------------------------------ list_faces

const AXES: Readonly<Record<string, Vec3>> = { '+x': [1, 0, 0], '-x': [-1, 0, 0], '+y': [0, 1, 0], '-y': [0, -1, 0], '+z': [0, 0, 1], '-z': [0, 0, -1] };

const num = (x: number): string => String(Math.round(x * 100) / 100 || 0);
const point = (p: Vec3): string => `(${p.map(num).join(', ')})`;
const count = (n: number, one: string): string => `${n} ${n === 1 ? one : `${one}s`}`;

/** The axis a face looks along, or its direction where that is more than 5 degrees off every axis. */
function direction(out: Vec3): string {
  if (!out.some(Boolean)) return 'no direction';
  return Object.keys(AXES).find((a) => dot(out, AXES[a]!) > 0.996) ?? point(out);
}

/** A face on one line: size, direction, place, then what its outline is like. */
function faceLine(f: FaceFigures): string {
  const [a, b] = f.size;
  const middle = [0, 1, 2].map((i) => (f.lo[i]! + f.hi[i]!) / 2) as unknown as Vec3;
  const corners = f.loops[0]?.length;
  return `${f.number}: ${num(a)} x ${num(b)} ft, ${direction(f.out)}, at ${point(middle)}${corners ? `, ${count(corners, 'corner')}` : ''}` +
    `${f.area < 0.95 * a * b ? `, ${num(f.area)} sq ft` : ''}${f.loops.length > 1 ? `, ${count(f.loops.length - 1, 'hole')}` : ''}${f.bent ? ', bent' : ''}`;
}

/** At most this many corners of one loop, and stored faces of one face, are written out. */
const MAX_CORNERS = 48;
const MAX_STORED = 24;

const cut = (items: readonly string[], most: number, sep: string): string =>
  items.length > most ? `${items.slice(0, most).join(sep)}${sep}and ${items.length - most} more` : items.join(sep);

function faceDetail(f: FaceFigures): string {
  const lines = [faceLine(f)];
  f.loops.forEach((l, i) => lines.push(`  ${i ? `hole ${i}` : 'outline'}: ${cut(l.map(point), MAX_CORNERS, ' ')}`));
  if (f.stored.length > 1) lines.push(`  stored faces: ${cut(f.stored.map(String), MAX_STORED, ', ')}`);
  return lines.join('\n');
}

const FIELDS = {
  part: { type: 'integer', required: true, description: "the part's id" },
  state: { type: 'integer', description: "a door's, landing gear's, lift's or turret's state by id; left out, the stored one" },
  facing: { type: 'string', schema: { type: 'string', enum: Object.keys(AXES) }, description: 'only faces that look within 45 degrees of this way; +z is up' },
  near: { type: 'array', items: { type: 'number' }, description: 'a point [x, y, z] in feet: the nearest faces first; left out, the largest first' },
  numbers: { type: 'array', items: { type: 'integer' }, description: 'faces to give in full, with the points of their outline and holes; at most 10' },
  offset: { type: 'integer', description: 'how many to skip; 0 when left out' },
  limit: { type: 'integer', description: 'how many to list, at most 100; 20 when left out' },
} as const;

export const listFacesTool: ToolDef = {
  name: 'list_faces',
  description:
    "Lists a part's faces as the user picks them: number, size, the way it looks, its middle, corners and holes. The edit tools take these numbers, and a number takes the whole face. " +
    'facing and near narrow the list; numbers gives the outlines point by point.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { part, state, facing, near, numbers, offset = 0, limit = 20 } = readInput('list_faces', FIELDS, input);
    const d = s.requireDoc('list_faces').design;
    if (!questions.part(d, part)) throw new ToolRefused(`list_faces: the design has no part ${part}; list_parts shows the ids`);
    if (offset < 0 || limit < 1 || limit > 100) throw new ToolRefused('list_faces: offset must be 0 or more, and limit from 1 to 100');
    if (facing !== undefined && !Object.hasOwn(AXES, facing)) throw new ToolRefused(`list_faces: facing is one of ${Object.keys(AXES).join(', ')}`);
    if (near !== undefined && (near.length !== 3 || near.some((x) => !Number.isFinite(x)))) throw new ToolRefused('list_faces: near must be three numbers, [x, y, z] in feet');
    const t = questions.topology(d, part, state ?? null);
    if (!t) throw new ToolRefused(`list_faces: part ${part} has no faces${state === undefined ? '' : ` in a state ${state}`}`);
    const all = faceFigures(t);
    const which = `Part ${part}${state === undefined ? '' : `, state ${state}`}`;
    if (numbers !== undefined) {
      if (numbers.length < 1 || numbers.length > 10) throw new ToolRefused('list_faces: numbers takes 1 to 10 faces');
      const picked = (numbers as number[]).map((f) => {
        const n = t.face[f];
        if (n === undefined) throw new ToolRefused(`list_faces: part ${part} has no face ${f}; its stored faces are 0 to ${t.face.length - 1}`);
        return all.find((x) => x.number === n)!;
      });
      return { text: [`${which}:`, ...[...new Set(picked)].map(faceDetail)].join('\n') };
    }
    const axis = facing === undefined ? null : AXES[facing]!;
    const matching = axis ? all.filter((f) => dot(f.out, axis) >= Math.SQRT1_2) : all;
    const p = near as number[] | undefined;
    const away = (f: FaceFigures): number => Math.hypot(...[0, 1, 2].map((i) => Math.max(f.lo[i]! - p![i]!, 0, p![i]! - f.hi[i]!)));
    const sorted = [...matching].sort((a, b) => (p ? away(a) - away(b) : 0) || b.area - a.area || a.number - b.number);
    const page = sorted.slice(offset, offset + limit);
    const of = axis ? `${count(matching.length, 'face')} of ${all.length} looking ${facing}` : count(all.length, 'face');
    const rest = offset + page.length < sorted.length ? ` Call again with offset ${offset + page.length} for the next.` : '';
    const shown = page.length < sorted.length ? `, showing ${page.length} from offset ${offset}` : '';
    return { text: [`${which}: ${of}, ${p ? 'nearest' : 'largest'} first${shown}.${rest}`, ...page.map(faceLine)].join('\n') };
  },
};
