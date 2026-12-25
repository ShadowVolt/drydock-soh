// SPDX-License-Identifier: MIT
// Edit › Undo History (renderer/view/history-list.ts): the list of the worker's steps, Claude's marked, and the jump to
// one, made of undos or redos sent one at a time over a real WindowDoc and DocServer.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { undoAndRedo } from '../src/renderer/actions/app-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { MenuChoice } from '../src/renderer/model/edit-menus';
import { HistoryList, historyChoices, jumpBy, registerHistoryList, stepsTo } from '../src/renderer/view/history-list';
import type { DocumentHost } from '../src/renderer/worker-host';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

const shift = (x: number): api.Edit => api.transformParts([1], api.translation([x, 0, 0]));
const far = api.addPartOfType('Hull', { faces: api.box([100000, -1, -1], [100002, 1, 1]) });

/** A host over a real worker with three steps: the user's A, Claude's B, the user's C. */
async function threeSteps() {
  const doc = loopDoc();
  const { host } = await doc.open(sampleBytes(), null);
  const opened = api.saveDesign(host.design);
  await host.edit('A', [shift(1)]);
  await doc.server.tool('apply_edits', { edits: [far], label: 'B' });
  await settle();
  await host.edit('C', [shift(2)]);
  return { doc, host, opened };
}

/** A floating menu stand-in: keeps what it was shown, and picks by id. */
function fakeMenu() {
  let shown: { title: string; choices: readonly MenuChoice[]; pick: (c: MenuChoice) => void } | null = null;
  return {
    get open() {
      return shown !== null;
    },
    show: (_p: HTMLElement, _px: readonly [number, number], title: string, choices: readonly MenuChoice[], pick: (c: MenuChoice) => void) => void (shown = { title, choices, pick }),
    close: () => void (shown = null),
    get shown() {
      return shown;
    },
    pick(id: string) {
      const s = shown!;
      shown = null;
      s.pick(s.choices.find((c) => c.id === id)!);
    },
  };
}

function listOver(host: () => DocumentHost, o: { busy?: () => boolean; beforeUndo?: () => Promise<void> } = {}) {
  const said: string[] = [];
  const menu = fakeMenu();
  const list = new HistoryList({ host, parent: () => ({}) as HTMLElement, place: (at) => at ?? [0, 0], busy: o.busy ?? (() => false), status: (t) => void said.push(t), ...(o.beforeUndo ? { beforeUndo: o.beforeUndo } : {}) }, menu as never);
  return { list, menu, said };
}

describe('Edit › Undo and Redo while an edit waits', () => {
  /** The three steps, with a fourth edit that is made when `free` is called, and what the queue's end is (LayersPanel.settled). */
  async function queued() {
    const { host } = await threeSteps();
    let free!: () => void;
    const tail = new Promise<void>((r) => (free = r)).then(() => host.edit('Queued', [shift(5)]));
    return { host, free, steps: undoAndRedo({ host: () => host, beforeUndo: async () => void (await tail) }) };
  }

  it('undo and then redo leave the design with the edit made, as they do with nothing queued', async () => {
    const { host, free, steps } = await queued();
    const both = [steps.undo(), steps.redo()];
    await settle();
    free();
    await Promise.all(both);
    await settle();
    expect(host.undoLabel).toBe('Queued');
    expect(await host.history()).toMatchObject({ at: 4 });
  });

  it('redo alone comes after the edit, which leaves nothing to redo', async () => {
    const { host, free, steps } = await queued();
    await host.undo();
    const redo = steps.redo();
    await settle();
    expect(host.redoLabel, 'nothing redone before the edit is made').toBe('C');
    free();
    await redo;
    await settle();
    expect((await host.history())!.steps.map((s) => s.label)).toEqual(['A', 'B', 'Queued']);
    expect(await host.history()).toMatchObject({ at: 3 });
  });
});

