// SPDX-License-Identifier: MIT
// One texture alone on the ship: its faces as they are, all others as one layer of clear glass, and the lit ones bright with
// a white outline while the rest dims. One number a drawn corner says which a face is, and the parts' materials are worn in
// copies that read it, so that a floor's cut, a height cut and X-Ray still count. The glass is
// drawn in the overlays, over the parts' own geometry. ShipScene holds one of these and answers for it (setOnly, setLit, glass).
//
// The glass is drawn twice, so that however many faces lie behind each other only the nearest shows: once for its depth alone,
// then its color where the depth is the same. Its backs are left out, as the game leaves them out, so rooms stand open from
// outside. A look with nothing to show isn't drawn at all, and each part's glass is one piece whatever looks it has: with one
// texture alone the ship costs less to draw than whole.
//
// What is lit changes the corners' numbers and the outline and nothing else, so that pointing keeps up with the pointer.
//
// Prior art: Blender's local view and X-ray, which leave the rest of the scene in sight to find one's way by.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { channels, VIEW_ALPHA, VIEW_COLOURS } from '../theme';

/** What a drawn corner is. */
export const GLASS = 0;
export const SHOWS = 1;
export const LIT = 2;

/** The vertex attribute that says it, a byte a corner. */
export const MARK_ATTRIBUTE = 'onlyMark';

/** Who shows some faces alone, or lights some: the open texture (surface/ship-pointer.ts), or the rooms, round which the hull is glass (interior/look/glass-hull.ts). */
export type GlassOwner = 'texture' | 'rooms';

/**
 * The lit faces, by part one number a stored face of its shown state, by the view's numbering (a turret shows several
 * states, one after another: ShipScene.faceRuns), and their outline, 6 numbers an edge in feet.
 */
export interface LitFaces {
  readonly faces: ReadonlyMap<number, Uint8Array>;
  readonly lines: Float32Array;
  /** The part each edge is of, so that a hidden or a dragged part's edges go with it. Left out: they all go while anything is dragged. */
  readonly parts?: Int32Array;
  /** The way each edge's face looks, 3 numbers an edge: the edges of faces turned away are fainter. Left out, none is. */
  readonly ways?: Float32Array;
  /** False: the outline alone. Nothing dims, and no part is drawn otherwise, so it may come and go with the pointer on any ship. */
  readonly dims?: false;
}

/** From the view's face `at` on, the faces of state `state` (-1: a part without states), from that mesh's face `face` on. */
export interface FaceRun {
  readonly at: number;
  readonly state: number;
  readonly face: number;
}

/** What a mesh shows, as the scene drew it. */
export interface DrawnFaces {
  readonly drawnToFace: Int32Array;
  /** How many faces it has, by the view's numbering. */
  readonly faces: number;
  /** Which faces of the part they are; asked only where some of the part's faces show. */
  runs(): readonly FaceRun[];
  /** Whether the part's lit faces are this mesh's: not in a drawing of another state. */
  readonly own: boolean;
  /** Whether look `i` turns to glass where it shows another texture: not a see-through one, nor the faces edit mode hides. */
  solid(i: number): boolean;
}

/** Under the fills and lines of a pick (edit-overlay.ts), so that amber stays over white. */
const LINE_ORDER = 2.5;
/** After all that is tested against depth, which the glass would hide. */
const FILL_ORDER = 5.6;
const GLASS_ORDER = 5.7;

/** What is left of an unlit face's brightness and of its color: with one texture alone, and with the whole ship shown. */
const DIM_ALONE = { bright: 0.3, color: 0.3 };
const DIM_WHOLE = { bright: 0.62, color: 0.5 };
/** The outline is drawn this share of its distance nearer the eye, so that its own faces don't cover it. */
const LIFT = 0.004;

const f = (n: number): string => n.toFixed(4);

