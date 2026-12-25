// SPDX-License-Identifier: MIT
// Ctrl+G's name box: the cursor is in it from the start, so a typed name is no command of the view; Enter makes the group, Esc doesn't.
import { TEXT } from '../src/shared/text';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { registerGroupActions } from '../src/renderer/actions/group-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { DocumentHost } from '../src/renderer/document';
import { FloatingMenu } from '../src/renderer/view/floating-menu';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const box = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[x, 0, 0], [x + 1, 1, 1]]) as api.Face[] });

describe("a menu that asks for a name", () => {
  let dom: ReturnType<typeof installFakeDom>;
  const heard = new Map<string, (e: unknown) => void>();
  let picked: FakeEl[] = [];
  const select = FakeEl.prototype.select;
  beforeEach(() => {
    dom = installFakeDom();
    picked = [];
    FakeEl.prototype.select = function (this: FakeEl) { picked.push(this); };
    (globalThis as unknown as { window: unknown }).window = { addEventListener: (t: string, fn: (e: unknown) => void) => void heard.set(t, fn), removeEventListener: (t: string) => void heard.delete(t) };
  });
  afterEach(() => {
    FakeEl.prototype.select = select;
    dom.restore();
  });
  const focused = (): FakeEl | null => document.activeElement as unknown as FakeEl | null;
  const key = (code: string, target: FakeEl): object => ({ code, target, preventDefault: () => undefined, stopPropagation: () => undefined });

  function group() {
    const design = api.applyEdits(api.newDesign('spacecraft', 'G'), [box(0), box(5)]).design;
    const sent: { args: readonly unknown[] }[] = [];
    const host = { design, companion: api.EMPTY_COMPANION, edit: async (_l: string, edits: { args: readonly unknown[] }[]) => void sent.push(...edits) } as unknown as DocumentHost;
    const ids = design.parts.map((p) => p.id);
    const element = new FakeEl('div');
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerGroupActions(r, { host: () => host, selection: { ids, set: () => undefined } as never, things: { off: () => new Set<number>(), hullsUnder: () => [], linesTouching: () => [] } as never, element: element as never, place: () => [0, 0], status: () => undefined, acted: () => undefined });
    void r.run('object.group', 'object');
    return { element, sent, ids };
  }

  it('Ctrl+G: a name with an H in it goes into the box, whose first name was picked, and Enter makes the group', async () => {
    const { element, sent, ids } = group();
    const at = focused()!;
    expect([at.tagName, at.value, picked]).toEqual(['input', TEXT.things.newName(1), [at]]);
    // The menu's own keys leave a letter to the box.
    let kept = true;
    heard.get('keydown')!({ ...key('KeyH', at), preventDefault: () => (kept = false), stopPropagation: () => (kept = false) });
    expect(kept).toBe(true);
    at.value = 'Hatch';
    at.fire('keydown', { code: 'Enter' });
    await new Promise((done) => setTimeout(done, 0));
    expect(sent.map((e) => e.args)).toEqual([[ids, 'Hatch']]);
    expect(element.children).toEqual([]);
  });

  it('Esc closes it and makes none', () => {
    const { element, sent } = group();
    heard.get('keydown')!(key('Escape', focused()!));
    expect([sent, element.children]).toEqual([[], []]);
  });

  it('a list with a box in one entry leaves the keys with the view', () => {
    const element = new FakeEl('div');
    new FloatingMenu().show(element as never, [0, 0], 'Merge', [{ id: 'centre', label: 'At Center', enabled: true }, { id: 'distance', label: 'By Distance', enabled: true, field: { value: '0.1', tip: '' } }], () => undefined);
    expect(focused()).toBe(null);
  });
});
