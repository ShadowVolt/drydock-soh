// SPDX-License-Identifier: MIT
// The full-size image view (UI follow-up Task 3): fitted at first, the wheel zooming about the pointer, a drag panning,
// 1 for one image pixel per screen pixel, Home to fit, Esc to close, a piece of a sheet with a switch to the whole
// sheet, and the caller's URL never freed by the view.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { ImageView, ZOOM_LIMITS, actualFraming, drawnSharp, fitFraming, panBy, wheelFactor, zoomAbout } from '../src/renderer/surface/image-view';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

describe('the image view framing', () => {
  const view = { w: 400, h: 400 };

  it('fits the whole picture and centers it', () => {
    expect(fitFraming({ w: 200, h: 100 }, view)).toEqual({ zoom: 2, x: 0, y: 100 });
    // A picture larger than the window comes down to it.
    expect(fitFraming({ w: 800, h: 800 }, view)).toEqual({ zoom: 0.5, x: 0, y: 0 });
  });

  it('zooms about the pointer: the picture point under it stays under it', () => {
    const content = { w: 200, h: 100 };
    const f = fitFraming(content, view);
    const at = { x: 100, y: 150 };
    const before = { x: (at.x - f.x) / f.zoom, y: (at.y - f.y) / f.zoom };
    const g = zoomAbout(f, at, 1.5, content, view);
    expect(g.zoom).toBeCloseTo(3);
    expect({ x: (at.x - g.x) / g.zoom, y: (at.y - g.y) / g.zoom }).toEqual({ x: expect.closeTo(before.x), y: expect.closeTo(before.y) });
    // The limits hold.
    expect(zoomAbout(f, at, 1e9, content, view).zoom).toBe(ZOOM_LIMITS.max);
    expect(zoomAbout(f, at, 1e-9, content, view).zoom).toBe(ZOOM_LIMITS.min);
  });

  it('1 is one image pixel per screen pixel, whatever the display scale', () => {
    const content = { w: 64, h: 64 };
    const f = fitFraming(content, view);
    expect(actualFraming(f, content, view, 1).zoom).toBe(1);
    expect(actualFraming(f, content, view, 2).zoom).toBe(0.5);
    // About the middle of the window.
    const g = actualFraming(f, content, view, 1);
    expect({ x: g.x + 32, y: g.y + 32 }).toEqual({ x: 200, y: 200 });
  });

  it('a pan keeps some of the picture in the window', () => {
    const content = { w: 100, h: 100 };
    const f = { zoom: 1, x: 50, y: 50 };
    expect(panBy(f, 10, -5, content, view)).toEqual({ zoom: 1, x: 60, y: 45 });
    const away = panBy(f, 99999, 99999, content, view);
    expect(away.x).toBeLessThan(view.w);
    expect(away.y).toBeLessThan(view.h);
    expect(panBy(f, -99999, -99999, content, view).x).toBeGreaterThan(-content.w);
  });

  it('pixels are blocks from one screen pixel per image pixel up, and the wheel steps are smooth', () => {
    expect(drawnSharp(1, 1)).toBe(true);
    expect(drawnSharp(8, 1)).toBe(true);
    expect(drawnSharp(0.5, 1)).toBe(false);
    expect(drawnSharp(0.5, 2)).toBe(true);
    expect(wheelFactor(-100)).toBeGreaterThan(1);
    expect(wheelFactor(100)).toBeLessThan(1);
    expect(wheelFactor(0)).toBe(1);
  });
});

