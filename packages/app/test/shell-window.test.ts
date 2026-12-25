// SPDX-License-Identifier: MIT
// The shell window's pure parts: where a tab view sits under the strip, and the exact webPreferences of the shell and
// of a tab view (the design page's, unchanged). Electron itself is stood in for: nothing here makes a window.
import { describe, expect, it, vi } from 'vitest';

vi.mock('electron', () => ({ BrowserWindow: class {}, WebContentsView: class {} }));

const { STRIP_HEIGHT, keysBackFromStrip, shellWindowOptions, tabBounds, tabViewOptions } = await import('../src/main/shell-window');
const { APP_BACKGROUND, WINDOW_RESTORE_SIZE } = await import('../src/main/window-show');
const { TEXT } = await import('../src/shared/text');

describe('the shell window', () => {
  it('a tab view sits under the strip and never gets a negative size', () => {
    expect(tabBounds({ width: 1280, height: 800 })).toEqual({ x: 0, y: STRIP_HEIGHT, width: 1280, height: 800 - STRIP_HEIGHT });
    expect(tabBounds({ width: 100, height: 10 }).height).toBe(0);
    expect(STRIP_HEIGHT).toBe(30);
    // While the shown tab plays, its view has the strip's room too.
    expect(tabBounds({ width: 1280, height: 800 }, 0, 0)).toEqual({ x: 0, y: 0, width: 1280, height: 800 });
  });

  it("a tab view gets the design page's webPreferences exactly", () => {
    expect(tabViewOptions('/app/preload/preload.cjs')).toEqual({
      webPreferences: { preload: '/app/preload/preload.cjs', contextIsolation: true, sandbox: true, nodeIntegration: false },
    });
  });

  it('the design page gets --drydock-test-hooks only under DRYDOCK_TEST_HOOKS=1', () => {
    const pinned = { preload: '/app/preload/preload.cjs', contextIsolation: true, sandbox: true, nodeIntegration: false };
    expect(tabViewOptions('/app/preload/preload.cjs', { DRYDOCK_TEST_HOOKS: '1' })).toEqual({ webPreferences: { ...pinned, additionalArguments: ['--drydock-test-hooks'] } });
    for (const env of [{}, { DRYDOCK_TEST_HOOKS: '0' }, { DRYDOCK_TEST_HOOKS: 'yes' }, { DRYDOCK_TEST_HOOKS: '' }]) {
      expect(tabViewOptions('/app/preload/preload.cjs', env)).toEqual({ webPreferences: pinned });
    }
  });

  it("the shell: today's window, isolated and sandboxed with no Node, and no preload until the strip has one", () => {
    const none = shellWindowOptions({ icon: '/app/icon.png', preload: null });
    expect(none).toMatchObject({ title: TEXT.app.name, icon: '/app/icon.png', ...WINDOW_RESTORE_SIZE, show: false, backgroundColor: APP_BACKGROUND });
    expect(none.webPreferences).toEqual({ contextIsolation: true, sandbox: true, nodeIntegration: false });
    expect(shellWindowOptions({ icon: '/app/icon.png', preload: '/app/preload/shell-preload.cjs' }).webPreferences).toEqual({
      preload: '/app/preload/shell-preload.cjs',
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
    });
  });

  it('the strip page taking the focus gives the keys back to the shown tab, whatever the click was', () => {
    // A click on empty strip space or a drag let go outside the strip makes no strip call; the focus alone must do it.
    const handlers: (() => void)[] = [];
    const strip = { on: (event: 'focus', fn: () => void) => void (event === 'focus' && handlers.push(fn)) };
    const later: (() => void)[] = [];
    const giveBack = vi.fn();
    keysBackFromStrip(strip, giveBack, (fn) => void later.push(fn));
    expect(handlers).toHaveLength(1);
    handlers[0]!();
    // Not inside the focus event itself: once it has run.
    expect(giveBack).not.toHaveBeenCalled();
    for (const fn of later.splice(0)) fn();
    expect(giveBack).toHaveBeenCalledTimes(1);
    handlers[0]!();
    for (const fn of later.splice(0)) fn();
    expect(giveBack).toHaveBeenCalledTimes(2);
  });
});
