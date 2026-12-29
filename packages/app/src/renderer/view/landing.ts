// SPDX-License-Identifier: MIT
// Where a press in the view lands in the world: the surface under the pointer (a shown part's face or a shown picture),
// else the ground, else the plane through the orbit target facing the camera. The measure tool's points and the 3D
// cursor's Shift+right-click both land here, so they land in the same place. Hidden parts and parts outside local view
// (ShownParts.snapSkip) are never landed on: the press goes through them to what is behind.
//
// What is put down in a room, hung on its wall or stood on its floor lands on the room itself where nothing of it is drawn (surfaceHit, over
// room-surfaces.ts): a prop, Put on Wall, a station, and Stand Here.
//
// Prior art: Blender's 3D cursor placement (Shift+right-click puts it on the surface under the pointer, else on the
// view's plane through the old cursor), and its snap to the surface while measuring.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { facingAt, groundAt, measureCandidates, measurePoint } from '../model/measure-tool';
import { topologyOfPart } from '../model/edit-selection';
import { visibleTest } from './depth-pass';
import { noAnswer } from '../core-log';
import { onPageStart } from '../frame/page-parts';
import { drawnInView } from './picking';
import type { ReferencePlanes } from './reference-planes';
import { castOnce, type Cast } from './ship-ray';
import type { ShipScene } from './ship-scene';
import type { Viewport } from './viewport';
import { canSnapGeometry } from './part-capabilities';
import { rowOf } from './part-rows';
import { bareHit, drawnFirst, sidesFrom, type BareHit } from './room-surfaces';

export interface LandingView {
  viewport: Pick<Viewport, 'ray' | 'project' | 'inFront' | 'orbit' | 'basis' | 'gl' | 'placedCamera' | 'cssSize'>;
  scene: ShipScene;
  refPlanes: Pick<ReferencePlanes, 'hit'>;
  /** Hidden parts and parts outside local view (ShownParts.snapSkip): never landed on. */
  skip: ReadonlySet<number>;
  references: readonly api.ReferencePlane[];
  design: api.Design;
  gridFt: number;
}

export type PartHit = { part: number; point: api.Vec3; face: number; distance: number; normal: api.Vec3 };

/**
 * The nearest part face `ray` meets that the game draws (a fully clear one is seen through), as picking reads it, with
 * the drawn triangle's world normal on the side the ray sees; parts in `skip` are passed through, and so is a hit the view's cut takes away
 * (ShipScene.clipPlanes: the floor view, height cut and clipping box), as a click passes through it. So is the game's side
 * while it shows (ShipScene.gameSide), but not a part that a tool's preview is drawn in place of: the next click is about the
 * design as it is, or it would fall through the very wall it was aimed at. Nothing stands on a walked space, and paint goes on the wall behind it. `face` is the
 * view's face index (drawnToFace): for a door or gear drawn in a state other than its stored one it is the shown state's
 * face, not the part's own. Every caller reads only `point` and `normal`, so that is harmless; a caller that needs the
 * part's face must map it through the state first. A face `through` says yes to is passed through as well. `cast`: what the ray passes, for who asks more than one thing of it.
 *
 * With one texture alone (ShipScene.setOnly) the ray goes through the glass to a face that shows it; where it meets none, the
 * nearest one of glass is what it met.
 */
export function partHit(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number>, through?: (part: number, face: number) => boolean, cast: Cast = castOnce(scene, ray)): PartHit | null {
  let glass: PartHit | null = null;
  for (const { hit, clear } of facesMet(scene, ray, skip, through, cast)) {
    if (!clear) return hit;
    glass ??= hit;
  }
  return glass;
}

/** All that one sees along `ray`, glass as well as what stands behind it: the nearest place of each part, nearest first. */
export function seenAlong(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number>): readonly PartHit[] {
  const out: PartHit[] = [];
  for (const { hit } of facesMet(scene, ray, skip)) if (!out.some((h) => h.part === hit.part)) out.push(hit);
  return out;
}

/** The faces that partHit goes by, nearest first, and whether each is glass now. */
function* facesMet(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number>, through?: (part: number, face: number) => boolean, cast: Cast = castOnce(scene, ray)): Generator<{ readonly hit: PartHit; readonly clear: boolean }> {
  const planes = scene.clipPlanes();
  for (const h of cast()) {
    const id = h.object.userData.partId;
    if (typeof id !== 'number' || skip.has(id) || scene.gameSide(id) !== null || !(drawnInView(h.object) || scene.behindPreview(id)) || scene.seesThrough(id, h.face?.materialIndex)) continue;
    if (planes.some((p) => p.distanceToPoint(h.point) < 0)) continue;
    const face = h.faceIndex == null ? -1 : (scene.drawnMaps(id)?.drawnToFace[h.faceIndex] ?? -1);
    if (through?.(id, face)) continue;
    const n = h.face ? h.face.normal.clone().transformDirection(h.object.matrixWorld) : new THREE.Vector3();
    // A face hit from behind (drawn both sides) gives its normal turned toward the ray: the side seen.
    if (n.dot(ray.direction) > 0) n.negate();
    yield { hit: { part: id, point: [h.point.x, h.point.y, h.point.z], face, distance: h.distance, normal: [n.x, n.y, n.z] }, clear: scene.only && scene.glass(id, face) };
  }
}