describe('the image view dialog', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let revoked: string[];
  const saved = { revoke: URL.revokeObjectURL };
  beforeEach(() => {
    dom = installFakeDom();
    const doc = (globalThis as unknown as { document: { createElement(t: string): FakeEl } }).document;
    const make = doc.createElement.bind(doc);
    // A dialog that opens and closes.
    doc.createElement = (t: string): FakeEl => {
      const e = make(t);
      if (t === 'dialog') Object.assign(e, { showModal: () => undefined, close: () => undefined });
      return e;
    };
    (globalThis as unknown as { window: Record<string, unknown> }).window.devicePixelRatio = 1;
    revoked = [];
    URL.revokeObjectURL = (u: string): void => void revoked.push(u);
  });
  afterEach(() => {
    URL.revokeObjectURL = saved.revoke;
    dom.restore();
  });

  const open = (o: Partial<Parameters<ImageView['open']>[0]> = {}, iv: ImageView = new ImageView()) => {
    const closed = vi.fn();
    iv.open({ title: 'Hull plates', url: 'blob:plates', size: [200, 100], depth: 'indexed', rect: null, onClose: closed, ...o });
    const dialog = dom.body.querySelector('dialog')!;
    return {
      dialog,
      closed,
      viewport: dialog.querySelector('.iv-viewport')!,
      stage: dialog.querySelector('.iv-stage')!,
      img: dialog.querySelector('img')!,
      title: dialog.querySelector('h2')!,
      button: (text: string): FakeEl => dialog.querySelectorAll('button').find((b) => b.textContent === text)!,
    };
  };

  it('opens fitted, and the title line gives the name, size and depth', () => {
    const v = open();
    const t = TEXT.surface.imageView;
    expect(v.title.textContent).toBe(t.title('Hull plates', 200, 100, TEXT.surface.depthWords.indexed, false));
    // The fake window is 100 by 100, so 200 x 100 fits at 0.5.
    expect(v.viewport.dataset.zoom).toBe('0.5');
    expect(v.viewport.dataset.fitted).toBe('true');
    expect(v.stage.style.width).toBe('100px');
    expect(v.img.src).toBe('blob:plates');
    // A library texture has no depth to name.
    dom.body.children = [];
    const lib = open({ depth: null, title: 'Floor' });
    expect(lib.title.textContent).toBe(t.title('Floor', 200, 100, null, false));
  });

  it('the wheel zooms, a drag pans, 1 and Home go to one pixel and back to the fit', () => {
    const v = open();
    v.viewport.fire('wheel', { deltaY: -200, clientX: 50, clientY: 50 });
    expect(Number(v.viewport.dataset.zoom)).toBeGreaterThan(0.5);
    expect(v.viewport.dataset.fitted).toBe('false');
    const x0 = v.stage.style.left;
    v.viewport.fire('pointerdown', { button: 0, clientX: 10, clientY: 10, pointerId: 1 });
    v.viewport.fire('pointermove', { clientX: 25, clientY: 10 });
    v.viewport.fire('pointerup', {});
    expect(v.stage.style.left).not.toBe(x0);
    // Moving with the button up pans nothing.
    const x1 = v.stage.style.left;
    v.viewport.fire('pointermove', { clientX: 90, clientY: 10 });
    expect(v.stage.style.left).toBe(x1);
    v.dialog.fire('keydown', { key: '1' });
    expect(v.viewport.dataset.zoom).toBe('1');
    expect(v.img.style.imageRendering).toBe('pixelated');
    v.dialog.fire('keydown', { key: 'Home' });
    expect(v.viewport.dataset.zoom).toBe('0.5');
    expect(v.viewport.dataset.fitted).toBe('true');
    // Smoothed below one pixel per screen pixel, blocks from it up.
    expect(v.img.style.imageRendering).toBe('auto');
  });

  it('a piece of a sheet opens on its own, with a switch to the whole sheet', () => {
    const v = open({ size: [128, 64], rect: [64, 0, 32, 32], title: 'Deck sign' });
    const t = TEXT.surface.imageView;
    expect(v.title.textContent).toBe(t.title('Deck sign', 32, 32, TEXT.surface.depthWords.indexed, true));
    // The stage is the piece; the picture inside is the whole sheet moved to the piece's corner.
    expect(v.stage.style.width).toBe('100px');
    expect(v.img.style.left).toBe(`${-64 * Number(v.viewport.dataset.zoom)}px`);
    v.button(t.wholeSheet).click();
    expect(v.title.textContent).toBe(t.title('Deck sign', 128, 64, TEXT.surface.depthWords.indexed, false));
    expect(v.img.style.width).toBe('100%');
    v.button(t.thisPiece).click();
    expect(v.title.textContent).toBe(t.title('Deck sign', 32, 32, TEXT.surface.depthWords.indexed, true));
    // A picture with no piece has no switch.
    dom.body.children = [];
    expect(open().dialog.querySelectorAll('button').filter((b) => b.hidden)).toHaveLength(1);
  });

  it('Esc and Close take it down, and only then; the caller\'s URL is never freed by the view', () => {
    const v = open();
    expect(dom.body.querySelector('dialog')).not.toBeNull();
    v.dialog.fire('cancel');
    expect(dom.body.querySelector('dialog')).toBeNull();
    expect(v.closed).toHaveBeenCalledTimes(1);
    const w = open();
    w.button(TEXT.surface.imageView.close).click();
    expect(dom.body.querySelector('dialog')).toBeNull();
    expect(w.closed).toHaveBeenCalledTimes(1);
    expect(revoked).toEqual([]);
  });

  it('the dialog and its viewport are named, and a close the page makes takes the view down once', () => {
    const v = open({ title: 'Deck sign' });
    expect(v.dialog.getAttribute('aria-label')).toBe('Deck sign');
    expect(v.viewport.getAttribute('role')).toBe('group');
    expect(v.viewport.getAttribute('aria-label')).toBe('Deck sign');
    v.dialog.fire('close');
    expect(dom.body.querySelector('dialog')).toBeNull();
    expect(v.closed).toHaveBeenCalledTimes(1);
    // The close finish makes itself, and a second one, say nothing more.
    v.dialog.fire('close');
    expect(v.closed).toHaveBeenCalledTimes(1);
  });

  it('opening a second view takes the first down', () => {
    const iv = new ImageView();
    const a = open({ title: 'A' }, iv);
    const b = open({ title: 'B' }, iv);
    expect(a.closed).toHaveBeenCalledTimes(1);
    expect(b.closed).not.toHaveBeenCalled();
    expect(dom.body.querySelectorAll('dialog')).toHaveLength(1);
  });
});
