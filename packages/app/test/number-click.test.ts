// SPDX-License-Identifier: MIT
// A click into a number field picks the whole number, so typing replaces it.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { selectsNumbers } from '../src/renderer/number-click';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

describe('a click into a number field', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  /** The page as far as the listeners need it. */
  function page() {
    const heard = new Map<string, (e: unknown) => void>();
    let gone = 0;
    const doc = { activeElement: null as FakeEl | null, getSelection: () => ({ removeAllRanges: () => void gone++ }), addEventListener: (t: string, fn: (e: unknown) => void) => void heard.set(t, fn) };
    selectsNumbers(doc as unknown as Document);
    /** A press on `at` that takes the focus to `field`, and its release `moved` px away. */
    const click = (field: FakeEl, at: FakeEl = field, moved = 0): boolean => {
      let all = false;
      field.select = () => void (all = true);
      heard.get('pointerdown')!({ target: at, button: 0, shiftKey: false, clientX: 10, clientY: 10 });
      doc.activeElement = field;
      heard.get('click')!({ target: at, clientX: 10 + moved, clientY: 10 });
      return all;
    };
    return Object.assign(click, { letGo: () => gone });
  }

  const field = (value: string, type = 'text', box = ''): FakeEl => {
    const input = new FakeEl('input');
    input.type = type;
    input.value = value;
    if (box) {
      const wrap = new FakeEl('label');
      wrap.className = box;
      wrap.append(input);
    }
    return input;
  };

  it('picks all of a field that was not in use, and the second click places the caret', () => {
    const click = page();
    const size = field('2.00', 'text', 'num');
    expect(click(size)).toBe(true);
    // What the field had picked when it was left goes at the first press alone: a pressed selection is let go after the click.
    expect(click.letGo()).toBe(1);
    expect(click(size)).toBe(false);
    expect(click.letGo()).toBe(1);
  });

  it('is for every kind of number field, by its label too, and for no name or a drag', () => {
    expect([field('125', 'number'), field('', 'text', 'num'), field('-2.50 m')].map((f) => page()(f))).toEqual([true, true, true]);
    const size = field('2', 'text', 'num');
    expect(page()(size, size.parent!)).toBe(true);
    expect([field('Bridge'), field('Deck 2'), field('2', 'range'), field('Cabin', 'text', 'num text')].map((f) => page()(f))).toEqual([false, false, false, false]);
    expect(page()(field('2.00', 'text', 'num'), undefined, 20)).toBe(false);
  });
});
