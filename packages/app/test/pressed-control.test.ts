// SPDX-License-Identifier: MIT
// A check box, a slider, a menu of choices or a list used with the mouse leaves the keys to the view; reached with Tab it keeps them
// (renderer/pressed-control.ts).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { followsPresses, pressed } from '../src/renderer/pressed-control';
import { SurfaceTools } from '../src/renderer/surface/surface-tools';
import { inField, typingInField } from '../src/renderer/typing';

/** An element as far as the listeners ask: `inside` holds what closest() finds for each kind of thing looked for. */
class El {
  isContentEditable = false;
  isConnected = true;
  open = false;
  control: El | null = null;
  constructor(readonly tag: string, readonly type = '', readonly parent: El | null = null, readonly role = '') {}
  get tagName(): string {
    return this.tag.toUpperCase();
  }
  matches(sel: string): boolean {
    if (sel === ':open') return this.open;
    return sel.split(',').some((s) => {
      const one = s.trim();
      return one === this.tag || (this.role !== '' && one === `[role="${this.role}"]`);
    });
  }
  closest(sel: string): El | null {
    return this.matches(sel) ? this : (this.parent?.closest(sel) ?? null);
  }
}
class Input extends El {}
class Select extends El {}
const g = globalThis as Record<string, unknown>;
const names = ['Element', 'HTMLElement', 'HTMLInputElement', 'HTMLTextAreaElement', 'HTMLSelectElement', 'HTMLLabelElement'];
let saved: unknown[];
beforeEach(() => {
  saved = names.map((n) => g[n]);
  Object.assign(g, { Element: El, HTMLElement: El, HTMLInputElement: Input, HTMLTextAreaElement: class extends El {}, HTMLSelectElement: Select, HTMLLabelElement: class extends El {} });
});
afterEach(() => names.forEach((n, i) => (g[n] = saved[i])));

/** A page that follows its presses; what it does is what a browser tells it. */
function page() {
  const heard = new Map<string, (e: unknown) => void>();
  followsPresses({ addEventListener: (t: string, fn: (e: unknown) => void) => void heard.set(t, fn) } as unknown as Document);
  const tell = (type: string, target: El, more: object = {}): void => heard.get(type)?.({ type, target, ...more });
  return {
    press: (at: El, gets: El = at): void => {
      tell('pointerdown', at);
      tell('focusin', gets);
    },
    tab: (to: El): void => {
      tell('keydown', to, { code: 'Tab' });
      tell('focusin', to);
    },
    key: (at: El, code: string): void => tell('keydown', at, { code }),
    click: (at: El, detail: number): void => tell('click', at, { detail }),
    focus: (to: El): void => tell('focusin', to),
  };
}
const key = (target: El, code: string, ctrlKey = false): KeyboardEvent => ({ target, code, ctrlKey, metaKey: false }) as never;
/** Whether the view gets a key pressed there. */
const views = (target: El): boolean => !typingInField(key(target, 'Digit7')) && !inField(key(target, 'Digit7'));

