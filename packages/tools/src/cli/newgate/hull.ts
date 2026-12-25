// SPDX-License-Identifier: MIT
// The new gate ship's outside: one hull skin from the bill to the boom's end (the forebody stepping in to the apse at
// the transom, then raking down to the boom), the horns, pylons, nacelles, drive blocks and lantern. Feet, +y forward,
// +x starboard, z up; the belly under the cabin is z = 0 and the deck z = 2. Every number is this design's own choice
import { mesh, mirror, type Face, type Vec3 } from '@drydock-soh/core/api';

export const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export type P = readonly [halfWidth: number, z: number];
/** One cross-section at station `y`: the starboard side's corners from the belly's edge up to the roof's edge. */
export interface Section { readonly y: number; readonly side: readonly P[] }

/** The item at `i` (from the end when negative); an index outside the list is a mistake in this file, so it throws. */
export const at = <T>(a: readonly T[], i: number): T => {
  const v = a[i < 0 ? a.length + i : i];
  if (v === undefined) throw new Error(`no item ${i} of ${a.length}`);
  return v;
};

/**
 * The drawing was made at the first size (75 ft long) and is built larger: an FTL drive and the capacitor to engage it
 * need about 70.7 x (hull m3)^(1/3) m3 between them (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5057-5063, OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2466-2676 at quality 1),
 * which no hull under about 735 m3 can hold. Plan lengths grow by PLAN, heights by RISE; flat faces stay flat.
 */
export const PLAN = 1.45, RISE = 1.2;
/** The keel: the belly under the forebody, this far below the drawing's zero, for machinery under the deck. */
export const KEEL = -1.6;
const grow = (p: Vec3): Vec3 => [p[0] * PLAN, p[1] * PLAN, p[2] * RISE];
const same = (p: Vec3): Vec3 => p;

export const centroid = (pts: readonly Vec3[]): Vec3 => {
  let x = 0, y = 0, z = 0;
  for (const p of pts) { x += p[0]; y += p[1]; z += p[2]; }
  return [x / pts.length, y / pts.length, z / pts.length];
};
/** Newell's normal of a polygon (not unit length). */
const normalOf = (pts: readonly Vec3[]): Vec3 => {
  let x = 0, y = 0, z = 0;
  for (let i = 0; i < pts.length; i++) {
    const a = at(pts, i), b = at(pts, (i + 1) % pts.length);
    x += (a[1] - b[1]) * (a[2] + b[2]); y += (a[2] - b[2]) * (a[0] + b[0]); z += (a[0] - b[0]) * (a[1] + b[1]);
  }
  return [x, y, z];
};

/**
 * Collects flat polygons into faces. Each is turned to face away from a point given as inside the solid (or towards
 * it, for a room's inner faces); a four-sided one that isn't flat becomes two triangles. `map` moves every corner as
 * it is stored (the outside's solids are drawn at the first size and stored grown).
 */
