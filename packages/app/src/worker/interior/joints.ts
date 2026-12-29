// SPDX-License-Identifier: MIT
// The answers behind doors, openings, windows, corridors, lifts, steps and entrances.
//
// Where a joint stands is worked out here and nowhere else (doorway): a click met a wall, a floor near one, or the hull;
// the room on the side it was seen from is the first, its floor's line under the wall is the sill, and what is walked on
// the wall's other side is the second. A found room's edges are read by taking it over on a trial, which is let go of again.
//
// Prior art: a door in a building program is hosted by its wall, placed by the wall under the pointer and never by a free
// place in space (Revit's hosted families, FreeCAD's Arch windows). Pitfall: taking the far room by the nearest middle,
// which is wrong for a long room; so it is asked for by a step through the wall.
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { roomIdOf, type Doorway, type DoorwayOn, type FloorAt, type InteriorAsks, type InWall, type JointSeat, type LinkView } from '../../shared/interior-protocol';
import { add, anyAcross, between, col, cross, dot, facing, into, long, outlineBox, outlineOf, placed, squareTo, sub, times, toward, unit } from '../../shared/joint-math';
import { trialEdits } from '../trial-edits';
import type { AnswersOf, InteriorOn } from './index';

type V3 = api.Vec3;

/** How far through a wall another walked space may begin: what core cuts through (SIDE_REACH_FT, 6 ft) and the most a walked space is set in from its walls. */
const THROUGH_FT = 7.6;
/** How far behind the hull a room is still told of when an entrance can't reach it. */
const TOLD_FT = 10 * FEET_PER_METER;
/** Heights over the floor at which a walked space is felt for, the middle of someone standing first. */
const HEIGHTS_FT = [3, 1.5, 4.5, 0.5] as const;
/** A direction this near a room's up is a floor's or ceiling's. */
const FLAT = 0.8;
/** An entrance's sill goes to the floor behind it when that is this near. */
const TO_FLOOR_FT = 8;
/** A window put in by a click on the floor starts this far over it. */
const WINDOW_OVER_FT = 3;
/** Two doors on one line face each other this nearly. */
const SAME_WAY = 0.99;

// ------------------------------------------------------------------ the rooms of a design, asked once for each

interface Known {
  readonly companion: api.Companion;
  readonly rows: readonly api.RoomRow[];
  readonly byPart: ReadonlyMap<number, api.RoomRow>;
  readonly edges: Map<string, readonly api.RoomEdge[]>;
}
const known = new WeakMap<api.Design, Known>();

function roomsOf(on: InteriorOn): Known {
  const k = known.get(on.design);
  if (k && k.companion === on.companion) return k;
  const rows = api.roomList(on.design, on.companion);
  const byPart = new Map<number, api.RoomRow>();
  for (const r of rows) for (const id of r.parts) byPart.set(id, r);
  // A wall Drydock drew, or a model a room is made of, says whose it is.
  for (const [key, r] of Object.entries(on.companion.rooms?.rooms ?? {})) {
    const row = rows.find((x) => x.key === key);
    if (!row) continue;
    const seen = r.seen.kind === 'parts' ? r.seen.ids : r.seen.kind === 'fit' ? r.seen.of : [];
    for (const id of [...r.parts.flatMap((p) => (p.part === null ? [] : [p.part])), ...seen]) if (!byPart.has(id)) byPart.set(id, row);
  }
  const fresh: Known = { companion: on.companion, rows, byPart, edges: new Map() };
  known.set(on.design, fresh);
  return fresh;
}
const rowOf = (on: InteriorOn, ref: api.RoomRef): api.RoomRow | null => (typeof ref === 'string' ? (roomsOf(on).rows.find((r) => r.key === ref) ?? null) : (roomsOf(on).byPart.get(ref) ?? null));
const recordOf = (on: InteriorOn, row: api.RoomRow): api.RoomRecord | null => (row.key === null ? null : (on.companion.rooms?.rooms[row.key] ?? null));

