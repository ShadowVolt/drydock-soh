// SPDX-License-Identifier: MIT
// The new gate ship "Marram Light", phase 2b: geometry. The hull (hull.ts) with its openings, the three rooms as shells
// set in from the skin's own facets, their voids, doors with state frames, windows, seats and stations, berths,
// furniture, landing gear in its bays and the systems. Flat colours only: phase 3 textures. Feet, +y forward,
// +x starboard, z up. Every number is this design's own choice unless a source is named.
import {
  addDoorBetween, addLandingGear, addPartOfType, addWindow, addWindscreen, applyEdit, applyLook, checkDesign, CLEARANCES, facesOf,
  generateWalkPaths, hullVolume, multiply, newDesign, rotation, scaleShip, setDesignProperties, setFaceAttributes, setPads,
  splitLengthwise, transformFaces, translation, autoUV, uvReport,
  partTypeName, addBoardingRamp, addRampPath, type BoardingRampSpec, type Design, type Edit, type Face, type Mat4, type Part, type Vec3,
} from '@drydock-soh/core/api';
import { withFrames } from './frames';
import { FTL_MODULE, HOLD_ACCESS, MIN_QUALITY, SCALE, SENSOR_MODULE, shipName, shipStructure, SHIELD_MODULE, sizeSystems, TRANSPORTER_MODULE, WARP_CYCLE_S, type WarpBudget } from './systems';
export * from './systems';
import {
  AFTERBODY, at, BAYS, bellyZ, both, centroid, cross, dot, driveFaces, FOREBODY, hornFaces, hullFaces, KEEL, lanternDetail, lanternFaces, nacelleDetail,
  nacelleFaces, pylonFaces, sensorFaces, Shell, spineFaces, sub, TRANSOM_Y,
  type Bay, type Section,
} from './hull';

// ------------------------------------------------------------------ measures

/** The deck: 3.1 ft over the drawing's zero, 4.7 over the keel (gravity plating, tanks and the hold are under it). */
export const DECK = 3.1;
/** The flat of every ceiling: 9.6 ft over the deck, so its void (0.33 ft lower) clears the 9.19 ft a walk path needs (CLEARANCES.headroomFt). */
export const CEILING = DECK + 9.6;
/** Skin to inner face, measured square to each facet. */
const WALL = 0.9;
/** The upright part of a side wall ends this high; above it the shell follows the skin's own lean and bevel. */
const WALL_TOP = 11.1;
/** A room void stands this far in from its room's walls (the archive's habit is 0.66 ft, the wiki's guide 1.64: a choice between). */
const VOID_IN = 0.8;
const SEAT = DECK + CLEARANCES.operatorSeatHeightFt;
/** A seated eye: 2.5 ft above the hips (checks/operators.ts EYE_FT). */
export const EYE = SEAT + 2.5;
/** A standing operator's eye over the floor (the transporter's). */
const STANDING_EYE = 5.4;
/** The ground under the landed ship: 2.2 ft under the keel. */
export const GROUND = KEEL - 2.2;

export const ROOMS = {
  cockpit: { y0: 22.5, y1: 39.4 },
  cabin: { y0: TRANSOM_Y + 1.1, y1: 21.7 },
  apse: { y0: -12.6, y1: TRANSOM_Y + 1.1 },
} as const;
type RoomKey = keyof typeof ROOMS;
/** The command seat stands on a dais this high, so its eye clears the front seats' backs and sees further down over the sill (a choice). */
const DAIS = 0.9;
/**
 * Each station quad's centre. Measured on the hand-fixed copy (V10 parts 41-48, over the scale), where each quad was
 * turned square to its eye and its bottom edge set 0.06 ft clear of its desk (the user: "The displays are still a few
 * degrees too far, so they clip into the bottom of the console still").
 */
const SCREEN_AT: Record<string, Vec3> = {
  helm: [2.4, 36.91, 5.595], navigator: [-2.4, 36.91, 5.595], command: [0, 30.38, 6.251],
  engineer: [-12.005, 26, 5.728], command2: [12.005, 26, 5.728], engineer2: [-6.2, 20.559, 5.65],
  transporter: [8.6, -3.46, 7.187], designer: [10.383, 18.4, 6.209],
};
/**
 * The ramp's tread line [y, z] when the hatch is open: the deck's edge, then 40 degrees down to where the treads
 * steepen, then RAMP_LOWER_SLOPE on below the ground; then y RAMP_TREAD[2], where V10's crew path left the ground, 6 ft
 * past the foot (kept as the spec's pathPastFootFt, which no longer moves the crew path's end). Measured on the
 * hand-fixed copy's ramp barrier (V10 part 107, over the scale).
 */
const RAMP_TREAD = [[-6.4, DECK - 0.05], [-11.4, -1.1], -20.3] as const;
/** The lower treads' fall per foot of run (V10 part 107: 5.9 ft over 6.55). */
const RAMP_LOWER_SLOPE = 0.9;
/**
 * The hatch's boarding ramp (build/ramp.ts): the tread line from the sill, 0.05 ft inside the closed slab's outer face,
 * with the lower slope carried on well past the ground (the builder finds where it meets it); the ramp's room void from
 * 0.55 ft inside the doorway under a top that keeps the walk path's headroom down to the deck edge and falls to 4 ft at
 * the foot; the shut-state void from 1.5 ft outside the shut hatch under the stern's overhang; the crew path down to
 * just past the join plane (the builder's RAMP.crewEndPastJoinFt); the switches inside by the hatch and outside off
 * the ramp's outboard side, past its collision margin and clear of the hull's overhang. V10's shapes (the hand-fixed copy), each a choice. The ramp is
 * measured as the ship will be, scaled by SCALE (finishShip builds at scale 1 and scales after, as buildShip does).
 */
function rampSpec(laterScale: number): BoardingRampSpec {
  const [edge, knee, toe] = RAMP_TREAD;
  const foot = knee[0] - (knee[1] - GROUND) / RAMP_LOWER_SLOPE;
  return {
    out: '-y',
    surface: [[-5.75, edge[1]], edge, knee, [knee[0] - 10, knee[1] - 10 * RAMP_LOWER_SLOPE]],
    roomInner: -5.2, roomTop: [[-5.2, CEILING - 2.2], [-8.6, CEILING - 2.2], [-14.6, 4.0]],
    shutInner: -7.3, shutTop: [[-7.3, CEILING - 0.2], [-9.0, CEILING - 0.2], [-20.5, 6]],
    pathPastFootFt: foot - toe,
    switches: { inside: [-10.9, -4.2, 0], outside: [-16.0 / laterScale, -9.6 / laterScale, 0] },
    group: 'Cabin',
    laterScale,
  };
}
/** The pad's middle. */
export const PAD: Vec3 = [0, -8.6, DECK];

type Colour = readonly [number, number, number];
const paint = (c: Colour): { spec: number; a: number; r: number; g: number; b: number; pad: number } =>
  ({ spec: 1, a: 65535, r: Math.round(c[0] * 65535), g: Math.round(c[1] * 65535), b: Math.round(c[2] * 65535), pad: 0 });
export const COLOURS = {
  hull: [0.72, 0.74, 0.76], brim: [0.52, 0.55, 0.58], trim: [0.30, 0.33, 0.37], glow: [1.0, 0.55, 0.2], blue: [0.35, 0.65, 1.0],
  wall: [0.62, 0.63, 0.62], floor: [0.20, 0.23, 0.27], ceiling: [0.74, 0.75, 0.74], frame: [0.72, 0.45, 0.22], light: [1.0, 0.97, 0.9],
  seat: [0.14, 0.30, 0.34], console: [0.16, 0.17, 0.19], screen: [0.25, 0.55, 0.75], bunk: [0.55, 0.50, 0.42], sheet: [0.80, 0.80, 0.76],
  pad: [0.85, 0.87, 0.9], amber: [1.0, 0.72, 0.2], locker: [0.45, 0.48, 0.5], gear: [0.25, 0.26, 0.28], table: [0.5, 0.42, 0.33], case: [0.38, 0.44, 0.3],
} as const satisfies Record<string, Colour>;

// ------------------------------------------------------------------ convex shells from planes

/** Keep the side where n . p <= d. */
interface Plane { n: Vec3; d: number; tag: string }
interface Poly { pts: Vec3[]; tag: string; towards?: Vec3 }

const unit = (v: Vec3): Vec3 => { const l = Math.hypot(v[0], v[1], v[2]); return [v[0] / l, v[1] / l, v[2] / l]; };
const near = (a: Vec3, b: Vec3, eps: number): boolean => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) < eps;
/** The plane through three points, facing away from `inside`, moved `inset` towards it. */
const planeOf = (a: Vec3, b: Vec3, c: Vec3, inside: Vec3, inset: number, tag: string): Plane => {
  let n = unit(cross(sub(b, a), sub(c, a)));
  if (dot(n, sub(a, inside)) < 0) n = [-n[0], -n[1], -n[2]];
  return { n, d: dot(n, a) - inset, tag };
};
const axisPlane = (axis: 0 | 1 | 2, sign: 1 | -1, where: number, tag: string): Plane =>
  ({ n: axis === 0 ? [sign, 0, 0] : axis === 1 ? [0, sign, 0] : [0, 0, sign], d: sign * where, tag });

/** The part of a convex polygon on a plane's kept side; `cut` is set when any of it was cut away. */
function clip(pts: readonly Vec3[], pl: Plane, cut?: { any: boolean }): Vec3[] {
  const eps = 1e-7, out: Vec3[] = [];
  for (let i = 0; i < pts.length; i++) {
    const a = at(pts, i), b = at(pts, (i + 1) % pts.length);
    const da = dot(pl.n, a) - pl.d, db = dot(pl.n, b) - pl.d;
    if (da <= eps) out.push(a); else if (cut) cut.any = true;
    if ((da < -eps && db > eps) || (da > eps && db < -eps)) { const t = da / (da - db); out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]); }
  }
  return out.length >= 3 ? out : [];
}

/** The convex solid inside every plane, as tagged polygons. */
function polytope(planes: readonly Plane[]): Poly[] {
  const B = 300;
  let polys: Poly[] = ([
    [[B, -B, -B], [B, B, -B], [B, B, B], [B, -B, B]], [[-B, -B, -B], [-B, B, -B], [-B, B, B], [-B, -B, B]],
    [[-B, B, -B], [B, B, -B], [B, B, B], [-B, B, B]], [[-B, -B, -B], [B, -B, -B], [B, -B, B], [-B, -B, B]],
    [[-B, -B, B], [B, -B, B], [B, B, B], [-B, B, B]], [[-B, -B, -B], [B, -B, -B], [B, B, -B], [-B, B, -B]],
  ] as Vec3[][]).map((pts) => ({ pts, tag: 'box' }));
  for (const pl of planes) {
    const next: Poly[] = [];
    const cut = { any: false };
    for (const poly of polys) { const pts = clip(poly.pts, pl, cut); if (pts.length) next.push({ pts, tag: poly.tag }); }
    if (cut.any) {
      const on: Vec3[] = [];
      for (const p of next) for (const q of p.pts) if (Math.abs(dot(pl.n, q) - pl.d) < 1e-6 && !on.some((o) => near(o, q, 1e-5))) on.push(q);
      if (on.length >= 3) {
        const c = centroid(on);
        const u = unit(sub(at(on, 0), c)), v = cross(pl.n, u);
        const angle = (p: Vec3): number => Math.atan2(dot(sub(p, c), v), dot(sub(p, c), u));
        on.sort((p, q) => angle(p) - angle(q));
        next.push({ pts: on, tag: pl.tag });
      }
    }
    polys = next;
  }
  // Drop corners closer than a hundredth of a foot and slivers.
  return polys.map((p) => ({ tag: p.tag, pts: p.pts.filter((q, i) => !near(q, at(p.pts, (i + p.pts.length - 1) % p.pts.length), 0.01)) })).filter((p) => p.pts.length >= 3);
}

const corner = (s: Section, i: number, m = 1): Vec3 => { const p = at(s.side, i); return [m * p[0], s.y, p[1]]; };

/** The skin's facets between two sections, starboard and port, as planes moved `inset` inwards. */
function skinPlanes(a: Section, b: Section, inset: number, inside: Vec3, roof: boolean): Plane[] {
  const out: Plane[] = [];
  for (const m of [1, -1]) {
    // The wall (the last facet but one) and the bevel under the roof's edge, the bevel as its two triangles.
    out.push(planeOf(corner(a, -3, m), corner(a, -2, m), corner(b, -3, m), inside, inset, 'lean'));
    out.push(planeOf(corner(a, -2, m), corner(a, -1, m), corner(b, -2, m), inside, inset, 'bevel'));
    out.push(planeOf(corner(a, -1, m), corner(b, -1, m), corner(b, -2, m), inside, inset, 'bevel'));
  }
  if (roof) out.push(planeOf(corner(a, -1), corner(a, -1, -1), corner(b, -1), inside, inset, 'pane'));
  return out;
}

