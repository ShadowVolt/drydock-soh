// SPDX-License-Identifier: MIT
// The view's display modes drawn (shared/display-state.ts holds the state): ShipScene hands each part's mesh here, and
// this module builds, swaps and disposes the materials and the extra lines and faces each mode draws. A mode changes
// materials only: a face mesh stays `visible` in every mode, so `visible = false` keeps meaning hidden (part-flags.ts)
// for drawnInView, the id pass and the depth pass.
//
// Solid draws the parts as the game does (front faces only). Wireframe: the face meshes draw nothing, though rays still
// meet them on both sides (colour and depth writes off), and each part's edges are drawn as lines: exactly core's
// welded edges (meshTopology's: no quad diagonal, a polygon's inner edges kept), as edit mode's overlay draws them. The
// document worker welds and sends them (shared/wire-edges.ts); the page never welds for the wire. X-Ray: the faces both sides, see-through at VIEW_ALPHA.xray, with no
// depth write. Face orientation: the back of every face drawn in VIEW_COLOURS.backFace over the usual front, since the
// game culls back faces; a face whose image is clear still shows its back in red. Form (form-look.ts): every face in one
// gray but those whose image is clear, which stay out as in Solid, and lines where a part bends, worked out here from
// what it draws: a few milliseconds' worth a turn, so that a large ship doesn't hold the page. The modes combine:
// wireframe with face orientation shows nothing extra; X-Ray with face orientation shows both sides, the backs tinted;
// Form with X-Ray is see-through and keeps its lines.
//
// Prior art: Blender's viewport shading (Wireframe), Toggle X-Ray and the Face Orientation overlay.
import * as THREE from 'three';
import { DEFAULT_DISPLAY, type DisplayState } from '../../shared/display-state';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import { wireIndex, type WireAnswer, type WireEdges } from '../../shared/wire-edges';
import { bendLines, bendMaterial, formMaterial } from './form-look';

export { DEFAULT_DISPLAY, overlayDepthTest, picksThrough, toggled, type DisplayState } from '../../shared/display-state';

/** A part's drawn buffer as its wire needs it (ship-scene.ts DrawnMaps). */
export interface WireMaps {
  readonly drawnToFace: Int32Array;
  readonly drawnToTri: Int32Array;
  readonly triCounts: ArrayLike<number>;
}

/** Asks for part `id`'s wire edges (the document worker's, through the host); a refusal or a lost worker leaves no wire. */
export type WireSource = (id: number) => Promise<WireAnswer>;

/** What a part's extras are: its wire (wireframe's edges, or in Form the lines where it bends) and its back faces (face orientation), each null when not drawn. */
interface Extras {
  wire: THREE.LineSegments | null;
  /** Which lines the wire is: 'wire', or 'bends' with the looks left out of them. */
  wireAs: string;
  /** The geometry the wire was built over: a part drawn again has a new one, and its wire is built again. */
  wireOf: THREE.BufferGeometry | null;
  /** The hidden faces the wire was built without (edit mode's), null for none. */
  wireHid: ReadonlySet<number> | null;
  /** The worker's edges for a geometry, kept so a change of hidden faces needs no new request. */
  edges: { geometry: THREE.BufferGeometry; wire: WireEdges } | null;
  /** The wire wanted: over this geometry, without these faces; null when none is wanted or the one drawn is it. */
  want: { geometry: THREE.BufferGeometry; hidden: ReadonlySet<number> | null; as: string; leaves: ReadonlySet<number>; maps: WireMaps; asked: boolean } | null;
  back: THREE.Mesh | null;
}

const noRaycast = (): void => undefined;
/** The looks of `mesh` that draw nothing. */
const undrawn = (mesh: THREE.Mesh): ReadonlySet<number> =>
  new Set((Array.isArray(mesh.material) ? mesh.material : [mesh.material]).flatMap((m, i) => (m.visible ? [] : [i])));
/** How long a turn works at Form's lines before the rest of the parts wait for the next. */
const BENDS_MS = 12;

