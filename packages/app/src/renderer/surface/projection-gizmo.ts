// SPDX-License-Identifier: MIT
// The projection gizmo (Surface B Task 5, design 2026-12-14 §5.2): U › Plane, Cylinder, Sphere or Box places the game's
// projection by hand in the 3D view. The gizmo shows the transform gizmo's handles at the projection's center
// (view/handles.ts: arrows move it along an axis, rings turn it, the outer circle sizes it) and the projection's shape
// round the faces: the plane's outline in the image's own shape (Box: one a side, three), the cylinder's two end circles, the sphere's
// three great circles. The previews are core's projectUV run on the page (uv-transform.ts previewEdit). The
// projection is applied as it is chosen (one projectUV, as Blender's projections and 3ds Max's UVW Map apply at once),
// and each drag's release makes that step again (the host's amend), so the whole placing is one undo step. While a drag
// runs, the faces show the texture where the projection would put it, in the 3D view (ShipScene's state preview of the
// part as the previewed design draws it, design §5.5) and in the UV editor when it is open; nothing is edited until the
// release. Esc during a drag puts the drag back; Enter or a click away from the handles keeps the projection; Esc
// otherwise takes it back (its step undone). Projections by hand slide the UVs over the image (keepLook false, the
// ledger's ruling).
//
// A picture is never tiled (pre-flight ruling R29, provisional, kept in one place here: pictureMinSize): on faces
// showing a picture the size handle stops where the faces would run past it, and the status line says so. The game's
// projections are core's ports (texture/game-projections.ts, AuScTri::TextureCylindrical and the rest,
// OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:737-825), placed by handFrame's axes.
//
// Prior art: 3ds Max's UVW Map gizmo (planar, cylindrical, spherical, box; its own move, turn and size handles) and
// Blender's UV Project gizmos. Pitfalls kept off: an edit per pointer move (the preview edits nothing; only a release
// sends, one after another), and a drag past the picture tiling it.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { WorkspaceContext } from '../workspaces';
import { reportRefusal } from '../workspaces';
import { HANDLE_PX, HandleGizmo, handleAt, layoutHandles, type HandleHit, type HandleTool } from '../view/handles';
import { VIEW_COLOURS } from '../theme';
import { letGo, previewEdit } from './uv-transform';
import { questions } from '../../shared/questions';
import { hasPicture } from './palette-pictures';
import { linkedEdits, linkedParts } from './linked-paint';
import { pickedBox, pickedMeshes, pickedSlots } from './picked-meshes';
import type { DrawArrays, UvUnit } from '@drydock-soh/core-rs';
import { noAnswer } from '../core-log';

type Px = readonly [number, number];
type V3 = [number, number, number];
export type ProjectionKind = api.HandProjection['kind'];

const dot = (a: readonly number[], b: readonly number[]): number => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!;
const cross = (a: readonly number[], b: readonly number[]): V3 => [a[1]! * b[2]! - a[2]! * b[1]!, a[2]! * b[0]! - a[0]! * b[2]!, a[0]! * b[1]! - a[1]! * b[0]!];
const unit = (a: readonly number[]): V3 => {
  const l = Math.hypot(a[0]!, a[1]!, a[2]!) || 1;
  return [a[0]! / l, a[1]! / l, a[2]! / l];
};
const add = (a: readonly number[], b: readonly number[], k = 1): V3 => [a[0]! + b[0]! * k, a[1]! + b[1]! * k, a[2]! + b[2]! * k];

