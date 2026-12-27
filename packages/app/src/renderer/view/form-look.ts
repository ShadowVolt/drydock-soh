// SPDX-License-Identifier: MIT
// The look Form (shared/display-state.ts `shading: 'form'`): one gray for everything, light from the upper left that goes with the eye, and a dark line where
// the surface bends (bendLines). display-modes.ts asks here for the parts' material and their lines; the tool preview and the loft's draw in it too
// while it is on, each with materials of its own, as each is clipped by planes of its own.
//
// The gray is lit by the corners' stored normals, as the game lights them, so a side that is shaded round looks round. The lines go by the triangles, and by the normals only for whether
// a short one shows.
//
// Prior art: matcap and clay shading, whose light goes with the eye, and Blender's cavity and outline options of its Solid shading.
import * as THREE from 'three';
import { channels, VIEW_ALPHA, VIEW_COLOURS } from '../theme';

/** A line starts where two faces turn away from each other by more than this. */
export const BEND_DEG = 32;
/** A line that has started goes on over bends of more than this. */
const GOES_ON_DEG = 20;
/** An edge goes on from another where it turns from its direction by less than this. */
const TURN_DEG = 45;
/** Light breaks at an edge where the two sides' corner normals differ by more than this. */
const LIGHT_BREAK_DEG = 3;
/** A line shorter than this, in feet, shows only where the light breaks on it. */
const SHORT_FT = 2;

const f = (n: number): string => n.toFixed(4);
/** The way to a light from what it falls on, in the eye's own directions: x right, y up, z toward the eye. */
const toward = (...way: [number, number, number]): string => {
  const l = Math.hypot(...way);
  return `vec3( ${way.map((v) => f(v / l)).join(', ')} )`;
};

const VERTEX = `
#include <common>
#include <clipping_planes_pars_vertex>
varying vec3 vFormWay;
varying vec3 vFormAt;
varying vec3 vFormToward;
varying float vFormUp;
void main() {
	#include <begin_vertex>
	#include <project_vertex>
	#include <clipping_planes_vertex>
	vFormWay = normalMatrix * normal;
	vFormAt = mvPosition.xyz;
	vFormToward = projectionMatrix[ 3 ][ 3 ] == 1.0 ? vec3( 0.0, 0.0, 1.0 ) : - mvPosition.xyz;
	vFormUp = ( modelMatrix * vec4( normal, 0.0 ) ).z;
}`;
/**
 * A key light from the upper left, a weaker one from the right, a little more on what looks up, and a soft shine. In stored values, as the page's colors
 * are. A corner without a normal takes its triangle's; the back of a face, which only X-Ray shows, is lit as a front would be.
 */
const FRAGMENT = `
#include <common>
#include <clipping_planes_pars_fragment>
uniform float opacity;
varying vec3 vFormWay;
varying vec3 vFormAt;
varying vec3 vFormToward;
varying float vFormUp;
const vec3 FORM_KEY = ${toward(-0.45, 0.62, 0.64)};
const vec3 FORM_FILL = ${toward(0.8, 0.1, 0.35)};
void main() {
	#include <clipping_planes_fragment>
	float formLong = length( vFormWay );
	vec3 n = formLong > 1e-6 ? vFormWay / formLong * ( gl_FrontFacing ? 1.0 : - 1.0 ) : normalize( cross( dFdx( vFormAt ), dFdy( vFormAt ) ) );
	float shine = pow( max( 0.0, dot( reflect( - FORM_KEY, n ), normalize( vFormToward ) ) ), 24.0 );
	float lit = 0.2 + 0.62 * max( 0.0, dot( n, FORM_KEY ) ) + 0.18 * max( 0.0, dot( n, FORM_FILL ) ) + 0.1 * ( clamp( vFormUp, - 1.0, 1.0 ) * 0.5 + 0.5 );
	gl_FragColor = sRGBTransferEOTF( vec4( min( vec3( ${channels(VIEW_COLOURS.formGray)} ) * lit + 0.09 * shine, 1.0 ), opacity ) );
	#include <colorspace_fragment>
}`;

