// SPDX-License-Identifier: MIT
// A pane beside the view, for the UV editor first (Surface B Task 4, design 2026-12-14 §4.1): the Surface header's UVs button
// (and uv.editor, Alt+U) opens the editor left of the 3D view, with a divider between them to drag. Its width is kept
// for the window's life, whichever design is open, and never saved. Closing it tells the owner, which disposes the
// editor and its renderer, so no second WebGL context stays alive. A form's sections stand in the same place with a width of its own;
// which of them has it is view/side-pane.ts's to say, and it alone makes these.
//
// Prior art: Blender's area split (the UV Editing workspace: the UV editor left of the 3D viewport), a split pane's
// divider dragged to resize.

/** The narrowest width the editor first opens at (T5: it opens at 45% of the frame's width, and no less than this). */
export const UV_SPLIT_START_PX = 420;
/** The share of the frame's width the editor first opens at. */
const START_SHARE = 0.45;
const MIN_PX = 200;
const MAX_SHARE = 0.75;
/** The divider's width, which the view and the editor share a frame with. */
const DIVIDER_PX = 4;
/** The narrowest the editor gets when the window leaves the view too little: below it the view gives way instead. */
const FLOOR_PX = 120;

/**
 * The editor's width in a frame `room` px wide when `want` is asked for, and the view must keep `viewMin` px (what its
 * header's widest group needs; 0 asks nothing of it). The editor takes no more than three quarters of the frame (its
 * first width of 420 px stands in a frame too small for that) and no less than 200 px; then the view keeps its least, so the editor gives way first, down to its floor of
 * 120 px. In a window too small for both, the view takes what the editor's floor leaves.
 */
export function editorWidth(want: number, room: number, viewMin: number): number {
  // A frame of no known width asks nothing. In a small one the first width (420 px) still stands, past three quarters.
  if (!(room > 0)) return Math.max(MIN_PX, want);
  const share = room * MAX_SHARE;
  const cap = share > MIN_PX ? Math.max(share, Math.min(want, UV_SPLIT_START_PX)) : want;
  const usual = Math.max(MIN_PX, Math.min(want, cap));
  return fitted(usual, room, viewMin);
}

/** `w` kept off the view's least: what is left of the frame after the divider and `viewMin`, never under the floor. */
function fitted(w: number, room: number, viewMin: number): number {
  if (!(viewMin > 0) || !(room > 0)) return w;
  return Math.max(FLOOR_PX, Math.min(w, room - DIVIDER_PX - viewMin));
}

/** The width the window last gave each pane, by its name: kept while the window is open, never saved; none until it first opens. */
const kept = new Map<string, number>();

export interface UvSplitHooks {
  /** The editor opened: make what it shows. */
  opened?(): void;
  /** The editor closed: dispose what it made (its renderer). */
  closed?(): void;
  /** Told after a toggle, a wait or a divider drag. */
  changed?(): void;
  /** The width the view must keep, in px: its header's widest single group. Asked as the frame changes; left out, none. */
  viewMin?(): number;
}

export class UvSplit {
  private readonly divider: HTMLElement;
  private isOpen = false;
  /** Opened and not closed since, on the page or waiting. */
  private begun = false;
  private drag: { x: number; w: number } | null = null;
  /** The width shown now: the kept one, held off the view's least. */
  private shown: number | null = null;
  private readonly onResize = (): void => this.fit();
  /** Watches the frame's parent while the editor is open: its width changes with the right panel's splitter, not only the window. */
  private watch: ResizeObserver | null = null;

  constructor(private readonly frame: HTMLElement, private readonly editor: HTMLElement, private readonly hooks: UvSplitHooks = {}, private readonly id = 'uv') {
    this.editor.classList.add('uv-split-editor');
    this.divider = document.createElement('div');
    this.divider.className = 'uv-split-divider';
    this.divider.setAttribute('role', 'separator');
    this.divider.setAttribute('aria-orientation', 'vertical');
    this.divider.addEventListener('pointerdown', (e) => {
      const ev = e as PointerEvent;
      this.drag = { x: ev.clientX, w: this.widthPx };
      (this.divider as { setPointerCapture?(id: number): void }).setPointerCapture?.(ev.pointerId);
    });
    this.divider.addEventListener('pointermove', (e) => {
      if (!this.drag) return;
      this.widthPx = this.drag.w + ((e as PointerEvent).clientX - this.drag.x);
    });
    const end = (): void => {
      this.drag = null;
    };
    this.divider.addEventListener('pointerup', end);
    this.divider.addEventListener('pointercancel', end);
  }

