// SPDX-License-Identifier: MIT
// A press in the 3D view, or a Shift+click, never stretches the page's text selection (renderer/press-selection.ts).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { keepsSelectionOut } from '../src/renderer/press-selection';
import { type FakeEl, installFakeDom } from './helpers/fake-dom';

describe('a press that picks', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('is stopped in the view and with Shift in a list, and left alone on words and in fields', () => {
    (document as unknown as { getSelection(): null }).getSelection = () => null;
    keepsSelectionOut(document);
    const el = (tag: string, id = '', within?: FakeEl): FakeEl => {
      const e = document.createElement(tag) as unknown as FakeEl;
      e.id = id;
      within?.append(e);
      return e;
    };
    const view = el('div', 'view');
    const picture = el('canvas', '', view);
    const row = el('div', 'row');
    const words = el('span', 'status-message');
    const field = el('input', '', view);
    const stopped = (target: FakeEl, shiftKey: boolean): boolean => {
      let was = false;
      document.dispatchEvent({ type: 'mousedown', target, shiftKey, offsetX: 0, offsetY: 0, preventDefault: () => void (was = true) } as unknown as Event);
      return was;
    };
    expect([stopped(picture, true), stopped(picture, false), stopped(row, true)]).toEqual([true, true, true]);
    expect([stopped(row, false), stopped(words, false), stopped(field, true)]).toEqual([false, false, false]);
  });
});
