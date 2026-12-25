// SPDX-License-Identifier: MIT
// Windows that never show the app's menu bar (Preferences, About). On Windows and Linux, Menu.setApplicationMenu puts
// the menu back on every open window, whatever removeMenu did at its creation, and the menu is rebuilt at every design
// window focus, close and clipboard change. So after each rebuild these windows lose it again.

/** What a window must offer to lose its menu. */
export interface MenuHolder {
  isDestroyed(): boolean;
  removeMenu(): void;
}

/** Removes the menu from each open window in `windows` (null and destroyed ones are skipped). */
export function dropMenus(windows: readonly (MenuHolder | null | undefined)[]): void {
  for (const w of windows) if (w && !w.isDestroyed()) w.removeMenu();
}
