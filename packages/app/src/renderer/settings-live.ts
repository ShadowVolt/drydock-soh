// SPDX-License-Identifier: MIT
// The window's settings as main last sent them, and the effective keymap made from them. The page's keys, the mouse
// (pressRoles, wheelAction), F1, the tooltips and the tool menu read it at each use, so a change made in any window
// (or the Preferences) applies here at once.
import type { Settings } from '../shared/ipc';
import { settingsKeymap, type Binding } from '../shared/keys';

export class LiveSettings {
  private s: Settings;
  private map: readonly Binding[];
  private readonly listeners = new Set<(was: Settings) => void>();

  constructor(first: Settings) {
    this.s = first;
    this.map = settingsKeymap(first);
  }

  /** The settings now. */
  get now(): Settings {
    return this.s;
  }

  /** The user's keymap: their own keys over the set they chose for Preview (settingsKeymap), made once each `set`. */
  keymap(): readonly Binding[] {
    return this.map;
  }

  /** Takes the settings main sent, and tells each listener once, with the settings before. */
  set(s: Settings): void {
    const was = this.s;
    this.s = s;
    this.map = settingsKeymap(s);
    for (const fn of [...this.listeners]) fn(was);
  }

  /** Calls `fn` after each `set` with the settings before it; answers what stops it. */
  onChange(fn: (was: Settings) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
}

/**
 * The fields `now` has other values in than `was`, compared by value: each settings message is a fresh copy, so a
 * keymap change from another window leaves the units, and what hangs on them (typed values in the item panel), alone.
 */
export function changedFields(was: Settings, now: Settings): Set<keyof Settings> {
  const out = new Set<keyof Settings>();
  for (const k of Object.keys(now) as (keyof Settings)[]) if (JSON.stringify(was[k]) !== JSON.stringify(now[k])) out.add(k);
  return out;
}

/**
 * Tooltips that name keys, for elements built once (the tool shelf, the header): `tip(el, text)` sets `el.title` from
 * `text()` now and again after each settings change, so a rebinding shows in them at once. `text` reads the keymap
 * when called, and may answer another tooltip (a grayed button's reason). The answer forgets `el`, for one that goes before the page does.
 */
export function keyTips(live: LiveSettings): (el: { title: string }, text: () => string) => () => void {
  const tips: { el: { title: string }; text: () => string }[] = [];
  live.onChange(() => {
    for (const t of tips) t.el.title = t.text();
  });
  return (el, text) => {
    const at = tips.find((t) => t.el === el);
    if (at) at.text = text;
    else tips.push({ el, text });
    el.title = text();
    return () => {
      const i = tips.findIndex((t) => t.el === el);
      if (i >= 0) tips.splice(i, 1);
    };
  };
}
