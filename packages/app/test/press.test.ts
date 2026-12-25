// SPDX-License-Identifier: MIT
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { HandleTool } from '../src/renderer/view/handles';
import { Selection } from '../src/renderer/view/picking';
import { TEXT } from '../src/shared/text';
import { actingTool, dragWords, storedToolAfter, dragFields, handlePlace, pressAction, pressTarget, ToolPointer, TWEAK_SCALE_FLOOR, ViewPress, type PressTarget } from '../src/renderer/view/press';

describe('pressAction', () => {
  it('pressAction: the handle wins, Shift and Ctrl box, the tool decides the rest', () => {
    const a = (tool: HandleTool, target: PressTarget, mods = {}) => pressAction({ tool, target, shift: false, ctrl: false, boxArmed: false, still: false, ...mods });
    expect(a('move', { handle: 0 })).toBe('handle');
    expect(a('select', { part: 3, picked: false })).toBe('pickThenTweak');
    expect(a('select', { part: 3, picked: true })).toBe('tweak');
    expect(a('rotate', { part: 3, picked: true })).toBe('tweak');
    expect(a('rotate', { part: 3, picked: false })).toBe('box');
    expect(a('select', { plane: 'p1', locked: true, picked: true })).toBe('box');
    expect(a('select', { plane: 'p1', locked: false, picked: false })).toBe('pickThenTweak');
    expect(a('move', { plane: 'p1', locked: false, picked: true })).toBe('tweak');
    expect(a('scale', { plane: 'p1', locked: false, picked: true })).toBe('tweak');
    expect(a('rotate', { plane: 'p1', locked: false, picked: false })).toBe('box');
    expect(a('scale', { plane: 'p1', locked: true, picked: true })).toBe('box');
    expect(a('select', { part: 3, picked: true }, { shift: true })).toBe('box');
    expect(a('select', null)).toBe('box');
    expect(a('move', { handle: 1 }, { boxArmed: true })).toBe('box');
  });

  it('Ctrl boxes as Shift does, and elements follow the same rule as parts', () => {
    const a = (tool: HandleTool, target: PressTarget, mods = {}) => pressAction({ tool, target, shift: false, ctrl: false, boxArmed: false, still: false, ...mods });
    expect(a('move', { part: 3, picked: true }, { ctrl: true })).toBe('box');
    expect(a('move', { handle: 'even' }, { shift: true })).toBe('handle');
    expect(a('select', { element: 4, picked: false, far: false })).toBe('pickThenTweak');
    expect(a('scale', { element: 4, picked: true, far: false })).toBe('tweak');
    expect(a('scale', { element: 4, picked: false, far: false })).toBe('box');
  });
});

