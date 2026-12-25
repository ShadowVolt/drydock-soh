// SPDX-License-Identifier: MIT
// Clicks in the view that answer a question, in place of picking: Set scale…'s two points on a reference picture, and the
// one click a command asked for from a menu waits for (where the 3D cursor goes). One at a time; Esc, another question, a
// new design or the next tool calls it off. The view sends its clicks here while `active`.
import { withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type * as api from '@drydock-soh/core/api';
import { planeOf } from '../model/reference-selection';
import type { StatusFn } from '../status-message';
import type { MeasureOverlay } from './measure-overlay';
import { ReferencePlanes } from './reference-planes';
import type { Viewport } from './viewport';

type Px = [number, number];
/** Two points on a picture as [right, up] feet from its centre. */
export type UvPair = [[number, number], [number, number]];

export interface ClickPickView {
  element: HTMLElement;
  viewport: Pick<Viewport, 'ray' | 'invalidate'>;
  overlay: Pick<MeasureOverlay, 'show'>;
  status: StatusFn;
  keymap(): readonly Binding[];
  companion(): api.Companion;
}

export class ClickPicks {
  private scale: { id: string; uv: [number, number][]; points: api.Vec3[]; done: (pair: UvPair | null) => void } | null = null;
  private once: ((px: Px) => void) | null = null;

  constructor(private readonly v: ClickPickView) {}

  /** Whether the next click is asked for. */
  get active(): boolean {
    return this.scale !== null || this.once !== null;
  }

  /** The next click goes to `done`; `prompt` says what it is for. */
  next(prompt: string, done: (px: Px) => void): void {
    this.end();
    this.once = done;
    this.v.status(withKeys(prompt, this.v.keymap()));
  }

  /**
   * Set scale…: the next two clicks on picture `id` (on its flat, with nothing snapped) give two points on it, each
   * marked; `done` gets them, or null when it is called off.
   */
  onPlane(id: string, done: (pair: UvPair | null) => void): void {
    this.end();
    this.scale = { id, uv: [], points: [], done };
    this.v.element.dataset.scalePick = '0'; // read by the smoke test: how many points are picked
    this.v.status(withKeys(TEXT.reference.scalePrompt, this.v.keymap()));
    this.v.viewport.invalidate();
  }

  /** Calls off whatever waits for a click. */
  end(): void {
    if (this.once) {
      this.once = null;
      this.v.status('');
    }
    const sp = this.scale;
    if (!sp) return;
    this.scale = null;
    delete this.v.element.dataset.scalePick;
    this.v.overlay.show([], { distance: null, angle: null });
    this.v.status('');
    this.v.viewport.invalidate();
    if (sp.uv.length < 2) sp.done(null);
  }

  /** A click at `px` while `active`. */
  click(px: Px): void {
    const once = this.once;
    if (once) {
      this.once = null;
      this.v.status('');
      return once(px);
    }
    const sp = this.scale;
    if (!sp) return;
    const p = planeOf(this.v.companion(), sp.id);
    if (!p) return this.end();
    const at = ReferencePlanes.onPlane(p, this.v.viewport.ray(px));
    const inside = at !== null && Math.abs(at.uv[0]) <= p.widthFt / 2 + 1e-9 && Math.abs(at.uv[1]) <= p.heightFt / 2 + 1e-9;
    if (!at || !inside) return void this.v.status(TEXT.reference.scaleOffPlane, 'problem');
    sp.uv.push(at.uv);
    sp.points.push(at.point);
    this.v.element.dataset.scalePick = String(sp.uv.length);
    this.v.overlay.show(sp.points, { distance: null, angle: null });
    this.v.viewport.invalidate();
    if (sp.uv.length < 2) return void this.v.status(TEXT.reference.scaleSecond);
    const pair: UvPair = [sp.uv[0]!, sp.uv[1]!];
    // The marks stay until the length is typed or called off.
    this.scale = null;
    delete this.v.element.dataset.scalePick;
    this.v.element.dataset.scalePicked = JSON.stringify(pair); // read by the smoke test: the two points, on the picture
    sp.done(pair);
  }
}
