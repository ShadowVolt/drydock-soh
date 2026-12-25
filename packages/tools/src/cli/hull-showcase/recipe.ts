// SPDX-License-Identifier: MIT
// The hull-tools showcase: a small craft built from nothing by one list of edits that uses every hull tool. Its nose
// is along +y and the origin is inside the hull; lengths are in feet. build.ts applies the list to a new spacecraft,
// and the same list replays to the same bytes.
//
// Part ids are the ones the edits give: each new part takes the lowest free id, so a part that is used up (a cutter, a
// pod fused into the body) frees its id for the next. Every edit is plain data (a part's faces are given as shapes), so
// the list is the same list after JSON.parse(JSON.stringify(...)).
import * as api from '@drydock-soh/core/api';
import type { Edit } from '@drydock-soh/core/api';

type P3 = [number, number, number];
type P2 = [number, number];

const BODY = 1;
/** Used up in turn: the dish's cutter, the sensor pod, the ventral pod; then the plates take the id and keep it. */
const DISH_CUTTER = 2;
const SENSOR_POD = 2;
const VENTRAL_POD = 2;
const PLATES = 2;
const NACELLE = 3;
const NACELLE_TWIN = 4;
const PYLON = 5;
const PYLON_TWIN = 6;
const VANES = 7;
const VANES_TWIN = 8;
const CONDUIT = 9;
/** The first rib; the line array adds the others as parts 11 to 14. */
const RIB = 10;
const FIN = 15;
const SCOOP = 16;

/**
 * The parts the finished design holds, by id, and the twins among them (a part and its mirror image). The port
 * nacelle and pylon aren't twins at the end: they are deleted before the fillets, and the body's own symmetry makes
 * the port side from the filleted starboard side.
 */
export const SHOWCASE_PARTS = Object.freeze({
  body: BODY,
  plates: PLATES,
  vanes: VANES,
  conduit: CONDUIT,
  ribs: [RIB, 11, 12, 13, 14] as readonly number[],
  fin: FIN,
  scoop: SCOOP,
  twins: [[VANES, VANES_TWIN]] as readonly (readonly [number, number])[],
});

const paint = (r: number, g: number, b: number) => ({ paint: { spec: 1, a: 65535, r, g, b, pad: 0 } });
const HULL_GREY = paint(47000, 49000, 52000);
const PALE = paint(54000, 55000, 57000);
const BLUE_GREY = paint(36000, 42000, 50000);
const MID_BLUE = paint(30000, 38000, 50000);
const DARK = paint(20000, 26000, 36000);
const ORANGE = paint(52000, 40000, 26000);

/** Edits on the body, run with its symmetry on: the port half is rebuilt from the starboard half afterwards. */
const onBody = (...edits: Edit[]): Edit => api.withSymmetry([{ part: BODY }], edits);

const rr = (width: number, height: number, radius: number, segments = 4) => ({ roundedRect: { width, height, radius, segments } });
/** An oval with a crowned back and a flatter belly, through eight points, two of them on the centre line. */
const oval = (w: number, h: number) => ({
  spline: {
    control: [[w / 2, 0], [w * 0.36, h * 0.4], [0, h / 2], [-w * 0.36, h * 0.4], [-w / 2, 0], [-w * 0.37, -h * 0.36], [0, -h * 0.44], [w * 0.37, -h * 0.36]] as P2[],
    points: 24,
  },
});

/** The chine's height. */
const CHINE_Z = -0.3;
/** Where the aft end is trimmed square across. */
const AFT_Y = -10.8;

/**
 * The body: lofted along a gently curved spine from the aft end to the nose, rounded rectangles aft blending into
 * ovals of a different point count forward; its aft end trimmed to facets, their edges chamfered and each facet inset
 * (aftFacets); a chine split along each flank; its nose trimmed by intersect; a dish pocket in the bow; a sensor boss
 * fused in; an intake pushed into each flank.
 */