export class Shell {
  private readonly verts: Vec3[] = [];
  private readonly index = new Map<string, number>();
  private readonly polys: number[][] = [];
  constructor(private readonly inward = false, private readonly map: (p: Vec3) => Vec3 = same) {}
  private v(p: Vec3): number {
    const q = this.map(p);
    const k = q.map((x) => Math.round(x * 1e4)).join(',');
    let i = this.index.get(k);
    if (i === undefined) { i = this.verts.length; this.verts.push(q); this.index.set(k, i); }
    return i;
  }
  /** A polygon facing away from `inside` (towards it when the shell is a room's). */
  add(pts: readonly Vec3[], inside: Vec3): this {
    if (pts.length === 4) {
      const p0 = at(pts, 0), p1 = at(pts, 1), p2 = at(pts, 2), p3 = at(pts, 3);
      const n = cross(sub(p1, p0), sub(p2, p0));
      const len = Math.hypot(n[0], n[1], n[2]) || 1;
      if (Math.abs(dot(n, sub(p3, p0)) / len) > 1e-4) return this.add([p0, p1, p2], inside).add([p0, p2, p3], inside);
    }
    const out = dot(normalOf(pts), sub(centroid(pts), inside)) > 0;
    const ordered = out !== this.inward ? [...pts] : [...pts].reverse();
    this.polys.push(ordered.map((p) => this.v(p)));
    return this;
  }
  /** The sides between two rings of as many corners each; `open` leaves out the last (from the last corner to the first). */
  band(a: readonly Vec3[], b: readonly Vec3[], open = false): this {
    const c = centroid([...a, ...b]);
    for (let i = 0; i < a.length - (open ? 1 : 0); i++) { const j = (i + 1) % a.length; this.add([at(a, i), at(a, j), at(b, j), at(b, i)], c); }
    return this;
  }
  /** A box between two corners. */
  box(min: Vec3, max: Vec3): this {
    const [x0, y0, z0] = min, [x1, y1, z1] = max;
    const c: Vec3 = [(x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2];
    const a: Vec3[] = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]], b: Vec3[] = [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]];
    return this.band(a, b).add(a, c).add(b, c);
  }
  /** A solid through rings of as many corners each, capped at both ends. */
  tube(rings: readonly (readonly Vec3[])[]): this {
    for (let i = 0; i + 1 < rings.length; i++) this.band(at(rings, i), at(rings, i + 1));
    return this.add(at(rings, 0), centroid(at(rings, 1))).add(at(rings, -1), centroid(at(rings, -2)));
  }
  /**
   * A frame between two rings of as many corners each, one inside the other, pushed out along `depth`: for each side an
   * inner face, an outer face and the two faces between. `skip` names sides to leave out (a frame's foot on the floor).
   */
  frame(inner: readonly Vec3[], outer: readonly Vec3[], depth: Vec3, skip: readonly number[] = []): this {
    const far = (p: Vec3): Vec3 => [p[0] + depth[0], p[1] + depth[1], p[2] + depth[2]];
    for (let i = 0; i < inner.length; i++) {
      if (skip.includes(i)) continue;
      const j = (i + 1) % inner.length;
      const a = at(inner, i), b = at(inner, j), c = at(outer, j), d = at(outer, i);
      const m = centroid([a, b, c, d, far(a), far(b), far(c), far(d)]);
      this.add([a, b, far(b), far(a)], m).add([d, c, far(c), far(d)], m).add([a, b, c, d], m).add([far(a), far(b), far(c), far(d)], m);
      if (skip.includes(j)) this.add([b, c, far(c), far(b)], m);
      if (skip.includes((i + inner.length - 1) % inner.length)) this.add([a, d, far(d), far(a)], m);
    }
    return this;
  }
  get count(): number { return this.polys.length; }
  faces(): Face[] { return mesh(this.verts, this.polys) as Face[]; }
}

/** A shell for the outside: drawn at the first size, stored grown. */
const drawn = (): Shell => new Shell(false, grow);
/** A solid through rings of as many corners each, capped at both ends, drawn at the first size. */
const tube = (rings: readonly (readonly Vec3[])[]): Face[] => drawn().tube(rings).faces();

/** A section's ring: the starboard corners from the belly up, then the port ones down. */
const ringOf = (s: Section): Vec3[] => [
  ...s.side.map(([w, z]): Vec3 => [w, s.y, z]),
  ...[...s.side].reverse().map(([w, z]): Vec3 => [-w, s.y, z]),
];

/** The half-width at which (x, y, z) lies on the plane through a, b and c. */
const xOnPlane = (a: Vec3, b: Vec3, c: Vec3, y: number, z: number): number => {
  const n = cross(sub(b, a), sub(c, a));
  return a[0] - (n[1] * (y - a[1]) + n[2] * (z - a[2])) / n[0];
};

const r2 = (x: number): number => Math.round(x * 100) / 100;
/** The keel's depth on the drawing. */
const K = KEEL / RISE;

