// SPDX-License-Identifier: MIT
// The place beside the view, left of it with a divider to drag: the UV editor's on any tab (Alt+U), and a form's cross-sections on Model and
// Interior, a hallway's on Interior. One pane has it at a time, by their rank and not by which came first: the UV editor, which only the user opens, then what they are
// drawing. The other waits meanwhile, off the page with all it holds,
// and comes back when the one before it is closed. Each pane keeps a width of its own while the window is open. A frame has one of these
// (`sidePane`): who opens a pane asks here and nowhere else.
//
// Prior art: Blender's areas, where another editor takes the place and the one before is as it was when it comes back.
import { UvSplit, type UvSplitHooks } from '../surface/uv-split';

export type PaneId = 'uv' | 'form' | 'hallway';
/** The one further to the front has the place. */
const FIRST: readonly PaneId[] = ['uv', 'form', 'hallway'];

export class SidePane {
  /** The panes asked for: on the page, or waiting. */
  private readonly panes = new Map<PaneId, { readonly el: HTMLElement; readonly split: UvSplit }>();
  private readonly listeners = new Set<() => void>();
  private now: PaneId | null = null;

  constructor(private readonly frame: HTMLElement) {}

  /** The pane that stands beside the view; null while none does. */
  get shown(): PaneId | null {
    return this.now;
  }

  /** Whether the pane was asked for and not closed since: it is `shown`, or waits for the one that is. */
  has(id: PaneId): boolean {
    return this.panes.has(id);
  }

  /**
   * Puts `el` beside the view, or has it wait while a pane that goes before it is there. `opened` is told once, when it first stands on
   * the page, and `closed` once, as it is hidden; waiting tells neither. `changed` is told as it comes, goes and gets another width.
   */
  show(id: PaneId, el: HTMLElement, hooks: UvSplitHooks = {}): void {
    const had = this.panes.get(id);
    if (had?.el === el) return;
    had?.split.close();
    this.panes.set(id, { el, split: new UvSplit(this.frame, el, hooks, id) });
    this.settle();
  }

  /** Closes a pane, shown or waiting. The one that waited for it comes back. */
  hide(id: PaneId): void {
    const pane = this.panes.get(id);
    if (!pane) return;
    this.panes.delete(id);
    pane.split.close();
    this.settle();
  }

  /** Calls `fn` when another pane is shown, or none; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private settle(): void {
    const next = FIRST.find((id) => this.panes.has(id)) ?? null;
    // Off with the one there first, so that the other gets the frame's whole width to share.
    for (const [id, { split }] of this.panes) if (id !== next) split.wait();
    if (next !== null) this.panes.get(next)!.split.show();
    if (next === this.now) return;
    this.now = next;
    for (const fn of [...this.listeners]) fn();
  }
}

const made = new WeakMap<HTMLElement, SidePane>();

/** The place beside `frame`, the view with its row and shelf (frameStrips().centre): one for the page, whatever tab shows. */
export function sidePane(frame: HTMLElement): SidePane {
  let pane = made.get(frame);
  if (!pane) made.set(frame, (pane = new SidePane(frame)));
  return pane;
}
