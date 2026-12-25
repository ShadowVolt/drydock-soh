// SPDX-License-Identifier: MIT
// Source while a slider moves (Surface C Task 18B, fix round 1): moves that arrive faster than a redraw ends still show
// pictures, a large sheet is drawn smaller meanwhile, and after the release or Esc the sheet is the layers' own again,
// texel for texel. Also the masks and gradients the worker lays out, and a shared sheet that can't be decoded.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { Image } from '../../../tools/test/image';
import { blocks, stackImage } from '../../../tools/test/designs';
import { sha256 as sha } from '../../../tools/test/soh-file';
import { alphaKindOf } from '../src/renderer/view/ship-scene';
import { SheetView, type SheetDeps } from '../src/renderer/surface/paint/sheet-view';
import { pageShown } from '../src/renderer/surface/paint/paint-screen';
import { installFakeDom } from './helpers/fake-dom';
import { entryOfDoc, layeredDoc, pictureBytes, stackOfDoc, type LayeredDoc } from './helpers/layers-harness';

const decode = async (png: Uint8Array) => {
  const i = Image.fromPng(png);
  return { w: i.width, h: i.height, px: i.data };
};
type Shown = { image: { data: Uint8Array; width: number; height: number } };

/** A view whose clock moves one a tile, so a slice draws `slice` tiles, and whose turns the test takes. */
function over(d: LayeredDoc, slice: number, o: Partial<SheetDeps> = {}) {
  const later: (() => void)[] = [];
  const pictures: { w: number; h: number; hash: string }[] = [];
  let t = 0;
  const view: SheetView = new SheetView({
    state: () => ({ design: d.host.design, companion: d.host.companion }),
    changed: () => {
      const tex = view?.texture(2) as unknown as Shown | null;
      if (tex) pictures.push({ w: tex.image.width, h: tex.image.height, hash: sha(tex.image.data) });
    },
    schedule: (run) => void later.push(run),
    now: () => (t += 1),
    sliceMs: slice,
    decode,
    ...o,
  });
  const turn = async (): Promise<void> => {
    later.shift()?.();
    await new Promise((r) => setImmediate(r));
  };
  const settle = async (): Promise<void> => {
    for (let n = 0; n < 5000 && (later.length || view.busy); n++) await turn();
  };
  const shown = (): Shown['image'] | null => (view.texture(2) as unknown as Shown | null)?.image ?? null;
  return { view, pictures, turn, settle, shown };
}
const whole = (d: LayeredDoc): Image => stackImage(d.host.design, d.host.companion);

/** Five layers, the top one a fill over the whole sheet. */
async function five(w: number, h: number): Promise<{ d: LayeredDoc; wash: string }> {
  const d = layeredDoc({ w, h });
  for (const k of [11, 12]) await d.host.edit('Image', [api.addLayer('tex-3', { kind: 'image', png: pictureBytes(w, h, k) })]);
  await d.host.edit('Wash', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [20, 40, 80, 200] } })]);
  return { d, wash: stackOfDoc(d.host).layers.at(-1)!.id };
}

