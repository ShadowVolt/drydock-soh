// SPDX-License-Identifier: MIT
// The shared view frame's wiring (model-workspace.ts viewFrame): the shelf's groups are the right buttons, and a tab placing
// the frame hides and shows them as FrameTab says, then lets the header show its own parts.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { applyFrameTab, FRAME_GROUPS, hiddenOn, HANDLE_TOOLS, shelfGroups, showFrameTab, type FrameGroup, type FrameTab } from '../src/renderer/model/frame-tabs';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const TABS: readonly FrameTab[] = ['model', 'surface', 'systems', 'launch'];

describe('the shared view frame, as a tab places it', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  /** The view toolbar's buttons by tool, a shape shelf with its divider, and stand-ins for the header's own groups. */
  const parts = () => {
    const toolbar = new FakeEl('div');
    const tools = ['select', 'move', 'rotate', 'scale', 'measure', 'annotate', 'erase'].map((t) => Object.assign(new FakeEl('button'), { dataset: { tool: t } }));
    toolbar.append(...tools);
    const divider = new FakeEl('div'), shape = new FakeEl('div');
    const header = { modes: new FakeEl('div'), symmetry: new FakeEl('div'), transform: new FakeEl('div') };
    const groups = { ...shelfGroups(toolbar as never, divider as never, shape as never), modes: [header.modes], symmetry: [header.symmetry], transform: [header.transform] } as unknown as Record<string, FakeEl[]>;
    return { tools, divider, shape, header, groups };
  };
  const hidden = (els: readonly FakeEl[]): boolean[] => els.map((e) => e.hidden === true);

  it("the shelf's handle group is Move, Rotate and Scale and no other tool, and the shape group is the divider and the shape tools", () => {
    const p = parts();
    expect(HANDLE_TOOLS).toEqual(['move', 'rotate', 'scale']);
    expect(p.groups.handles!.map((b) => b.dataset.tool)).toEqual(['move', 'rotate', 'scale']);
    expect(p.groups.shape).toEqual([p.divider, p.shape]);
  });

  it('each tab hides exactly the groups FrameTab says, and shows the rest again', () => {
    const p = parts();
    const shown = (): Record<string, boolean[]> => Object.fromEntries(Object.entries(p.groups).map(([g, els]) => [g, hidden(els!)]));
    // Through every order of tabs, so a hidden group comes back.
    for (const tab of [...TABS, 'surface', 'model', 'surface', 'systems', 'launch', 'surface'] as FrameTab[]) {
      showFrameTab(p.groups as never, tab, () => undefined);
      const got = shown();
      for (const g of FRAME_GROUPS) {
        if (g === 'correctUvs') continue; // the header's own, shown by its callback
        expect(got[g]!.every((h) => h === hiddenOn(g as FrameGroup, tab)), `${g} on ${tab}`).toBe(true);
      }
    }
    // Surface: the handles and the Object and Edit pair are off; the other tools stay, and what steers a move.
    showFrameTab(p.groups as never, 'surface', () => undefined);
    expect(hidden(p.tools)).toEqual([false, true, true, true, false, false, false]);
    expect([p.header.modes.hidden, p.header.symmetry.hidden, p.header.transform.hidden]).toEqual([true, false, false]);
    // Model: the handles and the shape tools are on.
    showFrameTab(p.groups as never, 'model', () => undefined);
    expect([...hidden(p.tools), p.divider.hidden, p.shape.hidden].some(Boolean)).toBe(false);
    // Systems and Launch: nothing that only shapes stands in the row over the view.
    for (const tab of ['systems', 'launch'] as const) {
      showFrameTab(p.groups as never, tab, () => undefined);
      expect([p.header.modes.hidden, p.header.symmetry.hidden, p.header.transform.hidden], tab).toEqual([true, true, true]);
    }
    showFrameTab(p.groups as never, 'interior', () => undefined);
    expect([p.header.modes.hidden, p.header.symmetry.hidden, p.header.transform.hidden]).toEqual([false, false, false]);
    // Launch: the handles are on, the shape tools off.
    showFrameTab(p.groups as never, 'launch', () => undefined);
    expect([hidden(p.tools).some(Boolean), p.divider.hidden, p.shape.hidden]).toEqual([false, true, true]);
  });

  it("the header shows its own parts after the groups change, as the new tab has them", () => {
    const p = parts();
    const seen: boolean[] = [];
    showFrameTab(p.groups as never, 'surface', () => seen.push(p.groups.handles!.every((b) => b.hidden === true)));
    showFrameTab(p.groups as never, 'model', () => seen.push(p.groups.handles!.every((b) => b.hidden === true)));
    expect(seen).toEqual([true, false]);
    applyFrameTab({}, 'surface');
  });
});
