// SPDX-License-Identifier: MIT
// What a key or a lost pointer means for staying in Preview, and where one stands who starts over. Apart from preview-mode.ts so that each
// answer is checked without a page.
import * as THREE from 'three';
import type { ActionId } from '../../shared/keys';
import { threeOf, type PlacedEye } from './between';

/** Who is outside is left behind when they are this far from the ship's origin, in feet, and it goes faster than this, in ft/s. */
export const BEHIND_FT = 100;
export const BEHIND_FT_S = 10;

/** An eye's height over a body's origin, which is its middle, in feet. */
const EYE_OVER_ORIGIN_FT = 2.5;

export type LockLost = 'pause' | 'screen' | 'free';

/**
 * What the pointer's loss means. The browser takes it on Esc, whose press then never comes, and on the window being left. It takes Shift+Esc the
 * same way, which hides the screen elements. Esc alone only lets the cursor go: what it closes, and that it leaves, is for the next one (escape).
 */
export function lockLost(focused: boolean, shift: boolean): LockLost {
  if (!focused) return 'pause';
  return shift ? 'screen' : 'free';
}

/**
 * What Esc does as a key: first it frees the mouse, then it closes what is open (a menu of the bar, then a window), and only then it leaves. `free`:
 * the cursor is free, or the ship stands still and never held it.
 */
export function escape(free: boolean, menu: boolean, covered: boolean): 'free' | 'closeMenu' | 'closeWindow' | 'leave' {
  if (!free) return 'free';
  return menu ? 'closeMenu' : covered ? 'closeWindow' : 'leave';
}

/** The numpad's Enter leaves where one stands, but over a window or the list it is their Enter: it lies beside the arrows that work them. */
export function overWindow(action: ActionId, code: string, covered: boolean): ActionId {
  return covered && action === 'preview.leaveHere' && code === 'NumpadEnter' ? 'preview.cursor' : action;
}

/** The eyes of a body (16 numbers row by row, as a frame has it), level, looking the way it faces. */
export function eyesOf(body: ArrayLike<number>, near: number): PlacedEye {
  const b = threeOf(body);
  const [right, ahead, up] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  b.extractBasis(right, ahead, up);
  const at = new THREE.Matrix4().makeBasis(right, up, ahead.clone().negate());
  at.setPosition(new THREE.Vector3().setFromMatrixPosition(b).addScaledVector(up, EYE_OVER_ORIGIN_FT));
  return { at, near };
}

/**
 * Who of the crew the ship has flown off without, from those in `was`: one who is outside (`outside`, 1) and far from it while it goes, until they are
 * aboard again. `at`: twelve numbers a person, row by row, in the ship's frame (PreviewPeople).
 */
export function leftBehind(was: ReadonlySet<number>, outside: ArrayLike<number>, at: ArrayLike<number>, speedFtS: number): Set<number> {
  const out = new Set<number>();
  for (let who = 0; who < outside.length; who++) {
    const far = (): boolean => Math.hypot(at[who * 12 + 3]!, at[who * 12 + 7]!, at[who * 12 + 11]!) >= BEHIND_FT;
    if (outside[who] && (was.has(who) || (speedFtS >= BEHIND_FT_S && far()))) out.add(who);
  }
  return out;
}
