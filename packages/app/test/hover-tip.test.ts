// SPDX-License-Identifier: MIT
// The words at the pointer in the view (view/hover-tip.ts): a part's name once the pointer rests, and what `pointed` says at once.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { HOVER_MS, HoverTip } from '../src/renderer/view/hover-tip';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

type Px = readonly [number, number];

describe('the words at the pointer', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let frames: (() => void)[];
  beforeEach(() => {
    dom = installFakeDom();
    frames = [];
    vi.useFakeTimers();
    vi.stubGlobal('requestAnimationFrame', (fn: () => void) => frames.push(fn));
    vi.stubGlobal('cancelAnimationFrame', () => void (frames = []));
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
    dom.restore();
  });
  const frame = (): void => frames.splice(0).forEach((fn) => fn());

  /** A tip in a view of 400 by 300 px; the fake page's elements are 100 px square. */
  function rig(o: { part?: string | null; tool?: string | null } = {}) {
    const at = { px: null as Px | null, part: o.part === undefined ? 'Hull, aft' : o.part, tool: o.tool ?? null };
    const tip = new HoverTip({ pointer: () => at.px, size: () => [400, 300], tool: () => at.tool, part: () => at.part });
    const el = tip.element as unknown as FakeEl;
    return {
      tip, at,
      move: (px: Px): void => {
        at.px = px;
        tip.moved(px);
      },
      says: (): string | null => (el.hidden ? null : el.text()),
      place: (): string[] => [tip.element.style.left, tip.element.style.top],
    };
  }

  it("names the part once the pointer rests, and not while it moves", () => {
    const r = rig();
    r.move([10, 20]);
    vi.advanceTimersByTime(HOVER_MS - 1);
    r.move([30, 40]);
    vi.advanceTimersByTime(HOVER_MS - 1);
    expect(r.says()).toBeNull();
    vi.advanceTimersByTime(1);
    expect(r.says()).toBe('Hull, aft');
    expect(r.place()).toEqual(['44px', '54px']);
    r.tip.hide();
    expect(r.says()).toBeNull();
  });

  it("a tool's own name goes first, and its empty one keeps the tip away", () => {
    const r = rig({ tool: 'Edge 3' });
    r.move([10, 20]);
    vi.advanceTimersByTime(HOVER_MS);
    expect(r.says()).toBe('Edge 3');
    r.at.tool = '';
    r.move([11, 20]);
    vi.advanceTimersByTime(HOVER_MS);
    expect(r.says()).toBeNull();
  });

  it('asks again at once for a name that shows, and brings none where none shows', () => {
    const r = rig({ tool: 'Front' });
    r.tip.again();
    r.move([10, 20]);
    r.tip.again();
    expect(r.says()).toBeNull();
    vi.advanceTimersByTime(HOVER_MS);
    r.at.tool = 'Behind';
    r.tip.again();
    expect(r.says()).toBe('Behind');
    r.at.tool = '';
    r.tip.again();
    expect(r.says()).toBeNull();
  });

  it('what is pointed at stands there at once, asked once a frame', () => {
    const r = rig();
    const asked: (Px | null)[] = [];
    r.tip.pointed = (px) => (asked.push(px), px && ['1 Walls', 'Mesh, Bridge']);
    r.move([10, 20]);
    r.move([12, 22]);
    expect(asked).toEqual([]);
    frame();
    expect(asked).toEqual([[12, 22]]);
    expect(r.says()).toBe('1 WallsMesh, Bridge');
    expect(r.tip.element.classList.contains('pointed')).toBe(true);
    // It stays inside the view.
    r.move([390, 290]);
    frame();
    expect(r.place()).toEqual(['292px', '192px']);
    // Leaving takes it away and says so.
    r.move([391, 290]);
    r.tip.left();
    frame();
    expect(asked.at(-1)).toBeNull();
    expect(r.says()).toBeNull();
  });

  it('where it has nothing to say the part is named as ever, and a tool with a name of its own is not talked over', () => {
    const r = rig();
    let said: readonly [string, string] | null = null;
    const asked: (Px | null)[] = [];
    r.tip.pointed = (px) => (asked.push(px), px && said);
    r.move([10, 20]);
    frame();
    expect(r.says()).toBeNull();
    vi.advanceTimersByTime(HOVER_MS);
    expect(r.says()).toBe('Hull, aft');
    expect(r.tip.element.classList.contains('pointed')).toBe(false);
    said = ['1 Walls', 'Mesh'];
    r.at.tool = 'Edge 3';
    r.move([11, 20]);
    frame();
    expect(asked.at(-1)).toBeNull();
    vi.advanceTimersByTime(HOVER_MS);
    expect(r.says()).toBe('Edge 3');
  });
});