/** Where the skin's wall facet between two sections, moved `inset` in, is at height z and station y. */
const wallX = (a: Section, b: Section, inset: number, y: number, z: number): number => {
  const pl = planeOf(corner(a, -3), corner(a, -2), corner(b, -3), [0, (a.y + b.y) / 2, 6], inset, '');
  return (pl.d - pl.n[1] * y - pl.n[2] * z) / pl.n[0];
};

const SILL = at(FOREBODY, 1), BROW = at(FOREBODY, 2), NAPE = at(FOREBODY, 3), BARB = at(FOREBODY, 4), TRANSOM = at(FOREBODY, 5);
/** The cockpit's and the cabin's upright wall (its inner face) at station y, starboard. */
const cw = (y: number): number => wallX(BROW, NAPE, WALL, y, WALL_TOP);
const kw = (y: number): number => wallX(NAPE, TRANSOM, WALL, y, WALL_TOP);

/** The planes of one room's shell (`inset` 0) or of its void (`inset` VOID_IN). */
function roomPlanes(room: RoomKey, inset: number): Plane[] {
  const { y0, y1 } = ROOMS[room];
  const t = WALL + inset;
  const mid: Vec3 = [0, (y0 + y1) / 2, 7];
  const out: Plane[] = [
    axisPlane(2, -1, DECK, 'floor'), axisPlane(2, 1, CEILING - (inset ? CLEARANCES.voidCeilingInsetFt : 0), 'ceiling'),
    axisPlane(1, -1, y0 + inset, 'aft'), axisPlane(1, 1, y1 - inset, 'fore'),
  ];
  const upright = (a: Section, b: Section, ya: number, yb: number): void => {
    for (const m of [1, -1]) out.push(planeOf([m * wallX(a, b, t, ya, WALL_TOP), ya, 0], [m * wallX(a, b, t, yb, WALL_TOP), yb, 0], [m * wallX(a, b, t, ya, WALL_TOP), ya, 5], mid, 0, 'wall'));
  };
  if (room === 'cockpit') {
    upright(BROW, NAPE, BROW.y, y0);
    out.push(...skinPlanes(BROW, NAPE, t, mid, false), ...skinPlanes(SILL, BROW, t, mid, true));
  } else if (room === 'cabin') {
    upright(NAPE, TRANSOM, y1, y0);
    out.push(...skinPlanes(BROW, NAPE, t, mid, false), ...skinPlanes(NAPE, BARB, t, mid, false), ...skinPlanes(BARB, TRANSOM, t, mid, false));
  } else {
    const a = at(AFTERBODY, 0), b = at(AFTERBODY, 1);
    for (const m of [1, -1] as const) out.push(axisPlane(0, m, m * (at(b.side, 2)[0] - t), 'wall'));
    out.push(...skinPlanes(a, b, t, mid, false));
  }
  return out;
}

/** A room's section at station y: its outline there, in order round it. */
function sectionAt(room: RoomKey, y: number): Vec3[] {
  const cutAt = polytope([...roomPlanes(room, 0).filter((p) => p.tag !== 'fore'), axisPlane(1, 1, y, 'cut')]).find((p) => p.tag === 'cut');
  if (!cutAt) throw new Error(`no section of the ${room} at ${y}`);
  return cutAt.pts;
}

/** A convex outline in a plane of constant y, moved in by `t` (out when negative): each side keeps its direction. */
function inset(pts: readonly Vec3[], t: number): Vec3[] {
  const c = centroid(pts);
  const line = (i: number): { p: Vec3; d: Vec3 } => {
    const a = at(pts, i), b = at(pts, (i + 1) % pts.length);
    const d = unit(sub(b, a));
    let n: Vec3 = [-d[2], 0, d[0]];
    if (dot(n, sub(c, a)) < 0) n = [-n[0], 0, -n[2]];
    return { p: [a[0] + n[0] * t, a[1], a[2] + n[2] * t], d };
  };
  return pts.map((_, i) => {
    const e0 = line((i + pts.length - 1) % pts.length), e1 = line(i);
    const den = e0.d[0] * e1.d[2] - e0.d[2] * e1.d[0];
    if (Math.abs(den) < 1e-9) return e1.p;
    const s = ((e1.p[0] - e0.p[0]) * e1.d[2] - (e1.p[2] - e0.p[2]) * e1.d[0]) / den;
    return [e0.p[0] + e0.d[0] * s, e0.p[1], e0.p[2] + e0.d[2] * s];
  });
}
/** The sides of an outline that lie on the deck. */
const onDeck = (pts: readonly Vec3[]): number[] => pts.map((p, i) => (p[2] < DECK + 1e-3 && at(pts, (i + 1) % pts.length)[2] < DECK + 1e-3 ? i : -1)).filter((i) => i >= 0);

// ------------------------------------------------------------------ building

class Builder {
  d: Design;
  readonly log: string[] = [];
  constructor(name: string, structure: 'Starship' | 'Spaceship') { this.d = applyEdit(newDesign('spacecraft', name), setDesignProperties({ structure })).design; }
  /** Applies an edit; the ids of the parts it added. */
  run(e: Edit): number[] {
    const before = new Set(this.d.parts.map((p) => p.id));
    const r = applyEdit(this.d, e);
    this.d = r.design;
    for (const n of ((r as { change?: { notes?: string[] } }).change?.notes ?? [])) this.log.push(`note: ${n}`);
    return this.d.parts.map((p) => p.id).filter((id) => !before.has(id));
  }
  /** The one part an edit adds. */
  one(e: Edit): number {
    const id = this.run(e)[0];
    if (id === undefined) throw new Error('the edit added no part');
    return id;
  }
  /** Tries an edit that the tool may refuse; the refusal is kept in the log. */
  attempt(what: string, e: () => Edit): number[] {
    try { return this.run(e()); } catch (err) { this.log.push(`REFUSED ${what}: ${(err as Error).message}`); return []; }
  }
  /** A part of flat-coloured faces: [faces, colour, glow?] sets. */
  solid(type: string, group: string, sets: readonly (readonly [Face[], Colour, number?])[]): number {
    const faces = sets.flatMap((s) => s[0]);
    const id = this.one(addPartOfType(type, { faces }, undefined, { group }));
    let n = 0;
    for (const [f, c, glowAmount] of sets) {
      const idx = f.map((_, i) => n + i); n += f.length;
      if (idx.length) this.run(setFaceAttributes(id, idx, glowAmount ? { paint: paint(c), selfIllumination: glowAmount } : { paint: paint(c) }));
    }
    if (type === 'Mesh') this.run(applyLook([{ part: id }], 'flat colour'));
    return id;
  }
  /**
   * Gives a door or a gear leg a mesh for every state from 0 to 10 (AuScDoor::STATES and AuScLandingGear::STATES,
   * OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4501-4519 and 4823-4839: closed or extended, nine steps of 10%, open or retracted). The edits can only
   * replace a state the part already has, so the part's body is written anew (frames.ts).
   */
  frames(id: number, frames: readonly (readonly Face[])[]): void {
    this.d = withFrames(this.d, id, frames);
  }
}

const boxF = (min: Vec3, max: Vec3): Face[] => new Shell().box(min, max).faces();
const moved = (faces: readonly Face[], m: Mat4): Face[] => [...transformFaces(faces, m)];
/** A turn of `degrees` about the line through `p` along `axis`. */
const turnAbout = (p: Vec3, axis: Vec3, degrees: number): Mat4 => multiply(translation(p), multiply(rotation(axis, degrees), translation([-p[0], -p[1], -p[2]])));

/**
 * Gives every face its own place on one sheet, the same in every state: the faces are sorted by the way they look (six
 * ways, a cell of a 3 by 2 sheet each) and laid there as seen from that side, to the scale of the whole shape. A door
 * leaf's outer face, its inner face and its edges so each have somewhere to be painted in phase 3.
 */
function placed(faces: readonly Face[]): Face[] {
  const pts = faces.flatMap((f) => f.tris.flat().map((v) => v.pos));
  const lo = [0, 1, 2].map((k) => Math.min(...pts.map((p) => at(p, k)))), hi = [0, 1, 2].map((k) => Math.max(...pts.map((p) => at(p, k))));
  const span = (k: number, v: number): number => (v - at(lo, k)) / Math.max(at(hi, k) - at(lo, k), 1e-6);
  return faces.map((f): Face => {
    const t = at(f.tris, 0);
    const n = cross(sub(at(t, 1).pos, at(t, 0).pos), sub(at(t, 2).pos, at(t, 0).pos));
    const k = Math.abs(n[0]) >= Math.abs(n[1]) && Math.abs(n[0]) >= Math.abs(n[2]) ? 0 : Math.abs(n[1]) >= Math.abs(n[2]) ? 1 : 2;
    const cell = k * 2 + (at(n, k) < 0 ? 1 : 0);
    const [ku, kv] = k === 0 ? [1, 2] : k === 1 ? [0, 2] : [0, 1];
    const cx = cell % 3, cy = Math.floor(cell / 3);
    return { ...f, tris: f.tris.map((tri) => tri.map((v) => ({ ...v, uv: [(cx + 0.02 + 0.96 * span(ku, at(v.pos, ku))) / 3, (cy + 0.02 + 0.96 * span(kv, at(v.pos, kv))) / 2] as const }))) };
  });
}

const bounds = (faces: readonly Face[]): { min: Vec3; max: Vec3 } => {
  const pts = faces.flatMap((f) => f.tris.flat().map((v) => v.pos));
  const ext = (k: 0 | 1 | 2, f: (...v: number[]) => number): number => f(...pts.map((p) => p[k]));
  return { min: [ext(0, Math.min), ext(1, Math.min), ext(2, Math.min)], max: [ext(0, Math.max), ext(1, Math.max), ext(2, Math.max)] };
};

/** A seat for an operator whose hips are at `at`, facing `dir` (a level unit vector): a foot, a post, a cushion and a back. */
function seatFaces(hips: Vec3, dir: readonly [number, number]): Face[] {
  const [fx, fy] = dir, rx = fy, ry = -fx;
  const s = new Shell();
  const block = (f0: number, f1: number, r0: number, r1: number, z0: number, z1: number): void => {
    const c = (f: number, r: number, z: number): Vec3 => [hips[0] + fx * f + rx * r, hips[1] + fy * f + ry * r, z];
    const a = [c(f0, r0, z0), c(f1, r0, z0), c(f1, r1, z0), c(f0, r1, z0)], b = [c(f0, r0, z1), c(f1, r0, z1), c(f1, r1, z1), c(f0, r1, z1)];
    s.band(a, b).add(a, centroid(b)).add(b, centroid(a));
  };
  const top = hips[2] - 0.05;
  block(-0.6, 0.6, -0.6, 0.6, DECK, DECK + 0.12);          // foot plate
  block(-0.2, 0.2, -0.2, 0.2, DECK + 0.12, top - 0.4);     // post
  block(-0.8, 0.9, -0.85, 0.85, top - 0.4, top);           // cushion: its top just under the hips
  block(-1.1, -0.8, -0.85, 0.85, top - 0.4, top + 2.1);    // back
  block(-0.75, 0.5, -1.0, -0.85, top, top + 0.65);         // arms
  block(-0.75, 0.5, 0.85, 1.0, top, top + 0.65);
  return s.faces();
}

/**
 * A console under a station's screen: a sloped top on two legs with feet and a back panel, open under for the knees.
 * `screen` is the screen's middle, `dir` the way the operator looks.
 */
