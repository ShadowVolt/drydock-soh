// SPDX-License-Identifier: MIT
// How a new window first shows (main/window-show.ts): maximized on its screen, and only once it is, so it never
// flashes at its restore size first.
import { describe, expect, it } from 'vitest';
import { bringForward, showMaximized, WINDOW_RESTORE_SIZE } from '../src/main/window-show';

describe('a new window', () => {
  it('opens maximized, shown only once it is', () => {
    const calls: string[] = [];
    let ready: (() => void) | null = null;
    const win = {
      once: (ev: 'ready-to-show', f: () => void) => { expect(ev).toBe('ready-to-show'); ready = f; },
      maximize: () => calls.push('maximize'),
      show: () => calls.push('show'),
    };
    showMaximized(win);
    // Nothing shows before the page is ready to draw.
    expect(calls).toEqual([]);
    ready!();
    expect(calls).toEqual(process.platform === 'linux' ? ['show', 'maximize'] : ['maximize', 'show']);
  });

  it('orders show and maximize by platform when passed explicitly', () => {
    const run = (platform: NodeJS.Platform): string[] => {
      const calls: string[] = [];
      let ready: (() => void) | null = null;
      showMaximized(
        {
          once: (ev, f) => { expect(ev).toBe('ready-to-show'); ready = f; },
          maximize: () => calls.push('maximize'),
          show: () => calls.push('show'),
        },
        platform,
      );
      ready!();
      return calls;
    };
    expect(run('win32')).toEqual(['maximize', 'show']);
    expect(run('linux')).toEqual(['show', 'maximize']);
  });

  it('keeps a size to go back to when it is restored', () => {
    expect(WINDOW_RESTORE_SIZE).toEqual({ width: 1280, height: 800 });
  });

  it('comes forward for a dialog: a minimized window is restored first, then focused', () => {
    const calls: string[] = [];
    const win = (minimized: boolean) => ({ isMinimized: () => minimized, restore: () => calls.push('restore'), focus: () => calls.push('focus') });
    bringForward(win(true));
    expect(calls).toEqual(['restore', 'focus']);
    calls.length = 0;
    bringForward(win(false));
    expect(calls).toEqual(['focus']);
  });
});
