// SPDX-License-Identifier: MIT
// The app's settings as the Interior tab reads them outside the window's context: what new rooms come with, and what resizing a room made outside Drydock does to its walked space. Main sends every change to every window, Preferences' included.
import type { Settings } from '../../shared/ipc';

let now: Settings | null = null;
let first: Promise<Settings> | null = null;

/** The settings now. */
export function appSettings(): Promise<Settings> {
  if (now) return Promise.resolve(now);
  if (!first) {
    window.drydock.onSettings(took);
    first = window.drydock.settings().then((s) => (now ??= s));
    // A failed read is tried again at the next ask.
    first.catch(() => (first = null));
  }
  return first;
}
/** The settings as last read, for a drag that can't wait; null before the first read, which this begins. */
export function settingsSoFar(): Settings | null {
  if (!now) void appSettings().catch(() => undefined);
  return now;
}
function took(s: Settings): void {
  now = s;
}

/** Saves a change. True when it was saved. */
export async function changeSettings(patch: Parameters<typeof window.drydock.updateSettings>[0]): Promise<boolean> {
  try {
    took(await window.drydock.updateSettings(patch));
    return true;
  } catch (e) {
    console.error('a setting could not be saved', e);
    return false;
  }
}

/** What a new hallway's edit or a pull takes along so that its ends are as the user has them. */
export const hallwayEnds = (): { readonly walled?: true } => (settingsSoFar()?.hallwayEnds === 'walled' ? { walled: true } : {});