/** How much of a surface's normal is up for it to be a floor, and how far off a wall the floor under it is looked for, in feet. */
const FLOOR_UP = 0.7;
const OFF_WALL_FT = 0.5;
const WALKED_IN_FT = 2;

/** The open design's record of its rooms, once the page has started. */
let recorded: () => api.RoomsEntry | null = () => null;
/** The up that people have at a place of the ship; the ship's own before the page has started. */
let upThere: (at: api.Vec3) => api.Vec3 = () => [0, 0, 1];
onPageStart((ctx) => {
  recorded = () => ctx.session.host.companion.rooms ?? null;
  upThere = (at) => {
    const { design, companion } = ctx.session.host;
    try {
      return api.upAt(design, companion, null, at);
    } catch (err) {
      noAnswer('the up of a place', err);
      return [0, 0, 1];
    }
  };
  sidesFrom((room) => {
    try {
      return api.roomSides(ctx.session.host.companion, room);
    } catch (err) {
      noAnswer('the sides of a room', err);
      return [];
    }
  });
  const { view } = ctx;
  ctx.moves.landsOn = (px) => surfaceHit(view.scene, view.viewport.ray(px), view.shown.snapSkip());
});

/**
 * What `ray` meets that something can stand, hang or be put on: a part's face (partHit), or the floor, a wall or the ceiling of a room that Drydock
 * keeps where nothing of it is drawn. Null over neither.
 */
export function surfaceHit(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number>, rooms: api.RoomsEntry | null = recorded(), cast?: Cast): PartHit | BareHit | null {
  const drawn = partHit(scene, ray, skip, undefined, cast);
  const planes = scene.clipPlanes();
  const at = new THREE.Vector3();
  const bare = bareHit(rooms, ray, (p) => planes.some((x) => x.distanceToPoint(at.set(...p)) < 0));
  return bare && !drawnFirst(rooms, bare, drawn) ? bare : drawn;
}

/** Where a thing stands that a click along `ray` puts there: on what it meets; for a wall or a ceiling, on the floor below that place, by the down there is there. Null over nothing. */
export function floorAlong(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number>, rooms: api.RoomsEntry | null = recorded()): api.Vec3 | null {
  const hit = surfaceHit(scene, ray, skip, rooms);
  if (!hit) return null;
  const out = new THREE.Vector3(...hit.normal);
  // The walked space, which says what is up, begins a little in from the walls.
  const up = new THREE.Vector3(...upThere(new THREE.Vector3(...hit.point).addScaledVector(out, WALKED_IN_FT).toArray()));
  if (out.dot(up) > FLOOR_UP) return hit.point;
  const from = new THREE.Vector3(...hit.point).addScaledVector(out, OFF_WALL_FT);
  const below = surfaceHit(scene, new THREE.Ray(from, up.clone().negate()), skip, rooms);
  return below && new THREE.Vector3(...below.normal).dot(up) > FLOOR_UP ? below.point : hit.point;
}

/** The part's face or a shown picture under the ray, whichever is nearer, and where the ray meets it. */
export function surfaceAt(v: LandingView, ray: THREE.Ray): PartHit | { plane: string; point: api.Vec3; distance: number } | null {
  const part = partHit(v.scene, ray, v.skip);
  const plane = v.refPlanes.hit(ray, (p) => p.shown);
  if (plane && (!part || plane.distance < part.distance)) return { plane: plane.id, point: plane.point, distance: plane.distance };
  return part;
}

/**
 * Where a press at `px` lands: the surface under it, snapped with Ctrl (measurePoint) to the Hull and Mesh parts whose
 * screen box comes near the pointer, so a press just off a silhouette still snaps. Over no part or picture it lands on
 * the ground (z = 0), snapped to the grid with Ctrl, else on the plane through the orbit target facing the camera.
 * Null only when all of that fails.
 */
export function landingAt(v: LandingView, px: readonly [number, number], ctrl: boolean): api.Vec3 | null {
  const vp = v.viewport;
  const ray = vp.ray(px);
  const hit = surfaceAt(v, ray);
  let near: Parameters<typeof measurePoint>[2] = { points: [], edges: [], planeMarks: [] };
  if (ctrl) {
    const d = v.design;
    const parts = v.scene.ids().flatMap((id) => {
      const part = rowOf(d, id);
      const box = part && canSnapGeometry(part.type) ? v.scene.boxOf([id]) : null;
      return box ? [{ id, weld: () => topologyOfPart(d, id, api.facesOf(d, id)), box }] : [];
    });
    // One depth render for every candidate (visibleTest), clipped as the view is.
    const gl = vp.gl;
    near = measureCandidates({ parts, skip: v.skip, references: v.references, px: [px[0], px[1]], project: (q) => vp.project(q), inFront: (q) => vp.inFront(q),
      sight: (pts) => (gl ? visibleTest(gl, v.scene, vp.placedCamera(), vp.cssSize, pts, undefined, { clip: v.scene.clipPlanes() }) : () => true) });
  }
  const o = ray.origin.toArray();
  const dir = ray.direction.toArray();
  const empty = { ground: groundAt(o, dir), facing: facingAt(o, dir, vp.orbit.target, vp.basis().toward), step: v.gridFt };
  return measurePoint(hit, ctrl, near, (q) => vp.project(q), px, empty);
}