/**
 * The forebody (cockpit and cabin) as drawn: a faceted crown standing on a thin brim. Each side: belly edge, the brim's
 * lower and upper edge, the foot of the crown's wall, its shoulder, the roof's edge. The crown's walls lean in
 * (tumblehome): the foot is well outside the shoulder. The canopy is three flat panes between the sill (y 28) and the
 * brow (y 21). Shoulders aft of the sill are worked out so that each cheek and wall is one flat face; the roof's bevels
 * aft of the brow are pairs of triangles, facets on purpose, and carry no window. The belly is a flat keel from the
 * brow to the barbs.
 */
const FOREBODY_DRAWN: readonly Section[] = ((): Section[] => {
  const lip: Section = { y: 33, side: [[3.6, 1.7], [4.6, 2.0], [4.6, 3.0], [4.3, 3.08], [4.0, 3.15], [3.6, 3.2]] };
  // The brow: roof edge and foot chosen; the shoulder lies on the sill's roof-to-shoulder line moved to it (a flat
  // cheek pane), and the sill's foot is set so the cheek's lower facet is flat too (its two ends parallel).
  const sillShoulder: P = [6.2, 3.5], sillRoof: P = [4.4, 4.8];
  const browRoof: P = [5.0, 13.6], browFoot: P = [10.6, 4.4];
  const t = (browRoof[1] - 10.5) / (sillRoof[1] - sillShoulder[1]);
  const browShoulder: P = [r2(browRoof[0] + t * (sillShoulder[0] - sillRoof[0])), 10.5];
  const lean = (browFoot[0] - browShoulder[0]) / (browShoulder[1] - browFoot[1]);
  const sill: Section = { y: 28, side: [[5.6, 0.8 + 0.6 * K], [8.1, 2.2], [8.1, 3.2], [sillShoulder[0] + 0.1 * lean, 3.4], sillShoulder, sillRoof] };
  const p3 = (s: Section, i: number): Vec3 => { const p = at(s.side, i); return [p[0], s.y, p[1]]; };
  const brow: Section = { y: 21, side: [[8, K], [13.0, 2.2], [13.0, 3.2], browFoot, browShoulder, browRoof] };
  const after = (prev: Section, y: number, belly: P, brim: number, foot: P, shoulderZ: number, roof: P): Section => {
    const f: Vec3 = [foot[0], y, foot[1]];
    const sx = xOnPlane(p3(prev, 3), p3(prev, 4), f, y, shoulderZ);
    return { y, side: [belly, [brim, 2.2], [brim, 3.2], foot, [sx, shoulderZ], roof] };
  };
  // The nape: the roof falls from the brow to here, over the bulkhead, then runs nearly level: the crown has a peak.
  const nape = after(brow, 12, [8.3, K], 14.2, [11.2, 4.5], 10.4, [5.6, 12.6]);
  // The barbs: the brim's widest point, abreast of the cabin.
  const barb = after(nape, 4, [8.5, K], 15.5, [11.8, 4.6], 10.3, [5.8, 12.5]);
  // The transom: the forebody ends square. The hatch is in its port side.
  const transom = after(barb, -4, [8, 0.3 + K], 16.4, [12.4, 4.6], 10.2, [6.0, 12.4]);
  return [lip, sill, brow, nape, barb, transom];
})();

/**
 * The apse (the transporter's alcove) and the boom (the FTL drive and its capacitor) behind it, as drawn: one narrower
 * run of sections on the ship's axis. Belly edge, chine, shoulder, roof edge. The apse's roof rakes down onto the boom
 * between y -9.5 and -14.
 */
