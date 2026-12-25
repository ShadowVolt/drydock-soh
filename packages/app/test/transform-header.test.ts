// SPDX-License-Identifier: MIT
// The header's Pivot and Orientation buttons (renderer/model/transform-header.ts) over a stand-in DOM: each names the
// choice, opens a menu, and a pick there runs the action through the registry, which sets the window's choice. The
// Orientation tooltip says when the choice works as Global for what is selected.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { registerTransformChoiceActions } from '../src/renderer/actions/transform-choice-actions';
import { snapsToo, transformHeader } from '../src/renderer/model/transform-header';
import { TransformChoices } from '../src/renderer/view/transform-choices';
import { viewFrames } from '../src/renderer/view/orientation';
import * as api from '@drydock-soh/core/api';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

/** Just enough of an element for the header: children, data, text, listeners and a click. */
class FakeElement {
  children: FakeElement[] = [];
  dataset: Record<string, string> = {};
  style: Record<string, string> = {};
  attrs: Record<string, string> = {};
  textContent = '';
  title = '';
  className = '';
  type = '';
  hidden = false;
  private on = new Map<string, ((e: unknown) => void)[]>();
  readonly classList = { toggle: () => undefined, add: () => undefined, remove: () => undefined };
  append(...c: FakeElement[]): void {
    this.children.push(...c);
  }
  setAttribute(k: string, v: string): void {
    this.attrs[k] = v;
  }
  addEventListener(type: string, fn: (e: unknown) => void): void {
    this.on.set(type, [...(this.on.get(type) ?? []), fn]);
  }
  getBoundingClientRect(): { left: number; top: number; bottom: number } {
    return { left: 40, top: 0, bottom: 24 };
  }
  click(): void {
    this.fire('click');
  }
  fire(type: string): void {
    for (const fn of this.on.get(type) ?? []) fn({ preventDefault: () => undefined });
  }
}

afterEach(() => vi.unstubAllGlobals());

/** Part 2 is a linked copy of part 1 turned 90 degrees about z; part 1 is the group's first (no turn of its own). */
const links: api.Companion['links'] = { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 2, matrix: api.rotation([0, 0, 1], 90) }] } };

function setUp() {
  vi.stubGlobal('document', { createElement: () => new FakeElement() });
  const choices = new TransformChoices();
  const selection = { ids: [1] as number[], active: 1 as number | null };
  const r = new ActionRegistry({ status: () => undefined, busy: () => true });
  registerTransformChoiceActions(r, choices);
  const shown: { title: string; ids: string[]; pick: (c: { id: string }) => void }[] = [];
  const menu = { show: (_p: unknown, _px: unknown, title: string, cs: readonly { id: string }[], pick: (c: { id: string }) => void) => void shown.push({ title, ids: cs.map((c) => c.id), pick }) };
  const tips: { el: { title: string }; text: () => string }[] = [];
  const view = {
    element: new FakeElement(),
    mode: 'object' as 'object' | 'edit',
    frames: () => viewFrames(choices.orientation, { editing: false, edit: null, links, selection }),
  };
  // keyTips' way: the latest text for an element replaces the one before, and sets its title now.
  const keyTip = (el: { title: string }, text: () => string): (() => void) => {
    const at = tips.find((t) => t.el === el);
    if (at) at.text = text;
    else tips.push({ el, text });
    el.title = text();
    return () => undefined;
  };
  const h = transformHeader({ choices, actions: r, keymap: () => KEYMAP, keyTip, selection: selection as never, view: view as never }, menu as never);
  return { choices, h, shown, tips, selection, view, r };
}

