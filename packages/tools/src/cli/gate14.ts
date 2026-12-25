// SPDX-License-Identifier: MIT
// Gate14: a detailed, textured small shuttle in the Starfleet style, built through the curated api alone. An original
// design (registry "DS-14", made up), not any canon craft. Units are feet; x is starboard, y forward, z up.
import * as api from '@drydock-soh/core/api';

/** The largest side an image of a design is written with. */
const IMAGE_WRITE_LIMIT_PX = 2048;
const { DOOR_PLAY_SIZES } = api;

type V3 = api.Vec3;
type Box = readonly [V3, V3];
type Gen = { png: Uint8Array; size: [number, number]; tileFt?: number };
/** A palette-planner request being gathered: a texture and the parts (or faces) that wear it. */
interface Wear { name: string; image: Uint8Array; tiles: boolean; depth?: 32; faces: { part: number; faces?: number[]; include?: 'all' }[] }

/** What planPalette said of Gate14: the slots, and the palette's shares of the game's memory and compressed limits. */
export interface Gate14Palette {
  usedSlots: number;
  memoryShare: number;
  compressedShare: number;
  slots: readonly api.PlannedSlot[];
  notes: readonly string[];
}

/**
 * How detailed a Gate14 build is. BASE_DETAIL is Gate14 itself; Gate14-Max (gate14-max.ts) raises each knob in steps
 * to find where the limits are.
 */
export interface Gate14Detail {
  /** Segments in each rounded corner of the hull's cross-section. */
  cornerSegments: number;
  /** Sides of each nacelle and bussard ring. */
  ringSides: number;
  /** Extra hull stations between each pair of differing stations (the flat body span is left alone, for the door). */
  hullSubdiv: number;
  /** Greeble density: 1 is Gate14's own; each step more adds 24 grating plates under the hull. */
  greebles: number;
  /** Texture and screen sizes, times Gate14's own, capped at IMAGE_WRITE_LIMIT_PX (2048). */
  textureScale: number;
  /** Every planned texture asked for at depth 32 (RGBA), not the planner's 'auto'. */
  depth32: boolean;
}
export const BASE_DETAIL: Readonly<Gate14Detail> = Object.freeze({ cornerSegments: 3, ringSides: 10, hullSubdiv: 0, greebles: 1, textureScale: 1, depth32: false });

/** Times taken inside a build (ms): the hull's autoUV and planPalette, each the best of `runs`. */
export interface Gate14Timings { hullAutoUvMs: number; planPaletteMs: number }

const bestOf = <T>(runs: number, f: () => T): { value: T; ms: number } => {
  let ms = Infinity;
  let value!: T;
  for (let i = 0; i < runs; i++) {
    const t = performance.now();
    value = f();
    ms = Math.min(ms, performance.now() - t);
  }
  return { value, ms };
};

const colour = (r: number, g: number, b: number): api.Colour => ({ spec: 1, a: 0xffff, r: r * 257, g: g * 257, b: b * 257, pad: 0 });
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

/**
 * A hull cross-section as loft takes it along y (corners [z, x]): a rectangle `w` either side of the centre line from
 * `zb` up to `zt`, its bottom corners rounded at radius `rb` and its top corners at `rt`. Sixteen corners, starting at
 * the bottom of the starboard bilge and running up the starboard side, so the sides between are flat and upright.
 */
function section(w: number, zb: number, zt: number, rb: number, rt: number, segs: number): [number, number][] {
  const pts: [number, number][] = [];
  const corner = (cx: number, cz: number, r: number, a0: number): void => {
    for (let i = 0; i <= segs; i++) {
      const a = a0 + (i / segs) * (Math.PI / 2);
      pts.push([cz + r * Math.sin(a), cx + r * Math.cos(a)]);
    }
  };
  corner(w - rb, zb + rb, rb, -Math.PI / 2);
  corner(w - rt, zt - rt, rt, 0);
  corner(-w + rt, zt - rt, rt, Math.PI / 2);
  corner(-w + rb, zb + rb, rb, Math.PI);
  return pts;
}

/** A ring of `n` corners [z, x] round (cx, cz), a flat facing straight out to each side. */
function ring(cx: number, cz: number, r: number, n = 10): [number, number][] {
  return Array.from({ length: n }, (_, i) => {
    const a = ((i + 0.5) / n) * 2 * Math.PI;
    return [cz + r * Math.sin(a), cx + r * Math.cos(a)] as [number, number];
  });
}

