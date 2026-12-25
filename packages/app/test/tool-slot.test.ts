// SPDX-License-Identifier: MIT
// The page's one place for a tool's options (renderer/frame/tool-slot.ts): a tool that ends by itself while the pointer is in
// its column leaves its height and a line of words there, so that what is under it doesn't move up under the pointer.
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { ToolSlot, type SlotTool } from '../src/renderer/frame/tool-slot';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

let dom: ReturnType<typeof installFakeDom>;
let slot: ToolSlot;
let column: FakeEl;
beforeEach(() => {
  dom = installFakeDom();
  slot = new ToolSlot();
  column = new FakeEl('div');
  slot.place(column as never);
});
afterEach(() => dom.restore());

const tool = (height: number): SlotTool => ({ element: Object.assign(new FakeEl('div'), { offsetHeight: height }) as never, dispose: () => undefined });
const rest = (): FakeEl | null => (slot.element as unknown as FakeEl).querySelector('[data-role="slot-rest"]');

it('a tool closed in place under the pointer leaves its height and the words, until the pointer leaves the column', () => {
  const add = tool(180);
  slot.open('add', add);
  column.fire('pointerenter');
  slot.closeInPlace(add, 'over');
  expect(slot.now).toBeNull();
  expect(rest()!.textContent).toBe('over');
  expect(rest()!.style.minHeight).toBe('180px');
  column.fire('pointerleave');
  expect(rest()).toBeNull();
});

it('with the pointer elsewhere it closes as ever and leaves nothing', () => {
  const add = tool(180);
  slot.open('add', add);
  slot.closeInPlace(add, 'over');
  expect(slot.now).toBeNull();
  expect(rest()).toBeNull();
});

it('another tool, or another column, takes the place of the words', () => {
  const add = tool(180);
  slot.open('add', add);
  column.fire('pointerenter');
  slot.closeInPlace(add, 'over');
  slot.open('loft', tool(90));
  expect(rest()).toBeNull();
  expect(slot.now?.id).toBe('loft');
  slot.open('add', add);
  slot.closeInPlace(add, 'over');
  expect(rest()).not.toBeNull();
  slot.place(new FakeEl('div') as never);
  expect(rest()).toBeNull();
});

it('a tool that is no longer the open one leaves the open one alone', () => {
  const add = tool(180);
  slot.open('add', add);
  slot.open('loft', tool(90));
  column.fire('pointerenter');
  slot.closeInPlace(add, 'over');
  expect(slot.now?.id).toBe('loft');
  expect(rest()).toBeNull();
});

it('closing the slot, as another design does, takes the words away too, and so does asking for it', () => {
  const add = tool(180);
  for (const away of [() => slot.close('add'), () => slot.clearRest()]) {
    slot.open('add', add);
    column.fire('pointerenter');
    slot.closeInPlace(add, 'over');
    expect(rest()).not.toBeNull();
    away();
    expect(rest()).toBeNull();
  }
});

it("the page's styles give the words no margin, which would push the fields down", () => {
  const page = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  expect(/\.slot-rest\s*\{([^}]*)\}/.exec(page)?.[1]).toMatch(/margin:\s*0;/);
});