/** The edges of a room's walked space; none for a room for looks only, or one whose space can't be read. */
function edgesOf(on: InteriorOn, row: api.RoomRow): readonly api.RoomEdge[] {
  const k = roomsOf(on);
  const id = roomIdOf(row);
  let e = k.edges.get(id);
  if (!e) {
    try {
      if (row.kind === 'look-only') e = [];
      else if (row.key !== null) e = api.roomEdges(on.design, on.companion, row.key);
      else e = trialEdits(on as never, [api.adoptRoom(row.parts)], (t) => api.roomEdges(t.design, t.companion, row.parts[0]!));
    } catch (err) {
      console.warn(`the edges of ${row.name} could not be read`, err);
      e = [];
    }
    k.edges.set(id, e);
  }
  return e;
}

/** The room whose walked space holds `p`. A doorway's own space is no room's. */
function roomAt(on: InteriorOn, p: V3): api.RoomRow | null {
  const id = api.voidContaining(on.design, p, null, ['room']);
  return id === null ? null : (roomsOf(on).byPart.get(id) ?? null);
}
/** Up at a place in a room: its walked part's own, else its floor's. */
function upIn(on: InteriorOn, row: api.RoomRow | null, p: V3): V3 {
  if (!row) return [0, 0, 1];
  const held = api.voidContaining(on.design, p, null, ['room']);
  const part = row.kind === 'look-only' ? null : api.getPart(on.design, held !== null && row.parts.includes(held) ? held : row.parts[0]!);
  const s = part ? api.readSettings(part) : {};
  const g = s.gravity_up;
  if (s.gravity === 1 && Array.isArray(g)) return unit(g as unknown as V3) ?? [0, 0, 1];
  const r = recordOf(on, row);
  return r ? col(r.frame, 2) : [0, 0, 1];
}
/** The first room met by steps from `p` along `way`, tried at each height along `up`. */
function roomAlong(on: InteriorOn, p: V3, way: V3, up: V3, but: api.RoomRow | null, reach = THROUGH_FT): api.RoomRow | null {
  for (let far = 0.3; far <= reach; far += far < 1 ? 0.35 : 0.8)
    for (const h of HEIGHTS_FT) {
      const r = roomAt(on, toward(toward(p, way, far), up, h));
      if (r && r !== but) return r;
    }
  return null;
}

// ------------------------------------------------------------------ the wall a place is at

interface NearEdge {
  readonly edge: api.RoomEdge;
  /** The place on it, and how far off it is level with the floor. */
  readonly at: V3;
  readonly off: number;
}
/** The edge nearest `p`, one below it before one above: a gallery's rim is no wall's foot of the hall under it. */
function nearEdge(edges: readonly api.RoomEdge[], p: V3, up: V3): NearEdge | null {
  let best: (NearEdge & { readonly far: number }) | null = null;
  for (const edge of edges) {
    const d = sub(edge.b, edge.a);
    const flat = toward(d, up, -dot(d, up));
    const l = dot(flat, flat);
    const t = l > 1e-9 ? Math.min(1, Math.max(0, dot(sub(p, edge.a), flat) / l)) : 0;
    const at = between(edge.a, edge.b, t);
    const to = sub(p, at);
    const over = dot(to, up);
    const off = long(toward(to, up, -over));
    const far = off + (over < -0.5 ? 100 - over : over * 0.01);
    if (!best || far < best.far) best = { edge, at, off, far };
  }
  return best;
}

/** How far from `p` along the unit `way` the first of the walls `ids` is; null for none within reach. */
function wallAlong(d: api.Design, ids: readonly number[], p: V3, way: V3): number | null {
  let best: number | null = null;
  for (const id of ids)
    for (const f of api.facesOf(d, id))
      for (const [a, b, c] of f.tris) {
        const [e1, e2] = [sub(b!.pos, a!.pos), sub(c!.pos, a!.pos)];
        const h = cross(way, e2);
        const det = dot(e1, h);
        if (Math.abs(det) < 1e-12) continue;
        const s = sub(p, a!.pos);
        const u = dot(s, h) / det;
        const q = cross(s, e1);
        const v = dot(way, q) / det;
        const t = dot(e2, q) / det;
        if (u >= 0 && v >= 0 && u + v <= 1 && t >= 0 && t <= THROUGH_FT && (best === null || t < best)) best = t;
      }
  return best;
}

