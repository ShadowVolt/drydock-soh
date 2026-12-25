// SPDX-License-Identifier: MIT
// The view's pointer while Interior's working half stands (session.ts), through the view's own ToolPointer: a press on a grip starts its drag, a
// click goes to the open tool and else picks, a right click lets go of a line a tool draws, and else is the menus' (frame/right-click.ts). The open tool's grips come first, then
// the tab's in their order. While a tool is open, a drag no grip takes moves the view: it never pulls a part. In edit mode the view keeps the pointer whole.
import { actionFor, ctrlHeld } from '../../shared/keys';
import type { ActiveDrag, GripSource, Press } from './drag';
import { panBy } from '../view/camera-math';
import type { InteriorDeps, Mods, Px } from './deps';
import type { InteriorTool } from './tools';

/** Whether a key is the one for undo, which calls a drag off as Esc does. */
export function undoes(d: InteriorDeps, e: KeyboardEvent): boolean {
  return actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], d.ctx.keymap()) === 'edit.undo';
}

export interface PointerOptions {
  tool(): InteriorTool | null;
  /** A right click, before any menu: true when the open tool ended by it, or stopped. */
  right(): boolean;
  /** The tab's grips, the first that takes a press has it. */
  readonly grips: readonly GripSource[];
  /** A click no tool took: picks what is there. True when it did; else the view's own pick runs. */
  pick(px: Px, mods: Mods): boolean;
  /** The second click of a double click, with no tool open: goes inside what the first one picked. True when it did. */
  double(px: Px): boolean;
  /** A selection box let go with no tool open: the parts the view is to pick, null when it picked rooms. */
  box(ids: readonly number[], rect: readonly [number, number, number, number], how: 'replace' | 'add' | 'remove'): readonly number[] | null;
  /** What the label at a resting pointer says; null: the part's own name. */
  name(px: Px): string | null;
}

export class InteriorPointer {
  private drag: ActiveDrag | null = null;
  private held: GripSource | null = null;
  /** The drag ended before the button was let go: the rest of the press does nothing. */
  private spent = false;
  private last: Px | null = null;
  /** The view goes along with the press: where the pointer was last. */
  private pan: Px | null = null;

  constructor(private readonly d: InteriorDeps, private readonly o: PointerOptions) {
    const free = (): boolean => !d.ctx.view.edit.on;
    // Asked at every move of the pointer: only as far as the last grip that comes before the view's own handles.
    const first = (px: Px): boolean => {
      const all = this.sources();
      const last = all.map((g) => g.first === true).lastIndexOf(true);
      return free() && (all.slice(0, last + 1).find((g) => g.takes(px, { rest: true }))?.first ?? false);
    };
    const covers = (px: Px): boolean => first(px) || (free() && this.sources().some((g) => g.over?.(px) ?? false));
    const click = (px: Px, shift: boolean): boolean => free() && ((o.tool()?.click?.(px, { shift, ctrl: false }) ?? false) || first(px) || o.pick(px, { shift, ctrl: false }));
    d.ctx.view.toolPointer.stand({
      click: (px) => click(px, false),
      shiftClick: (px) => click(px, true),
      double: (px) => free() && o.tool() === null && o.double(px),
      // A tool that waits for picked parts gets the parts.
      box: (ids, rect, how) => (free() && o.tool() === null ? o.box(ids, rect, how) : ids),
      hover: (px) => {
        if (!free()) return;
        o.tool()?.hover?.(px);
        const on = this.gripAt(px, { rest: true });
        for (const g of this.sources()) g.hover?.(g === on ? px : null);
      },
      wheel: (px, dy) => free() && (o.tool()?.wheel?.(px, dy) ?? false),
      left: () => {
        if (!free()) return;
        o.tool()?.left?.();
        for (const g of this.sources()) g.hover?.(null);
      },
      // With something at the pointer it leaves the tool; else a menu opens.
      menu: () => free() && o.right(),
      name: (px) => (free() ? o.name(px) : null),
      drag: {
        first: covers,
        takes: (px, mods) => {
          this.held = free() ? this.gripAt(px, { box: mods.ctrl || mods.shift }) : null;
          const tool = o.tool();
          this.pan = this.held === null && free() && tool !== null && !tool.picks?.() ? px : null;
          return this.held !== null || this.pan !== null;
        },
        move: (from, px, mods) => {
          if (this.spent) return;
          if (this.pan) return this.panTo(px);
          this.last = px;
          if (!this.drag) {
            this.drag = this.held?.start(from) ?? null;
            if (!this.drag) return void (this.spent = true);
          }
          this.drag.move(px, mods);
        },
        end: (keep) => this.end(keep),
      },
    });
  }

  /** Whether a drag runs. */
  get busy(): boolean {
    return this.drag !== null;
  }

  /** A key while a drag runs: Esc and Ctrl+Z call it off, the rest is the drag's. True when a drag runs: every key is its own. */
  key(e: KeyboardEvent): boolean {
    const drag = this.drag;
    if (!drag) return false;
    e.preventDefault();
    if (e.code === 'Escape' || undoes(this.d, e)) this.over(false);
    else if (e.code === 'Enter' || e.code === 'NumpadEnter') this.over(true);
    else if (!drag.key?.(e)) this.modifier(e);
    return true;
  }
  keyUp(e: KeyboardEvent): void {
    this.modifier(e);
  }

  dispose(): void {
    this.end(false);
    this.d.ctx.view.toolPointer.stand(null);
  }

  private sources(): readonly GripSource[] {
    const own = this.o.tool()?.grips;
    return own ? [own, ...this.o.grips] : this.o.grips;
  }
  private gripAt(px: Px, how: Press): GripSource | null {
    return this.sources().find((g) => g.takes(px, how)) ?? null;
  }
  /** Ctrl or Shift went down or up: the drag works its place out again, without waiting for the pointer to move. */
  private modifier(e: KeyboardEvent): void {
    if (this.drag && this.last && /^(Control|Shift|Meta)/.test(e.code)) this.drag.move(this.last, { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey });
  }
  private panTo(px: Px): void {
    const v = this.d.ctx.view.viewport;
    v.orbit = panBy(v.orbit, px[0] - this.pan![0], px[1] - this.pan![1], v.cssSize[1]);
    this.pan = px;
  }
  /** The drag ends while the button is still down. */
  private over(keep: boolean): void {
    const d = this.drag;
    this.drag = null;
    this.spent = true;
    if (keep) d?.release();
    else d?.cancel();
  }
  /** The button was let go, or the press was lost. */
  private end(keep: boolean): void {
    if (this.drag) this.over(keep);
    if (this.pan) this.d.ctx.view.cameraMoved();
    this.pan = null;
    this.held = null;
    this.last = null;
    this.spent = false;
  }
}