/** The gray. A class, so that a copy (one texture alone) keeps what it does: three gives a shader of one's own no opacity by itself. */
class FormMaterial extends THREE.ShaderMaterial {
  constructor() {
    // A little behind its own place, so that the lines on it win.
    super({ vertexShader: VERTEX, fragmentShader: FRAGMENT, uniforms: { opacity: { value: 1 } }, clipping: true, toneMapped: false, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 });
  }

  override onBeforeRender(): void {
    this.uniforms.opacity!.value = this.opacity;
  }
}

/** The one material all parts have in this look, `through` for X-Ray's see-through one. Each who draws in it makes its own, and disposes it. */
export function formMaterial(through = false): THREE.Material {
  const m = new FormMaterial();
  if (!through) return m;
  m.side = THREE.DoubleSide;
  m.forceSinglePass = true; // as X-Ray's copies of the looks (display-modes.ts)
  m.transparent = true;
  m.opacity = VIEW_ALPHA.xray;
  m.depthWrite = false;
  return m;
}

/** What the lines are drawn with. */
export function bendMaterial(): THREE.LineBasicMaterial {
  return new THREE.LineBasicMaterial({ color: VIEW_COLOURS.formLine, transparent: true, opacity: VIEW_ALPHA.formLine, depthWrite: false });
}

/**
 * The lines of a part where it bends, for its drawn geometry (three corners a triangle, no index): pairs of its corners over its own position buffer, so
 * that they go along when its corners are dragged. A line starts at a bend over BEND_DEG and goes on, edge to edge in one direction, while the bend stays
 * over GOES_ON_DEG; one shorter than SHORT_FT whose light doesn't break is left out. An edge that only one triangle has is a line too, as the skin ends
 * there. `leaves`: the looks, by the groups' material index, that aren't drawn.
 *
 * The buffer stays the part's: who frees the lines and not the part gives them a copy of it first, or takes the attribute out.
 */
export function bendLines(g: THREE.BufferGeometry, leaves: (look: number) => boolean = () => false): THREE.BufferGeometry {
  const at = g.getAttribute('position') as THREE.BufferAttribute;
  const light = g.getAttribute('normal') as THREE.BufferAttribute | undefined;
  const runs = g.groups.length ? g.groups.filter((x) => !leaves(x.materialIndex ?? 0)) : [{ start: 0, count: at.count }];
  return new THREE.BufferGeometry().setAttribute('position', at).setIndex(new THREE.BufferAttribute(bendIndex(at.array, light?.array, runs), 1));
}

/** Corners nearer than about this are one, in parts of a foot: 0.3 mm. */
const GRID = 1024;
/** A triangle lower than this, in feet, has no surface to speak of: its way is what rounding left of it. */
const SLIVER_FT = 2e-4;

/** The corners of `at` that are in one place, by the first of them, for the corners in `runs`; the others have no meaning. */
function welded(at: ArrayLike<number>, runs: readonly { readonly start: number; readonly count: number }[]): Int32Array {
  const first = new Int32Array(at.length / 3);
  let size = 16;
  while (size < 2 * first.length) size *= 2;
  const table = new Int32Array(size).fill(-1);
  const cell = Int32Array.from(at, (v) => Math.round(v * GRID));
  for (const r of runs) {
    for (let v = r.start; v < r.start + r.count; v++) {
      const x = cell[3 * v]!, y = cell[3 * v + 1]!, z = cell[3 * v + 2]!;
      let h = Math.imul(x, 73856093) ^ Math.imul(y, 19349663) ^ Math.imul(z, 83492791);
      h = (h ^ (h >>> 15)) & (size - 1);
      for (;;) {
        const w = table[h]!;
        if (w < 0) table[h] = v;
        else if (cell[3 * w] !== x || cell[3 * w + 1] !== y || cell[3 * w + 2] !== z) {
          h = (h + 1) & (size - 1);
          continue;
        }
        first[v] = table[h]!;
        break;
      }
    }
  }
  return first;
}

