// SPDX-License-Identifier: MIT
// The loft panel's preview in the 3D view (look brief §2.4): the faces sectionLoft gives, shaded as an untextured part
// is, and their edges in the accent at 70 %, all of them new. Rebuilt only when the panel asks (a field committed, a
// cross-section added, a drag let go), never per pointer move: on a 64-point, 20-section loft a rebuild takes about
// 45 ms. Over it, each cross-section's ring and its five dots (the handles a drag takes), which are cheap and follow a
// drag live. A refused loft draws no faces. In the look Form the faces have its gray, and its lines where they bend in
// place of the accent's edges. A form in one flat color without a texture is drawn as the part itself is, so that nothing changes when a drag is let go.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import { questions } from '../../shared/questions';
import type { DisplayState } from '../../shared/display-state';
import { SHINE_ATTRIBUTE } from './designer-light';
import { bendLines, bendMaterial, formMaterial } from './form-look';
import { GLOW_ATTRIBUTE } from './game-light';
import { PAINT_ATTRIBUTE, PaintedMaterial } from './painted-material';

/** A handle dot's size on screen, in CSS pixels. */
const DOT_PX = 8;

export class LoftPreview {
  readonly group = new THREE.Group();
  /** The rings and dots, kept apart from the faces so a drag redraws them alone. */
  private readonly handles = new THREE.Group();
  private readonly faces = new THREE.Group();
  private readonly faceMat = new THREE.MeshLambertMaterial({ color: VIEW_COLOURS.part, side: THREE.FrontSide });
  private readonly edgeMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.preview, transparent: true, opacity: VIEW_ALPHA.preview, depthWrite: false });
  /** The same two in the look Form. */
  private readonly formMat = formMaterial();
  private readonly bendMat = bendMaterial();
  /** For a plain form, in the ship's own light. */
  private readonly plainMat = new PaintedMaterial({ color: VIEW_COLOURS.flatPart, side: THREE.FrontSide });
  private shading: DisplayState['shading'] = 'solid';
  /** The faces drawn now, to be drawn again in another look, and whether they are plain. */
  private now: readonly api.Face[] | null = null;
  private plain = false;
  private readonly ringMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.preview, depthTest: false, transparent: true });
  private readonly ringHotMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.outlineActive, depthTest: false, transparent: true });
  private readonly dotMat = new THREE.PointsMaterial({ color: VIEW_COLOURS.pointActive, size: DOT_PX * Math.min(globalThis.devicePixelRatio || 1, 2), sizeAttenuation: false, depthTest: false, transparent: true });
  private readonly dotHotMat = new THREE.PointsMaterial({ color: VIEW_COLOURS.measure, size: (DOT_PX + 3) * Math.min(globalThis.devicePixelRatio || 1, 2), sizeAttenuation: false, depthTest: false, transparent: true });
  private tris = 0;

  constructor() {
    this.group.name = 'loft preview';
    this.group.add(this.faces, this.handles);
    const look = (s: DisplayState | undefined): void => {
      const shading = s?.shading ?? 'solid';
      if (this.shading === shading) return;
      this.shading = shading;
      if (this.now) this.show(this.now, this.plain);
    };
    // The look there is when it is put in the view, and each one after (ShipScene.setDisplay).
    this.group.addEventListener('added', () => look(this.group.parent?.userData.display as DisplayState | undefined));
    this.group.userData.onDisplay = look;
  }

  /**
   * Draws the cross-sections' `rings` and handle `dots` over everything, the ring `hot.ring` and the dot `hot.dot` (the
   * ones under the pointer, or being dragged) brighter; in place of the ones drawn before.
   */
  showHandles(rings: readonly (readonly api.Vec3[])[], dots: readonly api.Vec3[], hot: { ring: number | null; dot: api.Vec3 | null }): void {
    for (const c of this.handles.children) (c as THREE.Line | THREE.Points).geometry.dispose();
    this.handles.clear();
    rings.forEach((ring, i) => {
      if (ring.length < 2) return;
      const geo = new THREE.BufferGeometry().setFromPoints(ring.map((p) => new THREE.Vector3(p[0], p[1], p[2])));
      const line = new THREE.LineLoop(geo, i === hot.ring ? this.ringHotMat : this.ringMat);
      line.renderOrder = 6;
      this.handles.add(line);
    });
    const points = (list: readonly api.Vec3[], mat: THREE.PointsMaterial): void => {
      if (list.length === 0) return;
      const p = new THREE.Points(new THREE.BufferGeometry().setFromPoints(list.map((q) => new THREE.Vector3(q[0], q[1], q[2]))), mat);
      p.renderOrder = 7;
      this.handles.add(p);
    };
    points(dots, this.dotMat);
    if (hot.dot) points([hot.dot], this.dotHotMat);
  }

  /** How many triangles are drawn; 0 when nothing is. */
  get triangles(): number {
    return this.tris;
  }

  /** Draws `faces` in place of what was drawn; null clears it. `plain`: they are of a form in one flat color without a texture. */
  show(faces: readonly api.Face[] | null, plain = false): void {
    this.clear();
    this.now = faces;
    this.plain = plain;
    if (!faces || faces.length === 0) return;
    // Drawn as the parts are: the game's winding, turned for three.js.
    const a = questions.drawFaces(faces, faces.map(() => 0));
    this.tris = a.drawnToFace.length;
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(a.position, 3));
    geo.setAttribute('normal', new THREE.BufferAttribute(a.normal, 3));
    const form = this.shading === 'form';
    if (plain && !form && this.shading !== 'wireframe') {
      for (const [name, array, size] of [[PAINT_ATTRIBUTE, a.paint, 4], [GLOW_ATTRIBUTE, a.glow, 3], [SHINE_ATTRIBUTE, a.shine, 2]] as const) geo.setAttribute(name, new THREE.BufferAttribute(array, size));
      this.faces.add(new THREE.Mesh(geo, this.plainMat));
      return;
    }
    const mesh = new THREE.Mesh(geo, form ? this.formMat : this.faceMat);
    const lines = new THREE.LineSegments(form ? bendLines(geo) : this.edgesOf(faces), form ? this.bendMat : this.edgeMat);
    lines.renderOrder = 2;
    this.faces.add(mesh, lines);
  }

  /** Every edge of the faces. */
  private edgesOf(faces: readonly api.Face[]): THREE.BufferGeometry {
    const t = api.meshTopology(faces);
    const ends: number[] = [];
    for (const [i, j] of t.edges) {
      const p = t.points[i]!;
      const q = t.points[j]!;
      ends.push(p[0], p[1], p[2], q[0], q[1], q[2]);
    }
    return new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(ends, 3));
  }

  private clear(): void {
    for (const c of this.faces.children) (c as THREE.Mesh | THREE.LineSegments).geometry.dispose();
    this.faces.clear();
    this.tris = 0;
  }

  dispose(): void {
    this.clear();
    this.showHandles([], [], { ring: null, dot: null });
    for (const m of [this.faceMat, this.edgeMat, this.plainMat, this.formMat, this.bendMat, this.ringMat, this.ringHotMat, this.dotMat, this.dotHotMat]) m.dispose();
  }
}
