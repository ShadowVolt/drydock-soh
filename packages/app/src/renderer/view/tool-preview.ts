// SPDX-License-Identifier: MIT
// A hull tool's preview in the 3D view (plan 1b-2b Task 10): the parts as the document worker says the tool would leave
// them (DocumentHost.preview), drawn as the loft preview draws its faces, untextured, with their edges in the accent at
// 70 %. While it shows, the parts it redraws or removes are hidden in the ship (ShipScene.hideParts), so the view shows
// the design as applying would leave it. The worker built the buffers for this answer alone, so the meshes take them
// as they are. A tool taking away one side of a plane (Slice's trim) has that side of the parts as they are drawn shaded
// over it: the ship's own drawing of them, clipped to the side that goes, see-through in the accent. A tool working about
// a plane (Symmetrize) has it drawn as live symmetry's plane is (`planes`, its own group in the view's overlays). In the look Form the faces have its
// gray, and its lines where they bend in place of the accent's edges, so that the shape reads as the ship round it does.
import * as THREE from 'three';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import { bendLines, bendMaterial, formMaterial } from './form-look';
import { SymmetryPlanes } from './symmetry-plane';
import { overlayDepthTest, type DisplayState } from '../../shared/display-state';

/** An edge between two triangles bending less than this is a seam inside a face, not drawn. */
const EDGE_DEG = 1;
/** How opaque the side a tool takes away is drawn. */
const SHADE_ALPHA = 0.25;

type Plane = { point: readonly number[]; normal: readonly number[] };