/** The edges that are lines (bendLines), two corners each; `light` is the corners' normals, if they have any. In flat arrays: a big part has some hundred thousand edges, and a drag asks at every move. */
function bendIndex(at: ArrayLike<number>, light: ArrayLike<number> | undefined, runs: readonly { readonly start: number; readonly count: number }[]): Uint32Array {
  const corners = at.length / 3;
  const place = welded(at, runs);
  /** Each triangle's way, of length 1, or 0 for one without a surface. */
  const way = new Float32Array(corners);
  // A side of a triangle goes from its corner v to the next, and is known by v. Each edge is kept at its lower place: its other end, the next edge from
  // the same place, and its last side; each side has the one before it on the same edge.
  const edgeAt = new Int32Array(corners).fill(-1);
  const end = new Int32Array(corners), nextEdge = new Int32Array(corners), last = new Int32Array(corners), before = new Int32Array(corners);
  let edges = 0;
  const after = (v: number): number => (v % 3 === 2 ? v - 2 : v + 1);
  for (const r of runs) {
    for (let v = r.start; v + 2 < r.start + r.count; v += 3) {
      const o = 3 * v;
      const ax = at[o + 3]! - at[o]!, ay = at[o + 4]! - at[o + 1]!, az = at[o + 5]! - at[o + 2]!;
      const bx = at[o + 6]! - at[o]!, by = at[o + 7]! - at[o + 1]!, bz = at[o + 8]! - at[o + 2]!;
      const x = ay * bz - az * by, y = az * bx - ax * bz, z = ax * by - ay * bx;
      const l = Math.hypot(x, y, z);
      if (l > SLIVER_FT * Math.max(Math.hypot(ax, ay, az), Math.hypot(bx, by, bz))) {
        way[v] = x / l;
        way[v + 1] = y / l;
        way[v + 2] = z / l;
      }
      if (place[v] === place[v + 1] || place[v + 1] === place[v + 2] || place[v + 2] === place[v]) continue;
      for (let s = v; s < v + 3; s++) {
        const p = place[s]!, q = place[after(s)]!;
        const lo = Math.min(p, q), hi = Math.max(p, q);
        let e = edgeAt[lo]!;
        while (e >= 0 && end[e] !== hi) e = nextEdge[e]!;
        if (e < 0) {
          e = edges++;
          end[e] = hi;
          nextEdge[e] = edgeAt[lo]!;
          edgeAt[lo] = e;
          last[e] = -1;
        }
        before[s] = last[e]!;
        last[e] = s;
      }
    }
  }
  const cosOf = (deg: number): number => Math.cos((deg * Math.PI) / 180);
  const starts = cosOf(BEND_DEG), goesOn = cosOf(GOES_ON_DEG), sameLight = cosOf(LIGHT_BREAK_DEG), straight = -cosOf(TURN_DEG);
  const isNone = (v: number): boolean => way[v] === 0 && way[v + 1] === 0 && way[v + 2] === 0;
  /** How far the triangles of two sides look the same way; 1 where one of them has no surface, as it says nothing of a bend. */
  const alike = (s: number, t: number): number => {
    const a = s - (s % 3), b = t - (t % 3);
    const d = way[a]! * way[b]! + way[a + 1]! * way[b + 1]! + way[a + 2]! * way[b + 2]!;
    return d === 0 && (isNone(a) || isNone(b)) ? 1 : d;
  };
  /** 2 where a line starts, 1 where one can go on, 0 for no line. */
  const strength = (s: number): number => {
    const t = before[s]!;
    if (t < 0) return 2;
    let least = 1;
    if (before[t]! < 0) least = alike(s, t);
    // More than two: a sheet with a front and a back has four at each edge, and is as flat as one.
    else for (let a = s; a >= 0; a = before[a]!) for (let b = before[a]!; b >= 0; b = before[b]!) least = Math.min(least, Math.abs(alike(a, b)));
    return least < starts ? 2 : least < goesOn ? 1 : 0;
  };
  /** Whether two corners' normals are alike; none says so where one is missing. */
  const sameAt = (v: number, w: number): boolean => {
    if (!light) return false;
    const i = 3 * v, j = 3 * w;
    const ax = light[i]!, ay = light[i + 1]!, az = light[i + 2]!, bx = light[j]!, by = light[j + 1]!, bz = light[j + 2]!;
    return ax * bx + ay * by + az * bz > sameLight * Math.hypot(ax, ay, az) * Math.hypot(bx, by, bz);
  };
  /** Whether the light on one side of an edge of two isn't the light on the other, or the edge has not two sides. */
  const breaks = (s: number): boolean => {
    const t = before[s]!;
    if (t < 0 || before[t]! >= 0) return true;
    const turned = place[s] !== place[t];
    return !sameAt(s, turned ? after(t) : t) || !sameAt(after(s), turned ? t : after(t));
  };

  // The edges that are or can be part of a line, each by a side of it.
  const side = new Int32Array(edges), least = new Uint8Array(edges);
  let found = 0;
  for (let e = 0; e < edges; e++) {
    const s = last[e]!;
    const k = strength(s);
    if (!k) continue;
    side[found] = s;
    least[found++] = k;
  }
  // Edges that go on from one another are one line, known by the root of its edges. At each place, the edge ends there: 2 i for edge i's first end, 2 i + 1 for its second.
  const up = Int32Array.from({ length: found }, (_, i) => i);
  const root = (i: number): number => {
    while (up[i] !== i) i = up[i] = up[up[i]!]!;
    return i;
  };
  const head = new Int32Array(corners).fill(-1), next = new Int32Array(2 * found);
  const length = new Float64Array(found);
  /** The direction from the end `n` to the edge's other end, of length 1, or along `axis`. */
  const away = (n: number, axis: number): number => {
    const s = side[n >> 1]!;
    const from = n & 1 ? after(s) : s, to = n & 1 ? s : after(s);
    return (at[3 * to + axis]! - at[3 * from + axis]!) / length[n >> 1]!;
  };
  for (let i = 0; i < found; i++) {
    const s = side[i]!, t = after(s);
    length[i] = Math.hypot(at[3 * t]! - at[3 * s]!, at[3 * t + 1]! - at[3 * s + 1]!, at[3 * t + 2]! - at[3 * s + 2]!);
    for (const n of [2 * i, 2 * i + 1]) {
      const p = place[n & 1 ? t : s]!;
      for (let m = head[p]!; m >= 0; m = next[m]!) {
        if (away(n, 0) * away(m, 0) + away(n, 1) * away(m, 1) + away(n, 2) * away(m, 2) < straight) up[root(i)] = root(m >> 1);
      }
      next[n] = head[p]!;
      head[p] = n;
    }
  }
  // Each line's: whether it starts anywhere, how long it is, whether the light breaks on it.
  const begins = new Uint8Array(found), long = new Float64Array(found), broken = new Uint8Array(found);
  for (let i = 0; i < found; i++) {
    const r = root(i);
    if (least[i] === 2) begins[r] = 1;
    long[r] = long[r]! + length[i]!;
    if (breaks(side[i]!)) broken[r] = 1;
  }
  const out = new Uint32Array(2 * found);
  let n = 0;
  for (let i = 0; i < found; i++) {
    const r = root(i);
    if (!begins[r] || (long[r]! < SHORT_FT && !broken[r])) continue;
    out[n++] = side[i]!;
    out[n++] = after(side[i]!);
  }
  return out.slice(0, n);
}
