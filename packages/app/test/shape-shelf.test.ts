// SPDX-License-Identifier: MIT
// The tool shelf's shape buttons are made with the first tab, before the view's actions are registered.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { hullShelf, loftShelf } from '../src/renderer/model/model-workspace';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';

describe("the shelf's shape buttons", () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  it('are grayed while nothing answers for them, and ask again as their actions are registered', async () => {
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    const off = () => () => undefined;
    const ctx = { actions, keymap: () => [], keyTip: (b: { title: string }, tip: () => string) => void (b.title = tip()), view: { mode: 'object', onLoftTool: off, edit: { onChange: off } } };
    const loft = (loftShelf(ctx as never) as unknown as FakeEl).children[0]! as FakeEl & { disabled: boolean };
    const knife = (hullShelf(ctx as never) as unknown as FakeEl).children[0]! as FakeEl & { disabled: boolean };
    expect([loft.disabled, knife.disabled]).toEqual([true, true]);
    actions.register('tool.loft', { run: () => undefined });
    actions.register('hull.knifeCut', { run: () => undefined });
    await Promise.resolve();
    expect([loft.disabled, knife.disabled]).toEqual([false, false]);
  });
});