export class ToolPreview {
  readonly group = new THREE.Group();
  /** The plane the open tool works about, drawn as a live symmetry plane; the panel sets it. */
  readonly planes = new SymmetryPlanes();
  private readonly faceMat = new THREE.MeshLambertMaterial({ color: VIEW_COLOURS.part, side: THREE.FrontSide });
  private readonly edgeMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.preview, transparent: true, opacity: VIEW_ALPHA.preview, depthWrite: false });
  /** The same two in the look Form. */
  private readonly formMat = formMaterial();
  private readonly bendMat = bendMaterial();
  private form = false;
  /** Parts that are drawn as clear glass here, as the ship has them (ShipScene.setGlass): the hull round the rooms, cut anew for a window, still lets one see in. */
  glass: ReadonlySet<number> = new Set();
  private readonly glassMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.glass, transparent: true, opacity: VIEW_ALPHA.glass, depthWrite: false });
  /** What is drawn now, to be drawn again in another look. */
  private now: { readonly a: Extract<PreviewAnswer, { ok: true }>; readonly shade: Plane | null } | null = null;
  private readonly shadeMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.preview, transparent: true, opacity: SHADE_ALPHA, depthWrite: false, side: THREE.DoubleSide, forceSinglePass: true });

  /**
   * `hide` hides the ship's own drawing of parts `ids`, or shows them all again for null (ShipScene.hideParts); `clip`
   * gives the planes the parts are clipped by (ShipScene.clipPlanes), so a cut view cuts the preview too; `drawn` the
   * ship's own drawing of a part (ShipScene.object), which the shaded side is drawn from.
   */
  constructor(
    private readonly hide: (ids: readonly number[] | null) => void = () => {},
    private readonly clip: () => readonly THREE.Plane[] = () => [],
    private readonly drawn: (id: number) => THREE.Object3D | null = () => null,
  ) {
    this.group.name = 'tool preview';
    // In X-Ray and wireframe the ship's faces hide nothing, so the preview's lines and shaded side draw over everything
    // (ShipScene.setDisplay tells the overlay groups). Its faces keep their depth test, so they read as solid.
    this.group.userData.onDisplay = (s: DisplayState): void => {
      this.setDepthTest(overlayDepthTest(s));
      if (this.form === (s.shading === 'form')) return;
      this.form = !this.form;
      if (this.now) this.show(this.now.a, this.now.shade);
    };
  }

  /** Whether the preview's lines hide behind the ship's faces now (setDepthTest). */
  get depthTest(): boolean {
    return this.edgeMat.depthTest;
  }

  /** Whether the preview's lines and shaded side hide behind the ship's faces (solid), or draw over everything. */
  setDepthTest(on: boolean): void {
    for (const m of [this.edgeMat, this.bendMat, this.shadeMat]) {
      if (m.depthTest === on) continue;
      m.depthTest = on;
      m.needsUpdate = true;
    }
  }

  /**
   * Draws answer `a` in place of what was drawn; null clears it and shows the ship's own parts again. `shade`: the
   * plane whose normal side the edit takes away, drawn shaded on the parts it changes.
   */
  show(a: Extract<PreviewAnswer, { ok: true }> | null, shade: Plane | null = null): void {
    this.clear();
    this.now = a && { a, shade };
    if (!a) {
      this.hide(null);
      return;
    }
    // The planes as they are now; three recompiles the materials when their number changes.
    const planes = this.clip();
    const [faceMat, edgeMat] = this.form ? [this.formMat, this.bendMat] : [this.faceMat, this.edgeMat];
    faceMat.clippingPlanes = edgeMat.clippingPlanes = planes.length > 0 ? [...planes] : null;
    this.glassMat.clippingPlanes = faceMat.clippingPlanes;
    for (const p of a.parts) {
      if (p.positions.length < 9) continue; // a part left showing nothing
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(p.positions, 3));
      geo.setAttribute('normal', new THREE.BufferAttribute(p.normals, 3));
      geo.computeBoundingSphere();
      const clear = this.glass.has(p.id);
      const mesh = new THREE.Mesh(geo, clear ? this.glassMat : faceMat);
      mesh.name = `preview of part ${p.id}`;
      mesh.userData.partId = p.id;
      this.group.add(mesh);
      if (clear) continue;
      const lines = new THREE.LineSegments(this.form ? bendLines(geo) : new THREE.EdgesGeometry(geo, EDGE_DEG), edgeMat);
      lines.renderOrder = 2;
      mesh.add(lines);
    }
    if (shade) this.shade(a.parts.map((p) => p.id), shade, planes);
    this.hide([...a.parts.map((p) => p.id), ...a.removed]);
  }

  /** Parts `ids` as the ship draws them, clipped to the normal side of `p` (and the view's own planes), see-through. */
  private shade(ids: readonly number[], p: Plane, planes: readonly THREE.Plane[]): void {
    const n = new THREE.Vector3(...p.normal).normalize();
    if (n.lengthSq() === 0) return;
    // three keeps the side a plane's normal points to: n·x - n·point ≥ 0.
    const side = new THREE.Plane(n, -n.dot(new THREE.Vector3(...p.point)));
    this.shadeMat.clippingPlanes = [side, ...planes];
    for (const id of ids) {
      const src = this.drawn(id);
      if (!(src instanceof THREE.Mesh)) continue;
      // The ship's own geometry, borrowed: clear() leaves it alone.
      const mesh = new THREE.Mesh(src.geometry, this.shadeMat);
      mesh.name = `shaded side of part ${id}`;
      mesh.userData.borrowed = true;
      mesh.matrixAutoUpdate = false;
      src.updateWorldMatrix(true, false);
      mesh.matrix.copy(src.matrixWorld);
      mesh.renderOrder = 3;
      this.group.add(mesh);
    }
  }

  /**
   * The box the parts drawn now take up, from the worker's answer (the shaded side left out), in feet to 3 decimals, as
   * '[[minX,minY,minZ],[maxX,maxY,maxZ]]'; null while none is drawn. Read by the smoke test, which has no other way to
   * see that the preview moved.
   */
  extent(): string | null {
    const box = new THREE.Box3();
    for (const m of this.group.children) {
      if (m.userData.borrowed || !(m instanceof THREE.Mesh)) continue;
      m.geometry.computeBoundingBox();
      box.union(m.geometry.boundingBox!);
    }
    if (box.isEmpty()) return null;
    const r = (v: THREE.Vector3): number[] => v.toArray().map((x) => Math.round(x * 1000) / 1000 + 0);
    return JSON.stringify([r(box.min), r(box.max)]);
  }

  private clear(): void {
    for (const m of this.group.children) m.traverse((o) => (o.userData.borrowed ? undefined : (o as THREE.Mesh).geometry?.dispose()));
    this.group.clear();
  }

  dispose(): void {
    this.show(null);
    this.planes.dispose();
    this.faceMat.dispose();
    this.glassMat.dispose();
    this.edgeMat.dispose();
    this.formMat.dispose();
    this.bendMat.dispose();
    this.shadeMat.dispose();
  }
}