describe('the picture follows the opacity slider', () => {
  it.each([[512, 512], [2048, 512], [300, 700], [1, 1]])('with moves that arrive faster than a redraw ends, at %i x %i', async (w, h) => {
    const { d, wash } = await five(w, h);
    const x = over(d, 6);
    x.view.setMode('source');
    x.view.texture(2);
    await x.settle();
    const before = x.shown()!.data.slice();
    x.pictures.length = 0;
    // A hand on the slider: a move before every slice, and a slice draws a few tiles of the many.
    for (let k = 0; k < 150; k++) {
      x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: 1 - k / 200 } });
      await x.turn();
    }
    const during = new Set(x.pictures.map((p) => p.hash));
    expect(during.size, 'pictures shown while the hand moves').toBeGreaterThan(4);
    // Let go: the step is made, then the preview is taken back, as the Layers list does.
    await d.host.edit('Opacity', [api.setLayer('tex-3', wash, { opacity: 0.255 })]);
    x.view.update();
    x.pictures.length = 0;
    x.view.preview(null);
    // Never the picture from before the drag again, and never nothing, while the whole sheet is drawn.
    expect(x.shown()).not.toBeNull();
    for (let n = 0; n < 5000 && x.view.busy; n++) {
      expect(sha(x.shown()!.data)).not.toBe(sha(before));
      await x.turn();
    }
    await x.settle();
    expect([x.shown()!.width, x.shown()!.height]).toEqual([w, h]);
    expect(sha(x.shown()!.data)).toBe(sha(whole(d).data));
    x.view.dispose();
  });

  it('a large sheet is drawn smaller while the hand moves, so a picture costs a few tiles, not all', async () => {
    const { d, wash } = await five(2048, 1024);
    const x = over(d, 40);
    x.view.setMode('source');
    x.view.texture(2);
    await x.settle();
    const full = x.view.tilesDrawn;
    expect(full).toBe(32 * 16);
    x.pictures.length = 0;
    x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: 0.4 } });
    await x.settle();
    expect(x.view.tilesDrawn - full).toBeLessThanOrEqual(64);
    expect(x.pictures.at(-1)!.w).toBeLessThan(2048);
    expect(x.pictures.at(-1)!.w / x.pictures.at(-1)!.h).toBe(2);
    // It is the picture the step will make, smaller: each texel near the average of those it stands for. The picture before
    // the drag is much further off.
    const small = x.shown()!, k = 2048 / small.width;
    const off = (want: Image): number => {
      let sum = 0, n = 0;
      for (let y = 1; y < small.height; y += 17) for (let sx = 1; sx < small.width; sx += 19) for (let c = 0; c < 3; c++) {
        let mean = 0;
        for (let j = 0; j < k; j++) for (let i = 0; i < k; i++) mean += want.data[((y * k + j) * 2048 + sx * k + i) * 4 + c]! / (k * k);
        sum += Math.abs(mean - small.data[(y * small.width + sx) * 4 + c]!);
        n++;
      }
      return sum / n;
    };
    const was = off(whole(d));
    await d.host.edit('Opacity', [api.setLayer('tex-3', wash, { opacity: 0.4 })]);
    const now = off(whole(d));
    expect(now).toBeLessThan(10);
    expect(was).toBeGreaterThan(now * 2);
    x.view.dispose();
  });

  it('a layer with a few tiles is previewed on the sheet itself, at its full size, drawing those tiles alone', async () => {
    const { d } = await five(2048, 1024);
    const paint = stackOfDoc(d.host).layers.find((l) => l.name === 'Paint')!;
    const mark = new Image(2048, 1024);
    for (let y = 70; y < 90; y++) for (let x = 70; x < 90; x++) mark.data.set([255, 0, 0, 255], (y * 2048 + x) * 4);
    await d.host.edit('Mark', [api.setLayerImage('tex-3', paint.id, mark.toPng())]);
    const x = over(d, 40);
    x.view.setMode('source');
    x.view.texture(2);
    await x.settle();
    const was = x.view.tilesDrawn;
    x.view.preview({ texture: 'tex-3', layer: paint.id, patch: { opacity: 0.5 } });
    await x.settle();
    expect(x.view.tilesDrawn - was).toBe(1);
    expect(x.shown()!.width).toBe(2048);
    x.view.dispose();
  });

  it.each([[512, 'on the sheet itself'], [1024, 'on a smaller copy']])('a picture the card takes holds one value of the slider, never two: %i px, %s', async (w) => {
    const h = 512;
    const { d, wash } = await five(w, h);
    // The card takes the sheet at a frame, not when it is drawn: the test copies it there, as the page's frame does, a frame for every three slices.
    const hooks: (() => void)[] = [];
    let due = false;
    const taken: string[] = [];
    let view!: SheetView;
    const later: (() => void)[] = [];
    let t = 0;
    view = new SheetView({
      state: () => ({ design: d.host.design, companion: d.host.companion }),
      changed: () => void (due = true),
      afterDraw: (run) => void hooks.push(run),
      schedule: (run) => void later.push(run),
      now: () => (t += 1),
      sliceMs: 12,
      decode,
    });
    const turn = async (): Promise<void> => {
      later.shift()?.();
      await new Promise((r) => setImmediate(r));
    };
    const frame = (): void => {
      const tex = view.texture(2) as unknown as Shown | null;
      if (due && tex) taken.push(sha(tex.image.data));
      due = false;
      for (const run of hooks.splice(0)) run();
    };
    view.setMode('source');
    view.texture(2);
    for (let n = 0; n < 5000 && (later.length || view.busy); n++) {
      await turn();
      if (n % 3 === 2) frame();
    }
    frame();
    taken.length = 0;
    // What each value of the slider makes, drawn on its own and left to settle.
    const values = Array.from({ length: 24 }, (_, k) => 1 - k / 60);
    const alone = new Set<string>();
    for (const v of [1, ...values]) {
      const x = over(d, 64);
      x.view.setMode('source');
      x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: v } });
      x.view.texture(2);
      await x.settle();
      alone.add(sha(x.shown()!.data));
      x.view.dispose();
    }
    for (const v of values) {
      view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: v } });
      for (let k = 0; k < 2; k++) {
        await turn();
        if (++t % 3 === 0) frame();
      }
    }
    for (let n = 0; n < 400 && (later.length || view.busy || hooks.length); n++) {
      await turn();
      frame();
    }
    expect(new Set(taken).size, 'pictures the card took').toBeGreaterThan(4);
    expect(taken.filter((x) => !alone.has(x)), 'pictures that mix two values').toEqual([]);
    view.dispose();
  });

  it.each(['the layer dragged', 'another layer'])('a picture the card takes is of the layers before or after, never both, when %s is removed while the hand moves', async (which) => {
    const values = Array.from({ length: 10 }, (_, k) => 1 - k / 20);
    // The step comes at another point of the drawing each time: some of them fall between a finished picture and its frame.
    for (const when of [4, 5, 6, 7, 8, 9]) {
      const { d, wash } = await five(512, 512);
      const gone = which === 'another layer' ? stackOfDoc(d.host).layers.at(-2)!.id : wash;
      const hooks: (() => void)[] = [];
      const later: (() => void)[] = [];
      const taken: string[] = [];
      let due = false;
      let t = 0, turns = 0;
      const view: SheetView = new SheetView({
        state: () => ({ design: d.host.design, companion: d.host.companion }),
        changed: () => void (due = true),
        afterDraw: (run) => void hooks.push(run),
        schedule: (run) => void later.push(run),
        now: () => (t += 1),
        sliceMs: 24,
        decode,
      });
      const turn = async (): Promise<void> => {
        later.shift()?.();
        await new Promise((r) => setImmediate(r));
        // A frame for every fourth slice: the card copies the sheet then.
        if (++turns % 4 !== 0) return;
        const tex = view.texture(2) as unknown as Shown | null;
        if (due && tex) taken.push(sha(tex.image.data));
        due = false;
        for (const run of hooks.splice(0)) run();
      };
      const settle = async (): Promise<void> => {
        for (let n = 0; n < 5000 && (later.length || view.busy || hooks.length || due); n++) await turn();
      };
      /** Each value of the slider on the layers as they are now, drawn on its own and left to settle. */
      const alone = async (): Promise<string[]> => {
        const out: string[] = [];
        for (const v of [null, ...values]) {
          const x = over(d, 64);
          x.view.setMode('source');
          if (v !== null) x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: v } });
          x.view.texture(2);
          await x.settle();
          out.push(sha(x.shown()!.data));
          x.view.dispose();
        }
        return out;
      };
      const good = new Set(await alone());
      view.setMode('source');
      view.texture(2);
      await settle();
      taken.length = 0;
      let k = 0;
      for (const v of values) {
        view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: v } });
        for (let i = 0; i < 3; i++) {
          if (k++ === when) {
            await d.host.edit('Remove', [api.removeLayer('tex-3', gone)]);
            view.update();
          }
          await turn();
        }
      }
      await settle();
      view.preview(null);
      await settle();
      for (const h of await alone()) good.add(h);
      expect(taken.filter((x) => !good.has(x)), `pictures of two states, the step at turn ${when}`).toEqual([]);
      expect(taken.at(-1)).toBe(sha(whole(d).data));
      view.dispose();
    }
  });

  it('Esc in the middle of a redraw brings the layers back as they are', async () => {
    for (const [w, h] of [[512, 512], [2048, 1024]] as const) {
      const { d, wash } = await five(w, h);
      const x = over(d, 6);
      x.view.setMode('source');
      x.view.texture(2);
      await x.settle();
      for (let k = 0; k < 7; k++) {
        x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: 0.9 - k / 10 } });
        await x.turn();
      }
      x.view.preview(null);
      await x.settle();
      expect([x.shown()!.width, x.shown()!.height]).toEqual([w, h]);
      expect(sha(x.shown()!.data)).toBe(sha(whole(d).data));
      x.view.dispose();
    }
  });

  it('gets through many layers when each slice has time for one of them', async () => {
    const d = layeredDoc({ w: 640, h: 640 });
    for (let k = 0; k < 6; k++) await d.host.edit('Image', [api.addLayer('tex-3', { kind: 'image', png: pictureBytes(640, 640, k) })]);
    const x = over(d, 2);
    const top = stackOfDoc(d.host).layers.at(-1)!.id;
    x.view.preview({ texture: 'tex-3', layer: top, patch: { opacity: 0.5 } });
    await x.settle();
    expect(x.shown()!.width).toBeLessThan(640);
    x.view.dispose();
  });

  it('shows on a piece of a shared sheet too, and leaves the rest of the sheet alone', async () => {
    const d = layeredDoc({ rect: [16, 8, 48, 32], sheet: blocks(2, 128, 64) });
    await d.host.edit('Wash', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [10, 200, 10, 255] } })]);
    const x = over(d, 2);
    x.view.setMode('game');
    const wash = stackOfDoc(d.host).layers.at(-1)!.id;
    for (let k = 0; k < 40; k++) {
      x.view.preview({ texture: 'tex-3', layer: wash, patch: { opacity: 1 - k / 80 } });
      x.view.texture(2);
      await x.turn();
    }
    expect(new Set(x.pictures.map((p) => p.hash)).size).toBeGreaterThan(4);
    const stored = Image.fromPng(d.host.design.palette[2]!.image as Uint8Array);
    const px = (a: Uint8Array | Uint8ClampedArray, i: number, j: number): number[] => Array.from(a.subarray((j * 128 + i) * 4, (j * 128 + i) * 4 + 4));
    expect(px(x.shown()!.data, 100, 50)).toEqual(px(stored.data, 100, 50));
    expect(px(x.shown()!.data, 20, 10)).not.toEqual(px(stored.data, 20, 10));
    x.view.dispose();
  });
});