/** A sill found by a floor's edge, brought onto the wall behind it: an edge is where people stop, a little before the wall. */
function ontoWall(on: InteriorOn, at: api.Mat4, outline: readonly api.Corner[]): api.Mat4 {
  const walls = api.wallsAt(on.design, on.companion, at, outline);
  const { min, max } = outlineBox(outline);
  const from = placed(at, [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, 0]);
  const by = wallAlong(on.design, walls.map((w) => w.part), from, times(col(at, 2), -1));
  return by === null ? at : facing(col(at, 2), col(at, 1), toward(col(at, 3), col(at, 2), -by));
}

/** A doorway at the foot of an edge, +z into its room. */
function atEdge(on: InteriorOn, row: api.RoomRow, n: NearEdge, up: V3, seen: V3): api.Mat4 | null {
  const across = squareTo(cross(up, sub(n.edge.b, n.edge.a)), up);
  if (!across) return null;
  // The room is where its walked space is, not where the click was: between that space's edge and the wall there is a strip of floor.
  const held = (way: number): boolean => roomAt(on, toward(toward(n.at, across, 0.3 * way), up, HEIGHTS_FT[0])) === row;
  const [front, back] = [held(1), held(-1)];
  const inside = front !== back ? front : dot(sub(seen, n.at), across) > 0;
  return facing(inside ? across : times(across, -1), up, n.at);
}

// ------------------------------------------------------------------ in line with others

/** The line up the middle of a wall goes this far over what is put there. */
const MIDDLE_OVER_FT = 1.5;

/** The places other doors of these rooms have, +z as they face. */
function doorsOf(on: InteriorOn, rows: readonly (api.RoomRow | null)[]): readonly api.Mat4[] {
  const e = on.companion.rooms;
  if (!e) return [];
  const keys = new Set(rows.flatMap((r) => (r?.key ? [r.key] : [])));
  return Object.values(e.links).flatMap((l) => {
    if (!['door', 'opening', 'entrance'].includes(l.kind) || l.gap || !l.ends.some((x) => 'room' in x && keys.has(x.room))) return [];
    const at = placeOf(e, l.ends[0]!);
    return at ? [at] : [];
  });
}

/** `at` moved along its wall to be in line with the nearest of the others, and the place it lines up with. */
function linedUp(at: api.Mat4, others: readonly api.Mat4[], beside: readonly V3[], within: number): { readonly by: number; readonly with: V3 } | null {
  const [x, z] = [col(at, 0), col(at, 2)];
  let best: { by: number; with: V3 } | null = null;
  const see = (p: V3): void => {
    const by = dot(sub(p, col(at, 3)), x);
    if (Math.abs(by) <= within && (!best || Math.abs(by) < Math.abs(best.by))) best = { by, with: p };
  };
  for (const o of others) if (Math.abs(dot(col(o, 2), z)) > SAME_WAY && Math.abs(dot(sub(col(o, 3), col(at, 3)), z)) > 1) see(col(o, 3));
  for (const p of beside) see(p);
  return best;
}

const SPAN_Z_TOL = 0.2;
const SPAN_Y_TOL = 0.5;
const SPAN_GAP_TOL = 0.15;
const SPAN_SLOPE_TOL = 0.1;

