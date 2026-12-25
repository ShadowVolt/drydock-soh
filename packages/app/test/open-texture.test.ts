// SPDX-License-Identifier: MIT
// The open texture: its questions to the worker, what is lit and kept lit, and what a pick does (surface/open-texture.ts).
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { addMesh, blank, blocks, boxes, onSlot, withPalette } from '../../../tools/test/designs';
import { ChosenTexture } from '../src/renderer/surface/chosen-texture';
import { OpenTexture, type OpenChange } from '../src/renderer/surface/open-texture';
import type { TrimUseAnswer } from '../src/shared/doc-protocol';
import { sampleUse } from './helpers/trim-use';

interface Host {
  design: api.Design;
  companion: api.Companion;
  mark: string;
  trimUse(texture: string): Promise<TrimUseAnswer>;
}
/** A window whose worker answers when the test says so. */
function world(design: api.Design = {} as api.Design) {
  const asks: { host: Host; texture: string; answer(a: TrimUseAnswer): Promise<void> }[] = [];
  const makeHost = (d: api.Design): Host => {
    const h: Host = {
      design: d, companion: api.EMPTY_COMPANION, mark: 'm1',
      trimUse: (texture) =>
        new Promise((done) => {
          asks.push({ host: h, texture, answer: async (a) => (done(a), new Promise((r) => void setTimeout(r))) });
        }),
    };
    return h;
  };
  let host = makeHost(design);
  const said: string[] = [];
  const told: OpenChange[] = [];
  /** Whether Detailing shows or the pane is open. */
  const on = { shown: true };
  const texture = new ChosenTexture(() => host as never);
  const open = new OpenTexture({ host: () => host as never, texture, failed: (why) => void said.push(why), shown: () => on.shown });
  open.onChange((what) => void told.push(what));
  return {
    asks, said, told, texture, open, on,
    step: () => ((host.mark = `m${Number(host.mark.slice(1)) + 1}`), open.stepped()),
    /** Another design comes to the window, as surface-tools.ts tells it. */
    another: () => ((host = makeHost(design)), texture.opened(), open.stepped()),
    /** `texture` opened, and answered. */
    async shown(use = sampleUse(), id = 'tex-1') {
      texture.set(id);
      await asks.at(-1)!.answer({ ok: true, use });
      told.length = 0;
    },
  };
}

describe('the questions to the worker', () => {
  it('an answer for an older design is dropped, and one question follows', async () => {
    const w = world();
    w.texture.set('tex-1');
    w.step();
    w.step();
    expect(w.asks).toHaveLength(1);
    await w.asks[0]!.answer({ ok: true, use: sampleUse() });
    expect(w.open.use).toBeNull();
    expect(w.asks).toHaveLength(2);
    const use = sampleUse();
    await w.asks[1]!.answer({ ok: true, use });
    expect(w.open.use).toBe(use);
    expect(w.asks).toHaveLength(2);
    expect(w.told).toEqual(['texture', 'use']);
  });

  it('a stale answer waits for the step it lost to', async () => {
    const w = world();
    w.texture.set('tex-1');
    await w.asks[0]!.answer({ ok: false, stale: true });
    expect(w.asks).toHaveLength(1);
    w.step();
    expect(w.asks).toHaveLength(2);
  });

  it('the figures of the step before stay until the new ones come', async () => {
    const w = world();
    const was = sampleUse();
    await w.shown(was);
    w.step();
    expect(w.open.use).toBe(was);
    const use = sampleUse();
    await w.asks.at(-1)!.answer({ ok: true, use });
    expect(w.open.use).toBe(use);
  });

  it('another texture opened meanwhile gets its own answer, and going back asks nothing', async () => {
    const w = world();
    w.texture.set('tex-1');
    w.texture.set('tex-2');
    const [one, two] = [sampleUse(), sampleUse()];
    await w.asks[0]!.answer({ ok: true, use: one });
    expect(w.open.use).toBeNull();
    expect(w.asks.map((a) => a.texture)).toEqual(['tex-1', 'tex-2']);
    await w.asks[1]!.answer({ ok: true, use: two });
    expect(w.open.use).toBe(two);
    w.texture.set('tex-1');
    expect(w.open.use).toBe(one);
    expect(w.asks).toHaveLength(2);
  });

  it("a refusal is said once, and the older figures go", async () => {
    const w = world();
    await w.shown();
    w.step();
    await w.asks.at(-1)!.answer({ ok: false, refused: 'there is no texture tex-1.' });
    expect([w.said, w.open.use, w.asks.length]).toEqual([['there is no texture tex-1.'], null, 2]);
    w.open.stepped();
    expect(w.asks).toHaveLength(2);
  });

  it('while nothing shows the answers none is asked for, and once when something does', async () => {
    const w = world();
    w.on.shown = false;
    w.texture.set('tex-1');
    w.step();
    w.step();
    expect(w.asks).toHaveLength(0);
    w.on.shown = true;
    w.open.stepped();
    w.open.stepped();
    expect(w.asks).toHaveLength(1);
    const use = sampleUse();
    await w.asks[0]!.answer({ ok: true, use });
    expect(w.open.use).toBe(use);
    // Gone again: the figures there are stay, and steps ask nothing.
    w.on.shown = false;
    w.step();
    expect([w.asks.length, w.open.use]).toEqual([1, use]);
    // One that comes back on the way asks once more after the answer it waits for, when that is of an older design.
    w.on.shown = true;
    w.open.stepped();
    w.on.shown = false;
    w.step();
    await w.asks[1]!.answer({ ok: true, use: sampleUse() });
    expect([w.asks.length, w.open.use]).toEqual([2, use]);
    w.on.shown = true;
    w.open.stepped();
    expect(w.asks).toHaveLength(3);
  });

  it('another design shows nothing of the last one', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-1' });
    w.open.point({ place: 'band-2' });
    w.step();
    const late = w.asks.at(-1)!;
    w.another();
    expect([w.open.use, w.open.hot, w.open.held, w.open.lit()]).toEqual([null, null, null, null]);
    await late.answer({ ok: true, use: sampleUse() });
    expect([w.open.use, w.open.hot, w.open.held]).toEqual([null, null, null]);
  });
});