/**
 * A view with the card beside it, as three.js keeps one: a frame copies a sheet whose version isn't the one it has, and tells
 * it so (onUpdate). Frames come only when the test draws one, and the tab can be hidden and shown.
 */
function carded(d: LayeredDoc, slice: number, o: Partial<SheetDeps> = {}) {
  const hooks: (() => void)[] = [];
  const later: (() => void)[] = [];
  const told = new Set<() => void>();
  const card = new Map<unknown, number>();
  const taken: string[] = [];
  let alpha: unknown = null;
  let on = true, t = 0;
  const view: SheetView = new SheetView({
    state: () => ({ design: d.host.design, companion: d.host.companion }),
    changed: () => undefined,
    afterDraw: (run) => void hooks.push(run),
    shown: () => on,
    onShown: (fn) => (told.add(fn), () => void told.delete(fn)),
    schedule: (run) => void later.push(run),
    now: () => (t += 1),
    sliceMs: slice,
    decode,
    ...o,
  });
  const turn = async (): Promise<void> => {
    later.shift()?.();
    await new Promise((r) => setImmediate(r));
  };
  const frame = (): void => {
    const tex = view.texture(2);
    if (tex && tex.version === 0) taken.push('nothing');
    else if (tex && card.get(tex) !== tex.version) {
      const { data } = (tex as unknown as Shown).image;
      taken.push(sha(data));
      alpha = alphaKindOf(data);
      card.set(tex, tex.version);
      tex.onUpdate?.(tex as never);
    }
    if (tex) expect(view.alpha(2), 'the alpha the view draws with is the picture the card has').toBe(alpha);
    for (const run of hooks.splice(0)) run();
  };
  return {
    view, taken, turn, frame, hooks,
    show: (v: boolean): void => {
      on = v;
      for (const fn of [...told]) fn();
    },
    /** Turns until nothing is left to run, with no frame. */
    quiet: async (): Promise<void> => {
      // A few empty turns at the end: a decoded image comes a moment after the last of them.
      for (let n = 0, idle = 0; n < 5000 && idle < 3; n++) {
        idle = later.length ? 0 : idle + 1;
        await turn();
      }
    },
    data: () => sha((view.texture(2) as unknown as Shown).image.data),
  };
}

