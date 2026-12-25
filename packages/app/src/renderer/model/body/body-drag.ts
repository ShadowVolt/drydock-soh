// SPDX-License-Identifier: MIT
// A drag on a body, whatever tool it is of: at each frame the edit it would make runs on the net in the page (BodyState.after) and the skin it gives is drawn in place of
// the part, so that what is seen is what letting go makes. As a dragged form's (form/form-view.ts): the skin rests for as long as the last frame took when that was over
// 8 ms, and where a frame can't be made the last good one stays. The handles of H (view/pull-arrow.ts, hull-tools.ts) draw with it too.
//
// A cutter is drawn here at rest as well, see-through over the ship. The ship shows its cut as it was until the drag is let go, and so does a body the cuts in it.
import * as api from '@drydock-soh/core/api';
import { noAnswer } from '../../core-log';
import { BodySkin } from '../../view/body-skin';
import { linkedWith } from '../../view/drawn-forms';
import type { ShipScene } from '../../view/ship-scene';
import { undone } from '../form/form-shape';
import type { BodyState } from './body-state';

/** A skin drawn in this time is drawn at every move. */
const FAST_MS = 8;

export class BodyDrag {
  private readonly skin: BodySkin;
  private readonly cutter: BodySkin;
  /** The edits of the last move that isn't drawn yet, as the skin rests. */
  private waiting: (() => readonly api.Edit[]) | null = null;
  private resting: ReturnType<typeof setTimeout> | null = null;
  private restUntil = 0;
  /** The parts whose place the skin takes now. */
  private hiding: readonly number[] = [];
  private readonly off: () => void;

  constructor(
    protected readonly o: {
      readonly state: BodyState;
      readonly scene: ShipScene;
      /** Draws the view again. */
      invalidate(): void;
      /** Where the smoke test reads what is drawn. */
      readonly element?: HTMLElement;
      /** The areas hidden in edit mode, by their ids. */
      hidden?(): ReadonlySet<number>;
      /** The open design's links: the copies of a body are drawn along. */
      links?(): api.Companion;
    },
  ) {
    this.skin = new BodySkin(o.scene);
    this.cutter = new BodySkin(o.scene);
    // The step of a drag has landed, or another one: what was drawn ahead is no more.
    this.off = o.state.onChange((what) => {
      if (what === 'ahead') return;
      this.end();
      this.rest();
    });
  }

  /** Whether a drag is drawn here: a body is worked on. Else the tool draws it as it did before. */
  get on(): boolean {
    return this.o.state.subject !== null;
  }

  /**
   * The drag as it stands: the edits that letting go would make, as api.handEdits gives them. Called at every move of the pointer; `edits` is asked when the frame is drawn,
   * and of several while the skin rests the last alone. A refusal is no word to the user here: letting go says it.
   */
  to(edits: () => readonly api.Edit[]): void {
    this.waiting = edits;
    const wait = this.restUntil - performance.now();
    if (wait <= 0) return this.draw();
    this.resting ??= setTimeout(() => {
      this.resting = null;
      this.draw();
    }, wait);
  }

  private draw(): void {
    const { state, scene } = this.o;
    const [edits, s] = [this.waiting, state.subject];
    this.waiting = null;
    if (!edits || !s) return;
    const began = performance.now();
    let shape: api.BodyShape;
    let view: api.BodyView;
    let copies: { readonly part: number; readonly view: api.BodyView }[];
    try {
      shape = state.after(edits());
      view = api.bodyView(shape);
      copies = s.cut === null ? this.copiesOf(s.part, shape) : [];
    } catch (err) {
      // A point pulled through the far side, say: what was drawn last stays until it can be made again.
      noAnswer('a body as it is dragged', err);
      return;
    }
    if (s.cut !== null) this.cutter.show([view], { buried: true });
    else {
      const hidden = this.o.hidden?.();
      const leave = new Set(hidden?.size ? Array.from(view.areaIds).flatMap((id, i) => (hidden.has(id) ? [i] : [])) : []);
      this.skin.show([view, ...copies.map((c) => c.view)], { leave });
      this.hiding = [s.part, ...copies.map((c) => c.part)];
      scene.hideParts(this.hiding);
    }
    if (this.o.element) this.o.element.dataset.bodyDrag = String((s.cut === null ? this.skin : this.cutter).triangles);
    state.show(shape, view);
    this.o.invalidate();
    const now = performance.now();
    this.restUntil = now - began > FAST_MS ? now + (now - began) : 0;
  }

  /** The body's linked copies as the drag has them, each in its own place: the same net, as they share it. */
  private copiesOf(part: number, shape: api.BodyShape): { readonly part: number; readonly view: api.BodyView }[] {
    const c = this.o.links?.();
    const all = c ? linkedWith(c, part) : [];
    const own = all.find((m) => m.id === part);
    if (!own) return [];
    const back = undone(own.matrix);
    return all.filter((m) => m.id !== part).map((m) => ({ part: m.id, view: api.bodyView({ ...shape, frame: api.multiply(api.multiply(m.matrix, back), shape.frame) as api.Mat4 }) }));
  }

  /**
   * The drag is over, and the part shows again. `keep`: its step is on the way, and the skin stays until that has landed. Whoever keeps it calls this again when the step
   * was refused, or changed nothing.
   */
  end(keep = false): void {
    if (this.resting !== null) clearTimeout(this.resting);
    this.resting = null;
    // The last move is drawn, so that what stays is what was let go.
    if (keep) return this.waiting ? this.draw() : undefined;
    this.waiting = null;
    this.restUntil = 0;
    const { state, scene, element } = this.o;
    const was = this.skin.on || state.ahead !== null;
    this.skin.show(null);
    if (this.hiding.length) scene.hideParts(null);
    this.hiding = [];
    if (element) delete element.dataset.bodyDrag;
    if (!was) return;
    state.ahead = null;
    this.rest();
    this.o.invalidate();
  }

  /** The cutter that is worked on, as the ship has it. */
  private rest(): void {
    const { subject: s, view } = this.o.state;
    this.cutter.show(s && s.cut !== null && view ? [view] : null, { buried: true });
  }

  /** The area of the open cutter that `ray` meets first, by its place in the view, and where. Null where it passes it by. */
  cutterUnder(ray: Parameters<BodySkin['under']>[0]): { readonly area: number; readonly point: api.Vec3 } | null {
    const { subject: s, view } = this.o.state;
    const hit = s && s.cut !== null && view ? this.cutter.under(ray) : null;
    return hit && { area: view!.area[hit.triangle]!, point: hit.point };
  }

  dispose(): void {
    this.end();
    this.off();
    this.skin.dispose();
    this.cutter.dispose();
  }
}
