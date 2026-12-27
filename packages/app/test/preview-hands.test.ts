// SPDX-License-Identifier: MIT
// Preview's hands and eyes on a made walk, with no core: the picture between the ticks (renderer/preview/between.ts) goes on as evenly as the
// walk does at any screen's pace, with a worker and without, and the keys become the core's wish (wishes.ts).
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { PREVIEW_HELD, type PreviewFrame, type PreviewHands, type PreviewPrompt } from '@drydock-soh/core-rs';
import type { PreviewSays } from '../src/shared/preview-protocol';
import { Between } from '../src/renderer/preview/between';
import { Wishes } from '../src/renderer/preview/wishes';
import { PreviewRunner } from '../src/worker/preview-runner';

/** Where the made walk's eye is at a tick: 20 ft/s along x, turning 90 degrees a second. `lift`: from this time on it is 12 ft higher. */
type Walk = (ms: number) => { x: number; z: number; yaw: number };
const WALK: Walk = (ms) => ({ x: ms * 0.02, z: 0, yaw: ms * 0.09 });
const camera = (w: Walk, ms: number): Float64Array => {
  const { x, z, yaw } = w(ms);
  const m = new THREE.Matrix4().makeRotationZ((yaw * Math.PI) / 180).setPosition(x, 0, z);
  return Float64Array.from([...m.clone().transpose().elements, 3]); // row by row, then the near plane
};
const HERE = Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
const AT_REST = { ship: HERE, shipBefore: HERE, speed: new Float64Array(3), specks: 0, tunnel: 0, tunnelTurn: 0, trail: false };
const frameAt = (w: Walk, now: number, before = now - 10): PreviewFrame =>
  ({ now, camera: camera(w, now), cameraBefore: camera(w, before), ground: null, parent: 'ship', world: null, flying: AT_REST, prompts: [], said: [] }) as unknown as PreviewFrame;

interface Drawn {
  readonly t: number;
  readonly x: number;
  readonly yaw: number;
}
/** Draws `seconds` of it as PreviewMode.goRound does. `way`: ms a message takes there and back; null for a ship in the page. `stall`: the page is held up once, at 2 s, for so long. */
function draw(hz: number, seconds: number, way: (() => number) | null, stall = 0): Drawn[] {
  const between = new Between();
  let clock = 1000;
  let now = 0;
  const waiting: { at: number; hear: () => void }[] = [];
  let asked: number | null = null;
  const runner = new PreviewRunner({
    calls: { enter: () => ({ run: 1, frame: frameAt(WALK, 0, 0) }) as never, step: (_r, held) => frameAt(WALK, (now += 10 * held.length), Math.max(0, now - 10)), choose: () => frameAt(WALK, now), files: () => undefined, ground: () => ({}) as never, crew: () => ({ now: 0, rows: [], undid: [], kept: [] }), orders: () => { throw new Error('not asked'); }, order: () => { throw new Error('not asked'); }, units: () => undefined, target: () => { throw new Error('not asked'); }, changeTarget: () => { throw new Error('not asked'); }, guns: () => { throw new Error('not asked'); }, fight: () => { throw new Error('not asked'); }, estimate: () => { throw new Error('not asked'); }, leave: () => undefined },
    now: () => clock,
    post: (m: PreviewSays) => {
      if (m.type === 'entered') return between.take(m.entered.frame, 0, clock);
      if (m.type !== 'frame') throw new Error(JSON.stringify(m));
      const at = asked!;
      const hear = (): void => {
        asked = null;
        between.take(m.frame, m.over, at);
      };
      if (way) waiting.push({ at: clock + way() / 2, hear });
      else hear();
    },
  });
  runner.handle({ type: 'enter', bytes: new Uint8Array(), companion: '', choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, entry: { eye: [0, 0, 0], toward: [1, 0, 0], lookedAt: null, aboard: false } });
  const out: Drawn[] = [];
  const late = shaker(7);
  let shift = 0;
  for (let n = 1; n <= seconds * hz; n++) {
    if (n === 2 * hz) shift = stall;
    const t = 1000 + shift + (n * 1000) / hz;
    const read = t + late() * 1.5; // the page's clock as read inside the picture
    while (waiting.length && waiting[0]!.at <= read) waiting.shift()!.hear();
    if (asked === null) {
      asked = read;
      clock = read + (way ? way() / 2 : 0);
      runner.handle({ type: 'step', wish: { held: 1, turn: 0, look: 0, does: [] } });
    }
    const eye = between.at(t)!;
    const e = new THREE.Euler().setFromRotationMatrix(eye.at);
    out.push({ t, x: eye.at.elements[12]!, yaw: (e.z * 180) / Math.PI });
  }
  return out;
}
/** 0 to 1, the same each time. */
const shaker = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** The worst a picture's own step is off an even one, in ms of the walk, once the first second is over. */
const worst = (d: readonly Drawn[], from = 1000): number => Math.max(...d.slice(1).flatMap((p, i) => (p.t < 1000 + from ? [] : [Math.abs((p.x - d[i]!.x) / 0.02 - (p.t - d[i]!.t))])));