/** The hull's stations along y: [y, half-width, bottom, top, bottom radius, top radius]. */
const BODY: readonly (readonly [number, number, number, number, number, number])[] = [
  [-6, 5.8, -0.5, 10.0, 1.0, 2.4], // the aft cap, a little narrower
  [-1.5, 7, -1.2, 11.2, 1.2, 2.6], // the body, constant to y 18.5 so its sides are flat for the hull door
  [18.5, 7, -1.2, 11.2, 1.2, 2.6],
  [22, 6.7, -1.2, 11.0, 1.2, 2.6], // the brow, where the windscreen's rake begins
  [29, 5.6, -1.0, 8.3, 1.1, 2.2],
  [33, 4.0, -0.3, 5.2, 0.9, 1.6],
  [35.5, 2.4, 0.6, 3.4, 0.6, 1.1], // the blunt nose
];
/** The windscreen runs between these two stations on the rake, each a hull section of its own so the glass has an edge. */
const GLASS_Y: readonly [number, number] = [22.6, 28.4];

function hullSections(x: Gate14Detail): { profile: [number, number][]; at: number }[] {
  const rows = BODY.map((r) => [...r]);
  const [a, b] = [BODY[3]!, BODY[4]!];
  for (const y of GLASS_Y) {
    const t = (y - a[0]) / (b[0] - a[0]);
    rows.push(a.map((v, i) => lerp(v, b[i]!, t)));
  }
  rows.sort((p, q) => p[0]! - q[0]!);
  const all: number[][] = [];
  rows.forEach((r, i) => {
    const prev = rows[i - 1];
    // Extra stations only where the section changes: the flat body span stays one strip of faces.
    if (prev && prev.slice(1).some((v, k) => v !== r[k + 1])) {
      for (let j = 1; j <= x.hullSubdiv; j++) all.push(prev.map((v, k) => lerp(v, r[k]!, j / (x.hullSubdiv + 1))));
    }
    all.push(r);
  });
  return all.map((r) => ({ at: r[0]!, profile: section(r[1]!, r[2]!, r[3]!, r[4]!, r[5]!, x.cornerSegments) }));
}

const centroid = (f: api.Face): V3 => {
  let n = 0;
  const c = [0, 0, 0];
  for (const t of f.tris) for (const v of t) { n++; for (let i = 0; i < 3; i++) c[i]! += v.pos[i]!; }
  return [c[0]! / n, c[1]! / n, c[2]! / n];
};
const normal = (f: api.Face): V3 => {
  const [a, b, c] = f.tris[0]!.map((v) => v.pos) as [V3, V3, V3];
  const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]], v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
  const n = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!];
  const l = Math.hypot(n[0]!, n[1]!, n[2]!) || 1;
  return [n[0]! / l, n[1]! / l, n[2]! / l];
};

/**
 * Gate14 and its palette plan. The hull is one lofted part with rounded corners, a raked nose and a narrower aft, with
 * two nacelle pods on short swept pylons low on its sides. Inside, as a movie set, are a Cabin (y 0 to 18, 10 ft high)
 * and a Cockpit under the brow (y 18 to 28, its ceiling sloping from 10.2 ft to 7.6 ft: low headroom there is a note).
 */
