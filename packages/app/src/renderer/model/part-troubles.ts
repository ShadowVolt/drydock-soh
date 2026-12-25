// SPDX-License-Identifier: MIT
// What is wrong with a walked space, a hull void or a barrier while it is open in edit mode, by the game's rules
// (api.voidTroubles, in the document worker): the faces are marked in red as they are dragged, and a note at the foot of
// the view says why. It never stops an edit. Only the open part is looked at, never the ship, and only its newest shape:
// a drag asks again when the answer before is in.
//
// Prior art: live problem lists in level editors, whose pitfall is checking the whole level at every mouse move.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { InteriorAnswer } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import { Newest } from '../interior/drag';
import { VIEW_COLOURS } from '../theme';
import type { Welded } from '../../shared/packed-topology';

/** The part kinds with rules of their own; any other part has nothing to be told here. */
const RULED: ReadonlySet<string> = new Set(['RoomVoid', 'HullVoid', 'Barrier']);
export const hasRules = (typeName: string): boolean => RULED.has(typeName);

/** Over edit mode's own fills and lines, so that a marked face still reads as marked while it is picked. */
const MARK_ORDER = 5;

export interface PartTroublesView {
  readonly element: HTMLElement;
  readonly scene: { readonly overlays: THREE.Group; clipPlanes(): readonly THREE.Plane[] };
  readonly viewport: { invalidate(): void };
}

/** `faces` with their corners at `positions` (3 numbers a point of the welded view `t`), as a drag previews them. */
export function facesAt(faces: readonly api.Face[], t: Welded, positions: ArrayLike<number>): api.Face[] {
  return faces.map((f, i) => ({
    ...f,
    tris: f.tris.map((tri, j) => {
      const at = t.corners[i]?.[j];
      return at ? tri.map((c, k) => ({ ...c, pos: [0, 1, 2].map((a) => positions[3 * at[k]! + a]!) as unknown as api.Vec3 })) : tri;
    }) as api.Face['tris'],
  }));
}

export class PartTroubles {
  private part: number | null = null;
  private asks: Newest<readonly api.Face[], InteriorAnswer<'troubles'>> | null = null;
  private readonly note = document.createElement('div');
  private readonly material = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.marker, transparent: true, opacity: 0.35, depthTest: false, depthWrite: false, side: THREE.DoubleSide, forceSinglePass: true });
  private readonly marks = new THREE.Mesh(new THREE.BufferGeometry(), this.material);

  constructor(private readonly o: { view: PartTroublesView; host(): DocumentHost }) {
    this.note.className = 'part-troubles';
    this.note.setAttribute('role', 'status');
    this.note.hidden = true;
    o.view.element.append(this.note);
    this.marks.name = 'part troubles';
    this.marks.renderOrder = MARK_ORDER;
    this.marks.frustumCulled = false;
    this.marks.raycast = () => undefined;
    this.marks.userData.onClip = (planes: readonly THREE.Plane[]): void => this.clip(planes);
  }

  /** Edit mode opened on `part`, one with rules (hasRules), or on another, or closed: null for both. */
  open(part: number | null): void {
    this.asks?.stop();
    this.asks = null;
    this.part = part;
    this.show([], []);
    if (part === null) return;
    const host = this.o.host();
    this.asks = new Newest(
      (faces) => host.interior<'troubles'>({ kind: 'troubles', part, faces }),
      // Stale: a step is on its way, and edit mode tells the shape it leaves.
      (a, faces) => a.ok && this.show(a.found, faces),
      (e) => console.warn(`part ${part} couldn't be looked over: ${e instanceof Error ? e.message : String(e)}`),
    );
  }

  /** Whether a part with rules is open, so that a shape is worth working out. */
  get watching(): boolean {
    return this.part !== null;
  }

  /** The open part has these faces now. */
  shaped(faces: readonly api.Face[]): void {
    this.asks?.want(faces);
  }

  dispose(): void {
    this.open(null);
    this.note.remove();
    this.marks.geometry.dispose();
    this.material.dispose();
  }

  private show(found: readonly api.VoidTrouble[], faces: readonly api.Face[]): void {
    // Each sentence once, a line each.
    const said = [...new Set(found.map((x) => x.text))];
    if (this.note.dataset.said !== said.join('\n')) {
      this.note.dataset.said = said.join('\n');
      this.note.replaceChildren(...said.map((x) => Object.assign(document.createElement('p'), { textContent: x })));
    }
    this.note.hidden = said.length === 0;
    const at = [...new Set(found.flatMap((x) => x.faces))].flatMap((f) => faces[f]?.tris.flatMap((t) => t.flatMap((c) => [...c.pos])) ?? []);
    this.marks.geometry.dispose();
    this.marks.geometry = new THREE.BufferGeometry();
    if (at.length) {
      this.marks.geometry.setAttribute('position', new THREE.Float32BufferAttribute(at, 3));
      this.clip(this.o.view.scene.clipPlanes());
      this.o.view.scene.overlays.add(this.marks);
    } else this.marks.removeFromParent();
    this.o.view.viewport.invalidate();
  }

  private clip(planes: readonly THREE.Plane[]): void {
    this.material.clippingPlanes = planes.length ? [...planes] : null;
    this.material.needsUpdate = true;
  }
}