describe('the header Pivot button', () => {
  it('the Pivot button names the choice and its menu sets it', () => {
    const { choices, h, shown, tips } = setUp();
    const button = (h.element as unknown as FakeElement).children.find((c) => c.dataset.choice === 'pivot')!;
    expect(button.textContent).toBe(TEXT.pivot.button(TEXT.pivot.median));
    // It passes a running move's grab, so a choice made mid-move doesn't confirm it.
    expect('passesGrab' in button.dataset).toBe(true);
    expect(tips.some((t) => t.el === (button as never) && t.text() === withKeys(TEXT.pivot.tip, KEYMAP))).toBe(true);
    button.click();
    expect(shown).toHaveLength(1);
    expect(shown[0]!.title).toBe(TEXT.pivot.menu);
    expect(shown[0]!.ids).toEqual(['pivot.median', 'pivot.individual', 'pivot.cursor', 'pivot.active']);
    // Picked mid-move (the registry says busy): the pivot actions run anyway.
    shown[0]!.pick({ id: 'pivot.individual' });
    expect(choices.pivot).toBe('individual');
    expect(button.textContent).toBe(TEXT.pivot.button(TEXT.pivot.individual));
    // A choice from elsewhere (F3, the keys) shows on the button too; dispose stops following.
    choices.set({ pivot: 'cursor' });
    expect(button.textContent).toBe(TEXT.pivot.button(TEXT.pivot.cursor));
    h.dispose();
    choices.set({ pivot: 'active' });
    expect(button.textContent).toBe(TEXT.pivot.button(TEXT.pivot.cursor));
  });

  it('the Orientation button names the choice, its menu sets it, and its tooltip says when it works as Global', () => {
    const { choices, h, shown, selection } = setUp();
    const button = (h.element as unknown as FakeElement).children.find((c) => c.dataset.choice === 'orientation')!;
    expect(button.textContent).toBe(TEXT.orientation.button(TEXT.orientation.global));
    expect('passesGrab' in button.dataset).toBe(true);
    const tip = withKeys(TEXT.orientation.tip, KEYMAP);
    expect(button.title).toBe(tip);
    button.click();
    expect(shown[0]!.title).toBe(TEXT.orientation.menu);
    expect(shown[0]!.ids).toEqual(['orientation.global', 'orientation.local', 'orientation.normal']);
    // Local on part 1, which isn't a turned linked copy: the tooltip says Local works as Global.
    shown[0]!.pick({ id: 'orientation.local' });
    expect(choices.orientation).toBe('local');
    expect(button.textContent).toBe(TEXT.orientation.button(TEXT.orientation.local));
    expect(button.title).toBe(TEXT.orientation.tipWith(tip, TEXT.orientation.asGlobal(TEXT.orientation.local)));
    // Part 2 selected: its own axes, no note; read again when the pointer comes over the button.
    selection.ids = [2];
    selection.active = 2;
    button.fire('mouseenter');
    expect(button.title).toBe(tip);
    // Both selected, part 2 active: they share part 2's axes, and the tooltip says so.
    selection.ids = [1, 2];
    button.fire('mouseenter');
    expect(button.title).toBe(TEXT.orientation.tipWith(tip, TEXT.orientation.activeOnly));
    // Back on Global with both selected: the second press uses part 2's Local, and the tooltip says so too.
    choices.set({ orientation: 'global' });
    expect(button.title).toBe(TEXT.orientation.tipWith(tip, TEXT.orientation.activeOnly));
    h.dispose();
  });

  it('the Snap menu marks what is on and stays open while more is chosen; its button names what a move stops at', () => {
    const { choices, h, shown } = setUp();
    const button = (h.element as unknown as FakeElement).children.find((c) => c.dataset.choice === 'snap')!;
    expect(button.textContent).toBe(TEXT.snapping.button([]));
    expect('passesGrab' in button.dataset).toBe(true);
    button.click();
    expect(shown[0]!.ids).toEqual(['snapping.grid', 'snapping.point', 'snapping.edge', 'snapping.face', 'snapping.closest', 'snapping.pivot', 'snapping.toggle']);
    shown[0]!.pick({ id: 'snapping.point' });
    expect([...choices.snap.to]).toEqual(['grid', 'point']);
    expect(shown).toHaveLength(2);
    shown[1]!.pick({ id: 'snapping.toggle' });
    expect(button.textContent).toBe(TEXT.snapping.button([TEXT.snapping.grid, TEXT.snapping.point]));
    h.dispose();
  });

  it('Snap speaks for the rooms of Interior too while that tab shows, and not in edit mode', () => {
    const { h, shown, view } = setUp();
    const button = (h.element as unknown as FakeElement).children.find((c) => c.dataset.choice === 'snap')!;
    let on = true;
    const rooms = snapsToo({ action: 'interior.snap', word: TEXT.interior.shelf.snap, tip: TEXT.keymap['interior.snap'].what, on: () => on });
    expect(button.textContent).toBe(TEXT.snapping.button([TEXT.interior.shelf.snap]));
    button.click();
    expect(shown.at(-1)!.ids[0]).toBe('interior.snap');
    on = false;
    rooms.changed();
    expect(button.textContent).toBe(TEXT.snapping.button([]));
    on = true;
    view.mode = 'edit';
    rooms.changed();
    expect(button.textContent).toBe(TEXT.snapping.button([]));
    view.mode = 'object';
    rooms.off();
    expect(button.textContent).toBe(TEXT.snapping.button([]));
    button.click();
    expect(shown.at(-1)!.ids).not.toContain('interior.snap');
    h.dispose();
  });

  it('Proportional shows in edit mode alone; a falloff picked turns it on, and Falloff Menu opens at the button', () => {
    const { choices, h, shown, view, r } = setUp();
    const button = (h.element as unknown as FakeElement).children.find((c) => c.dataset.choice === 'proportional')!;
    expect([button.textContent, button.hidden]).toEqual([TEXT.proportional.button(null), true]);
    view.mode = 'edit';
    expect(r.run('proportional.menu', 'edit')).toBe(true);
    expect(shown[0]!.ids).toEqual(['proportional.smooth', 'proportional.sphere', 'proportional.root', 'proportional.sharp', 'proportional.linear', 'proportional.constant', 'proportional.connected', 'proportional.toggle']);
    shown[0]!.pick({ id: 'proportional.sharp' });
    expect(choices.proportional).toMatchObject({ on: true, shape: 'sharp', connected: false });
    expect([button.textContent, button.hidden]).toEqual([TEXT.proportional.button(TEXT.proportional.sharp), false]);
    h.dispose();
    expect(r.available('proportional.menu', 'edit')).toBeNull();
  });

  it('the choices start at Median and Global, and tell their listeners of a change only', () => {
    const c = new TransformChoices();
    expect([c.pivot, c.orientation]).toEqual(['median', 'global']);
    let told = 0;
    const off = c.onChange(() => told++);
    c.set({ pivot: 'median' });
    expect(told).toBe(0);
    c.set({ pivot: 'active' });
    expect(told).toBe(1);
    off();
    c.set({ pivot: 'cursor' });
    expect(told).toBe(1);
  });
});