describe('Undo History', () => {
  it('stepsTo counts undos back and redos on', () => {
    expect(stepsTo(5, 2)).toEqual({ undo: 3 });
    expect(stepsTo(2, 4)).toEqual({ redo: 2 });
    expect(stepsTo(3, 3)).toEqual({ undo: 0 });
  });

  it('lists "Original" then each step, Claude\'s marked, the one it is at marked current', () => {
    const c = historyChoices({ steps: [{ label: 'A', by: 'user' }, { label: 'B', by: 'claude' }, { label: 'C', by: 'user' }], at: 2 });
    expect(c.map((x) => x.label)).toEqual([TEXT.history.original, 'A', TEXT.history.byClaude('B'), 'C']);
    expect(c.map((x) => x.id)).toEqual(['0', '1', '2', '3']);
    expect(c.filter((x) => x.current).map((x) => x.id)).toEqual(['2']);
    expect(TEXT.history.byClaude('B')).toContain('B');
  });

  it('choosing Original undoes every step one at a time, and choosing the last brings them back; the history and the design follow', async () => {
    const { host, opened } = await threeSteps();
    const withC = api.saveDesign(host.design);
    const { list, menu, said } = listOver(() => host);
    const events: string[] = [];
    host.onChange((_e, by) => void events.push(by));
    await list.show();
    expect(menu.shown!.title).toBe(TEXT.history.title);
    expect(menu.shown!.choices.find((c) => c.current)?.id).toBe('3');
    menu.pick('0');
    await settle();
    // Three undos, three step events, the design as opened, and the worker's history at its start.
    expect(events).toEqual(['user', 'user', 'user']);
    expect(api.saveDesign(host.design)).toEqual(opened);
    expect(host.undoLabel).toBeNull();
    expect(await host.history()).toMatchObject({ at: 0 });
    await list.show();
    menu.pick('3');
    await settle();
    expect(events).toHaveLength(6);
    expect(api.saveDesign(host.design)).toEqual(withC);
    expect(await host.history()).toEqual({ steps: [{ label: 'A', by: 'user' }, { label: 'B', by: 'claude' }, { label: 'C', by: 'user' }], at: 3 });
    expect(said).toEqual([]);
  });

  it('refuses while a move runs, and when a step came after the list opened, changing nothing', async () => {
    const { doc, host } = await threeSteps();
    let busy = true;
    const { list, menu, said } = listOver(() => host, { busy: () => busy });
    await list.show();
    menu.pick('0');
    await settle();
    expect(said).toEqual([TEXT.history.busy]);
    expect(host.undoLabel).toBe('C');
    busy = false;
    await list.show();
    await doc.server.tool('apply_edits', { edits: [shift(3)], label: 'D' });
    await settle();
    menu.pick('1');
    await settle();
    expect(said.at(-1)).toBe(TEXT.history.outOfDate);
    expect(host.undoLabel).toBe('D');
  });

  it('waits for the edits asked for before it, as Ctrl+Z does: they are in the list, and the choice takes them back', async () => {
    const { host } = await threeSteps();
    // The Layers list holds an edit back until the one before it is made (LayersPanel.settled).
    const before = api.saveDesign(host.design);
    let free!: () => void;
    const queued = new Promise<void>((r) => (free = r)).then(() => host.edit('Queued', [shift(5)]));
    const { list, menu, said } = listOver(() => host, { beforeUndo: async () => void (await queued) });
    const showing = list.show();
    await settle();
    free();
    await showing;
    expect(menu.shown!.choices.map((c) => c.label).at(-1)).toBe('Queued');
    menu.pick('3');
    await settle();
    expect(said).toEqual([]);
    expect(api.saveDesign(host.design)).toEqual(before);
    expect(await host.history()).toMatchObject({ at: 3 });
  });

  it('an edit asked for while the list is open is made first; the choice was of a list without it, so it undoes nothing and says so', async () => {
    const { host } = await threeSteps();
    let free!: () => void;
    let queued: Promise<unknown> = Promise.resolve();
    const { list, menu, said } = listOver(() => host, { beforeUndo: async () => void (await queued) });
    await list.show();
    queued = new Promise<void>((r) => (free = r)).then(() => host.edit('Queued', [shift(5)]));
    menu.pick('1');
    await settle();
    expect(host.undoLabel).toBe('C');
    free();
    await queued;
    await settle();
    expect(host.undoLabel).toBe('Queued');
    expect(said).toEqual([TEXT.history.outOfDate]);
  });

  it("a jump stops where it is when Claude's step comes in partway", async () => {
    const { doc, host } = await threeSteps();
    let claudeSent = false;
    // Claude's step lands while the first undo is out: the jump stops after it, and says why.
    const r = await jumpBy(
      {
        undo: async () => {
          const c = await host.undo();
          if (!claudeSent) {
            claudeSent = true;
            await doc.server.tool('apply_edits', { edits: [shift(4)], label: 'E' });
            await settle();
          }
          return c;
        },
        redo: () => host.redo(),
        onChange: (fn) => host.onChange(fn),
      },
      { undo: 3 },
      () => false,
    );
    expect(r).toBe('changed');
    expect(await host.history()).toEqual({ steps: [{ label: 'A', by: 'user' }, { label: 'B', by: 'claude' }, { label: 'E', by: 'claude' }], at: 3 });
  });

  it('Edit › Undo History is grayed with the reason until there is a step to undo or redo', async () => {
    const doc = loopDoc();
    const { host } = await doc.open(sampleBytes(), null);
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    let shown = 0;
    registerHistoryList(r, { show: async () => void shown++ }, () => host);
    expect(r.available('history.list', 'object')).toBe(TEXT.history.empty);
    await host.edit('A', [shift(1)]);
    expect(r.available('history.list', 'edit')).toBe(true);
    await host.undo();
    expect(r.run('history.list', 'object')).toBe(true);
    expect(shown).toBe(1);
  });

  it('a lost worker says the list could not be read', async () => {
    const { list, said, menu } = listOver(() => ({ history: async () => null }) as unknown as DocumentHost);
    await list.show();
    expect(said).toEqual([TEXT.history.lost]);
    expect(menu.open).toBe(false);
  });
});