const VERTEX_VARS = `\nattribute float ${MARK_ATTRIBUTE};\nvarying float vOnlyMark;`;
/** A glass face's corners all go to one place out of sight, so nothing of it is drawn. */
const AWAY = `\n\tif ( ${MARK_ATTRIBUTE} < 0.5 ) gl_Position = vec4( 0.0, 0.0, 2.0, 1.0 );`;
const VERTEX = `\n\tvOnlyMark = ${MARK_ATTRIBUTE};${AWAY}`;
const FRAGMENT_VARS = '\nvarying float vOnlyMark;\nuniform float onlyLit;\nuniform float onlyWhole;';
/** In stored values, as the light is (painted-material.ts). */
const DIM = `
	if ( onlyLit > 0.5 && vOnlyMark < 1.5 ) {
		vec3 onlyGray = vec3( dot( gl_FragColor.rgb, vec3( 0.3, 0.59, 0.11 ) ) );
		if ( onlyWhole > 0.5 ) gl_FragColor.rgb = mix( onlyGray, gl_FragColor.rgb, ${f(DIM_WHOLE.color)} ) * ${f(DIM_WHOLE.bright)};
		else gl_FragColor.rgb = mix( onlyGray, gl_FragColor.rgb, ${f(DIM_ALONE.color)} ) * ${f(DIM_ALONE.bright)} + vec3( ${channels(VIEW_COLOURS.dimFloor)} );
	}`;

const GLASS_VERTEX = `
#include <common>
#include <clipping_planes_pars_vertex>
varying vec3 vGlassWay;
varying vec3 vGlassToward;
void main() {
	#include <begin_vertex>
	#include <project_vertex>
	#include <clipping_planes_vertex>
	vGlassWay = normalMatrix * normal;
	vGlassToward = projectionMatrix[ 3 ][ 3 ] == 1.0 ? vec3( 0.0, 0.0, 1.0 ) : - mvPosition.xyz;
}`;
/** Clear where a face looks at the eye, and whiter the more it turns away, as a pane of glass is. */
const GLASS_FRAGMENT = `
#include <common>
#include <clipping_planes_pars_fragment>
varying vec3 vGlassWay;
varying vec3 vGlassToward;
void main() {
	#include <clipping_planes_fragment>
	float facing = abs( dot( vGlassWay, vGlassToward ) ) / max( length( vGlassWay ) * length( vGlassToward ), 1e-6 );
	float turned = 1.0 - min( facing, 1.0 );
	gl_FragColor = sRGBTransferEOTF( vec4( ${channels(VIEW_COLOURS.glass)}, ${f(VIEW_ALPHA.glass)} + ${f(VIEW_ALPHA.glassEdge)} * turned * turned ) );
	#include <colorspace_fragment>
}`;

const LINE_VERTEX = `
#include <common>
#include <clipping_planes_pars_vertex>
attribute vec3 way;
varying float vLineLeft;
void main() {
	#include <begin_vertex>
	#include <project_vertex>
	#include <clipping_planes_vertex>
	bool flatView = projectionMatrix[ 3 ][ 3 ] == 1.0;
	vec3 toward = flatView ? vec3( 0.0, 0.0, 1.0 ) : - mvPosition.xyz;
	vLineLeft = dot( way, way ) < 0.25 || dot( ( modelViewMatrix * vec4( way, 0.0 ) ).xyz, toward ) > 0.0 ? 1.0 : ${f(VIEW_ALPHA.litEdgeAway)};
	vec3 lifted = flatView ? mvPosition.xyz + vec3( 0.0, 0.0, ${f(2 * LIFT)} / projectionMatrix[ 1 ][ 1 ] ) : mvPosition.xyz * ${f(1 - LIFT)};
	gl_Position = projectionMatrix * vec4( lifted, 1.0 );
}`;
const LINE_FRAGMENT = `
#include <common>
#include <clipping_planes_pars_fragment>
uniform float lineAlpha;
varying float vLineLeft;
void main() {
	#include <clipping_planes_fragment>
	gl_FragColor = sRGBTransferEOTF( vec4( ${channels(VIEW_COLOURS.litEdge)}, lineAlpha * vLineLeft ) );
	#include <colorspace_fragment>
}`;

/** `src` with `more` after `at`; a three upgrade that moves `at` stops here instead of drawing glass where there is none. */
function after(src: string, at: string, more: string): string {
  if (!src.includes(at)) throw new Error(`OnlyTexture: three's shader no longer holds ${at}`);
  return src.replace(at, `${at}${more}`);
}

const noRaycast = (): void => undefined;
const same = (a: ArrayLike<unknown>, b: ArrayLike<unknown>): boolean => {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
};

type Named = { readonly state: api.UvSelection['state']; readonly faces: readonly number[] | 'all' };
/** The faces that show, or those that are glass (OnlyTexture.turned), by part. */
type Shown = ReadonlyMap<number, readonly Named[]>;