describe('handles off (the Surface tab)', () => {
  it('picking Select while it already acts changes nothing, so the stored tool comes back on Model', () => {
    expect(storedToolAfter('move', 'select', true)).toBe('move');
    expect(storedToolAfter('scale', 'select', true)).toBe('scale');
    expect(storedToolAfter('move', 'select', false)).toBe('select');
    expect(storedToolAfter('move', 'rotate', true)).toBe('rotate');
    expect(storedToolAfter('measure', 'select', true)).toBe('select');
  });

  it('the status words for a tool follow what its drag does: a box on Surface, the handle tools elsewhere', () => {
    for (const t of ['select', 'move', 'rotate', 'scale'] as const) expect(dragWords(t, true)).toBe(TEXT.tools.dragBox);
    expect(dragWords('move', false)).toBe(TEXT.tools.drag.move);
    expect(dragWords('select', false)).toBe(TEXT.tools.drag.select);
    expect(TEXT.tools.dragBox).not.toMatch(/move/i);
  });

  it('Move, Rotate and Scale act as Select while the handles are off, and the other tools stay', () => {
    for (const t of ['move', 'rotate', 'scale'] as const) {
      expect(actingTool(t, true)).toBe('select');
      expect(actingTool(t, false)).toBe(t);
    }
    for (const t of ['select', 'measure', 'annotate', 'eraser'] as const) {
      expect(actingTool(t, true)).toBe(t);
      expect(actingTool(t, false)).toBe(t);
    }
  });

  it('handlePlace answers null while they are off, and the place again once they are on', () => {
    const at = (tool: 'move' | 'rotate' | 'scale', handlesOff: boolean) => handlePlace({ tool, handlesOff, off: false, session: null, drag: null, edit: null, object: () => ({ pivot: [1, 2, 3], only: null }) });
    for (const t of ['move', 'rotate', 'scale'] as const) {
      expect(at(t, true)).toBeNull();
      expect(at(t, false)?.pivot).toEqual([1, 2, 3]);
    }
    // A drag in progress draws none either: nothing of the handles shows on this tab.
    const session = { matrix: (): api.Mat4 => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] };
    expect(handlePlace({ tool: 'move', handlesOff: true, off: false, session, drag: { axis: 0, pivot: [0, 0, 0] }, edit: null, object: () => null })).toBeNull();
  });

  it("a drag is always a box when the view is still, whatever is under the press and the tool says", () => {
    const a = (target: PressTarget, mods = {}) => pressAction({ tool: 'select', target, shift: false, ctrl: false, boxArmed: false, still: true, ...mods });
    expect(a({ part: 1, picked: true })).toBe('box');
    expect(a({ part: 1, picked: false })).toBe('box');
    expect(a({ element: 4, picked: true, far: false })).toBe('box');
    expect(a({ plane: 'p1', locked: false, picked: true })).toBe('box');
    expect(a(null)).toBe('box');
    // Without it, the Select tool tweaks the picked part: the drag would move the part being textured.
    expect(pressAction({ tool: 'select', target: { part: 1, picked: true }, shift: false, ctrl: false, boxArmed: false, still: false })).toBe('tweak');
  });
});

describe('pressTarget', () => {
  const sel = (ids: number[]): Selection => {
    const s = new Selection();
    s.set(ids);
    return s;
  };

  it('a handle first, then the part hit, then a picture only when no part is hit', () => {
    const plane = { id: 'p1', locked: false };
    expect(pressTarget({ handle: 2, hit: { part: 3 }, plane, selection: sel([3]), pickedPlane: null })).toEqual({ handle: 2 });
    expect(pressTarget({ handle: null, hit: { part: 3 }, plane, selection: sel([3]), pickedPlane: 'p1' })).toEqual({ part: 3, picked: true });
    expect(pressTarget({ handle: null, hit: { part: 3 }, plane: null, selection: sel([5]), pickedPlane: null })).toEqual({ part: 3, picked: false });
    expect(pressTarget({ handle: null, hit: null, plane, selection: sel([]), pickedPlane: 'p1' })).toEqual({ plane: 'p1', locked: false, picked: true });
    expect(pressTarget({ handle: null, hit: null, plane: { id: 'p2', locked: true }, selection: sel([]), pickedPlane: 'p1' })).toEqual({ plane: 'p2', locked: true, picked: false });
    expect(pressTarget({ handle: null, hit: null, plane: null, selection: sel([1]), pickedPlane: null })).toBeNull();
  });

  it('in edit mode a handle first, then the element under the press', () => {
    expect(pressTarget({ handle: 1, element: { element: 3, picked: true, far: false } })).toEqual({ handle: 1 });
    expect(pressTarget({ handle: null, element: { element: 3, picked: false, far: false } })).toEqual({ element: 3, picked: false, far: false });
    expect(pressTarget({ handle: null, element: null })).toBeNull();
  });
});