const AFTERBODY_DRAWN: readonly Section[] = [
  { y: -4, side: [[4.0, 0.6 + 0.8 * K], [5.2, 1.8], [5.2, 9.9], [2.9, 12.2]] },
  { y: -9.5, side: [[3.9, 1.0 + 0.5 * K], [5.0, 2.2], [5.0, 9.7], [2.8, 12.0]] },
  { y: -14, side: [[3.6, 1.0], [5.0, 2.4], [5.0, 7.4], [3.0, 8.8]] },
  { y: -20, side: [[3.4, 1.2], [4.8, 2.6], [4.8, 7.4], [3.0, 8.8]] },
  { y: -30, side: [[2.2, 3.2], [3.2, 4.2], [3.2, 7.0], [2.0, 7.8]] },
];

const built = (s: Section): Section => ({ y: s.y * PLAN, side: s.side.map(([w, z]): P => [w * PLAN, z * RISE]) });
/** The forebody's sections as built (feet): lip, sill, brow, nape, barb, transom. */
export const FOREBODY: readonly Section[] = FOREBODY_DRAWN.map(built);
/** The apse's and boom's sections as built. */
export const AFTERBODY: readonly Section[] = AFTERBODY_DRAWN.map(built);
/** Where the forebody ends and the apse begins. */
export const TRANSOM_Y = -4 * PLAN;

/** The hatch's panel of the transom, each side, as drawn: one flat upright face from the apse's wall outboard. */
const HATCH_PANEL = { inner: 5.2, outer: 10.0, bottom: 1.8 } as const;

/** A landing gear bay: a recess in the keel, as built. The belly's skin is cut round it. */
export interface Bay { readonly x0: number; readonly x1: number; readonly y0: number; readonly y1: number; readonly top: number }
export const BAYS: { readonly nose: Bay; readonly port: Bay; readonly stbd: Bay } = {
  nose: { x0: -1.3, x1: 1.3, y0: 21, y1: 27.4, top: 1.0 },
  port: { x0: -9.2, x1: -6.6, y0: -4.8, y1: 2.6, top: 1.0 },
  stbd: { x0: 6.6, x1: 9.2, y0: -4.8, y1: 2.6, top: 1.0 },
};
/** The keel's height at station y, as built: level from the brow to the barbs, rising a little to the transom. */
export const bellyZ = (y: number): number => {
  const barb = at(FOREBODY, 4), transom = at(FOREBODY, 5);
  const zb = at(barb.side, 0)[1], zt = at(transom.side, 0)[1];
  return y >= barb.y ? zb : zb + (zt - zb) * (barb.y - y) / (barb.y - transom.y);
};
const drawnAt = (p: Vec3): Vec3 => [p[0] / PLAN, p[1] / PLAN, p[2] / RISE];

/** The belly between two rings with gear bays let into it: the skin round each bay's mouth, the bay's walls and its top. */
function bellyWithBays(s: Shell, a: readonly Vec3[], b: readonly Vec3[], bays: readonly Bay[]): void {
  const A = at(a, -1), B = at(a, 0), C = at(b, 0), D = at(b, -1);
  const above: Vec3 = [0, (A[1] + C[1]) / 2, 6];
  // Each bay's mouth: fore-port, fore-starboard, aft-starboard, aft-port.
  const mouth = (bay: Bay): Vec3[] => ([[bay.x0, bay.y1], [bay.x1, bay.y1], [bay.x1, bay.y0], [bay.x0, bay.y0]] as const).map(([x, y]) => drawnAt([x, y, bellyZ(y)]));
  const first = at(bays, 0);
  if (bays.length === 1) {
    const H = mouth(first), O = [A, B, C, D];
    for (let i = 0; i < 4; i++) s.add([at(O, i), at(O, (i + 1) % 4), at(H, (i + 1) % 4), at(H, i)], above);
  } else {
    const L = mouth(first), R = mouth(at(bays, 1));
    const [L0, L1, L2, L3] = [at(L, 0), at(L, 1), at(L, 2), at(L, 3)], [R0, R1, R2, R3] = [at(R, 0), at(R, 1), at(R, 2), at(R, 3)];
    s.add([D, A, L0, L3], above).add([A, B, R1, R0], above).add([A, R0, L1], above).add([A, L1, L0], above);
    s.add([C, D, L3, L2], above).add([C, L2, R3], above).add([C, R3, R2], above).add([B, C, R2, R1], above).add([L1, R0, R3, L2], above);
  }
  for (const bay of bays) {
    const H = mouth(bay), T = H.map((p): Vec3 => [p[0], p[1], bay.top / RISE]);
    const c = centroid([...H, ...T]);
    for (let i = 0; i < 4; i++) {
      const q = [at(H, i), at(H, (i + 1) % 4), at(T, (i + 1) % 4), at(T, i)];
      const m = centroid(q);
      s.add(q, [m[0] + (m[0] - c[0]), m[1] + (m[1] - c[1]), m[2]]);
    }
    s.add(T, [c[0], c[1], c[2] + 5]);
  }
}