function body(): Edit[] {
  return [
    onBody(
      api.addSectionLoft({
        path: { through: [[0, -11, 0.6], [0, -5.5, 0.35], [0, 0, 0.15], [0, 5.5, 0.05], [0, 9.5, 0], [0, 12.5, 0]], points: 20 },
        profile: { perPoint: [rr(4.6, 2.6, 0.7), rr(6.2, 3.6, 1), rr(6.4, 3.8, 1.1), oval(5.2, 3.3), oval(3.4, 2.5), oval(1.5, 1.3)] },
        match: 'arc-length',
      }),
      api.setFaceAttributes(BODY, 'all', HULL_GREY),
    ),
    // The aft end trimmed to facets: square across, then the top, the belly and the starboard quarter (the port
    // quarter follows). Each meets the square aft face at over 40 degrees, so the edge between them is an edge to
    // every tool (two faces bent less than that across an edge can count as one bent quad).
    onBody(
      api.slicePart(BODY, { point: [0, AFT_Y, 0], normal: [0, -1, 0] }),
      api.slicePart(BODY, { point: [0, AFT_Y, 1.3], normal: [0, -1, 0.9] }),
      api.slicePart(BODY, { point: [0, AFT_Y, 0], normal: [0, -1, -0.95] }),
      api.slicePart(BODY, { point: [1.55, AFT_Y, 0], normal: [1, -1, 0] }),
    ),
    ...aftFacets(),
    // A chine along each flank, from just forward of the aft facets to the bow.
    onBody(api.slicePart(BODY, { point: [0, 1.5, CHINE_Z], normal: [0, 0, 1] }, { mode: 'split', within: { u: [0, 1, 0], halfU: 11.1, halfV: 4 } })),
    // The nose trimmed by intersect: kept inside a prism whose plan is a blunt arrowhead.
    onBody(
      api.cutPart(
        BODY,
        { shapes: [{ shape: 'extrude', args: [[[-9, -14], [9, -14], [9, 8], [0.45, 12.2], [-0.45, 12.2], [-9, 8]], -6, 6, 'z'] }] },
        { mode: 'intersect' },
      ),
    ),
    // The dish in the bow: a pocket cut by a revolved bowl, made as a part of its own, moved over the bow and used up.
    // The bowl's rim is one steep band from below the skin to above it all the way round, so the cut's seam stays on it.
    api.addPartOfType('Hull', { faces: { shapes: [{ shape: 'revolve', args: [[[0, -0.36], [0.3, -0.33], [0.55, -0.22], [0.62, -0.1], [0.8, 0.5], [0, 0.5]], 'z', 24] }] } }),
    api.transformParts([DISH_CUTTER], api.translation([0, 9.2, 1.2])),
    onBody(api.cutPart(BODY, { part: DISH_CUTTER }, { mode: 'pocket', keepCutter: false, faceAttributes: DARK })),
    // A sensor boss on the back, fused in by union.
    onBody(api.cutPart(BODY, { shapes: [{ shape: 'cylinder', args: [[0, -1.6, 1.9], 0.5, 0.55, 24] }] }, { mode: 'union', faceAttributes: MID_BLUE })),
    // An intake pushed into the starboard flank, between the chine and the shoulder; the port intake follows.
    onBody(api.pushPull(BODY, { box: [[3, -2.45, CHINE_Z - 0.001], [3.4, 0.25, 1.2]] }, { distance: -0.4 })),
  ];
}

/**
 * A face of the starboard quarter facet once the aft face's edges are chamfered and the square aft face and the top
 * and belly facets have their borders: the first of the body's faces lying in the quarter's plane. The quarter can't be picked by a box (the borders of
 * the top and belly facets run along its edges, inside any box that holds it), so it is grown from this face across
 * bends under a degree, which takes in the flat facet and nothing else. The showcase's test checks that it does.
 */
const QUARTER_SEED = 470;

/**
 * The aft end's facets, on the body itself: the four edges round the square aft face chamfered, and each facet inset
 * on its own as a region (the square aft face, the top and belly facets, the starboard quarter; the port quarter
 * follows), and the aft face's panel pushed in. Run right after the trims that make them, before anything else cuts
 * the body.
 */