describe('dragFields', () => {
  it('a handle locks and measures as its box or arrow says; a tweak is free, its scale floored', () => {
    const view = [800, 600] as const;
    expect(dragFields('scale', undefined, 0.1, view)).toEqual({});
    expect(dragFields('move', { kind: 'handle', axis: 1, press: [0, 0], shift: false }, 0.1, view)).toEqual({ lock: { kind: 'axis', axis: 1 } });
    expect(dragFields('rotate', { kind: 'handle', axis: 'even', press: [0, 0], shift: false }, 0.1, view)).toEqual({});
    const box = dragFields('scale', { kind: 'handle', axis: 0, press: [0, 0], shift: true }, 0.1, view);
    expect(box.lock).toEqual({ kind: 'plane', normal: 0 });
    expect(box.scaleRefFt).toBeCloseTo(9, 9);
    expect(dragFields('scale', { kind: 'handle', axis: 'even', press: [0, 0], shift: false }, 0.1, view)).toEqual({});
    expect(dragFields('move', { kind: 'tweak', press: [0, 0] }, 0.1, view)).toEqual({});
    expect(dragFields('scale', { kind: 'tweak', press: [0, 0] }, 0.1, view)).toEqual({ scaleFloorPx: 600 * TWEAK_SCALE_FLOOR });
  });
});

describe('ViewPress and the plane gizmo', () => {
  it('a press on the plane gizmo wins over a handle and holds nothing; after B it is a box', () => {
    const taken: (readonly [number, number])[] = [];
    const element = { classList: { toggle: () => true } } as unknown as HTMLElement;
    const press = new ViewPress({
      element,
      selection: new Selection(),
      gizmo: (px: readonly [number, number]) => (taken.push(px), true),
      elements: () => ({ elementTarget: () => null }),
    } as unknown as ConstructorParameters<typeof ViewPress>[0]);
    expect(press.left({ px: [5, 6], tool: 'move', handle: 0, shift: false, ctrl: false })).toBeNull();
    expect(taken).toEqual([[5, 6]]);
    expect(press.busy).toBe(false);
    press.arm('add');
    expect(press.left({ px: [7, 8], tool: 'move', handle: 0, shift: false, ctrl: false })).toBeNull();
    expect(taken).toHaveLength(1);
    expect(press.busy).toBe(true); // held: the box B waited for
  });
});

describe('ViewPress and a Shift press on the plane gizmo', () => {
  /** A press whose gizmo takes every press at `px` (the ring over a part); edit mode's picks record the clicks. */
  function setUp() {
    const started: (readonly [number, number])[] = [];
    const clicks: { px: readonly [number, number]; shift: boolean }[] = [];
    const element = { classList: { toggle: () => true } } as unknown as HTMLElement;
    const press = new ViewPress({
      element,
      selection: new Selection(),
      transforming: () => false,
      gizmo: (px: readonly [number, number]) => (started.push(px), true),
      gizmoTakes: () => true,
      elements: () => ({ elementTarget: () => null, clickAt: (px: readonly [number, number], shift: boolean) => clicks.push({ px, shift }), boxPick: () => {} }),
    } as unknown as ConstructorParameters<typeof ViewPress>[0]);
    return { press, started, clicks };
  }

  it('a plain press grabs the gizmo at once', () => {
    const { press, started } = setUp();
    expect(press.left({ px: [5, 6], tool: 'move', handle: null, shift: false, ctrl: false })).toBeNull();
    expect(started).toEqual([[5, 6]]);
    expect(press.busy).toBe(false);
  });

  it('a Shift press let go in place is a Shift+click on what is under the pointer, the gizmo ignored', () => {
    const { press, started, clicks } = setUp();
    expect(press.left({ px: [5, 6], tool: 'move', handle: null, shift: true, ctrl: false })).toBeNull();
    expect(started).toEqual([]);
    expect(press.busy).toBe(true);
    press.move([6, 7], { ctrl: false, shift: true });
    expect(started).toEqual([]);
    expect(press.up([6, 7], 0, true)).toBe(true);
    expect(clicks).toEqual([{ px: [6, 7], shift: true }]);
    expect(press.busy).toBe(false);
  });

  it('a Shift press that moves past 3 px is a fine drag of the gizmo, from where it was pressed, and selects nothing', () => {
    const { press, started, clicks } = setUp();
    press.left({ px: [5, 6], tool: 'move', handle: null, shift: true, ctrl: false });
    expect(press.move([20, 6], { ctrl: false, shift: true })).toBe(true);
    expect(started).toEqual([[5, 6]]);
    expect(press.busy).toBe(false); // the gizmo has the pointer now
    expect(press.up([30, 6], 0, true)).toBe(false);
    expect(clicks).toEqual([]);
  });

  it('a Shift press the gizmo does not take goes on as ever (a box)', () => {
    const element = { classList: { toggle: () => true } } as unknown as HTMLElement;
    const press = new ViewPress({
      element,
      selection: new Selection(),
      gizmo: () => false,
      gizmoTakes: () => false,
      elements: () => ({ elementTarget: () => null }),
    } as unknown as ConstructorParameters<typeof ViewPress>[0]);
    expect(press.left({ px: [5, 6], tool: 'move', handle: null, shift: true, ctrl: false })).toBeNull();
    expect(press.busy).toBe(true);
  });
});

