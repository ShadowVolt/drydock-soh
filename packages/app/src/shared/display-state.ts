// SPDX-License-Identifier: MIT
// How the 3D view draws the ship: solid, as in the game, as form alone or wireframe, with X-Ray (faces see-through, picked through) and face
// orientation (back faces in red) on or off. View state only: kept per window while it is open, never saved with the
// design and never an undo step; Settings.view is what a new window starts with. Main, the pages and the settings file
// share this file, so it holds data and pure functions only.
//
// Prior art: Blender's viewport shading (Solid, Wireframe), its Toggle X-Ray (see and select through) and its Face
// Orientation overlay.

export interface DisplayState {
  /**
   * 'game': as a finished ship is seen, its rooms by their own light (renderer/view/game-look.ts). 'form': one gray for everything, light that goes
   * with the eye, and a dark line where the surface bends (renderer/view/form-look.ts).
   */
  readonly shading: 'solid' | 'wireframe' | 'game' | 'form';
  readonly xray: boolean;
  readonly faceOrientation: boolean;
}

/** Solid, no X-Ray, no face orientation: as the game's designer draws it. */
export const DEFAULT_DISPLAY: DisplayState = Object.freeze({ shading: 'solid', xray: false, faceOrientation: false });

/** Whether clicks and boxes go through faces: in X-Ray and in wireframe, where the faces don't hide what is behind. */
export function picksThrough(s: DisplayState): boolean {
  return s.xray || s.shading === 'wireframe';
}

/** `s` with one setting flipped: wireframe, the look As in game and Form each turn on, or back to solid; X-Ray and face orientation turn on or off. */
export function toggled(s: DisplayState, what: 'wireframe' | 'game' | 'form' | 'xray' | 'faceOrientation'): DisplayState {
  if (what === 'wireframe' || what === 'game' || what === 'form') return { ...s, shading: s.shading === what ? 'solid' : what };
  return { ...s, [what]: !s[what] };
}

/** Whether the edit overlay and tool previews are hidden behind the faces: not under picksThrough, where they draw over everything. */
export function overlayDepthTest(s: DisplayState): boolean {
  return !picksThrough(s);
}

const isShading = (x: unknown): x is DisplayState['shading'] => x === 'solid' || x === 'wireframe' || x === 'game' || x === 'form';

/** A DisplayState from parsed JSON: each field missing or of the wrong type takes its default, on its own. */
export function displayOf(raw: unknown): DisplayState {
  const o = raw !== null && typeof raw === 'object' && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  return {
    shading: isShading(o.shading) ? o.shading : DEFAULT_DISPLAY.shading,
    xray: typeof o.xray === 'boolean' ? o.xray : DEFAULT_DISPLAY.xray,
    faceOrientation: typeof o.faceOrientation === 'boolean' ? o.faceOrientation : DEFAULT_DISPLAY.faceOrientation,
  };
}

/** Whether `raw` is a whole DisplayState with nothing else in it (a page's settings change must be). */
export function isDisplayState(raw: unknown): raw is DisplayState {
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return false;
  const o = raw as Record<string, unknown>;
  return Object.keys(o).every((k) => k === 'shading' || k === 'xray' || k === 'faceOrientation') &&
    isShading(o.shading) && typeof o.xray === 'boolean' && typeof o.faceOrientation === 'boolean';
}