/** The full collinear wall span containing `n.edge` in `at`'s x-axis, merging contiguous collinear edges across piece seams. */
export function collinearSpan(edges: readonly api.RoomEdge[], n: NearEdge, at: api.Mat4): [number, number] {
  const ea = into(at, n.edge.a);
  const eb = into(at, n.edge.b);
  // Compare against the edge's own Z depth in `at`: a wall hit often sits 1-2 ft outside the walked space edge.
  const zRef = (ea[2] + eb[2]) / 2;
  let [lo, yLo] = ea[0] <= eb[0] ? [ea[0], ea[1]] : [eb[0], eb[1]];
  let [hi, yHi] = ea[0] <= eb[0] ? [eb[0], eb[1]] : [ea[0], ea[1]];
  const candidates: { x0: number; x1: number; y0: number; y1: number; used: boolean }[] = [];
  for (const e of edges) {
    if (e === n.edge) continue;
    const pa = into(at, e.a);
    const pb = into(at, e.b);
    if (Math.abs(pa[2] - zRef) > SPAN_Z_TOL || Math.abs(pb[2] - zRef) > SPAN_Z_TOL) continue;
    const dx = Math.abs(pb[0] - pa[0]);
    if (dx <= 1e-4 || Math.abs(pb[2] - pa[2]) > dx * SPAN_SLOPE_TOL) continue;
    const [x0, y0] = pa[0] <= pb[0] ? [pa[0], pa[1]] : [pb[0], pb[1]];
    const [x1, y1] = pa[0] <= pb[0] ? [pb[0], pb[1]] : [pa[0], pa[1]];
    candidates.push({ x0, x1, y0, y1, used: false });
  }
  let changed = true;
  while (changed) {
    changed = false;
    for (const c of candidates) {
      if (c.used || c.x0 > hi + SPAN_GAP_TOL || c.x1 < lo - SPAN_GAP_TOL) continue;
      const extendsLo = c.x0 < lo;
      const extendsHi = c.x1 > hi;
      const yOk = extendsLo && extendsHi
        ? Math.abs(c.y0 - yLo) <= SPAN_Y_TOL || Math.abs(c.y1 - yHi) <= SPAN_Y_TOL
        : extendsLo
          ? Math.abs(c.y1 - yLo) <= SPAN_Y_TOL
          : extendsHi
            ? Math.abs(c.y0 - yHi) <= SPAN_Y_TOL
            : Math.abs(c.y0 - yLo) <= SPAN_Y_TOL || Math.abs(c.y1 - yHi) <= SPAN_Y_TOL;
      if (!yOk) continue;
      c.used = true;
      changed = true;
      if (extendsLo) {
        lo = c.x0;
        yLo = c.y0;
      }
      if (extendsHi) {
        hi = c.x1;
        yHi = c.y1;
      }
    }
  }
  return [lo, hi];
}

/** How far along a straight wall a doorway has to go so that it doesn't run past the wall's end. */
function heldToWall(edges: readonly api.RoomEdge[], n: NearEdge, at: api.Mat4, width: number): number {
  if (edges.filter((e) => e.key === n.edge.key).length > 1) return 0; // a flat of a curve
  const [a, b] = collinearSpan(edges, n, at);
  if (b - a <= width) return (a + b) / 2;
  return Math.max(0, a + width / 2) + Math.min(0, b - width / 2);
}

// ------------------------------------------------------------------ the questions

const MIDDLED: ReadonlySet<InWall> = new Set<InWall>(['window', 'entrance']);
const name = (r: api.RoomRow | null): string | null => r?.name ?? null;

/** Where the thing asked about would stand (InteriorAsks 'doorway'). */
export function doorwayAt(on: InteriorOn, a: InteriorAsks['doorway']['ask']): Doorway | null {
  return 'parts' in a.on ? madeDoor(on, a.on.parts) : inWall(on, a, a.on);
}