describe('ViewPress and a hull tool waiting for the view', () => {
  /** A press over a fake page: the drawn line and box are recorded, a click picks through `selection`. */
  function setUp(pointer: ToolPointer) {
    const made: { className: string; style: Record<string, string>; removed: boolean }[] = [];
    vi.stubGlobal('document', {
      createElement: () => {
        const el = { className: '', style: {} as Record<string, string>, removed: false, remove: () => (el.removed = true) };
        made.push(el);
        return el;
      },
    });
    const element = { classList: { toggle: () => true }, append: () => {} } as unknown as HTMLElement;
    const clicks: number[] = [];
    const press = new ViewPress({
      element,
      selection: new Selection(),
      pointer,
      transforming: () => false,
      elements: () => ({ elementTarget: () => ({ element: 1, picked: true, far: false }), clickAt: (px: readonly [number, number]) => clicks.push(px[0]), pickElement: () => {}, boxPick: () => {} }),
      tweak: () => {
        throw new Error('no tweak while a line is wanted');
      },
    } as unknown as ConstructorParameters<typeof ViewPress>[0]);
    return { press, made, clicks };
  }
  afterEach(() => vi.unstubAllGlobals());

  it('a drag draws the line, not a tweak on the selection nor a box, and the tool gets its ends', () => {
    const lines: [readonly number[], readonly number[]][] = [];
    const pointer = new ToolPointer();
    let told = 0;
    pointer.onChange(() => told++);
    pointer.wait({ line: (a, b) => lines.push([a, b]) });
    expect(told).toBe(1);
    const { press, made } = setUp(pointer);
    expect(press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false })).toBeNull();
    press.move([40, 50], { ctrl: false, shift: false });
    expect(made.map((m) => m.className)).toEqual(['draw-line']);
    expect(made[0]!.style.width).toBe('50px');
    expect(press.up([40, 50], 0, false)).toBe(true);
    expect(lines).toEqual([[[10, 10], [40, 50]]]);
    expect(made[0]!.removed).toBe(true);
    // A handle still wins; Esc mid-drag draws nothing
    expect(press.left({ px: [10, 10], tool: 'move', handle: 0, shift: false, ctrl: false })).toBe(0);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([60, 10], { ctrl: false, shift: false });
    expect(press.cancel()).toBe(true);
    expect(press.up([60, 10], 0, false)).toBe(false);
    expect(lines).toHaveLength(1);
  });

  it('a press in place clicks as ever; a tool taking clicks gets it first; with nothing waited for, a drag tweaks', () => {
    const pointer = new ToolPointer();
    const taken: number[] = [];
    pointer.wait({ line: () => {} });
    const { press, clicks } = setUp(pointer);
    press.left({ px: [3, 3], tool: 'move', handle: null, shift: false, ctrl: false });
    press.up([4, 3], 0, false);
    expect(clicks).toEqual([4]);
    pointer.wait({ click: (px) => (taken.push(px[0]), px[0] > 5) });
    expect(pointer.waitsForLine).toBe(false);
    press.left({ px: [9, 3], tool: 'move', handle: null, shift: false, ctrl: false });
    press.up([9, 3], 0, false);
    press.left({ px: [2, 3], tool: 'move', handle: null, shift: false, ctrl: false });
    press.up([2, 3], 0, false);
    expect(taken).toEqual([9, 2]);
    expect(clicks).toEqual([4, 2]);
    pointer.wait(null);
    press.left({ px: [3, 3], tool: 'move', handle: null, shift: false, ctrl: false });
    expect(() => press.move([30, 30], { ctrl: false, shift: false })).toThrow('no tweak while a line is wanted');
  });
  it("a value drag that doesn't take a press leaves it to the view", () => {
    const pointer = new ToolPointer();
    const moves: number[] = [];
    pointer.wait({ drag: { takes: (px) => px[0] > 50, move: () => moves.push(1), end: () => undefined } });
    expect(pointer.takesDrag([10, 10])).toBe(false);
    expect(pointer.takesDrag([60, 10])).toBe(true);
    const { press } = setUp(pointer);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    // The press went on to what a press does there (this stand-in's tweak throws), and the tool's drag didn't run
    expect(() => press.move([30, 10], { ctrl: false, shift: false })).toThrow('no tweak');
    expect(moves).toEqual([]);
  });
  it("a tool's value drag takes the drag from a tweak or a box: each move goes to it with the keys held, the release keeps it, Esc puts it back", () => {
    const pointer = new ToolPointer();
    const moves: [readonly number[], readonly number[], boolean][] = [];
    const ends: boolean[] = [];
    pointer.wait({ drag: { move: (a, b, m) => moves.push([a, b, m.shift]), end: (keep) => ends.push(keep) } });
    expect(pointer.waitsForDrag).toBe(true);
    const { press, made, clicks } = setUp(pointer);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([11, 10], { ctrl: false, shift: false }); // within a click's 3 px: nothing yet
    press.move([30, 10], { ctrl: false, shift: false });
    press.move([31, 10], { ctrl: false, shift: true }); // past it once, every move counts
    expect(moves).toEqual([[[10, 10], [30, 10], false], [[10, 10], [31, 10], true]]);
    expect(made).toEqual([]); // no line, no box
    expect(press.busy).toBe(true);
    expect(press.up([31, 10], 0, false)).toBe(true);
    expect(ends).toEqual([true]);
    expect(press.busy).toBe(false);
    // Esc mid-drag puts it back; a press in place still clicks
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([50, 10], { ctrl: false, shift: false });
    expect(press.cancel()).toBe(true);
    expect(ends).toEqual([true, false]);
    expect(press.up([50, 10], 0, false)).toBe(false);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: true, ctrl: false });
    press.up([10, 10], 0, true);
    expect(clicks).toEqual([10]);
    // The wheel and the pointer at rest go to the tool too
    const at: number[] = [];
    pointer.wait({ hover: (px) => at.push(px[0]), wheel: (_px, dy) => dy < 0 });
    pointer.hovered([7, 7]);
    expect(at).toEqual([7]);
    expect(pointer.wheeled([7, 7], -100)).toBe(true);
    expect(pointer.wheeled([7, 7], 100)).toBe(false);
    pointer.wait(null);
    expect(pointer.wheeled([7, 7], -100)).toBe(false);
    // The wheel reaches the tool in pixels: lines (3 a notch) and pages (one a notch) as a notch's 100 px
    const dys: number[] = [];
    pointer.wait({ wheel: (_px, dy) => (dys.push(dy), true) });
    pointer.wheeled([7, 7], -3, 1);
    pointer.wheeled([7, 7], 1, 2);
    pointer.wheeled([7, 7], 12);
    expect(dys.map((d) => Math.round(d))).toEqual([-100, 100, 12]);
  });

  it("a value drag draws a dashed guide from the tool's middle to the pointer while it runs, as Blender's Inset and Bevel do", () => {
    const pointer = new ToolPointer();
    const ends: boolean[] = [];
    pointer.wait({ drag: { move: () => {}, end: (keep) => ends.push(keep), from: () => [100, 50] } });
    const { press, made } = setUp(pointer);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([12, 10], { ctrl: false, shift: false });
    expect(made).toEqual([]); // within a click: no guide yet
    press.move([100, 90], { ctrl: false, shift: false });
    expect(made).toHaveLength(1);
    expect(made[0]).toMatchObject({ className: 'draw-line', removed: false, style: { left: '100px', top: '50px', width: '40px' } });
    expect(press.up([100, 90], 0, false)).toBe(true);
    expect(made[0]!.removed).toBe(true);
    expect(ends).toEqual([true]);
    // Esc takes it away too
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([100, 90], { ctrl: false, shift: false });
    expect(press.cancel()).toBe(true);
    expect(made.at(-1)!.removed).toBe(true);
    expect(ends).toEqual([true, false]);
  });
});