function deskFaces(screen: Vec3, dir: readonly [number, number], width: number, depth = 1.6): Face[] {
  const [fx, fy] = dir, rx = fy, ry = -fx;
  const c = (f: number, r: number, z: number): Vec3 => [screen[0] + fx * f + rx * r, screen[1] + fy * f + ry * r, z];
  const w = width / 2, lo = screen[2] - 0.55, hi = screen[2] + 0.45, d = depth / 2;
  const s = new Shell();
  const wedge = (r0: number, r1: number, under: number): void => {
    s.tube([[c(-d, r0, lo - under), c(d, r0, hi - under), c(d, r0, hi - 0.06), c(-d, r0, lo - 0.06)], [c(-d, r1, lo - under), c(d, r1, hi - under), c(d, r1, hi - 0.06), c(-d, r1, lo - 0.06)]]);
  };
  wedge(-w, w, 0.4);                                                                         // the top
  for (const r of [-w, w - 0.15]) {
    s.tube([[c(-d + 0.3, r, DECK + 0.1), c(d, r, DECK + 0.1), c(d, r, hi - 0.4), c(-d + 0.3, r, lo - 0.3)], [c(-d + 0.3, r + 0.15, DECK + 0.1), c(d, r + 0.15, DECK + 0.1), c(d, r + 0.15, hi - 0.4), c(-d + 0.3, r + 0.15, lo - 0.3)]]); // a leg
    s.tube([[c(-d - 0.1, r - 0.1, DECK), c(d, r - 0.1, DECK), c(d, r + 0.25, DECK), c(-d - 0.1, r + 0.25, DECK)], [c(-d - 0.1, r - 0.1, DECK + 0.1), c(d, r - 0.1, DECK + 0.1), c(d, r + 0.25, DECK + 0.1), c(-d - 0.1, r + 0.25, DECK + 0.1)]]); // its foot
  }
  s.tube([[c(d - 0.1, -w + 0.15, DECK + 0.6), c(d, -w + 0.15, DECK + 0.6), c(d, -w + 0.15, hi - 0.4), c(d - 0.1, -w + 0.15, hi - 0.4)], [c(d - 0.1, w - 0.15, DECK + 0.6), c(d, w - 0.15, DECK + 0.6), c(d, w - 0.15, hi - 0.4), c(d - 0.1, w - 0.15, hi - 0.4)]]); // back panel
  return s.faces();
}

export interface Built {
  design: Design;
  log: string[];
  ids: Record<string, number>;
  eyes: Record<string, Vec3>;
  /** Every station screen's eye: the seated ones (hips + 2.5 ft) and the transporter operator standing (5.4 ft over the floor). */
  screenEyes: Record<string, Vec3>;
  stations: Record<string, number>;
  /** What the report needs to know of the hatch's stair and the gear. */
  stair: { pitchDeg: number; lengthFt: number; footY: number; x0: number; x1: number };
  /** The volume given to each system, m3. */
  volumes: Record<string, number>;
  /** Furniture faces by kind, for the finish to texture: a part and the faces of it. */
  fit: { part: number; faces: number[]; kind: 'seat' | 'console' }[];
  /** What warp asks of the power plant, and what it gets. */
  warp: WarpBudget;
  /** Each station's display terminal: its part, the housing's faces and the stand's, and the desk part the stand stands in. */
  terminals: { part: number; key: string; housing: number[]; stand: number[]; desk: number }[];
}

/**
 * `version` puts it in the design's name ("Marram Light (V13)"). The structure is a Starship with the FTL drive, a Spaceship
 * without (a Starship with none fails the game's check, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578). Streamlining stays Atmospheric (sizeSystems).
 */