/** A projection's frame as core's handFrame works it out: Z its axis, Y its up made square to Z, X = Y x Z. */
export function frameOf(axis: readonly number[], up?: readonly number[]): { X: V3; Y: V3; Z: V3 } {
  const Z = unit(axis);
  const u0 = up ?? (Math.abs(Z[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1]);
  const Y = unit(add(u0, Z, -dot(u0, Z)));
  return { X: cross(Y, Z), Y, Z };
}

/** Every corner position of the picked meshes. */
function pointsOf(units: readonly UvUnit[]): V3[] {
  const out: V3[] = [];
  for (const u of units) for (let i = 0; i < u.pos.length; i += 3) out.push([u.pos[i]!, u.pos[i + 1]!, u.pos[i + 2]!]);
  return out;
}

/** Every corner position of the picked faces, in the state each names. */
export const facePoints = (d: api.Design, faces: readonly api.UvSelection[]): V3[] => pointsOf(pickedMeshes(d, faces));

/** The faces' area-weighted normal, or null when they cancel out. */
function meanNormal(units: readonly UvUnit[]): V3 | null {
  let n: V3 = [0, 0, 0];
  for (const { pos } of units) for (let i = 0; i < pos.length; i += 9) {
    const a: V3 = [pos[i]!, pos[i + 1]!, pos[i + 2]!], b: V3 = [pos[i + 3]!, pos[i + 4]!, pos[i + 5]!], c: V3 = [pos[i + 6]!, pos[i + 7]!, pos[i + 8]!];
    n = add(n, cross(add(b, a, -1), add(c, a, -1)));
  }
  return Math.hypot(...n) > 1e-9 ? unit(n) : null;
}

/** How far `pts` spread along `dir`. */
const extentAlong = (pts: readonly V3[], dir: readonly number[]): number => {
  let lo = Infinity, hi = -Infinity;
  for (const p of pts) {
    const t = dot(p, dir);
    lo = Math.min(lo, t);
    hi = Math.max(hi, t);
  }
  return pts.length ? hi - lo : 0;
};

/** One repeat of a plane or box projection on an image `aspect` times as wide as it is high, [across, up] in feet: a size given as a number is its width (core's rule), a pair is both. */
export const repeatFt = (size: api.HandProjection['size'], aspect: number): readonly [number, number] => (typeof size === 'number' ? [size, size / aspect] : size);

/**
 * The shapes (width over height) of the images the picked faces show: a picture's own or its rect on a sheet, a library
 * texture's real one; the first face's first, each once. An effect's frame is laid the same feet both ways: 1.
 */
export function imageShapes(d: api.Design, c: api.Companion, faces: readonly api.UvSelection[], layer: api.UvLayer): number[] {
  if (layer !== 'base') return [1];
  try {
    const out = new Set(api.faceTextures(d, c, faces).map((t) => t.size[0] / t.size[1]));
    // As the game draws it, index 15 shows slot 14.
    for (const slot of new Set([...pickedSlots(pickedMeshes(d, faces))].map((s) => Math.min(s, 14)))) if (!hasPicture(d, slot)) {
      const [w, h] = api.imageSizeOf(d, slot);
      out.add(w / h);
    }
    return out.size ? [...out] : [1];
  } catch (err) {
    noAnswer("the picked images' shapes", err);
    return [1];
  }
}

/**
 * Where a projection of `kind` starts on the faces: centered on their bounds; a plane or box facing their mean normal
 * (up the design's up, as handFrame picks it), a cylinder along their longest spread, a sphere's poles up; sized so the
 * faces take one repeat of the image in its own shape (a plane or box), a cylinder's length, a sphere once round.
 */
export function startProjection(kind: ProjectionKind, d: api.Design, faces: readonly api.UvSelection[], aspects: readonly number[] = [1]): api.HandProjection {
  const units = pickedMeshes(d, faces);
  const pts = pointsOf(units);
  const box = pickedBox(units);
  const center: V3 = box ? [(box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, (box.min[2] + box.max[2]) / 2] : [0, 0, 0];
  const spread = box ? [box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]] : [1, 1, 1];
  let axis: V3;
  if (kind === 'cylinder') {
    const k = [0, 1, 2].reduce((b, j) => (spread[j]! > spread[b]! ? j : b), 0);
    axis = [0, 0, 0];
    axis[k] = 1;
  } else if (kind === 'sphere') axis = [0, 0, 1];
  else axis = meanNormal(units) ?? [0, 0, 1];
  const f = frameOf(axis);
  const p0 = { kind, center, axis, up: f.Y };
  return { ...p0, size: kind === 'sphere' ? 1 : Math.max(1e-3, ...pictureMinSize(p0 as never, pts, aspects)) };
}

/**
 * Ruling R29 (provisional, the owner may lift it; one place): the smallest size at which a projection keeps `pts`
 * inside one repeat, so faces on a picture never run past it. Plane: the width of the smallest repeat of the image's
 * shape that covers their spread across the plane and up it (the widest of the shapes picked); Box: the same over every side; Cylinder: its length along the axis (round it, one repeat always fits once round);
 * Sphere: its size is repeats round, and one always fits. Answered as one number, in the projection's size unit (a
 * sphere's as the most repeats, 1).
 */
export function pictureMinSize(p: Pick<api.HandProjection, 'kind' | 'axis' | 'up'>, pts: readonly V3[], aspects: readonly number[] = [1]): [number] {
  const { X, Y, Z } = frameOf(p.axis, p.up);
  const tallest = Math.max(...aspects);
  /** The repeat's width that covers `across` and, at its height, `up`. */
  const cover = (across: number, up: number): number => Math.max(across, up * tallest);
  if (p.kind === 'plane') return [cover(extentAlong(pts, X), extentAlong(pts, Y))];
  // A box's sides, as core projects them: X across and Y up on the two the axis faces, and the other four with Z up.
  if (p.kind === 'box') return [Math.max(cover(extentAlong(pts, X), extentAlong(pts, Y)), cover(Math.max(extentAlong(pts, X), extentAlong(pts, Y)), extentAlong(pts, Z)))];
  if (p.kind === 'cylinder') return [extentAlong(pts, Z)];
  return [1];
}

/** Size `size` of `p` kept inside the picture rule: at least pictureMinSize's (a sphere at most one repeat round). */
export function pictureStop(p: api.HandProjection, pts: readonly V3[], aspects: readonly number[] = [1]): { size: api.HandProjection['size']; stopped: boolean } {
  // A pair keeps its own proportion, whatever the image's: the smallest of it that covers the faces.
  if (typeof p.size !== 'number' && (p.kind === 'plane' || p.kind === 'box')) {
    const [w, h] = p.size;
    const [least] = pictureMinSize(p, pts, [w / h]);
    return w < least - 1e-9 ? { size: [least, (least * h) / w], stopped: true } : { size: p.size, stopped: false };
  }
  const want = typeof p.size === 'number' ? p.size : p.size[0];
  const [min] = pictureMinSize(p, pts, aspects);
  if (p.kind === 'sphere') return want > min ? { size: min, stopped: true } : { size: want, stopped: false };
  return want < min - 1e-9 ? { size: min, stopped: true } : { size: want, stopped: false };
}

/** What the gizmo reads of the view and the page: the WorkspaceContext's, or a test's stand-ins. */
export interface ProjectionGizmoOptions {
  /** The UV editor's preview: the design as the projection would leave it, null to show the design again. */
  preview?(d: api.Design | null): void;
  /** Same in all states (the UV editor's switch). */
  allStates?(): boolean;
  /**
   * The 3D view's live preview (design §5.5: dragging re-projects live): part `part` drawn as `d` would leave it, its
   * faces with their textures on the previewed UVs; null puts the part's own drawing back. ShipScene's state preview by
   * default (setStatePreview with the part as questions.drawPart gives it), which hides the part's own drawing while it shows.
   */
  scenePreview?(part: number, d: api.Design | null): void;
  /**
   * Runs `fn` at the next frame and answers the call that cancels it (a test's stand-in for requestAnimationFrame). Moves
   * that come before it runs are previewed once, at the last position. Without one the gizmo uses the window's frame, or
   * previews at once where there is no window.
   */
  schedule?(fn: () => void): () => void;
}

interface Drag {
  hit: { tool: HandleTool; axis: HandleHit };
  from: Px;
  start: api.HandProjection;
}

/** The gizmo's session: one projection placed by hand, from start() to its putting away. */
export class ProjectionGizmo {
  readonly group = new THREE.Group();
  private readonly handles: Record<'move' | 'rotate' | 'scale', HandleGizmo> = { move: new HandleGizmo(), rotate: new HandleGizmo(), scale: new HandleGizmo() };
  private readonly shape = new THREE.Group();
  private readonly lineMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.uvIslandEdge, depthTest: false, transparent: true });
  private kind: ProjectionKind | null = null;
  private faces: readonly api.UvSelection[] = [];
  private layer: api.UvLayer = 'base';
  private p: api.HandProjection | null = null;
  private pts: V3[] = [];
  /** The shapes of the images the faces show, the first face's first: the one the outline has. */
  private aspects: readonly number[] = [1];
  private picture = false;
  /** The faces show a picture alone on its slot, which repeats past its edge (no stop; a status line says so). */
  private tiles = false;
  private drag: Drag | null = null;
  /**
   * Each session's step: the version its reply gave, so each later release of that session makes it again (review N1:
   * by session, so a send still in flight for an earlier session never amends a later session's step, nor the reverse).
   */
  private readonly versions = new Map<number, number | null>();
  private offs: (() => void)[] = [];
  /** The parts the 3D view previews now. */
  private previewed = new Set<number>();
  /** The session's steps run one after another (review M3): a quick second release waits for the first's reply. */
  private queue: Promise<unknown> = Promise.resolve();
  /** The session's number: each send goes to its own session's step. */
  private session = 0;
  /** How many previews the session drew: one per frame of a drag. */
  previews = 0;
  /** Cancels the preview waiting for the next frame, or null when none waits. */
  private cancelFrame: (() => void) | null = null;

  constructor(private readonly ctx: WorkspaceContext, private readonly o: ProjectionGizmoOptions = {}) {
    this.group.name = 'projection gizmo';
    this.group.visible = false;
    this.shape.renderOrder = 5;
    this.group.add(this.shape, this.handles.move.group, this.handles.rotate.group, this.handles.scale.group);
  }

  /** Whether a session runs. */
  get active(): boolean {
    return this.kind !== null;
  }

  /** The projection placed now, or null. */
  get projection(): api.HandProjection | null {
    return this.p ? structuredClone(this.p) as api.HandProjection : null;
  }

  /** How many plane outlines show: one for Plane, three for Box, none for the round ones. */
  get planes(): number {
    return this.shape.children.filter((c) => c.userData.plane === true && c.visible).length;
  }

  /** Starts placing a `kind` projection on `faces` on `layer`. */
  start(kind: ProjectionKind, faces: readonly api.UvSelection[], layer: api.UvLayer): void {
    this.cancel();
    if (!faces.length) return this.ctx.status(TEXT.surface.uv.noFaces);
    const h = this.ctx.session.host;
    this.kind = kind;
    this.faces = faces;
    this.layer = layer;
    this.pts = facePoints(h.design, faces);
    this.aspects = imageShapes(h.design, h.companion, faces, layer);
    this.p = startProjection(kind, h.design, faces, this.aspects);
    this.session++;
    this.previews = 0;
    try {
      const ts = layer === 'base' ? api.faceTextures(h.design, h.companion, faces) : [];
      // Held inside: a picture on a shared sheet. A picture alone on its slot repeats past its edge (the owner's R29 ruling).
      this.picture = ts.some((t) => t.picture && t.held);
      this.tiles = !this.picture && ts.some((t) => t.picture && !t.held);
    } catch (err) {
      noAnswer("the picked faces' textures", err);
      this.picture = false;
      this.tiles = false;
    }
    this.ctx.view.scene.overlays.add(this.group);
    this.group.visible = true;
    this.listen();
    this.draw();
    // Applied as chosen (review I2, as Blender's projections and 3ds Max's UVW Map are): the drags adjust that step.
    this.enqueue();
    this.ctx.status(TEXT.surface.uv.projection.start(TEXT.surface.uv.projection.kinds[kind]));
  }

  /** Waits for the session's steps sent so far. */
  settled(): Promise<void> {
    return this.queue.then(() => undefined);
  }

  private enqueue(): Promise<boolean> {
    // The edit as placed now, for this session: a later keep or revert can't change what was sent.
    const e = this.edit();
    const label = TEXT.surface.uv.projection.step(TEXT.surface.uv.projection.kinds[this.kind!]);
    const session = this.session;
    const h = this.ctx.session.host;
    const run = this.queue.then(() => this.commit(h, e, label, session));
    this.queue = run.catch(() => false);
    return run;
  }

  // ---------------------------------------------------------------- the pointer and keys

  /** The handle under `px`: the outer circle (size), a ring (turn), an arrow (move); null for none. */
  hitAt(px: Px): Drag['hit'] | null {
    if (!this.p) return null;
    const l = this.layout();
    const s = handleAt('scale', px, l);
    if (s === 'even') return { tool: 'scale', axis: 'even' };
    const r = handleAt('rotate', px, l);
    if (r !== null) return { tool: 'rotate', axis: r };
    const m = handleAt('move', px, l);
    return m === null ? null : { tool: 'move', axis: m };
  }

  /** A press at `px`: on a handle it starts a drag (true); elsewhere it is the view's. */
  press(px: Px): boolean {
    const hit = this.hitAt(px);
    if (!hit || !this.p) return false;
    this.drag = { hit, from: px, start: structuredClone(this.p) as api.HandProjection };
    return true;
  }

  /** The pointer at `px` during a drag: the projection follows and is previewed (no edit). True while dragging. */
  move(px: Px): boolean {
    const g = this.drag;
    if (!g || !this.p) return false;
    this.p = this.stopped(this.dragged(g, px));
    this.queuePreview();
    this.draw();
    return true;
  }

  /** How many sessions' steps are kept to amend or take back: a session's goes when it ends and its sends are answered. */
  get keptSteps(): number {
    return this.versions.size;
  }

  /** The release: the session's step made again with the projection as placed now (amend). */
  release(): Promise<boolean> {
    const g = this.drag;
    this.drag = null;
    if (!g || !this.p) return Promise.resolve(false);
    // A last move still waiting for its frame is drawn now, so the faces show what is being committed until the reply.
    if (this.cancelFrame) {
      this.cancelFrame();
      this.cancelFrame = null;
      this.preview();
    }
    return this.enqueue();
  }

  /**
   * Esc during a drag puts the drag back. Otherwise Esc takes the projection back (the session's step undone, when it
   * is still the last one) and Enter keeps it; either ends the session. True when the key was the gizmo's.
   */
  key(e: { code: string; preventDefault?(): void }): boolean {
    if (!this.active) return false;
    if (e.code === 'Escape') {
      e.preventDefault?.();
      if (this.drag) {
        this.p = this.drag.start;
        this.drag = null;
        this.unpreview();
        this.draw();
        this.ctx.status(TEXT.surface.uv.projection.cancelled);
      } else void this.revert();
      return true;
    }
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      e.preventDefault?.();
      this.keep();
      return true;
    }
    return false;
  }

  /** Enter or a click away from the handles: the projection stays as applied, and the gizmo goes. */
  keep(): void {
    if (!this.active) return;
    this.cancel();
    this.ctx.status(TEXT.surface.uv.projection.kept);
  }

  /** Esc: the session's step taken back (once its sends are answered, and only while it is still the last step), the gizmo gone. */
  async revert(): Promise<void> {
    const session = this.session;
    // The design it was placed on: another can open while the sends are answered.
    const host = this.ctx.session.host;
    this.cancel(true);
    await this.queue;
    const version = this.versions.get(session) ?? null;
    this.versions.delete(session);
    if (host !== this.ctx.session.host) return;
    const h = host as unknown as { lastStepVersion?: number | null; lastVersion: number | null; undo(): Promise<unknown> };
    const top = h.lastStepVersion !== undefined ? h.lastStepVersion : h.lastVersion;
    if (version === null) return this.ctx.status(TEXT.surface.uv.projection.cancelledNone);
    // Only the session's own step, and only while it is still the last one (review N2: say which happened).
    if (top !== version) return this.ctx.status(TEXT.surface.uv.projection.notReverted);
    await h.undo();
    this.ctx.status(TEXT.surface.uv.projection.reverted);
  }

  /** Puts the gizmo away (a step made stays: undo takes it back). `keepStep`: the caller still needs the session's step (revert). */
  cancel(keepStep = false): void {
    const session = this.session;
    if (!keepStep) {
      const drop = (): void => void this.versions.delete(session);
      this.queue.then(drop, drop);
    }
    this.unpreview();
    this.drag = null;
    this.kind = null;
    this.p = null;
    for (const off of this.offs.splice(0)) off();
    this.group.visible = false;
    if (!this.group.parent) return;
    this.group.removeFromParent();
    this.ctx.view.viewport.invalidate();
  }

  dispose(): void {
    this.cancel();
    for (const h of Object.values(this.handles)) h.dispose();
    this.clearShape();
    this.lineMat.dispose();
  }

  // ---------------------------------------------------------------- the work

  private ftPerPx(): number {
    const v = this.ctx.view.viewport as unknown as { feetPerPixelAt?(p: api.Vec3): number };
    return v.feetPerPixelAt ? v.feetPerPixelAt(this.p!.center) : 0.01;
  }

  private layout() {
    const f = frameOf(this.p!.axis, this.p!.up);
    return layoutHandles(this.p!.center, (q) => this.ctx.view.viewport.project(q), this.ftPerPx(), [f.X, f.Y, f.Z]);
  }

  /** The projection drag `g` leaves with the pointer at `px`. */
  private dragged(g: Drag, px: Px): api.HandProjection {
    const s = g.start;
    const f = frameOf(s.axis, s.up);
    const axes = [f.X, f.Y, f.Z];
    const l = layoutHandles(s.center, (q) => this.ctx.view.viewport.project(q), this.ftPerPx(), axes as never);
    const c = l.pivotPx;
    if (g.hit.tool === 'move' && typeof g.hit.axis === 'number') {
      const a = g.hit.axis;
      const e = l.ends[a]!;
      const sx = e[0] - c[0], sy = e[1] - c[1];
      const l2 = sx * sx + sy * sy;
      if (l2 < 1) return s;
      const t = (((px[0] - g.from[0]) * sx + (px[1] - g.from[1]) * sy) / l2) * HANDLE_PX * this.ftPerPx();
      return { ...s, center: add(s.center, axes[a]!, t) };
    }
    if (g.hit.tool === 'rotate' && typeof g.hit.axis === 'number') {
      const a = g.hit.axis;
      const a0 = Math.atan2(g.from[1] - c[1], g.from[0] - c[0]);
      const a1 = Math.atan2(px[1] - c[1], px[0] - c[0]);
      // Screen y runs down: the turn on screen is clockwise for a positive angle; which way round the axis that is
      // depends on whether the axis faces the viewer (its two square axes' screen turn).
      const u = this.ctx.view.viewport.project(add(s.center, axes[(a + 1) % 3]!));
      const v = this.ctx.view.viewport.project(add(s.center, axes[(a + 2) % 3]!));
      const handed = (u[0] - c[0]) * (v[1] - c[1]) - (u[1] - c[1]) * (v[0] - c[0]) >= 0 ? 1 : -1;
      const th = (a1 - a0) * handed;
      const k = axes[a]!;
      const turn = (w: V3): V3 => {
        // Rodrigues' turn of w about unit k by th.
        const cs = Math.cos(th), sn = Math.sin(th);
        const kxw = cross(k, w);
        const kw = dot(k, w);
        return [w[0] * cs + kxw[0] * sn + k[0] * kw * (1 - cs), w[1] * cs + kxw[1] * sn + k[1] * kw * (1 - cs), w[2] * cs + kxw[2] * sn + k[2] * kw * (1 - cs)];
      };
      return { ...s, axis: turn(f.Z), up: turn(f.Y) };
    }
    // The outer circle: the size by how far the pointer is from the center now against at the press.
    const r0 = Math.hypot(g.from[0] - c[0], g.from[1] - c[1]);
    const r1 = Math.hypot(px[0] - c[0], px[1] - c[1]);
    const k = r0 > 1 ? r1 / r0 : 1;
    // A pair keeps its proportion (a cylinder's first number is its repeats round, which a size drag leaves).
    if (typeof s.size !== 'number') return { ...s, size: [s.kind === 'cylinder' ? s.size[0] : Math.max(1e-3, s.size[0] * k), Math.max(1e-3, s.size[1] * k)] };
    // A sphere's size is repeats round: a larger circle, a larger texture, fewer repeats (a whole number, at least 1).
    const size = s.kind === 'sphere' ? Math.max(1, Math.round(s.size / Math.max(k, 1e-6))) : Math.max(1e-3, s.size * k);
    return { ...s, size };
  }

  /** `p` kept inside the picture rule on a picture's faces (R29): the size stops where the faces would leave it. */
  private stopped(p: api.HandProjection): api.HandProjection {
    if (!this.picture) {
      // Alone on its slot: no stop, and the status line says the picture repeats from here on.
      if (this.tiles && pictureStop(p, this.pts, this.aspects).stopped) this.ctx.status(TEXT.surface.uv.projection.repeats);
      return p;
    }
    const stop = pictureStop(p, this.pts, this.aspects);
    if (!stop.stopped) return p;
    this.ctx.status(TEXT.surface.uv.projection.atEdge);
    return { ...p, size: stop.size };
  }

  private edit(): api.Edit {
    return api.projectUV(this.faces, this.p!, { layer: this.layer, ...(this.o.allStates?.() ? { allStates: true } : {}) });
  }

  /** The preview of the projection as it stands at the next frame: moves in between are previewed once, at the last place. */
  private queuePreview(): void {
    if (this.cancelFrame) return;
    const run = (): void => {
      this.cancelFrame = null;
      if (this.drag) this.preview();
    };
    const schedule = this.o.schedule ?? (typeof requestAnimationFrame === 'function' ? (fn: () => void) => {
      const id = requestAnimationFrame(fn);
      return () => cancelAnimationFrame(id);
    } : null);
    if (!schedule) return run();
    let ran = false;
    const cancel = schedule(() => {
      ran = true;
      run();
    });
    if (!ran) this.cancelFrame = cancel;
  }

  /** The faces as the projection would leave them, on the page, with no edit. */
  private preview(): void {
    this.previews++;
    const h = this.ctx.session.host;
    const r = previewEdit(h.design, h.companion, linkedEdits(h.companion, [this.edit()]));
    this.o.preview?.('design' in r ? r.design : null);
    if (!('design' in r)) {
      // Refused mid-drag: the 3D view's preview goes as the UV editor's does (review N5).
      for (const part of this.previewed) this.scenePreview(part, null);
      this.previewed.clear();
      this.ctx.view.viewport.invalidate();
      return this.ctx.status(r.refused, 'problem');
    }
    for (const part of linkedParts(h.companion, this.faces.map((x) => x.part))) {
      this.scenePreview(part, r.design);
      this.previewed.add(part);
    }
    // Both previews have read it: a drag leaves none of its designs behind.
    letGo(r.design, h.design);
    this.ctx.view.viewport.invalidate();
  }

  /** The 3D view's preview of `part` as `d` would leave it (null: its own drawing back). */
  private scenePreview(part: number, d: api.Design | null): void {
    if (this.o.scenePreview) return this.o.scenePreview(part, d);
    const scene = this.ctx.view.scene as unknown as { setStatePreview?(id: number, shown: DrawArrays | null, owner?: string): void };
    if (scene.setStatePreview) scene.setStatePreview(part, d ? questions.drawPart({ design: d, companion: this.ctx.session.host.companion }, part) : null, 'projection');
  }

  /** Every preview put away: the UV editor's and the 3D view's. */
  private unpreview(): void {
    this.cancelFrame?.();
    this.cancelFrame = null;
    this.o.preview?.(null);
    for (const part of this.previewed) this.scenePreview(part, null);
    if (this.previewed.size) this.ctx.view.viewport.invalidate();
    this.previewed.clear();
  }

  private async commit(host: WorkspaceContext['session']['host'], e: api.Edit, label: string, session: number): Promise<boolean> {
    const h = host as unknown as {
      lastVersion: number | null;
      edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null>;
      amend(version: number, label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null | 'stale'>;
    };
    try {
      const version = this.versions.get(session) ?? null;
      if (version !== null) {
        const r = await h.amend(version, label, linkedEdits(host.companion, [e]));
        if (r !== 'stale') {
          if (r !== null) this.versions.set(session, h.lastVersion);
          return true;
        }
      }
      const r = await h.edit(label, linkedEdits(host.companion, [e]));
      this.versions.set(session, r === null ? null : h.lastVersion);
      return true;
    } catch (err) {
      reportRefusal(err, this.ctx.status);
      return false;
    } finally {
      // The step drawn by the view now: the previews go. Another session's reply, or one that lands while a new drag is
      // held, leaves the drag's preview up.
      if (session === this.session && !this.drag) this.unpreview();
    }
  }

  // ---------------------------------------------------------------- drawing

  private clearShape(): void {
    for (const c of [...this.shape.children]) {
      (c as THREE.Line).geometry?.dispose();
      this.shape.remove(c);
    }
  }

  private loop(pts: V3[], plane: boolean): void {
    const g = new THREE.BufferGeometry().setFromPoints(pts.map((p) => new THREE.Vector3(...p)));
    const line = new THREE.LineLoop(g, this.lineMat);
    line.userData.plane = plane;
    line.renderOrder = 5;
    this.shape.add(line);
  }

  private draw(): void {
    this.clearShape();
    const p = this.p;
    if (!p) return;
    const { X, Y, Z } = frameOf(p.axis, p.up);
    const c = p.center;
    /** One repeat of the image about the center, `u` across and `v` up. */
    const repeat = (u: V3, v: V3): V3[] => {
      const [w, h] = repeatFt(p.size, this.aspects[0]!).map((x) => x / 2) as [number, number];
      return [add(add(c, u, -w), v, -h), add(add(c, u, w), v, -h), add(add(c, u, w), v, h), add(add(c, u, -w), v, h)];
    };
    const circle = (u: V3, v: V3, r: number, at: V3 = c as V3): V3[] => Array.from({ length: 48 }, (_, i) => add(add(at, u, Math.cos((i / 48) * 2 * Math.PI) * r), v, Math.sin((i / 48) * 2 * Math.PI) * r));
    if (p.kind === 'plane') this.loop(repeat(X, Y), true);
    // The sides with Z up read across X and across Y, as core lays them.
    else if (p.kind === 'box') for (const [u, v] of [[X, Y], [Y, Z], [X, Z]] as [V3, V3][]) this.loop(repeat(u, v), true);
    else {
      // The faces' spread round the axis: the shape's radius.
      let r = 0;
      for (const q of this.pts) {
        const d = add(q, c, -1);
        r = Math.max(r, p.kind === 'sphere' ? Math.hypot(...d) : Math.hypot(dot(d, X), dot(d, Y)));
      }
      r = Math.max(r, 0.5);
      if (p.kind === 'sphere') for (const [u, v] of [[X, Y], [Y, Z], [Z, X]] as [V3, V3][]) this.loop(circle(u, v, r), false);
      else for (const k of [-0.5, 0.5]) this.loop(circle(X, Y, r, add(c, Z, k * (typeof p.size === 'number' ? p.size : p.size[1]))), false);
    }
    const ft = this.ftPerPx();
    const frame = [X, Y, Z] as const;
    this.handles.move.show({ tool: 'move', pivot: c, ftPerPx: ft, only: null, frame });
    this.handles.rotate.show({ tool: 'rotate', pivot: c, ftPerPx: ft, only: null, frame });
    this.handles.scale.show({ tool: 'scale', pivot: c, ftPerPx: ft, only: 'even', frame });
    this.ctx.view.viewport.invalidate();
  }

  /** Pointer events on the view, taken before the view's own while a handle is pressed. */
  private listen(): void {
    const el = (this.ctx.view as unknown as { element?: HTMLElement }).element;
    if (!el || typeof el.addEventListener !== 'function') return;
    const at = (e: PointerEvent): Px => {
      const canvas = el.querySelector?.('canvas') ?? el;
      const r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    const down = (e: PointerEvent): void => {
      if (e.button !== 0) return;
      // A click away from the handles keeps the projection as applied (Enter's), and is spent on that.
      if (!this.press(at(e))) this.keep();
      e.preventDefault();
      e.stopPropagation();
    };
    const moved = (e: PointerEvent): void => {
      if (!this.drag) return;
      e.preventDefault();
      e.stopPropagation();
      this.move(at(e));
    };
    const up = (e: PointerEvent): void => {
      if (!this.drag) return;
      e.preventDefault();
      e.stopPropagation();
      void this.release();
    };
    const o = { capture: true };
    el.addEventListener('pointerdown', down, o);
    window.addEventListener('pointermove', moved, o);
    window.addEventListener('pointerup', up, o);
    this.offs.push(() => {
      el.removeEventListener('pointerdown', down, o);
      window.removeEventListener('pointermove', moved, o);
      window.removeEventListener('pointerup', up, o);
    });
  }
}