describe("ViewPress and Alt+B's wait (door builder Task 8, fix round 1)", () => {
  function setUp() {
    vi.stubGlobal('document', { createElement: () => ({ className: '', style: {}, classList: { toggle: () => true }, remove: () => {} }) });
    const element = { classList: { toggle: () => true }, append: () => {} } as unknown as HTMLElement;
    const clicks: number[] = [];
    const boxes: number[] = [];
    const press = new ViewPress({
      element,
      selection: new Selection(),
      transforming: () => false,
      elements: () => ({ elementTarget: () => null, clickAt: (px: readonly [number, number]) => clicks.push(px[0]), boxPick: () => boxes.push(1) }),
    } as unknown as ConstructorParameters<typeof ViewPress>[0]);
    const got: { rects: [number, number, number, number][]; offs: number } = { rects: [], offs: 0 };
    const clip = { done: (r: [number, number, number, number]) => void got.rects.push(r), off: () => void got.offs++ };
    return { press, clicks, boxes, got, clip };
  }
  afterEach(() => vi.unstubAllGlobals());

  it('a drag hands the rectangle over and picks nothing; let go in place, Esc, another wait or another button call it off, each once', () => {
    const { press, clicks, boxes, got, clip } = setUp();
    press.arm('add', clip);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([60, 70], { ctrl: false, shift: false });
    expect(press.up([60, 70], 0, false)).toBe(true);
    expect(got).toEqual({ rects: [[10, 10, 60, 70]], offs: 0 });
    expect([clicks, boxes]).toEqual([[], []]);
    // Let go in place: called off, and no click.
    press.arm('add', clip);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.up([10, 10], 0, false);
    expect(got.offs).toBe(1);
    expect(clicks).toEqual([]);
    // Esc while it waits, and while its drag runs.
    press.arm('add', clip);
    expect(press.cancel()).toBe(true);
    expect(got.offs).toBe(2);
    press.arm('add', clip);
    press.left({ px: [10, 10], tool: 'move', handle: null, shift: false, ctrl: false });
    press.move([60, 70], { ctrl: false, shift: false });
    press.cancel();
    expect(got.offs).toBe(3);
    // B while it waits: the box select takes over, Alt+B's wait is called off.
    press.arm('add', clip);
    press.arm('add');
    expect(got.offs).toBe(4);
    press.cancel();
    expect(got.offs).toBe(4);
    expect(got.rects).toHaveLength(1);
  });
});
