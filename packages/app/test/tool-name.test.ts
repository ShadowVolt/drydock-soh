// SPDX-License-Identifier: MIT
// The shelf names its active tool beside the icon (renderer/view/tool-name.ts), without the DOM: which tool is
// named after each way the tool changes, that the word is the menu's and the tooltips', and that one button carries it.
import { describe, expect, it } from 'vitest';
import { HULL_TOOL_LIST } from '../src/shared/hull-tool-list';
import { TEXT } from '../src/shared/text';
import { KEYMAP } from '../src/shared/keys';
import { markNamed, namedTool, toolName } from '../src/renderer/view/tool-name';
import { toolMenuChoices } from '../src/renderer/view/tool-menu';
import { HULL_TOOLS } from '../src/renderer/model/hull-tools';

describe("the active tool's name on the shelf", () => {
  it("is the tool menu's word for each tool, in sentence case", () => {
    const menu = toolMenuChoices({ loft: true, hull: 'object' }, KEYMAP);
    for (const c of menu.filter((x) => !x.id.startsWith('hull.') && !x.id.startsWith('object.'))) expect(toolName(c.id)).toBe(c.label);
    for (const t of HULL_TOOLS) expect(toolName(t.op)).toBe(t.name);
    expect(toolName('select')).toBe(TEXT.tools.select);
    expect(toolName('eraser')).toBe(TEXT.sketch.eraser);
    expect(toolName('measure')).toBe(TEXT.measure.tool);
    for (const id of ['select', 'move', 'rotate', 'scale', 'measure', 'annotate', 'eraser', 'loft', ...HULL_TOOL_LIST.map((t) => t.op)]) {
      const n = toolName(id);
      expect(n.length).toBeGreaterThan(0);
      expect(n).toBe(n[0]!.toUpperCase() + n.slice(1));
    }
  });

  it('follows the view tool when nothing is open in the tool slot, and the slot tool while one is', () => {
    // a click on the shelf, a key (W G R S M) or the Shift+Space menu all end in the view's tool changing
    for (const tool of ['select', 'move', 'rotate', 'scale', 'measure', 'annotate', 'eraser'] as const) expect(namedTool(tool, null)).toBe(tool);
    // Loft or a hull tool opened (button, key, menu, Claude) takes the name; closed, the view tool's returns
    expect(namedTool('move', 'loft')).toBe('loft');
    expect(namedTool('rotate', 'loopCut')).toBe('loopCut');
    expect(namedTool('rotate', null)).toBe('rotate');
  });

  it('marks exactly one button, and none for a tool the shelf has no button for', () => {
    const mk = (id: string) => ({ dataset: { tool: id }, on: false, classList: { toggle(_c: string, on: boolean) { this.on = on; } } as { on?: boolean; toggle(c: string, on: boolean): void } });
    const buttons = ['select', 'move', 'rotate', 'scale', 'measure', 'annotate', 'eraser', 'loft', 'loopCut'].map(mk);
    const marked = (): string[] => buttons.filter((b) => (b.classList as { on?: boolean }).on).map((b) => b.dataset.tool);
    markNamed(buttons as never, namedTool('move', null));
    expect(marked()).toEqual(['move']);
    markNamed(buttons as never, namedTool('measure', null));
    expect(marked()).toEqual(['measure']);
    markNamed(buttons as never, namedTool('measure', 'loopCut'));
    expect(marked()).toEqual(['loopCut']);
    markNamed(buttons as never, namedTool('measure', null));
    expect(marked()).toEqual(['measure']);
  });
});