function inWall(on: InteriorOn, a: InteriorAsks['doorway']['ask'], hit: Extract<DoorwayOn, { at: V3 }>): Doorway | null {
  const n = unit(hit.normal);
  if (!n) return null;
  const { byPart } = roomsOf(on);
  const box = outlineBox(a.outline);
  const [width, height] = [box.max[0] - box.min[0], box.max[1] - box.min[1]];

  // The room it was seen from: whose wall it is, or whose space is before it. Else it was seen from outside, and the room is behind.
  const owner = hit.part === null ? null : (byPart.get(hit.part) ?? null);
  const felt = (way: V3): api.RoomRow | null => {
    for (const far of [0.3, 1, 2, 3, 4.5, 6]) {
      const r = roomAt(on, toward(hit.at, way, far));
      if (r) return r;
    }
    return null;
  };
  let first = owner && owner.kind !== 'look-only' ? owner : (felt(n) ?? owner);
  const outside = first === null;
  let up = upIn(on, first, toward(hit.at, n, 2));
  if (outside) {
    first = roomAlong(on, hit.at, times(n, -1), [0, 0, 0], null) ?? roomAlong(on, hit.at, times(n, -1), [0, 0, -1], null);
    up = upIn(on, first, toward(hit.at, n, -3));
  }
  if (!first && a.of !== 'entrance') return null;
  // A room is there, but further in than an entrance reaches: said so, or the user looks for a room that isn't missing.
  const tooFar = first ? null : name(roomAlong(on, hit.at, times(n, -1), [0, 0, 0], null, TOLD_FT) ?? roomAlong(on, hit.at, times(n, -1), [0, 0, -1], null, TOLD_FT));
  const inward = outside ? times(n, -1) : n;
  const edges = first ? edgesOf(on, first) : [];
  const near = nearEdge(edges, hit.at, up);

  const surface = a.surface ?? 'auto';
  let at: api.Mat4 | null = null;
  let hatch = false;
  let edge: NearEdge | null = near;
  if (Math.abs(dot(n, up)) > FLAT) {
    // On a floor or a ceiling: the wall by it, or a hatch in it.
    const canHatch = surface !== 'wall' && a.of !== 'corridor' && a.of !== 'lift';
    const canWall = surface !== 'hatch';
    // Only a tool that has the choice of Wall and Floor / Ceiling keeps to the very foot of the wall on Auto; for a door or a window a click beside the wall means the wall.
    const wallReach = canHatch && a.surface === 'auto' ? Math.min(a.reachFt, 0.5) : a.reachFt;
    if (canWall && first && near && near.off <= wallReach) {
      const foot = atEdge(on, first, near, up, hit.at);
      at = foot && ontoWall(on, foot, a.outline.map((c) => ({ ...c, at: [c.at[0], c.at[1] - box.min[1]] as api.Vec2 })));
    }
    // A window there is a skylight, or one looks down through it.
    if (!at && canHatch) {
      hatch = true;
      edge = null;
      const y = squareTo(first ? col(recordOf(on, first)?.frame ?? facing([0, 0, 1], [0, 1, 0], hit.at), 1) : [0, 1, 0], inward) ?? anyAcross(inward);
      at = facing(inward, y, hit.at);
    }
    if (!at) return null;
  } else {
    if (surface === 'hatch') return null;
    // A door stands upright in a wall that leans; a window lies in it.
    const z = a.of === 'window' ? inward : squareTo(inward, up)!;
    const y = squareTo(up, z) ?? up;
    const down = edge ? dot(sub(edge.at, hit.at), up) : first ? floorUnder(on, first, toward(hit.at, z, 2), up) : null;
    const onFloor = !MIDDLED.has(a.of) || (a.of === 'entrance' && down !== null && Math.abs(down + height / 2) <= TO_FLOOR_FT);
    at = facing(z, y, onFloor && down !== null ? toward(hit.at, up, down) : MIDDLED.has(a.of) ? toward(hit.at, y, -height / 2) : hit.at);
  }

  if (a.of === 'window' && !hatch && Math.abs(dot(n, up)) > FLAT) at = facing(col(at, 2), col(at, 1), toward(col(at, 3), up, WINDOW_OVER_FT));

  // `at` is on the sill here, whatever the kind.
  let line: Doorway['line'] = null;
  let middle = false;
  const across = (r: api.RoomRow | null): api.RoomRow | null => roomAlong(on, col(at!, 3), times(col(at!, 2), -1), hatch ? [0, 0, 0] : up, r);
  let second = across(first);
  if (!hatch) {
    const slide = (by: number): void => void (at = facing(col(at!, 2), col(at!, 1), toward(col(at!, 3), col(at!, 0), by)));
    if (edge) slide(heldToWall(edges, edge, at, width));
    if (a.lineUpFt !== null) {
      const baseAt = at;
      const to = linedUp(at, doorsOf(on, [first, second]), a.beside ?? [], a.lineUpFt);
      if (to && (!edge || Math.abs(heldToWall(edges, edge, facing(col(at, 2), col(at, 1), toward(col(at, 3), col(at, 0), to.by)), width)) < 1e-6)) {
        slide(to.by);
        line = [toward(to.with, up, 0.1), toward(col(at, 3), up, 0.1)];
      }
      // The middle of a straight wall comes before the other doors.
      if (edge && edges.filter((e) => e.key === edge!.edge.key).length === 1) {
        const [lo, hi] = collinearSpan(edges, edge, baseAt);
        const by = (lo + hi) / 2;
        if (Math.abs(by) <= a.lineUpFt) {
          at = baseAt;
          slide(by);
          line = [col(at, 3), toward(col(at, 3), up, height + MIDDLE_OVER_FT)];
          middle = true;
        }
      }
    }
    second = across(first);
  }
  const sill = at;
  if (MIDDLED.has(a.of) || hatch) at = MIDDLED.has(a.of) && !hatch ? facing(col(at, 2), col(at, 1), toward(col(at, 3), col(at, 1), height / 2)) : at;
  const outline = hatch && !MIDDLED.has(a.of) ? a.outline.map((c) => ({ ...c, at: [c.at[0], c.at[1] - (box.min[1] + box.max[1]) / 2] as api.Vec2 })) : a.outline;
  // An entrance leads outside, whatever is behind the hull's other face.
  return told(on, { at, outline, first, second: a.of === 'entrance' ? null : second, seenOutside: outside || a.of === 'entrance', line, middle, hatch, up, drop: a.of === 'entrance' ? api.entranceDrop(on.design, sill) : null, tooFar });
}