function aftFacets(): Edit[] {
  const border = 0.08;
  // The quarter runs to a point at its lower forward corner, which takes a narrower border.
  const QUARTER_BORDER = 0.055;
  // The square aft face, the top facet and the belly facet, each by a box that holds all its corners and no other face's.
  const boxes: [P3, P3][] = [
    [[-3, AFT_Y - 0.001, -3], [3, AFT_Y + 0.001, 3]],
    [[-3, AFT_Y - 0.001, 1.299], [3, -10.2, 3]],
    [[-3, AFT_Y - 0.001, -3], [3, -9.95, 0.001]],
  ];
  return [
    // The chamfers first: a border's ring is cut into small faces where the outline has points close together, and
    // a chamfer cut back across those would leave pieces too thin to keep.
    onBody(api.bevelEdges(BODY, { sharperThanDeg: 30, within: [[-3, AFT_Y - 0.01, -3], [3, AFT_Y + 0.01, 3]] }, { width: 0.04, profile: 'chamfer' })),
    onBody(...boxes.map((box) => api.inset(BODY, { box }, { width: border })), api.inset(BODY, { seed: QUARTER_SEED, maxAngleDeg: 1 }, { width: QUARTER_BORDER })),
    // An inset has no depth, so the panel inside the square aft face's border is pushed in to show the border.
    onBody(api.pushPull(BODY, { box: [[-1.435, AFT_Y - 0.001, 0.115], [1.435, AFT_Y + 0.001, 1.185]] }, { distance: -0.12 })),
  ];
}

/**
 * The sensor pod: a coarse box subdivided two levels with only its base edges creased, so it rounds to a dome on a flat
 * base; its UVs laid as one sheet, so its faces share them; decimated to half its triangles, the creased base kept;
 * then fused onto the starboard side of the back. The port one follows.
 */
function sensorPod(): Edit[] {
  const lo: P3 = [0.9, -4.6, 1.96];
  const hi: P3 = [1.7, -3, 2.6];
  const base: P3[] = [[lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]]];
  return [
    api.addPartOfType('Hull', { faces: { shapes: [{ shape: 'box', args: [lo, hi] }] } }),
    api.subdivideParts([SENSOR_POD], { levels: 2, creaseDeg: 180, creases: base.map((a, i) => ({ a, b: base[(i + 1) % 4]! })) }),
    api.autoUV([{ part: SENSOR_POD }], { tileFt: 4 }),
    api.decimateParts([SENSOR_POD], { target: { ratio: 0.5 } }),
    onBody(api.cutPart(BODY, { part: SENSOR_POD }, { mode: 'union', faceAttributes: MID_BLUE })),
  ];
}

/** The ventral pod's middle height. */
const POD_Z = -3.1;

/** The ventral pod, lofted under the belly, and the smooth strut that joins it: a face region removed from each. */
function ventralPod(): Edit[] {
  // In the plane across y, a profile's u is z and its v is x. The pod's top is flat, 0.7 ft wide.
  const section = (high: number, wide: number, radius: number): P2[] =>
    (api.roundedRectProfile(high, wide, radius, 3) as P2[]).map(([u, v]): P2 => [u + POD_Z, v]);
  return [
    api.addSectionLoft({
      axis: 'y',
      sections: [
        { profile: section(0.5, 0.9, 0.2), at: -4.6 },
        { profile: section(1, 1.5, 0.4), at: -3.7 },
        { profile: section(1, 1.5, 0.4), at: -1.5 },
        { profile: section(0.5, 0.9, 0.2), at: -0.4 },
      ],
    }),
    api.setFaceAttributes(VENTRAL_POD, 'all', HULL_GREY),
    // The strut's foot on the belly: a rectangle marked out by three cuts, each kept to a strip of its plane.
    onBody(
      api.slicePart(BODY, { point: [0.5, -2.6, -1.7], normal: [1, 0, 0] }, { mode: 'split', within: { u: [0, 1, 0], halfU: 0.95, halfV: 0.5 } }),
      api.slicePart(BODY, { point: [0, -3.4, -1.7], normal: [0, 1, 0] }, { mode: 'split', within: { u: [1, 0, 0], halfU: 0.65, halfV: 0.5 } }),
      api.slicePart(BODY, { point: [0, -1.8, -1.7], normal: [0, 1, 0] }, { mode: 'split', within: { u: [1, 0, 0], halfU: 0.65, halfV: 0.5 } }),
    ),
    onBody(
      api.bridge(
        BODY,
        { region: { box: [[-0.501, -3.401, -2], [0.501, -1.799, -1.4]] } },
        { part: VENTRAL_POD, region: { box: [[-0.4, -3.701, POD_Z + 0.49], [0.4, -1.499, POD_Z + 0.51]] } },
        { curve: 'smooth' },
      ),
    ),
  ];
}

