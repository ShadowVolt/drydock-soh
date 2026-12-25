// SPDX-License-Identifier: MIT
// The canvas one draws on (renderer/drawing/draw-sheet.ts): a press that becomes a click or a drag, what calls one off, and what is in sight.
// The floor plan's own use of it is in plan-pane.test.ts.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { DrawSheet, sheetView, type Mods, type SheetDrag, type SheetHooks, type SheetPress } from '../src/renderer/drawing/draw-sheet';
import type { Px } from '../src/renderer/drawing/sheet';
import { KEYMAP } from '../src/shared/keys';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const [WIDE, TALL] = [400, 300];
/** The drawing is 10 by 10 ft round (5, 5), with nothing left free: 30 px a foot. */
const BOX = { x0: 0, y0: 0, x1: 10, y1: 10 };

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  for (const end of ends.splice(0)) end();
  dom.restore();
});

/** A sheet whose drags and clicks write down what is done with them. `press`: what a press there is, a drag and a click when left out. */
function sheet(more: Partial<SheetHooks> = {}) {
  const did: unknown[][] = [];
  const at = (p: api.Vec2): number[] => p.map((v) => +v.toFixed(3));
  const drag: SheetDrag = { to: (p: api.Vec2, m: Mods) => void did.push(['to', ...at(p), m.ctrl, m.shift]), release: () => void did.push(['release']), cancel: () => void did.push(['cancel']) };
  const view = sheetView(() => BOX, [0, 0], [0, 0]);
  let emulate = false;
  const area = new FakeEl('div');
  const s = new DrawSheet(area as never, {
    label: 'A drawing', hand: { keymap: () => KEYMAP, emulate: () => emulate }, view: () => view, draw: () => undefined,
    press: (p): SheetPress => ({ begin: () => (did.push(['begin', ...at(p.at)]), drag), click: () => void did.push(['click', ...at(p.at)]) }),
    point: (p) => (did.push(p ? ['point', ...at(p.at)] : ['left']), p ? 'pointer' : undefined),
    ...more,
  });
  const canvas = area.querySelector('canvas')!;
  for (const e of [area, canvas]) e.getBoundingClientRect = () => ({ left: 0, top: 0, right: WIDE, bottom: TALL, width: WIDE, height: TALL });
  s.resized();
  ends.push(() => s.dispose());
  const fire = (type: string, [x, y]: Px, e: object = {}): void => canvas.fire(type, { button: 0, buttons: 1, pointerId: 1, clientX: x, clientY: y, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...e });
  return {
    s, view, canvas, did, fire, emulate: (on: boolean) => void (emulate = on),
    acts: () => did.splice(0).filter(([what]) => what !== 'point' && what !== 'left'),
    key: (code: string, e: object = {}): boolean => s.key({ code, key: code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined, ...e } as never),
  };
}
/** The pixel of a place, as all of the drawing is fitted in. */
const px = (x: number, y: number): Px => [WIDE / 2 + (x - 5) * 30, TALL / 2 - (y - 5) * 30];

describe('a press', () => {
  it('let go in place, or a hand further, is a click where it went down', () => {
    const t = sheet();
    t.fire('pointerdown', px(2, 3));
    t.fire('pointermove', [px(2, 3)[0] + 3, px(2, 3)[1] + 2]);
    t.fire('pointerup', px(2, 3));
    expect(t.acts()).toEqual([['click', 2, 3]]);
  });

  it('moved on is a drag, which follows and is let go', () => {
    const t = sheet();
    t.fire('pointerdown', px(2, 3));
    t.fire('pointermove', px(4, 3));
    expect(t.s.busy).toBe(true);
    t.fire('pointermove', px(6, 7), { ctrlKey: true });
    t.fire('pointerup', px(6, 7));
    expect(t.acts()).toEqual([['begin', 2, 3], ['to', 4, 3, false, false], ['to', 6, 7, true, false], ['release']]);
    expect([t.s.busy, t.s.pressed]).toEqual([false, false]);
  });

  it('without a drag from there is a click wherever it is let go, and nothing when the drag has nothing to take', () => {
    const t = sheet({ press: (p) => ({ begin: p.at[0] < 5 ? null : () => null, click: () => void t.did.push(['click']) }) });
    for (const x of [2, 8]) {
      t.fire('pointerdown', px(x, 3));
      t.fire('pointermove', px(x, 6));
      t.fire('pointerup', px(x, 6));
    }
    expect(t.acts()).toEqual([['click']]);
  });

  it('is called off by Esc, undo, another button and a lost pointer, and what comes after it does nothing', () => {
    const t = sheet();
    const calls: (() => void)[] = [
      () => expect(t.key('Escape')).toBe(true),
      () => expect(t.key('KeyZ', { ctrlKey: true })).toBe(true),
      () => t.fire('pointerdown', px(4, 3), { button: 2 }),
      () => t.fire('pointercancel', px(4, 3)),
      () => t.fire('lostpointercapture', px(4, 3), { buttons: 1 }),
    ];
    for (const call of calls) {
      t.fire('pointerdown', px(2, 3));
      t.fire('pointermove', px(4, 3));
      call();
      t.fire('pointerup', px(4, 3));
      expect(t.acts()).toEqual([['begin', 2, 3], ['to', 4, 3, false, false], ['cancel']]);
    }
    expect(t.key('Escape')).toBe(false);
  });

  it('works its place out again when Ctrl or Shift goes down or up', () => {
    const t = sheet();
    t.fire('pointerdown', px(2, 3));
    t.fire('pointermove', px(4, 3));
    t.did.length = 0;
    expect(t.key('ControlLeft', { ctrlKey: true })).toBe(true);
    t.s.keyUp({ ctrlKey: false, metaKey: false, altKey: false, shiftKey: true } as never);
    expect(t.acts()).toEqual([['to', 4, 3, true, false], ['to', 4, 3, false, true]]);
  });
});