/** Down to the floor from `p`, under 0; null where no walked space is. */
function floorUnder(on: InteriorOn, row: api.RoomRow, p: V3, up: V3): number | null {
  if (row.kind === 'look-only') {
    const r = recordOf(on, row);
    return r ? dot(sub(col(r.frame, 3), p), up) : null;
  }
  const h = api.heightAboveFloor(on.design, p, null, up);
  return h > 0 ? -h : null;
}

function told(on: InteriorOn, w: { at: api.Mat4; outline: readonly api.Corner[]; first: api.RoomRow | null; second: api.RoomRow | null; seenOutside: boolean; line: Doorway['line']; middle?: boolean; hatch: boolean; up: V3; drop: api.EntranceDrop | null; tooFar?: string | null }): Doorway {
  const { min, max } = outlineBox(w.outline);
  const middle = placed(w.at, [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, 0]);
  const open = w.seenOutside || [2, 4, THROUGH_FT].some((far) => !api.isInsideShip(on.design, toward(middle, col(w.at, 2), -far)));
  return {
    at: w.at, outline: w.outline, from: w.first && roomIdOf(w.first), to: w.second ? roomIdOf(w.second) : open ? 'outside' : null, names: [name(w.first), name(w.second)],
    walls: api.wallsAt(on.design, on.companion, w.at, w.outline), line: w.line, ...(w.middle ? { middle: true } : {}), hatch: w.hatch, drop: w.drop, tooFar: w.tooFar ?? null,
  };
}

/** The place of a door that is there, or of the parts one will be made of: their frame, and the rooms on its two sides. */
function madeDoor(on: InteriorOn, parts: readonly number[]): Doorway | null {
  const faces = parts.flatMap((id) => {
    const p = api.getPart(on.design, id);
    return p ? api.facesOf(on.design, id, p.type === api.PART_TYPES.Door ? api.DOOR_STATES.Closed : null) : [];
  });
  if (!faces.length) return null;
  const f = api.leafFrame(faces);
  const sill = toward(f.center, f.up, -f.height / 2);
  const side = (way: V3): api.RoomRow | null => roomAlong(on, f.level ? f.center : sill, way, f.level ? [0, 0, 0] : f.up, null);
  const [front, back] = [side(f.n), side(times(f.n, -1))];
  const first = front ?? back;
  if (!first) return null;
  const at = facing(front ? f.n : times(f.n, -1), f.up, sill);
  return told(on, { at, outline: outlineOf('square', [f.width, f.height]), first, second: front && back !== front ? back : null, seenOutside: false, line: null, hatch: f.level, up: f.up, drop: null });
}

