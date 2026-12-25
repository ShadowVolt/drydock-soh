// SPDX-License-Identifier: MIT
// main.ts builds the app menu from state declared across start(): the Preferences window, the About window, the
// question overlays and the handlers. A call to rebuildMenu before those are declared would throw (a temporal dead
// zone), and nothing stopped one (final review triage T0-2). This pins the guard by reading main.ts, as app-id.test
// does: main can't run outside Electron.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const main = readFileSync(join(__dirname, '..', 'src', 'main', 'main.ts'), 'utf8').replace(/\r\n/g, '\n');

describe('the app menu at start', () => {
  it('rebuildMenu does nothing until start has declared all it reads, and the first build comes after that', () => {
    const at = main.indexOf('  const rebuildMenu = (): void => {');
    expect(at).toBeGreaterThan(0);
    // The Preferences window it reads is declared before it.
    const prefs = main.indexOf('  let prefsWin: BrowserWindow | null = null;');
    expect(prefs).toBeGreaterThan(0);
    expect(prefs).toBeLessThan(at);
    // Its first statement returns while start is still declaring what it reads (About, the questions, the handlers).
    expect(main.slice(at).split('\n')[1]).toBe('    if (!menuReady) return;');
    expect(main.indexOf('  let menuReady = false;')).toBeLessThan(at);
    // start sets it once About is declared, just before its first build of the menu.
    const ready = main.indexOf('  menuReady = true;\n  rebuildMenu();\n');
    expect(ready).toBeGreaterThan(main.indexOf('  const about = new AboutWindow({'));
  });
});