describe('pointing', () => {
  it('says where the pointer is and takes its shape, and that it left', () => {
    const t = sheet();
    t.fire('pointermove', px(2, 3));
    expect([t.did, t.canvas.style.cursor, t.s.pointer]).toEqual([[['point', 2, 3]], 'pointer', px(2, 3)]);
    t.fire('pointerleave', px(2, 3));
    expect([t.did.at(-1), t.s.pointer]).toEqual([['left'], null]);
  });

  it('is over as a drag begins, and a sheet that leaves the page says so once', () => {
    const t = sheet();
    t.fire('pointermove', px(2, 3));
    t.fire('pointerdown', px(2, 3));
    t.did.length = 0;
    t.fire('pointermove', px(4, 3));
    expect(t.did.map(([what]) => what)).toEqual(['begin', 'left', 'to']);
    t.fire('pointerup', px(4, 3));
    t.did.length = 0;
    t.s.left();
    t.s.left();
    expect(t.did).toEqual([['left']]);
  });
});

describe('what is in sight', () => {
  it('the wheel keeps the place under the pointer, and out as far as it goes is all of it again', () => {
    const t = sheet();
    const at = px(8, 2);
    for (let i = 0; i < 3; i++) t.fire('wheel', at, { deltaY: -100 });
    const s = t.s.sight;
    expect(s.scale).toBeCloseTo(30 * 1.18 ** 3, 6);
    t.did.length = 0;
    t.fire('pointermove', at);
    expect(t.did).toEqual([['point', 8, 2]]);
    for (let i = 0; i < 4; i++) t.fire('wheel', at, { deltaY: 100 });
    expect([t.view.fit, t.s.sight.scale, t.s.sight.middle]).toEqual([true, 30, [5, 5]]);
    for (let i = 0; i < 40; i++) t.fire('wheel', at, { deltaY: -100 });
    expect(t.s.sight.scale).toBeCloseTo(12 * 30, 6);
  });

  it('the middle button slides it, and fit() puts it back', () => {
    const t = sheet();
    t.fire('pointerdown', [100, 100], { button: 1 });
    t.fire('pointermove', [130, 160], { button: 1 });
    t.fire('pointerup', [130, 160], { button: 1 });
    expect(t.s.sight.middle).toEqual([expect.closeTo(4, 9), expect.closeTo(7, 9)]);
    expect(t.acts()).toEqual([]);
    t.s.fit();
    expect(t.s.sight.middle).toEqual([5, 5]);
  });

  it('Alt makes the left button the middle one with Emulate 3 Button Mouse, but where the press wants Alt', () => {
    for (const alt of [false, true]) {
      const t = sheet({ press: () => ({ alt, begin: () => ({ to: () => undefined, release: () => undefined, cancel: () => undefined }), click: () => undefined }) });
      t.emulate(true);
      t.fire('pointerdown', [100, 100], { altKey: true });
      t.fire('pointermove', [130, 100], { altKey: true });
      t.fire('pointerup', [130, 100], { altKey: true });
      expect(t.s.sight.middle[0]).toBeCloseTo(alt ? 5 : 4, 9);
    }
  });

  it('nothing slides under a drag while what has to be in sight grows', () => {
    let wide = 10;
    const view = sheetView(() => ({ ...BOX, x1: wide }), [0, 0], [0, 0]);
    const t = sheet({ view: () => view });
    t.fire('pointerdown', px(2, 3));
    t.fire('pointermove', px(4, 3));
    wide = 40;
    expect(t.s.sight.scale).toBe(30);
    t.fire('pointerup', px(4, 3));
    expect(t.s.sight.scale).toBe(10);
  });
});