/** What is kept of a mesh. */
interface Marked {
  readonly id: number;
  readonly drawnToFace: Int32Array;
  readonly bytes: THREE.BufferAttribute;
  /** GLASS or SHOWS, by the view's numbering of the faces, and what that was worked out from (undefined: nothing yet). */
  shows: Uint8Array;
  from: Shown | null | undefined;
  /** The part's lit faces as the bytes have them. */
  lit: Uint8Array | undefined;
  own: boolean;
  /** By look, whether some of it shows; for these groups, with these looks solid. */
  looks: readonly boolean[];
  groups: readonly unknown[] | null;
  solid: readonly boolean[];
  /** The part's glass, one geometry drawn twice; null where nothing of it is glass. */
  panes: { readonly fill: THREE.Mesh; readonly glass: THREE.Mesh } | null;
}

export class OnlyTexture {
  /** The glass and the outlines, for the scene's overlays. */
  readonly group = new THREE.Group();
  private shown: Shown | null = null;
  /** The faces of `shown` are the glass, and all others show. */
  private turned = false;
  private litNow: LitFaces | null = null;
  private readonly marked = new Map<THREE.Mesh, Marked>();
  /** Each material's copy that reads the corners' numbers; it goes with the material. */
  private readonly copies = new Map<THREE.Material, { readonly copy: THREE.Material; readonly drop: () => void }>();
  /** One set for every copy, so that lighting something makes no material anew. */
  private readonly uniforms = { onlyLit: { value: 0 }, onlyWhole: { value: 1 } };
  private readonly fillMat = this.glassMaterial({ colorWrite: false });
  private readonly glassMat = this.glassMaterial({ depthWrite: false, depthFunc: THREE.EqualDepth });
  private readonly lineMats = [
    this.lineMaterial(VIEW_ALPHA.litEdge, THREE.LessEqualDepth),
    this.lineMaterial(VIEW_ALPHA.litEdgeBehind, THREE.GreaterDepth),
  ] as const;
  /** The outline: where nothing stands before it, and where something does. */
  private readonly lines = this.lineMats.map((m) => new THREE.LineSegments(new THREE.BufferGeometry(), m));
  /** The parts the outline is of, and those of them it shows now. */
  private linedParts: readonly number[] = [];
  private lined: readonly boolean[] | null = null;

  constructor() {
    this.group.name = 'one texture alone';
    this.lines.forEach((l, i) => {
      l.name = i ? 'lit outline, behind' : 'lit outline';
      l.renderOrder = LINE_ORDER;
      l.frustumCulled = false;
      l.raycast = noRaycast;
      l.visible = false;
      this.group.add(l);
    });
  }

  /** Whether the ship shows some faces alone. */
  get on(): boolean {
    return this.shown !== null;
  }

  /** What is lit. */
  get lit(): LitFaces | null {
    return this.litNow;
  }

  /** Whether the parts have to be drawn by their corners' numbers. */
  get worn(): boolean {
    return this.shown !== null || (this.litNow !== null && this.litNow.dims !== false);
  }

  /** Shows `faces` alone, or with `glass` all but them, or all again; the parts are to be marked again after. */
  setOnly(faces: readonly api.UvSelection[] | null, glass = false): void {
    this.turned = glass;
    if (faces) {
      const by = new Map<number, Named[]>();
      for (const s of faces) {
        const named = { state: s.state, faces: s.faces ?? 'all' };
        const of = by.get(s.part);
        if (of) of.push(named);
        else by.set(s.part, [named]);
      }
      this.shown = by;
    } else this.shown = null;
    this.uniforms.onlyWhole.value = faces && !glass ? 0 : 1;
  }

  /** Lights `l`; the outline shows once `showLines` says of which parts. The parts marked already take it at once. */
  setLit(l: LitFaces | null): void {
    this.litNow = l;
    this.uniforms.onlyLit.value = l && l.dims !== false ? 1 : 0;
    for (const m of this.marked.values()) if (m.from === this.shown && this.litOf(m) !== m.lit) this.write(m);
    this.outline(l);
  }

  // ------------------------------------------------------------ the parts