/** The hull: one closed skin, so a wrapped texture runs from the bill to the boom's end and a window names one part. */
export function hullFaces(): Face[] {
  const s = drawn();
  const fore = FOREBODY_DRAWN.map(ringOf), aft = AFTERBODY_DRAWN.map(ringOf);
  s.add(at(fore, 0), centroid(at(fore, 1)));
  for (let i = 0; i + 1 < fore.length; i++) {
    // The nose gear's bay is under the cockpit (brow to nape), the main gear's two under the cabin's after end.
    const bays = i === 2 ? [BAYS.nose] : i === 4 ? [BAYS.port, BAYS.stbd] : [];
    s.band(at(fore, i), at(fore, i + 1), bays.length > 0);
    if (bays.length) bellyWithBays(s, at(fore, i), at(fore, i + 1), bays);
  }
  for (let i = 0; i + 1 < aft.length; i++) s.band(at(aft, i), at(aft, i + 1));
  s.add(at(aft, -1), centroid(at(aft, -2)));
  // The transom: the ring of wall between the forebody's last section and the apse's first, in flat convex pieces.
  const y = -4, inside: Vec3 = [0, 4, 6];
  const O = at(FOREBODY_DRAWN, -1).side, I = at(AFTERBODY_DRAWN, 0).side;
  const o = (i: number): P => at(O, i), n = (i: number): P => at(I, i);
  const { outer, bottom } = HATCH_PANEL;
  // Where the door panel's outer edge meets the line from the apse's shoulder to the crown's shoulder.
  const topZ = n(2)[1] + (o(4)[1] - n(2)[1]) * (outer - n(2)[0]) / (o(4)[0] - n(2)[0]);
  for (const m of [1, -1]) {
    const q = (p: P): Vec3 => [m * p[0], y, p[1]];
    const a: P = [outer, bottom], b: P = [outer, topZ];
    s.add([q(n(1)), q(a), q(b), q(n(2))], inside);        // the door panel
    s.add([q(a), q(o(1)), q(o(2)), q(o(3))], inside);     // the brim's end
    s.add([q(a), q(o(3)), q(o(4)), q(b)], inside);        // the crown wall's end
    s.add([q(n(2)), q(b), q(o(5)), q(n(3))], inside);     // over the apse's shoulder
    s.add([q(b), q(o(4)), q(o(5))], inside);
    s.add([q(n(0)), q(o(0)), q(a), q(n(1))], inside);     // under the door panel
    s.add([q(o(0)), q(o(1)), q(a)], inside);
  }
  s.add([[o(5)[0], y, o(5)[1]], [-o(5)[0], y, o(5)[1]], [-n(3)[0], y, n(3)[1]], [n(3)[0], y, n(3)[1]]], inside);
  s.add([[o(0)[0], y, o(0)[1]], [-o(0)[0], y, o(0)[1]], [-n(0)[0], y, n(0)[1]], [n(0)[0], y, n(0)[1]]], inside);
  return s.faces();
}