export class DisplayModes {
  /** The wires and back faces; ShipScene puts it in its overlays while it holds any. */
  readonly group = new THREE.Group();
  private s: DisplayState = DEFAULT_DISPLAY;
  /** X-Ray's copy of each look material, made on first use and kept until the looks change. */
  private readonly xrayOf = new Map<THREE.Material, THREE.Material>();
  private readonly noFill = new THREE.MeshBasicMaterial({ colorWrite: false, depthWrite: false, side: THREE.DoubleSide });
  private readonly wireMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.part });
  private readonly backMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.backFace, side: THREE.BackSide });
  private readonly backXray = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.backFace, side: THREE.BackSide, transparent: true, opacity: VIEW_ALPHA.xray, depthWrite: false });
  /** Form's gray, for the faces drawn from both sides too, and for X-Ray; and its lines. */
  private readonly form = formMaterial();
  private readonly formBoth = formMaterial();
  private readonly formXray = formMaterial(true);
  private readonly bendMat = bendMaterial();
  /** When this turn's work at Form's lines ends, 0 before it began; and the parts whose lines wait for the next turn. */
  private bendsEnd = 0;
  private readonly bendsWait = new Set<number>();
  /** For the triangles a part draws nothing for (edit mode's hidden faces): their backs aren't drawn either. */
  private readonly nothing = new THREE.MeshBasicMaterial({ visible: false });
  private readonly extras = new Map<number, Extras>();
  private planes: THREE.Plane[] = [];

  /** Where wire edges come from (setSource): none until one is set, so no wire is drawn. */
  private source: WireSource | null = null;

  /** What a material is worn as for a part's backs, which are drawn over its own geometry: with one texture alone, only the backs of what shows (ShipScene). */
  wearBack: <M extends THREE.Material>(id: number, m: M) => M = (_, m) => m;

  constructor() {
    this.group.name = 'display modes';
    this.formBoth.side = THREE.DoubleSide;
  }

  /** Takes `source` for the wires asked for from now on (the window's document worker). */
  setSource(source: WireSource | null): void {
    this.source = source;
  }

  get state(): DisplayState {
    return this.s;
  }

  /** Takes state `s`; ShipScene dresses every part again after. */
  set(s: DisplayState): void {
    this.s = s;
  }

  /**
   * The materials a part's look materials `looks` are drawn with now. `clear`: whether the game draws nothing for a look, its image being clear, so that
   * Form's gray leaves it out. `own`: a part of the game's side, which keeps the color of its kind in Form (view/game-parts.ts).
   */
  faces(looks: readonly THREE.Material[], clear: (look: number) => boolean = () => false, own = false): THREE.Material[] {
    if (this.s.shading === 'wireframe') return looks.map(() => this.noFill);
    if (this.s.shading === 'form' && !own) return looks.map((m, i) => (clear(i) ? this.nothing : this.s.xray ? this.formXray : m.side === THREE.DoubleSide ? this.formBoth : this.form));
    if (this.s.xray) return looks.map((m) => this.xray(m));
    return [...looks];
  }

  /**
   * Part `id`'s extras for its mesh `mesh` (its materials already set: its looks' first, then the one for hidden faces,
   * if any, from index `looks` on): the wire in wireframe, over the mesh's own positions, from the edges the source
   * sends for its geometry, mapped onto the drawn buffer by `maps` (wireIndex), without the edges only the faces in
   * `hidden` use (edit mode's); and the back faces with face orientation, over the mesh's own geometry. Placed and shown
   * as the mesh is.
   *
   * The source is asked once per geometry, and its answer is kept, so a change of hidden faces or a switch out of
   * wireframe and back asks nothing. Until the answer comes the part keeps the wire it had, so the page never waits.
   *
   * In Form the lines where the drawn faces bend stand in the wire's place, but for a part of the game's side (`own`).
   */
  dress(id: number, mesh: THREE.Mesh, looks: number, maps: WireMaps, hidden: ReadonlySet<number> | null = null, own = false): void {
    const x = this.extras.get(id) ?? { wire: null, wireAs: '', wireOf: null, wireHid: null, edges: null, want: null, back: null };
    this.extras.set(id, x);
    const bends = this.s.shading === 'form' && !own;
    const wire = this.s.shading === 'wireframe' || bends;
    if (wire) {
      const leaves: ReadonlySet<number> = bends ? undrawn(mesh) : new Set();
      const as = bends ? `bends ${[...leaves].join()}` : 'wire';
      // The other look's lines are not these, not even until these are there.
      if ((x.wireAs === 'wire') === bends) x.wire?.removeFromParent();
      const built = x.wire && x.wireOf === mesh.geometry && x.wireHid === hidden && x.wireAs === as;
      if (built) {
        x.want = null;
        x.wire!.material = bends ? this.bendMat : this.wireMat;
        if (!x.wire!.parent) this.group.add(x.wire!);
      } else {
        const asked = x.want?.geometry === mesh.geometry && x.want.as === as && x.want.asked;
        x.want = { geometry: mesh.geometry, hidden, as, leaves, maps, asked: asked === true };
        if (bends) this.bend(id, x);
        else if (x.edges?.geometry === mesh.geometry) this.buildWire(id, x);
        else if (!asked) this.ask(id, x);
      }
    } else {
      // Kept for the next switch to wireframe or Form: built again only when the part's geometry or what it draws changes.
      x.want = null;
      x.wire?.removeFromParent();
    }
    const back = this.s.faceOrientation && this.s.shading !== 'wireframe';
    if (back) {
      const side = this.wearBack(id, this.s.xray ? this.backXray : this.backMat);
      const n = Array.isArray(mesh.material) ? mesh.material.length : 1;
      const mats = Array.from({ length: n }, (_, i) => (i < looks ? side : this.nothing));
      if (!x.back || x.back.geometry !== mesh.geometry) {
        if (x.back) x.back.removeFromParent();
        x.back = new THREE.Mesh(mesh.geometry, mats);
        x.back.name = `back of part ${id}`;
        x.back.matrixAutoUpdate = false;
        x.back.raycast = noRaycast;
        this.group.add(x.back);
      } else x.back.material = mats;
    } else if (x.back) {
      x.back.removeFromParent();
      x.back = null;
    }
    // A wire over a geometry the part no longer has, and not wanted: its buffers go (the old geometry's are gone too).
    if (x.wire && x.wireOf !== mesh.geometry && !wire) this.dropWire(x, true);
    if (!x.wire && !x.back && !x.want) this.extras.delete(id);
    this.follow(id, mesh);
  }

  /** Asks again for every wire wanted and not asked for: a part a change left alone would otherwise never ask. */
  askAgain(): void {
    for (const [id, x] of this.extras) if (x.want?.as === 'wire' && !x.want.asked) this.ask(id, x);
  }

  /** Asks the source for the edges of the geometry `x.want` names; the answer builds the wire if it is still wanted. */
  private ask(id: number, x: Extras): void {
    const want = x.want;
    const source = this.source;
    if (!want || !source) return;
    want.asked = true;
    const geometry = want.geometry;
    void source(id).then(
      (a) => {
        if (this.extras.get(id) !== x || x.want?.geometry !== geometry) return;
        if (!a.ok) {
          // Stale or refused: asked again at the part's next change.
          x.want.asked = false;
          return;
        }
        x.edges = { geometry, wire: a.wire };
        this.buildWire(id, x);
      },
      () => {
        if (x.want?.geometry === geometry) x.want.asked = false;
      },
    );
  }

  /** The wire `x.want` asks for, from the edges kept for its geometry: it replaces the one drawn. */
  private buildWire(id: number, x: Extras): void {
    const want = x.want;
    if (want?.as !== 'wire' || x.edges?.geometry !== want.geometry) return;
    const pos = want.geometry.getAttribute('position') as THREE.BufferAttribute | undefined;
    if (!pos) return;
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', pos);
    const m = want.maps;
    g.setIndex(new THREE.BufferAttribute(wireIndex(x.edges.wire, m.drawnToFace, m.drawnToTri, m.triCounts, want.hidden), 1));
    this.putWire(id, x, want, g);
  }

  /** Form's lines for `x.want`: now while this turn has time, else in one of the next; the part keeps the lines it had till then. */
  private bend(id: number, x: Extras): void {
    const want = x.want;
    if (!want || want.as === 'wire') return;
    if (this.bendsEnd === 0) {
      this.bendsEnd = performance.now() + BENDS_MS;
      setTimeout(() => {
        this.bendsEnd = 0;
        const next = [...this.bendsWait];
        this.bendsWait.clear();
        for (const other of next) {
          const y = this.extras.get(other);
          if (y) this.bend(other, y);
        }
      }, 0);
    }
    if (performance.now() < this.bendsEnd) this.putWire(id, x, want, bendLines(want.geometry, (look) => want.leaves.has(look)));
    else this.bendsWait.add(id);
  }

  /** Lines `g`, over the positions of the geometry `want` names, in place of the ones part `id` had. */
  private putWire(id: number, x: Extras, want: NonNullable<Extras['want']>, g: THREE.BufferGeometry): void {
    const old = x.wire;
    // The old wire's positions are freed with it when they were another geometry's (that part was drawn again).
    this.dropWire(x, old !== null && x.wireOf !== want.geometry);
    const wire = want.as === 'wire';
    x.wire = new THREE.LineSegments(g, wire ? this.wireMat : this.bendMat);
    x.wire.name = `${wire ? 'wire' : 'bends'} of part ${id}`;
    x.wire.matrixAutoUpdate = false;
    x.wire.frustumCulled = false;
    x.wire.raycast = noRaycast;
    if (old) {
      x.wire.matrix.copy(old.matrix);
      x.wire.visible = old.visible;
    }
    x.wireOf = want.geometry;
    x.wireHid = want.hidden;
    x.wireAs = want.as;
    x.want = null;
    this.group.add(x.wire);
    this.built?.(id);
  }

  /**
   * A mesh drawn in place of a part (ShipScene's state preview), dressed for the display state as a part is: its
   * materials from `looks` (faces), and the extras returned for the caller to hold beside it: its wire in wireframe and
   * its back faces with face orientation, named `wire of <name>` and `back of <name>`. The wire is the part's own seam
   * lines, `seams` (pairs of the mesh's vertices, wireIndex), as its own drawing has them; without them, the mesh's edges
   * between faces meeting at more than 1° (three's EdgesGeometry), so a flat quad's diagonal isn't drawn. In Form the
   * lines where it bends, `bends of <name>`. It stands in for part `part`, and `clear` is as in faces. Free the extras
   * with dropStandalone.
   */
  dressStandalone(name: string, mesh: THREE.Mesh, looks: readonly THREE.Material[], part: number, seams: Uint32Array | null = null, clear?: (look: number) => boolean): THREE.Object3D[] {
    mesh.material = this.faces(looks, clear);
    const out: THREE.Object3D[] = [];
    const wire = this.s.shading === 'wireframe';
    if (this.s.shading === 'form') {
      const leaves = undrawn(mesh);
      const shape = bendLines(mesh.geometry, (look) => leaves.has(look));
      // Positions of its own, as the wire's below.
      shape.setAttribute('position', (shape.getAttribute('position') as THREE.BufferAttribute).clone());
      const lines = new THREE.LineSegments(shape, this.bendMat);
      lines.name = `bends of ${name}`;
      lines.raycast = noRaycast;
      out.push(lines);
    }
    if (wire) {
      let shape: THREE.BufferGeometry;
      if (seams) {
        // Positions of its own: freeing the wire frees them, and the mesh's stay.
        shape = new THREE.BufferGeometry().setAttribute('position', (mesh.geometry.getAttribute('position') as THREE.BufferAttribute).clone());
        shape.setIndex(new THREE.BufferAttribute(seams, 1));
      } else shape = new THREE.EdgesGeometry(mesh.geometry, 1);
      const lines = new THREE.LineSegments(shape, this.wireMat);
      lines.name = `wire of ${name}`;
      lines.raycast = noRaycast;
      out.push(lines);
    } else if (this.s.faceOrientation) {
      const side = this.wearBack(part, this.s.xray ? this.backXray : this.backMat);
      const back = new THREE.Mesh(mesh.geometry, looks.map(() => side));
      back.name = `back of ${name}`;
      back.raycast = noRaycast;
      out.push(back);
    }
    return out;
  }

  /** Frees what dressStandalone made: a wire's own geometry (a back mesh shares the preview's). */
  dropStandalone(extras: readonly THREE.Object3D[]): void {
    for (const o of extras) {
      o.removeFromParent();
      if (o instanceof THREE.LineSegments) o.geometry.dispose();
    }
  }

  /** Called with a part's id each time its wire is built (ShipScene places it and shows the group). */
  built: ((id: number) => void) | null = null;

  /** Places and shows part `id`'s extras as its mesh is now. */
  follow(id: number, mesh: THREE.Object3D): void {
    const x = this.extras.get(id);
    if (!x) return;
    for (const o of [x.wire, x.back]) {
      if (!o) continue;
      o.matrix.copy(mesh.matrix);
      o.matrixWorldNeedsUpdate = true;
      o.visible = mesh.visible;
    }
  }

  /** Part `id`'s extras drawn now (its wire, its back faces), for a copy to draw them too (ShipScene.setCopyPreview). */
  drawnFor(id: number): THREE.Object3D[] {
    const x = this.extras.get(id);
    return x ? [x.wire, x.back].filter((o): o is THREE.LineSegments | THREE.Mesh => o !== null && o.parent !== null) : [];
  }

  /** Part `id` is no longer drawn: its extras go. */
  drop(id: number): void {
    const x = this.extras.get(id);
    if (!x) return;
    x.want = null;
    this.dropWire(x, true);
    x.back?.removeFromParent();
    this.extras.delete(id);
  }

  /** The look materials changed (their alpha became known) or went: X-Ray's copies are made again on next use. */
  looksChanged(): void {
    for (const m of this.xrayOf.values()) m.dispose();
    this.xrayOf.clear();
  }

  /** Clips the modes' own materials by `planes`, as ShipScene clips the looks. */
  setClipPlanes(planes: THREE.Plane[]): void {
    this.planes = planes;
    for (const m of [this.noFill, this.wireMat, this.backMat, this.backXray, this.form, this.formBoth, this.formXray, this.bendMat, ...this.xrayOf.values()]) {
      m.clippingPlanes = planes;
      m.needsUpdate = true;
    }
  }

  dispose(): void {
    for (const id of [...this.extras.keys()]) this.drop(id);
    this.looksChanged();
    this.bendsWait.clear();
    for (const m of [this.noFill, this.wireMat, this.backMat, this.backXray, this.form, this.formBoth, this.formXray, this.bendMat, this.nothing]) m.dispose();
  }

  /** X-Ray's copy of look material `m`: both sides, see-through at VIEW_ALPHA.xray of its own opacity, no depth write, one pass. */
  private xray(m: THREE.Material): THREE.Material {
    let c = this.xrayOf.get(m);
    if (c) return c;
    c = m.clone();
    c.side = THREE.DoubleSide;
    // One pass: three draws a see-through two-sided material twice and looks its program up anew for every object and
    // frame. With no depth write both sides show either way.
    c.forceSinglePass = true;
    c.transparent = true;
    c.opacity = m.opacity * VIEW_ALPHA.xray;
    c.depthWrite = false;
    c.clippingPlanes = this.planes;
    this.xrayOf.set(m, c);
    return c;
  }

  /**
   * Takes the wire away and frees its index buffer. `freePositions`: its position buffer goes too; otherwise it is left,
   * since a part drawn now shares it (dispose frees every attribute the geometry holds).
   */
  private dropWire(x: Extras, freePositions: boolean): void {
    if (!x.wire) return;
    x.wire.removeFromParent();
    if (!freePositions) x.wire.geometry.deleteAttribute('position');
    x.wire.geometry.dispose();
    x.wire = null;
    x.wireAs = '';
    x.wireOf = null;
    x.wireHid = null;
  }
}

/**
 * A WireSource over the window's document host (`host()`, the one shown now): a stale answer (a step on its way to the
 * page) is asked again once the page has the step, up to three times. The page gets the step before the stale answer,
 * so a step that reached it while the question was out means: ask again now, as no other step may come.
 */
export function hostWires(host: () => { wire(part: number): Promise<WireAnswer>; onChange(fn: () => void): () => void }): WireSource {
  return (id) =>
    new Promise((resolve) => {
      const h = host();
      const ask = (tries: number): void => {
        let stepped = false;
        const watch = h.onChange(() => void (stepped = true));
        void h.wire(id).then((a) => {
          watch();
          if (a.ok || !('stale' in a) || host() !== h) return resolve(a);
          if (stepped) return ask(tries);
          if (tries >= 3) return resolve(a);
          const off = h.onChange(() => {
            off();
            ask(tries + 1);
          });
        });
      };
      ask(0);
    });
}
