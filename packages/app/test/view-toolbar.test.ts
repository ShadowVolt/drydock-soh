// SPDX-License-Identifier: MIT
// The tool shelf's Select button (UI follow-up Task 3): its tooltip says what Select does where the handles are off
// (the Surface tab), where a drag only draws a selection box, and says the usual thing elsewhere; the tip follows the
// handles as they go off and come back.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { makeToolbar, showTool } from '../src/renderer/view/view-toolbar';
import { installFakeDom } from './helpers/fake-dom';

describe('the shelf Select tooltip', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('says what Select does on Surface, and the usual on the other tabs', () => {
    let off = false;
    const tips = new Map<{ title: string }, () => string>();
    const bar = makeToolbar({
      keymap: () => KEYMAP,
      keyTip: (el, text) => {
        tips.set(el, text);
        el.title = text();
      },
      run: () => undefined,
      tool: () => 'select',
      handlesOff: () => off,
    });
    const select = bar.querySelector<HTMLButtonElement>('[data-tool="select"]')!;
    const binding = KEYMAP.find((b) => b.action === 'tool.select')!;
    const usual = TEXT.tools.inGroup(TEXT.tools.tip(binding.way!, withKeys(binding.what, KEYMAP)), TEXT.tools.viewGroup);
    expect(select.title).toBe(usual);
    expect(select.title).toContain(TEXT.tools.drag.select);
    // The handles go off (Surface): the tip names the box, not a move, as the status line does; the shelf follows at once.
    off = true;
    showTool(bar, 'select');
    expect(select.title).not.toBe(usual);
    // Its own whole text, not the usual one with a phrase swapped (a reword of the usual can't break it).
    expect(select.title).toBe(TEXT.tools.inGroup(TEXT.tools.tip(binding.way!, withKeys(TEXT.tools.selectNoHandles, KEYMAP)), TEXT.tools.viewGroup));
    expect(select.title).toContain(TEXT.tools.dragBox);
    expect(select.title).not.toContain(TEXT.tools.drag.select);
    expect(select.title).toContain(TEXT.tools.viewGroup);
    // And back with the Model tab.
    off = false;
    showTool(bar, 'select');
    expect(select.title).toBe(usual);
    // The owner rewords the usual drag text: the Surface tip is its own text and stays right.
    off = true;
    const drag = TEXT.tools.drag as { select: string };
    const was = drag.select;
    drag.select = 'A reworded drag sentence.';
    try {
      expect(tips.get(select)!()).toBe(TEXT.tools.inGroup(TEXT.tools.tip(binding.way!, withKeys(TEXT.tools.selectNoHandles, KEYMAP)), TEXT.tools.viewGroup));
    } finally {
      drag.select = was;
    }
    // A rebinding re-reads the tip with the handles as they are.
    off = true;
    expect(tips.get(select)!()).toContain(TEXT.tools.selectNoHandles);
  });
});