export function buildGate14(
  detail: Readonly<Gate14Detail> = BASE_DETAIL, opts: { name?: string; runs?: number } = {},
): { design: api.Design; palette: Gate14Palette; timings: Gate14Timings } {
  const X = detail, runs = opts.runs ?? 1;
  let d = api.newDesign('spacecraft', opts.name ?? 'Gate14 Shuttle');
  const T = api.PART_TYPES;
  /** Applies an edit; the ids of the parts it added. */
  const step = (e: api.Edit): number[] => {
    const r = api.applyEdit(d, e);
    d = r.design;
    return [...((r.change as { added?: readonly number[] }).added ?? [])];
  };
  const wears = new Map<string, Wear>();
  const wear = (name: string, g: Gen, tiles: boolean, part: number, faces?: number[], depth?: 32): void => {
    let w = wears.get(name);
    const dp = X.depth32 ? 32 : depth;
    if (!w) wears.set(name, (w = { name, image: g.png, tiles, ...(dp ? { depth: dp } : {}), faces: [] }));
    w.faces.push(faces ? { part, faces } : { part, include: 'all' });
  };

  // ---------------------------------------------------------------- textures (generated; none from the game's library)
  /** Px scaled by textureScale, capped at IMAGE_WRITE_LIMIT_PX (2048). */
  const scale = (n: number): number => Math.min(IMAGE_WRITE_LIMIT_PX, Math.round(n * X.textureScale));
  /** A generated texture; past textureScale 1, generated again at its scaled size. */
  const gen = (kind: Parameters<typeof api.generateTexture>[0], o: Record<string, unknown>): ReturnType<typeof api.generateTexture> => {
    const g = api.generateTexture(kind, o);
    return X.textureScale === 1 ? g : (api.generateTexture(kind, { ...o, sizePx: scale(Math.max(g.size[0], g.size[1])) }));
  };
  const tex = {
    aztec: gen('aztecPlating', { cellFt: 1.5, cells: 16, sizePx: 512, seed: 14 }),
    pods: gen('smoothHullPlating', { panels: 4, panelFt: 2, tone: [176, 180, 188], seed: 3 }),
    windows: gen('windowRow', { seed: 14 }),
    grille: gen('nacelleGrille', {}),
    impulse: gen('nacelleGrille', { glow: [255, 120, 48] }),
    bussard: gen('bussardGlow', { diameterFt: 2.2 }),
    vent: gen('grating', { seed: 5, tone: [86, 90, 98] }),
    hazard: gen('stripes', { colours: [[236, 190, 30], [28, 28, 30]], tileFt: 1.5, sizePx: 64 }),
    hatch: gen('escapePodHatch', { number: '14', widthFt: 3 }),
    walls: gen('wallPanels', { wallFt: 10, seed: 14 }),
    deck: gen('deckPlating', { seed: 14 }),
    ceiling: gen('smoothHullPlating', { panels: 4, panelFt: 2, tone: [236, 238, 242], seed: 9 }),
    registry: gen('registry', { text: 'DS-14', font: 'lcars', sizeFt: 1.4, sizePx: 64 }),
    pennant: gen('stripes', { colours: [[150, 26, 34], [196, 40, 46], [150, 26, 34]], widths: [1, 4, 1], direction: 'horizontal', sizePx: 32 }),
    label: gen('deckLabel', { text: 'HATCH 01', font: 'lcars' }),
  };

  // ---------------------------------------------------------------- the hull
  const hull = step(api.addPartOfType('Hull', { faces: api.loft(hullSections(X), 'y') }, {}, { group: 'Body' }))[0]!;
  // The windscreen: the faces of the rake's top and upper corners, lifted 0.05 ft off the hull as dark glass.
  const glassFaces = api.facesOf(d, hull).filter((f) => {
    const c = centroid(f);
    return c[1] > GLASS_Y[0] && c[1] < GLASS_Y[1] && c[2] > 6.2 && Math.abs(normal(f)[2]) > 0.3;
  });
  const glassVerts: V3[] = [];
  const glassPolys: number[][] = [];
  for (const f of glassFaces) {
    let n = normal(f);
    if (n[2] < 0) n = [-n[0], -n[1], -n[2]];
    for (const t of f.tris) {
      const ids = t.map((v) => glassVerts.push([v.pos[0] + n[0] * 0.05, v.pos[1] + n[1] * 0.05, v.pos[2] + n[2] * 0.05]) - 1);
      // Counter-clockwise seen from outside: outside is the way the lifted normal points.
      const [p, q, r] = ids.map((i) => glassVerts[i]!) as [V3, V3, V3];
      const w = [(q[1] - p[1]) * (r[2] - p[2]) - (q[2] - p[2]) * (r[1] - p[1]), (q[2] - p[2]) * (r[0] - p[0]) - (q[0] - p[0]) * (r[2] - p[2]), (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])];
      glassPolys.push(w[0]! * n[0] + w[1]! * n[1] + w[2]! * n[2] > 0 ? ids : [ids[0]!, ids[2]!, ids[1]!]);
    }
  }
  const glass = step(api.addPartOfType('Mesh', { faces: api.mesh(glassVerts, glassPolys) }, {}, { group: 'Windscreen' }))[0]!;
  step(api.applyLook([{ part: glass, include: 'all' }], 'flat colour'));
  step(api.setFaceAttributes(glass, 'all', { paint: colour(22, 30, 46), shine: 1, reflectivity: 0.4 }));

  // ---------------------------------------------------------------- the movie set, inside the hull
  step(api.addRoom({ box: [[-6, 0, 0], [6, 18, 10]] }, { name: 'Cabin' }));
  step(api.addRoom({ footprint: [[-5, 18], [5, 18], [5, 28], [-5, 28]], floor: 0, ceiling: { z: 14.88, slopeX: 0, slopeY: -0.26 } }, { name: 'Cockpit' }));
  const room = (g: string): number => d.parts.find((p) => p.type === T.Room && p.header.group === g)!.id;
  const DOOR_Y = 14.5;
  step(api.addDoorBetween(room('Cabin'), room('Cockpit'), { center: [0, 18, 4] }, { texIndex: 1 }));
  step(api.addDoorBetween(room('Cabin'), hull, { center: [-6, DOOR_Y, 4] }, { hull: true, texIndex: 1 }));

  // ---------------------------------------------------------------- landing gear: a strut and a pad each, saved Extended
  for (const [x, y] of [[-4, 2], [4, 2], [0, 26]] as const) {
    step(api.addLandingGear([...api.box([x - 0.35, y - 0.35, -3.1], [x + 0.35, y + 0.35, -1]), ...api.box([x - 1.1, y - 1.1, -3.4], [x + 1.1, y + 1.1, -3.1])]));
  }
  for (const g of d.parts.filter((p) => p.type === T.LandingGear)) step(api.setPartState(g.id, api.GEAR_STATES.Extended));

  // ---------------------------------------------------------------- helpers for plates and blocks
  /** A Mesh block. */
  const block = (b: Box, group?: string): number => step(api.addPartOfType('Mesh', { faces: api.box(b[0], b[1]) }, {}, group ? { group } : {}))[0]!;
  /** Lays every face of a part out flat: each corner's UV from its position. */
  const planar = (id: number, uv: (p: V3) => [number, number]): void => {
    api.facesOf(d, id).forEach((f, i) => step(api.setUVs({ part: id, face: i }, f.tris.flatMap((t) => t.map((v) => uv(v.pos))))));
  };
  /** A block painted one flat colour. */
  const painted = (b: Box, rgb: readonly [number, number, number], group?: string): number => {
    const id = block(b, group);
    step(api.applyLook([{ part: id, include: 'all' }], 'flat colour'));
    step(api.setFaceAttributes(id, 'all', { paint: colour(rgb[0], rgb[1], rgb[2]) }));
    return id;
  };
  /** A block wearing a tiling texture at its own scale. */
  const tiled = (b: Box, name: string, g: Gen, group?: string): number => {
    const id = block(b, group);
    step(api.autoUV([{ part: id }], { tileFt: g.tileFt! }));
    wear(name, g, true, id);
    return id;
  };
  const lit = (id: number): void => void step(api.setFaceAttributes(id, 'all', { selfIllumination: 1 }));

  // ---------------------------------------------------------------- nacelles, pylons and their lights
  const NAC = { x: 9.3, z: 0.9, r: 1.3 };
  const pods: number[] = [];
  for (const s of [1, -1]) {
    const cx = s * NAC.x;
    pods.push(step(api.addPartOfType('Hull', {
      faces: api.loft([
        { profile: ring(cx, NAC.z, 0.7, X.ringSides), at: -8 }, { profile: ring(cx, NAC.z, NAC.r, X.ringSides), at: -6 },
        { profile: ring(cx, NAC.z, NAC.r, X.ringSides), at: 6.6 }, { profile: ring(cx, NAC.z, 1.1, X.ringSides), at: 7.5 },
      ], 'y'),
    }, {}, { group: 'Nacelles' }))[0]!);
    // The pylon: a short swept slab from the hull's side into the pod.
    const [x0, x1] = s > 0 ? [6.6, 8.5] : [-8.5, -6.6];
    const inner = s > 0 ? x0 : x1, outer = s > 0 ? x1 : x0;
    pods.push(step(api.addPartOfType('Hull', { faces: api.extrude([[inner, 6.2], [outer, 4.6], [outer, 0.4], [inner, 1.2]], 0.5, 1.3, 'z') }, {}, { group: 'Nacelles' }))[0]!);
    // The bussard cap: a shallow dome on the pod's nose, lit.
    const cap = step(api.addPartOfType('Mesh', {
      faces: api.loft([{ profile: ring(cx, NAC.z, 1.05, X.ringSides), at: 7.5 }, { profile: ring(cx, NAC.z, 0.8, X.ringSides), at: 8.05 }, { profile: ring(cx, NAC.z, 0.35, X.ringSides), at: 8.3 }], 'y'),
    }, {}, { group: 'Nacelles' }))[0]!;
    planar(cap, (p) => [(p[0] - cx) / 2.2 + 0.5, (p[2] - NAC.z) / 2.2 + 0.5]);
    step(api.applyLook([{ part: cap, include: 'all' }], 'light strip'));
    wear('bussard glow', tex.bussard, false, cap, undefined, 32);
    // The grille: a glowing strip along the pod's outboard flat.
    const gx = cx + s * (NAC.r * Math.cos(Math.PI / 10) + 0.03);
    const strip = block([[Math.min(gx, gx - s * 0.06), -5.4, NAC.z - 0.34], [Math.max(gx, gx - s * 0.06), 6, NAC.z + 0.34]], 'Nacelles');
    planar(strip, (p) => [(p[1] + 5.4) / tex.grille.tileFt, (p[2] - NAC.z + 0.34) / 0.68]);
    step(api.applyLook([{ part: strip, include: 'all' }], 'light strip'));
    wear('nacelle grille', tex.grille, true, strip);
  }
  for (const id of pods) {
    step(api.autoUV([{ part: id }], { tileFt: tex.pods.tileFt, stagger: 3 }));
    wear('pod plating', tex.pods, true, id);
  }
  // The impulse glow across the aft cap, framed above and below.
  const impulse = block([[-2.8, -6.06, 6.3], [2.8, -5.98, 7.3]], 'Engines');
  planar(impulse, (p) => [(p[0] + 2.8) / tex.impulse.tileFt, (p[2] - 6.3) / 1]);
  lit(impulse); // self-lit only: the capacitor effect's blue frames would turn its orange purple
  wear('impulse glow', tex.impulse, true, impulse);
  for (const z of [5.95, 7.3]) tiled([[-3.1, -6.3, z], [3.1, -5.98, z + 0.35]], 'pod plating', tex.pods, 'Engines');
  for (const x of [-3.1 - 0.35, 3.1]) tiled([[x, -6.3, 5.95], [x + 0.35, -5.98, 7.65]], 'pod plating', tex.pods, 'Engines');

  // ---------------------------------------------------------------- windows, greebles and the hatch surround
  for (const s of [1, -1]) {
    const x = s * 7;
    const w = block([[Math.min(x, x + s * 0.05), 3, 5.3], [Math.max(x, x + s * 0.05), 12, 6.7]], 'Windows');
    planar(w, (p) => [(p[1] - 3) / tex.windows.tileFt, (p[2] - 5.3) / 1.4]);
    lit(w);
    wear('window row', tex.windows, true, w);
    // RCS ports: two dark quads of thrusters high on each side, fore and aft.
    for (const y of [-0.6, 16.6]) {
      painted([[Math.min(x, x + s * 0.12), y, 7.6], [Math.max(x, x + s * 0.12), y + 1.2, 8.4]], [70, 74, 82], 'Greebles');
      for (const dz of [0.15, 0.5]) painted([[Math.min(x + s * 0.12, x + s * 0.16), y + 0.15, 7.6 + dz], [Math.max(x + s * 0.12, x + s * 0.16), y + 1.05, 7.6 + dz + 0.2]], [24, 24, 28], 'Greebles');
    }
    // Roof vents either side of the spine.
    tiled([[s > 0 ? 1.6 : -3.2, 1.5, 11.2], [s > 0 ? 3.2 : -1.6, 5, 11.4]], 'vent grating', tex.vent, 'Greebles');
    // Panel insets on the lower flank, aft of the pylon.
    tiled([[Math.min(x, x + s * 0.06), -1.2, 2.6], [Math.max(x, x + s * 0.06), 1.4, 4.4]], 'pod plating', tex.pods, 'Greebles');
  }
  // The roof: a spine fairing, a dorsal hatch and a sensor blister.
  tiled([[-0.7, -1, 11.2], [0.7, 8, 11.45]], 'pod plating', tex.pods, 'Greebles');
  const roofHatch = block([[-1.5, 9.5, 11.2], [1.5, 12.5, 11.28]], 'Greebles');
  planar(roofHatch, (p) => [(p[0] + 1.5) / 3, (p[1] - 9.5) / 3]);
  wear('roof hatch', tex.hatch, false, roofHatch, undefined, 32);
  tiled([[-0.9, 14, 11.2], [0.9, 17.5, 11.6]], 'vent grating', tex.vent, 'Greebles');
  // The hull door's surround: a hazard-striped header and a grating step, outside the port side, sized to the hatch
  // addDoorBetween makes a hull door by default (40 by 80 in).
  const DW = DOOR_PLAY_SIZES.hatch.widthFt, DH = DOOR_PLAY_SIZES.hatch.heightFt;
  tiled([[-7.1, DOOR_Y - DW / 2 - 0.4, DH + 0.15], [-7, DOOR_Y + DW / 2 + 0.4, DH + 0.6]], 'hazard stripes', tex.hazard, 'Greebles');
  tiled([[-7.7, DOOR_Y - DW / 2, -0.35], [-7, DOOR_Y + DW / 2, -0.1]], 'vent grating', tex.vent, 'Greebles');

  // Gate14-Max's extra greebles: grating plates in rows under the flat bottom, clear of the gear (from y 4 on).
  for (let r = 0; r < (X.greebles - 1) * 24; r++) {
    const c = r % 14, row = Math.floor(r / 14);
    const x0 = -5.2 + 0.75 * c, y0 = 4 + 0.9 * row;
    tiled([[x0, y0, -1.26], [x0 + 0.5, y0 + 0.6, -1.2]], 'vent grating', tex.vent, 'Greebles');
  }

  // ---------------------------------------------------------------- the Cabin's set dressing, in its group
  const lockerFront: Gen = tex.vent;
  for (const [x0, x1] of [[-5.6, -2.6], [2.6, 5.6]] as const) tiled([[x0, 0.05, 0], [x1, 1.3, 7.4]], 'vent grating', lockerFront, 'Cabin');
  for (const s of [1, -1]) {
    const far = s * 5.95, near = s * 4.9;
    const bunkYs = s > 0 ? [3.2, 7.6, 12] : [3.2, 7.6];
    // Overhead lockers along the wall, then a bunk shelf with its mattress over each berth, and a handrail.
    tiled([[Math.min(far, near), 1.4, 7.6], [Math.max(far, near), s > 0 ? 17 : 12, 8.9]], 'pod plating', tex.pods, 'Cabin');
    for (const y of bunkYs) {
      painted([[Math.min(far, s * 3.4), y - 1.9, 3.9], [Math.max(far, s * 3.4), y + 1.9, 4.15]], [120, 126, 136], 'Cabin');
      painted([[Math.min(s * 5.8, s * 3.6), y - 1.75, 4.15], [Math.max(s * 5.8, s * 3.6), y + 1.75, 4.5]], [150, 60, 52], 'Cabin');
    }
    painted([[Math.min(far, s * 5.8), 1.4, 6.9], [Math.max(far, s * 5.8), s > 0 ? 17.6 : 12.2, 7.1]], [200, 150, 60], 'Cabin');
  }
  // A self-lit strip down the Cabin's ceiling.
  const cabinStrip = painted([[-0.45, 1, 9.9], [0.45, 17, 9.99]], [255, 250, 235], 'Cabin');
  step(api.applyLook([{ part: cabinStrip, include: 'all' }], 'light strip'));

  // ---------------------------------------------------------------- the Cockpit: desks, seats, screens and stations
  const TILT = (17 * Math.PI) / 180;
  const desk = (b: Box): number => tiled(b, 'pod plating', tex.pods, 'Cockpit');
  /** A seat and its back: the back on the aft side (the desk is forward) or the port side (the desk is to starboard). */
  const seat = (x: number, y: number, back: 'aft' | 'port'): void => {
    painted([[x - 0.8, y - 0.7, 0], [x + 0.8, y + 0.7, 1.6]], [58, 62, 74], 'Cockpit');
    painted(back === 'aft' ? [[x - 0.8, y - 0.9, 1.6], [x + 0.8, y - 0.65, 3.7]] : [[x - 0.9, y - 0.7, 1.6], [x - 0.65, y + 0.7, 3.7]], [58, 62, 74], 'Cockpit');
  };
  const screens: { id: number; name: string; w: number; h: number }[] = [];
  /** A desk-top panel: a thin plate lying on a desk, read from the seat behind it (looking forward, or to starboard). */
  const panel = (name: string, b: Box, facing: 'y' | 'x'): void => {
    const id = block(b, 'Cockpit');
    const [w, h] = facing === 'y' ? [b[1][0] - b[0][0], b[1][1] - b[0][1]] : [b[1][1] - b[0][1], b[1][0] - b[0][0]];
    planar(id, (p) => (facing === 'y' ? [(p[0] - b[0][0]) / w, (p[1] - b[0][1]) / h] : [(b[1][1] - p[1]) / w, (p[0] - b[0][0]) / h]));
    lit(id);
    screens.push({ id, name, w, h });
  };
  desk([[-3.5, 25.2, 0], [-0.5, 27, 2.7]]);
  desk([[0.5, 25.2, 0], [3.5, 27, 2.7]]);
  desk([[3.3, 19.6, 0], [4.95, 23, 2.7]]);
  panel('helm', [[-3.2, 25.3, 2.7], [-0.8, 26.5, 2.74]], 'y');
  panel('ops', [[0.8, 25.3, 2.7], [3.2, 26.5, 2.74]], 'y');
  panel('engineering', [[3.4, 20.1, 2.7], [4.6, 22.5, 2.74]], 'x');
  seat(-2, 23.6, 'aft');
  seat(2, 23.6, 'aft');
  seat(1.9, 21.3, 'port');
  // The stations: the game's own live screens, standing on the desks and leaned back 17 degrees.
  const station = (type: string, at: V3, look: V3): void => {
    const facing: V3 = [look[0] * Math.cos(TILT), look[1] * Math.cos(TILT), Math.sin(TILT)];
    const up: V3 = [-look[0] * Math.sin(TILT), -look[1] * Math.sin(TILT), Math.cos(TILT)];
    step(api.addPartOfType(type, { at, facing, size: [2.2, 1.4], up }, {}, { group: 'Cockpit' }));
  };
  station('StationHelm', [-2, 26.75, 3.45], [0, -1, 0]);
  station('StationNavigator', [2, 26.75, 3.45], [0, -1, 0]);
  station('StationEngineer', [4.75, 21.3, 3.45], [-1, 0, 0]);
  // The master display on the forward bulkhead, and light strips along the Cockpit's side walls.
  const master = block([[-2.4, 27.9, 4.5], [2.4, 27.97, 6.9]], 'Cockpit');
  planar(master, (p) => [(p[0] + 2.4) / 4.8, (p[2] - 4.5) / 2.4]);
  lit(master);
  for (const s of [1, -1]) {
    const id = painted([[Math.min(s * 4.9, s * 4.98), 18.6, 6.3], [Math.max(s * 4.9, s * 4.98), 27.4, 6.55]], [255, 250, 235], 'Cockpit');
    step(api.applyLook([{ part: id, include: 'all' }], 'light strip'));
  }
  // The door panel beside the inner door, on the Cabin's side.
  const doorPanel = block([[2.7, 17.9, 4.1], [3.6, 17.97, 5.6]], 'Cabin');
  planar(doorPanel, (p) => [(p[0] - 2.7) / 0.9, (p[2] - 4.1) / 1.5]);
  lit(doorPanel);

  // ---------------------------------------------------------------- berths, allocations and the walk paths
  step(api.addPartOfType('BerthCapt', { at: [-4.2, 3.2, 0], facing: [1, 0, 0] }, {}, { group: 'Cabin' }));
  step(api.addPartOfType('BerthOfficer', { at: [4.2, 3.2, 0], facing: [-1, 0, 0] }, {}, { group: 'Cabin' }));
  for (const [x, y, f] of [[-4.2, 7.6, 1], [4.2, 7.6, -1], [4.2, 12, -1]] as const) step(api.addPartOfType('BerthCrew', { at: [x, y, 0], facing: [f, 0, 0] }, {}, { group: 'Cabin' }));
  step(api.setDesignProperties({
    description: 'DS-14, a small shuttle. Made by Drydock-SoH through its api',
    // No FTL drive, so a Spaceship: a Starship needs one (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578).
    structure: 'Spaceship',
    props: { maneuverDrive: 20, powerPlant: 10, capacitor: 5, fuel: 10, lifeSupport: 10 },
  }));
  step(api.generateWalkPaths());

  // ---------------------------------------------------------------- the hull's plating and the rooms' surfaces
  // Timed through applyEdit: autoUV only describes the edit, applying it lays the UVs out.
  const hullUv = bestOf(runs, () => api.applyEdit(d, api.autoUV([{ part: hull }], { tileFt: tex.aztec.tileFt, stagger: 14 })));
  d = hullUv.value.design;
  wear('aztec plating', tex.aztec, true, hull);
  for (const name of ['Cabin', 'Cockpit']) {
    const id = room(name);
    const walls: number[] = [], floor: number[] = [], ceiling: number[] = [];
    api.facesOf(d, id).forEach((f, i) => {
      const nz = Math.abs(normal(f)[2]);
      (nz < 0.5 ? walls : centroid(f)[2] < 1 ? floor : ceiling).push(i);
    });
    step(api.autoUV([{ part: id, faces: walls }], { tileFt: tex.walls.tileFt }));
    step(api.autoUV([{ part: id, faces: floor }], { tileFt: tex.deck.tileFt }));
    step(api.autoUV([{ part: id, faces: ceiling }], { tileFt: tex.ceiling.tileFt }));
    step(api.setFaceAttributes(id, ceiling, { selfIllumination: 1 }));
    wear('wall panels', tex.walls, true, id, walls);
    wear('deck plating', tex.deck, true, id, floor);
    wear('ceiling panels', tex.ceiling, true, id, ceiling);
  }

  // ---------------------------------------------------------------- the screens, in the LCARS style
  // Each antialiased screen has up to 256 colours of its own, so no two fit one indexed sheet's 256: the screens and
  // the markings share the RGBA sheet instead (4 bytes a pixel), which costs one slot, not one each.
  const px = (ft: number): number => scale(Math.round(ft * 160 / 16) * 16);
  const topView = api.render(d, { view: 'top', textures: 'flat', labels: false, size: 256 });
  const screenOf: Record<string, Gen> = {
    helm: api.renderScreen('split', 'lcars', { width: px(2.4), height: px(1.2), title: 'HELM', seed: 14 }),
    ops: api.renderScreen('readoutGrid', 'lcars', { width: px(2.4), height: px(1.2), title: 'OPS', seed: 15 }),
    engineering: api.renderScreen('sidebarMenu', 'lcars', { width: px(2.4), height: px(1.2), title: 'ENGINEERING', seed: 16 }),
  };
  for (const s of screens) wear(`${s.name} screen`, screenOf[s.name]!, false, s.id, undefined, 32);
  wear('master display', api.renderScreen('schematic', 'lcars', { width: scale(512), height: scale(256), title: 'DS-14', silhouette: topView, seed: 17 }), false, master, undefined, 32);
  wear('door panel', api.renderScreen('doorPanel', 'lcars', { width: scale(192), height: scale(320), title: 'COCKPIT', seed: 18 }), false, doorPanel, undefined, 32);

  // ---------------------------------------------------------------- the marking layer and the hatch label
  const MARK_SLOT = 14;
  const regH = (tex.registry.tileFt * tex.registry.size[1]) / tex.registry.size[0];
  const layer = api.markingLayer(d, [
    { image: tex.registry.png, at: [7, 7.5, 3.5], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [tex.registry.tileFt, regH] },
    { image: tex.pennant.png, at: [7, 10.3, 4.75], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [23.2, 0.4] },
    { image: tex.pennant.png, at: [6.2, 25.4, 4.75], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [7.2, 0.4], depthFt: 1.6 },
  ], { slot: MARK_SLOT, mirror: 'x', imagePx: scale(512) });
  const marks = layer.edits.flatMap((e) => step(e));
  for (const id of marks) wear('markings', { png: layer.png, size: [0, 0] }, false, id, undefined, 32);
  const side = api.facesOf(d, hull).findIndex((f) => normal(f)[0] * Math.sign(normal(f)[0]) > 0.999 && centroid(f)[0] < -6.9);
  const labelW = 2.4, labelH = (labelW * tex.label.size[1]) / tex.label.size[0];
  const label = step(api.decal(d, { part: hull, face: side }, { sheetSlot: MARK_SLOT, uv: [0, 0, 1, 1] }, { at: [-7, DOOR_Y, DH + 1.15], sizeFt: [labelW, labelH] }))[0]!;
  wear('hatch label', tex.label, false, label, undefined, 32);

  // ---------------------------------------------------------------- the palette, through the planner
  // A new design holds a library texture in all 15 slots; the planner may take those no other face uses.
  // So first every face that takes a planned texture moves to one slot; the slots left with no faces are free.
  for (const w of wears.values()) for (const f of w.faces) step(api.setFaceAttributes(f.part, f.faces ?? 'all', { texIndex: MARK_SLOT }));
  const replaceSlots = api.slotReport(d).filter((r) => r.faces === 0 || r.slot === MARK_SLOT).map((r) => r.slot);
  // Past textureScale 1 the sheets may grow to the planner's most, IMAGE_WRITE_LIMIT_PX (2048) a side.
  // 1024 px sheets, the planner's default when Gate14 was built (it is 2048 since Surface A Task 3), so its pins hold.
  const planOpts = X.textureScale === 1 ? { replaceSlots, maxSheetPx: 1024 } : { replaceSlots, maxSheetPx: IMAGE_WRITE_LIMIT_PX };
  const planned = bestOf(runs, () => api.planPalette(d, [...wears.values()], planOpts));
  const plan = planned.value;
  d = api.applyEdits(d, plan.edits).design;
  return {
    timings: { hullAutoUvMs: hullUv.ms, planPaletteMs: planned.ms },
    design: d,
    palette: { usedSlots: plan.usedSlots, memoryShare: plan.memoryShare, compressedShare: plan.compressedShare, slots: plan.slots, notes: plan.notes },
  };
}

let built: { design: api.Design; palette: Gate14Palette; timings: Gate14Timings } | undefined;
/** Gate14, built once (it is deterministic). */
export const gate14 = (): { design: api.Design; palette: Gate14Palette; timings: Gate14Timings } => (built ??= buildGate14());
