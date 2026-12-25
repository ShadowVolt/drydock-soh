// SPDX-License-Identifier: MIT
// Letting go of a line of places while it is drawn (Outline, Corridor, Split Room, Lift, Stairs): the loose stretch follows
// the pointer until a right click or Esc stops it. What is clicked stays, shown as it would be made; the view can be turned and the
// panel used, Enter or the button makes it, a click on the last place takes the line up again, and another Esc throws it away.
// A double click ends the line and makes it at once.
import type { Px } from './deps';

/** Two clicks of a double click are no further apart than this, in time and on screen. */
const DOUBLE_MS = 400;
const DOUBLE_PX = 5;

export class LineEnd {
  private last: { readonly px: Px; readonly at: number } | null = null;
  /** Nothing follows the pointer. */
  stopped = false;

  /** A click that put a place at `px`: the next one there may be the second of a double click. */
  put(px: Px): void {
    this.last = { px, at: performance.now() };
  }
  /** Whether a click at `px` is the second of a double click whose first put a place. Asked once a click. */
  twice(px: Px): boolean {
    const was = this.last;
    this.last = null;
    return was !== null && performance.now() - was.at < DOUBLE_MS && Math.hypot(px[0] - was.px[0], px[1] - was.px[1]) <= DOUBLE_PX;
  }
  /** Stops following; false when it had stopped. */
  stop(): boolean {
    const was = this.stopped;
    this.stopped = true;
    return !was;
  }
  /** Follows again, for a new line or the one taken up. */
  go(): void {
    this.stopped = false;
    this.last = null;
  }
}