describe('the camera between ticks', () => {
  for (const hz of [60, 75, 144, 240]) {
    it(`goes on evenly at ${hz} pictures a second, in the page and from a worker`, () => {
      const shake = shaker(3);
      const inPage = worst(draw(hz, 6, null));
      const worker = worst(draw(hz, 6, () => 1 + shake() * 2));
      console.log(`${hz} Hz: worst step off by ${inPage.toFixed(2)} ms in the page, ${worker.toFixed(2)} ms from a worker`);
      expect(inPage).toBeLessThan(1);
      expect(worker).toBeLessThan(1);
    });
  }

  it('after the page was held up it never goes back, and is as close behind the ship as before within 2 s', () => {
    const d = draw(60, 8, () => 2, 400);
    for (let i = 1; i < d.length; i++) expect(d[i]!.x).toBeGreaterThanOrEqual(d[i - 1]!.x);
    expect(worst(d, 4400)).toBeLessThan(1);
  });

  it('a lift: no picture between the two stops, whether one tick was made or several', () => {
    const lift: Walk = (ms) => ({ x: 0, z: ms >= 100 ? 12 : 0, yaw: 0 });
    for (const now of [100, 120]) {
      const b = new Between();
      b.take(frameAt(lift, 90), 0, 90);
      b.take({ ...frameAt(lift, now), cameraBefore: camera(lift, now) }, 0, now);
      for (let t = 90; t < now + 40; t += 1) expect([0, 12]).toContain(b.at(t)!.at.elements[14]);
      expect(b.at(now + 40)!.at.elements[14]).toBe(12);
    }
  });

  it('a step short of the ship is drawn as steps of the walk, not as a jump', () => {
    const step: Walk = (ms) => ({ x: Math.min(ms, 100) * 0.02, z: 0, yaw: 0 }); // stops dead at 100 ms
    const b = new Between();
    b.take(frameAt(step, 90), 0, 90);
    b.take(frameAt(step, 120), 0, 120);
    const xs = [1, 4, 7].map((over) => b.at(111 + over)!.at.elements[12]!);
    expect(new Set(xs).size).toBe(3);
  });
});

describe('keys and mouse as wishes', () => {
  const none: readonly PreviewPrompt[] = [];

  it('a key down and up between two pictures is held once', () => {
    const w = new Wishes('modern');
    w.down('Space', 'preview.jump', none);
    w.up('Space');
    expect(w.take().held).toBe(PREVIEW_HELD.up | PREVIEW_HELD.jump);
    expect(w.take().held).toBe(0);
  });

  it('two keys of one action: it is held until both are up', () => {
    const w = new Wishes('modern');
    w.down('ShiftLeft', 'preview.run', none);
    w.down('ShiftRight', 'preview.run', none);
    w.up('ShiftLeft');
    w.take();
    expect(w.take().held).toBe(PREVIEW_HELD.run);
  });

  it("the mouse turns as the game's does, 40 units a pixel, up looks up, and what is under a unit waits", () => {
    const w = new Wishes('modern');
    w.look(3, -2);
    expect(w.take()).toMatchObject({ turn: 120, look: 80 });
    w.look(0.01, 0);
    expect(w.take().turn).toBe(0);
    w.look(0.01, 0);
    expect(w.take().turn).toBe(1);
  });

  it('O means the first door in reach, a digit the stop at its place, and neither anything with none', () => {
    const door = (part: number): PreviewPrompt => ({ kind: 'door', part, open: false, locked: false, jammed: false, lift: null, byUse: true });
    const lift: PreviewPrompt = { kind: 'lift', part: 9, stops: ['Bridge', 'Cargo'], at: 'Bridge' };
    const w = new Wishes('modern');
    w.down('KeyO', 'preview.door', [lift, door(4), door(5)]);
    w.down('Numpad2', 'preview.stop', [lift]);
    w.down('Digit3', 'preview.stop', [lift]);
    w.down('KeyO', 'preview.lock', none);
    expect(w.take().does).toEqual([{ kind: 'door', part: 4 }, { kind: 'lift', part: 9, stop: 'Cargo' }]);
  });
});