describe('a view that isn\'t shown takes no frame', () => {
  it('the window minimized during a layer edit: the sheet is drawn whole without a frame, and the first frame after it shows has the newest picture', async () => {
    const dom = installFakeDom();
    try {
      const { d, wash } = await five(512, 512);
      // The tab is the one shown; only the window comes and goes, as the page hears it (visibilitychange).
      const told = new Set<() => void>();
      const x = carded(d, 24, pageShown({ isShown: true, onShown: (fn) => (told.add(fn), () => void told.delete(fn)) }));
      x.view.setMode('source');
      x.view.texture(2);
      await x.quiet();
      x.frame();
      // An edit is drawn and told to the view, and the next one waits for the frame that takes it.
      await d.host.edit('Fade', [api.setLayer('tex-3', wash, { opacity: 0.4 })]);
      x.view.update();
      await x.quiet();
      await d.host.edit('Blend', [api.setLayer('tex-3', wash, { blend: 'screen' })]);
      x.view.update();
      await x.quiet();
      expect(x.view.busy, 'the second edit waits for the frame').toBe(true);
      // The window is minimized meanwhile: no frame is coming, so the waiting edit is drawn without one.
      dom.minimize(true);
      await x.quiet();
      expect(x.view.busy, 'the waiting edit is drawn once the window is minimized').toBe(false);
      // A picture finished while minimized was told to the view; one more edit finds no frame coming, and goes on without it.
      await d.host.edit('Fade more', [api.setLayer('tex-3', wash, { opacity: 0.3 })]);
      x.view.update();
      await x.quiet();
      expect(x.view.busy, 'nothing waits for a frame').toBe(false);
      expect(x.hooks.length, 'frames waited for').toBeLessThanOrEqual(1);
      dom.minimize(false);
      await x.quiet();
      const newest = sha(whole(d).data);
      expect(x.data()).toBe(newest);
      x.frame();
      expect(x.taken.at(-1)).toBe(newest);
      x.view.dispose();
    } finally {
      dom.restore();
    }
  });

  /** Steps of layers over the whole sheet: the picture after each, all different. */
  const steps = (wash: string, under: string): api.Edit[] => [
    api.setLayer('tex-3', wash, { opacity: 0.5 }), api.setLayer('tex-3', under, { visible: false }), api.setLayer('tex-3', wash, { blend: 'screen' }),
  ];
  const names = (d: LayeredDoc): [string, string] => [stackOfDoc(d.host).layers.at(-1)!.id, stackOfDoc(d.host).layers.at(-2)!.id];

  it('steps made while it is hidden are drawn then, so the first frame after it shows has the newest picture; from then on a picture waits for its frame again', async () => {
    const { d, wash } = await five(512, 512);
    const x = carded(d, 24);
    x.view.setMode('source');
    x.view.texture(2);
    await x.quiet();
    x.frame();
    expect(x.taken).toEqual([sha(whole(d).data)]);
    x.show(false);
    for (const e of steps(wash, names(d)[1])) {
      await d.host.edit('Step', [e]);
      x.view.update();
      await x.quiet();
    }
    expect(x.view.busy).toBe(false);
    expect(x.hooks.length, 'frames waited for').toBeLessThanOrEqual(1);
    x.show(true);
    const newest = sha(whole(d).data);
    // A step that comes after it shows and before the frame waits: the picture is the card's to take.
    await d.host.edit('Late', [api.setLayer('tex-3', wash, { opacity: 0.9 })]);
    x.view.update();
    await x.quiet();
    expect(x.data()).toBe(newest);
    x.frame();
    expect(x.taken.slice(1)).toEqual([newest]);
    await x.quiet();
    x.frame();
    expect(x.taken.at(-1)).toBe(sha(whole(d).data));
    x.view.dispose();
  });

  it('a picture waiting for its frame when the view is hidden lets go at once', async () => {
    const { d, wash } = await five(512, 512);
    const x = carded(d, 24);
    x.view.setMode('source');
    x.view.texture(2);
    await x.quiet();
    await d.host.edit('Step', [api.setLayer('tex-3', wash, { opacity: 0.5 })]);
    x.view.update();
    await x.quiet();
    expect(x.view.busy, 'held while it shows').toBe(true);
    x.show(false);
    await x.quiet();
    expect(x.view.busy).toBe(false);
    x.show(true);
    x.frame();
    expect(x.taken).toEqual([sha(whole(d).data)]);
    x.view.dispose();
  });

  it('no picture the card takes mixes two states, wherever the tab is hidden and shown among the steps, with a frame asked for before it was hidden drawn after', async () => {
    let mid = 0;
    for (const slice of [12, 24]) for (const hide of [1, 2, 3, 5, 7]) for (const hidden of [1, 2, 4, 6, 9]) for (const late of [0, 1, 3]) {
      const { d, wash } = await five(256, 256);
      const x = carded(d, slice);
      const good = new Set([sha(whole(d).data)]);
      x.view.setMode('source');
      x.view.texture(2);
      await x.quiet();
      // Half the cases begin with a picture the card has, half with one it never took.
      if (hide % 2) x.frame();
      const todo = steps(wash, names(d)[1]);
      for (let n = 0; n < 24; n++) {
        if (n % 3 === 0 && todo.length) {
          await d.host.edit('Step', [todo.shift()!]);
          good.add(sha(whole(d).data));
          x.view.update();
        }
        if (n === hide) x.show(false);
        if (n === hide + hidden) {
          x.show(true);
          if (x.view.busy) mid++;
          x.frame();
        }
        if (late && n === hide + late && late < hidden) x.frame();
        await x.turn();
        if ((n < hide || n > hide + hidden) && n % 4 === 3) x.frame();
      }
      for (let n = 0; n < 3; n++) {
        await x.quiet();
        x.frame();
      }
      const at = `slice ${slice}, hidden at ${hide} for ${hidden}, a late frame at ${late}`;
      expect(x.taken.filter((h) => !good.has(h)), at).toEqual([]);
      expect(x.taken.at(-1), at).toBe(sha(whole(d).data));
      x.view.dispose();
    }
    expect(mid, 'cases shown in the middle of a redraw').toBeGreaterThan(10);
  });
});

