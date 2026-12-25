// SPDX-License-Identifier: MIT
// The detail tools (snapping to geometry, Slide, proportional editing, the knife), each with one switch, all on. While one is off,
// nobody is offered the tool: its rows are left out of the keymap (so of F1, F3 and Preferences), the menus, the shelf and the
// registry. core-rs/rust/src/build/hull/DETAIL.md has their rules. The file goes once the four have been tested.
import type { ActionId } from './keys';

export type DetailTool = 'snapping' | 'slide' | 'proportional' | 'knife';

export const DETAIL_TOOLS: Readonly<Record<DetailTool, boolean>> = Object.freeze({
  snapping: true,
  slide: true,
  proportional: true,
  knife: true,
});

const PREFIXES: readonly (readonly [string, DetailTool])[] = [['snapping.', 'snapping'], ['proportional.', 'proportional'], ['knife.', 'knife'], ['slide.', 'slide']];
const NAMED: Readonly<Partial<Record<ActionId, DetailTool>>> = {
  'mesh.slide': 'slide',
  'transform.reachUp': 'proportional',
  'transform.reachDown': 'proportional',
  'tool.knife': 'knife',
  'hull.knifeCut': 'knife',
};

/** Whether action `a` can be offered: false only for a detail tool that is switched off. */
export function offered(a: ActionId): boolean {
  const tool = NAMED[a] ?? PREFIXES.find(([p]) => a.startsWith(p))?.[1];
  return tool === undefined || DETAIL_TOOLS[tool];
}
