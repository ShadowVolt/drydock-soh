// SPDX-License-Identifier: MIT
// The Outliner's Group and Ungroup buttons: visible discoverability wired to object.group and object.ungroup.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { registerGroupActions } from '../src/renderer/actions/group-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { DocumentHost } from '../src/renderer/document';
import { Outliner } from '../src/renderer/model/outliner';
import { Selection } from '../src/renderer/view/picking';
import { Things } from '../src/renderer/view/things';
import type { WorkspaceContext } from '../src/renderer/workspaces';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const box = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[x, 0, 0], [x + 1, 1, 1]]) as api.Face[] });

describe('outliner group and ungroup buttons', () => {
  let dom: ReturnType<typeof installFakeDom>;
  const heard = new Map<string, (e: unknown) => void>();

  beforeEach(() => {
    dom = installFakeDom();
    (globalThis as unknown as { window: unknown }).window = {
      addEventListener: (t: string, fn: (e: unknown) => void) => void heard.set(t, fn),
      removeEventListener: (t: string) => void heard.delete(t),
      innerHeight: 900,
    };
  });

  afterEach(() => {
    dom.restore();
  });

  function setup(companion: api.Companion = api.EMPTY_COMPANION) {
    const design = api.applyEdits(api.newDesign('spacecraft', 'G'), [box(0), box(5)]).design;
    const ids = design.parts.map((p) => p.id);
    const sent: api.Edit[] = [];
    const stateListeners = new Set<() => void>();
    const editListeners = new Set<() => void>();
    let mode: 'object' | 'edit' = 'object';
    const host = {
      design,
      companion,
      edit: async (_label: string, edits: readonly api.Edit[]) => {
        sent.push(...edits);
      },
    } as unknown as DocumentHost;

    const things = new Things(() => ({ design: host.design, companion: host.companion }));
    const selection = new Selection();
    selection.bringing(things);
    const viewEl = new FakeEl('div');
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerGroupActions(actions, {
      host: () => host,
      selection,
      things,
      element: viewEl as never,
      place: () => [0, 0],
      status: () => undefined,
      acted: () => undefined,
    });

    const ctx = {
      session: {
        host,
        onState: (fn: () => void) => {
          stateListeners.add(fn);
          return () => stateListeners.delete(fn);
        },
      },
      selection,
      keymap: () => KEYMAP,
      keyTip: (el: { title: string }, text: () => string) => {
        el.title = text();
        return () => undefined;
      },
      status: () => undefined,
      actions,
      view: {
        get mode() {
          return mode;
        },
        busy: () => false,
        things,
        shown: {
          outOfSight: () => new Set<number>(),
          setAside: () => new Set<number>(),
          gameOut: () => new Set<number>(),
          local: { ids: null },
          onLocal: () => () => undefined,
          withAlong: (xs: readonly number[]) => [...xs],
        },
        edit: {
          part: null,
          onChange: (fn: () => void) => {
            editListeners.add(fn);
            return () => editListeners.delete(fn);
          },
        },
      },
    } as unknown as WorkspaceContext;

    const outliner = new Outliner(ctx);
    const root = outliner.element as unknown as FakeEl;
    const groupBtn = root.querySelector('button[data-action="group"]')!;
    const ungroupBtn = root.querySelector('button[data-action="ungroup"]')!;
    const setMode = (next: 'object' | 'edit') => {
      mode = next;
      for (const fn of editListeners) fn();
    };
    return { outliner, root, groupBtn, ungroupBtn, selection, ids, sent, setMode, viewEl };
  }

  it('renders Group and Ungroup buttons disabled when nothing is selected', () => {
    const { outliner, groupBtn, ungroupBtn } = setup();
    expect(groupBtn.textContent).toBe(TEXT.actions['object.group']);
    expect(ungroupBtn.textContent).toBe(TEXT.actions['object.ungroup']);
    expect(groupBtn.disabled).toBe(true);
    expect(ungroupBtn.disabled).toBe(true);
    expect(groupBtn.title).toBe(TEXT.menu.needsParts);
    expect(ungroupBtn.title).toBe(TEXT.menu.needsParts);
    outliner.dispose();
  });

  it('enables Group when parts are selected, shows Ctrl+G and Shift+G in tooltip, and runs object.group', () => {
    const { outliner, groupBtn, ungroupBtn, selection, ids, viewEl } = setup();
    selection.set(ids);
    expect(groupBtn.disabled).toBe(false);
    expect(ungroupBtn.disabled).toBe(true);
    expect(groupBtn.title).toContain('Ctrl+G');
    expect(groupBtn.title).toContain('Shift+G');
    groupBtn.fire('click');
    // FloatingMenu opens the name box on the view element.
    expect(viewEl.children.length).toBeGreaterThan(0);
    outliner.dispose();
  });

  it('enables Ungroup when a group is selected, shows Ctrl+Shift+G in tooltip, and runs object.ungroup', async () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'G') as never);
    doc.apply(api.commandOfEdits([box(0), box(5)], 'Boxes') as never);
    const gIds = doc.design.parts.map((p) => p.id);
    doc.apply(api.commandOfEdits([api.groupParts(gIds, 'Nacelle')], 'Group') as never);
    const grouped = doc.companion;
    const { outliner, groupBtn, ungroupBtn, selection, ids, sent } = setup(grouped);
    selection.set(ids);
    expect(groupBtn.disabled).toBe(true);
    expect(ungroupBtn.disabled).toBe(false);
    expect(ungroupBtn.title).toContain('Ctrl+Shift+G');
    ungroupBtn.fire('click');
    await new Promise((done) => setTimeout(done, 0));
    expect(sent.map((e) => e.op)).toEqual(['ungroup']);
    outliner.dispose();
  });

  it('disables both buttons in edit mode', () => {
    const { outliner, groupBtn, ungroupBtn, selection, ids, setMode } = setup();
    selection.set(ids);
    expect(groupBtn.disabled).toBe(false);
    const tips = [groupBtn.title, ungroupBtn.title];
    setMode('edit');
    expect(groupBtn.disabled).toBe(true);
    expect(ungroupBtn.disabled).toBe(true);
    // Each says why it is off, not what it would do.
    expect(tips).not.toContain(groupBtn.title);
    expect(ungroupBtn.title).toBe(groupBtn.title);
    outliner.dispose();
  });
});