/** The room whose floor `p` is on. */
export function floorAt(on: InteriorOn, p: V3, up: V3): FloorAt | null {
  for (const h of HEIGHTS_FT) {
    const q = toward(p, up, h);
    const row = roomAt(on, q);
    if (!row) continue;
    const own = upIn(on, row, q);
    const over = api.heightAboveFloor(on.design, q, null, own);
    return { room: roomIdOf(row), name: row.name, at: over > 0 ? toward(q, own, -over) : p, up: own };
  }
  return null;
}

/** Where two rooms can be joined (InteriorAsks 'joining'). */
export function joiningOf(on: InteriorOn, refs: readonly [api.RoomRef, api.RoomRef], outline: readonly api.Corner[]): { door: api.Mat4 | null; corridor: readonly [api.Mat4, api.Mat4] | null } {
  const rows = refs.map((r) => rowOf(on, r));
  const none = { door: null, corridor: null };
  if (!rows[0] || !rows[1] || rows[0] === rows[1]) return none;
  const { min, max } = outlineBox(outline);
  const width = max[0] - min[0];
  const sides = rows.map((row) =>
    edgesOf(on, row!).flatMap((edge) => {
      const mid = between(edge.a, edge.b, 0.5);
      const up = upIn(on, row, toward(mid, [0, 0, 1], HEIGHTS_FT[0]));
      const l = long(sub(edge.b, edge.a));
      const across = squareTo(cross(up, sub(edge.b, edge.a)), up);
      if (l < width || !across) return [];
      const inward = roomAt(on, toward(toward(mid, across, 0.3), up, HEIGHTS_FT[0])) === row ? across : times(across, -1);
      return [{ edge, mid, up, inward, l, along: times(sub(edge.b, edge.a), 1 / l) }];
    }),
  );
  let door: { at: api.Mat4; room: number } | null = null;
  let way: { ends: [api.Mat4, api.Mat4]; far: number } | null = null;
  for (const a of sides[0]!)
    for (const b of sides[1]!) {
      const to = sub(b.mid, a.mid);
      const ahead = -dot(to, a.inward);
      // Where the two run beside each other, along the first.
      const [p, q] = [b.edge.a, b.edge.b].map((x) => dot(sub(x, a.edge.a), a.along)).sort((x, y) => x - y) as [number, number];
      const [lo, hi] = [Math.max(0, p), Math.min(a.l, q)];
      const facingEach = dot(a.inward, b.inward) < -SAME_WAY;
      const shared = facingEach && hi - lo >= width;
      const pa = shared ? toward(a.edge.a, a.along, (lo + hi) / 2) : a.mid;
      if (shared && ahead >= -0.1 && ahead <= THROUGH_FT && Math.abs(dot(to, a.up)) < 1 && (!door || hi - lo > door.room)) door = { at: facing(a.inward, a.up, pa), room: hi - lo };
      if (ahead <= 1 || dot(to, b.inward) <= 1) continue;
      const pb = shared ? add(b.mid, times(b.along, dot(sub(pa, b.mid), b.along))) : b.mid;
      // A way with bends counts longer than one that goes straight.
      const far = long(sub(pb, pa)) + (shared ? 0 : 10);
      if (!way || far < way.far) way = { ends: [facing(a.inward, a.up, pa), facing(b.inward, b.up, pb)], far };
    }
  const wall = (m: api.Mat4): api.Mat4 => ontoWall(on, m, outline);
  return { door: door && wall(door.at), corridor: way && [wall(way.ends[0]), wall(way.ends[1])] };
}

// ------------------------------------------------------------------ the links

function placeOf(e: api.RoomsEntry, x: api.LinkEnd): api.Mat4 | null {
  if (!('room' in x)) return x.at;
  const r = e.rooms[x.room];
  return r ? api.multiply(r.frame, x.at) : null;
}

const HEIGHT_OFFERS = ['slope', 'stairs', 'ladder', 'lift'] as const;
const JOINTS: ReadonlySet<string> = new Set(['door', 'opening', 'window', 'entrance']);

