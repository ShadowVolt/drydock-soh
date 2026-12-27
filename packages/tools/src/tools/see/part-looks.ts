// SPDX-License-Identifier: MIT
// render_view's `color_parts` and `only`: parts in colors of their own, and parts drawn alone with the others as faint outlines. The core draws them (render/part_colors.rs).
import type { Design, RenderOptions } from '@drydock-soh/core/api';
import { questions } from '../../questions';
import { ToolRefused } from '../../tool';

/**
 * The two fields as render options: each id once, in the order given. Refuses (ToolRefused, "render_view: ...") an empty list, an entry that is no whole number, a part the design hasn't, and one
 * that `leftOut` holds (the parts the user hid, with as_user).
 */
export function partLooks(d: Design, f: { readonly color_parts?: readonly unknown[]; readonly only?: readonly unknown[] }, leftOut: readonly number[]): Pick<RenderOptions, 'colorParts' | 'only'> {
  if (f.color_parts === undefined && f.only === undefined) return {};
  const held = new Set<number>(Array.from(questions.partTable(d).id));
  const out = new Set(leftOut);
  const ids = (field: 'color_parts' | 'only', list: readonly unknown[]): number[] => {
    if (!list.length) throw new ToolRefused(`render_view: ${field} is empty; name at least one part id`);
    const seen = new Set<number>();
    for (const id of list) {
      if (typeof id !== 'number' || !Number.isInteger(id)) throw new ToolRefused(`render_view: ${field} is a list of part ids, not ${JSON.stringify(id)}`);
      if (!held.has(id)) throw new ToolRefused(`render_view: ${field}: there is no part ${id}`);
      if (out.has(id)) throw new ToolRefused(`render_view: ${field}: part ${id} isn't in the user's view (as_user)`);
      seen.add(id);
    }
    return [...seen];
  };
  return {
    ...(f.color_parts === undefined ? {} : { colorParts: ids('color_parts', f.color_parts) }),
    ...(f.only === undefined ? {} : { only: ids('only', f.only) }),
  };
}