describe('a control used with the mouse', () => {
  it('leaves the keys to the view: a check box, a radio button, a slider, a color and a menu of choices', () => {
    for (const c of [new Input('input', 'checkbox'), new Input('input', 'radio'), new Input('input', 'range'), new Input('input', 'color'), new Select('select')]) {
      const p = page();
      p.tab(c);
      expect(views(c), `${c.tag} ${c.type} reached with Tab`).toBe(false);
      p.press(c);
      expect(views(c), `${c.tag} ${c.type} pressed`).toBe(true);
      expect(typingInField(key(c, 'KeyZ', true))).toBe(false);
    }
  });

  it('keeps them when it is reached with Tab again, or when something else had them meanwhile', () => {
    const p = page();
    const [box, other] = [new Input('input', 'checkbox'), new Input('input', 'checkbox')];
    p.press(box);
    p.tab(other);
    expect([views(box), views(other)]).toEqual([false, false]);
    p.tab(box);
    expect(views(box)).toBe(false);
  });

  it('is pressed by its label too', () => {
    const p = page();
    const label = new (g.HTMLLabelElement as new (t: string) => El)('label');
    label.control = new Input('input', 'checkbox');
    p.press(new El('span', '', label), label.control);
    expect(views(label.control)).toBe(true);
  });

  it('is pressed by its label when the press gives the focus to what is round it first', () => {
    const p = page();
    const label = new (g.HTMLLabelElement as new (t: string) => El)('label');
    label.control = new Input('input', 'checkbox');
    p.press(label, new El('div'));
    p.click(label, 1);
    p.focus(label.control);
    expect(views(label.control)).toBe(true);
    // Space ticks it with a click of its own, which is no press.
    p.tab(label.control);
    p.click(label.control, 0);
    expect(views(label.control)).toBe(false);
  });

  it('that is drawn anew with the focus given back stays pressed', () => {
    const p = page();
    const [was, now] = [new Input('input', 'range'), new Input('input', 'range')];
    p.press(was);
    was.isConnected = false;
    p.focus(now);
    expect(views(now)).toBe(true);
    // Not a text field that got the focus in its place.
    now.isConnected = false;
    const text = new Input('input', 'text');
    p.focus(text);
    expect(views(text)).toBe(false);
  });

  it('text and number fields keep theirs, pressed or not', () => {
    const p = page();
    for (const f of [new Input('input', 'text'), new Input('input', 'number'), new Input('input', 'search'), new (g.HTMLTextAreaElement as new (t: string) => El)('textarea')]) {
      p.press(f);
      expect(views(f), f.type).toBe(false);
    }
  });

  it('an open menu of choices keeps them until it is closed', () => {
    const p = page();
    const menu = new Select('select');
    p.press(menu);
    menu.open = true;
    expect(views(menu)).toBe(false);
    menu.open = false;
    expect(views(menu)).toBe(true);
  });

  it('in a dialog or a floating menu keeps them', () => {
    const p = page();
    for (const round of [new El('dialog'), new El('div', '', null, 'dialog'), new El('div', '', null, 'menu')]) {
      const box = new Input('input', 'checkbox', new El('label', '', round));
      p.press(box);
      expect(views(box)).toBe(false);
    }
  });

  it('a list is known as clicked until Tab leads to it', () => {
    const p = page();
    const list = new El('div', '', null, 'tree');
    p.press(new El('div', '', list), list);
    expect(pressed(list as never)).toBe(true);
    p.key(list, 'ArrowDown');
    expect(pressed(list as never)).toBe(true);
    p.tab(list);
    expect(pressed(list as never)).toBe(false);
    // The Layers list, which a slider hands the keys to once it was dragged.
    const slider = new Input('input', 'range');
    p.press(slider);
    p.focus(list);
    expect(pressed(list as never)).toBe(true);
    p.tab(slider);
    p.focus(list);
    expect(pressed(list as never)).toBe(false);
  });
});

describe('a strip kept lit on the Surface tab', () => {
  /** Whether the strip takes `code` pressed on `at`, which was just used with the mouse. */
  function taken(at: El, code: string): boolean {
    const did: unknown[] = [];
    const open = { held: { place: 'band-1' }, sheet: true, step: (n: number) => did.push(n), hold: (x: unknown) => did.push(x) };
    page().press(at);
    const state = { editor: null, open, detailing: true, editorOpen: false, aims: new Set(), faces: () => [] };
    const e = { ...key(at, code), shiftKey: false, altKey: false, preventDefault: () => undefined };
    const took = SurfaceTools.prototype['lookKey'].call(state as never, e as never) as boolean;
    expect(did).toHaveLength(took ? 1 : 0);
    return took;
  }

  it('leaves Up and Down to a slider, a radio button and a menu of choices used with the mouse, and takes them from a check box', () => {
    for (const c of [new Input('input', 'range'), new Input('input', 'radio'), new Select('select')]) expect([taken(c, 'ArrowUp'), taken(c, 'ArrowDown'), taken(c, 'Escape')], `${c.tag} ${c.type}`).toEqual([false, false, true]);
    expect([taken(new Input('input', 'checkbox'), 'ArrowUp'), taken(new El('div'), 'ArrowDown')]).toEqual([true, true]);
  });
});