  /** It stands on the page. */
  get open(): boolean {
    return this.isOpen;
  }

  /** The editor's width in CSS px: the window's kept one, held off the view's least. Setting it keeps it, within the bounds. */
  get widthPx(): number {
    return this.shown ?? kept.get(this.id) ?? this.startPx();
  }
  private room(): number {
    return this.frame.parentElement?.getBoundingClientRect().width ?? 0;
  }
  /** Shows the kept width now: held off the view's least in this frame. The kept width itself stays, for a wider window. */
  private apply(): void {
    // The first width is kept once the frame has one: a pane opened with its tab comes before the tab is laid out.
    if (!kept.has(this.id) && this.room() > 0) kept.set(this.id, this.startPx());
    const w = Math.round(editorWidth(kept.get(this.id) ?? this.startPx(), this.room(), this.hooks.viewMin?.() ?? 0));
    this.shown = w;
    this.editor.style.width = `${w}px`;
    this.editor.style.flex = `0 0 ${w}px`;
  }
  /** The frame changed (the window was resized): the editor gives way, or takes its kept width back. */
  fit(): void {
    if (!this.isOpen) return;
    this.apply();
    this.hooks.changed?.();
  }
  /** The first width: 45% of the frame's width, 420 px at least and the drag's widest at most. */
  private startPx(): number {
    const room = this.frame.parentElement?.getBoundingClientRect().width ?? 0;
    return Math.round(Math.max(UV_SPLIT_START_PX, Math.min(room * START_SHARE, room * MAX_SHARE)));
  }
  set widthPx(w: number) {
    kept.set(this.id, Math.round(editorWidth(w, this.room(), 0)));
    this.apply();
    this.hooks.changed?.();
  }

  /** Opens the editor left of the view, or closes it. */
  toggle(): void {
    if (this.isOpen) this.close();
    else this.show();
  }

  /** Opens it, or puts it back where it waited. */
  show(): void {
    const parent = this.frame.parentElement;
    if (!parent || this.isOpen) return;
    this.isOpen = true;
    this.apply();
    // Left of the view: the editor, then the divider, then the frame where it was.
    parent.insertBefore(this.editor, this.frame);
    parent.insertBefore(this.divider, this.frame);
    window.addEventListener?.('resize', this.onResize);
    // The parent's width does not depend on the editor's (the editor shares it), so a fit never sets off another.
    if (typeof ResizeObserver !== 'undefined') {
      this.watch = new ResizeObserver(() => this.fit());
      this.watch.observe(parent);
    }
    if (!this.begun) {
      this.begun = true;
      this.hooks.opened?.();
    }
    this.hooks.changed?.();
  }

  /** Closes it: the editor leaves the page and its owner disposes what it made. */
  close(): void {
    if (!this.begun) return;
    this.begun = false;
    this.leave();
    this.hooks.closed?.();
    this.hooks.changed?.();
  }

  /** Off the page while another pane has the place: what it holds stays, and `show` puts it back. */
  wait(): void {
    if (!this.isOpen) return;
    this.leave();
    this.hooks.changed?.();
  }

  private leave(): void {
    if (!this.isOpen) return;
    this.isOpen = false;
    this.drag = null;
    this.shown = null;
    window.removeEventListener?.('resize', this.onResize);
    this.watch?.disconnect();
    this.watch = null;
    this.editor.remove();
    this.divider.remove();
  }

  /** The divider (for tests and the stylesheet). */
  get dividerElement(): HTMLElement {
    return this.divider;
  }
}

/** Forgets the kept widths, for a test to start from the window's first. */
export function resetUvSplitWidth(): void {
  kept.clear();
}
