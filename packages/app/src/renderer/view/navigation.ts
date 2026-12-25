// SPDX-License-Identifier: MIT
// The pointer's click distance and lost captures. Which button orbits, pans or selects is the keymap's (renderer/mouse-map.ts).

/** How far the loop pick's press may move and still be a loop pick, not a drag. */
const LOOP_CLICK_PX = 4;

/**
 * The loop pick's press (select.loop, Alt+left by default): let go within 4 px it picks the loop; past 4 px it is a drag,
 * an orbit with Emulate 3 Button Mouse on, else an ordinary press with Alt held (mouse-map.ts pressRoles).
 */
export function altClickIsLoop(down: readonly [number, number], up: readonly [number, number]): boolean {
  return Math.hypot(up[0] - down[0], up[1] - down[1]) <= LOOP_CLICK_PX;
}

/** A press that ends within 3 px of where it began is a click. */
export function isClick(down: readonly [number, number], up: readonly [number, number]): boolean {
  return Math.hypot(up[0] - down[0], up[1] - down[1]) <= 3;
}

/**
 * Whether a lost pointer capture should drop the press it ended: only while a button is still held (`buttons`, the
 * event's), when the system took the pointer mid-press. Capture is also lost after every normal release, whose press
 * pointerup has already finished.
 */
export function lostCaptureDrops(buttons: number): boolean {
  return buttons !== 0;
}
