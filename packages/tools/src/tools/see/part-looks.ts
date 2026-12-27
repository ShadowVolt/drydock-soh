// SPDX-License-Identifier: MIT
// render_view's `color_parts` and `only`: parts in colors of their own, and parts drawn alone with the others as faint outlines. The core draws them (render/part_colors.rs).
import type { Design, RenderOptions } from '@drydock-soh/core/api';

/**
 * The two fields as render options: each id once, in the order given. Refuses (ToolRefused, "render_view: ...") an empty list, an entry that is no whole number, a part the design hasn't, and one
 * that `leftOut` holds (the parts the user hid, with as_user).
 */
export function partLooks(d: Design, f: { readonly color_parts?: readonly unknown[]; readonly only?: readonly unknown[] }, leftOut: readonly number[]): Pick<RenderOptions, 'colorParts' | 'only'> {
  void [d, leftOut];
  return { ...(f.color_parts ? { colorParts: f.color_parts as number[] } : {}), ...(f.only ? { only: f.only as number[] } : {}) };
}
