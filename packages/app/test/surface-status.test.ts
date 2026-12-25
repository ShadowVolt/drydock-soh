// SPDX-License-Identifier: MIT
// The status line when the Surface tab is left or entered (UI follow-up): the line saying what a drag does belongs to
// the tab it was said on, so the other tab puts its own there, and any other message stays.
import { describe, expect, it, vi } from 'vitest';
import { withSwap } from '../src/renderer/status-message';
import { toolWords } from '../src/renderer/view/press';
import { ViewPane } from '../src/renderer/view/view-pane';
import { TEXT } from '../src/shared/text';

describe("the drag's words when the handles go off and come back", () => {
  /** setHandlesOff over a view with `tool` chosen and `showing` in the status bar; what the bar shows after. */
  function after(tool: string, showing: string, was: boolean, off: boolean): string {
    let message = showing;
    const status = withSwap((t: string) => void (message = t), () => message);
    const held = new Set(was ? ['surface'] : []);
    const pane = { tool, handlesHeld: held, get handlesOff() { return held.size > 0; }, press: { cancel: vi.fn() }, toolbarShows: vi.fn(), viewport: { invalidate: vi.fn() }, ctx: { status } };
    ViewPane.prototype.setHandlesOff.call(pane as never, 'surface', off);
    expect(pane.handlesOff).toBe(off);
    expect(pane.press.cancel).toHaveBeenCalled();
    // The shelf shows the acting tool and the view draws again, whichever way it went.
    expect(pane.toolbarShows).toHaveBeenCalledTimes(1);
    expect(pane.viewport.invalidate).toHaveBeenCalledTimes(1);
    return message;
  }

  it("leaving Surface, the selection box line gives way to the chosen tool's own", () => {
    for (const t of ['select', 'move', 'rotate', 'scale'] as const) expect(after(t, TEXT.tools.dragBox, true, false)).toBe(TEXT.tools.drag[t]);
  });

  it("entering Surface, the tool's line gives way to the box's", () => {
    expect(after('move', TEXT.tools.drag.move, false, true)).toBe(TEXT.tools.dragBox);
  });

  it('any other message stays, and a tool that works the same on both tabs keeps its line', () => {
    expect(after('move', 'Saved.', true, false)).toBe('Saved.');
    expect(after('select', '', true, false)).toBe('');
    expect(after('measure', TEXT.measure.start, true, false)).toBe(TEXT.measure.start);
  });

  it('Surface and an open Interior tool each hold them off, and one letting go leaves the other', () => {
    const held = new Set<string>();
    const pane = { tool: 'move', handlesHeld: held, get handlesOff() { return held.size > 0; }, press: { cancel: vi.fn() }, toolbarShows: vi.fn(), viewport: { invalidate: vi.fn() }, ctx: { status: () => undefined } };
    const set = (who: 'surface' | 'interior', off: boolean): boolean => (ViewPane.prototype.setHandlesOff.call(pane as never, who, off), pane.handlesOff);
    // An Interior command run on Surface begins its session with no tool open.
    expect([set('surface', true), set('interior', false)]).toEqual([true, true]);
    // A room tool kept open through Surface.
    expect([set('interior', true), set('surface', false), set('interior', false)]).toEqual([true, true, false]);
  });

  it('each tool has its words', () => {
    expect(toolWords('annotate', true)).toBe(TEXT.sketch.start);
    expect(toolWords('eraser', false)).toBe(TEXT.sketch.eraseStart);
    expect(toolWords('rotate', true)).toBe(TEXT.tools.dragBox);
  });
});