/**
 * The hatch in the back: its outline marked by three cuts (the fourth side follows on the port half), a border inset
 * inside it, and the panel pushed in 2 cm.
 */
function hatch(): Edit[] {
  const [y0, y1, hx, over] = [0.6, 2.4, 1, 0.15];
  const region = (m: number): [P3, P3] => [[-hx + m - 0.001, y0 + m - 0.001, 1.5], [hx - m + 0.001, y1 - m + 0.001, 2.6]];
  const border = 0.08;
  return [
    onBody(
      api.slicePart(BODY, { point: [hx, (y0 + y1) / 2, 2.1], normal: [1, 0, 0] }, { mode: 'split', within: { u: [0, 1, 0], halfU: (y1 - y0) / 2 + over, halfV: 0.6 } }),
      api.slicePart(BODY, { point: [0, y0, 2.1], normal: [0, 1, 0] }, { mode: 'split', within: { u: [1, 0, 0], halfU: hx + over, halfV: 0.6 } }),
      api.slicePart(BODY, { point: [0, y1, 2.1], normal: [0, 1, 0] }, { mode: 'split', within: { u: [1, 0, 0], halfU: hx + over, halfV: 0.6 } }),
    ),
    onBody(api.inset(BODY, { box: region(0) }, { width: border })),
    onBody(api.pushPull(BODY, { box: region(border) }, { distance: -0.02 / 0.3048 })),
  ];
}

/** Raised plates in a grid over the curved back forward of the hatch, and a few blocks outboard of them, in one Hull part. */
function plates(): Edit[] {
  const down = (x: number, y: number, deg = 0) => {
    const a = (deg * Math.PI) / 180;
    return { origin: [x, y, 4] as P3, u: [Math.cos(a), Math.sin(a), 0] as P3, v: [-Math.sin(a) + 0, Math.cos(a), 0] as P3 };
  };
  const grid = [3.7, 5.1, 6.6].flatMap((y) => [-1, 0, 1].map((x) => ({ outline: rr(0.75, 1.25, 0.15, 3), frame: down(x, y), lift: 0.06 })));
  const blocks = [4.2, 6.2].flatMap((y) => [-1.75, 1.75].map((x) => ({ outline: rr(0.35, 0.6, 0.08, 2), frame: down(x, y), lift: 0.16, kind: 'block' as const })));
  return [
    api.addPlates(BODY, grid, { faceAttributes: PALE }),
    api.addPlates(BODY, blocks, { into: PLATES, faceAttributes: ORANGE }),
  ];
}

/** A ring of n points of radius r about (cz, cx) in the plane across y, where a profile's u is z and its v is x; point 0 is the top. */
const ring = (n: number, r: number, cx: number, cz: number): P2[] =>
  Array.from({ length: n }, (_, i): P2 => [cz + r * Math.cos((2 * Math.PI * i) / n), cx + r * Math.sin((2 * Math.PI * i) / n)]);

/** The starboard nacelle's axis and its barrel's radius. */
const NX = 6.4;
const NZ = 1.1;
const NR = 1.1;

/**
 * The starboard nacelle, lofted on its axis, and its port twin, which follows each edit: three loops round the forward
 * barrel and the ring between two of them pulled out into a collar; the intake end cut to three flat faces that meet at
 * a corner, their rims and the edges between them rounded; and the intake's mouth, a pocket in the end face.
 */