  /** Marks the corners of `mesh`, which draws part `id` (or stands in for it), and makes its glass. What is right already stays. */
  mark(mesh: THREE.Mesh, id: number, d: DrawnFaces): void {
    const g = mesh.geometry;
    let m = this.marked.get(mesh);
    const corners = 3 * d.drawnToFace.length;
    if (!m || m.drawnToFace !== d.drawnToFace) {
      if (m) this.dropPanes(m);
      const had = g.getAttribute(MARK_ATTRIBUTE) as THREE.BufferAttribute | undefined;
      const bytes = had?.count === corners ? had : new THREE.BufferAttribute(new Uint8Array(corners), 1);
      if (bytes !== had) g.setAttribute(MARK_ATTRIBUTE, bytes);
      m = { id, drawnToFace: d.drawnToFace, bytes, shows: new Uint8Array(0), from: undefined, lit: undefined, own: d.own, looks: [], groups: null, solid: [], panes: null };
      this.marked.set(mesh, m);
    }
    let changed = false;
    if (m.from !== this.shown) {
      const first = m.from === undefined;
      const shows = this.showsOf(id, d);
      changed = first || !same(shows, m.shows);
      m.from = this.shown;
      m.shows = shows;
    }
    if (changed || m.own !== d.own || this.litOf(m) !== m.lit) {
      m.own = d.own;
      this.write(m);
    }
    const looks = g.groups.reduce((n, x) => Math.max(n, (x.materialIndex ?? 0) + 1), 0);
    const solid = Array.from({ length: looks }, (_, i) => d.solid(i));
    if (changed || m.groups !== g.groups || !same(solid, m.solid)) {
      m.groups = g.groups;
      m.solid = solid;
      this.sort(mesh, m);
    }
    if (!m.panes) return;
    m.panes.fill.material = this.fillMat;
    m.panes.glass.material = this.glassMat;
  }

  /** Whether some of look `i` of `mesh` shows, as it was marked last. */
  shows(mesh: THREE.Mesh, i: number): boolean {
    return this.marked.get(mesh)?.looks[i] ?? true;
  }

  /** Whether the view's face `face` of `mesh` is glass, as it was marked last. */
  glass(mesh: THREE.Mesh, face: number): boolean {
    return this.shown !== null && this.marked.get(mesh)?.shows[face] === GLASS;
  }

  /** The glass of `mesh` stands where it does, and shows when it is `seen`. */
  follow(mesh: THREE.Mesh, seen: boolean): void {
    const p = this.marked.get(mesh)?.panes;
    if (!p) return;
    for (const o of [p.fill, p.glass]) {
      o.matrix.copy(mesh.matrix);
      o.matrixWorldNeedsUpdate = true;
      o.visible = seen;
    }
  }

  /** `mesh` is no longer drawn. Before its geometry goes. */
  drop(mesh: THREE.Mesh): void {
    const m = this.marked.get(mesh);
    if (!m) return;
    this.dropPanes(m);
    this.marked.delete(mesh);
  }

  /** The faces of part `id` that show, by the view's numbering. */
  private showsOf(id: number, d: DrawnFaces): Uint8Array {
    const out = new Uint8Array(d.faces);
    if (!this.shown) return out.fill(SHOWS);
    const named = this.shown.get(id);
    const what = this.turned ? GLASS : SHOWS;
    if (this.turned) out.fill(SHOWS);
    if (!named) return out;
    const runs = d.runs();
    runs.forEach((r, k) => {
      const end = runs[k + 1]?.at ?? d.faces;
      for (const n of named) {
        if (typeof n.state === 'number' && n.state !== r.state) continue;
        if (n.faces === 'all') out.fill(what, r.at, end);
        else {
          for (const face of n.faces) {
            const v = r.at + face - r.face;
            if (v >= r.at && v < end) out[v] = what;
          }
        }
      }
    });
    return out;
  }

  /** The part's lit faces, where they are of the drawing there is: a part drawn otherwise since has none until they come anew. */
  private litOf(m: Marked): Uint8Array | undefined {
    const lit = m.own ? this.litNow?.faces.get(m.id) : undefined;
    return lit?.length === m.shows.length ? lit : undefined;
  }

  private write(m: Marked): void {
    const lit = (m.lit = this.litOf(m));
    const to = m.bytes.array as Uint8Array;
    const { drawnToFace, shows } = m;
    for (let t = 0; t < drawnToFace.length; t++) {
      const face = drawnToFace[t]!;
      const v = shows[face] !== GLASS && lit?.[face] ? LIT : (shows[face] ?? GLASS);
      to[3 * t] = to[3 * t + 1] = to[3 * t + 2] = v;
    }
    m.bytes.needsUpdate = true;
  }