/** What mends a gap. Whether its sides meet, and whether there is a way round, are found by trying. */
function offersOf(on: InteriorOn, key: string, l: api.RoomLink, tryThem: boolean): LinkView['offers'] {
  if (!l.gap) return [];
  if (l.kind === 'lift') return ['lift'];
  const out: LinkView['offers'][number][] = [];
  if (tryThem) {
    try {
      trialEdits(on as never, [api.closeGap(key)], () => undefined);
      out.push('join');
    } catch {
      // They don't meet: the gap's own reason says why.
    }
    if (!out.length && JOINTS.has(l.kind) && l.ends.every((x) => 'room' in x) && api.findWay(on.design, on.companion, key)) out.push('way');
  }
  return l.gap.why === 'height' ? [...out, ...HEIGHT_OFFERS] : out;
}

function seatOf(on: InteriorOn, l: api.RoomLink, at: api.Mat4): JointSeat | null {
  const x = l.ends[0]!;
  const row = 'room' in x ? rowOf(on, x.room) : null;
  if (!row || l.planned || l.gap || !JOINTS.has(l.kind)) return null;
  const { min, max } = outlineBox(l.outline);
  const low = placed(at, [(min[0] + max[0]) / 2, min[1], 0]);
  const up = upIn(on, row, toward(toward(low, col(at, 2), 2.5), col(at, 1), 2));
  if (Math.abs(dot(up, col(at, 2))) > FLAT) return null;
  const edges = edgesOf(on, row);
  const n = nearEdge(edges, low, up);
  if (!n) return null;
  const straight = edges.filter((e) => e.key === n.edge.key).length === 1;
  const [left, right] = straight ? collinearSpan(edges, n, facing(col(at, 2), col(at, 1), low)) : [0, 0];
  return { wall: straight ? { alongFt: -left, ofFt: right - left } : null, overFt: dot(sub(low, n.at), up) };
}

/** The links with an end in `room`, or every link of the ship: each end's place in the ship, and for a gap what mends it. */
export function linksOf(on: InteriorOn, room: api.RoomRef | null): readonly LinkView[] {
  const e = on.companion.rooms;
  if (!e) return [];
  const key = room === null ? null : (rowOf(on, room)?.key ?? null);
  if (room !== null && key === null) return [];
  return Object.entries(e.links).flatMap(([k, l]): LinkView[] => {
    if (key !== null && !l.ends.some((x) => 'room' in x && x.room === key)) return [];
    const at = l.ends.map((x) => placeOf(e, x));
    const first = at.find((m) => m !== null);
    if (!first) return [];
    const whole = key !== null;
    return [{
      key: k,
      kind: l.kind,
      names: l.ends.map((x) => ('room' in x ? (e.rooms[x.room]?.name ?? null) : null)),
      rooms: l.ends.map((x) => ('room' in x && Object.hasOwn(e.rooms, x.room) ? x.room : null)),
      // An end whose room is gone is where the first one is.
      at: at.map((m) => m ?? first),
      gap: l.gap,
      offers: offersOf(on, k, l, whole),
      planned: l.planned,
      crew: l.crew,
      part: l.part,
      owned: whole ? api.ownedStates(on.design, on.companion, k) : [],
      seat: whole ? seatOf(on, l, first) : null,
    }];
  });
}

export const jointAnswers: AnswersOf<'links' | 'lifts' | 'walls' | 'way' | 'entranceDrop' | 'doorway' | 'joining' | 'floorAt'> = {
  lifts: (on) => api.liftDependents(on.design, on.companion),
  links: (on, a) => linksOf(on, a.room),
  walls: (on, a) => api.wallsAt(on.design, on.companion, a.at, a.outline),
  way: (on, a) => api.findWay(on.design, on.companion, a.link),
  entranceDrop: (on, a) => api.entranceDrop(on.design, a.at),
  doorway: (on, a) => doorwayAt(on, a),
  joining: (on, a) => joiningOf(on, a.rooms, a.outline),
  floorAt: (on, a) => floorAt(on, a.at, a.up),
};
