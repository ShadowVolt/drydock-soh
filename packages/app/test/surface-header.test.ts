// SPDX-License-Identifier: MIT
// The Surface tab's header strip (Surface A Task 6): Parts or Faces, the Select menu, Play or Pause (the effectsPlay
// setting View › Animate Effects shows too) and the effect state, Live, Off, Low or High: a view state, never saved.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { SurfaceHeader, type HeaderDeps } from '../src/renderer/surface/surface-header';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

// The icons come back as elements that name themselves, so a test can say which one a button shows.
vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => {
    const e = new FakeEl('svg');
    e.dataset.icon = name;
    return e;
  },
}));

/** The names of the icons a button shows. */
const iconsOf = (b: FakeEl): string[] => b.children.filter((c) => c.tagName === 'svg').map((c) => c.dataset.icon!);

/** Stand-ins: the setting and the view state kept here, with what each call set; the design's edits counted. */
function deps(o: Partial<HeaderDeps> = {}) {
  let playing = false;
  let state: api.EffectState = 'live';
  let level: 'parts' | 'faces' = 'parts';
  const fns = new Set<() => void>();
  const log = { played: [] as boolean[], states: [] as api.EffectState[], edits: 0, selects: 0, levels: 0 };
  const d: HeaderDeps = {
    playing: () => playing,
    setPlaying: (on) => {
      log.played.push(on);
      // The setting comes back from main a moment later.
      playing = on;
      for (const f of fns) f();
    },
    state: () => state,
    setState: (s) => {
      log.states.push(s);
      state = s;
      for (const f of fns) f();
    },
    onEffects: (fn) => {
      fns.add(fn);
      return () => void fns.delete(fn);
    },
    level: () => level,
    toggleLevel: () => {
      log.levels++;
      level = level === 'parts' ? 'faces' : 'parts';
      for (const f of fns) f();
    },
    openSelect: () => void log.selects++,
    ...o,
  };
  return { d, log, external: (on: boolean) => ((playing = on), fns.forEach((f) => f())) };
}

