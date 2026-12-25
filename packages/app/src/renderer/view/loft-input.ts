// SPDX-License-Identifier: MIT
// What the view asks of a new form while Loft is on (view-pane.ts pickStations, model/form/form-view.ts).
import type * as THREE from 'three';

/**
 * What a new form does with the view's pointer until it is changed in its pane: a click places a cross-section, a
 * press on a ring or dot (`grab`, true when it took one, and then never a click) is dragged through `drag` and ended
 * by `drop` (kept or put back), the pointer at rest goes to `hover`, X or Delete to `remove` (true when a ring was under
 * the pointer), and Esc to `cancel`.
 */
export interface LoftInput {
  click(ray: THREE.Ray): void;
  cancel(): void;
  grab(px: [number, number]): boolean;
  drag(px: [number, number], mods: { shift: boolean; ctrl: boolean }): void;
  drop(keep: boolean): void;
  hover(px: [number, number]): void;
  remove(px: [number, number]): boolean;
}