/**
 * The dorsal spine: a raised trunk on the axis (sensor and life-support runs: decoration as far as the game goes). It
 * breaks the roof's long level line with three planes: a ramp up behind the nape, a long back rising to the transom,
 * a step down there, then a rake down over the apse to the boom. Flat sides, flat top.
 */
export const spineFaces = (): Face[] => {
  const ring = (y: number, zb: number, zt: number, wb: number, wt: number): Vec3[] => [[wb, y, zb], [wt, y, zt], [-wt, y, zt], [-wb, y, zb]];
  return tube([ring(10.5, 12.3, 12.62, 1.7, 1.0), ring(7, 12.2, 14.4, 1.7, 0.9), ring(-3.4, 12.2, 14.9, 1.6, 0.9), ring(-4.4, 12.0, 13.5, 1.6, 0.9), ring(-9.2, 11.8, 13.3, 1.5, 0.8), ring(-14.6, 8.4, 9.2, 1.4, 0.8)]);
};

/** A six-sided ring about (xc, zc) at `y`, `w` half its width and `h` half its height; `rake` moves its top forward and its bottom aft. */
const hex = (y: number, xc: number, zc: number, w: number, h: number, rake = 0): Vec3[] => [
  [xc + w, y, zc], [xc + w / 2, y + rake, zc + h], [xc - w / 2, y + rake, zc + h], [xc - w, y, zc], [xc - w / 2, y - rake, zc - h], [xc + w / 2, y - rake, zc - h],
];

export const both = (f: Face[]): Face[] => [...f, ...(mirror(f, 'x') as Face[])];

/** The lantern on the boom's end: the FTL drive's emitter, a fat six-sided body. */
export const lanternFaces = (): Face[] => tube([hex(-28.5, 0, 5.6, 2.2, 1.8), hex(-30.5, 0, 5.6, 3.9, 3.2), hex(-35.5, 0, 5.6, 3.9, 3.2), hex(-39, 0, 5.6, 1.7, 1.4)]);
/** The lantern's lit bands and tip, and the maneuver drives' exhausts: flat plates a hair proud. */
export const lanternDetail = (): { band: Face[]; tip: Face[]; exhaust: Face[] } => ({
  band: drawn().tube([hex(-31.5, 0, 5.6, 3.96, 3.26), hex(-32.3, 0, 5.6, 3.96, 3.26)]).tube([hex(-33.7, 0, 5.6, 3.96, 3.26), hex(-34.5, 0, 5.6, 3.96, 3.26)]).faces(),
  tip: tube([hex(-38.9, 0, 5.6, 1.4, 1.1), hex(-39.15, 0, 5.6, 1.4, 1.1)]),
  exhaust: both(drawn().box([3.7, -26.15, 3.4], [6.3, -25.9, 6.8]).faces()),
});
/** The bill's sensor strip under the lip. */
export const sensorFaces = (): Face[] => drawn().box([-3.2, 33, 2.2], [3.2, 33.12, 2.8]).faces();

/**
 * The starboard horn: the brim carried aft past the transom as a swept blade, as thin as the brim, standing clear of the
 * apse so the hatch's approach between them is open. It carries the nacelle over its tip. Its outline from above: outer
 * root, outer tip, after tip, inner root's trailing corner, then into the brim.
 */
const HORN = { outline: [[16.4, -4], [17.9, -13], [16.3, -20], [10.4, -6], [10.4, 2], [15.6, 2]], bottom: 2.2, top: 3.2 } as const;
export const hornFaces = (): Face[] => {
  const ringAt = (z: number, more: number): Vec3[] => HORN.outline.map(([x, y]): Vec3 => [x + (x > 12 && y < 0 ? more : 0), y, z]);
  // A knife edge outboard: the middle of its thickness stands 0.3 ft further out.
  return tube([ringAt(HORN.bottom, 0), ringAt((HORN.bottom + HORN.top) / 2, 0.3), ringAt(HORN.top, 0)]);
};