describe('the Surface header', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('Play reflects and sets effectsPlay', () => {
    const { d, log, external } = deps();
    const el = new FakeEl('div');
    const h = new SurfaceHeader(el as never, d);
    const play = el.querySelector('[data-action="play"]')!;
    expect(play.text()).toBe(TEXT.surface.header.play);
    expect(play.getAttribute('aria-pressed')).toBe('false');
    play.click();
    expect(log.played).toEqual([true]);
    expect(play.text()).toBe(TEXT.surface.header.pause);
    expect(play.getAttribute('aria-pressed')).toBe('true');
    // View › Animate Effects (or another window) changed the setting: the button follows.
    external(false);
    expect(play.text()).toBe(TEXT.surface.header.play);
    play.click();
    expect(log.played).toEqual([true, true]);
    h.dispose();
  });

  it('Off, Low, High and Live set the view\'s state, never the design', () => {
    const { d, log } = deps();
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const on = (): string[] => el.querySelectorAll('[data-state]').filter((b) => b.classList.contains('on')).map((b) => b.dataset.state!);
    expect(on()).toEqual(['live']);
    for (const s of ['off', 'low', 'high', 'live'] as const) {
      el.querySelector(`[data-state="${s}"]`)!.click();
      expect(on()).toEqual([s]);
    }
    expect(log.states).toEqual(['off', 'low', 'high', 'live']);
    expect(log.edits).toBe(0);
    // The labels and the tooltip, which says Drydock's alignment of Live's second is its own.
    expect(el.querySelectorAll('[data-state]').map((b) => b.textContent)).toEqual([TEXT.surface.header.states.live, TEXT.surface.header.states.off, TEXT.surface.header.states.low, TEXT.surface.header.states.high]);
    expect(el.querySelector('[data-state="live"]')!.title).toBe(TEXT.surface.header.stateTip);
  });

  it('Parts and Faces switch the pick level, and Select opens its menu', () => {
    const { d, log } = deps();
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const level = (): string => el.querySelectorAll('[data-level]').find((b) => b.classList.contains('on'))!.dataset.level!;
    expect(level()).toBe('parts');
    el.querySelector('[data-level="faces"]')!.click();
    expect(level()).toBe('faces');
    // Clicking the level already on does nothing.
    el.querySelector('[data-level="faces"]')!.click();
    expect(log.levels).toBe(1);
    el.querySelector('[data-action="select"]')!.click();
    expect(log.selects).toBe(1);
  });

  it('Checker, Density, Stretch and Seams show their state and toggle the view displays (Surface B Task 5)', () => {
    const on = new Set<string>();
    const { d } = deps({ displays: { on: (k) => on.has(k), toggle: (k) => void (on.has(k) ? on.delete(k) : on.add(k)) } });
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const shown = el.querySelectorAll('[data-display]');
    expect(shown.map((b) => [b.dataset.display, b.textContent])).toEqual([
      ['checker', TEXT.surface.uv.displays.checker], ['density', TEXT.surface.uv.displays.density], ['stretch', TEXT.surface.uv.displays.stretch], ['seams', TEXT.surface.uv.displays.seams],
    ]);
    el.querySelector('[data-display="density"]')!.click();
    expect([...on]).toEqual(['density']);
    expect(el.querySelector('[data-display="density"]')!.getAttribute('aria-pressed')).toBe('true');
    expect(el.querySelector('[data-display="seams"]')!.getAttribute('aria-pressed')).toBe('false');
    // Without the member, no buttons.
    const bare = new FakeEl('div');
    new SurfaceHeader(bare as never, deps().d);
    expect(bare.querySelectorAll('[data-display]')).toEqual([]);
  });

  it('Only This Texture stands first in Show, switches the view, and is gray with the reason while no texture is open', () => {
    let on = true;
    let why: string | null = null;
    const { d } = deps({
      only: { on: () => on, set: (x) => void (on = x), why: () => why },
      displays: { on: () => false, toggle: () => undefined },
    });
    const el = new FakeEl('div');
    const h = new SurfaceHeader(el as never, d);
    const b = el.querySelector('[data-action="only"]')!;
    expect(b.textContent).toBe(TEXT.surface.ship.onlyThis);
    expect(h.displays as unknown as FakeEl).toBe(b.parentElement!.parentElement);
    expect(b.parentElement!.children[0]).toBe(b);
    expect(b.parentElement!.children).toHaveLength(5);
    expect([b.getAttribute('aria-pressed'), b.title]).toEqual(['true', TEXT.surface.ship.onlyThisTip]);
    b.click();
    expect(on).toBe(false);
    expect(b.getAttribute('aria-pressed')).toBe('false');
    b.click();
    expect(on).toBe(true);
    // As it is left, but nothing shows alone while nothing is open.
    why = TEXT.surface.ship.noneOpen;
    h.refresh();
    expect([b.disabled, b.title, b.getAttribute('aria-pressed')]).toEqual([true, why, 'false']);
    // Without the member, no button.
    const bare = new FakeEl('div');
    new SurfaceHeader(bare as never, deps().d);
    expect(bare.querySelector('[data-action="only"]')).toBeNull();
  });

  it('a display being worked out shows aria-busy on its own button and on no other (Task 6)', () => {
    const on = new Set<string>(['density', 'seams']);
    const busy = new Set<string>(['density']);
    const { d } = deps({ displays: { on: (k) => on.has(k), toggle: () => undefined, busy: (k) => busy.has(k) } });
    const el = new FakeEl('div');
    const h = new SurfaceHeader(el as never, d);
    const state = (k: string): string | null => el.querySelector(`[data-display="${k}"]`)!.getAttribute('aria-busy');
    expect(['checker', 'density', 'stretch', 'seams'].map(state)).toEqual(['false', 'true', 'false', 'false']);
    busy.clear();
    h.refresh();
    expect(state('density')).toBe('false');
    // A display turned off is never busy, whatever the displays say.
    busy.add('stretch');
    h.refresh();
    expect(state('stretch')).toBe('false');
  });

  it('the groups run Parts | Faces, Select, Play, Effects, UVs, Show, each a boxed group', () => {
    const { d } = deps({ displays: { on: () => false, toggle: () => undefined }, uvs: { open: () => false, toggle: () => undefined } });
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const t = TEXT.surface.header;
    const words = el.all().filter((x) => x.tagName === 'button').map((b) => b.text());
    expect(words).toEqual([t.parts, t.faces, t.select, t.play, t.states.live, t.states.off, t.states.low, t.states.high, TEXT.surface.uv.button, ...(['checker', 'density', 'stretch', 'seams'] as const).map((k) => TEXT.surface.uv.displays[k])]);
    // Whole groups are the header's children, so a narrow view wraps a group, never splits one.
    const kids = el.children[0]!.children;
    expect(kids).toHaveLength(6);
    expect(kids.map((k) => [k, ...k.all()].filter((x) => x.tagName === 'button').length)).toEqual([2, 1, 1, 4, 1, 4]);
    for (const k of kids) expect(k.classList.contains('seg') || k.classList.contains('hd-group') || k.tagName === 'button').toBe(true);
  });

  it('Effects and Show name their groups by aria-labelledby, and every button has a tooltip', () => {
    const { d } = deps({ displays: { on: () => false, toggle: () => undefined }, uvs: { open: () => false, toggle: () => undefined } });
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const named = (label: string): FakeEl => {
      const lab = el.all().find((x) => x.textContent === label && x.id !== '')!;
      expect(lab).toBeDefined();
      const g = el.all().find((x) => x.getAttribute('aria-labelledby') === lab.id)!;
      expect(g).toBeDefined();
      return g;
    };
    expect(named(TEXT.surface.header.effects).querySelectorAll('[data-state]')).toHaveLength(4);
    expect(named(TEXT.surface.header.show).querySelectorAll('[data-display]')).toHaveLength(4);
    for (const b of el.all().filter((x) => x.tagName === 'button')) expect(b.title, b.text()).not.toBe('');
  });

  it('Select has the chevron and says it opens a menu; Play shows the play icon paused and the pause icon playing', () => {
    const { d, external } = deps();
    const el = new FakeEl('div');
    new SurfaceHeader(el as never, d);
    const select = el.querySelector('[data-action="select"]')!;
    expect(iconsOf(select)).toEqual(['chevron-down']);
    expect(select.getAttribute('aria-haspopup')).toBe('menu');
    const play = el.querySelector('[data-action="play"]')!;
    expect(iconsOf(play)).toEqual(['play']);
    play.click();
    expect(iconsOf(play)).toEqual(['pause']);
    external(false);
    expect(iconsOf(play)).toEqual(['play']);
  });
});
