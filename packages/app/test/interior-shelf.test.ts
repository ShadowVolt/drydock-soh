// SPDX-License-Identifier: MIT
// Interior's buttons on the shelf (renderer/interior/shelf.ts), over the real kinds: a press on one opens the list of its kinds, one with a single kind begins it, and one whose
// tool is open puts it away.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { Shelf } from '../src/renderer/interior/shelf';
import { BUTTONS } from '../src/renderer/interior/shelf-kinds';
import { asMeshNow, toggleAsMesh } from '../src/renderer/model/new-part-choice';
import type { InteriorJob } from '../src/shared/interior-menu';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { settle } from './helpers/loop-host';

let dom: ReturnType<typeof installFakeDom>;
let shelf: Shelf | null = null;
beforeEach(() => {
  dom = installFakeDom();
  Object.assign((globalThis as unknown as { window: object }).window, new FakeEl('window'), { addEventListener: FakeEl.prototype.addEventListener, removeEventListener: FakeEl.prototype.removeEventListener, fire: FakeEl.prototype.fire });
});
afterEach(() => {
  shelf?.dispose();
  shelf = null;
  dom.restore();
});

function open(job: InteriorJob) {
  const view = new FakeEl('div'), place = new FakeEl('div');
  dom.body.append(view, place);
  const ran: string[] = [];
  const host = { design: null, companion: api.EMPTY_COMPANION };
  const state = {
    tool: null as string | null, toolWith: {} as object,
    openTool: (t: string | null, w: object = {}) => {
      Object.assign(state, { tool: t, toolWith: w });
      shelf!.update(new Set(['tool']));
    },
  };
  const none = (): (() => void) => () => undefined;
  const d = {
    state, host: () => host,
    ctx: {
      jobs: { interior: { now: job, onChange: none } }, view: { element: view, mode: 'object', edit: { on: false, onChange: none, toggle: () => undefined } }, keyTip: none, keymap: () => [], selection: { ids: [] },
      actions: { available: () => true, run: (id: string) => void ran.push(id) },
    },
  } as unknown as InteriorDeps;
  shelf = new Shelf(d, place as never);
  const button = (id: string): FakeEl => place.querySelector(`[data-tool="${id}"]`)!;
  return {
    state, ran, d, button,
    /** As a mouse does it: the press first, which closes an open menu. */
    press: async (id: string): Promise<void> => {
      (globalThis as unknown as { window: FakeEl }).window.fire('pointerdown', { target: button(id) });
      button(id).click();
      await settle();
    },
    menu: (): FakeEl | null => view.querySelector('.floating-menu'),
    listed: (): string[] => (view.querySelector('.floating-menu')?.querySelectorAll('button') ?? []).map((b) => b.dataset.id!),
    choose: (id: string): void => view.querySelector('.floating-menu')!.querySelectorAll('button').find((b) => b.dataset.id === id)!.click(),
  };
}

describe('a press on a button of the shelf', () => {
  for (const job of ['layout', 'furnish'] as const) {
    it(`lists the kinds of each in ${job}, and begins one that has a single kind`, async () => {
      const t = open(job);
      // Import opens a file window.
      for (const b of BUTTONS[job].filter((x) => x.id !== 'import')) {
        const kinds = b.kinds(t.d).map((k) => k.id);
        await t.press(b.id);
        if (kinds.length > 1) {
          expect([t.state.tool, t.listed()], b.id).toEqual([null, kinds]);
          // Again puts the list away.
          await t.press(b.id);
          expect(t.menu(), b.id).toBeNull();
        } else {
          expect([t.state.tool !== null, t.menu()], b.id).toEqual([true, null]);
          await t.press(b.id);
          expect(t.state.tool, b.id).toBeNull();
        }
      }
    });
  }

  it('lists again after a kind was used, and puts the tool away while it is open', async () => {
    const t = open('layout');
    await t.press('room');
    t.choose('dome');
    expect([t.state.tool, t.button('room').getAttribute('aria-pressed')]).toEqual(['block', 'true']);
    await t.press('room');
    expect([t.state.tool, t.menu(), t.button('room').getAttribute('aria-pressed')]).toEqual([null, null, 'false']);
    await t.press('room');
    expect([t.state.tool, t.listed()[0]]).toEqual([null, 'box']);
  });

  it('begins each kind of platform, and none in a ship without a room', async () => {
    const t = open('layout');
    for (const kind of ['box', 'corners', 'floor']) {
      await t.press('platform');
      t.choose(kind);
      expect([t.state.tool, t.state.toolWith, t.button('platform').getAttribute('aria-pressed')]).toEqual(['platform', { platform: kind }, 'true']);
      await t.press('platform');
      expect(t.state.tool).toBeNull();
    }
    Object.assign(t.state, { view: { rooms: [] } });
    await t.press('platform');
    expect(t.menu()!.querySelectorAll('button').map((b) => [b.disabled, b.title])).toEqual([1, 2, 3].map(() => [true, TEXT.interior.platform.noRoom]));
  });

  it('begins what Crew has at once', async () => {
    const t = open('crew');
    await t.press('interior.route');
    expect([t.ran, t.menu()]).toEqual([['interior.route'], null]);
  });

  it('has no second button beside it', () => {
    const t = open('layout');
    expect((shelf!.element as unknown as FakeEl).querySelectorAll('button').map((b) => b.dataset.tool)).toEqual(BUTTONS.layout.map((b) => b.id));
    expect(t.button('room').getAttribute('aria-haspopup')).toBe('menu');
  });

  it('a choice that stays, as Shapes Are Mesh, is no open tool', async () => {
    const t = open('furnish');
    if (!asMeshNow(t.d.host())) toggleAsMesh(t.d.host());
    await t.press('shape');
    expect([t.button('shape').getAttribute('aria-pressed'), t.listed().includes('add.asMesh')]).toEqual(['false', true]);
    t.choose('add.asMesh');
    expect(t.ran).toEqual(['add.asMesh']);
  });
});
