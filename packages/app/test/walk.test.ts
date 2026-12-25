// SPDX-License-Identifier: MIT
// Walk and fly navigation (renderer/view/walk.ts): WalkSession's moves and turns, and the keys it holds.
import { describe, expect, it } from 'vitest';
import { eyeOf, type Orbit } from '../src/renderer/view/camera-math';
import { heldOf, WalkSession } from '../src/renderer/view/walk';
import { effectiveKeymap, KEYMAP } from '../src/shared/keys';

const start: Orbit = { target: [0, 0, 0], distance: 50, yaw: 0.4, pitch: 0.3, ortho: true };
const look = (o: Orbit): number[] => {
  const e = eyeOf(o);
  const l = Math.hypot(...o.target.map((t, i) => t - e[i]!));
  return o.target.map((t, i) => (t - e[i]!) / l);
};
const moved = (a: Orbit, b: Orbit): number[] => eyeOf(b).map((x, i) => x - eyeOf(a)[i]!);
const close = (a: readonly number[], b: readonly number[], eps = 1e-9): void => a.forEach((x, i) => expect(Math.abs(x - b[i]!)).toBeLessThan(eps));

describe('walk and fly', () => {
  it('W for 1 s moves 10 ft along the look direction; Shift makes it 30; E and Q move along z', () => {
    const w = new WalkSession(start, {});
    const p0 = w.pose;
    // The walk looks from where the view's eye was, in perspective, the target 3 ft ahead.
    close(eyeOf(p0), eyeOf(start));
    close(look(p0), look(start));
    expect(p0.ortho).toBe(false);
    expect(p0.distance).toBeCloseTo(3, 9);
    w.tick(1, new Set(['forward']));
    const d = moved(p0, w.pose);
    close(d, look(p0).map((x) => x * 10));
    const p1 = w.pose;
    w.tick(1, new Set(['forward', 'fast']));
    close(moved(p1, w.pose), look(p0).map((x) => x * 30));
    const p2 = w.pose;
    w.tick(0.5, new Set(['up']));
    close(moved(p2, w.pose), [0, 0, 5]);
    const p3 = w.pose;
    w.tick(0.5, new Set(['down']));
    close(moved(p3, w.pose), [0, 0, -5]);
    // Right is level and square to the look; left and back undo it; nothing held moves nothing.
    const p4 = w.pose;
    w.tick(1, new Set(['right']));
    const r = moved(p4, w.pose);
    expect(Math.hypot(...r)).toBeCloseTo(10, 9);
    expect(r[2]).toBeCloseTo(0, 9);
    expect(r.reduce((s, x, i) => s + x * look(p4)[i]!, 0)).toBeCloseTo(0, 9);
    w.tick(1, new Set(['left', 'back', 'forward']));
    close(eyeOf(w.pose), eyeOf(p4));
    w.tick(1, new Set());
    close(eyeOf(w.pose), eyeOf(p4));
  });

  it('look turns and holds the pitch within 89°; cancel gives the start back, keep the pose', () => {
    const w = new WalkSession(start, { turnDegPx: 0.15 });
    const eye = eyeOf(w.pose);
    w.look(100, 0);
    expect(w.pose.yaw).toBeCloseTo(start.yaw + (15 * Math.PI) / 180, 9);
    // Turning keeps the eye where it is.
    close(eyeOf(w.pose), eye);
    w.look(0, 10_000);
    expect(w.pose.pitch).toBeCloseTo((89 * Math.PI) / 180, 9);
    w.look(0, -100_000);
    expect(w.pose.pitch).toBeCloseTo((-89 * Math.PI) / 180, 9);
    // The mouse to the right turns the look to the right: toward the camera's right before the turn.
    const v = new WalkSession({ ...start, pitch: 0 }, {});
    const before = look(v.pose);
    const right = [-Math.cos(start.yaw), Math.sin(start.yaw), 0];
    v.look(10, 0);
    const after = look(v.pose);
    expect(after.reduce((s, x, i) => s + x * right[i]!, 0)).toBeGreaterThan(before.reduce((s, x, i) => s + x * right[i]!, 0));
    // Down on the mouse looks down.
    v.look(0, 10);
    expect(look(v.pose)[2]).toBeLessThan(0);
    w.tick(1, new Set(['forward']));
    const kept = w.pose;
    expect(w.keep()).toEqual(kept);
    expect(w.cancel()).toEqual(start);
  });

  it("the keys held come from the walk rows' codes, with any modifier held, as the user's keymap has them", () => {
    expect(heldOf({ code: 'KeyW', ctrl: false, shift: true, alt: false }, KEYMAP)).toBe('forward');
    expect(heldOf({ code: 'ShiftLeft', ctrl: false, shift: true, alt: false }, KEYMAP)).toBe('fast');
    expect(heldOf({ code: 'ShiftRight', ctrl: false, shift: false, alt: false }, KEYMAP)).toBe('fast');
    expect(['KeyS', 'KeyA', 'KeyD', 'KeyE', 'KeyQ'].map((code) => heldOf({ code, ctrl: false, shift: false, alt: false }, KEYMAP))).toEqual(['back', 'left', 'right', 'up', 'down']);
    expect(heldOf({ code: 'KeyG', ctrl: false, shift: false, alt: false }, KEYMAP)).toBeNull();
    const arrows = effectiveKeymap([{ action: 'walk.forward', context: 'walk', chords: [{ code: 'ArrowUp' }] }]);
    expect(heldOf({ code: 'ArrowUp', ctrl: false, shift: false, alt: false }, arrows)).toBe('forward');
    expect(heldOf({ code: 'KeyW', ctrl: false, shift: false, alt: false }, arrows)).toBeNull();
  });

  it('with bounds the eye stays level over the feet, W goes the way they face, and the bounds say where the feet go', () => {
    const asked: number[][] = [];
    const stop = 5;
    const within = { eyeFt: 5.5, bounds: { step: (_: readonly number[], to: readonly number[]) => (asked.push([...to]), [to[0]!, Math.min(stop, to[1]!), 2] as [number, number, number]) } };
    // Looking at +y and steeply down, from 5.5 ft over a floor at z = 2.
    const pose: Orbit = { target: [0, 3, 7.5], distance: 3, yaw: Math.PI, pitch: 0, ortho: false };
    const w = new WalkSession(pose, { speedFtS: 6, within });
    w.look(0, 400);
    w.tick(0.5, new Set(['forward']));
    close(asked.at(-1)!, [0, 3, 2]);
    close(eyeOf(w.pose), [0, 3, 7.5]);
    // Past the wall it stands at the wall; up and down are for the free walk.
    w.tick(1, new Set(['forward']));
    close(eyeOf(w.pose), [0, stop, 7.5]);
    w.tick(1, new Set(['up']));
    close(eyeOf(w.pose), [0, stop, 7.5]);
    // Aslant it is no faster, and D goes to the right: +x when one looks at +y.
    asked.length = 0;
    w.tick(1, new Set(['back', 'right']));
    expect(Math.hypot(asked[0]![0]!, asked[0]![1]! - stop)).toBeCloseTo(6, 9);
    expect(asked[0]![0]!).toBeGreaterThan(0);
    // The wheel's step.
    asked.length = 0;
    w.stride(-1, 0);
    expect(asked[0]![1]! - eyeOf(w.pose)[1]!).toBeCloseTo(0, 9);
  });
});
