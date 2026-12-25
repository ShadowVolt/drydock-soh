// SPDX-License-Identifier: MIT
// The View pie's DOM-free rules (renderer/view/pie-menu.ts, renderer/actions/view-pie.ts): which entry the pointer's
// direction lights, where the pie opens inside the view, its number keys, and its entries from the actions' own checks.
import { describe, expect, it } from 'vitest';
import { PIE_DEAD_ZONE, PIE_DIRECTIONS, PIE_RADIUS, pieCenter, pieKey, piePress, pieSlot } from '../src/renderer/view/pie-menu';
import { closeFloatingMenus, openAlone } from '../src/renderer/view/floating-menu';
import { registerViewPie, VIEW_PIE, viewPieChoices } from '../src/renderer/actions/view-pie';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { PIE_KEYS } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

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

  it('1 to 8 on the number row or the numpad choose the entries in order', () => {
    expect(PIE_KEYS.length).toBe(VIEW_PIE.length);
    expect(PIE_KEYS[0]).toEqual(['Digit1', 'Numpad1']);
    expect(PIE_KEYS[8]).toEqual(['Digit9', 'Numpad9']);
  });

  it("lists the views by the View menu's names, each on or grayed as its action's own check says, in either mode", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined, ...(id === 'view.frameSelected' ? { available: () => TEXT.menu.needsParts } : {}) });
    const opened: { title: string; mode: string; ids: string[] }[] = [];
    registerViewPie(r, { ortho: () => false, open: (_at, title, choices, mode) => void opened.push({ title, mode, ids: choices.map((c) => c.id) }) });
    const choices = viewPieChoices(r, 'edit', false);
    expect(choices.map((c) => c.label)).toEqual([TEXT.menu.left, TEXT.menu.right, TEXT.menu.bottom, TEXT.menu.top, TEXT.menu.front, TEXT.menu.back, TEXT.menu.toOrtho, TEXT.menu.frameSelected, TEXT.menu.walk]);
    expect(choices.filter((c) => !c.enabled)).toEqual([{ id: 'view.frameSelected', label: TEXT.menu.frameSelected, enabled: false, why: TEXT.menu.needsParts }]);
    for (const mode of ['object', 'edit'] as const) expect(r.run('view.pie', mode)).toBe(true);
    expect(opened).toEqual([
      { title: TEXT.menu.view, mode: 'object', ids: [...VIEW_PIE] },
      { title: TEXT.menu.view, mode: 'edit', ids: [...VIEW_PIE] },
    ]);
  });
  it("the pie's projection entry names the mode it switches to", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    for (const id of VIEW_PIE) r.register(id, { run: () => undefined });
    expect(viewPieChoices(r, 'object', false).find((c) => c.id === 'view.ortho')!.label).toBe(TEXT.menu.toOrtho);
    expect(viewPieChoices(r, 'object', true).find((c) => c.id === 'view.ortho')!.label).toBe(TEXT.menu.toPerspective);
  });
  it("the view pie's help names the projection entries the pie shows, not the menu's combined label", () => {
    const what = TEXT.keymap['view.pie'].what;
    expect(what).toContain(TEXT.menu.toOrtho);
    expect(what).toContain(TEXT.menu.toPerspective);
    expect(what).not.toContain(TEXT.menu.ortho);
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
  it("keys while open: its own key again closes it, as Blender's does; Esc closes; Enter takes the lit entry; 1 to 9 choose", () => {
    const o = { lit: 2, openKeys: ['Backquote'], mods: false };
    expect(pieKey('Backquote', o)).toEqual({ kind: 'close' });
    expect(pieKey('Backquote', { ...o, openKeys: ['KeyQ'] })).toEqual({ kind: 'none' }); // rebound: ` is just swallowed
    expect(pieKey('KeyQ', { ...o, openKeys: ['KeyQ'] })).toEqual({ kind: 'close' });
    expect(pieKey('Escape', o)).toEqual({ kind: 'close' });
    expect(pieKey('Enter', o)).toEqual({ kind: 'choose', i: 2 });
    expect(pieKey('Enter', { ...o, lit: -1 })).toEqual({ kind: 'none' });
    expect(pieKey('Digit5', o)).toEqual({ kind: 'choose', i: 4 });
    expect(pieKey('Numpad8', o)).toEqual({ kind: 'choose', i: 7 });
    expect(pieKey('Digit5', { ...o, mods: true })).toEqual({ kind: 'none' });
    expect(pieKey('Digit9', o)).toEqual({ kind: 'choose', i: 8 });
    expect(pieKey('Digit0', o)).toEqual({ kind: 'none' });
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
