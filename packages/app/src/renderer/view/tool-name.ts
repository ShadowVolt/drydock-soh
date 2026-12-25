// SPDX-License-Identifier: MIT
// The tool shelf names its active tool beside the icon, as Blender's tool header does, and only that one: the other
// buttons stay icons. This says which tool that is and what it is called; the shelf's CSS floats the word over the
// view's edge. No DOM here beyond the buttons it is handed.
import { HULL_TOOL_LIST } from '../../shared/hull-tool-list';
import { TEXT } from '../../shared/text';

/** The words the Shift+Space menu and the tooltips use for each tool, by the id the shelf's buttons carry. */
const NAMES: Readonly<Record<string, string>> = Object.freeze({
  select: TEXT.tools.select,
  move: TEXT.tools.move,
  rotate: TEXT.tools.rotate,
  scale: TEXT.tools.scale,
  measure: TEXT.measure.tool,
  annotate: TEXT.sketch.tool,
  eraser: TEXT.sketch.eraser,
  loft: TEXT.loft.tool,
  ...Object.fromEntries(HULL_TOOL_LIST.map((t) => [t.op, TEXT.hullTools[t.op]])),
});

/** A tool's name; the empty string for an id the shelf doesn't know. */
export function toolName(id: string): string {
  return NAMES[id] ?? '';
}

/** The tool the shelf names: the one open in the tool slot (Loft or a hull tool) when there is one, else the view's. */
export function namedTool(viewTool: string, slot: string | null): string {
  return slot ?? viewTool;
}

/** What markNamed needs of a shelf button. */
interface NamedButton {
  dataset: { tool?: string | undefined };
  classList: { toggle(name: string, on: boolean): unknown };
}

/** Gives the `named` class, which shows the button's word, to the button of tool `id` and takes it off the rest. */
export function markNamed(buttons: Iterable<NamedButton>, id: string): void {
  for (const b of buttons) b.classList.toggle('named', b.dataset.tool === id);
}