describe('what is lit', () => {
  it('what is kept lit goes by its id', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-2' });
    w.told.length = 0;
    w.step();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse({ from: 'notes' }) });
    expect([w.open.held, w.told]).toEqual([{ place: 'band-2' }, ['use']]);
    w.step();
    const { places } = sampleUse();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse({ from: 'notes', places: places.filter((p) => p.id !== 'band-2') }) });
    expect([w.open.held, w.open.lit(), w.told]).toEqual([null, null, ['use', 'use', 'lit']]);
  });

  it('one laying of a piece stays that one, whatever number its island has by then', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'box-4', islands: [6] });
    w.step();
    const next = sampleUse();
    next.faceRows[6 * 4 + 1] = 8;
    next.faceRows[7 * 4 + 1] = 9;
    await w.asks.at(-1)!.answer({ ok: true, use: next });
    expect(w.open.held).toEqual({ place: 'box-4', islands: [9] });
    expect([...w.open.lit()!]).toEqual([0, 0, 0, 0, 0, 0, 0, 1]);
  });

  it('the same again lets go, and the arrows go round', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-2' });
    w.open.hold({ place: 'band-2' });
    expect(w.open.held).toBeNull();
    w.open.step(1);
    expect(w.open.held).toEqual({ place: 'band-1' });
    w.open.step(-1);
    expect(w.open.held).toEqual({ place: 'box-4' });
    w.open.step(1);
    expect(w.open.held).toEqual({ place: 'band-1' });
    w.open.step(1);
    expect(w.open.held).toEqual({ place: 'band-2' });
  });

  it('pointing goes before holding, and gives it back', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-1' });
    expect([...w.open.lit()!]).toEqual([1, 1, 1, 0, 0, 0, 0, 0]);
    expect(w.open.lit()).toBe(w.open.lit());
    w.open.point({ place: 'band-2' });
    expect([...w.open.lit()!]).toEqual([0, 0, 0, 1, 1, 1, 0, 0]);
    w.open.point({ place: 'band-2' });
    expect(w.told).toEqual(['lit', 'lit']);
    w.open.point(null);
    expect([...w.open.lit()!]).toEqual([1, 1, 1, 0, 0, 0, 0, 0]);
  });

  it('a strip no face shows lights nothing', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-3' });
    expect([w.open.held, w.open.lit(), w.open.selection('lit')]).toEqual([{ place: 'band-3' }, null, []]);
  });

  it('one room of the held strip, the same again all of it, and another strip starts whole', async () => {
    const w = world();
    await w.shown();
    w.open.lightRoom(1);
    expect(w.open.room).toBeNull();
    w.open.hold({ place: 'band-1' });
    w.open.lightRoom(1);
    expect([w.open.room, w.open.selection('lit')]).toEqual([1, [{ part: 2, faces: [0] }]]);
    w.open.lightRoom(1);
    expect([w.open.room, [...w.open.lit()!]]).toEqual([null, [1, 1, 1, 0, 0, 0, 0, 0]]);
    w.open.lightRoom(1);
    w.open.hold({ place: 'band-2' });
    expect(w.open.room).toBeNull();
  });

  it('the doors of the held strip, which are in no room, and a room by its name, stay lit after a step', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-2' });
    w.open.lightRoom(-1);
    expect([...w.open.lit()!]).toEqual([0, 0, 0, 0, 1, 1, 0, 0]);
    w.step();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse() });
    expect([w.open.room, [...w.open.lit()!]]).toEqual([-1, [0, 0, 0, 0, 1, 1, 0, 0]]);
    w.open.hold({ place: 'band-1' });
    w.open.lightRoom(1);
    w.step();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse({ rooms: ['Aft', 'Bridge', 'Galley'] }) });
    expect(w.open.room).toBe(2);
    w.step();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse({ rooms: ['Aft', 'Bridge'] }) });
    expect([w.open.held, w.open.room]).toEqual([{ place: 'band-1' }, null]);
  });

  it('another texture opened lights nothing', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-1' });
    w.texture.set('tex-2');
    expect([w.open.held, w.open.lit(), w.told]).toEqual([null, null, ['lit', 'texture']]);
  });
});