describe('a shared sheet\'s stored image', () => {
  it('is laid under the pieces only once a frame has taken the picture before it', async () => {
    const d = layeredDoc({ rect: [16, 8, 48, 32], sheet: blocks(2, 128, 64) });
    let design = d.host.design;
    const x = carded(d, 1000, { state: () => ({ design, companion: d.host.companion }) });
    x.view.setMode('source');
    x.view.texture(2);
    await x.quiet();
    const first = x.data();
    // Another picture on the rest of the sheet, decoded before the frame.
    const other = blocks(9, 128, 64);
    design = api.applyEdit(design, api.setPaletteSlot(2, { texLibId: design.palette[2]!.texLibId, image: other.toPng(), imageName: 'Other' } as never)).design;
    const data = (x.view.texture(2) as unknown as Shown).image.data;
    x.view.update();
    await x.quiet();
    expect(sha(data), 'the picture no frame has taken').toBe(first);
    for (const run of x.hooks.splice(0)) run();
    await x.quiet();
    const px = (a: ArrayLike<number>): number[] => Array.from({ length: 4 }, (_, c) => a[(50 * 128 + 100) * 4 + c]!);
    expect(px((x.view.texture(2) as unknown as Shown).image.data)).toEqual(px(other.data));
    expect(x.view.busy).toBe(false);
    x.view.dispose();
  });
});

