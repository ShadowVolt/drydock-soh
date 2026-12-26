// SPDX-License-Identifier: MIT
// The View pie's rules (renderer/view/pie-menu.ts, renderer/actions/view-pie.ts): which entry the pointer's
// direction lights, where the pie opens inside the view, its live keymap badges and shortcut handling, and its entries
// from the actions' own checks.
import { describe, expect, it } from 'vitest';
import { PIE_DEAD_ZONE, PIE_DIRECTIONS, PIE_RADIUS, PieMenu, pieCenter, pieKey, piePress, pieSlot } from '../src/renderer/view/pie-menu';
import { closeFloatingMenus, openAlone } from '../src/renderer/view/floating-menu';
import { registerViewPie, VIEW_PIE, viewPieChoices } from '../src/renderer/actions/view-pie';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { chordText, effectiveKeymap, KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

const key = (code: string, m: { ctrl?: boolean; shift?: boolean; alt?: boolean } = {}) => ({
  code,
  ctrl: m.ctrl ?? false,
  shift: m.shift ?? false,
  alt: m.alt ?? false,
});

/** Minimal DOM/window harness for verifying PieMenu badge rendering and live keydown dispatch without Electron. */
function withFakeDom<T>(fn: (env: { parent: FakeEl; dispatchKey: (e: { code: string; ctrlKey?: boolean; shiftKey?: boolean; altKey?: boolean; metaKey?: boolean; repeat?: boolean }) => void }) => T): T {
  const g = globalThis as unknown as { document?: unknown; window?: unknown };
  const prevDoc = g.document;
  const prevWin = g.window;
  const listeners = new Map<string, Set<(e: unknown) => void>>();
  const parent = new FakeEl('div');
  parent.clientWidth = 800;
  parent.clientHeight = 600;
  g.document = { createElement: (tag: string) => new FakeEl(tag) };
  g.window = {
    addEventListener: (type: string, cb: (e: unknown) => void) => {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type)!.add(cb);
    },
    removeEventListener: (type: string, cb: (e: unknown) => void) => {
      listeners.get(type)?.delete(cb);
    },
  };
  const dispatchKey = (e: { code: string; ctrlKey?: boolean; shiftKey?: boolean; altKey?: boolean; metaKey?: boolean; repeat?: boolean }): void => {
    const ev = {
      code: e.code,
      ctrlKey: e.ctrlKey ?? false,
      shiftKey: e.shiftKey ?? false,
      altKey: e.altKey ?? false,
      metaKey: e.metaKey ?? false,
      repeat: e.repeat ?? false,
      preventDefault: () => undefined,
      stopPropagation: () => undefined,
    };
    for (const cb of [...(listeners.get('keydown') ?? [])]) cb(ev);
  };
  try {
    return fn({ parent, dispatchKey });
  } finally {
    g.document = prevDoc;
    g.window = prevWin;
  }
}

class FakeEl {
  readonly tag: string;
  className = '';
  textContent = '';
  title = '';
  disabled = false;
  clientWidth = 0;
  clientHeight = 0;
  readonly style: Record<string, string> = {};
  readonly dataset: Record<string, string> = {};
  readonly attrs = new Map<string, string>();
  readonly children: FakeEl[] = [];
  parent: FakeEl | null = null;
  readonly classList = {
    set: new Set<string>(),
    add: (c: string) => void this.classList.set.add(c),
    remove: (c: string) => void this.classList.set.delete(c),
  };

  constructor(tag: string) {
    this.tag = tag;
  }

  setAttribute(name: string, value: string): void {
    this.attrs.set(name, value);
  }

  append(...nodes: FakeEl[]): void {
    for (const n of nodes) {
      n.parent = this;
      this.children.push(n);
    }
  }

  remove(): void {
    if (!this.parent) return;
    const i = this.parent.children.indexOf(this);
    if (i >= 0) this.parent.children.splice(i, 1);
    this.parent = null;
  }

  getBoundingClientRect(): { left: number; top: number; right: number; bottom: number } {
    return { left: 0, top: 0, right: 0, bottom: 0 };
  }
}