describe('a guess that was put away', () => {
  it('stays away for this design', async () => {
    const w = world();
    await w.shown();
    w.open.hold({ place: 'band-1' });
    w.told.length = 0;
    w.open.putAway();
    expect([w.open.sheet, w.open.held, w.told]).toEqual([null, null, ['use', 'lit']]);
    expect(w.open.use).not.toBeNull();
    expect([w.open.isPutAway('tex-1'), w.open.isPutAway('tex-2')]).toEqual([true, false]);
    w.open.step(1);
    expect(w.open.held).toBeNull();
    w.step();
    await w.asks.at(-1)!.answer({ ok: true, use: sampleUse() });
    expect(w.open.sheet).toBeNull();
    // Strips in the notes are the user's own word that it is one.
    w.step();
    const noted = sampleUse({ from: 'notes' });
    await w.asks.at(-1)!.answer({ ok: true, use: noted });
    expect(w.open.sheet).toBe(noted);
    w.another();
    expect(w.open.isPutAway('tex-1')).toBe(false);
  });
});

describe('a pick', () => {
  /** A box with one face on slot 2 and two on slot 4, a picture on each, and the texture each is in the list. */
  function picks() {
    const d = withPalette(onSlot(onSlot(boxes(1), 1, 2, [0]), 1, 4, [1, 2]), { 2: blocks(3, 64, 64).toPng({ depth: 8 }), 4: blocks(5, 64, 64).toPng({ depth: 8 }) });
    const on = (slot: number): string => api.surfaceOf(d, api.EMPTY_COMPANION).textures.find((t) => t.place?.slot === slot)!.id;
    return { ...world(d), one: on(2), two: on(4) };
  }

  it('opens a texture only when none is open', () => {
    const w = picks();
    w.open.picked([]);
    expect(w.open.id).toBeNull();
    w.open.picked([{ part: 1, faces: [0, 1, 2] }]);
    expect(w.open.id).toBe(w.two);
    w.open.picked([{ part: 1, faces: [0] }]);
    expect(w.open.id).toBe(w.two);
  });

  it("of what doesn't show it brings the ship back", () => {
    const w = picks();
    w.texture.set(w.one);
    w.told.length = 0;
    w.open.picked([{ part: 1, faces: [0, 1] }]);
    expect(w.open.only).toBe(true);
    // Where the ship shows whole anyway it stays as the user left it.
    w.open.picked([{ part: 1, faces: [1] }], false);
    expect([w.open.only, w.told]).toEqual([true, []]);
    w.open.picked([{ part: 1, faces: [1] }]);
    expect([w.open.only, w.told]).toEqual([false, ['only']]);
    w.texture.set(w.two);
    expect(w.open.only).toBe(false);
  });

  it('of a part whose only faces with it lie on others leaves it alone on the ship', () => {
    // A wall of 8 x 8 ft on slot 2 with a display of 2 x 2 ft on slot 4, 0.05 ft in front of it: an overlay by the core's rule.
    const top = (faces: readonly api.Face[]): api.Face => faces.find((f) => f.tris[0]![0]!.normal[2] === 1)!;
    const wall = [top(api.box([0, 0, -1], [8, 8, 0]) as api.Face[]), top(api.box([3, 3, -1], [5, 5, 0.05]) as api.Face[])];
    const { d, id } = addMesh(blank(), wall);
    const painted = withPalette(onSlot(onSlot(d, id, 2, [0]), id, 4, [1]), { 2: blocks(3, 64, 64).toPng({ depth: 8 }), 4: blocks(5, 64, 64).toPng({ depth: 8 }) });
    const on = (slot: number): string => api.surfaceOf(painted, api.EMPTY_COMPANION).textures.find((t) => t.place?.slot === slot)!.id;
    const part = [{ part: id, faces: 'all' as const, state: 'all' as const }];
    expect(api.faceTextures(painted, api.EMPTY_COMPANION, part).map((t) => t.id)).toEqual([on(2)]);
    const w = world(painted);
    w.texture.set(on(4));
    w.open.picked(part);
    expect(w.open.only).toBe(true);
    // With none open, the wall itself is still most of the pick.
    w.texture.set(null);
    w.open.picked(part);
    expect(w.open.id).toBe(on(2));
  });

  it('of all its faces is of the design as it is, also before the first answer', () => {
    const w = picks();
    w.texture.set(w.two);
    expect(w.open.selection('all')).toMatchObject([{ part: 1, faces: [1, 2] }]);
    expect(w.open.selection('lit')).toEqual([]);
  });
});
