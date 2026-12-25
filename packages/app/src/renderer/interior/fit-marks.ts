// SPDX-License-Identifier: MIT
// How a room fits, drawn beside a preview and on the picked room: corners outside the hull, the lowest headroom, rooms it
// overlaps, rooms that came too near across a slab, and each edge by what holds people there. An edge that doesn't hold
// differs by its line as well as its color.
import type * as api from '@drydock-soh/core/api';
import { EDGE_HOLDS, type DragFigures, type PlacedRoom } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import { el, setText } from '../systems/dom';
import { formatLength } from '../units';
import { partRows } from '../view/part-rows';
import type { InteriorDeps, InteriorDrawing } from './deps';
import type { PreviewShown } from './drag';
import { INK, Sketchpad, type Dot, type Stroke } from './draw';
import { RoomLook } from './room-look';
import type { InteriorChange } from './state';

/** The one line beside the pointer: the worst first, lengths by `length`, in the window's unit. */
export function fitWords(f: DragFigures, length: (ft: number) => string): string {
  const t = TEXT.interior.fit;
  const each = <T>(of: (p: PlacedRoom) => readonly T[]): T[] => [...new Set(f.placed.flatMap(of))];
  const low = Math.min(...f.placed.map((p) => p.lowestFt ?? Infinity));
  return [
    ...(f.placed.some((p) => p.outsideHull.length) ? [t.outside] : []),
    ...each((p) => p.overlaps).map(t.overlaps),
    ...f.tooNear.map(t.tooNear),
    ...(f.placed.some((p) => p.edges.holds.some((h) => EDGE_HOLDS[h] === 'no')) ? [t.edge] : []),
    ...(Number.isFinite(low) ? [t.headroom(length(low))] : []),
  ].join(' · ');
}
/** Whether anything in it is wrong, and not only the headroom told. */
const isWrong = (f: DragFigures): boolean => f.tooNear.length > 0 || f.placed.some((p) => p.outsideHull.length > 0 || p.overlaps.length > 0 || p.edges.holds.some((h) => EDGE_HOLDS[h] === 'no'));

export class FitMarks implements InteriorDrawing {
  private readonly pad: Sketchpad;
  private readonly tip = el('div', 'interior-fit');
  private readonly held: ReturnType<typeof RoomLook.hold>;
  private readonly offs: (() => void)[];
  private resting: PlacedRoom | null = null;

  /** Listens to the preview board; without a preview it marks the picked room. */
  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'fit marks', { dotPx: 7 });
    this.tip.hidden = true;
    d.ctx.view.element.append(this.tip);
    this.held = RoomLook.hold(d, () => {
      const { room } = this.held.look;
      this.resting = room && room.id === d.state.activeRoom ? room.placed : null;
      if (!d.previews.now) this.rest();
    });
    this.offs = [d.previews.onShown((a) => this.previewed(a))];
  }

  show(placed: readonly PlacedRoom[]): void {
    const strokes: Stroke[] = [];
    const dots: Dot[] = [];
    const hull = this.hasHull();
    for (const p of placed) {
      const { holds, ends } = p.edges;
      for (let i = 0; i < holds.length; i++) {
        const at = (k: number): api.Vec3 => [ends[6 * i + k]!, ends[6 * i + k + 1]!, ends[6 * i + k + 2]!];
        const kind = EDGE_HOLDS[holds[i]!]!;
        // Held: a quiet whole line. Left open on purpose: quiet and dashed. Nothing there: dashed, in the color of a problem.
        strokes.push({ points: [at(0), at(3)], color: kind === 'no' ? INK.wrong : INK.quiet, dashed: kind === 'no' || kind === 'open' });
      }
      if (hull) for (let i = 0; i + 2 < p.outsideHull.length; i += 3) dots.push({ at: [p.outsideHull[i]!, p.outsideHull[i + 1]!, p.outsideHull[i + 2]!], color: INK.wrong });
    }
    this.pad.lines(strokes);
    this.pad.dots(dots);
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms')) {
      this.resting = null;
      if (!this.d.previews.now) this.rest();
    }
    this.held.look.update(what);
  }
  dispose(): void {
    this.held.drop();
    for (const off of this.offs) off();
    this.tip.remove();
    this.pad.dispose();
  }

  private rest(): void {
    this.tip.hidden = true;
    this.show(this.resting ? [this.resting] : []);
  }

  private previewed(a: PreviewShown | null): void {
    const drag = a?.figures?.drag;
    if (!drag) return this.rest();
    // A ship with no hull yet has no outside to speak of.
    const f: DragFigures = this.hasHull() ? drag : { ...drag, placed: drag.placed.map((p) => ({ ...p, outsideHull: new Float64Array(0) })) };
    this.show(f.placed);
    const words = fitWords(f, (ft) => formatLength(ft, this.d.ctx.units()));
    setText(this.tip, words);
    this.tip.classList.toggle('wrong', isWrong(f));
    this.tip.hidden = words === '';
    const [w, h] = this.d.ctx.view.viewport.cssSize;
    const [x, y] = this.d.ctx.view.pointer ?? [w / 2, h / 2];
    // Beside the pointer, and on its other side at the view's edge.
    this.tip.style.left = `${Math.max(0, Math.min(x + 18, w - this.tip.offsetWidth - 8))}px`;
    this.tip.style.top = `${y + 18 + this.tip.offsetHeight > h ? Math.max(0, y - 18 - this.tip.offsetHeight) : y + 18}px`;
  }

  private hasHull(): boolean {
    return partRows(this.d.host().design).some((p) => p.typeName === 'Hull');
  }
}