describe('a shared sheet that can\'t be decoded', () => {
  it('keeps its stored image in the view, and shows no other piece clear', async () => {
    const d = layeredDoc({ rect: [16, 8, 48, 32], sheet: blocks(2, 128, 64) });
    for (const bad of [async () => null, async () => { throw new Error('no'); }]) {
      const x = over(d, 40, { decode: bad as never });
      x.view.setMode('source');
      x.view.texture(2);
      await x.settle();
      expect(x.shown()).toBeNull();
      expect(x.pictures).toEqual([]);
      expect(x.view.busy).toBe(false);
      x.view.dispose();
    }
  });
});

describe('masks and gradients laid out by the worker', () => {
  const gradient = { kind: 'linear' as const, from: [0, 0, 0] as const, to: [3, 0, 0] as const, colors: [{ rgba: [255, 0, 0, 255] as const }, { rgba: [0, 0, 255, 120] as const }] as const };
  /** The worker's side: answers when the test lets it, with how often it was asked and what it sent. */
  const worker = (d: LayeredDoc) => {
    const log = { asked: 0, sent: 0 };
    const held: (() => void)[] = [];
    const laid: SheetDeps['laid'] = (texture, have) =>
      new Promise((done) => {
        log.asked++;
        held.push(() => {
          const a = api.laidLayers(d.host.design, d.host.companion, texture, have);
          if (a?.layers) log.sent++;
          done(a);
        });
      });
    return { log, held, laid };
  };

  it('the page waits for them without working them out, and draws what the layers show', async () => {
    const d = layeredDoc({ w: 300, h: 200 });
    await d.host.edit('Gradient', [api.addLayer('tex-3', { kind: 'fill', fill: gradient as never })]);
    const w = worker(d);
    const x = over(d, 40, { laid: w.laid });
    x.view.setMode('source');
    x.view.texture(2);
    for (let i = 0; i < 5; i++) await x.turn();
    expect(x.shown()).toBeNull();
    expect(x.view.tilesDrawn).toBe(0);
    w.held.shift()!();
    await x.settle();
    expect(sha(x.shown()!.data)).toBe(sha(whole(d).data));
    const drawn = x.view.tilesDrawn;
    // A step that moves no face: asked by its key, sent nothing, and only what the step changed is drawn.
    await d.host.edit('Name', [api.setDesignProperties({ name: 'Other' })]);
    x.view.update();
    await x.turn();
    expect(w.held).toHaveLength(1);
    w.held.shift()!();
    await x.settle();
    expect(w.log).toEqual({ asked: 2, sent: 1 });
    expect(x.view.tilesDrawn).toBe(drawn);
    // A UV moved: other texels, drawn again.
    const part = d.host.design.parts.at(-1)!.id;
    await d.host.edit('UV', [api.setUVs({ part, face: 0 }, [[0, 0], [0.3, 0], [0.3, 1], [0, 0], [0.3, 1], [0, 1]])]);
    x.view.update();
    await x.turn();
    w.held.shift()!();
    await x.settle();
    expect(w.log.sent).toBe(2);
    expect(sha(x.shown()!.data)).toBe(sha(whole(d).data));
    x.view.dispose();
  });

  it('the gradient\'s own opacity follows the hand without asking again, on a large sheet too', async () => {
    const d = layeredDoc({ w: 1024, h: 1024 });
    for (const k of [11, 12]) await d.host.edit('Image', [api.addLayer('tex-3', { kind: 'image', png: pictureBytes(1024, 1024, k) })]);
    await d.host.edit('Gradient', [api.addLayer('tex-3', { kind: 'fill', fill: gradient as never })]);
    const w = worker(d);
    const x = over(d, 40, { laid: w.laid });
    x.view.setMode('source');
    x.view.texture(2);
    await x.turn();
    w.held.shift()!();
    await x.settle();
    x.pictures.length = 0;
    const id = stackOfDoc(d.host).layers.at(-1)!.id;
    for (let k = 0; k < 60; k++) {
      x.view.preview({ texture: 'tex-3', layer: id, patch: { opacity: 1 - k / 70 } });
      await x.turn();
    }
    expect(new Set(x.pictures.map((p) => p.hash)).size).toBeGreaterThan(4);
    expect(w.log.asked).toBe(1);
    x.view.dispose();
  });

  it('an answer that comes after the design moved on is not drawn', async () => {
    const d = layeredDoc({ w: 128, h: 128 });
    await d.host.edit('Gradient', [api.addLayer('tex-3', { kind: 'fill', fill: gradient as never })]);
    const w = worker(d);
    const x = over(d, 40, { laid: w.laid });
    x.view.setMode('source');
    x.view.texture(2);
    await x.turn();
    const late = w.held.shift()!;
    const id = stackOfDoc(d.host).layers.at(-1)!.id;
    await d.host.edit('Fill', [api.setLayer('tex-3', id, { fill: { ...gradient, to: [1, 0, 0] } as never })]);
    x.view.update();
    late();
    await x.turn();
    expect(x.shown()).toBeNull();
    w.held.shift()!();
    await x.settle();
    expect(sha(x.shown()!.data)).toBe(sha(whole(d).data));
    x.view.dispose();
  });
});
