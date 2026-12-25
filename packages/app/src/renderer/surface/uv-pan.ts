// SPDX-License-Identifier: MIT
// Which presses pan the UV editor (Surface C Task 15). The 3D view's mouse bindings count: a press that orbits or pans
// there slides the texture here (there is nothing to orbit), with Emulate 3 Button Mouse's Alt+left included, all read
// through mouse-map.ts as the view reads them. On top of those: the middle button always, a left press while Space is
// held (a hand tool, as image and vector editors have), and a left press while the header's Pan button is on, where a
// click in place still picks. No DOM: tested in Node.
//
// Prior art: Space-drag and the hand tool in image and vector editors; Blender's Emulate 3 Button Mouse.
import type { Binding } from '../../shared/keys';
import { pressRoles, selectButton, type MouseRole } from '../mouse-map';

/** What a press is for here, as WaitingPress (mouse-map.ts) takes it: its click, and its drag ('pan' where it slides the texture). */
export interface PanRoles {
  click: MouseRole | null;
  drag: 'orbit' | 'pan' | null;
}

/**
 * The roles of a press of `e.button`. `space` (a held Space) turns a press of the select button into a pan with no
 * click; `tool` (the Pan button) into a pan whose click in place still selects. Any other press follows the keymap, and
 * the middle button pans whatever the keymap says.
 */
export function panRoles(
  e: { button: number; shift: boolean; ctrl: boolean; alt: boolean },
  o: { space: boolean; tool: boolean; keymap: readonly Binding[]; emulate: boolean },
): PanRoles {
  if (e.button === selectButton(o.keymap)) {
    if (o.space) return { click: null, drag: 'pan' };
    if (o.tool) return { click: 'select', drag: 'pan' };
  }
  const r = pressRoles(e, ['uv', 'window'], o.keymap, o.emulate);
  if (r.drag) return r;
  if (e.button === 1) return { click: r.click, drag: 'pan' };
  return r;
}
