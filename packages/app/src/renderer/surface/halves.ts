// SPDX-License-Identifier: MIT
// Which of Surface's controls stand in which half of the tab, in one list: Materials (what covers the ship: textures, finish, what
// they cost) and Detailing (UVs, layers, sheets, marks and lines). It decides what is on show and nothing else: every
// command works in both. To move a control to the other half, or show it in both, change its line here.
import type { JobOf } from '../../shared/layout';

export type Half = JobOf<'surface'>;

const BOTH = ['materials', 'detailing'] as const;
const MATERIALS = ['materials'] as const;
const DETAILING = ['detailing'] as const;

export const HALVES = {
  // The right column, top to bottom.
  route: BOTH,
  add: MATERIALS,
  apply: MATERIALS,
  pack: DETAILING,
  /** Repeat, and the box for overlays, effects and flat paint: both are about what Apply does. */
  applyOptions: MATERIALS,
  textures: BOTH,
  /** New, in the heading of the textures: a texture, a trim sheet, a display, lettering, a screen style or a design color. */
  make: DETAILING,
  /** The open form of one of those, over the textures. */
  forms: DETAILING,
  finish: MATERIALS,
  /** The slots, and the Memory and Compressed meters. */
  costs: MATERIALS,
  /** The card of the open texture, and that of the strip that is kept lit. */
  opened: DETAILING,
  strip: DETAILING,
  layers: DETAILING,
  /** The picked marks and panel lines. */
  marks: DETAILING,
  /** The design's own screen styles and its colors. */
  styles: DETAILING,
  item: BOTH,
  // The shelf.
  eyedropper: BOTH,
  mark: DETAILING,
  lines: DETAILING,
  lens: DETAILING,
  // The row over the view: Only This Texture, Checker, Density, Stretch and Seams. The rest of it stands in both.
  displays: DETAILING,
} as const satisfies Readonly<Record<string, readonly Half[]>>;

export type SurfaceControl = keyof typeof HALVES;

export const standsIn = (control: SurfaceControl, half: Half): boolean => (HALVES[control] as readonly Half[]).includes(half);

/** Shows the controls of `half` and hides the rest. `keep`: one that stays although it isn't the half's, as something in it is on. */
export function showHalf(controls: Partial<Record<SurfaceControl, readonly { hidden: boolean | string }[]>>, half: Half, keep: (c: SurfaceControl) => boolean = () => false): void {
  for (const [c, els] of Object.entries(controls) as [SurfaceControl, readonly { hidden: boolean | string }[]][]) {
    const away = !standsIn(c, half) && !keep(c);
    for (const el of els) el.hidden = away;
  }
}
