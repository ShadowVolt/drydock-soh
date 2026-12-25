// SPDX-License-Identifier: MIT
// The view's effect ticker (Surface A Task 6): paused, every effect shows its first frame and nothing redraws; playing,
// the view wakes once at the next step of the game's clock (6 a second), and only while the tab is shown and an effect
// face is in sight. The frames themselves are core's (effectImage on stepEffectClock).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { EffectTicker, viewEffects } from '../src/renderer/view/effect-clock';
import type { EffectSource } from '../src/renderer/view/ship-scene';
import type { LibraryTextureAnswer } from '../src/shared/library-texture';

const MANEUVER = 6, CAPACITOR = 30;

/** A ticker over fake timers: the time is Date.now(), the roll 4, shown and in sight unless told. */
function ticker(o: { visible?: () => boolean; inSight?: () => boolean } = {}) {
  const calls = { invalidate: 0 };
  const t = new EffectTicker({
    now: () => Date.now(),
    roll: () => 4,
    visible: o.visible ?? (() => true),
    anyEffectInSight: o.inSight ?? (() => true),
    invalidate: () => void calls.invalidate++,
  });
  return { t, calls };
}

describe('the effect ticker', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(1100);
  });
  afterEach(() => vi.useRealTimers());

  it('paused shows the first frame and never invalidates', () => {
    const { t, calls } = ticker();
    expect(t.playing).toBe(false);
    expect(t.state).toBe('live');
    // Well into a second: paused still shows each effect's first frame, as core's faceColours does by default.
    vi.setSystemTime(1500);
    expect(t.frame(MANEUVER)).toBe(api.effectImage(MANEUVER, 'live', api.EFFECT_CLOCK_START, 0));
    expect(t.frame(MANEUVER)).toBe('EffManeuver1.png');
    expect(t.frame(CAPACITOR)).toBe('EffCapacitor1.png');
    expect(t.frame(0)).toBeNull();
    t.afterDraw();
    vi.advanceTimersByTime(3000);
    expect(calls.invalidate).toBe(0);
  });

  it('playing wakes once at the next step boundary', () => {
    const { t, calls } = ticker();
    t.playing = true;
    calls.invalidate = 0; // turning Play on draws once
    // 1,100 ms is step 0 of its second; step 1 starts at 1,167 ms (fround(0.167) x 6 = 1.002).
    t.tick();
    expect(t.frame(MANEUVER)).toBe('EffManeuverLow1.png'); // second 1 is odd: Live shows the Low set
    t.afterDraw();
    t.afterDraw(); // a second draw in the same step schedules nothing more
    vi.advanceTimersByTime(66);
    expect(calls.invalidate).toBe(0);
    vi.advanceTimersByTime(1);
    expect(calls.invalidate).toBe(1);
    // The new step rolls a random frame for the maneuver drive (4: its fifth), and steps the capacitor in order.
    t.tick();
    expect(t.frame(MANEUVER)).toBe('EffManeuverLow5.png');
    expect(t.frame(CAPACITOR)).toBe('EffCapacitor2.png');
    // Nothing more until the next draw asks.
    vi.advanceTimersByTime(1000);
    expect(calls.invalidate).toBe(1);
  });

  it('no redraw while paused, hidden, or with no effect face in sight', () => {
    let shown = true, inSight = true;
    const { t, calls } = ticker({ visible: () => shown, inSight: () => inSight });
    // Paused.
    t.afterDraw();
    vi.advanceTimersByTime(1000);
    expect(calls.invalidate).toBe(0);
    // Playing but hidden.
    t.playing = true;
    calls.invalidate = 0;
    shown = false;
    t.afterDraw();
    vi.advanceTimersByTime(1000);
    expect(calls.invalidate).toBe(0);
    // Shown, but no effect face in sight.
    shown = true;
    inSight = false;
    t.afterDraw();
    vi.advanceTimersByTime(1000);
    expect(calls.invalidate).toBe(0);
    // A wake already scheduled when Play goes off never fires.
    inSight = true;
    t.afterDraw();
    t.playing = false;
    vi.advanceTimersByTime(1000);
    expect(calls.invalidate).toBe(1); // turning Play off draws the first frames once, and nothing after
  });

  it("Off, Low and High hold the view's state; Live alternates by the second as Drydock aligns it", () => {
    const { t } = ticker();
    t.playing = true;
    vi.setSystemTime(2100); // an even second: High
    t.tick();
    expect(t.frame(MANEUVER)).toBe('EffManeuver1.png');
    t.state = 'low';
    expect(t.frame(MANEUVER)).toBe('EffManeuverLow1.png');
    t.state = 'off';
    expect(t.frame(MANEUVER)).toBeNull();
    t.state = 'high';
    vi.setSystemTime(3100);
    t.tick();
    expect(t.frame(MANEUVER)).toBe('EffManeuver1.png');
  });

  // Final review I5: the game's designer holds an aerial platform's maneuver drive at Low
  // (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:5886-5887).
  it("an aerial platform's maneuver drive shows Low in Live, paused or playing", () => {
    let aerial = true;
    const t = new EffectTicker({ now: () => 2500, roll: () => 4, visible: () => true, anyEffectInSight: () => true, invalidate: () => undefined, aerialPlatform: () => aerial });
    expect(t.frame(MANEUVER)).toBe('EffManeuverLow1.png');
    t.playing = true;
    t.tick();
    expect(t.frame(MANEUVER)).toMatch(/^EffManeuverLow\d\.png$/);
    aerial = false;
    expect(t.frame(MANEUVER)).toMatch(/^EffManeuver\d\.png$/);
  });

  it('every effect in one draw reads one clock', () => {
    // The time moves on between two effects of one draw, across a step boundary (1,166 to 1,167 ms).
    let ms = 1166, rolls = 0;
    const t = new EffectTicker({ now: () => ms++, roll: () => (rolls++, 4), visible: () => true, anyEffectInSight: () => true, invalidate: () => undefined });
    t.playing = true;
    t.tick();
    const a = t.frame(MANEUVER), b = t.frame(8);
    // Both at step 0 (the clock read once): no roll, the random frame 1 for both.
    expect([a, b]).toEqual(['EffManeuverLow1.png', 'EffSensor1.png']);
    expect(rolls).toBe(0);
  });

  it("an effect's frames load together, and a frame still on its way keeps the last one shown", async () => {
    const asked: string[] = [];
    const hold = 'EffManeuver5.png';
    let src: EffectSource | null = null;
    const fx = viewEffects({
      scene: { setEffectSource: (s) => void (src = s), refreshEffects: () => false, effectMeshes: () => [] },
      viewport: { invalidate: () => undefined, placedCamera: () => new THREE.PerspectiveCamera(), isShown: true, onAfterRender: () => () => undefined },
      onDraw: () => () => undefined,
      fetch: (file): Promise<LibraryTextureAnswer> => {
        asked.push(file);
        // One frame never arrives.
        return file === hold ? new Promise(() => undefined) : Promise.resolve({ ok: true, id: 0, shownId: 0, w: 1, h: 1, px: new Uint8Array(4), level: 0, wrapV: 'repeat' });
      },
    });
    vi.setSystemTime(2100); // an even second: High
    fx.ticker.tick();
    expect(src!.texture(MANEUVER)).toBeNull(); // nothing has arrived yet
    // The first ask fetches the maneuver drive's six frames and its Low set's six.
    expect(new Set(asked)).toEqual(new Set([1, 2, 3, 4, 5, 6].flatMap((k) => [`EffManeuver${k}.png`, `EffManeuverLow${k}.png`])));
    await vi.runAllTimersAsync();
    const first = src!.texture(MANEUVER)!;
    expect(first.userData.file).toBe('EffManeuver1.png');
    // Playing: the next step rolls frame 5 (the roll is Math.random here, so the clock is set by hand), which never
    // arrives: the view keeps frame 1 rather than drawing no effect.
    fx.ticker.playing = true;
    vi.spyOn(Math, 'random').mockReturnValue(0.7);
    vi.setSystemTime(2200);
    fx.ticker.tick();
    expect(fx.ticker.frame(MANEUVER)).toBe(hold);
    expect(src!.texture(MANEUVER)).toBe(first);
    // Off still draws none.
    fx.ticker.state = 'off';
    expect(src!.texture(MANEUVER)).toBeNull();
    vi.restoreAllMocks();
    fx.dispose();
  });
});
