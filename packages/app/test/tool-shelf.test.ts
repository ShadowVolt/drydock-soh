// SPDX-License-Identifier: MIT
// The tool shelf's two groups, without the DOM (the smoke test checks the divider in the real window): the group names
// and the tooltip maker every shelf button's tip goes through.
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';

describe('the tool shelf groups', () => {
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('has two named groups, and a tooltip ends with its group name in parentheses', () => {
    expect(TEXT.tools.viewGroup).not.toBe(TEXT.tools.shapeGroup);
    for (const group of [TEXT.tools.viewGroup, TEXT.tools.shapeGroup]) {
      const tip = TEXT.tools.inGroup(TEXT.tools.tip(TEXT.actions['tool.loopCut'], 'Adds a loop.'), group);
      expect(tip.startsWith(TEXT.tools.tip(TEXT.actions['tool.loopCut'], 'Adds a loop.'))).toBe(true);
      expect(tip.endsWith(`(${group})`)).toBe(true);
    }
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)("a grayed button's reason keeps the group name too, and the tip stays on one line", () => {
    const reason = TEXT.tools.inGroup(TEXT.frame.loftObjectMode, TEXT.tools.shapeGroup);
    expect(reason).toContain(TEXT.frame.loftObjectMode);
    expect(reason.endsWith(`(${TEXT.tools.shapeGroup})`)).toBe(true);
    expect(reason).not.toContain('\n');
  });
});
