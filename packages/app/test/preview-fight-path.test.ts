// SPDX-License-Identifier: MIT
// What flies and what bursts in Preview's fight, as numbers. The right answers are by hand, from the game's particle systems (the cites are in fight-path.ts).
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { Body, burst, EFFECT, exhaust, shineLeft, type Puts } from '../src/renderer/preview/fight-path';
import { veilAt, within } from '../src/renderer/preview/fight-view';

const v = (x: number, y = 0, z = 0): THREE.Vector3 => new THREE.Vector3(x, y, z);

describe('one that flies', () => {
  const flown = (): Body => {
    const b = new Body(1, 4, 1, 0);
    for (let k = 0; k <= 30; k++) b.take(k * 33, v(1e9 + k * 33), v(1_000));
    return b;
  };
  it('goes on evenly between the core’s ticks and a little past the last', () => {
    const b = flown();
    for (const t of [10, 500, 990, 1_010]) expect(b.at(t)!.at.x - 1e9).toBeCloseTo(t, 4);
  });
  it('ends where it burst, at the time it got there', () => {
    const b = flown();
    expect(b.end(1_023, v(1e9 + 1_000))).toBeCloseTo(1_000, 6);
    expect(b.at(1_000)!.at.x - 1e9).toBeCloseTo(1_000, 4);
  });
  it('leaves a streak whose bits come in pulses: 35 pictures with, 25 without', () => {
    const bits = flown().streak(990); // the 59th picture, and the newest bit is the 35th's
    expect(bits.length).toBe(34);
    expect(bits[0]!.age).toBeCloseTo(0.99 - 35 / 60, 6);
    expect(bits.every((x, i) => i === 0 || x.age > bits[i - 1]!.age)).toBe(true);
  });
  it('as a shell has fire in pulses of a hundred, two a second', () => {
    const many = (t: number): number => {
      let n = 0;
      exhaust(new Body(1, 0, 1, 0), t, { sprite: () => (n += 1), spike: () => undefined });
      return n;
    };
    expect([20, 170, 400, 520, 600].map(many)).toEqual([10, 100, 100, 100, 60 + 40]);
  });
  it('works nothing out for a lot that is full', () => {
    const none: Puts = { full: () => true, sprite: () => expect.unreachable(), spike: () => undefined };
    exhaust(new Body(1, 0, 1, 0), 400, none);
    for (const e of [EFFECT.heat, EFFECT.crush, EFFECT.pierce, EFFECT.slash]) burst(e, 0.5, 3, 90, 18, none);
  });
});

describe('a burst', () => {
  const at = (effect: number, t: number): { many: number; far: number; spikes: number } => {
    const out = { many: 0, far: 0, spikes: 0 };
    const puts: Puts = {
      sprite: (_k, x, y, z) => ((out.many += 1), (out.far = Math.max(out.far, Math.hypot(x, y, z)))),
      spike: () => (out.spikes += 1),
    };
    burst(effect, t, 3, 90, 18, puts);
    return out;
  };
  it('of heat comes in three waves of 250 in all, and the first is the farthest', () => {
    expect([0.1, 0.2, 0.35, 0.5].map((t) => at(EFFECT.heat, t).many)).toEqual([0, 100, 200, 250]);
    expect(at(EFFECT.heat, 1.15).far).toBeCloseTo(90 * 0.67, 3);
  });
  it('of cold is held at two thirds of its reach', () => expect(at(EFFECT.cold, 0.8).far).toBeCloseTo(60, 3));
  it('of electricity has one spike fewer than it has bits', () => expect(at(EFFECT.electric, 0.25).spikes).toBe(3));
  it('is over after two and a half seconds, whatever it is', () => {
    for (const e of Object.values(EFFECT)) expect(at(e, 2.5)).toEqual({ many: 0, far: 0, spikes: 0 });
  });
});

describe('the light of a burst', () => {
  it('is whole for a twentieth of a second, half as far in the middle, and out at the end', () => expect([0, 0.05, 1.275, 2.5].map((t) => Number(shineLeft(t, 2.5).toFixed(6)))).toEqual([1, 1, 0.5, 0]));
});

describe('the own shield before a bright sky', () => {
  it("is a veil by day in the air, and the game's whole light on the ground, by night and in space", () => {
    expect([veilAt(1, 60), veilAt(1, Infinity), veilAt(1, -8), veilAt(0, Infinity)]).toEqual([1, 1, 0, 0]);
    expect(veilAt(0.5, Infinity)).toBe(0.5);
    expect(veilAt(1, 30)).toBeCloseTo(0.5, 9);
  });
});

describe('who counts as within a shield', () => {
  // davessel.cpp:19046-19051: (x / a)^2 + (y / b)^2 + (z / c)^2 <= 1.01.
  it('is by the ellipsoid and one part in a hundred more', () => {
    expect([v(0, 0, 0), v(30.1), v(0, 60.2), v(0, 0, 15.2), v(20, 40, 10)].map((p) => within(p, [30, 60, 15]))).toEqual([true, true, true, false, false]);
  });
});