  /** Which looks of the part have something to show, and its glass: the corners of all the others, but for those that aren't solid. */
  private sort(mesh: THREE.Mesh, m: Marked): void {
    this.dropPanes(m);
    const g = mesh.geometry;
    const looks = m.solid.map(() => false);
    const index = new Uint32Array(3 * m.drawnToFace.length);
    let n = 0;
    for (const x of g.groups) {
      const i = x.materialIndex ?? 0;
      for (let v = x.start; v < x.start + x.count; v += 3) {
        if (m.shows[m.drawnToFace[v / 3]!] !== GLASS) looks[i] = true;
        else if (m.solid[i]) {
          index[n++] = v;
          index[n++] = v + 1;
          index[n++] = v + 2;
        }
      }
    }
    m.looks = looks;
    if (!n) return;
    const shape = new THREE.BufferGeometry();
    // The part's own buffers, so that a drag of its points takes the glass along; and its bounds, which it works out anew in place.
    shape.setAttribute('position', g.getAttribute('position'));
    shape.setAttribute('normal', g.getAttribute('normal'));
    shape.setIndex(new THREE.BufferAttribute(index.slice(0, n), 1));
    shape.boundingBox = g.boundingBox;
    shape.boundingSphere = g.boundingSphere;
    const pane = (name: string, material: THREE.Material, order: number): THREE.Mesh => {
      const o = new THREE.Mesh(shape, material);
      o.name = `${name} of ${mesh.name}`;
      o.userData.part = m.id;
      o.renderOrder = order;
      o.matrixAutoUpdate = false;
      o.raycast = noRaycast;
      this.group.add(o);
      return o;
    };
    m.panes = { fill: pane('glass depth', this.fillMat, FILL_ORDER), glass: pane('glass', this.glassMat, GLASS_ORDER) };
    this.follow(mesh, mesh.visible);
  }

  /** Frees a part's glass. Its corners are the part's, which draws on with them. */
  private dropPanes(m: Marked): void {
    if (!m.panes) return;
    const { fill, glass } = m.panes;
    fill.removeFromParent();
    glass.removeFromParent();
    fill.geometry.deleteAttribute('position');
    fill.geometry.deleteAttribute('normal');
    fill.geometry.dispose();
    m.panes = null;
  }

  // ------------------------------------------------------------ the materials

  /** `m` as a marked part wears it: a copy that leaves its glass out and dims what isn't lit. */
  wear<M extends THREE.Material>(m: M): M {
    if (!m.visible) return m;
    let x = this.copies.get(m);
    if (!x) {
      const copy = m.clone();
      this.patch(copy, m, true);
      const drop = (): void => {
        m.removeEventListener('dispose', drop);
        this.copies.delete(m);
        copy.dispose();
      };
      m.addEventListener('dispose', drop);
      this.copies.set(m, (x = { copy, drop }));
    }
    followLook(x.copy, m);
    return x.copy as M;
  }

  /** One of each thing the glass and the outline are drawn with, standing nowhere: for their programs to be built ahead. */
  ahead(): THREE.Object3D[] {
    const none = new THREE.BufferGeometry();
    return [new THREE.Mesh(none, this.glassMat), new THREE.LineSegments(none, this.lineMats[0])];
  }

  /** Leaves the glass of a marked part out of `m`, made for one offscreen pass, with its colors as they are. */
  cut<M extends THREE.Material>(m: M): M {
    this.patch(m, m, false);
    return m;
  }

  /** `to` drawn with what `from` is drawn with, by the corners' numbers. `from` may have a shader hook of its own (its paint), which runs first. */
  private patch(to: THREE.Material, from: THREE.Material, dims: boolean): void {
    const was = from.onBeforeCompile;
    const base = from.customProgramCacheKey();
    to.onBeforeCompile = (shader, renderer) => {
      was.call(from, shader, renderer);
      const at = ['#include <clipping_planes_pars_vertex>', '#include <clipping_planes_vertex>'] as const;
      if (!dims) {
        shader.vertexShader = after(after(shader.vertexShader, at[0], `\nattribute float ${MARK_ATTRIBUTE};`), at[1], AWAY);
        return;
      }
      Object.assign(shader.uniforms, this.uniforms);
      shader.vertexShader = after(after(shader.vertexShader, at[0], VERTEX_VARS), at[1], VERTEX);
      shader.fragmentShader = after(after(shader.fragmentShader, '#include <clipping_planes_pars_fragment>', FRAGMENT_VARS), '#include <colorspace_fragment>', DIM);
    };
    to.customProgramCacheKey = () => `${base}|only${dims ? '' : '-pass'}`;
  }

