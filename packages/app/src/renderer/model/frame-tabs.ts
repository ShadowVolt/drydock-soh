// SPDX-License-Identifier: MIT
// What each tab shows of the shared view frame (model-workspace.ts viewFrame): the frame is made once and every tab
// places it, so a tab that doesn't use a group hides it here, and the next tab shows it again. The groups are the
// shelf's Move, Rotate and Scale buttons, the shape tools (Loft and the hull tools with their divider), the header's
// Object and Edit pair, Correct UVs (in the header's Options), Symmetry, and Pivot with Orientation. Select, Measure, Annotate and Eraser, the
// element modes (Points, Edges, Faces) and the display toggles show on every tab, so they are not listed.

/** The tabs that place the frame. */
export type FrameTab = 'model' | 'surface' | 'interior' | 'systems' | 'launch';

/** The groups a tab may hide. */
export const FRAME_GROUPS = ['handles', 'shape', 'modes', 'correctUvs', 'symmetry', 'transform'] as const;
export type FrameGroup = (typeof FRAME_GROUPS)[number];

/**
 * The tabs each group is hidden on. Surface works on faces and paint: Parts and Faces in its own header do the Object
 * and Edit pair's work, and its drags only select, so the transform handles go. Systems and Launch shape nothing, so the pair and
 * what steers a move (Symmetry, Pivot, Orientation, Snap, Proportional) don't stand over the view there; the commands work there all the same.
 * Only Model shows the shape tools.
 */
const HIDDEN_ON: Readonly<Record<FrameGroup, readonly FrameTab[]>> = {
  handles: ['surface'],
  shape: ['interior', 'surface', 'systems', 'launch'],
  modes: ['surface', 'systems', 'launch'],
  correctUvs: [],
  symmetry: ['systems', 'launch'],
  transform: ['systems', 'launch'],
};

/** Whether `tab` hides `group`. */
export function hiddenOn(group: FrameGroup, tab: FrameTab): boolean {
  return HIDDEN_ON[group].includes(tab);
}

/** Shows or hides each group's elements as `tab` has them. A group left out is left alone. */
export function applyFrameTab(groups: Partial<Record<FrameGroup, readonly { hidden: boolean | string }[]>>, tab: FrameTab): void {
  for (const g of FRAME_GROUPS) {
    const hide = hiddenOn(g, tab);
    for (const el of groups[g] ?? []) el.hidden = hide;
  }
}

/** The view toolbar's buttons that start a transform handle: Move, Rotate and Scale. */
export const HANDLE_TOOLS: readonly string[] = ['move', 'rotate', 'scale'];

/**
 * The groups of the shared frame that its shelf makes (viewFrame): the shape tools with their divider, and the toolbar's
 * handle buttons. The header adds its own groups beside these.
 */
export function shelfGroups(toolbar: { querySelectorAll<T extends HTMLElement>(selector: string): Iterable<T> }, divider: HTMLElement, shape: HTMLElement): Pick<Record<FrameGroup, HTMLElement[]>, 'shape' | 'handles'> {
  return {
    shape: [divider, shape],
    handles: [...toolbar.querySelectorAll<HTMLElement>('button')].filter((b) => HANDLE_TOOLS.includes(b.dataset.tool ?? '')),
  };
}

/** A tab places the frame: each group shows as the tab has it, then the header shows its own parts again (Correct UVs follows the tab too). */
export function showFrameTab(groups: Partial<Record<FrameGroup, readonly { hidden: boolean | string }[]>>, tab: FrameTab, showHeader: () => void): void {
  applyFrameTab(groups, tab);
  showHeader();
}