describe('a walk too slow for the ship', () => {
  /** Whether each of `n` steps said so, asked `every` ms apart; `stop`: one of them came so much later. */
  const slows = (every: number, n: number, stop = 0): boolean[] => {
    let clock = 0;
    const said: boolean[] = [];
    const runner = new PreviewRunner({
      calls: { enter: () => ({ run: 1 }) as never, step: () => frameAt(WALK, 0), choose: () => frameAt(WALK, 0), files: () => undefined, ground: () => ({}) as never, crew: () => ({ now: 0, rows: [], undid: [], kept: [] }), orders: () => { throw new Error('not asked'); }, order: () => { throw new Error('not asked'); }, units: () => undefined, target: () => { throw new Error('not asked'); }, changeTarget: () => { throw new Error('not asked'); }, guns: () => { throw new Error('not asked'); }, fight: () => { throw new Error('not asked'); }, estimate: () => { throw new Error('not asked'); }, leave: () => undefined },
      now: () => clock,
      post: (m) => void (m.type === 'frame' && said.push(m.slow)),
    });
    runner.handle({ type: 'enter', bytes: new Uint8Array(), companion: '', choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, entry: { eye: [0, 0, 0], toward: [1, 0, 0], lookedAt: null, aboard: false } });
    for (let i = 0; i < n; i++) {
      clock += every + (i === 40 ? stop : 0);
      runner.handle({ type: 'step', wish: { held: 0, turn: 0, look: 0, does: [] } });
    }
    return said;
  };

  it('is said below 20 pictures a second, after some seconds of it, and not for one long stop', () => {
    expect(slows(100, 60).indexOf(true)).toBe(29);
    expect(slows(45, 200)).not.toContain(true);
    expect(slows(16, 200, 5_000)).not.toContain(true);
  });
});

describe('steps that come faster than the ship ticks', () => {
  it('lose nothing of what was wished at a station: it goes with the next tick', () => {
    let clock = 0;
    const got: unknown[] = [];
    const runner = new PreviewRunner({
      calls: { enter: () => ({ run: 1 }) as never, step: (_r, held, _t, _l, _d, hands) => (held.length > 0 && got.push(hands), frameAt(WALK, 0)), choose: () => frameAt(WALK, 0), files: () => undefined, ground: () => ({}) as never, crew: () => ({ now: 0, rows: [], undid: [], kept: [] }), orders: () => { throw new Error('not asked'); }, order: () => { throw new Error('not asked'); }, units: () => undefined, target: () => { throw new Error('not asked'); }, changeTarget: () => { throw new Error('not asked'); }, guns: () => { throw new Error('not asked'); }, fight: () => { throw new Error('not asked'); }, estimate: () => { throw new Error('not asked'); }, leave: () => undefined },
      now: () => clock,
      post: () => undefined,
    });
    runner.handle({ type: 'enter', bytes: new Uint8Array(), companion: '', choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, entry: { eye: [0, 0, 0], toward: [1, 0, 0], lookedAt: null, aboard: false } });
    const step = (ms: number, hands: Partial<PreviewHands>): void => {
      clock += ms;
      runner.handle({ type: 'step', wish: { held: 0, turn: 0, look: 0, does: [], hands: { steer: 0, stick: [0, 0], clicks: [], keys: [], ...hands } } });
    };
    step(1000, {});
    got.length = 0;
    step(1, { steer: 1, stick: [2, 3], clicks: [[4, 5]], keys: ['scan'], becomes: 'helm', fire: true });
    expect(got).toEqual([]);
    step(100, { steer: 2 });
    expect(got).toEqual([{ steer: 3, stick: [2, 3], clicks: [[4, 5]], keys: ['scan'], becomes: 'helm', fire: true }]);
    step(1, { becomes: 'helm' });
    step(100, { becomes: 'command' });
    step(1, {});
    step(100, {});
    expect(got.slice(1).map((h) => (h as PreviewHands).becomes)).toEqual(['command', undefined]);
  });
});