/** Where the starboard nacelle's axis runs, as drawn. */
const NACELLE = { x: 18.4, z: 11.7, front: -3, back: -29 } as const;

/**
 * The starboard nacelle: a tall six-sided body, 7 ft deep at the collector and 3.5 at the tail as drawn, its top nearly
 * level and its belly rising aft. The collector's face is raked, top forward.
 */
export const nacelleFaces = (): Face[] => {
  const { x, z, front, back } = NACELLE;
  return tube([
    hex(front - 1.6, x, z, 1.9, 2.7, 1.3),
    hex(front - 2.6, x, z, 2.8, 3.5, 1.6),
    hex(front - 9, x, z + 0.2, 2.8, 3.3),
    hex(back + 8, x, z + 0.9, 2.4, 2.5),
    hex(back, x, z + 1.6, 1.3, 1.75),
  ]);
};
/**
 * What flat facets allow on a nacelle, each a hair proud of it: the collector's glowing face, a lit grille along each
 * flank, a spine fin, two raised ribs where the body's facets change, and the tail's lit cap.
 */
export const nacelleDetail = (): { collector: Face[]; grille: Face[]; fin: Face[]; ribs: Face[]; tail: Face[] } => {
  const { x, z, front, back } = NACELLE;
  return {
    collector: both(tube([hex(front - 1.45, x, z, 1.5, 2.3, 1.15), hex(front - 1.75, x, z, 1.5, 2.3, 1.15)])),
    grille: both(drawn().box([x - 2.86, front - 9, z - 1.2], [x - 2.7, back + 9, z + 0.6]).box([x + 2.7, front - 9, z - 1.2], [x + 2.86, back + 9, z + 0.6]).faces()),
    fin: both(tube([[[x, front - 6, z + 3.3], [x + 0.25, front - 9, z + 3.3], [x, back + 6, z + 3.3], [x - 0.25, front - 9, z + 3.3]], [[x, front - 9, z + 4.6], [x + 0.1, front - 10, z + 4.6], [x, back + 9, z + 4.2], [x - 0.1, front - 10, z + 4.6]]])),
    ribs: both(drawn().tube([hex(front - 8.7, x, z + 0.2, 2.9, 3.4), hex(front - 9.3, x, z + 0.2, 2.9, 3.4)]).tube([hex(back + 8.3, x, z + 0.9, 2.5, 2.6), hex(back + 7.7, x, z + 0.9, 2.5, 2.6)]).faces()),
    tail: both(tube([hex(back + 0.1, x, z + 1.6, 1.0, 1.4), hex(back - 0.15, x, z + 1.6, 1.0, 1.4)])),
  };
};

/** The starboard pylon: a swept blade from the horn's tip up to the nacelle's belly, leaning out a little. Its outline at each height: leading edge, outer face, trailing edge, inner face. */
export const pylonFaces = (): Face[] => {
  const ringAt = (z: number, x: number, lead: number, trail: number, thick: number): Vec3[] =>
    [[x, lead, z], [x + thick / 2, (lead + trail) / 2, z], [x, trail, z], [x - thick / 2, (lead + trail) / 2, z]];
  return tube([ringAt(2.9, 16.4, -8, -17.5, 1.8), ringAt(9.4, NACELLE.x - 0.2, -11, -18, 1.4)]);
};

/** The starboard maneuver drive block on the boom's flank, flaring aft to its exhaust. */
export const driveFaces = (): Face[] => {
  const ringAt = (y: number, x0: number, x1: number, z0: number, z1: number): Vec3[] => [[x1, y, z0], [x1, y, z1], [x0, y, z1], [x0, y, z0]];
  return tube([ringAt(-15, 4.4, 5.6, 3.6, 6.4), ringAt(-24, 3.4, 7.0, 2.8, 7.4), ringAt(-26, 3.4, 6.6, 3.1, 7.1)]);
};