export function buildShip(opts: { ftl?: boolean; scale?: number; version?: string | number } = {}): Built {
  const b = new Builder(shipName(opts.version), shipStructure(opts.ftl !== false));
  const ids: Record<string, number> = {};
  const eyes: Record<string, Vec3> = {};
  const stations: Record<string, number> = {};
  const screenEyes: Record<string, Vec3> = {};
  const id = (k: string): number => { const v = ids[k]; if (v === undefined) throw new Error(`no part "${k}" yet`); return v; };

  // ---- the hull and what stands on it
  ids.hull = b.one(addPartOfType('Hull', { faces: hullFaces() }, undefined, { group: 'Hull' }));
  b.run(setFaceAttributes(id('hull'), 'all', { paint: paint(COLOURS.hull) }));
  // Each hull part is cut into strips along its length and wrapped round its axis before anything is cut out of it,
  // so a plating's lines run straight over the tapering bill and boom and the windows and doors keep the wrap round
  // their openings (phase 3 lays the texture on these UVs). The gear bays' walls and tops are left out of the hull's
  // wrap: a recess makes the section overlap itself, and they are painted, not plated.
  const wrapped = (key: string, axis: 'y' | 'z', strips: boolean, faces?: number[]): void => {
    const part = id(key);
    if (strips) b.attempt(`${key} strips`, () => splitLengthwise([{ part }], { strips: 'auto', axis }));
    const sel = faces ? [{ part, faces }] : [{ part }];
    const ok = b.attempt(`${key} wrap`, () => autoUV(sel, { tileFt: 48, projection: 'wrap', keepShape: true, axis })).length >= 0 && !at(b.log, -1).startsWith(`REFUSED ${key} wrap`);
    const r = uvReport(b.d, sel, 512);
    b.log.push(`WRAP ${key} about ${axis}: ${ok ? 'mapped' : 'NOT mapped'}; ${r.faces} faces, stretch mean ${r.stretch.toFixed(3)} worst ${r.maxStretch.toFixed(2)}, density drift ${r.densityDrift.toFixed(2)}, mirrored ${r.mirrored}, breaks ${r.allBreaks.count} over ${r.allBreaks.lengthFt.toFixed(1)} ft, gentle ${r.allBreaks.gentle} over ${r.allBreaks.gentleFt.toFixed(1)} ft, seams ${r.seams}`);
  };
  b.attempt('hull strips', () => splitLengthwise([{ part: id('hull') }], { strips: 'auto', axis: 'y' }));
  {
    const inBay = (p: Vec3): boolean => Object.values(BAYS).some((bay) => p[0] > bay.x0 - 0.01 && p[0] < bay.x1 + 0.01 && p[1] > bay.y0 - 0.01 && p[1] < bay.y1 + 0.01);
    const skin = facesOf(b.d, id('hull')).map((f, i) => ({ i, pts: f.tris.flat().map((v) => v.pos) })).filter((f) => !(f.pts.every(inBay) && f.pts.some((p) => p[2] > bellyZ(p[1]) + 0.05))).map((f) => f.i);
    b.log.push(`hull: ${facesOf(b.d, id('hull')).length} faces after strips, ${skin.length} of them skin (the rest line the gear bays)`);
    wrapped('hull', 'y', false, skin);
  }
  ids.spine = b.solid('Hull', 'Spine', [[spineFaces(), COLOURS.brim]]);
  wrapped('spine', 'y', true);
  // Each horn and each pylon is a part of its own: a wrap takes one sweep, and the two sides' sweeps differ.
  const mirrored = (f: Face[]): Face[] => both(f).slice(f.length);
  ids.hornStbd = b.solid('Hull', 'Horns', [[hornFaces(), COLOURS.brim]]);
  ids.hornPort = b.solid('Hull', 'Horns', [[mirrored(hornFaces()), COLOURS.brim]]);
  ids.pylonStbd = b.solid('Hull', 'Pylons', [[pylonFaces(), COLOURS.brim]]);
  ids.pylonPort = b.solid('Hull', 'Pylons', [[mirrored(pylonFaces()), COLOURS.brim]]);
  for (const k of ['hornStbd', 'hornPort', 'pylonStbd', 'pylonPort']) wrapped(k, 'z', false);
  ids.nacelles = b.solid('Hull', 'Nacelles', [[both(nacelleFaces()), COLOURS.hull]]);
  wrapped('nacelles', 'y', false);
  ids.lantern = b.solid('Hull', 'Lantern', [[lanternFaces(), COLOURS.hull]]);
  wrapped('lantern', 'y', false);
  ids.drives = b.solid('Hull', 'Maneuver drive', [[both(driveFaces()), COLOURS.trim]]);
  wrapped('drives', 'y', true);
  {
    const n = nacelleDetail(), l = lanternDetail();
    ids.nacelleDetail = b.solid('Mesh', 'Nacelles', [[n.collector, COLOURS.glow, 1], [n.grille, COLOURS.blue, 1], [n.fin, COLOURS.trim], [n.ribs, COLOURS.trim], [n.tail, COLOURS.blue, 1]]);
    ids.lanternDetail = b.solid('Mesh', 'Lantern', [[l.band, COLOURS.blue, 1], [l.tip, COLOURS.blue, 1], [l.exhaust, COLOURS.glow, 1]]);
    ids.sensor = b.solid('Mesh', 'Hull', [[sensorFaces(), COLOURS.trim]]);
  }

  // ---- rooms: shells set in from the skin's facets, each with one void. Light panels are real recesses in the
  // ceiling: the ceiling is cut round each and a shallow box let up into the overhead, its top lit.
  const mouth = polytope([...roomPlanes('apse', 0).filter((p) => p.tag !== 'fore'), axisPlane(1, 1, ROOMS.apse.y1, 'fore')]).find((p) => p.tag === 'fore')?.pts ?? [];
  const mouthHalf = Math.max(...mouth.map((p) => p[0]));
  const roomColour = (tag: string): Colour => (tag === 'floor' ? COLOURS.floor : tag === 'ceiling' || tag === 'bevel' ? COLOURS.ceiling : tag === 'light' ? COLOURS.light : tag === 'recess' ? COLOURS.trim : COLOURS.wall);
  const lights = { cockpit: 1, cabin: 1, apse: 1 } as const; // the cockpit Dim (2) is a variant for the walk: nothing can be judged in it yet // Room light: Dark 0, Bright 1, Dim 2 (partReference('Room'))
  const names = { cockpit: 'Cockpit', cabin: 'Cabin', apse: 'Transporter' } as const;
  /** Light panels, each [x0, x1, y0, y1]. */
  const panels: Record<RoomKey, readonly (readonly [number, number, number, number])[]> = {
    cockpit: [[-2.2, 2.2, 24.6, 26.6], [-2.2, 2.2, 30.2, 31.8]],
    cabin: [[-1.6, 1.6, -1.5, 2.5], [-1.6, 1.6, 9.8, 13.8], [-1.6, 1.6, 16.6, 19.6], [7.2, 10.4, 16.2, 19.2], [-10.4, -7.2, 1.2, 4.2]],
    apse: [],
  };
  const shellPolys: Partial<Record<RoomKey, Poly[]>> = {};
  for (const room of ['cockpit', 'cabin', 'apse'] as const) {
    let polys = polytope(roomPlanes(room, 0));
    shellPolys[room] = polys;
    if (room === 'apse') polys = polys.filter((p) => p.tag !== 'fore'); // open to the cabin
    if (room === 'cabin') {
      // The after wall with the apse's mouth cut out of it: each side's wall in two convex pieces.
      const aft = polys.find((p) => p.tag === 'aft');
      if (!aft) throw new Error('the cabin has no after wall');
      polys = polys.filter((p) => p !== aft);
      const y = ROOMS.cabin.y0;
      const jambTop = Math.max(...mouth.filter((p) => Math.abs(Math.abs(p[0]) - mouthHalf) < 1e-3).map((p) => p[2]));
      const flat = Math.min(...mouth.filter((p) => p[2] > CEILING - 1e-3).map((p) => Math.abs(p[0])));
      for (const m of [1, -1]) {
        const side = aft.pts.filter((p) => m * p[0] > mouthHalf + 1e-3);
        const lowOuter = at(side.filter((p) => p[2] < DECK + 1e-3), 0), rest = side.filter((p) => p[2] > DECK + 1e-3).sort((p, q) => p[2] - q[2]);
        const wallTop = at(rest, 0);
        polys.push({ tag: 'aft', pts: [[m * mouthHalf, y, DECK], lowOuter, wallTop, [m * mouthHalf, y, jambTop]] });
        polys.push({ tag: 'aft', pts: [[m * mouthHalf, y, jambTop], wallTop, ...rest.slice(1).sort((p, q) => m * (q[0] - p[0])), [m * flat, y, CEILING]] });
      }
    }
    for (const [x0, x1, y0, y1] of panels[room]) {
      const next: Poly[] = [];
      for (const p of polys) {
        if (p.tag !== 'ceiling') { next.push(p); continue; }
        const midX = clip(clip(p.pts, axisPlane(0, -1, x0, '')), axisPlane(0, 1, x1, ''));
        for (const pts of [clip(p.pts, axisPlane(0, 1, x0, '')), clip(p.pts, axisPlane(0, -1, x1, '')), clip(midX, axisPlane(1, 1, y0, '')), clip(midX, axisPlane(1, -1, y1, ''))]) if (pts.length) next.push({ tag: 'ceiling', pts });
      }
      const up = CEILING + 0.35;
      const lower: Vec3[] = [[x0, y0, CEILING], [x1, y0, CEILING], [x1, y1, CEILING], [x0, y1, CEILING]], upper = lower.map((p): Vec3 => [p[0], p[1], up]);
      const towards: Vec3 = [(x0 + x1) / 2, (y0 + y1) / 2, CEILING - 1];
      for (let i = 0; i < 4; i++) next.push({ tag: 'recess', towards, pts: [at(lower, i), at(lower, (i + 1) % 4), at(upper, (i + 1) % 4), at(upper, i)] });
      next.push({ tag: 'light', towards, pts: upper });
      polys = next;
    }
    const inside: Vec3 = [0, (ROOMS[room].y0 + ROOMS[room].y1) / 2, 7];
    // One poly may become two faces (a quad that isn't flat), so each poly's faces are counted as they are added.
    const sh = new Shell(true);
    const faceTags: string[] = [];
    for (const p of polys) { const n = sh.count; sh.add(p.pts, p.towards ?? inside); for (let i = n; i < sh.count; i++) faceTags.push(p.tag); }
    const rid = b.one(addPartOfType('Room', { faces: sh.faces() }, { light: lights[room] }, { group: names[room] }));
    ids[room] = rid;
    for (const tag of new Set(faceTags)) {
      // The ceiling and its bevels glow a little, so the overhead is never black; a light panel glows fully.
      const glowAmount = tag === 'light' ? 1 : tag === 'ceiling' || tag === 'bevel' ? 0.3 : 0;
      b.run(setFaceAttributes(rid, faceTags.map((t, i) => (t === tag ? i : -1)).filter((i) => i >= 0), glowAmount ? { paint: paint(roomColour(tag)), selfIllumination: glowAmount } : { paint: paint(roomColour(tag)) }));
    }
    b.run(applyLook([{ part: rid }], 'flat colour'));
    // The void: the same planes further in. The apse's reaches a foot into the cabin's so the two join (CLEARANCES.voidOverlapFt).
    const vp = roomPlanes(room, VOID_IN).filter((p) => !(room === 'apse' && p.tag === 'fore'));
    if (room === 'apse') vp.push(axisPlane(1, 1, ROOMS.cabin.y0 + VOID_IN + CLEARANCES.voidOverlapFt, 'fore'));
    const vs = new Shell();
    for (const p of polytope(vp)) vs.add(p.pts, inside);
    // The cabin's void gives the hold's access (HOLD_Hold 6, the low nibble of m_Access: OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426), so a player in
    // it can open the hold (DaSc::InsideRoomType, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6310-6314; OpenShoresMain@5972fc2 src/lib/client/inventory/auaccesshold.cpp:224-290). Without it the hold can't be reached at all.
    const vid = b.one(addPartOfType('RoomVoid', { faces: vs.faces() }, { gravity: 1, ...(room === 'cabin' ? { access: HOLD_ACCESS } : {}) }, { group: names[room] }));
    b.run(setFaceAttributes(vid, 'all', { opacity: CLEARANCES.voidOpacity }));
    ids[`${room}Void`] = vid;
  }

  // ---- openings: the bulkhead door and the hatch (their state frames are made once everything else stands)
  const D1 = { x: 0, width: 5.6, height: 7.4 }, HATCH = { x: -10.9, width: 4, height: 7 };
  ids.d1 = b.attempt('bulkhead door', () => addDoorBetween(id('cockpit'), id('cabin'), { center: [D1.x, (ROOMS.cockpit.y0 + ROOMS.cabin.y1) / 2, DECK + 3.5], width: D1.width, height: D1.height }))[0] ?? 0;
  ids.hatch = b.attempt('hatch', () => addDoorBetween(id('cabin'), id('hull'), { center: [HATCH.x, ROOMS.cabin.y0, DECK + 3.5], width: HATCH.width, height: HATCH.height }, { hull: true }))[0] ?? 0;

  // Seats first (the windscreens are cut from their eyes). Helm to starboard, navigator to port; the commander behind
  // on the axis; the engineer at the port wall and the second command seat at the starboard wall, each under a window.
  const sideX = cw(26) - 0.95 - CLEARANCES.operatorDistanceFt;
  // The two front seats stand 0.6 ft inboard of where the cheek panes were sighted from (x 3.0), for more view across
  // the nose; the panes keep their cut.
  const HELM_X = 2.4, SIGHT_X = 3.0;
  const fit: Built['fit'] = [];
  const seatsAt = {
    helm: { hips: [HELM_X, 34.8, SEAT], dir: [0, 1] },
    navigator: { hips: [-HELM_X, 34.8, SEAT], dir: [0, 1] },
    command: { hips: [0, 28.2, SEAT + DAIS], dir: [0, 1] },
    engineer: { hips: [-sideX, 26, SEAT], dir: [-1, 0] },
    command2: { hips: [sideX, 26, SEAT], dir: [1, 0] },
    engineer2: { hips: [-6.2, 18.5, SEAT], dir: [0, 1] },
  } as const satisfies Record<string, { hips: Vec3; dir: readonly [number, number] }>;
  for (const [k, s] of Object.entries(seatsAt)) eyes[k] = [s.hips[0], s.hips[1], s.hips[2] + EYE - SEAT];
  const eyeOf = (k: keyof typeof seatsAt): Vec3 => [k === 'helm' ? SIGHT_X : k === 'navigator' ? -SIGHT_X : seatsAt[k].hips[0], seatsAt[k].hips[1], seatsAt[k].hips[2] + EYE - SEAT];

  const glass = { opacity: 0.25, colour: [0.55, 0.75, 0.9] as [number, number, number] };
  // The middle pane is cut from a point on the axis between the two front seats' eyes, so helm and navigator share it
  // evenly and the commander, behind on the same axis, looks through the same opening. Aimed 30 degrees up, at the
  // pane's middle (a level aim through this raked pane is refused); the widest the tool accepts is kept.
  const shared: Vec3 = [0, seatsAt.helm.hips[1], EYE];
  search: for (const side of [58, 54, 50, 46, 42, 38]) for (const up of [50, 42, 36]) for (const down of [45, 44, 43, 42, 41, 39]) {
    const got = b.attempt(`windscreen, middle, ${side}/${up}/${down}`, () => addWindscreen({ room: id('cockpit'), hull: id('hull') }, { eye: shared, aim: [0, 0.866, 0.5], left: side, right: side, upward: up, downward: down }, { glass, frame: { width: 0.1, colour: COLOURS.trim } }));
    if (got.length) { ids.screenMid = at(got, 0); b.log.push(`middle pane: ${side} each side, ${up} above and ${down} below an aim 30 degrees up`); break search; }
  }
  // The cheek panes, each cut from the seat beside it and aimed at the pane's middle. The tool took the mirror-image
  // cuts at different sizes when this was built, so each size is tried on both sides and kept only when both take it.
  // A cheek pane is a strip 3 ft wide at the sill and 7 at the brow, running up and back beside the seat: the cut is
  // aimed two fifths of the way up it and is taller than it is wide.
  const cheekLog = b.log.length;
  // First as a plain window along the strip, its jamb sighted from the seat: larger than a cone's cut where it takes.
  for (const k of [1, 0.9, 0.8, 0.7, 0.6]) {
    const before = b.d;
    const got = [1, -1].map((m) => {
      const eye = m === 1 ? eyeOf('helm') : eyeOf('navigator');
      const low = centroid([corner(SILL, -1, m), corner(SILL, -2, m)]), high = centroid([corner(BROW, -1, m), corner(BROW, -2, m)]);
      const center: Vec3 = [low[0] + (high[0] - low[0]) * 0.42, low[1] + (high[1] - low[1]) * 0.42, low[2] + (high[2] - low[2]) * 0.42];
      return b.attempt(`cheek window, ${m === 1 ? 'starboard' : 'port'}, ${(3.2 * k).toFixed(1)} by ${(7 * k).toFixed(1)} ft`, () =>
        addWindow({ room: id('cockpit'), hull: id('hull') }, { center, width: 3.2 * k, height: 7 * k, up: unit(sub(high, low)) }, { glass, jamb: { eye }, frame: { width: 0.15, colour: COLOURS.trim } }))[0] ?? 0;
    });
    if (at(got, 0) && at(got, 1)) { ids.screenStbd = at(got, 0); ids.screenPort = at(got, 1); b.log.length = cheekLog; b.log.push(`cheek panes: windows ${(3.2 * k).toFixed(1)} by ${(7 * k).toFixed(1)} ft along the strip, both sides`); break; }
    b.d = before;
  }
  if (!ids.screenStbd) b.log.length = cheekLog;
  for (const a of ids.screenStbd ? [] : [30, 27, 24, 21, 18, 15, 12, 9]) {
    const before = b.d;
    const got = [1, -1].map((m) => {
      const seat = m === 1 ? eyeOf('helm') : eyeOf('navigator');
      const low = centroid([corner(SILL, -1, m), corner(SILL, -2, m)]), high = centroid([corner(BROW, -1, m), corner(BROW, -2, m)]);
      const aim = unit(sub([low[0] + (high[0] - low[0]) * 0.4, low[1] + (high[1] - low[1]) * 0.4, low[2] + (high[2] - low[2]) * 0.4], seat));
      // A cut that fails on one side for a gap between faces often takes when the eye is moved a hair.
      for (const nudge of [0, 0.05, -0.05]) {
        const eye: Vec3 = [seat[0], seat[1] + nudge, seat[2]];
        const made = b.attempt(`windscreen, ${m === 1 ? 'starboard' : 'port'} cheek, ${a} degrees, eye ${nudge} ft forward`, () =>
          addWindscreen({ room: id('cockpit'), hull: id('hull') }, { eye, aim, left: Math.round(a * 0.6), right: Math.round(a * 0.6), upward: a, downward: Math.round(a * 0.6) }, { glass, frame: { width: 0.25, colour: COLOURS.trim } }))[0];
        if (made) return made;
      }
      return 0;
    });
    if (at(got, 0) && at(got, 1)) { ids.screenStbd = at(got, 0); ids.screenPort = at(got, 1); b.log.length = cheekLog; b.log.push(`cheek panes: ${Math.round(a * 0.6)} degrees each side and below, ${a} above, both sides`); break; }
    b.d = before;
  }
  // Side windows: square to the leaning skin, their jambs along the seated eye's lines of sight.
  const sideWindow = (what: string, room: number, x: number, y: number, eye: Vec3, width: number, height: number): number => {
    for (const k of [1, 0.9, 0.8, 0.7, 0.6, 0.5]) {
      const got = b.attempt(`${what}, ${(width * k).toFixed(1)} ft`, () => addWindow({ room, hull: id('hull') }, { center: [x, y, DECK + 5.3], width: width * k, height: height * k }, { glass, jamb: { eye }, frame: { width: 0.15, colour: COLOURS.trim } }));
      if (got.length) { b.log.push(`${what}: ${(width * k).toFixed(1)} by ${(height * k).toFixed(1)} ft`); return at(got, 0); }
    }
    return 0;
  };
  ids.winEng = sideWindow('cockpit window, port', id('cockpit'), -cw(26), 26, eyeOf('engineer'), 6, 3.4);
  ids.winCmd2 = sideWindow('cockpit window, starboard', id('cockpit'), cw(26), 26, eyeOf('command2'), 6, 3.4);
  ids.winCabinStbd = sideWindow('cabin window, starboard (mess)', id('cabin'), kw(18.4), 18.4, [8.4, 18.4, EYE], 5, 3.2);
  ids.winCabinPort = sideWindow('cabin window, port (hold)', id('cabin'), -kw(2.7), 2.7, [-6, 2.7, DECK + 5.25], 5, 3.2);

  // ---- seats, desks and stations
  const station = (key: string, type: string, screen: Vec3, facing: Vec3, group: string, operator: Vec3, standing = false, settings?: Record<string, number>): void => {
    screenEyes[key] = [operator[0], operator[1], operator[2] + (standing ? STANDING_EYE : EYE - SEAT)];
    // The quad faces its eye. Its game outward normal is (c - a) x (b - a) of its first triangle (calibrated on the Draco
    // and the Lancer), which for ll, ul, ur is right x up: given an `up`, addPartOfType makes that `facing`. Up is square to
    // it, as near +z as that allows, so the bottom edge stays level. The centre is where the quad's bottom edge stands
    // 0.06 ft over its desk top everywhere across its width (SCREEN_AT; `screen`, the old place, is kept for the desks).
    const at = SCREEN_AT[key] ?? screen;
    const eye = screenEyes[key]!;
    const f = unit(sub(eye, at)), u = unit([-f[0] * f[2], -f[1] * f[2], 1 - f[2] * f[2]]);
    void facing;
    stations[key] = b.one(addPartOfType(type, { at, facing: f, up: u, size: [1.5, 1.0] }, { posture: standing ? 4 : 2, ...settings }, { group, operator: { at: operator } }));
  };
  // Forward stations: screens on the dash, tilted back, below the eye's line to the sill.
  const dashY = seatsAt.helm.hips[1] + CLEARANCES.operatorDistanceFt, dashZ = DECK + 2.45;
  const tilt: Vec3 = [0, -0.5, 0.87];
  station('helm', 'StationHelm', [HELM_X, dashY, dashZ], tilt, 'Cockpit', seatsAt.helm.hips);
  station('navigator', 'StationNavigator', [-HELM_X, dashY, dashZ], tilt, 'Cockpit', seatsAt.navigator.hips);
  station('command', 'StationCommand', [0, 30.5, DECK + 2.3 + DAIS], tilt, 'Cockpit', seatsAt.command.hips);
  const sideScreen = sideX + CLEARANCES.operatorDistanceFt;
  station('engineer', 'StationEngineer', [-sideScreen, 26, DECK + 2.6], [0.5, 0, 0.87], 'Cockpit', seatsAt.engineer.hips, false, opts.ftl === false ? undefined : { module: FTL_MODULE });
  station('command2', 'StationCommand', [sideScreen, 26, DECK + 2.6], [-0.5, 0, 0.87], 'Cockpit', seatsAt.command2.hips);
  // The second engineer's console, in the mess against the bulkhead: where a second FTL drive's module would go.
  station('engineer2', 'StationEngineer', [-6.2, 20.8, DECK + 2.6], tilt, 'Cabin', seatsAt.engineer2.hips);
  // The transporter operator stands at a lectern beside the aisle, facing aft: the pad is ahead through the mouth.
  // A station is a transporter only with a module in SYS_Transporter (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2084-2094): the personnel
  // transporter. Its pads are its own m_PadLocs (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7166): four on the modelled pad's lit disc.
  station('transporter', 'StationTransporter', [8.6, -3.6, DECK + 3.9], [0, 0.5, 0.87], 'Cabin', [8.6, -1.3, DECK], true, { module: TRANSPORTER_MODULE });
  {
    const sid = stations.transporter ?? 0, z = DECK + 0.17;
    const pads: Vec3[] = [[-1.2, 1.2], [1.2, 1.2], [-1.2, -1.2], [1.2, -1.2]].map(([dx, dy]): Vec3 => [PAD[0] + (dx ?? 0), PAD[1] + (dy ?? 0), z]);
    b.d = { ...b.d, parts: b.d.parts.map((p) => (p.id === sid ? setPads(p, pads) : p)) };
  }
  // The swivel sensor and shield consoles, either side of the command seat on the dais's flanks: each a face pointing up
  // with its up edge forward, as the archive's helms are; the game seats its own chair on it (AuScConsole::PositionMatrix,
  // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17050). Sensors need a station with module 263 (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:883), and give the transporter its range
  // (the smaller of sensor range and 10,000 m x quality boost: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/davessel.h:4825, OpenShoresMain@5972fc2 src/lib/util/audef.h:2481).
  stations.sensor = b.one(addPartOfType('ConsoleSensor', { at: [5, 28, DECK + 0.02], facing: [0, 0, 1], up: [0, 1, 0] }, { module: SENSOR_MODULE }, { group: 'Cockpit' }));
  stations.shield = b.one(addPartOfType('ConsoleShield', { at: [-5, 28, DECK + 0.02], facing: [0, 0, 1], up: [0, 1, 0] }, { module: SHIELD_MODULE }, { group: 'Cockpit' }));
  // The Mission Status display (part type 12, which shows the ETE: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15196): 2.5 by 1.2 ft, flush on the sloped
  // wall over the windscreen, facing the command seat; ll, ul, ur, lr as the Draco's part 8776 lays its corners. Its
  // place is the one measured on the hand-fixed copy (V10 part 110), over the scale.
  {
    const up: Vec3 = unit([0, -0.852, 0.887]);
    ids.mission = b.one(addPartOfType('StatusMission', { at: [0, 34.515, 10.676], facing: cross([1, 0, 0], up), up, size: [2.5, 1.2] }, undefined, { group: 'Cockpit' }));
  }
  // The designer station: on the mess table, worked from the bench under the starboard window.
  const benchX = kw(18.4) - 1.2;
  station('designer', 'StationDesigner', [benchX - CLEARANCES.operatorDistanceFt, 18.4, DECK + 3.3], [0.5, 0, 0.87], 'Cabin', [benchX, 18.4, SEAT]);

  {
    // The dash: a sloped top right across under the windscreen on four legs, open under for the knees.
    const y0 = dashY - 0.7, y1 = ROOMS.cockpit.y1;
    const dash = new Shell().tube([[[-6.4, y0, dashZ - 0.9], [-6.4, y1, dashZ - 0.5], [-6.4, y1, dashZ + 0.3], [-6.4, y0, dashZ - 0.45]], [[6.4, y0, dashZ - 0.9], [6.4, y1, dashZ - 0.5], [6.4, y1, dashZ + 0.3], [6.4, y0, dashZ - 0.45]]]);
    // The outer legs stand 0.05 ft in from the dash's ends, so their sides aren't in its end faces.
    for (const x of [-6.35, -0.6, 0.45, 6.2]) dash.box([x, y0 + 0.6, DECK + 0.1], [x + 0.15, y1, dashZ - 0.7]).box([x - 0.1, y0 + 0.4, DECK], [x + 0.25, y1, DECK + 0.1]);
    const desks = [...boxF([-1.7, 26.9, DECK], [1.7, 31.4, DECK + DAIS]), ...deskFaces([0, 30.5, DECK + 2.3 + DAIS], [0, 1], 1.9, 1.2), ...deskFaces([-sideScreen, 26, DECK + 2.6], [-1, 0], 4.4, 1.8), ...deskFaces([sideScreen, 26, DECK + 2.6], [1, 0], 4.4, 1.8)];
    const seats = (['helm', 'navigator', 'command', 'engineer', 'command2'] as const).flatMap((k) => seatFaces(seatsAt[k].hips, seatsAt[k].dir));
    ids.cockpitSeats = b.solid('Mesh', 'Cockpit', [[seats, COLOURS.seat], [dash.faces(), COLOURS.console], [desks, COLOURS.console]]);
    { const a = seats.length, c = dash.faces().length + desks.length; fit.push({ part: ids.cockpitSeats, faces: seats.map((_, i) => i), kind: 'seat' }, { part: ids.cockpitSeats, faces: Array.from({ length: c }, (_, i) => a + i), kind: 'console' }); }
    const lectern = new Shell().box([8.3, -3.9, DECK + 0.1], [8.9, -3.3, DECK + 3.3]).box([8.0, -4.2, DECK], [9.2, -3.0, DECK + 0.1]).box([7.7, -4.2, DECK + 3.3], [9.5, -3.0, DECK + 3.6]).faces();
    ids.cabinDesk = b.solid('Mesh', 'Cabin', [[seatFaces(seatsAt.engineer2.hips, seatsAt.engineer2.dir), COLOURS.seat], [deskFaces([-6.2, 20.8, DECK + 2.6], [0, 1], 3.6, 1.4), COLOURS.console], [lectern, COLOURS.console]]);
    { const a = seatFaces(seatsAt.engineer2.hips, seatsAt.engineer2.dir).length, n = deskFaces([-6.2, 20.8, DECK + 2.6], [0, 1], 3.6, 1.4).length + lectern.length; fit.push({ part: ids.cabinDesk, faces: Array.from({ length: a }, (_, i) => i), kind: 'seat' }, { part: ids.cabinDesk, faces: Array.from({ length: n }, (_, i) => a + i), kind: 'console' }); }
  }

  // ---- the transporter: a six-sided pad inside a raised, lit edge, a lit ring overhead, and an arch round the mouth
  {
    const ring6 = (r: number, z: number): Vec3[] => [0, 1, 2, 3, 4, 5].map((i): Vec3 => [PAD[0] + r * Math.cos(i * Math.PI / 3), PAD[1] + r * Math.sin(i * Math.PI / 3), z]);
    const pad = new Shell().tube([ring6(3.0, DECK), ring6(3.0, DECK + 0.14)]).faces();
    // The raised edge: a curb standing 0.2 ft over the pad's top all round it, so where to stand is plain.
    const curb = new Shell().frame(ring6(3.0, DECK), ring6(3.4, DECK), [0, 0, 0.34]).faces();
    const disc = new Shell().tube([ring6(1.9, DECK + 0.14), ring6(1.9, DECK + 0.17)]).faces();
    const over = new Shell().frame(ring6(2.2, CEILING - 0.3), ring6(2.9, CEILING - 0.3), [0, 0, 0.29]).faces();
    const overLight = new Shell().tube([ring6(2.2, CEILING - 0.12), ring6(2.2, CEILING - 0.02)]).faces();
    // The arch: a frame 0.6 ft wide round the apse's mouth, standing 0.35 ft into the cabin.
    const y = ROOMS.cabin.y0;
    const inner = inset(mouth, 0.02).map((p): Vec3 => [p[0], y, p[2]]), outer = inset(mouth, -0.6).map((p): Vec3 => [p[0], y, p[2]]);
    const arch = new Shell().frame(inner, outer, [0, 0.35, 0], onDeck(mouth)).faces();
    const sillStrip = boxF([-mouthHalf, y - 0.05, DECK], [mouthHalf, y + 0.33, DECK + 0.05]); // short of the arch's face at y + 0.35
    ids.pad = b.solid('Mesh', 'Transporter', [[curb, COLOURS.amber, 1], [pad, COLOURS.pad], [disc, COLOURS.blue, 0.8], [over, COLOURS.trim], [overLight, COLOURS.amber, 1], [arch, COLOURS.frame], [sillStrip, COLOURS.amber, 0.8]]);
  }

  // ---- the cabin's fittings. Two zones on one axis: the lobby aft (hatch, hold stowage, lockers, transporter lectern)
  // and the mess forward (berths in recesses, bench, table, designer station, engineer's console), parted by two wing
  // walls and a structural frame, with a 10 ft opening on the axis so the pad shows from the cockpit.
  const WING_GAP = { x0: 6.3, x1: 9.3, z0: DECK + 3.3, z1: DECK + 6.3 };
  const WING = 7.5, ALCOVE = { y0: 8.2, y1: 15.0, depth: 3.3 }, CREW = { y0: 15.25, y1: 21.6 };
  {
    const frames = new Shell(), walls = new Shell();
    // Structural frames: ribs up the walls and across the ceiling at the wing walls and at the berths' partition.
    for (const y of [WING + 0.25, ALCOVE.y1 + 0.12]) { const ring = sectionAt('cabin', y); frames.frame(inset(ring, 0.45), inset(ring, 0.01), [0, 0.3, 0], onDeck(ring)); }
    // Wing walls and the berths' partitions: slices of the room's own section, so they meet the leaning walls.
    const slice = (y: number, thick: number, from: number, m: number): void => {
      const pts = clip(clip(sectionAt('cabin', y), axisPlane(0, m === 1 ? -1 : 1, m * from, '')), axisPlane(2, 1, DECK + 7.6, ''));
      if (pts.length) walls.tube([pts, pts.map((p): Vec3 => [p[0], p[1] + thick, p[2]])]);
    };
    // Each wing wall has a pass-through opening 3 ft square at counter height, so neither stands as a slab: the wall is
    // built in four pieces round it.
    const wing = (m: number): void => {
      const sec = clip(clip(sectionAt('cabin', WING), axisPlane(0, m === 1 ? -1 : 1, m * 5.0, '')), axisPlane(2, 1, DECK + 7.6, ''));
      const band = clip(clip(sec, axisPlane(2, -1, WING_GAP.z0, '')), axisPlane(2, 1, WING_GAP.z1, ''));
      for (const pts of [clip(sec, axisPlane(2, 1, WING_GAP.z0, '')), clip(sec, axisPlane(2, -1, WING_GAP.z1, '')), clip(band, axisPlane(0, m === 1 ? 1 : -1, m * WING_GAP.x0, '')), clip(band, axisPlane(0, m === 1 ? -1 : 1, m * WING_GAP.x1, ''))])
        if (pts.length) walls.tube([pts, pts.map((p): Vec3 => [p[0], p[1] + 0.5, p[2]])]);
    };
    for (const m of [1, -1]) {
      wing(m);
      slice(ALCOVE.y0, 0.2, kw(ALCOVE.y0) - ALCOVE.depth, m);
      slice(ALCOVE.y1, 0.25, kw(ALCOVE.y1) - ALCOVE.depth, m);
    }
    slice(CREW.y1 - 0.2, 0.2, kw(CREW.y1) - ALCOVE.depth, -1);
    ids.frames = b.solid('Mesh', 'Cabin', [[frames.faces(), COLOURS.frame], [walls.faces(), COLOURS.wall]]);
    const cockpitRing = sectionAt('cockpit', 30.0);
    ids.cockpitFrame = b.solid('Mesh', 'Cockpit', [[new Shell().frame(inset(cockpitRing, 0.4), inset(cockpitRing, 0.01), [0, 0.3, 0], onDeck(cockpitRing)).faces(), COLOURS.frame]]);
  }

  // ---- berths, each stack in its recess: three crew to port in the mess, the captain's under the officer's to
  // starboard, two crew in the forward port recess.
  {
    const bunks: Face[] = [], sheets: Face[] = [], fascia: Face[] = [];
    const placedBerths: { at: Vec3; size: [number, number] }[] = [];
    const stack = (m: number, y0: number, y1: number, types: readonly string[], zs: readonly number[]): void => {
      const w = Math.min(kw(y0), kw(y1)) - 0.05, xin = w - ALCOVE.depth + 0.25;
      const lo = m === 1 ? xin : -w, hi = m === 1 ? w : -xin;
      types.forEach((type, i) => {
        const z = DECK + at(zs, i);
        bunks.push(...boxF([lo, y0 + 0.25, z - 0.35], [hi, y1 - 0.05, z]));
        sheets.push(...boxF([lo + 0.15, y0 + 0.4, z], [hi - 0.15, y1 - 0.2, z + 0.2]));
        fascia.push(...boxF([m === 1 ? lo - 0.06 : hi, y0 + 0.25, z - 0.4], [m === 1 ? lo : hi + 0.06, y1 - 0.05, z + 0.3])); // the leeboard
        const spot: Vec3 = [(lo + hi) / 2, (y0 + y1) / 2 + 0.1, z + 0.25], size: [number, number] = [hi - lo - 0.4, y1 - y0 - 0.8];
        placedBerths.push({ at: spot, size });
        b.run(addPartOfType(type, { at: spot, facing: [0, 1, 0], size }, undefined, { group: 'Cabin' }));
      });
      // The recess's head: a lit valance over the stack.
      fascia.push(...boxF([m === 1 ? lo - 0.06 : hi, y0 + 0.2, DECK + 7.2], [m === 1 ? lo + 0.2 : hi + 0.06, y1, DECK + 7.6]));
    };
    stack(-1, ALCOVE.y0, ALCOVE.y1, ['BerthCrew', 'BerthCrew', 'BerthCrew'], [1.0, 3.3, 5.6]);
    stack(1, ALCOVE.y0, ALCOVE.y1, ['BerthCapt', 'BerthOfficer'], [1.4, 4.6]);
    stack(-1, CREW.y0, CREW.y1 - 0.2, ['BerthCrew', 'BerthCrew'], [1.4, 4.6]);
    // A hidden crew berth for each extra crew station (the sensor and shield consoles), each 0.02 ft over a bunk of the
    // forward port pair, as the Draco stacks berths (0.02 ft once the ship is scaled).
    for (const x of placedBerths.slice(-2)) b.run(addPartOfType('BerthCrew', { at: [x.at[0], x.at[1], x.at[2] + 0.02 / SCALE], facing: [0, 1, 0], size: x.size }, undefined, { group: 'Cabin' }));
    ids.bunks = b.solid('Mesh', 'Cabin', [[bunks, COLOURS.bunk], [sheets, COLOURS.sheet], [fascia, COLOURS.trim]]);
  }

  // ---- the mess: a bench under the starboard window with stowage drawers in its base, and a table on a pedestal
  {
    const w = kw(CREW.y0) - 0.05, y0 = CREW.y0 + 0.2, y1 = CREW.y1 - 0.6;
    const bench = new Shell().box([w - 2.3, y0, DECK + 0.25], [w, y1, SEAT - 0.35]).box([w - 2.1, y0 + 0.1, DECK], [w, y1 - 0.1, DECK + 0.25]).faces();
    const cushions = new Shell().box([w - 2.3, y0, SEAT - 0.35], [w - 0.3, y1, SEAT - 0.05]).box([w - 0.4, y0, SEAT - 0.05], [w, y1, SEAT + 1.6]).faces();
    const drawers = new Shell();
    for (let i = 0; i < 3; i++) { const a = y0 + 0.15 + i * (y1 - y0 - 0.3) / 3; drawers.box([w - 2.34, a + 0.05, DECK + 0.4], [w - 2.3, a + (y1 - y0 - 0.3) / 3 - 0.05, SEAT - 0.5]).box([w - 2.4, a + 0.6, SEAT - 0.9], [w - 2.34, a + 1.3, SEAT - 0.8]); }
    const tx = benchX - CLEARANCES.operatorDistanceFt - 0.6;
    const table = new Shell().box([tx - 1.3, y0 + 0.5, DECK + 2.45], [tx + 1.3, y1 - 0.5, DECK + 2.6]).box([tx - 0.25, 18.1, DECK + 0.1], [tx + 0.25, 18.7, DECK + 2.45]).box([tx - 0.8, 17.6, DECK], [tx + 0.8, 19.2, DECK + 0.1]).faces();
    ids.mess = b.solid('Mesh', 'Cabin', [[bench, COLOURS.locker], [cushions, COLOURS.seat], [drawers.faces(), COLOURS.trim], [table, COLOURS.table]]);
  }

  // ---- the lobby: lockers along the starboard wall (suits and hand gear), the hold's deck hatch and the cargo that
  // is lashed beside it under the port window.
  {
    // Lockers: a carcass with five doors facing inboard. The doors are Mesh, not Door parts: the game's Door is a way
    // through a wall, and checkDesign asks each for a doorway void and a walk path (door-open-no-room-void, void-gap,
    // door-unused, and "narrower than 3.17 ft"). The middle one stands open so the contents show.
    const y0 = 1.0, n = 5, wd = 1.2, z0 = DECK + 0.3, z1 = DECK + 6.8, x1 = Math.min(kw(y0), kw(y0 + n * wd)) - 0.05, x0 = x1 - 1.5;
    const carcass = new Shell().box([x0, y0 - 0.1, DECK], [x1, y0 + n * wd + 0.1, z0]).box([x0, y0 - 0.1, z1], [x1, y0 + n * wd + 0.1, z1 + 0.2]).box([x1 - 0.06, y0 - 0.1, z0], [x1, y0 + n * wd + 0.1, z1]);
    for (let i = 0; i <= n; i++) carcass.box([x0, y0 + i * wd - 0.05, z0], [x1 - 0.06, y0 + i * wd + 0.05, z1]);
    const goods = new Shell(), doors = new Shell();
    for (let i = 0; i < n; i++) {
      const y = y0 + i * wd;
      goods.box([x0 + 0.1, y + 0.05, z0 + 3.1], [x1 - 0.06, y + wd - 0.05, z0 + 3.2]);                          // a shelf
      goods.box([x0 + 0.3, y + 0.2, z0], [x1 - 0.2, y + wd - 0.2, z0 + 1.5 + 0.3 * (i % 3)]);                   // a case below
      goods.box([x0 + 0.35, y + 0.25, z0 + 3.2], [x1 - 0.3, y + wd - 0.35, z0 + 4.2 + 0.3 * ((i + 1) % 3)]);    // a pack above
      if (i === 2) doors.box([x0 - wd + 0.1, y + 0.06, z0 + 0.05], [x0, y + 0.14, z1 - 0.05]);                   // standing open
      else doors.box([x0 - 0.08, y + 0.06, z0 + 0.05], [x0, y + wd - 0.06, z1 - 0.05]).box([x0 - 0.14, y + wd - 0.3, z0 + 3.0], [x0 - 0.08, y + wd - 0.2, z0 + 3.6]);
    }
    ids.lockers = b.solid('Mesh', 'Cabin', [[carcass.faces(), COLOURS.trim], [goods.faces(), COLOURS.amber], [doors.faces(), COLOURS.locker]]);
    // The hold is under the deck (its volume is in the allocation): a flush hatch with two lifting rings in the lobby's
    // floor, and what a small craft keeps to hand lashed to the port wall under the window: three cases behind a rail,
    // two gas bottles in a rack and a hand truck's worth of tie-down rings.
    const px = -(Math.min(kw(0.6), kw(5.2)) - 0.05);
    const hatch = new Shell().box([-9.4, 3.4, DECK], [-5.6, 6.8, DECK + 0.04]).faces();
    const rings = new Shell().box([-8.9, 4.9, DECK + 0.04], [-8.5, 5.3, DECK + 0.07]).box([-6.5, 4.9, DECK + 0.04], [-6.1, 5.3, DECK + 0.07]).faces();
    const cases = new Shell().box([px, 0.6, DECK], [px + 1.9, 2.4, DECK + 1.6]).box([px, 2.5, DECK], [px + 1.9, 4.3, DECK + 1.6]).box([px, 0.9, DECK + 1.6], [px + 1.7, 2.9, DECK + 2.9]).faces();
    // The rail: two posts up to the top bar, the top bar over them, the middle bar between them (no face of one in a face of another).
    const rail = new Shell().box([px + 2.0, 0.5, DECK], [px + 2.1, 0.6, DECK + 3.1]).box([px + 2.0, 4.4, DECK], [px + 2.1, 4.5, DECK + 3.1]).box([px + 2.0, 0.5, DECK + 3.1], [px + 2.1, 4.5, DECK + 3.2]).box([px + 2.0, 0.6, DECK + 1.5], [px + 2.1, 4.4, DECK + 1.6])
      .box([px, 4.7, DECK], [px + 1.3, 6.9, DECK + 0.3]).box([px, 4.7, DECK + 3.4], [px + 1.3, 6.9, DECK + 3.5]).faces();
    const hexAt = (cy: number, z: number): Vec3[] => [0, 1, 2, 3, 4, 5].map((i): Vec3 => [px + 0.65 + 0.45 * Math.cos(i * Math.PI / 3), cy + 0.45 * Math.sin(i * Math.PI / 3), z]);
    const bottles = new Shell().tube([hexAt(5.3, DECK + 0.3), hexAt(5.3, DECK + 4.2)]).tube([hexAt(6.3, DECK + 0.3), hexAt(6.3, DECK + 4.2)]).faces();
    ids.hold = b.solid('Mesh', 'Cabin', [[hatch, COLOURS.trim], [rings, COLOURS.amber], [cases, COLOURS.case], [rail, COLOURS.trim], [bottles, COLOURS.amber]]);
  }

  // ---- the floor's purpose: a runner on the axis from the pad's mouth to the bulkhead door, kept clear and edged in
  // amber; a low table with two stools to starboard of it in the mess, hold cases lashed to port; a ledge in each
  // wing wall's opening.
  {
    const ya = ROOMS.cabin.y0 + 0.5, yb = ROOMS.cabin.y1 - 1.5, h = 0.03;
    const runner = boxF([-2.0, ya, DECK], [2.0, yb, DECK + h]);
    const edges = [...boxF([-2.25, ya, DECK], [-2.0, yb, DECK + h + 0.01]), ...boxF([2.0, ya, DECK], [2.25, yb, DECK + h + 0.01]), ...boxF([-1.99, WING, DECK], [1.99, WING + 0.5, DECK + h + 0.01])];
    const table = new Shell().box([3.9, 10.9, DECK], [5.1, 12.1, DECK + 2.2]).box([3.1, 10.1, DECK + 2.2], [5.9, 12.9, DECK + 2.4]).faces();
    const stools = new Shell().box([3.9, 8.7, DECK], [5.1, 9.7, DECK + 1.5]).box([3.9, 13.3, DECK], [5.1, 14.3, DECK + 1.5]).faces();
    const cases = new Shell().box([-5.9, 10.0, DECK], [-3.9, 11.6, DECK + 1.5]).box([-5.9, 11.7, DECK], [-3.9, 13.3, DECK + 1.5]).box([-5.7, 10.4, DECK + 1.5], [-4.1, 12.6, DECK + 2.6]).faces();
    const lash = new Shell().box([-5.95, 10.7, DECK], [-3.85, 10.85, DECK + 1.53]).box([-5.95, 12.4, DECK], [-3.85, 12.55, DECK + 1.53]).faces();
    // The ledge stands 0.04 ft proud of the wall's band below the opening, and runs 0.05 ft into the wall each side, so
    // none of its faces lies in a face of the wall (they flickered in the game: the user's "windowsill things"). Proud
    // by a real offset is the community designs' way: Normandy's cockpit mesh 1014 sits 0.021 ft off its room 1047,
    // AEC Draco's mesh 8760 0.083 ft off room 8727 (the coplanar detector's survey of the community designs).
    const ledges = [1, -1].flatMap((m) => boxF([Math.min(m * WING_GAP.x0, m * WING_GAP.x1) - 0.05, WING - 0.12, WING_GAP.z0 - 0.12], [Math.max(m * WING_GAP.x0, m * WING_GAP.x1) + 0.05, WING + 0.62, WING_GAP.z0 + 0.04]));
    ids.floorFit = b.solid('Mesh', 'Cabin', [[runner, COLOURS.trim], [edges, COLOURS.amber, 0.6], [table, COLOURS.console], [stools, COLOURS.seat], [cases, COLOURS.case], [lash, COLOURS.amber], [ledges, COLOURS.frame]]);
    const a = runner.length + edges.length;
    fit.push({ part: ids.floorFit, faces: table.map((_, i) => a + i), kind: 'console' }, { part: ids.floorFit, faces: stools.map((_, i) => a + table.length + i), kind: 'seat' });
  }

  // ---- display terminals: each station quad on a casing, so no screen hangs in the air or shows nothing from behind
  // (the user: "The currently hover in midair, and are invisible from behind. Why not make a sort of display terminal
  // for them to mask this?"). A thin housing behind the quad, its front TERMINAL.proud ft behind the quad's face (so
  // the game's screen is drawn just proud of it), with a narrow bezel round it; its bottom runs back clear of the desk;
  // a short stand from under its middle down into the desk below. The same at every station, the standing
  // transporter's included. Choices, all of them: the game has no terminal part (a station is only its quad).
  const terminals: Built['terminals'] = [];
  {
    const T = { proud: 0.02, depth: 0.1, bezel: 0.06, stand: 0.3, clear: 0.03 };
    const deskTris = (): { id: number; tri: [Vec3, Vec3, Vec3] }[] => b.d.parts.filter((p) => partTypeName(p.type) === 'Mesh')
      .flatMap((p) => (p.faces ?? []).flatMap((f) => f.tris.map((t) => ({ id: p.id, tri: t.map((v) => v.pos) as unknown as [Vec3, Vec3, Vec3] }))));
    const tris = deskTris();
    /** The highest furniture surface under p (within 3 ft below it, or up to 0.4 ft over it), and its part. */
    const under = (p: Vec3): { z: number; id: number } => {
      let best = { z: -Infinity, id: 0 };
      for (const { id: pid, tri: [a, e, c] } of tris) {
        const den = (e[1] - c[1]) * (a[0] - c[0]) + (c[0] - e[0]) * (a[1] - c[1]);
        if (Math.abs(den) < 1e-12) continue;
        const u = ((e[1] - c[1]) * (p[0] - c[0]) + (c[0] - e[0]) * (p[1] - c[1])) / den, v = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / den;
        if (u < -1e-9 || v < -1e-9 || u + v > 1 + 1e-9) continue;
        const z = u * a[2] + v * e[2] + (1 - u - v) * c[2];
        if (z <= p[2] + 0.4 && z > p[2] - 3 && z > best.z) best = { z, id: pid }; // a desk top just over the point counts too
      }
      return best;
    };
    const go = (p: Vec3, d: Vec3, k: number): Vec3 => [p[0] + d[0] * k, p[1] + d[1] * k, p[2] + d[2] * k];
    const all: Face[] = [];
    const sets: { key: string; housing: number[]; stand: number[]; desk: number }[] = [];
    for (const [key, sid] of Object.entries(stations)) {
      if (!SCREEN_AT[key]) continue;
      const q = b.d.parts.find((p) => p.id === sid)?.faces?.[0];
      if (!q) continue;
      const [ll, ul, ur] = at(q.tris, 0).map((v) => v.pos) as unknown as [Vec3, Vec3, Vec3];
      const lr = at(q.tris, 1)[1]!.pos as Vec3;
      const up = unit(sub(ul, ll)), right = unit(sub(lr, ll)), f = unit(cross(sub(ur, ll), sub(ul, ll)));
      const w = Math.hypot(...sub(lr, ll)) / 2 + T.bezel, h = Math.hypot(...sub(ul, ll)) / 2;
      const c = go(centroid([ll, ul, ur, lr]), f, -T.proud);
      // The front: the bezel at the sides and over the top; at the foot it stops at the quad's own bottom edge, which
      // stands 0.06 ft over the desk.
      const ring = (k: number, lift: number): Vec3[] => {
        const m = go(c, f, -k);
        return [go(go(m, right, -w), up, -h + lift), go(go(m, right, w), up, -h + lift), go(go(m, right, w), up, h + T.bezel), go(go(m, right, -w), up, h + T.bezel)];
      };
      const gap = (pts: readonly Vec3[]): number => Math.min(...pts.map((p) => p[2] - under(p).z));
      const samples = (r: readonly Vec3[]): Vec3[] => [0, 0.25, 0.5, 0.75, 1].map((t) => go(at(r, 0), sub(at(r, 1), at(r, 0)), t));
      // Its foot runs back square to the screen, raised along it until it is clear of the desk all the way.
      let lift = 0;
      while (lift < 0.9 && gap([...samples(ring(0, 0)), ...samples(ring(T.depth / 2, lift / 2)), ...samples(ring(T.depth, lift))]) < T.clear) lift += 0.01;
      const front = ring(0, 0), back = ring(T.depth, lift);
      const housing = new Shell().tube([front, back]).faces();
      // The stand: a square post under the middle of the housing's foot, from inside it down into the desk.
      const footMid = centroid([at(front, 0), at(front, 1), at(back, 0), at(back, 1)]);
      const desk = under(footMid);
      // A flat post, T.stand wide across the screen and a third of the housing's depth through, so it stays inside the foot.
      const fh = unit([f[0], f[1], 0]), across = T.stand / 2, through = T.depth / 6;
      const sq = (z: number): Vec3[] => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]): Vec3 => [footMid[0] + right[0] * across * i! + fh[0] * through * j!, footMid[1] + right[1] * across * i! + fh[1] * through * j!, z]);
      const stand = Number.isFinite(desk.z) ? new Shell().tube([sq(desk.z - 0.03), sq(footMid[2] + 0.02)]).faces() : [];
      const n = all.length;
      all.push(...housing, ...stand);
      sets.push({ key, housing: housing.map((_, i) => n + i), stand: stand.map((_, i) => n + housing.length + i), desk: desk.id });
      b.log.push(`terminal ${key}: foot raised ${lift.toFixed(2)} ft at the back, stand ${Number.isFinite(desk.z) ? (footMid[2] - desk.z).toFixed(2) : 'none'} ft onto part ${desk.id}`);
    }
    if (all.length) {
      ids.terminals = b.solid('Mesh', 'Cockpit', [[all, COLOURS.console]]);
      fit.push({ part: ids.terminals, faces: all.map((_, i) => i), kind: 'console' });
      for (const x of sets) terminals.push({ part: ids.terminals, ...x });
    }
  }

  // ---- deck edge and ceiling trim: a kick strip along the foot of every wall (broken at the doorways) and a dark
  // strip where the flat of the ceiling meets the bevels.
  for (const room of ['cockpit', 'cabin', 'apse'] as const) {
    const polys = shellPolys[room] ?? [];
    const c: Vec3 = [0, (ROOMS[room].y0 + ROOMS[room].y1) / 2, 7];
    const kick = new Shell(), trim = new Shell();
    const gaps: readonly (readonly [number, number, number])[] = [[ROOMS.cockpit.y0, -D1.width / 2 - 0.2, D1.width / 2 + 0.2], [ROOMS.cabin.y1, -D1.width / 2 - 0.2, D1.width / 2 + 0.2],
      [ROOMS.cabin.y0, HATCH.x - HATCH.width / 2 - 0.2, HATCH.x + HATCH.width / 2 + 0.2], [ROOMS.cabin.y0, -mouthHalf - 0.6, mouthHalf + 0.6]];
    // Each strip is a band `across` wide in from its wall line. Where two meet at a corner their bands would overlap in
    // one plane (top and bottom faces): the depth test can't tell them apart there and they flicker, so the strips are
    // gathered first and mitred at the corners.
    const strips: { s: Shell; a: Vec3; e: Vec3; n: Vec3; across: number; z0: number; z1: number }[] = [];
    const strip = (s: Shell, a: Vec3, e: Vec3, towards: Vec3, across: number, z0: number, z1: number): void => {
      if (near(a, e, 0.3)) return;
      const d = unit(sub(e, a));
      let n: Vec3 = unit([-d[1], d[0], 0]);
      if (dot(n, sub(towards, a)) < 0) n = [-n[0], -n[1], 0];
      strips.push({ s, a, e, n, across, z0, z1 });
    };
    for (const p of polys) {
      if (room === 'apse' && p.tag === 'fore') continue;
      for (let i = 0; i < p.pts.length; i++) {
        const a = at(p.pts, i), e = at(p.pts, (i + 1) % p.pts.length);
        if (p.tag !== 'floor' && p.tag !== 'ceiling' && a[2] < DECK + 1e-3 && e[2] < DECK + 1e-3) {
          let runs: [number, number][] = [[Math.min(a[0], e[0]), Math.max(a[0], e[0])]];
          const level = Math.abs(a[1] - e[1]) < 1e-3;
          if (level) for (const [gy, g0, g1] of gaps) if (Math.abs(gy - a[1]) < 1e-3) runs = runs.flatMap(([r0, r1]): [number, number][] => [[r0, Math.min(r1, g0)], [Math.max(r0, g1), r1]]).filter(([r0, r1]) => r1 - r0 > 0.3);
          if (level) for (const [r0, r1] of runs) strip(kick, [r0, a[1], DECK], [r1, a[1], DECK], c, 0.07, DECK, DECK + 0.4);
          else strip(kick, a, e, c, 0.07, DECK, DECK + 0.4);
        }
        // The ceiling trim stops at the apse's mouth, as the kick strip does: the arch frame stands there.
        if (p.tag === 'ceiling') {
          const mouthEdge = room === 'cabin' && Math.abs(a[1] - ROOMS.cabin.y0) < 1e-3 && Math.abs(e[1] - ROOMS.cabin.y0) < 1e-3;
          if (!mouthEdge) strip(trim, a, e, c, 0.3, CEILING - 0.06, CEILING - 0.005);
          else for (const [r0, r1] of [[Math.min(a[0], e[0]), -mouthHalf - 0.6], [mouthHalf + 0.6, Math.max(a[0], e[0])]] as const) if (r1 - r0 > 0.3) strip(trim, [r0, a[1], a[2]], [r1, a[1], a[2]], c, 0.3, CEILING - 0.06, CEILING - 0.005);
        }
      }
    }
    // Corners: where two strips of a kind meet, both are mitred: their inner edges end where those edges' lines cross,
    // so the two bands share a seam and neither lies over the other.
    const inner = strips.map((x) => ({ a: [x.a[0] + x.n[0] * x.across, x.a[1] + x.n[1] * x.across, x.a[2]] as Vec3, e: [x.e[0] + x.n[0] * x.across, x.e[1] + x.n[1] * x.across, x.e[2]] as Vec3 }));
    for (let i = 0; i < strips.length; i++) {
      for (let j = i + 1; j < strips.length; j++) {
        const si = strips[i]!, sj = strips[j]!;
        if (si.s !== sj.s || si.z0 !== sj.z0) continue;
        for (const ei of ['a', 'e'] as const) for (const ej of ['a', 'e'] as const) {
          const P = si[ei];
          if (!near(P, sj[ej], 1e-3)) continue;
          // The two inner lines: p + t d, q + u f.
          const p = inner[i]![ei], d = unit(sub(si.e, si.a)), q = inner[j]![ej], f = unit(sub(sj.e, sj.a));
          const den = d[0] * f[1] - d[1] * f[0];
          const X: Vec3 = Math.abs(den) < 1e-9 ? p : (() => { const t = ((q[0] - p[0]) * f[1] - (q[1] - p[1]) * f[0]) / den; return [p[0] + d[0] * t, p[1] + d[1] * t, p[2]]; })();
          inner[i]![ei] = X; inner[j]![ej] = X;
        }
      }
    }
    strips.forEach((x, i) => {
      const { a, e } = x, ia = inner[i]!.a, ie = inner[i]!.e;
      const ring = (z: number): Vec3[] => [[a[0], a[1], z], [e[0], e[1], z], [ie[0], ie[1], z], [ia[0], ia[1], z]];
      x.s.tube([ring(x.z0), ring(x.z1)]);
    });
    ids[`${room}Trim`] = b.solid('Mesh', names[room], [[kick.faces(), COLOURS.trim], [trim.faces(), COLOURS.trim]]);
  }

  // ---- landing gear: three legs, each folding aft into its bay in the keel behind two doors
  const gearLen = BAYS.nose.top - 0.6 - GROUND;
  {
    const leg = (key: string, bay: Bay): void => {
      const xc = (bay.x0 + bay.x1) / 2, pivot: Vec3 = [xc, bay.y1 - 0.5, bay.top - 0.6];
      const local = placed(new Shell().box([-0.22, -0.22, -gearLen + 0.25], [0.22, 0.22, 0]).box([-0.8, -0.55, -gearLen], [0.8, 0.55, -gearLen + 0.25])
        .box([-0.1, 0.22, -gearLen + 0.3], [0.1, 0.5, -gearLen + 1.0]).box([-0.5, -0.12, -0.12], [0.5, 0.12, 0.12]).faces());
      const door = (hinge: number, to: number): Face[] => {
        const ring = (up: number): Vec3[] => ([[hinge, bay.y0], [hinge, bay.y1], [to, bay.y1], [to, bay.y0]] as const).map(([x, y]): Vec3 => [x, y, bellyZ(y) + up]);
        return placed(new Shell().tube([ring(0), ring(0.06)]).faces());
      };
      const doors = [{ faces: door(bay.x0, xc - 0.01), hinge: bay.x0, sign: 1 }, { faces: door(bay.x1, xc + 0.01), hinge: bay.x1, sign: -1 }];
      const frames: Face[][] = [];
      for (let k = 0; k <= 10; k++) {
        // The doors are fully open (hanging) until the leg is 70% retracted, then close behind it.
        const open = Math.min(1, (10 - k) / 3);
        const f = moved(local, multiply(translation(pivot), rotation([1, 0, 0], -9 * k)));
        for (const dr of doors) {
          const p0: Vec3 = [dr.hinge, bay.y0, bellyZ(bay.y0)], p1: Vec3 = [dr.hinge, bay.y1, bellyZ(bay.y1)];
          f.push(...moved(dr.faces, turnAbout(p0, sub(p1, p0), dr.sign * 90 * open)));
        }
        frames.push(f);
      }
      const gid = b.one(addLandingGear(at(frames, 0), { group: 'Landing gear' }));
      b.frames(gid, frames);
      b.run(setFaceAttributes(gid, 'all', { paint: paint(COLOURS.gear) }, { state: 'all' }));
      b.run(setFaceAttributes(gid, at(frames, 0).map((_, i) => i).filter((i) => i >= local.length), { paint: paint(COLOURS.brim) }, { state: 'all' }));
      ids[key] = gid;
    };
    leg('gearNose', BAYS.nose); leg('gearPort', BAYS.port); leg('gearStbd', BAYS.stbd);
  }

  // ---- the doors' state frames
  // The bulkhead door: two leaves that slide apart into the bulkhead, a tenth of the way each state.
  if (ids.d1) {
    const { min, max } = bounds(facesOf(b.d, ids.d1, 0));
    const yc = (min[1] + max[1]) / 2, xm = (min[0] + max[0]) / 2, half = (max[0] - min[0]) / 2;
    const leaf = (x0: number, x1: number): Face[] => placed(new Shell().box([x0, yc - 0.12, min[2]], [x1, yc + 0.12, max[2]])
      .box([x0 + 0.3, yc - 0.15, min[2] + 3.2], [x1 - 0.3, yc + 0.15, min[2] + 3.5]).box([x0 + 0.3, yc - 0.14, min[2] + 4.3], [x1 - 0.3, yc + 0.14, max[2] - 0.5]).faces());
    const port = leaf(min[0], xm), stbd = leaf(xm, max[0]);
    b.frames(ids.d1, Array.from({ length: 11 }, (_, k) => [...moved(port, translation([-half * k / 10, 0, 0])), ...moved(stbd, translation([half * k / 10, 0, 0]))]));
    b.run(setFaceAttributes(ids.d1, 'all', { paint: paint(COLOURS.locker) }, { state: 'all' }));
    b.log.push(`bulkhead door: ${(max[0] - min[0]).toFixed(2)} ft wide, ${(max[2] - min[2]).toFixed(2)} high, leaves 0.24 ft thick in a wall ${(ROOMS.cockpit.y0 - ROOMS.cabin.y1).toFixed(2)} ft thick`);
  }
  // The hatch: a folding airstair. The leaf is hinged along its sill and swings aft and down; its inner face carries
  // the treads, level when it is down; a cleated foot then slides out of the leaf to the ground.
  const stair = { pitchDeg: 0, lengthFt: 0, footY: 0, x0: 0, x1: 0 };
  if (ids.hatch) {
    const { min, max } = bounds(facesOf(b.d, ids.hatch, 0));
    const w = (max[0] - min[0]) / 2 - 0.03, len = max[2] - min[2], hinge: Vec3 = [(min[0] + max[0]) / 2, min[1], min[2]];
    const drop = min[2] - GROUND, pitch = 40 * Math.PI / 180, total = drop / Math.sin(pitch), reach = total - len;
    const run = 0.85, step = run / Math.cos(pitch);
    // Local to the leaf: x across, y its thickness (inboard when shut), z along it from the hinge.
    const leaf = new Shell().box([-w, 0, 0], [w, 0.2, len]);
    for (const m of [-1, 1]) leaf.box([m === 1 ? w - 0.12 : -w, 0.2, 0], [m === 1 ? w : -w + 0.12, 0.72, len]);       // stringers
    for (let l = 0.3; l + step <= len + 1e-6; l += step) {
      const tri = (x: number): Vec3[] => [[x, 0.2, l], [x, 0.2 + run * Math.sin(pitch), l + run * Math.cos(pitch)], [x, 0.2, l + step]];
      leaf.tube([tri(-w + 0.12), tri(w - 0.12)]);                                                                     // a tread and its riser
    }
    const foot = new Shell().box([-w + 0.3, 0.05, len - reach - 0.3], [w - 0.3, 0.15, len]);
    for (const dz of [0.5, 1.4, 2.3, 3.2]) if (dz < reach) foot.box([-w + 0.3, 0.15, len - dz - 0.06], [w - 0.3, 0.2, len - dz + 0.06]); // cleats
    const leafF = placed(leaf.faces()), footF = placed(foot.faces());
    const frames: Face[][] = [];
    for (let k = 0; k <= 10; k++) {
      // Seven states to swing down, three to run the foot out.
      const swing = Math.min(k, 7) / 7 * (90 + 40), out = Math.max(0, k - 7) / 3 * reach;
      const m = multiply(translation(hinge), rotation([1, 0, 0], swing));
      // Stowed, the foot lies inside the leaf's thickness: its end 0.02 ft short of the leaf's end while the leaf swings,
      // and its cleats' tops 0.01 ft under the leaf's inner face until it is right out, so no face of it lies in a face
      // of the leaf (the two ends fought for depth, seen from outside, in states 1 to 7). Right out, in state 10, it is
      // where it always was.
      const stow: Vec3 = [0, k < 10 ? -0.01 : 0, k <= 7 ? -0.02 : 0];
      frames.push([...moved(leafF, m), ...moved(footF, multiply(m, translation([stow[0], stow[1], out + stow[2]])))]);
    }
    b.frames(ids.hatch, frames);
    b.run(setFaceAttributes(ids.hatch, 'all', { paint: paint(COLOURS.gear) }, { state: 'all' }));
    // The leaf's outer face is the hull's: the first box's face that looks aft when shut.
    const outerFaces = leafF.map((f, i) => ({ i, y: Math.max(...f.tris.flat().map((v) => v.pos[1])) })).filter((f) => f.y < 1e-6 && f.i < 6).map((f) => f.i);
    b.run(setFaceAttributes(ids.hatch, outerFaces, { paint: paint(COLOURS.hull) }, { state: 'all' }));
    Object.assign(stair, { pitchDeg: 40, lengthFt: total, footY: hinge[1] - total * Math.cos(pitch), x0: min[0], x1: max[0] });
    b.log.push(`hatch: leaf ${len.toFixed(2)} ft, foot runs out ${reach.toFixed(2)} ft, ${total.toFixed(2)} ft of stair at 40 degrees down ${drop.toFixed(2)} ft to the ground at y ${stair.footY.toFixed(1)}; closed slab was y ${min[1].toFixed(2)} to ${max[1].toFixed(2)}`);
  }

  // ---- the ramp as the game boards it: the boarding-ramp protocol (build/ramp.ts),
  // the pattern of the Pelican, Starseeker and Draco ramps with the mouth ending where the ramp's floor meets the ground.
  // An open Door never blocks (AuScDoor::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11585 on), so the stair leaf is looks only; the ramp is a Barrier floor
  // along the treads, a RoomVoid down it, the door's hull void as the mouth and a HullVoid for the shut state, all tied
  // to the hatch, and the switches at hand height. The tread line is the stair's: the deck edge at y -6.4, 40 degrees
  // down to y -11.4, steeper below.
  if (ids.hatch) {
    const added = b.run(addBoardingRamp(ids.hatch, rampSpec(SCALE)));
    [ids.rampFloor, ids.rampRoom, ids.rampShut] = added as [number, number, number];
  }

  // ---- systems: service panels on the side walls of the apse, the FTL drive's panel
  {
    const wx = at(at(AFTERBODY, 1).side, 2)[0] - WALL - 0.03;
    const panel = (type: string, m: 1 | -1, y: number, settings?: Record<string, number>): number =>
      b.one(addPartOfType(type, { at: [m * wx, y, DECK + 4.4], facing: [-m, 0, 0], size: [0.9, 0.9] }, settings, { group: 'Transporter' }));
    panel('PanelPowerPlant', -1, -6.0); panel('PanelCapacitor', -1, -7.6); panel('PanelManeuverDrive', -1, -9.2);
    panel('PanelLifeSupport', 1, -6.0); panel('PanelSensor', 1, -7.6);
    const engineer = stations.engineer ?? 0;
    if (opts.ftl !== false) b.attempt('FTL panel', () => addPartOfType('PanelFTLDrive', { at: [wx, -9.2, DECK + 4.4], facing: [-1, 0, 0], size: [0.9, 0.9] }, { assoc_part: engineer }, { group: 'Transporter' }));
  }
  b.attempt('walk paths', () => generateWalkPaths());
  // The crew's way out, tied to the open hatch, in four legs that follow the walking surface at the generator's height
  // (0.5 m over a floor): inside to the deck's edge at the top of the ramp, down the treads to where they steepen, on to
  // where they meet the ground, and on to just past the join plane (build/ramp.ts addRampPath).
  if (ids.hatch) b.attempt('ramp path', () => addRampPath(ids.hatch!, rampSpec(SCALE)));
  const k = opts.scale ?? SCALE;
  if (k !== 1) {
    b.run(scaleShip(k));
    for (const r of [eyes, screenEyes]) for (const e of Object.keys(r)) { const p = r[e]!; r[e] = [p[0] * k, p[1] * k, p[2] * k]; }
    Object.assign(stair, { lengthFt: stair.lengthFt * k, footY: stair.footY * k, x0: stair.x0 * k, x1: stair.x1 * k });
  }
  const sys = sizeSystems(b.d, stations.engineer ?? 0);
  const volumes = sys.volumes;
  b.attempt('system volumes', () => sys.edit);
  b.log.push(`warp: hull ${(hullVolume(b.d) ?? 0).toFixed(0)} m3; a firing at setting 0 costs ${sys.warp.firing.toFixed(1)} at boost 0.9 (${sys.warp.firingAtQuality.toFixed(1)} at quality ${MIN_QUALITY}); the plant of ${sys.warp.powerPlant} m3 puts back ${sys.warp.recharge.toFixed(1)} over ${WARP_CYCLE_S} s at 75% less a standing draw of ${sys.warp.standing.toFixed(4)}/s; capacitor holds ${sys.warp.capacitorMax.toFixed(1)}${sys.warp.capacitorMax < sys.warp.firing ? ` (LESS than one firing at boost 0.9: it holds only drives of quality ${MIN_QUALITY} or better, ${sys.warp.firingAtQuality.toFixed(1)} a firing; the warp-not-sustained note flags a lower one)` : ''}`);
  return { design: b.d, log: b.log, ids, eyes, screenEyes, stations, stair, volumes, fit, warp: sys.warp, terminals };
}
