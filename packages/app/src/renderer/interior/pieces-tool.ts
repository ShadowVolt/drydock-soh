// SPDX-License-Identifier: MIT
// Pick pieces: clicks in the view, or the numbers in the panel, pick some pieces of a room, which become an area with a
// gravity or a light of its own. Whoever opened the tool gets them (InteriorState.toolWith.pieces); it sends no edit.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el, setText, syncChildren } from '../systems/dom';
import { levelAt } from './level-surface';
import type { InteriorDeps, Px } from './deps';
import { column, dot, heightOf, INK, into, pieceLines, plus, Sketchpad } from './draw';
import { walkedPieces } from './room-areas';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

/** Whether `at` lies inside an outline, its bends as they are drawn. */
function holds(outline: readonly api.Corner[], [x, y]: api.Vec2): boolean {
  const line = levelAt(0).trace(outline, true);
  let inside = false;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    if (a[1] > y !== b[1] > y && x < a[0] + ((y - a[1]) / (b[1] - a[1])) * (b[0] - a[0])) inside = !inside;
  }
  return inside;
}

/** The piece whose floor lies first under `px`, null for none. Floors show through whatever stands on them. */
export function pieceUnder(d: InteriorDeps, r: Pick<api.RoomRecord, 'frame'>, pieces: readonly api.Piece[], px: Px): string | null {
  const ray = d.ctx.view.viewport.ray(px);
  const o = into(r.frame, [ray.origin.x, ray.origin.y, ray.origin.z]);
  const way: api.Vec3 = [ray.direction.x, ray.direction.y, ray.direction.z];
  const dir: api.Vec3 = [dot(way, column(r.frame, 0)), dot(way, column(r.frame, 1)), dot(way, column(r.frame, 2))];
  let best: { readonly id: string; readonly t: number } | null = null;
  for (const p of pieces) {
    const t = (heightOf(p.floor, [o[0], o[1]]) - o[2]) / (dir[2] - p.floor.x * dir[0] - p.floor.y * dir[1]);
    if (!Number.isFinite(t) || t <= 0 || (best && t >= best.t)) continue;
    const at = plus(o, dir, t);
    if (holds(p.outline, [at[0], at[1]])) best = { id: p.id, t };
  }
  return best?.id ?? null;
}

export class PiecesTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly list = el('div', 'seg');
  private readonly buttons = new Map<string, HTMLButtonElement>();
  private readonly picked = new Set<string>();
  private readonly pieces: InteriorDeps['state']['toolWith']['pieces'];
  private hot: string | null = null;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.gravity.pick;
    this.pieces = d.state.toolWith.pieces;
    this.pad = new Sketchpad(d, 'pieces');
    this.form = new ToolForm(d, t.title);
    this.form.words(() => this.prompt());
    this.form.element.append(this.list);
    this.form.button(t.make, () => this.finish(), { primary: true, can: () => this.can() });
    this.panel = this.form.element;
    this.show();
  }

  prompt(): string {
    return TEXT.interior.gravity.pick.prompt;
  }
  hover(px: Px): void {
    this.light(this.under(px));
  }
  click(px: Px): boolean {
    const id = this.under(px);
    if (id !== null) this.toggle(id);
    return true;
  }
  key(e: KeyboardEvent): boolean {
    if (e.code !== 'Enter' && e.code !== 'NumpadEnter') return false;
    const can = this.can();
    if (can === true) this.finish();
    else this.d.ctx.status(can, 'warning');
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') && !this.record()) return this.d.state.openTool(null);
    if (what.has('design')) this.show();
  }
  dispose(): void {
    this.pad.dispose();
    this.form.dispose();
  }

  /** The room, while it is still the picked one. */
  private record(): api.RoomRecord | null {
    const room = this.pieces?.room;
    const all = this.d.host().companion.rooms?.rooms ?? {};
    return room !== undefined && this.d.state.activeRoom === room && Object.hasOwn(all, room) ? all[room]! : null;
  }
  private all(): readonly api.Piece[] {
    const r = this.record();
    return r ? walkedPieces(r) : [];
  }
  private under(px: Px): string | null {
    const r = this.record();
    return r && pieceUnder(this.d, r, this.all(), px);
  }
  private can(): true | string {
    const t = TEXT.interior.gravity.pick;
    return this.picked.size === 0 ? t.none : this.picked.size >= this.all().length ? t.all : true;
  }
  private toggle(id: string): void {
    if (!this.picked.delete(id)) this.picked.add(id);
    this.show();
  }
  private light(id: string | null): void {
    if (id === this.hot) return;
    this.hot = id;
    this.show();
  }
  private finish(): void {
    const ids = [...this.picked];
    const { pieces } = this;
    this.d.state.openTool(null);
    pieces?.taken(ids);
  }

  private show(): void {
    const t = TEXT.interior.gravity.pick;
    const all = this.all();
    for (const id of [...this.picked]) if (!all.some((p) => p.id === id)) this.picked.delete(id);
    syncChildren(this.list, all.map((p, i) => {
      let b = this.buttons.get(p.id);
      if (!b) {
        b = el('button');
        b.type = 'button';
        b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
        b.addEventListener('click', () => this.toggle(p.id));
        b.addEventListener('pointerenter', () => this.light(p.id));
        b.addEventListener('pointerleave', () => this.light(null));
        this.buttons.set(p.id, b);
      }
      setText(b, String(i + 1));
      b.title = t.piece(i + 1);
      b.setAttribute('aria-label', t.piece(i + 1));
      b.classList.toggle('on', this.picked.has(p.id));
      b.setAttribute('aria-pressed', String(this.picked.has(p.id)));
      return b;
    }));
    this.form.show();
    const r = this.record();
    this.pad.lines(r ? all.flatMap((p) => pieceLines(r.frame, p).map((points) => ({ points, color: p.id === this.hot ? INK.hot : this.picked.has(p.id) ? INK.shape : INK.quiet }))) : []);
  }
}
