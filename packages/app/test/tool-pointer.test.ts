// SPDX-License-Identifier: MIT
import { describe, expect, test } from 'vitest';
import { ToolPointer } from '../src/renderer/view/press';
import { ViewPane, type ViewTool } from '../src/renderer/view/view-pane';

describe('the view’s tool pointer', () => {
  test('a tool’s wait takes the tab’s place, and gives it back as it ends', () => {
    const p = new ToolPointer();
    p.stand({ click: () => true });
    p.wait({ line: () => undefined });
    expect(p.clicked([0, 0])).toBe(false);
    p.wait(null);
    expect(p.clicked([0, 0])).toBe(true);
  });
});

test('a right click a tool takes by closing itself opens no other menu', () => {
  const p = new ToolPointer();
  p.wait({ menu: () => p.wait(null) });
  expect(p.menued([0, 0])).toBe(true);
  expect(p.menued([0, 0])).toBe(false);
});

test('a tool that begins to wait for presses is told of, so Measure can let go', () => {
  const p = new ToolPointer();
  let begun = 0;
  p.onBegin(() => void begun++);
  p.stand({ click: () => true });
  p.wait({});
  expect(begun).toBe(0);
  p.wait(null);
  p.wait({ click: () => true });
  expect(begun).toBe(1);
  // Armed again while it runs: a Measure chosen meanwhile stays.
  p.wait({ click: () => true });
  p.wait(null);
  p.wait({ line: () => undefined });
  expect(begun).toBe(2);
});

test('a tool that begins takes the clicks from every view tool that would have them', () => {
  const after = (tool: ViewTool): ViewTool => {
    const view = { tool, setTool: (next: ViewTool) => void (view.tool = next) };
    ViewPane.prototype.toolBegun.call(view as never);
    return view.tool;
  };
  expect((['measure', 'annotate', 'eraser', 'rotate'] as const).map(after)).toEqual(['move', 'move', 'move', 'rotate']);
});

test('after Preview had the status bar, a Measure that waits says so again', () => {
  const said = (tool: ViewTool): number => {
    let n = 0;
    ViewPane.prototype.remindMeasure.call({ tool, showMeasure: () => void n++ } as never);
    return n;
  };
  expect([said('measure'), said('move')]).toEqual([1, 0]);
});
