// SPDX-License-Identifier: MIT
// The tool shelf's box on the view's left edge, as Blender's toolbar: icons, and each tool's name beside its icon once it
// is dragged wider. The grip on its right edge drags it, a double click or Enter on the grip switches, and the arrow keys
// widen and narrow it. The width is kept (shared/layout.ts), apart for the tabs whose names show from the start
// (Interior), so that naming the tools there leaves the others as they were. The buttons in it are the view's and the tabs';
// a button names itself by its .label, or else by its aria-label (index.html).
import { SHELF_ICONS, SHELF_NAMED, shelfWidthOf, type EditorLayout } from '../../shared/layout';
import { TEXT } from '../../shared/text';
import type { FrameTab } from '../model/frame-tabs';
import type { LayoutStore } from './layout-store';

/** The tabs whose names show from the start. */
const NAMED_FIRST: readonly FrameTab[] = ['interior'];
/** What an arrow key widens or narrows the named shelf by, in px. */
const STEP = 16;

export class ToolShelf {
  readonly element = document.createElement('div');
  private readonly grip = document.createElement('div');
  private key: 'shelfWidth' | 'namedShelfWidth' = 'shelfWidth';
  private readonly told = new Set<() => void>();

  constructor(private readonly layout: LayoutStore) {
    this.element.id = 'model-shelf';
    this.grip.className = 'shelf-grip';
    this.grip.title = TEXT.frame.shelfGrip;
    this.grip.tabIndex = 0;
    this.grip.setAttribute('role', 'separator');
    this.grip.setAttribute('aria-orientation', 'vertical');
    this.grip.setAttribute('aria-label', TEXT.frame.shelfGrip);
    this.grip.addEventListener('pointerdown', (e) => this.drag(e as PointerEvent));
    this.grip.addEventListener('dblclick', () => this.turn());
    this.grip.addEventListener('keydown', (e) => this.pressed(e as KeyboardEvent));
    this.element.append(this.grip);
    this.draw(this.width);
  }

  /** Tab `tab` shows the shelf: it takes that tab's kept width. */
  tab(tab: FrameTab): void {
    this.key = NAMED_FIRST.includes(tab) ? 'namedShelfWidth' : 'shelfWidth';
    this.draw(this.width);
  }

  /** Whether the names show now. */
  get named(): boolean {
    return this.width > SHELF_ICONS;
  }

  /** Calls `fn` after the width was changed or another tab's was taken; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private get width(): number {
    return this.layout.now[this.key];
  }

  private keep(px: number): void {
    const part: Partial<EditorLayout> = { [this.key]: px };
    this.layout.change(part);
    this.draw(px);
  }

  /** Icons to names, or back: the grip's double click and Enter, and a tab's fold button. */
  turn(): void {
    this.keep(this.named ? SHELF_ICONS : SHELF_NAMED);
  }

  private draw(px: number): void {
    this.element.classList.toggle('names', px > SHELF_ICONS);
    this.element.style.width = `${px}px`;
    this.grip.setAttribute('aria-valuenow', String(px));
    for (const fn of [...this.told]) fn();
  }

  private pressed(e: KeyboardEvent): void {
    if (e.code === 'Enter' || e.code === 'NumpadEnter' || e.code === 'Space') this.turn();
    // From icons one step opens the names; a step narrower than the narrowest names goes back to icons.
    else if (e.code === 'ArrowRight') this.keep(this.width > SHELF_ICONS ? shelfWidthOf(this.width + STEP) : SHELF_NAMED);
    else if (e.code === 'ArrowLeft') this.keep(shelfWidthOf(this.width - STEP));
    else return;
    // The key is the grip's: it must not reach the view's keys.
    e.preventDefault();
    e.stopPropagation();
  }

  private drag(e: PointerEvent): void {
    if (e.button !== 0) return;
    e.preventDefault();
    this.grip.setPointerCapture(e.pointerId);
    const left = this.element.getBoundingClientRect().left;
    let px = this.width;
    const move = (m: PointerEvent): void => {
      px = shelfWidthOf(m.clientX - left);
      this.draw(px);
    };
    const up = (): void => {
      this.grip.removeEventListener('pointermove', move);
      this.grip.removeEventListener('pointerup', up);
      this.grip.removeEventListener('pointercancel', up);
      if (px !== this.width) this.keep(px);
    };
    this.grip.addEventListener('pointermove', move);
    this.grip.addEventListener('pointerup', up);
    this.grip.addEventListener('pointercancel', up);
  }
}
