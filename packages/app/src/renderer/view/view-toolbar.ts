// SPDX-License-Identifier: MIT
// The tool shelf on the 3D view's left edge (moved out of view-pane.ts): the handles' tools, the measure tool, and the
// Annotate tool and the Eraser. Each button runs its tool's action in the view's mode; the view marks the one on.
import { withKeys, type ActionId, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon, type IconName } from '../icons';
import type { ViewTool } from './view-pane';

/** Each button whose tooltip depends on the view's state, with the call that makes it read the state again. */
const retips = new WeakMap<HTMLElement, () => void>();

/** The handles' tools on the shelf, first; SHELF_ACTIONS gives every shelf tool's action. */
const HANDLE_TOOLS = ['select', 'move', 'rotate', 'scale'] as const;
export const SHELF_ACTIONS: Readonly<Record<ViewTool, ActionId>> = { select: 'tool.select', move: 'tool.move', rotate: 'tool.rotate', scale: 'tool.scale', measure: 'tool.measure', annotate: 'tool.annotate', eraser: 'tool.eraser' };

/** What the shelf needs of the view: the keymap its tips name, the tip maker, running an action in the view's mode, and the tool on now. */
export interface ToolbarDeps {
  keymap(): readonly Binding[];
  keyTip(el: { title: string }, text: () => string): void;
  run(a: ActionId): void;
  tool(): ViewTool;
  /** Whether the handles are off (the Surface tab): a drag only draws a selection box. */
  handlesOff(): boolean;
}

/** The shelf's element, its buttons made. */
export function makeToolbar(o: ToolbarDeps): HTMLElement {
  const bar = document.createElement('div');
  bar.id = 'tools';
  bar.setAttribute('role', 'toolbar');
  bar.setAttribute('aria-label', TEXT.tools.viewGroup);
  for (const tool of HANDLE_TOOLS) {
    const action = SHELF_ACTIONS[tool];
    const b = o.keymap().find((x) => x.action === action)!;
    const button = document.createElement('button');
    button.type = 'button';
    button.dataset.tool = tool;
    const label = document.createElement('span');
    label.className = 'label';
    label.textContent = b.way!;
    button.append(icon(tool as IconName), label);
    // Select's tip has a text of its own where the handles are off: no move, only a box (the tip follows, showTool).
    const what = (): string => (tool === 'select' && o.handlesOff() ? TEXT.tools.selectNoHandles : b.what);
    const tip = (): string => TEXT.tools.inGroup(TEXT.tools.tip(b.way!, withKeys(what(), o.keymap())), TEXT.tools.viewGroup);
    o.keyTip(button, tip);
    if (tool === 'select') retips.set(button, () => o.keyTip(button, tip));
    // The keys stay with the view: a button never takes the focus, so Space or Enter can't press it again.
    button.addEventListener('mousedown', (e) => e.preventDefault());
    button.addEventListener('click', () => o.run(action));
    bar.append(button);
  }
  // The measure tool beside them: its clicks pick points to measure between, in object and edit mode.
  const m = document.createElement('button');
  m.type = 'button';
  m.dataset.tool = 'measure';
  const label = document.createElement('span');
  label.className = 'label';
  label.textContent = TEXT.measure.tool;
  m.append(icon('ruler'), label);
  o.keyTip(m, () => TEXT.tools.inGroup(withKeys(TEXT.measure.tip, o.keymap()), TEXT.tools.viewGroup));
  m.addEventListener('mousedown', (e) => e.preventDefault());
  m.addEventListener('click', () => o.run(o.tool() === 'measure' ? 'tool.move' : 'tool.measure'));
  bar.append(m);
  // The Annotate tool and the Eraser after it: their drags draw and erase sketch strokes (Blender's Annotate tools).
  for (const [tool, name, word, tip] of [['annotate', 'pencil', TEXT.sketch.tool, TEXT.sketch.tip], ['eraser', 'eraser', TEXT.sketch.eraser, TEXT.sketch.eraserTip]] as const) {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.tool = tool;
    const l = document.createElement('span');
    l.className = 'label';
    l.textContent = word;
    b.append(icon(name), l);
    b.title = TEXT.tools.inGroup(tip, TEXT.tools.viewGroup);
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => o.run(SHELF_ACTIONS[o.tool() === tool ? 'move' : tool]));
    bar.append(b);
  }
  return bar;
}

/** Marks `tool`'s button on and the others off, and has the tips that follow the view's state read it again. */
export function showTool(bar: HTMLElement, tool: string): void {
  for (const b of bar.querySelectorAll<HTMLButtonElement>('button')) {
    retips.get(b)?.();
    const on = b.dataset.tool === tool;
    b.classList.toggle('on', on);
    b.setAttribute('aria-pressed', String(on));
  }
}