describe('the View pie', () => {
  it("lights the entry the pointer points to, in Blender's W, E, S, N, NW, NE, SW, SE order, none in the dead zone", () => {
    expect(pieSlot(-50, 0, 8)).toBe(0);
    expect(pieSlot(50, 3, 8)).toBe(1);
    expect(pieSlot(0, 50, 8)).toBe(2); // down the page
    expect(pieSlot(2, -50, 8)).toBe(3);
    expect(pieSlot(-40, -40, 8)).toBe(4);
    expect(pieSlot(40, -40, 8)).toBe(5);
    expect(pieSlot(-40, 40, 8)).toBe(6);
    expect(pieSlot(40, 40, 8)).toBe(7);
    expect(pieSlot(PIE_DEAD_ZONE - 1, 0, 8)).toBe(-1);
    expect(pieSlot(0, 0, 8)).toBe(-1);
    // With fewer entries only theirs can light.
    expect(pieSlot(40, 40, 2)).toBe(1);
    expect(pieSlot(5, 5, 0)).toBe(-1);
    expect(PIE_DIRECTIONS.every(([x, y]) => Math.abs(Math.hypot(x, y) - 1) < 1e-12)).toBe(true);
  });

  it('opens round the pointer, moved in from an edge so the whole pie shows', () => {
    expect(pieCenter([400, 300], [800, 600])).toEqual([400, 300]);
    const [x, y] = pieCenter([5, 590], [800, 600]);
    expect(x).toBeGreaterThan(PIE_RADIUS);
    expect(y).toBeLessThan(600 - PIE_RADIUS);
  });

  it("lists the views by the View menu's names, each on or grayed as its action's own check says, with live shortcuts from the keymap", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined, ...(id === 'view.frameSelected' ? { available: () => TEXT.menu.needsParts } : {}) });
    const opened: { title: string; mode: string; ids: string[] }[] = [];
    registerViewPie(r, { ortho: () => false, keymap: () => KEYMAP, open: (_at, title, choices, mode) => void opened.push({ title, mode, ids: choices.map((c) => c.id) }) });
    const choices = viewPieChoices(r, 'edit', false, KEYMAP);
    expect(choices.map((c) => c.label)).toEqual([TEXT.menu.left, TEXT.menu.right, TEXT.menu.bottom, TEXT.menu.top, TEXT.menu.front, TEXT.menu.back, TEXT.menu.toOrtho, TEXT.menu.frameSelected, TEXT.menu.walk]);
    expect(choices.map((c) => c.key?.shown)).toEqual([
      chordText({ code: 'Digit3', ctrl: true }),
      chordText({ code: 'Digit3' }),
      chordText({ code: 'Digit7', ctrl: true }),
      chordText({ code: 'Digit7' }),
      chordText({ code: 'Digit1' }),
      chordText({ code: 'Digit1', ctrl: true }),
      chordText({ code: 'Digit5' }),
      chordText({ code: 'Period' }),
      chordText({ code: 'Backquote', shift: true }),
    ]);
    expect(choices.filter((c) => !c.enabled)).toEqual([
      { id: 'view.frameSelected', label: TEXT.menu.frameSelected, enabled: false, why: TEXT.menu.needsParts, key: { shown: chordText({ code: 'Period' }) } },
    ]);
    for (const mode of ['object', 'edit'] as const) expect(r.run('view.pie', mode)).toBe(true);
    expect(opened).toEqual([
      { title: TEXT.menu.view, mode: 'object', ids: [...VIEW_PIE] },
      { title: TEXT.menu.view, mode: 'edit', ids: [...VIEW_PIE] },
    ]);
  });

  it('updates pie shortcut badges when bindings are remapped or unbound in the live keymap', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined });
    const custom = effectiveKeymap([
      { action: 'view.left', context: 'window', chords: [{ code: 'KeyQ' }] },
      { action: 'view.front', context: 'window', chords: [{ code: 'Numpad2' }] },
      { action: 'view.front', context: 'object', chords: [] },
      { action: 'view.walk', context: 'window', chords: [] },
    ]);
    let seenKeys: (string | undefined)[] = [];
    registerViewPie(r, {
      ortho: () => false,
      keymap: () => custom,
      open: (_at, _t, choices) => {
        seenKeys = choices.map((c) => c.key?.shown);
      },
    });
    r.run('view.pie', 'object');
    expect(seenKeys[VIEW_PIE.indexOf('view.left')]).toBe('Q');
    expect(seenKeys[VIEW_PIE.indexOf('view.front')]).toBe(chordText({ code: 'Numpad2' }));
    expect(seenKeys[VIEW_PIE.indexOf('view.walk')]).toBeUndefined();
  });

  it("the pie's projection entry names the mode it switches to", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined });
    expect(viewPieChoices(r, 'object', false).find((c) => c.id === 'view.ortho')!.label).toBe(TEXT.menu.toOrtho);
    expect(viewPieChoices(r, 'object', true).find((c) => c.id === 'view.ortho')!.label).toBe(TEXT.menu.toPerspective);
  });

  it("the view pie's help names the projection entries the pie shows, not the menu's combined label or fixed numbers", () => {
    const what = TEXT.keymap['view.pie'].what;
    expect(what).toContain(TEXT.menu.toOrtho);
    expect(what).toContain(TEXT.menu.toPerspective);
    expect(what).not.toContain(TEXT.menu.ortho);
    expect(what).not.toContain('press its number');
  });

  it("the pie opens with the label for the viewport's projection at that moment", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined });
    let ortho = false;
    const labels: string[] = [];
    registerViewPie(r, { ortho: () => ortho, open: (_at, _t, choices) => void labels.push(choices.find((c) => c.id === 'view.ortho')!.label) });
    r.run('view.pie', 'object');
    ortho = true;
    r.run('view.pie', 'object');
    expect(labels).toEqual([TEXT.menu.toOrtho, TEXT.menu.toPerspective]);
  });

  it("keys while open: matches each slice's live keymap shortcut, closes on Esc or open key, takes lit on Enter, ignores unbound digits", () => {
    const o = { lit: 2, choices: VIEW_PIE, keymap: KEYMAP, openAction: 'view.pie' as const };
    // Open key again and Esc close; rebound open key closes only on its new binding.
    expect(pieKey(key('Backquote'), o)).toEqual({ kind: 'close' });
    const reboundOpen = effectiveKeymap([{ action: 'view.pie', context: 'window', chords: [{ code: 'KeyQ' }] }]);
    expect(pieKey(key('Backquote'), { ...o, keymap: reboundOpen })).toEqual({ kind: 'none' });
    expect(pieKey(key('KeyQ'), { ...o, keymap: reboundOpen })).toEqual({ kind: 'close' });
    expect(pieKey(key('Escape'), o)).toEqual({ kind: 'close' });
    expect(pieKey(key('Enter'), o)).toEqual({ kind: 'choose', i: 2 });
    expect(pieKey(key('Enter'), { ...o, lit: -1 })).toEqual({ kind: 'none' });

    // Every View pie action triggers its own slice by its live shortcut (not its 1–9 slot index!).
    expect(pieKey(key('Digit1'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.front') });
    expect(pieKey(key('Numpad1'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.front') });
    expect(pieKey(key('Digit1', { ctrl: true }), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.back') });
    expect(pieKey(key('Digit3'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.right') });
    expect(pieKey(key('Digit3', { ctrl: true }), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.left') });
    expect(pieKey(key('Digit5'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.ortho') });
    expect(pieKey(key('Digit7'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.top') });
    expect(pieKey(key('Digit7', { ctrl: true }), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.bottom') });
    expect(pieKey(key('Period'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.frameSelected') });
    expect(pieKey(key('NumpadDecimal'), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.frameSelected') });
    expect(pieKey(key('Backquote', { shift: true }), o)).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.walk') });

    // Unbound / mismatched digits do not trigger any slice.
    for (const code of ['Digit0', 'Digit2', 'Numpad2', 'Digit4', 'Numpad4', 'Digit6', 'Digit8', 'Numpad8', 'Digit9']) {
      expect(pieKey(key(code), o), code).toEqual({ kind: 'none' });
    }

    // Custom user remapping triggers the remapped slice and stops triggering the old chord.
    const custom = effectiveKeymap([
      { action: 'view.left', context: 'window', chords: [{ code: 'KeyL', alt: true }] },
      { action: 'view.walk', context: 'window', chords: [] },
    ]);
    expect(pieKey(key('KeyL', { alt: true }), { ...o, keymap: custom })).toEqual({ kind: 'choose', i: VIEW_PIE.indexOf('view.left') });
    expect(pieKey(key('Digit3', { ctrl: true }), { ...o, keymap: custom })).toEqual({ kind: 'none' });
    expect(pieKey(key('Backquote', { shift: true }), { ...o, keymap: custom })).toEqual({ kind: 'none' });
  });

  it('renders live c.key.shown badges (omitting unbound slices) and dispatches live keymap shortcuts while open', () => {
    withFakeDom(({ parent, dispatchKey }) => {
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      for (const id of VIEW_PIE) r.register(id, { run: () => undefined });
      const custom = effectiveKeymap([
        { action: 'view.left', context: 'window', chords: [{ code: 'KeyQ' }] },
        { action: 'view.walk', context: 'window', chords: [] },
      ]);
      const choices = viewPieChoices(r, 'edit', false, custom);
      const pie = new PieMenu();
      const picked: string[] = [];
      pie.show(parent as unknown as HTMLElement, [400, 300], TEXT.menu.view, choices, (c) => void picked.push(c.id), ['Backquote'], custom, 'view.pie');

      const buttons = parent.children[0]!.children.filter((c) => c.tag === 'button');
      const badges = buttons.map((b) => b.children.find((s) => s.className === 'fm-key')?.textContent);
      expect(badges).toEqual([
        'Q',
        chordText({ code: 'Digit3' }),
        chordText({ code: 'Digit7', ctrl: true }),
        chordText({ code: 'Digit7' }),
        chordText({ code: 'Digit1' }),
        chordText({ code: 'Digit1', ctrl: true }),
        chordText({ code: 'Digit5' }),
        chordText({ code: 'Period' }),
        undefined, // view.walk was unbound: no .fm-key badge rendered
      ]);

      // Unbound digit 2 does not trigger any slice and leaves the pie open.
      dispatchKey({ code: 'Digit2' });
      expect(picked).toEqual([]);
      expect(pie.open).toBe(true);

      // Remapped Q triggers view.left and closes the pie.
      dispatchKey({ code: 'KeyQ' });
      expect(picked).toEqual(['view.left']);
      expect(pie.open).toBe(false);

      // Reopen and verify Digit1 triggers view.front (not slot 0 view.left).
      pie.show(parent as unknown as HTMLElement, [400, 300], TEXT.menu.view, choices, (c) => void picked.push(c.id), ['Backquote'], custom, 'view.pie');
      dispatchKey({ code: 'Digit1' });
      expect(picked).toEqual(['view.left', 'view.front']);
      expect(pie.open).toBe(false);

      // Reopen and verify Escape cancels cleanly.
      pie.show(parent as unknown as HTMLElement, [400, 300], TEXT.menu.view, choices, (c) => void picked.push(c.id), ['Backquote'], custom, 'view.pie');
      dispatchKey({ code: 'Escape' });
      expect(picked).toEqual(['view.left', 'view.front']);
      expect(pie.open).toBe(false);
    });
  });

  it("presses while open: right cancels anywhere and is used up; middle closes it and goes on to orbit; a left press away closes it and is used up", () => {
    // Left: an entry's own click chooses; on the pie, the lit entry (or nothing yet); away, it closes and the press stops there.
    expect(piePress(0, { onEntry: true, onPie: true, lit: 1 })).toBe('entry');
    expect(piePress(0, { onEntry: false, onPie: true, lit: 1 })).toBe('choose');
    expect(piePress(0, { onEntry: false, onPie: true, lit: -1 })).toBe('hold');
    expect(piePress(0, { onEntry: false, onPie: false, lit: 1 })).toBe('cancel');
    // Right: cancels, never picks, on an entry too, and no menu opens under it.
    for (const at of [{ onEntry: true, onPie: true }, { onEntry: false, onPie: true }, { onEntry: false, onPie: false }]) {
      expect(piePress(2, { ...at, lit: 1 }), JSON.stringify(at)).toBe('cancel');
      // Middle (and the side buttons): closes with no pick, and the press goes on to the view, so a drag orbits.
      expect(piePress(1, { ...at, lit: 1 }), JSON.stringify(at)).toBe('pass');
      expect(piePress(3, { ...at, lit: 1 }), JSON.stringify(at)).toBe('pass');
    }
  });

  it('one menu open at a time: opening one closes the floating menu or pie that was open', () => {
    const closed: string[] = [];
    const a = openAlone(() => closed.push('a'));
    expect(closed).toEqual([]);
    openAlone(() => closed.push('b'));
    expect(closed).toEqual(['a']);
    a(); // a menu that closed by itself leaves the list
    closeFloatingMenus();
    expect(closed).toEqual(['a', 'b']);
    closeFloatingMenus();
    expect(closed).toEqual(['a', 'b']);
  });
});