function nacelle(): Edit[] {
  // Aft to fore: the tail, a ribbed band of seven close sections alternately flush and proud, the long plain barrel
  // the pylon meets, the band the collar is cut from, and the intake.
  const stations: [number, number][] = [
    [-13, 0.6], [-12.2, 0.95], [-10.9, NR],
    [-10.5, NR], [-10.3, NR + 0.09], [-10.1, NR], [-9.9, NR + 0.09], [-9.7, NR], [-9.5, NR + 0.09], [-9.3, NR],
    [-5, NR], [-2.6, NR], [-1.4, 1],
  ];
  const linked = (...edits: Edit[]): Edit => api.withSymmetry([{ part: NACELLE, twin: NACELLE_TWIN }], edits);
  const top = (y: number): P3 => [NX, y, NZ + NR];
  return [
    api.addSectionLoft({ axis: 'y', sections: stations.map(([y, r]) => ({ profile: ring(20, r, NX, NZ), at: y })) }),
    api.setFaceAttributes(NACELLE, 'all', BLUE_GREY),
    api.symmetrizePart(NACELLE, { twin: 'new' }),
    linked(
      api.loopCut(NACELLE, { a: top(-5), b: top(-2.6) }, { count: 3 }),
      api.pushPull(NACELLE, { box: [[NX - 2, -4.4 - 0.001, NZ - 2], [NX + 2, -3.8 + 0.001, NZ + 2]] }, { distance: 0.12 }),
    ),
    linked(
      api.slicePart(NACELLE, { point: [NX, -1.4, NZ - 0.45], normal: [0, 1, -1] }),
      api.slicePart(NACELLE, { point: [NX - 0.5, -1.4, NZ], normal: [-1, 1.2, 0] }),
      api.bevelEdges(NACELLE, { sharperThanDeg: 30, within: [[NX - 1.3, -2.59, NZ - 1.3], [NX + 1.3, -1.3, NZ + 1.3]] }, { width: 0.07 }),
    ),
    linked(
      api.cutPart(
        NACELLE,
        { profile: ring(16, 0.42, 0, 0), frame: { origin: [NX + 0.18, -1.4, NZ + 0.2], u: [0, 0, 1], v: [1, 0, 0] }, depth: 0.9 },
        { mode: 'pocket', faceAttributes: DARK },
      ),
    ),
  ];
}

/**
 * The starboard pylon, lofted along a curved path from inside the body to inside the nacelle and tapering on the way,
 * and its port twin; a slot through it. Its sections are spaced so each fillet's trim line crosses between two of them.
 */
function pylon(): Edit[] {
  const linked = (...edits: Edit[]): Edit => api.withSymmetry([{ part: PYLON, twin: PYLON_TWIN }], edits);
  return [
    api.addSectionLoft({
      path: { through: [[1.775, -6.9, 0.45], [3.35, -7.05, 0.75], [4.95, -7.2, 1], [6.525, -7.3, 1.1]], points: 6 },
      profile: rr(2.4, 0.7, 0.25, 3),
      scale: { perPoint: [1, 0.9, 0.8, 0.75] },
    }),
    api.setFaceAttributes(PYLON, 'all', HULL_GREY),
    api.symmetrizePart(PYLON, { twin: 'new' }),
    linked(
      api.cutPart(
        PYLON,
        { profile: rr(0.9, 0.34, 0.1, 2), frame: { origin: [4.07, -7.15, 1.6], u: [0, 1, 0], v: [-1, 0, 0] }, depth: 1.4 },
        { mode: 'hole', faceAttributes: DARK },
      ),
    ),
  ];
}

/**
 * The vanes round the starboard nacelle's tail: one thin vane lofted up from inside the tail, twisted along its
 * height, and copied six times round the nacelle's axis into the one part; then its port twin.
 */
function vanes(): Edit[] {
  const [y0, y1, half] = [-12.9, -11.75, 0.05];
  const section: P2[] = [[NX - half, y0], [NX + half, y0], [NX + half, y1], [NX - half, y1]];
  return [
    api.addSectionLoft({ axis: 'z', sections: [0.45, 0.7, 0.95, 1.2, 1.45].map((h) => ({ profile: section, at: NZ + h })) }),
    api.setFaceAttributes(VANES, 'all', PALE),
    api.deformPart(VANES, { twist: { angleDeg: 14 } }, { axis: 'z', through: [NX, (y0 + y1) / 2, 0], from: NZ + 0.7, to: NZ + 1.45 }),
    api.arrayPart(VANES, { radial: { count: 6, axis: 'y', through: [NX, 0, NZ] } }, { into: 'same' }),
    api.symmetrizePart(VANES, { twin: 'new' }),
  ];
}

