// SPDX-License-Identifier: MIT
// The skin of a body that keeps its lines, drawn from what the core gives of it (api.bodyView) and not from a part: a body while it is dragged, in place of its part, in
// the gray of an untextured part as a form is dragged (view/loft-preview.ts); and a body that a part was cut with, see-through and over the ship, as most of it is buried.
// The lines and points on either are edit mode's overlay.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { DisplayState } from '../../shared/display-state';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import { formMaterial } from './form-look';
import type { ShipScene } from './ship-scene';

/** How much of the ship behind it a buried body covers. */
const BURIED_ALPHA = 0.22;
/** Under the overlay's fills and lines. */
const BURIED_ORDER = 2;

/** The skin as three draws it: the game's triangles go clockwise seen from outside, three's the other way. */
export function skinGeometry(view: Pick<api.BodyView, 'positions' | 'normals' | 'area'>, leave: ReadonlySet<number> = new Set()): THREE.BufferGeometry {
  const kept: number[] = [];
  for (let k = 0; k < view.area.length; k++) if (!leave.has(view.area[k]!)) kept.push(k);
  const turned = (a: Float32Array): Float32Array => {
    const out = new Float32Array(9 * kept.length);
    kept.forEach((k, i) => [0, 2, 1].forEach((c, j) => out.set(a.subarray(9 * k + 3 * c, 9 * k + 3 * c + 3), 9 * i + 3 * j)));
    return out;
  };
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(turned(view.positions), 3));
  g.setAttribute('normal', new THREE.BufferAttribute(turned(view.normals), 3));
  return g;
}

export class BodySkin {
  readonly group = new THREE.Group();
  /** By look: 'solid' for the game's and the plain one, 'form' for Form's gray, each with X-Ray's see-through one. */
  private readonly solid = new THREE.MeshLambertMaterial({ color: VIEW_COLOURS.part, side: THREE.FrontSide });
  private readonly solidThrough = new THREE.MeshLambertMaterial({ color: VIEW_COLOURS.part, side: THREE.DoubleSide, forceSinglePass: true, transparent: true, opacity: VIEW_ALPHA.xray, depthWrite: false });
  private readonly form = formMaterial();
  private readonly formThrough = formMaterial(true);
  private readonly buried = new THREE.MeshLambertMaterial({ color: VIEW_COLOURS.preview, side: THREE.FrontSide, transparent: true, opacity: BURIED_ALPHA, depthTest: false, depthWrite: false });

  constructor(private readonly scene: Pick<ShipScene, 'overlays' | 'display' | 'clipPlanes'>) {
    this.group.name = 'body skin';
    this.group.userData.onDisplay = (): void => this.dress();
    this.group.userData.onClip = (): void => this.dress();
  }

  /** Whether something is drawn. */
  get on(): boolean {
    return this.group.children.length > 0;
  }
  get triangles(): number {
    return this.group.children.reduce((n, m) => n + ((m as THREE.Mesh).geometry.getAttribute('position').count / 3), 0);
  }

  /** Draws `views` in place of what was drawn; null takes it away. `buried`: see-through and over the ship. `leave`: places of areas that aren't drawn. */
  show(views: readonly api.BodyView[] | null, o: { readonly buried?: boolean; readonly leave?: ReadonlySet<number> } = {}): void {
    this.clear();
    if (!views?.length) {
      this.group.removeFromParent();
      return;
    }
    for (const v of views) {
      const mesh = new THREE.Mesh(skinGeometry(v, o.leave), this.solid);
      mesh.userData.buried = o.buried === true;
      mesh.frustumCulled = false;
      if (o.buried) mesh.renderOrder = BURIED_ORDER;
      this.group.add(mesh);
    }
    if (!this.group.parent) this.scene.overlays.add(this.group);
    this.dress();
  }

  /** The triangle of the first view drawn that `ray` meets first from outside, by its number there, and where; null for none. Asked of one drawn whole. */
  under(ray: THREE.Ray): { readonly triangle: number; readonly point: api.Vec3 } | null {
    const mesh = this.group.children[0];
    if (!mesh) return null;
    mesh.updateMatrixWorld(true);
    const caster = new THREE.Raycaster();
    caster.ray.copy(ray);
    const hit = caster.intersectObject(mesh, false).find((h) => h.faceIndex !== undefined && h.faceIndex !== null);
    return hit ? { triangle: hit.faceIndex!, point: [hit.point.x, hit.point.y, hit.point.z] } : null;
  }

  /** The materials for the display the ship is in: none of its faces in wireframe, where the lines alone are drawn. */
  private dress(): void {
    const s: DisplayState = this.scene.display;
    const planes = this.scene.clipPlanes();
    for (const mesh of this.group.children as THREE.Mesh[]) {
      const buried = mesh.userData.buried === true;
      const m: THREE.Material = buried ? this.buried : s.shading === 'form' ? (s.xray ? this.formThrough : this.form) : s.xray ? this.solidThrough : this.solid;
      m.clippingPlanes = planes.length > 0 ? [...planes] : null;
      mesh.material = m;
      mesh.visible = buried || s.shading !== 'wireframe';
    }
  }

  private clear(): void {
    for (const m of this.group.children) (m as THREE.Mesh).geometry.dispose();
    this.group.clear();
  }

  dispose(): void {
    this.clear();
    this.group.removeFromParent();
    for (const m of [this.solid, this.solidThrough, this.form, this.formThrough, this.buried]) m.dispose();
  }
}
