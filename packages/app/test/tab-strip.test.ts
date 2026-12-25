// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { closeTip, dropIndex, sameDay, SHELL_CHANNELS } from '../src/shared/tab-strip';
import { CHANNELS, PREFS_CHANNELS } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';

describe('the design tab strip', () => {
  it('dropIndex: before or after the tab under the pointer, counting the dragged tab out', () => {
    expect(dropIndex(0, 2, false)).toBe(1);
    expect(dropIndex(0, 2, true)).toBe(2);
    expect(dropIndex(3, 1, false)).toBe(1);
    expect(dropIndex(2, 2, true)).toBe(2);
    // Dropped on itself, before its middle: it stays where it is.
    expect(dropIndex(2, 2, false)).toBe(2);
    // Past the last tab's middle: the end.
    expect(dropIndex(0, 3, true)).toBe(3);
  });

  it("only the shown tab's close button names Close Tab's key: the key closes the shown tab, not the one under the pointer", () => {
    const tips = { add: 'Open (Ctrl+O)', close: 'Close (Ctrl+W)', closeOther: TEXT.tabs.closeOther, unsaved: 'u', waiting: 'w', newDesign: 'n', open: 'p' };
    expect(closeTip(tips, true)).toBe('Close (Ctrl+W)');
    expect(closeTip(tips, false)).toBe(TEXT.tabs.closeOther);
    expect(TEXT.tabs.closeOther).not.toMatch(/\{key:|Ctrl\+|Shift\+|Alt\+/);
  });

  it("the empty pane's calls have their own channels: New Design, Open and a recent file", () => {
    expect(SHELL_CHANNELS).toMatchObject({ newDesign: 'drydock-shell:new-design', open: 'drydock-shell:open', openRecent: 'drydock-shell:open-recent' });
  });

  it("the strip's channels are its own: none is a design page's or the Preferences window's", () => {
    const mine = Object.values(SHELL_CHANNELS);
    expect(new Set(mine).size).toBe(mine.length);
    const others = new Set<string>([...Object.values(CHANNELS), ...Object.values(PREFS_CHANNELS)]);
    for (const c of mine) expect(others.has(c), c).toBe(false);
  });
});

describe('the start page', () => {
  it("sameDay: a copy of today is named by its time alone; one from before midnight isn't", () => {
    const noon = new Date(2026, 11, 22, 12, 0).getTime();
    expect(sameDay(new Date(2026, 11, 22, 0, 1).getTime(), noon)).toBe(true);
    expect(sameDay(new Date(2026, 11, 21, 23, 59).getTime(), noon)).toBe(false);
  });
});