/** A conduit swept through two bends along the starboard side of the back. */
function conduit(): Edit[] {
  return [
    api.addSectionLoft({
      path: [[1.45, -9.6, 2.04], [1.45, -6.6, 2.16], [2, -5.5, 2.16], [2, -0.9, 2.1]],
      profile: rr(0.36, 0.3, 0.1, 2),
    }),
    api.setFaceAttributes(CONDUIT, 'all', ORANGE),
  ];
}

/** A row of five ribs across the back, one rib copied along y, each a part of its own. */
function ribs(): Edit[] {
  return [
    api.addPartOfType('Hull', { faces: { shapes: [{ shape: 'box', args: [[-0.45, -5.9, 2], [0.45, -5.76, 2.24]] }] } }),
    api.setFaceAttributes(RIB, 'all', ORANGE),
    api.arrayPart(RIB, { line: { count: 5, step: [0, 0.45, 0] } }, { into: 'parts' }),
  ];
}

/** The dorsal fin: a foil lofted straight up from inside the back, tapered toward its tip and bent back 20 degrees. */
function fin(): Edit[] {
  const [y0, y1, zRoot, zTip] = [-9.6, -7, 1.9, 4.3];
  const foil = { spline: { control: [[0, y0], [0.16, (y0 + y1) / 2], [0, y1], [-0.16, (y0 + y1) / 2]] as P2[], points: 16 } };
  const through: P3 = [0, (y0 + y1) / 2, 0];
  return [
    api.addSectionLoft({ axis: 'z', sections: [0, 1, 2, 3, 4, 5, 6].map((k) => ({ profile: foil, at: zRoot + (k * (zTip - zRoot)) / 6 })) }),
    api.setFaceAttributes(FIN, 'all', HULL_GREY),
    api.deformPart(FIN, { taper: { scale: 0.6 } }, { axis: 'z', through, from: zRoot + 0.3, to: zTip }),
    api.deformPart(FIN, { bend: { angleDeg: 20, toward: [0, -1, 0] } }, { axis: 'z', through, from: zRoot + 0.3, to: zTip }),
  ];
}

/** The scoop under the bow: an open surface lofted with no caps, its mouth forward, given its wall by shell. */
function scoop(): Edit[] {
  // In the plane across y, a profile's u is z and its v is x.
  const section = (high: number, wide: number, radius: number, z: number): P2[] =>
    (api.roundedRectProfile(high, wide, radius, 4) as P2[]).map(([u, v]): P2 => [u + z, v]);
  return [
    api.addSectionLoft({
      axis: 'y',
      caps: 'none',
      sections: [
        { profile: section(0.6, 1.2, 0.25, -1.76), at: 4.2 },
        { profile: section(0.66, 1.4, 0.27, -1.72), at: 5.3 },
        { profile: section(0.74, 1.65, 0.29, -1.66), at: 6.4 },
        { profile: section(0.8, 1.8, 0.3, -1.6), at: 7.4 },
      ],
    }),
    api.setFaceAttributes(SCOOP, 'all', BLUE_GREY),
    api.shellPart(SCOOP, { thickness: 0.06 }),
  ];
}

/**
 * The fillets, last: the port twins go, the starboard nacelle is filleted to its pylon and that pylon to the body, and
 * the body's symmetry makes the port nacelle, pylon and fillets from them.
 */
function fillets(): Edit[] {
  return [
    api.deletePart(NACELLE_TWIN),
    api.deletePart(PYLON_TWIN),
    onBody(api.filletParts(PYLON, NACELLE, { radius: 0.2 }), api.filletParts(BODY, PYLON, { radius: 0.18 })),
  ];
}

/** The showcase as one list of edits, made on a new spacecraft. */
export function showcaseRecipe(): Edit[] {
  return [
    ...body(),
    ...sensorPod(),
    ...ventralPod(),
    ...hatch(),
    ...plates(),
    ...nacelle(),
    ...pylon(),
    ...vanes(),
    ...conduit(),
    ...ribs(),
    ...fin(),
    ...scoop(),
    ...fillets(),
  ];
}
