// SPDX-License-Identifier: MIT
// Edit mode's drawing over the part: its points (4 px squares), its edges (1 px lines) and the picked faces filled at
// 20% accent (the active face in the active colour; in points and edges mode, the faces the pick closes), in the look brief's colours (§2.4: unselected --bg-field, selected --accent, active --accent-strong). Drawn
// in the scene's overlays, depth-tested against the part so the far side stays hidden, and pulled a hair toward the
// camera so they sit on the surface instead of fighting it. In X-Ray and wireframe the faces hide nothing, so the overlay
// draws over everything there (overlayDepthTest), the far side's points too, as Blender's X-Ray shows them. Faces hidden in edit mode (EditSelection.hiddenFaces), and
// the points and edges only they use, aren't drawn, as in Blender's edit mode; the part itself is the scene's.
//
// The geometry is built once per welded view (topology); a pick change only rewrites the colours, and a preview
// (setPositions, Task 11) only the positions, so a 50 000-triangle part redraws at frame rate.
//
// Of a body that keeps its lines (model/body/body-topology.ts) each line is drawn as its curve, a hard one stronger than a soft one, and a
// picked area is filled on its skin. The edges of its small faces show with Show Triangles alone, those of its cuts always. A drag on it
// draws another topology, the body as it will be, in place of moved positions (EditMode).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { Topology } from '../../shared/packed-topology';
import { edgesOfFace, insideFace, storedOfFace, type EditSelection, type ElementMode, onePerFace, storedWhere, pointsOfFace } from '../model/edit-selection';
import type { FoldCut, Folded } from './fold-preview';
import { VIEW_COLOURS } from '../theme';
import type { ShipScene } from './ship-scene';
import { skinLines } from '../model/body/body-topology';
import { overlayDepthTest, type DisplayState } from '../../shared/display-state';

const POINT_PX = 7;
const POINT_CASE_PX = POINT_PX + 3;
/**
 * How far the points and edges are pulled toward the camera: a share of clip-space w, so a fixed step in the depth
 * buffer, not a fixed share of the distance. In feet it grows with the distance: in perspective about 2e-5 of the
 * distance squared over the near plane (near is 1% of the distance, so about 0.2% of the distance at the target and
 * more behind it); in orthographic views 1e-5 of the depth range, about 1% of the distance. So at range the back edges
 * of a thin part can show through its front face.
 */
const PULL = 2e-5;
/** How much of the plain edges' color a soft line keeps; the rest is the gray of a part. */
const SOFT = 0.45;
const FILL_ORDER = 3;
const LINE_ORDER = 4;

/** Adds the pull toward the camera to a points or lines material's vertex shader. */
function pulled<M extends THREE.Material>(m: M): M {
  m.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader.replace('#include <project_vertex>', `#include <project_vertex>\n\tgl_Position.z -= ${PULL.toFixed(6)} * gl_Position.w;`);
  };
  return m;
}

/**
 * What the overlay lights for pick `picked` (indices in select mode `mode`) with `active`, as Blender's edit mode shows
 * it: `points` and `edges` hold 0 (plain), 1 (picked) or 2 (active) for each; `faces` are the faces filled and
 * `activeFace` the one marked. Points mode lights the edges between picked points and fills the faces they close;
 * edges mode fills the faces all of whose sides are picked; faces mode fills the picked faces, lights their sides and
 * marks the active face.
 */
export function paintOf(
  t: Topology,
  picked: readonly number[],
  active: number | null,
  mode: ElementMode,
): { points: Uint8Array; edges: Uint8Array; faces: number[]; activeFace: number | null } {
  const points = new Uint8Array(t.points.length);
  const edges = new Uint8Array(t.edges.length);
  let faces: number[] = [];
  if (mode === 'points') {
    for (const i of picked) points[i] = 1;
    t.edges.forEach(([a, b], e) => {
      if (points[a] && points[b]) edges[e] = 1;
    });
    // By the outline: a point inside a face can't be picked, and doesn't keep the face unlit.
    faces = storedWhere(t, (f) => {
      const all = pointsOfFace(t, f);
      return all.length > 0 && all.every((q) => points[q]);
    });
    if (active !== null) points[active] = 2;
  } else if (mode === 'edges') {
    for (const e of picked) edges[e] = 1;
    faces = storedWhere(t, (f) => {
      const all = edgesOfFace(t, f);
      return all.length > 0 && all.every((e) => edges[e]);
    });
    if (active !== null) edges[active] = 2;
  } else {
    faces = [...picked];
    for (const f of onePerFace(t, picked)) for (const e of edgesOfFace(t, f)) edges[e] = 1;
  }
  return { points, edges, faces, activeFace: mode === 'faces' ? active : null };
}

