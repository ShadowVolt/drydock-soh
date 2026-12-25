// SPDX-License-Identifier: MIT
// The Surface tab's eyedropper (design 2026-12-14 §5.1: "make this look like that" is the most common finish task): a
// shelf button that arms it, then a click on a face in the view reads that face's texture and finish into the finish
// panel's From face row (finish-panel.ts readFace), and the panel's Apply to picked puts them on the picked faces as one
// step. The click picks nothing and changes nothing; Esc or a second press of the button puts it away.
//
// Prior art: the eyedropper of image editors and Blender's, which arms on a button, takes one sample and lets go.
import type * as THREE from 'three';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { partHit } from '../view/landing';
import type { ShipScene } from '../view/ship-scene';
import { readFace, type FaceRead } from './finish-panel';

/** What the eyedropper reads of the view. */
export interface EyedropperView {
  readonly element: HTMLElement;
  readonly scene: ShipScene;
  readonly viewport: { ray(px: readonly [number, number]): THREE.Ray };
  readonly shown: { snapSkip(): ReadonlySet<number> };
}

export class Eyedropper {
  readonly button: HTMLButtonElement;
  private armedNow = false;
  private readonly offs: (() => void)[] = [];

  constructor(private readonly o: { view: EyedropperView; host(): DocumentHost; read(r: FaceRead | null): void; status: StatusFn; /** It was armed, or let go: the whole ship shows while it is. */ armed?(on: boolean): void }) {
    const b = (this.button = document.createElement('button'));
    b.type = 'button';
    b.dataset.tool = 'eyedropper';
    b.title = TEXT.surface.eyedropper.tip;
    b.setAttribute('aria-label', TEXT.surface.eyedropper.name);
    b.setAttribute('aria-pressed', 'false');
    b.append(icon('pipette'));
    b.addEventListener('click', () => this.arm(!this.armedNow));
    // Capture, so the view's own press (a pick, an orbit) never sees the click the eyedropper takes.
    const down = (e: Event): void => this.pressed(e as PointerEvent);
    const key = (e: Event): void => {
      if (this.armedNow && (e as KeyboardEvent).code === 'Escape') this.arm(false);
    };
    o.view.element.addEventListener('pointerdown', down, { capture: true });
    window.addEventListener('keydown', key, { capture: true });
    this.offs.push(
      () => o.view.element.removeEventListener('pointerdown', down, { capture: true }),
      () => window.removeEventListener('keydown', key, { capture: true }),
    );
  }

  get armed(): boolean {
    return this.armedNow;
  }

  arm(on: boolean): void {
    this.armedNow = on;
    this.button.classList.toggle('on', on);
    this.button.setAttribute('aria-pressed', String(on));
    this.o.view.element.dataset.eyedropper = on ? 'on' : '';
    this.o.armed?.(on);
  }

  /** A press on the view while armed: the face under it is read, and the eyedropper lets go. */
  private pressed(e: PointerEvent): void {
    if (!this.armedNow || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const canvas = this.o.view.element.querySelector('canvas');
    if (!canvas) return;
    const r = canvas.getBoundingClientRect();
    const v = this.o.view;
    const hit = partHit(v.scene, v.viewport.ray([e.clientX - r.left, e.clientY - r.top]), v.shown.snapSkip());
    if (!hit) return this.o.status(TEXT.surface.eyedropper.missed);
    const h = this.o.host();
    const read = readFace(h.design, h.companion, hit.part, hit.face);
    if (!read) return this.o.status(TEXT.surface.eyedropper.missed);
    this.o.read(read);
    this.arm(false);
    this.o.status(TEXT.surface.eyedropper.read(read.textureName || TEXT.surface.finish.fromFace));
  }

  dispose(): void {
    this.arm(false);
    for (const off of this.offs) off();
    this.button.remove();
  }
}
