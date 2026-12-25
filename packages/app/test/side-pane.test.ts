// SPDX-License-Identifier: MIT
// The place beside the view (view/side-pane.ts): the UV editor and the drawing of a form share it, one at a time, each with a width of its own.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { resetUvSplitWidth, UV_SPLIT_START_PX } from '../src/renderer/surface/uv-split';
import { SidePane, sidePane, type PaneId } from '../src/renderer/view/side-pane';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

/** The frame's row with the view in it, and a pane of each kind that writes down what it is told. */
function world() {
  const row = new FakeEl('div'), view = new FakeEl('div');
  row.append(view);
  const place = new SidePane(view as never);
  const told: string[] = [], turns: (PaneId | null)[] = [];
  const el: Record<PaneId, FakeEl> = { uv: new FakeEl('div'), form: new FakeEl('div'), hallway: new FakeEl('div') };
  const show = (id: PaneId): void => place.show(id, el[id] as never, { opened: () => void told.push(`${id} opened`), closed: () => void told.push(`${id} closed`) });
  place.onChange(() => void turns.push(place.shown));
  /** The pane on the page, its divider and the view, in the row's order. */
  const standing = (): string[] => row.children.map((x) => Object.entries(el).find(([, e]) => e === x)?.[0] ?? (x === view ? 'view' : 'divider'));
  const divider = (): FakeEl => row.children[1]!;
  return { place, row, view, el, told, turns, show, standing, divider };
}

describe('the place beside the view', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    resetUvSplitWidth();
  });
  afterEach(() => {
    resetUvSplitWidth();
    dom.restore();
  });

  it('a form waits while the UV editor is open', () => {
    const w = world();
    w.show('form');
    expect([w.place.shown, w.standing()]).toEqual(['form', ['form', 'divider', 'view']]);
    w.show('uv');
    expect([w.place.shown, w.standing()]).toEqual(['uv', ['uv', 'divider', 'view']]);
    expect(w.place.has('form')).toBe(true);
    // It wasn't closed: what it holds is as it was.
    expect(w.told).toEqual(['form opened', 'uv opened']);
    w.place.hide('uv');
    expect([w.place.shown, w.standing()]).toEqual(['form', ['form', 'divider', 'view']]);
    w.place.hide('form');
    expect([w.place.shown, w.standing()]).toEqual([null, ['view']]);
    expect(w.told).toEqual(['form opened', 'uv opened', 'uv closed', 'form closed']);
    expect(w.turns).toEqual(['form', 'uv', 'form', null]);
  });

  it('a form asked for while the UV editor is open waits from the start', () => {
    const w = world();
    w.show('uv');
    w.show('form');
    expect([w.place.shown, w.standing()]).toEqual(['uv', ['uv', 'divider', 'view']]);
    expect(w.told).toEqual(['uv opened']);
    // Let go of before it ever stood there: it has nothing to close.
    w.place.hide('form');
    w.place.hide('uv');
    expect(w.told).toEqual(['uv opened', 'uv closed']);
    expect(w.turns).toEqual(['uv', null]);
  });

  it('each keeps its own width', () => {
    const w = world();
    const drag = (by: number): void => {
      w.divider().fire('pointerdown', { clientX: 0, pointerId: 1 });
      w.divider().fire('pointermove', { clientX: by });
      w.divider().fire('pointerup', {});
    };
    w.show('form');
    drag(80);
    w.show('uv');
    expect(w.el.uv.style.width).toBe(`${UV_SPLIT_START_PX}px`);
    drag(-40);
    w.place.hide('uv');
    expect(w.el.form.style.width).toBe(`${UV_SPLIT_START_PX + 80}px`);
    // Kept for the window, not for the pane that was closed.
    w.place.hide('form');
    w.show('uv');
    expect(w.el.uv.style.width).toBe(`${UV_SPLIT_START_PX - 40}px`);
  });

  it('a frame has one place, whoever asks for it', () => {
    const { view } = world();
    expect(sidePane(view as never)).toBe(sidePane(view as never));
    expect(sidePane(new FakeEl('div') as never)).not.toBe(sidePane(view as never));
  });
});
