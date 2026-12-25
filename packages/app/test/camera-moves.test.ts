// SPDX-License-Identifier: MIT
// The page's camera moves (renderer/view/camera-moves.ts) over a stand-in window: View › Stand Here's wait ends when
// the mode changes or the tab is hidden, so a later click stands nowhere; a hidden tab puts a walk's camera back.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { CameraMoves, type CameraMoveDeps } from '../src/renderer/view/camera-moves';
import type { Orbit } from '../src/renderer/view/camera-math';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

const start: Orbit = { target: [0, 0, 0], distance: 50, yaw: 0.4, pitch: 0.3, ortho: false };

/** A stand-in window and document, a canvas inside the view's element, and the calls the moves made. */
function setUp() {
  const g = globalThis as Record<string, unknown>;
  const win = new EventTarget();
  const doc = Object.assign(new EventTarget(), { pointerLockElement: null, exitPointerLock: () => undefined });
  g.window = win;
  g.document = doc;
  g.requestAnimationFrame = () => 1;
  g.cancelAnimationFrame = () => undefined;
  const canvas = Object.assign(new EventTarget(), { getBoundingClientRect: () => ({ left: 0, top: 0 }), requestPointerLock: () => undefined });
  const element = Object.assign(new EventTarget(), { dataset: {} as Record<string, string>, querySelector: () => canvas });
  let mode: 'object' | 'edit' = 'object';
  const said: string[] = [];
  const asked: number[][] = [];
  const draws = new Set<() => void>();
  const viewport = { orbit: start, basis: () => ({ toward: [0, 1, 0] as [number, number, number] }), invalidate: () => undefined };
  const deps: CameraMoveDeps = {
    element: element as unknown as HTMLElement,
    viewport,
    surface: (px) => {
      asked.push(px);
      return { point: [1, 2, 0], normal: [0, 0, 1] };
    },
    mode: () => mode,
    busy: () => false,
    keymap: () => KEYMAP,
    eyeFt: () => 5,
    status: (t) => void said.push(t),
    statusNow: () => said.at(-1) ?? '',
    run: () => undefined,
    cameraMoved: () => undefined,
    onDraw: (fn) => (draws.add(fn), () => void draws.delete(fn)),
  };
  const moves = new CameraMoves(deps);
  /** A press and release of the left button on the canvas at `px`. */
  const click = (px: [number, number]): void => {
    for (const type of ['pointerdown', 'pointerup']) {
      const e = Object.assign(new Event(type, { cancelable: true }), { button: 0, clientX: px[0], clientY: px[1], shiftKey: false, ctrlKey: false, altKey: false, metaKey: false });
      Object.defineProperty(e, 'target', { value: canvas });
      Object.defineProperty(e, 'timeStamp', { value: 0 });
      win.dispatchEvent(e);
    }
  };
  /** A frame drawn: the moves' draw hooks run. */
  const draw = (): void => draws.forEach((fn) => fn());
  return { moves, viewport, said, asked, click, draw, setMode: (m: 'object' | 'edit') => void (mode = m) };
}

