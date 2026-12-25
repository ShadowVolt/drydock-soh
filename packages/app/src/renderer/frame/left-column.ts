// SPDX-License-Identifier: MIT
// The left column. It lies over the edge of the 3D view, as the tool shelf does, so the view keeps its size and the ship
// stays where it is on a change of tab. It is there only when it holds something: the showing tab's own list (Interior's
// rooms), else the files (the project's designs, copies kept after a crash, the Game library) when there are any. One width for all
// tabs, which the user drags, and a button that folds it to a narrow strip. #model-stage's --left-now is the room it takes now.
import { LEFT_WIDTHS } from '../../shared/layout';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import type { LayoutStore } from './layout-store';

/** The folded column's strip, in px. */
const FOLDED = 22;

export class LeftColumn {
  readonly element = document.createElement('aside');
  private readonly body = document.createElement('div');
  private readonly fold = document.createElement('button');
  private readonly grip = document.createElement('div');
  private list: HTMLElement | null = null;
  private filesHold = false;
  private width: number;
  /** Folded by hand, or for want of room while the guide is open: only the first is saved. */
  private folded: boolean;
  private crowded = false;

  /** `files` is the page's own list; `holdsFiles` says when it has something. */
  constructor(private readonly files: HTMLElement, private readonly layout: LayoutStore) {
    this.width = layout.now.leftWidth;
    this.folded = layout.now.leftFolded;
    this.element.id = 'left';
    this.body.className = 'left-body';
    this.fold.type = 'button';
    this.fold.className = 'left-fold';
    this.fold.append(icon('chevron-right'));
    this.fold.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
    this.fold.addEventListener('click', () => this.turn());
    this.grip.className = 'left-grip';
    this.grip.title = TEXT.model.resize;
    this.grip.addEventListener('pointerdown', (e) => this.drag(e as PointerEvent));
    this.body.append(files); // always in it, out of sight when it isn't on show
    this.element.append(this.fold, this.body, this.grip);
    this.draw();
  }

  /** The showing tab's own list, or null for the files. */
  show(list: HTMLElement | null): void {
    if (this.list !== list) this.list?.remove();
    this.list = list;
    if (list) this.body.append(list);
    this.draw();
  }

  /** Whether the files hold something: a project is open, or copies were kept. */
  holdsFiles(on: boolean): void {
    if (on === this.filesHold) return;
    this.filesHold = on;
    this.draw();
  }

  /** The guide opened with little room left (`on`), or closed: the column folds first, and comes back after. The user can unfold it meanwhile. */
  crowd(on: boolean): void {
    if (on === this.crowded) return;
    this.crowded = on;
    this.draw();
  }

  private turn(): void {
    const closed = this.folded || this.crowded;
    this.crowded = false;
    this.folded = !closed;
    this.layout.change({ leftFolded: this.folded });
    this.draw();
  }

  private draw(): void {
    this.element.hidden = this.list === null && !this.filesHold;
    this.files.hidden = this.list !== null || !this.filesHold;
    const folded = this.folded || this.crowded;
    this.body.hidden = this.grip.hidden = folded;
    this.element.classList.toggle('folded', folded);
    this.fold.title = folded ? TEXT.frame.unfoldLeft : TEXT.frame.foldLeft;
    this.fold.setAttribute('aria-label', this.fold.title);
    this.fold.setAttribute('aria-expanded', String(!folded));
    this.room();
  }

  private room(): void {
    const px = this.element.hidden ? 0 : this.folded || this.crowded ? FOLDED : this.width;
    // On the page, as the right column's width is: the stage may not be placed yet.
    document.documentElement?.style?.setProperty('--left-now', `${px}px`);
  }

  private drag(e: PointerEvent): void {
    if (e.button !== 0) return;
    e.preventDefault();
    this.grip.setPointerCapture(e.pointerId);
    const left = this.element.getBoundingClientRect().left;
    const move = (m: PointerEvent): void => {
      this.width = Math.round(Math.min(LEFT_WIDTHS[1], Math.max(LEFT_WIDTHS[0], m.clientX - left)));
      this.room();
    };
    const up = (): void => {
      this.grip.removeEventListener('pointermove', move);
      this.grip.removeEventListener('pointerup', up);
      this.grip.removeEventListener('pointercancel', up);
      this.layout.change({ leftWidth: this.width });
    };
    this.grip.addEventListener('pointermove', move);
    this.grip.addEventListener('pointerup', up);
    this.grip.addEventListener('pointercancel', up);
  }
}