const rgb = (hex: number): [number, number, number] => {
  const c = new THREE.Color(hex);
  return [c.r, c.g, c.b];
};

/** What the overlay reads of a pick: EditSelection has it, and so has the pick as it is on a body that is dragged. */
export type ShownPick = Pick<EditSelection, 'picked' | 'active' | 'hiddenFaces' | 'isHidden'>;

export class EditOverlay {
  readonly group = new THREE.Group();
  private topology: Topology | null = null;
  private positions: THREE.BufferAttribute | null = null;
  private home: Float32Array | null = null;
  private points: THREE.Points | null = null;
  private pointsUnder: THREE.Points | null = null;
  private edges: THREE.LineSegments | null = null;
  /** Where each edge's stretches begin among those drawn, and the end of the last; an edge of a mesh has one. */
  private runs: Uint32Array = new Uint32Array(1);
  /** How many edges are drawn, the hidden ones left out. */
  private edgesShown = 0;
  /** The lines inside faces (Show Triangles). */
  private inner: THREE.LineSegments | null = null;
  /** A body's: the edges of the cuts in its part. */
  private cutRims: THREE.LineSegments | null = null;
  /** The hidden faces a body's lines inside faces were made for; undefined before they are first shown. */
  private innerFor: readonly number[] | undefined = undefined;
  private readonly innerMat = pulled(new THREE.LineBasicMaterial({ color: VIEW_COLOURS.point, transparent: true, opacity: 0.5 }));
  private fill: THREE.Mesh | null = null;
  private activeFill: THREE.Mesh | null = null;
  private hoverFill: THREE.Mesh | null = null;
  private hovered: number | null = null;
  private lastPick: ShownPick | null = null;
  private lastMode: ElementMode = 'points';
  private lastTriangles = false;
  /** The hidden faces the points' and edges' draw lists were made for (undefined: none made yet for this topology). */
  private drawnFor: readonly number[] | undefined = undefined;
  /** The faces filled and the active one as last shown, for a preview that cuts them anew. */
  private paint: { faces: readonly number[]; active: readonly number[] } = { faces: [], active: [] };
  private folded: Folded | null = null;
  /** The creases a drag is about to make. */
  private creases: THREE.LineSegments | null = null;
  private readonly creaseMat = pulled(new THREE.LineBasicMaterial({ color: VIEW_COLOURS.pointSelected }));
  /** Loop cut's hover: the loop that would be cut, in the active colour. */
  private cutLines: THREE.LineSegments | null = null;
  private readonly cutMat = pulled(new THREE.LineBasicMaterial({ color: VIEW_COLOURS.pointActive }));
  private readonly pointMat = pulled(new THREE.PointsMaterial({ size: POINT_PX, sizeAttenuation: false, vertexColors: true }));
  private readonly pointCaseMat = pulled(new THREE.PointsMaterial({ size: POINT_CASE_PX, sizeAttenuation: false, color: VIEW_COLOURS.cursorEdge }));
  private readonly edgeMat = pulled(new THREE.LineBasicMaterial({ vertexColors: true }));
  private readonly hoverFillMat = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.cursor,
    transparent: true,
    opacity: 0.16,
    depthWrite: false,
    side: THREE.DoubleSide,
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });
  private readonly fillMat = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.pointSelected,
    transparent: true,
    opacity: VIEW_COLOURS.faceSelectedAlpha,
    depthWrite: false,
    side: THREE.FrontSide,
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });
  private readonly activeFillMat = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.pointActive,
    transparent: true,
    opacity: VIEW_COLOURS.faceSelectedAlpha,
    depthWrite: false,
    side: THREE.FrontSide,
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });

  constructor(private readonly scene: ShipScene) {
    this.group.name = 'edit mode';
    // ShipScene.setDisplay tells the overlay groups it holds; show() takes the display as it is when it adds the group.
    this.group.userData.onDisplay = (s: DisplayState): void => this.setDepthTest(overlayDepthTest(s));
  }

  /** Whether the points, edges and filled faces hide behind the part's faces (solid), or draw over everything. */
  setDepthTest(on: boolean): void {
    for (const m of [this.pointMat, this.pointCaseMat, this.edgeMat, this.fillMat, this.activeFillMat, this.hoverFillMat, this.cutMat, this.creaseMat, this.innerMat]) {
      if (m.depthTest === on) continue;
      m.depthTest = on;
      m.needsUpdate = true;
    }
  }

  /** Whether the overlay hides behind the faces now (setDepthTest). */
  get depthTest(): boolean {
    return this.edgeMat.depthTest;
  }

  /** How many points and edges are drawn now, and the filled faces' triangles (read by the smoke test). */
  get drawn(): { points: number; edges: number; faces: number } {
    const pi = this.points?.geometry.index;
    const fill = this.fill?.geometry;
    return {
      points: this.points?.visible ? (pi ? pi.count : (this.topology?.points.length ?? 0)) : 0,
      edges: this.edges?.visible ? this.edgesShown : 0,
      faces: !fill ? 0 : (this.topology?.skin ? (this.fill!.visible ? fill.getAttribute('position').count : 0) : (fill.index?.count ?? 0)) / 3,
    };
  }

  /** Highlights the point, edge or face currently under the pointer (null: none); returns true when it changed. */
  setHover(index: number | null): boolean {
    if (index === this.hovered) return false;
    this.hovered = index;
    if (this.topology) this.show(this.topology, this.lastPick, this.lastMode, this.lastTriangles);
    return true;
  }

  /**
   * Draws topology `t` with pick `s` in select mode `mode`: points mode shows points and edges, edges mode edges, faces
   * mode edges and the picked faces' fill. The geometry is rebuilt only for a new topology.
   */
  show(t: Topology, s: ShownPick | null, mode: ElementMode, triangles = false): void {
    if (t !== this.topology) {
      this.hovered = null;
      this.build(t);
    }
    this.lastPick = s;
    this.lastMode = mode;
    this.lastTriangles = triangles;
    if (!this.group.parent) {
      this.scene.overlays.add(this.group);
      this.setDepthTest(overlayDepthTest(this.scene.display));
    }
    this.leaveOutHidden(t, s);
    if (triangles && t.skin) this.layInner(t, s);
    this.inner!.visible = triangles && (t.skin ? this.inner!.geometry.getAttribute('position').count > 0 : t.inner.length > 0);
    const paint = paintOf(t, s?.picked ?? [], s?.active ?? null, mode);
    const colours = [rgb(VIEW_COLOURS.gizmoDot), rgb(VIEW_COLOURS.pointSelected), rgb(VIEW_COLOURS.pointActive)] as const;
    const hoverColour = rgb(VIEW_COLOURS.cursor);

    // Points: shown in points mode only, with dark halo casing so they read clearly on both dark and light surfaces.
    const pc = this.points!.geometry.getAttribute('color') as THREE.BufferAttribute;
    const pa = pc.array as Float32Array;
    for (let i = 0; i < t.points.length; i++) {
      const c = mode === 'points' && this.hovered === i ? hoverColour : colours[paint.points[i]!]!;
      pa.set(c, 3 * i);
    }
    pc.needsUpdate = true;
    this.points!.visible = mode === 'points';
    this.pointsUnder!.visible = mode === 'points';

    const ec = this.edges!.geometry.getAttribute('color') as THREE.BufferAttribute;
    const ea = ec.array as Float32Array;
    const soft = rgb(VIEW_COLOURS.part);
    for (let e = 0; e < t.edges.length; e++) {
      const c = mode === 'edges' && this.hovered === e ? hoverColour : t.hard && !t.hard[e] && !paint.edges[e] ? soft : colours[paint.edges[e]!]!;
      for (let k = this.runs[e]!; k < this.runs[e + 1]!; k++) {
        ea.set(c, 6 * k);
        ea.set(c, 6 * k + 3);
      }
    }
    ec.needsUpdate = true;

    // Faces: the filled ones' triangles over the shared points; the active one, its whole face, again in the active colour.
    this.paint = {
      faces: s?.hiddenFaces.length ? paint.faces.filter((f) => !s.isHidden('faces', f)) : paint.faces,
      active: paint.activeFace === null ? [] : storedOfFace(t, paint.activeFace),
    };
    this.fillFaces();
    if (this.hoverFill) {
      const hoverFaces = mode === 'faces' && this.hovered !== null && !s?.isHidden('faces', this.hovered) ? storedOfFace(t, this.hovered) : [];
      if (t.skin) this.layFill(this.hoverFill, t.skin, hoverFaces);
      else {
        const idx: number[] = [];
        for (const f of hoverFaces) for (const c of t.corners[f] ?? []) idx.push(c[0], c[2], c[1]);
        this.hoverFill.geometry.setIndex(idx);
        this.hoverFill.visible = idx.length > 0;
      }
    }
  }

  /** The filled faces' triangles in the drawn winding (a, c, b), a folding face's as the drag cuts it. */
  private fillFaces(): void {
    const t = this.topology;
    if (!t || !this.fill || !this.activeFill) return;
    if (t.skin) {
      this.layFill(this.fill, t.skin, this.paint.faces);
      this.layFill(this.activeFill, t.skin, this.paint.active);
      return;
    }
    const cuts = new Map(this.folded?.cuts.flatMap((c) => c.stored.map((f) => [f, c] as const)) ?? []);
    const tris = (fs: readonly number[]): number[] => {
      const idx: number[] = [];
      const done = new Set<FoldCut>();
      for (const f of fs) {
        const cut = cuts.get(f);
        if (cut && done.has(cut)) continue;
        if (cut) done.add(cut);
        for (const c of cut ? cut.triangles : (t.corners[f] ?? [])) idx.push(c[0], c[2], c[1]);
      }
      return idx;
    };
    for (const [mesh, faces] of [[this.fill, this.paint.faces], [this.activeFill, this.paint.active]] as const) {
      const idx = tris(faces);
      mesh.geometry.setIndex(idx);
      mesh.visible = idx.length > 0;
    }
  }

  /** The triangles of a body's skin on areas `faces`, in the drawn winding. */
  private layFill(mesh: THREE.Mesh, skin: NonNullable<Topology['skin']>, faces: readonly number[]): void {
    const on = new Set(faces);
    const at: number[] = [];
    if (on.size) {
      const p = skin.positions;
      for (let k = 0; k < skin.face.length; k++) {
        if (on.has(skin.face[k]!)) for (const c of [0, 2, 1]) at.push(p[9 * k + 3 * c]!, p[9 * k + 3 * c + 1]!, p[9 * k + 3 * c + 2]!);
      }
    }
    mesh.geometry.dispose();
    mesh.geometry = segments(at);
    mesh.visible = at.length > 0;
  }

  /** A body's lines inside areas, made when they are first shown and again when others are hidden. */
  private layInner(t: Topology, s: ShownPick | null): void {
    const hidden = s?.hiddenFaces ?? [];
    if (this.innerFor !== undefined && (hidden === this.innerFor || (!hidden.length && !this.innerFor.length))) return;
    this.innerFor = hidden;
    this.inner!.geometry.dispose();
    this.inner!.geometry = segments(skinLines(t, (f) => s?.isHidden('faces', f) === true));
  }

  /**
   * The points and edges drawn: all of them but the points inside faces, and with pick `s`'s hidden ones left out too
   * (only remade when those change).
   */
  private leaveOutHidden(t: Topology, s: ShownPick | null): void {
    const hidden = s?.hiddenFaces ?? [];
    if (this.drawnFor !== undefined && (hidden === this.drawnFor || (!hidden.length && !this.drawnFor.length))) return;
    this.drawnFor = hidden;
    const pts: number[] = [];
    for (let i = 0; i < t.points.length; i++) if (s ? !s.isHidden('points', i) : !insideFace(t, i)) pts.push(i);
    const pointIdx = pts.length === t.points.length ? null : pts;
    this.points!.geometry.setIndex(pointIdx);
    this.pointsUnder!.geometry.setIndex(pointIdx);
    this.edgesShown = t.edges.length;
    if (!s || !hidden.length) {
      this.edges!.geometry.setIndex(null);
      this.inner!.geometry.setIndex(null);
      return;
    }
    const ends: number[] = [];
    this.edgesShown = 0;
    for (let e = 0; e < t.edges.length; e++) {
      if (s.isHidden('edges', e)) continue;
      this.edgesShown++;
      for (let k = this.runs[e]!; k < this.runs[e + 1]!; k++) ends.push(2 * k, 2 * k + 1);
    }
    this.edges!.geometry.setIndex(ends);
    if (t.skin) return;
    // A line inside a face goes with it: it stays while it is a side of a shown face's triangle.
    const side = (a: number, b: number): number => Math.min(a, b) * t.points.length + Math.max(a, b);
    const shown = new Set<number>();
    t.corners.forEach((tris, f) => {
      if (!s.isHidden('faces', f)) for (const c of tris) for (let k = 0; k < 3; k++) shown.add(side(c[k]!, c[(k + 1) % 3]!));
    });
    const within: number[] = [];
    t.inner.forEach(([a, b], i) => {
      if (shown.has(side(a, b))) within.push(2 * i, 2 * i + 1);
    });
    this.inner!.geometry.setIndex(within);
  }

  /**
   * Draws the points at `p` (3 numbers a welded point) while a preview runs, with the faces `folded` cut anew and their
   * creases; null puts them back.
   */
  setPositions(p: Float32Array | null, folded: Folded | null = null): void {
    const attr = this.positions;
    // A body is drawn moved as another topology (show), so nothing of this one is.
    if (!attr || !this.home || this.topology?.skin) return;
    const src = p && p.length === this.home.length ? p : this.home;
    (attr.array as Float32Array).set(src);
    attr.needsUpdate = true;
    const ep = this.edges?.geometry.getAttribute('position') as THREE.BufferAttribute | undefined;
    if (ep && this.topology) {
      const a = ep.array as Float32Array;
      this.topology.edges.forEach(([x, y], e) => {
        a.set(src.subarray(3 * x, 3 * x + 3), 6 * e);
        a.set(src.subarray(3 * y, 3 * y + 3), 6 * e + 3);
      });
      ep.needsUpdate = true;
    }
    const ip = this.inner?.geometry.getAttribute('position') as THREE.BufferAttribute | undefined;
    if (ip && this.topology) {
      const a = ip.array as Float32Array;
      this.topology.inner.forEach(([x, y], i) => {
        a.set(src.subarray(3 * x, 3 * x + 3), 6 * i);
        a.set(src.subarray(3 * y, 3 * y + 3), 6 * i + 3);
      });
      ip.needsUpdate = true;
    }
    if (folded?.cuts.length || this.folded) {
      this.folded = folded;
      this.fillFaces();
    }
    this.drawCreases(folded?.creases ?? [], src);
    for (const o of [this.pointsUnder, this.points, this.edges, this.inner, this.fill, this.activeFill, this.hoverFill]) o?.geometry.computeBoundingSphere();
  }

  private drawCreases(creases: Folded['creases'], at: Float32Array): void {
    if (this.creases) {
      this.group.remove(this.creases);
      this.creases.geometry.dispose();
      this.creases = null;
    }
    if (!creases.length) return;
    const p = new Float32Array(creases.length * 6);
    creases.forEach(([a, b], i) => {
      p.set(at.subarray(3 * a, 3 * a + 3), 6 * i);
      p.set(at.subarray(3 * b, 3 * b + 3), 6 * i + 3);
    });
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(p, 3));
    this.creases = new THREE.LineSegments(g, this.creaseMat);
    this.creases.renderOrder = LINE_ORDER;
    this.creases.frustumCulled = false;
    this.group.add(this.creases);
  }

  /** Draws loop cut's hover, each line a segment of the loop that would be cut; null draws none. */
  cuts(lines: readonly (readonly [api.Vec3, api.Vec3])[] | null): void {
    if (this.cutLines) {
      this.group.remove(this.cutLines);
      this.cutLines.geometry.dispose();
      this.cutLines = null;
    }
    if (!lines?.length) return;
    const g = new THREE.BufferGeometry();
    const p = new Float32Array(lines.length * 6);
    lines.forEach(([a, b], i) => {
      p.set(a, 6 * i);
      p.set(b, 6 * i + 3);
    });
    g.setAttribute('position', new THREE.BufferAttribute(p, 3));
    this.cutLines = new THREE.LineSegments(g, this.cutMat);
    this.cutLines.renderOrder = LINE_ORDER;
    this.cutLines.frustumCulled = false;
    this.group.add(this.cutLines);
  }

  clear(): void {
    this.hovered = null;
    this.lastPick = null;
    this.cuts(null);
    this.drawCreases([], new Float32Array(0));
    this.folded = null;
    this.dropGeometry();
    this.group.removeFromParent();
    this.topology = null;
  }

  dispose(): void {
    this.clear();
    this.pointMat.dispose();
    this.pointCaseMat.dispose();
    this.edgeMat.dispose();
    this.fillMat.dispose();
    this.activeFillMat.dispose();
    this.hoverFillMat.dispose();
    this.cutMat.dispose();
    this.creaseMat.dispose();
    this.innerMat.dispose();
  }

  private build(t: Topology): void {
    this.dropGeometry();
    this.drawCreases([], new Float32Array(0));
    this.folded = null;
    this.topology = t;
    this.drawnFor = undefined;
    const pos = new Float32Array(t.points.length * 3);
    t.points.forEach((p, i) => pos.set(p, 3 * i));
    this.home = pos.slice();
    const shared = (this.positions = new THREE.BufferAttribute(pos, 3));

    const pg = new THREE.BufferGeometry();
    pg.setAttribute('position', shared);
    pg.setAttribute('color', new THREE.BufferAttribute(new Float32Array(t.points.length * 3), 3));
    this.points = new THREE.Points(pg, this.pointMat);
    const pug = new THREE.BufferGeometry();
    pug.setAttribute('position', shared);
    this.pointsUnder = new THREE.Points(pug, this.pointCaseMat);

    // Each edge's two ends get their own colour, so the lines aren't indexed into the shared points.
    this.runs = new Uint32Array(t.edges.length + 1);
    t.edges.forEach((_, e) => (this.runs[e + 1] = this.runs[e]! + (t.curves ? Math.max(0, t.curves[e]!.length - 1) : 1)));
    const eg = new THREE.BufferGeometry();
    const ep = new Float32Array(this.runs[t.edges.length]! * 6);
    t.edges.forEach(([a, b], e) => {
      const c = t.curves?.[e] ?? [t.points[a]!, t.points[b]!];
      for (let k = 1; k < c.length; k++) {
        ep.set(c[k - 1]!, 6 * (this.runs[e]! + k - 1));
        ep.set(c[k]!, 6 * (this.runs[e]! + k - 1) + 3);
      }
    });
    eg.setAttribute('position', new THREE.BufferAttribute(ep, 3));
    eg.setAttribute('color', new THREE.BufferAttribute(new Float32Array(ep.length), 3));
    this.edges = new THREE.LineSegments(eg, this.edgeMat);

    const ig = new THREE.BufferGeometry();
    const ip = new Float32Array(t.inner.length * 6);
    t.inner.forEach(([a, b], i) => {
      ip.set(t.points[a]!, 6 * i);
      ip.set(t.points[b]!, 6 * i + 3);
    });
    ig.setAttribute('position', new THREE.BufferAttribute(ip, 3));
    this.inner = new THREE.LineSegments(ig, this.innerMat);
    this.innerFor = undefined;
    if (t.cuts?.length) this.cutRims = new THREE.LineSegments(segments(t.cuts.flatMap(({ a, b }) => [...a, ...b])), this.innerMat);

    const fg = new THREE.BufferGeometry();
    fg.setAttribute('position', shared);
    this.fill = new THREE.Mesh(fg, this.fillMat);
    const ag = new THREE.BufferGeometry();
    ag.setAttribute('position', shared);
    this.activeFill = new THREE.Mesh(ag, this.activeFillMat);
    const hg = new THREE.BufferGeometry();
    hg.setAttribute('position', shared);
    this.hoverFill = new THREE.Mesh(hg, this.hoverFillMat);
    this.hoverFill.visible = false;

    this.fill.renderOrder = FILL_ORDER;
    this.activeFill.renderOrder = FILL_ORDER;
    this.hoverFill.renderOrder = FILL_ORDER;
    this.edges.renderOrder = LINE_ORDER;
    this.inner.renderOrder = LINE_ORDER;
    this.pointsUnder.renderOrder = LINE_ORDER;
    this.points.renderOrder = LINE_ORDER + 1;
    for (const o of [this.fill, this.activeFill, this.hoverFill, this.inner, this.cutRims, this.edges, this.pointsUnder, this.points]) {
      if (!o) continue;
      if (o === this.cutRims) o.renderOrder = LINE_ORDER;
      o.frustumCulled = false;
      this.group.add(o);
    }
  }

  private dropGeometry(): void {
    for (const o of [this.pointsUnder, this.points, this.edges, this.inner, this.cutRims, this.fill, this.activeFill, this.hoverFill]) {
      if (!o) continue;
      this.group.remove(o);
      o.geometry.dispose();
    }
    this.pointsUnder = this.points = this.edges = this.inner = this.cutRims = null;
    this.fill = this.activeFill = this.hoverFill = null;
    this.positions = this.home = null;
  }
}

/** Places three numbers each, two a line or three a triangle, as a geometry of their own. */
function segments(at: ArrayLike<number>): THREE.BufferGeometry {
  return new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(Float32Array.from(at), 3));
}