describe('camera moves', () => {
  const saved: Record<string, unknown> = {};
  const g = globalThis as Record<string, unknown>;
  beforeEach(() => {
    for (const k of ['window', 'document', 'requestAnimationFrame', 'cancelAnimationFrame']) saved[k] = g[k];
  });
  afterEach(() => {
    for (const k of Object.keys(saved)) g[k] = saved[k];
  });

  it("View › Stand Here's wait stands at the next click, and ends with a mode change or a hidden tab", () => {
    const s = setUp();
    s.moves.armStand();
    s.click([10, 20]);
    expect(s.asked).toEqual([[10, 20]]);
    expect(s.viewport.orbit).not.toBe(start);

    // Tab to edit mode: the wait ends and its prompt goes; a later click stands nowhere.
    const t = setUp();
    t.moves.armStand();
    expect(t.said.at(-1)).toContain(TEXT.camera.standPrompt.slice(0, 12));
    t.setMode('edit');
    t.moves.modeChanged();
    expect(t.said.at(-1)).toBe('');
    // Edit mode wrote its own line before the change was told: the wait's end leaves it.
    const e = setUp();
    e.moves.armStand();
    e.setMode('edit');
    e.said.push('Hull #1: 4 points picked');
    e.moves.modeChanged();
    expect(e.said.at(-1)).toBe('Hull #1: 4 points picked');
    e.setMode('object');
    e.click([10, 20]);
    expect(e.asked).toEqual([]);
    t.setMode('object');
    t.click([10, 20]);
    expect(t.asked).toEqual([]);
    expect(t.viewport.orbit).toBe(start);

    // The tab hidden: the same.
    const h = setUp();
    h.moves.armStand();
    h.moves.shown(false);
    h.moves.shown(true);
    h.click([10, 20]);
    expect(h.asked).toEqual([]);
    expect(h.viewport.orbit).toBe(start);
  });

  it('the tab hidden puts a walk back', () => {
    const s = setUp();
    s.moves.startWalk();
    expect(s.moves.walking).toBe(true);
    s.viewport.orbit = { ...start, distance: 3 };
    s.moves.shown(false);
    expect(s.moves.walking).toBe(false);
    expect(s.viewport.orbit).toBe(start);
  });

  it('Stand here makes a standing view, told to onStanding, which ends when the camera moves away', () => {
    const s = setUp();
    let told = 0;
    s.moves.onStanding(() => void told++);
    expect(s.moves.standingEye).toBeNull();
    s.moves.standAt([10, 20]);
    expect(told).toBe(1);
    const eye = s.moves.standingEye!;
    expect(eye[0]).toBeCloseTo(1, 9);
    expect(eye[1]).toBeCloseTo(2, 9);
    expect(eye[2]).toBeCloseTo(5, 9);
    // Frames drawn with the camera where it stood leave it standing.
    s.draw();
    s.draw();
    expect(s.moves.standingEye).not.toBeNull();
    expect(told).toBe(1);
    // An orbit, a frame, a view preset: any other camera puts the set cut back at the next frame.
    s.viewport.orbit = { ...s.viewport.orbit, yaw: s.viewport.orbit.yaw + 0.5 };
    s.draw();
    expect(s.moves.standingEye).toBeNull();
    expect(told).toBe(2);
  });

  it('a walk stands while it runs; Esc out of a walk from an orbit view ends it, out of a standing view goes back to standing; a kept walk stands where it ends', () => {
    const s = setUp();
    let told = 0;
    s.moves.onStanding(() => void told++);
    s.moves.startWalk();
    expect(s.moves.standingEye).not.toBeNull();
    expect(told).toBe(1);
    s.moves.cancelWalk();
    expect(s.viewport.orbit).toBe(start);
    expect(s.moves.standingEye).toBeNull();
    expect(told).toBe(2);
    // From a standing view, Esc puts the camera back where it stood, still standing.
    s.moves.standAt([10, 20]);
    const stood = s.moves.standingEye!;
    s.moves.startWalk();
    s.moves.cancelWalk();
    expect(s.moves.standingEye).toEqual(stood);
    s.draw();
    expect(s.moves.standingEye).toEqual(stood);
    // Enter keeps the walk's pose, and the view stands there until the camera moves away.
    s.moves.startWalk();
    const enter = Object.assign(new Event('keydown'), { code: 'Enter', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false });
    s.moves.keyDown(enter as KeyboardEvent, 'walk.keep');
    expect(s.moves.walking).toBe(false);
    s.draw();
    expect(s.moves.standingEye).not.toBeNull();
    // dropWalk (another design, which frames itself): standing ends.
    s.moves.startWalk();
    s.moves.dropWalk();
    expect(s.moves.standingEye).toBeNull();
  });
});