  private glassMaterial(o: THREE.ShaderMaterialParameters): THREE.ShaderMaterial {
    // Both are see-through to three, which then draws them after the ship and in their order.
    return new THREE.ShaderMaterial({ vertexShader: GLASS_VERTEX, fragmentShader: GLASS_FRAGMENT, transparent: true, clipping: true, toneMapped: false, side: THREE.FrontSide, ...o });
  }

  private lineMaterial(alpha: number, depthFunc: THREE.DepthModes): THREE.ShaderMaterial {
    return new THREE.ShaderMaterial({ vertexShader: LINE_VERTEX, fragmentShader: LINE_FRAGMENT, uniforms: { lineAlpha: { value: alpha } }, transparent: true, clipping: true, toneMapped: false, depthWrite: false, depthFunc });
  }

  /** Clips the glass, the outline and every copy by `planes`, which the materials copied from have by now. */
  clip(planes: THREE.Plane[]): void {
    for (const m of [this.fillMat, this.glassMat, ...this.lineMats]) m.clippingPlanes = planes;
    for (const [m, { copy }] of this.copies) copy.clippingPlanes = m.clippingPlanes;
  }

  // ------------------------------------------------------------ the outline

  private outline(l: LitFaces | null): void {
    const old = this.lines[0]!.geometry;
    const g = new THREE.BufferGeometry();
    if (l) {
      g.setAttribute('position', new THREE.BufferAttribute(l.lines, 3));
      const ways = new Float32Array(l.lines.length);
      if (l.ways) {
        for (let e = 0; e < l.lines.length / 6; e++) {
          for (let k = 0; k < 6; k++) ways[6 * e + k] = l.ways[3 * e + (k % 3)]!;
        }
      }
      g.setAttribute('way', new THREE.BufferAttribute(ways, 3));
    }
    for (const x of this.lines) {
      x.geometry = g;
      x.visible = false;
    }
    old.dispose();
    this.linedParts = l?.parts ? [...new Set(l.parts)] : [];
    this.lined = null;
  }

  /** Draws the outline of the parts `seen` has, and none of the others; `still`: nothing is dragged, for an outline that doesn't say its parts. */
  showLines(seen: (part: number) => boolean, still: boolean): void {
    const l = this.litNow;
    if (!l) return;
    const now = l.parts ? this.linedParts.map(seen) : [still];
    if (this.lined && same(now, this.lined)) return;
    this.lined = now;
    const edges = l.lines.length / 6;
    const index = new Uint32Array(2 * edges);
    let n = 0;
    const on = l.parts ? new Set(this.linedParts.filter((_, i) => now[i])) : null;
    for (let e = 0; e < edges; e++) {
      if (on ? !on.has(l.parts![e]!) : !still) continue;
      index[n++] = 2 * e;
      index[n++] = 2 * e + 1;
    }
    this.lines[0]!.geometry.setIndex(new THREE.BufferAttribute(index.slice(0, n), 1));
    for (const x of this.lines) x.visible = n > 0;
  }

  /** How many edges the outline has now. */
  get edges(): number {
    return this.lines[0]!.visible ? (this.lines[0]!.geometry.index?.count ?? 0) / 2 : 0;
  }

  dispose(): void {
    for (const mesh of [...this.marked.keys()]) this.drop(mesh);
    for (const { drop } of [...this.copies.values()]) drop();
    this.lines[0]!.geometry.dispose();
    for (const m of [this.fillMat, this.glassMat, ...this.lineMats]) m.dispose();
    this.group.removeFromParent();
  }
}

/** What a look may have taken since it was copied: a picture that arrived, how it is blended, the cut's planes. */
function followLook(copy: THREE.Material, m: THREE.Material): void {
  if (copy.clippingPlanes !== m.clippingPlanes) copy.clippingPlanes = m.clippingPlanes;
  if (copy.depthTest !== m.depthTest) copy.depthTest = m.depthTest;
  const [to, from] = [copy, m] as [THREE.MeshLambertMaterial, THREE.MeshLambertMaterial];
  if (to.map === from.map && to.alphaTest === from.alphaTest && to.transparent === from.transparent && to.depthWrite === from.depthWrite && (!from.color || to.color.equals(from.color))) return;
  to.map = from.map;
  if (from.color) to.color.copy(from.color);
  to.alphaTest = from.alphaTest;
  to.transparent = from.transparent;
  to.depthWrite = from.depthWrite;
  to.needsUpdate = true;
}
