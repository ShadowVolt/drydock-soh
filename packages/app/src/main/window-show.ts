// SPDX-License-Identifier: MIT
// How a new Drydock window first shows: maximized on the screen it opens on, as the owner asked, and shown only once
// it is, so it never flashes at its restore size first. The app keeps no window size between runs; the restore size
// is what the window goes back to when it is restored from maximized.

/**
 * index.html's --bg-app (test/theme.test.ts holds them equal): a window and each tab view start in it, so nothing white
 * shows under the strip before a design page draws.
 */
export const APP_BACKGROUND = '#222428';

/** The size a window goes back to when restored from maximized. */
export const WINDOW_RESTORE_SIZE = Object.freeze({ width: 1280, height: 800 });

/** The part of a BrowserWindow showMaximized uses. */
export interface ShowableWindow {
  once(event: 'ready-to-show', listener: () => void): unknown;
  maximize(): void;
  show(): void;
}

/**
 * Enables Electron's native Wayland Ozone backend and window decorations on Linux, unless the user explicitly chose an
 * Ozone platform via CLI (`--ozone-platform`, `--ozone-platform-hint`) or `ELECTRON_OZONE_PLATFORM_HINT`. Merges
 * `WaylandWindowDecorations` into any existing `--enable-features` flag without clobbering or duplicating entries.
 */
export function applyLinuxWaylandSwitches(
  platform: NodeJS.Platform,
  argv: readonly string[],
  env: Readonly<Record<string, string | undefined>>,
  appendSwitch: (name: string, value?: string) => void,
): void {
  if (platform !== 'linux') return;

  let hasExplicitOzone = Boolean(env['ELECTRON_OZONE_PLATFORM_HINT']?.trim());
  const features: string[] = [];
  const pushFeatures = (raw: string): void => {
    for (const part of raw.split(',')) {
      const name = part.trim();
      if (name && !features.includes(name)) features.push(name);
    }
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (arg === '--') break;
    if (
      arg === '--ozone-platform' ||
      arg.startsWith('--ozone-platform=') ||
      arg === '--ozone-platform-hint' ||
      arg.startsWith('--ozone-platform-hint=')
    ) {
      hasExplicitOzone = true;
    } else if (arg.startsWith('--enable-features=')) {
      pushFeatures(arg.slice('--enable-features='.length));
    } else if (arg === '--enable-features' && i + 1 < argv.length) {
      pushFeatures(argv[++i]!);
    }
  }

  if (!hasExplicitOzone) appendSwitch('ozone-platform-hint', 'auto');
  pushFeatures('WaylandWindowDecorations');
  appendSwitch('enable-features', features.join(','));
}

/**
 * Shows `win` (made with show: false) maximized once its page is ready to draw. On Linux, Wayland's xdg_toplevel
 * expects the surface to be mapped before maximize configure events take effect, so show runs before maximize. On
 * Windows and macOS, maximize runs before show so the window never flashes at its restore size first.
 */
export function showMaximized(win: ShowableWindow, platform: NodeJS.Platform = process.platform): void {
  win.once('ready-to-show', () => {
    if (platform === 'linux') {
      win.show();
      win.maximize();
    } else {
      win.maximize();
      win.show();
    }
  });
}

/** The part of a BrowserWindow bringForward uses. */
export interface ForwardableWindow {
  isMinimized(): boolean;
  restore(): void;
  focus(): void;
}

/** Brings `win` to the front, restoring it first if it is minimized, so a dialog raised for one of its tabs isn't left unseen. */
export function bringForward(win: ForwardableWindow): void {
  if (win.isMinimized()) win.restore();
  win.focus();
}
